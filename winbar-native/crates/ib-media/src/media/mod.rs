//! WinBar 3.0 shared media model, queue, SMTC discovery, local library, art, history, and player popup.
#![allow(dead_code)]

pub mod anim;
pub mod art;
pub mod audio_fallback;
pub mod backend;
pub mod history;
pub mod library;
pub mod process;
pub mod radio;
pub mod render;
pub mod smtc;
pub mod stream_proxy;
pub mod suggest;
pub mod ytdlp;
pub mod ytdlp_worker;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use crate::media::anim::MediaAnimState;
use crate::media::art::ThumbByteCache;
use crate::render::glass::Rgba;

/// V2 playback resilience & pagination constants (`winbar/services/local_player.py`).
pub const MAX_AUTO_RETRIES: u8 = 3;
pub const MAX_CONSECUTIVE_SKIPS: u8 = 5;
pub const STALL_TIMEOUT_SEC: f64 = 12.0;
pub const PREV_RESTART_SEC: f64 = 4.0;
pub const PRELOAD_PROGRESS_RATIO: f32 = 0.75;
pub const PRELOAD_REMAINING_SEC: f64 = 30.0;
pub const RADIO_PREFETCH_THRESHOLD: usize = 3;
pub const LOCAL_PAGE_SIZE: usize = 60;

/// Four top-bar media rendering modes matching WinBar v2 (`media_bar_style`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaBarStyle {
    DynamicIcon,
    Controls,
    #[default]
    Compact,
    Full,
}

impl MediaBarStyle {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dynamic_icon" => Self::DynamicIcon,
            "controls" => Self::Controls,
            "full" => Self::Full,
            _ => Self::Compact,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::DynamicIcon => "dynamic_icon",
            Self::Controls => "controls",
            Self::Compact => "compact",
            Self::Full => "full",
        }
    }
}

/// Media Player popup tabs matching WinBar v2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaTab {
    #[default]
    Player,
    UpNext,
    Local,
}

/// Repeat modes for the built-in queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn cycle(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

/// Track source category with normalized user-facing badge labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrackSource {
    #[default]
    Smtc,
    Local,
    YouTube,
}

impl TrackSource {
    pub fn badge(self, app_name: &str) -> String {
        match self {
            Self::Local => "Local".to_owned(),
            Self::YouTube => "YouTube".to_owned(),
            Self::Smtc => {
                if app_name.is_empty() {
                    "Media".to_owned()
                } else {
                    app_name.to_owned()
                }
            }
        }
    }
}

/// Single playable track entry in queue, search results, history, or local library.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackInfo {
    pub source: TrackSource,
    pub title: String,
    pub artist: String,
    pub reference: String,
    pub duration_sec: f64,
    pub thumb_url: String,
}

/// Summary of an active external SMTC media session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaSessionInfo {
    pub app_id: String,
    pub app_name: String,
}

/// Point-in-time media snapshot shared by top bar, Control Center, Media Popup, and Spotlight.
#[derive(Debug, Clone, Default)]
pub struct MediaSnapshot {
    pub smtc_session: Option<smtc::ExternalSession>,
    pub has_session: bool,
    pub app_id: String,
    pub app_name: String,
    pub source: TrackSource,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    pub is_loading: bool,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub has_art: bool,
    pub thumb_bytes: Option<Arc<[u8]>>,
    pub sessions: Vec<MediaSessionInfo>,
    pub error_message: Option<String>,
}

impl MediaSnapshot {
    pub fn source_badge(&self) -> String {
        self.source.badge(&self.app_name)
    }

    pub fn progress_ratio(&self) -> f32 {
        if self.duration_sec <= 0.0 || !self.duration_sec.is_finite() {
            return 0.0;
        }
        (self.position_sec / self.duration_sec).clamp(0.0, 1.0) as f32
    }
}

/// Returns the next retry tier relative to `preferred` (never repeats the same failing tier twice).
pub fn retry_tier_for_preferred(preferred: u8, attempt: u8) -> u8 {
    let alt = if preferred == 1 { 0 } else { 1 };
    match attempt {
        1 => alt,
        2 => 2,
        _ => preferred,
    }
}

/// Exact V2 startup retry tier order (`attempt 1 -> tier 1 (opus), 2 -> tier 0 (m4a), 3 -> tier 2`).
pub fn retry_tier_for_attempt(attempt: u8) -> u8 {
    retry_tier_for_preferred(0, attempt)
}

/// Exact V2 retry backoff delays in milliseconds (`400`, `900`, `1500`).
pub fn retry_delay_ms_for_attempt(attempt: u8) -> u64 {
    match attempt {
        1 => 400,
        2 => 900,
        _ => 1500,
    }
}

/// Deterministic queue state supporting shuffle toggle, repeat cycling, insert-next, next/prev, and pruning.
#[derive(Debug, Clone, Default)]
pub struct PlaybackQueue {
    items: Vec<TrackInfo>,
    current: Option<usize>,
    shuffled_order: Vec<usize>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
}

impl PlaybackQueue {
    pub fn items(&self) -> &[TrackInfo] {
        &self.items
    }

    pub fn current_index(&self) -> Option<usize> {
        self.current
    }

    pub fn current(&self) -> Option<&TrackInfo> {
        self.current.and_then(|i| self.items.get(i))
    }

    pub fn set_items(&mut self, items: Vec<TrackInfo>, start_at: Option<usize>) {
        self.items = items;
        self.current = match start_at {
            Some(i) if i < self.items.len() => Some(i),
            _ if !self.items.is_empty() => Some(0),
            _ => None,
        };
        self.rebuild_shuffle_order();
    }

    pub fn set_shuffle(&mut self, enabled: bool) {
        self.shuffle = enabled;
        self.rebuild_shuffle_order();
    }

    fn rebuild_shuffle_order(&mut self) {
        self.shuffled_order.clear();
        if self.shuffle
            && let Some(current) = self.current
        {
            let len = self.items.len();
            let step = Self::shuffle_step(len);
            self.shuffled_order
                .extend((0..len).map(|offset| (current + offset * step) % len));
        }
    }

    pub fn enqueue(&mut self, track: TrackInfo) {
        if self.items.iter().any(|t| t.reference == track.reference) {
            return;
        }
        if self.shuffle {
            self.shuffled_order.push(self.items.len());
        }
        self.items.push(track);
        if self.current.is_none() {
            self.current = Some(0);
        }
    }

    pub fn insert_next(&mut self, track: TrackInfo) {
        if self.items.iter().any(|t| t.reference == track.reference) {
            return;
        }
        if let Some(current) = self.current {
            let index = current + 1;
            if self.shuffle {
                let after = self
                    .shuffled_order
                    .iter()
                    .position(|&item| item == current)
                    .map_or(self.shuffled_order.len(), |offset| offset + 1);
                for entry in &mut self.shuffled_order {
                    if *entry >= index {
                        *entry += 1;
                    }
                }
                self.shuffled_order.insert(after, index);
            }
            self.items.insert(index, track);
        } else {
            self.enqueue(track);
        }
    }

    pub fn set_current_index(&mut self, idx: usize) {
        if idx < self.items.len() {
            if self.shuffle
                && self.current != Some(idx)
                && let Some(target) = self.shuffled_order.iter().position(|&item| item == idx)
            {
                self.shuffled_order.remove(target);
                let after = self.order_position().map_or(0, |current| current + 1);
                self.shuffled_order.insert(after, idx);
            }
            self.current = Some(idx);
        }
    }

    pub fn remove(&mut self, idx: usize) -> Option<TrackInfo> {
        if idx >= self.items.len() {
            return None;
        }
        let removed = self.items.remove(idx);
        self.shuffled_order.retain(|&entry| entry != idx);
        for entry in &mut self.shuffled_order {
            if *entry > idx {
                *entry -= 1;
            }
        }
        self.current = match self.current {
            Some(_) if self.items.is_empty() => None,
            Some(cur) if idx < cur => Some(cur - 1),
            Some(cur) if idx == cur => None,
            other => other,
        };
        Some(removed)
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.current = None;
        self.shuffled_order.clear();
    }

    pub fn clear_except_current(&mut self) {
        if let Some(cur) = self.current.and_then(|i| self.items.get(i).cloned()) {
            self.items.clear();
            self.items.push(cur);
            self.current = Some(0);
            self.rebuild_shuffle_order();
        } else {
            self.clear();
        }
    }

    fn order_position(&self) -> Option<usize> {
        let current = self.current?;
        if self.shuffle {
            self.shuffled_order
                .iter()
                .position(|&entry| entry == current)
        } else {
            Some(current)
        }
    }

    fn item_index(&self, offset: usize) -> Option<usize> {
        if self.shuffle {
            self.shuffled_order.get(offset).copied()
        } else {
            (offset < self.items.len()).then_some(offset)
        }
    }

    pub fn remaining_after_current(&self) -> usize {
        self.order_position().map_or(self.items.len(), |offset| {
            self.items.len().saturating_sub(offset + 1)
        })
    }

    pub fn peek_next(&self) -> Option<&TrackInfo> {
        self.items.get(self.next_index(true)?)
    }

    fn shuffle_step(len: usize) -> usize {
        if len <= 2 {
            return 1;
        }
        fn gcd(mut a: usize, mut b: usize) -> usize {
            while b != 0 {
                let t = a % b;
                a = b;
                b = t;
            }
            a
        }
        let mut step = (len / 2).max(1);
        while gcd(step, len) != 1 {
            step = (step + 1) % len;
            if step == 0 {
                return 1;
            }
        }
        step
    }

    fn next_index(&self, automatic: bool) -> Option<usize> {
        if automatic && self.repeat == RepeatMode::One && self.current.is_some() {
            return self.current;
        }
        let offset = self.order_position().map_or(0, |position| position + 1);
        self.item_index(offset).or_else(|| {
            if self.repeat == RepeatMode::All {
                self.item_index(0)
            } else {
                None
            }
        })
    }

    pub fn advance(&mut self, automatic: bool) -> Option<&TrackInfo> {
        let index = self.next_index(automatic)?;
        self.current = Some(index);
        self.items.get(index)
    }

    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<&TrackInfo> {
        self.advance(false)
    }

    pub fn prev(&mut self) -> Option<&TrackInfo> {
        let offset = self.order_position()?;
        let previous = if offset > 0 {
            offset - 1
        } else if self.repeat == RepeatMode::All {
            self.items.len().checked_sub(1)?
        } else {
            return None;
        };
        let index = self.item_index(previous)?;
        self.current = Some(index);
        self.items.get(index)
    }

    /// Deterministically shuffles items using a lightweight LCG seed (zero external crates).
    pub fn shuffle_all(items: &[TrackInfo], seed: u64) -> Vec<TrackInfo> {
        let mut out = items.to_vec();
        let mut s = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        for i in (1..out.len()).rev() {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let j = ((s >> 33) as usize) % (i + 1);
            out.swap(i, j);
        }
        out
    }
}

/// Formats seconds as `M:SS` or `H:MM:SS` matching WinBar v2 (`format_duration`).
pub fn format_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "0:00".to_owned();
    }
    let total = seconds.round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Maps `source_app_user_model_id` to a clean short label matching WinBar v2.
pub fn format_app_name(app_id: &str) -> String {
    if app_id.is_empty() {
        return "Media".to_owned();
    }
    let low = app_id.to_ascii_lowercase();
    const MAP: &[(&str, &str)] = &[
        ("spotify", "Spotify"),
        ("brave", "Brave"),
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("firefox", "Firefox"),
        ("opera", "Opera"),
        ("zunemusic", "Media Player"),
        ("microsoft.media", "Media Player"),
        ("foobar2000", "Foobar2000"),
        ("vlc", "VLC"),
        ("applemusic", "Apple Music"),
        ("itunes", "iTunes"),
        ("tidal", "TIDAL"),
        ("musicbee", "MusicBee"),
        ("ytmusic", "YouTube"),
        ("youtube", "YouTube"),
    ];
    for (needle, label) in MAP {
        if low.contains(needle) {
            return (*label).to_owned();
        }
    }
    let stem = app_id
        .split('!')
        .next()
        .unwrap_or(app_id)
        .rsplit('.')
        .next()
        .unwrap_or(app_id)
        .replace(".exe", "");
    let trimmed = stem.trim();
    if trimmed.is_empty() {
        return "Media".to_owned();
    }
    let mut chars = trimmed.chars();
    let first = chars
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    let rest: String = chars.take(15).collect();
    format!("{first}{rest}")
}

/// Exact V2 Media Player popup dimensions (`winbar/ui/media_popup.py`: `width=360`).
pub const MEDIA_POPUP_W_DIP: f32 = 410.0;
pub const MEDIA_POPUP_H_IDLE_DIP: f32 = 294.0;
pub const MEDIA_POPUP_H_ACTIVE_DIP: f32 = 356.0;

/// Single shared UI-thread state read by the top bar widget, Control Center, Media popup, and Spotlight.
#[derive(Debug)]
pub struct SharedMediaState {
    pub snapshot: MediaSnapshot,
    pub queue: PlaybackQueue,
    pub local_tracks: Vec<TrackInfo>,
    pub local_limit: usize,
    pub local_scanning: bool,
    pub online_results: Vec<TrackInfo>,
    pub search_local_hits: Vec<TrackInfo>,
    pub search_suggestions: Vec<String>,
    pub suggest_selected: Option<usize>,
    pub online_searching: bool,
    pub online_status: Option<String>,
    pub search_shimmer_phase: f32,
    pub resolving_track: bool,
    pub search_edit_active: bool,
    pub search_focused: bool,
    pub active_tab: MediaTab,
    pub search_query: String,
    pub history: Vec<TrackInfo>,
    pub result_thumbs: ThumbByteCache,
    pub anim: MediaAnimState,
    pub volume_pct: u8,
    pub muted: bool,
    pub player_volume_pct: u8,
    pub player_muted: bool,
    pub local_active: bool,
    pub current_track_ref: Option<String>,
    pub selected_session_id: Option<String>,
    pub disc_angle_deg: f32,
    pub seek_hover_ratio: Option<f32>,
    pub more_menu_open: bool,
    pub status_banner: Option<String>,
    pub status_is_error: bool,
    pub playback_rate: f64,
    pub sleep_deadline: Option<Instant>,
    pub sleep_end_of_track: bool,
    pub output_device_name: String,
    pub ambient_color: Option<Rgba>,
    pub play_gen: u64,
    pub retry_count: u8,
    pub consecutive_skips: u8,
    pub resume_pos_sec: f64,
    pub last_good_pos_sec: f64,
    pub last_pos_change_at: Option<Instant>,
    pub stream_ok_since: Option<Instant>,
    pub pending_retry: Option<(Instant, TrackInfo, u8, bool)>,
    pub played_refs: std::collections::VecDeque<String>,
    pub seek_preview_sec: Option<f64>,
    pub pinned_refs: HashSet<String>,
    pub preferred_tier: u8,
    pub buffered_ratio: f32,
    pub next_ready_cached: bool,
    pub radio_fetching: bool,
    pub last_smtc_thumb_key: Option<String>,
    pub dismissed_smtc_key: Option<String>,
    pub is_buffering: bool,
}

impl Default for SharedMediaState {
    fn default() -> Self {
        Self {
            snapshot: MediaSnapshot::default(),
            queue: PlaybackQueue::default(),
            local_tracks: Vec::new(),
            local_limit: LOCAL_PAGE_SIZE,
            local_scanning: false,
            online_results: Vec::new(),
            search_local_hits: Vec::new(),
            search_suggestions: Vec::new(),
            suggest_selected: None,
            online_searching: false,
            online_status: None,
            search_shimmer_phase: 0.0,
            resolving_track: false,
            search_edit_active: false,
            search_focused: false,
            active_tab: MediaTab::Player,
            search_query: String::new(),
            history: Vec::new(),
            result_thumbs: ThumbByteCache::new(64),
            anim: MediaAnimState::default(),
            volume_pct: 80,
            muted: false,
            player_volume_pct: 85,
            player_muted: false,
            local_active: false,
            current_track_ref: None,
            selected_session_id: None,
            disc_angle_deg: 0.0,
            seek_hover_ratio: None,
            more_menu_open: false,
            status_banner: None,
            status_is_error: false,
            playback_rate: 1.0,
            sleep_deadline: None,
            sleep_end_of_track: false,
            output_device_name: "System Default".to_owned(),
            ambient_color: None,
            play_gen: 0,
            retry_count: 0,
            consecutive_skips: 0,
            resume_pos_sec: 0.0,
            last_good_pos_sec: 0.0,
            last_pos_change_at: None,
            stream_ok_since: None,
            pending_retry: None,
            played_refs: Default::default(),
            seek_preview_sec: None,
            pinned_refs: HashSet::new(),
            // Default to tier 1 (webm/opus) which consistently avoids YouTube 0x80070005 on MF.
            preferred_tier: 1,
            buffered_ratio: 0.0,
            next_ready_cached: false,
            radio_fetching: false,
            last_smtc_thumb_key: None,
            dismissed_smtc_key: None,
            is_buffering: false,
        }
    }
}

impl SharedMediaState {
    /// Returns a short display label for the currently active sleep timer.
    pub fn sleep_timer_label(&self) -> &'static str {
        if self.sleep_end_of_track {
            "End of track"
        } else if let Some(dl) = self.sleep_deadline {
            let secs = dl.saturating_duration_since(Instant::now()).as_secs();
            if secs > 45 * 60 {
                "60m"
            } else if secs > 20 * 60 {
                "30m"
            } else if secs > 0 {
                "15m"
            } else {
                "Off"
            }
        } else {
            "Off"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(title: &str) -> TrackInfo {
        TrackInfo {
            source: TrackSource::Local,
            title: title.to_owned(),
            artist: "Test".to_owned(),
            reference: format!("C:\\Music\\{title}.mp3"),
            duration_sec: 180.0,
            thumb_url: String::new(),
        }
    }

    #[test]
    fn formats_duration_and_app_names_consistently() {
        assert_eq!(format_duration(0.0), "0:00");
        assert_eq!(format_duration(65.4), "1:05");
        assert_eq!(format_duration(3723.0), "1:02:03");
        assert_eq!(format_duration(-5.0), "0:00");
        assert_eq!(format_duration(f64::NAN), "0:00");

        assert_eq!(format_app_name("SpotifyAB.SpotifyMusic_123!App"), "Spotify");
        assert_eq!(format_app_name("Brave.Browser"), "Brave");
        assert_eq!(format_app_name("com.google.ytmusic"), "YouTube");
        assert_eq!(format_app_name(""), "Media");
        assert_eq!(TrackSource::YouTube.badge("Brave"), "YouTube");
        assert_eq!(TrackSource::Local.badge("VLC"), "Local");
    }

    #[test]
    fn playback_queue_handles_repeat_prev_next_insert_and_remove() {
        let mut q = PlaybackQueue::default();
        assert!(q.next().is_none());
        q.set_items(vec![mk("A"), mk("B"), mk("C")], Some(0));
        q.insert_next(mk("A2"));
        assert_eq!(q.items()[1].title, "A2");
        assert_eq!(q.remaining_after_current(), 3);
        // Duplicate insert is ignored.
        q.insert_next(mk("A2"));
        assert_eq!(q.items().len(), 4);

        assert_eq!(q.current().unwrap().title, "A");
        assert_eq!(q.next().unwrap().title, "A2");
        assert_eq!(q.next().unwrap().title, "B");
        assert_eq!(q.next().unwrap().title, "C");
        // Repeat Off stops at end.
        assert!(q.next().is_none());
        assert_eq!(q.current().unwrap().title, "C");
        // Repeat All wraps around.
        q.repeat = RepeatMode::All;
        assert_eq!(q.next().unwrap().title, "A");
        assert_eq!(q.prev().unwrap().title, "C");
        // Repeat One stays on same track.
        q.repeat = RepeatMode::One;
        assert_eq!(q.advance(true).unwrap().title, "C");
        assert_eq!(q.prev().unwrap().title, "B");
        assert_eq!(q.next().unwrap().title, "C");
        // Removing earlier item shifts current index properly.
        q.remove(0);
        assert_eq!(q.current().unwrap().title, "C");
        q.clear_except_current();
        assert_eq!(q.items().len(), 1);
        assert_eq!(q.current().unwrap().title, "C");

        // Shuffle visits every track on len == 6 and never loops forever on len == 2.
        q.set_items(
            vec![mk("0"), mk("1"), mk("2"), mk("3"), mk("4"), mk("5")],
            Some(0),
        );
        q.set_shuffle(true);
        q.repeat = RepeatMode::All;
        let mut seen = std::collections::HashSet::new();
        seen.insert(q.current().unwrap().title.clone());
        for _ in 0..5 {
            seen.insert(q.next().unwrap().title.clone());
        }
        assert_eq!(seen.len(), 6, "shuffle must visit every track on len=6");
        q.set_items(vec![mk("X"), mk("Y")], Some(0));
        assert_eq!(q.next().unwrap().title, "Y");
        assert_eq!(q.next().unwrap().title, "X");
        q.clear();
        assert!(q.current().is_none());
    }

    #[test]
    fn retry_schedule_matches_v2_tiers_and_delays() {
        assert_eq!(retry_tier_for_attempt(1), 1);
        assert_eq!(retry_tier_for_attempt(2), 2);
        assert_eq!(retry_tier_for_attempt(3), 0);
        assert_eq!(retry_tier_for_preferred(1, 1), 0);
        assert_eq!(retry_tier_for_preferred(1, 2), 2);
        assert_eq!(retry_delay_ms_for_attempt(1), 400);
        assert_eq!(retry_delay_ms_for_attempt(2), 900);
        assert_eq!(retry_delay_ms_for_attempt(3), 1500);
    }

    #[test]
    fn media_bar_style_parses_all_four_modes() {
        for mode in ["dynamic_icon", "controls", "compact", "full"] {
            assert_eq!(MediaBarStyle::parse(mode).as_str(), mode);
        }
        assert_eq!(MediaBarStyle::parse("unknown"), MediaBarStyle::Compact);
    }
}
