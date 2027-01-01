//! Real Windows Media Foundation playback backend (`MediaPlayer` + `MediaSource`).
//!
//! Uses built-in Windows 11 WinRT Media Foundation (`0 MB` extra binary overhead, no FFmpeg or
//! QtMultimedia). Supports local audio files and resolved HTTPS YouTube streams with play, pause,
//! seek, volume, mute, playback rate, `MediaEnded`/`MediaFailed` event forwarding, and default
//! output device friendly-name lookup.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{
    MediaPlaybackSession, MediaPlaybackState, MediaPlayer, MediaPlayerError,
    MediaPlayerFailedEventArgs,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::{HSTRING, PCWSTR};

use crate::error::format_hresult;
use crate::media::TrackInfo;
use crate::services::ServiceOutcome;

/// Posted to the bar HWND when Media Foundation raises `MediaEnded` or `MediaFailed`.
pub const WM_APP_MEDIA_BACKEND_EVENT: u32 = WM_APP + 108;

/// Asynchronous backend events posted back to the UI thread.
#[derive(Debug, Clone)]
pub enum MediaBackendEvent {
    StateChanged,
    SeekCompleted,
    Ended,
    Failed(NativePlaybackFailure),
}

#[derive(Debug, Clone)]
pub struct NativePlaybackFailure {
    pub category: Option<MediaPlayerError>,
    pub code: Option<i32>,
    pub message: String,
}

impl NativePlaybackFailure {
    pub fn from_outcome<T>(outcome: &ServiceOutcome<T>) -> Self {
        Self {
            category: None,
            code: match outcome {
                ServiceOutcome::Failure { code, .. } => *code,
                _ => None,
            },
            message: outcome.user_message(),
        }
    }

    pub fn is_format_error(&self) -> bool {
        matches!(
            self.category,
            Some(MediaPlayerError::DecodingError | MediaPlayerError::SourceNotSupported)
        ) || self.code.is_some_and(|code| {
            matches!(
                code as u32,
                0xC00D36B4 | 0xC00D36C4 | 0xC00D3E98 | 0xC00D5212
            )
        })
    }
}

/// Live playback state snapshot read back from the Media Foundation session.
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalPlaybackStatus {
    pub is_playing: bool,
    pub is_buffering: bool,
    pub position_sec: f64,
    pub position_valid: bool,
    pub duration_sec: f64,
}

/// Abstract playback engine implemented by `MediaFoundationPlayer` and read-only preview stubs.
pub trait PlaybackBackend {
    fn load_and_play(&mut self, track: &TrackInfo) -> ServiceOutcome<()>;
    fn pause(&mut self) -> ServiceOutcome<()>;
    fn resume(&mut self) -> ServiceOutcome<()>;
    fn seek(&mut self, position_sec: f64) -> ServiceOutcome<()>;
    fn set_volume(&mut self, volume_pct: u8) -> ServiceOutcome<()>;
}

/// Real native Windows Media Foundation local & stream audio player (`0 MB` external overhead).
pub struct MediaFoundationPlayer {
    player: Option<MediaPlayer>,
    ended_token: Option<i64>,
    failed_token: Option<i64>,
    seek_token: Option<i64>,
    state_changed_token: Option<i64>,
    volume_pct: u8,
    muted: bool,
    playback_rate: f64,
    active_track: Option<TrackInfo>,
    pending_resume_seek: Option<ResumeSeek>,
    source_generation: Arc<AtomicU64>,
    events: Arc<Mutex<VecDeque<MediaBackendEvent>>>,
    notify_hwnd: Arc<AtomicIsize>,
}

struct ResumeSeek {
    target: f64,
    confirmed: bool,
    deadline: std::time::Instant,
    issued: bool,
}

impl Default for MediaFoundationPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaFoundationPlayer {
    pub fn new() -> Self {
        Self {
            player: None,
            ended_token: None,
            failed_token: None,
            seek_token: None,
            state_changed_token: None,
            volume_pct: 85,
            muted: false,
            playback_rate: 1.0,
            active_track: None,
            pending_resume_seek: None,
            source_generation: Arc::new(AtomicU64::new(0)),
            events: Arc::new(Mutex::new(VecDeque::new())),
            notify_hwnd: Arc::new(AtomicIsize::new(0)),
        }
    }

    /// Binds the UI window handle receiving `WM_APP_MEDIA_BACKEND_EVENT` wakeups.
    pub fn set_notify_hwnd(&self, hwnd: isize) {
        self.notify_hwnd.store(hwnd, Ordering::Release);
    }

    /// Drains queued `MediaEnded` / `MediaFailed` events on the UI thread.
    pub fn drain_events(&self) -> Vec<MediaBackendEvent> {
        let Ok(mut q) = self.events.lock() else {
            return Vec::new();
        };
        q.drain(..).collect()
    }

    fn apply_playback_rate(&self, p: &MediaPlayer) {
        if let Ok(sess) = p.PlaybackSession() {
            let _ = sess.SetPlaybackRate(self.playback_rate);
        }
    }

    pub fn set_playback_rate(&mut self, rate: f64) {
        let clamped = rate.clamp(0.5, 2.0);
        self.playback_rate = clamped;
        if let Some(ref p) = self.player {
            self.apply_playback_rate(p);
        }
    }

    pub fn playback_rate(&self) -> f64 {
        self.playback_rate
    }

    fn ensure_player(&mut self) -> ServiceOutcome<MediaPlayer> {
        if let Some(ref p) = self.player {
            return ServiceOutcome::Success(p.clone());
        }
        match MediaPlayer::new() {
            Ok(p) => {
                let _ = p.SetVolume(self.volume_pct.min(100) as f64 / 100.0);
                let _ = p.SetIsMuted(self.muted);
                self.apply_playback_rate(&p);

                if let Ok(session) = p.PlaybackSession() {
                    let events = Arc::clone(&self.events);
                    let hwnd = Arc::clone(&self.notify_hwnd);
                    let handler = TypedEventHandler::<
                        MediaPlaybackSession,
                        windows::core::IInspectable,
                    >::new(move |_, _| {
                        if let Ok(mut queue) = events.lock()
                            && queue.len() < 16
                            && !queue
                                .iter()
                                .any(|event| matches!(event, MediaBackendEvent::StateChanged))
                        {
                            queue.push_back(MediaBackendEvent::StateChanged);
                            let raw = hwnd.load(Ordering::Acquire);
                            if raw != 0 {
                                unsafe {
                                    let _ = PostMessageW(
                                        Some(HWND(raw as *mut _)),
                                        WM_APP_MEDIA_BACKEND_EVENT,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                        }
                        Ok(())
                    });
                    self.state_changed_token = session.PlaybackStateChanged(&handler).ok();
                }

                self.player = Some(p.clone());
                ServiceOutcome::Success(p)
            }
            Err(err) => ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("MediaPlayer init failed: {}", format_hresult(err.code().0)),
            },
        }
    }

    fn bind_source_events(&mut self, p: &MediaPlayer) {
        let generation = self.source_generation.load(Ordering::Acquire);
        let seek_generation = self.source_generation.clone();
        let events = self.events.clone();
        let hwnd = self.notify_hwnd.clone();
        let seek_handler =
            TypedEventHandler::<MediaPlayer, windows::core::IInspectable>::new(move |_, _| {
                if let Ok(mut queue) = events.lock()
                    && seek_generation.load(Ordering::Acquire) == generation
                    && queue.len() < 16
                {
                    queue.push_back(MediaBackendEvent::SeekCompleted);
                    let raw = hwnd.load(Ordering::Acquire);
                    if raw != 0 {
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(raw as *mut _)),
                                WM_APP_MEDIA_BACKEND_EVENT,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
                Ok(())
            });
        self.seek_token = p.SeekCompleted(&seek_handler).ok();
        let end_generation = Arc::clone(&self.source_generation);
        let ev_end = Arc::clone(&self.events);
        let hw_end = Arc::clone(&self.notify_hwnd);
        let end_handler =
            TypedEventHandler::<MediaPlayer, windows::core::IInspectable>::new(move |_, _| {
                if let Ok(mut q) = ev_end.lock()
                    && end_generation.load(Ordering::Acquire) == generation
                    && q.len() < 16
                {
                    q.push_back(MediaBackendEvent::Ended);
                }
                let raw = hw_end.load(Ordering::Acquire);
                if raw != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(raw as *mut _)),
                            WM_APP_MEDIA_BACKEND_EVENT,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                Ok(())
            });
        if let Ok(tok) = p.MediaEnded(&end_handler) {
            self.ended_token = Some(tok);
        }

        let fail_generation = Arc::clone(&self.source_generation);
        let ev_fail = Arc::clone(&self.events);
        let hw_fail = Arc::clone(&self.notify_hwnd);
        let fail_handler =
            TypedEventHandler::<MediaPlayer, MediaPlayerFailedEventArgs>::new(move |_, args| {
                let msg = args
                    .as_ref()
                    .and_then(|a| a.ErrorMessage().ok())
                    .map(|s| s.to_string_lossy())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "Playback stream error".to_owned());
                if let Ok(mut q) = ev_fail.lock()
                    && fail_generation.load(Ordering::Acquire) == generation
                    && q.len() < 16
                {
                    q.push_back(MediaBackendEvent::Failed(NativePlaybackFailure {
                        category: args.as_ref().and_then(|a| a.Error().ok()),
                        code: args
                            .as_ref()
                            .and_then(|a| a.ExtendedErrorCode().ok())
                            .map(|code| code.0),
                        message: msg,
                    }));
                }
                let raw = hw_fail.load(Ordering::Acquire);
                if raw != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(raw as *mut _)),
                            WM_APP_MEDIA_BACKEND_EVENT,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                Ok(())
            });
        if let Ok(tok) = p.MediaFailed(&fail_handler) {
            self.failed_token = Some(tok);
        }
    }

    fn retire_source_events(&mut self, player: &MediaPlayer) {
        self.source_generation.fetch_add(1, Ordering::AcqRel);
        if let Some(token) = self.ended_token.take() {
            let _ = player.RemoveMediaEnded(token);
        }
        if let Some(token) = self.failed_token.take() {
            let _ = player.RemoveMediaFailed(token);
        }
        if let Some(token) = self.seek_token.take() {
            let _ = player.RemoveSeekCompleted(token);
        }
        if let Ok(mut events) = self.events.lock() {
            events.clear();
        }
    }

    pub fn active_track(&self) -> Option<&TrackInfo> {
        self.active_track.as_ref()
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if let Some(ref p) = self.player {
            let _ = p.SetIsMuted(muted);
        }
    }

    pub fn detach_source(&mut self) {
        self.pending_resume_seek = None;
        if let Some(player) = self.player.clone() {
            self.retire_source_events(&player);
            let _ = player.Pause();
            let _ = player.SetSource(None::<&windows::Media::Playback::IMediaPlaybackSource>);
        }
        if let Ok(mut events) = self.events.lock() {
            events.clear();
        }
        self.active_track = None;
    }

    pub fn stop(&mut self) {
        self.pending_resume_seek = None;
        if let Some(p) = self.player.take() {
            if let Some(token) = self.state_changed_token.take()
                && let Ok(session) = p.PlaybackSession()
            {
                let _ = session.RemovePlaybackStateChanged(token);
            }
            self.retire_source_events(&p);
            let _ = p.Pause();
            let _ = p.Close();
        }
        if let Ok(mut q) = self.events.lock() {
            q.clear();
        }
        self.active_track = None;
    }

    /// Pre-opens an HTTPS audio stream off the UI thread so fragmented YouTube DASH `m4a`
    /// (`ftypdash` / `itag=140`) transitions straight to `Buffering -> Playing` instead of
    /// silently resetting to `None`.
    pub fn open_stream_source(
        stream_url: &str,
        cancel: &AtomicBool,
    ) -> ServiceOutcome<MediaSource> {
        Self::open_stream_source_before(stream_url, cancel, None)
    }

    pub fn open_stream_source_before(
        stream_url: &str,
        cancel: &AtomicBool,
        deadline: Option<std::time::Instant>,
    ) -> ServiceOutcome<MediaSource> {
        if deadline.is_some_and(|deadline| std::time::Instant::now() >= deadline) {
            return ServiceOutcome::Timeout;
        }
        if !crate::media::ytdlp::is_valid_http_url(stream_url) {
            return ServiceOutcome::Unavailable("Invalid audio stream URL".to_owned());
        }
        let uri = match Uri::CreateUri(&HSTRING::from(stream_url)) {
            Ok(u) => u,
            Err(err) => {
                return ServiceOutcome::Failure {
                    code: Some(err.code().0),
                    message: "Invalid stream audio URI".to_owned(),
                };
            }
        };
        let source = match MediaSource::CreateFromUri(&uri) {
            Ok(s) => s,
            Err(err) => {
                return ServiceOutcome::Failure {
                    code: Some(err.code().0),
                    message: format!("MediaSource error: {}", format_hresult(err.code().0)),
                };
            }
        };
        let op = match source.OpenAsync() {
            Ok(o) => o,
            Err(err) => {
                return ServiceOutcome::Failure {
                    code: Some(err.code().0),
                    message: format!("OpenAsync failed: {}", format_hresult(err.code().0)),
                };
            }
        };
        let open_limit = std::time::Instant::now() + std::time::Duration::from_secs(15);
        let deadline = deadline.map_or(open_limit, |at| at.min(open_limit));
        while op.Status().is_ok_and(|status| status.0 == 0) {
            if cancel.load(Ordering::Acquire) {
                let _ = op.Cancel();
                return ServiceOutcome::Cancelled;
            }
            if std::time::Instant::now() >= deadline {
                let _ = op.Cancel();
                return ServiceOutcome::Timeout;
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        if let Err(err) = op.GetResults() {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("Stream open failed: {}", format_hresult(err.code().0)),
            };
        }
        ServiceOutcome::Success(source)
    }

    /// Attaches an already-opened `MediaSource` (from `open_stream_source`), seeks optionally, and plays.
    pub fn play_opened_source(
        &mut self,
        track: &TrackInfo,
        source: &MediaSource,
        resume_pos_sec: f64,
    ) -> ServiceOutcome<()> {
        let player = match self.ensure_player() {
            ServiceOutcome::Success(p) => p,
            ServiceOutcome::Failure { code, message } => {
                return ServiceOutcome::Failure { code, message };
            }
            _ => return ServiceOutcome::Unavailable("MediaPlayer unavailable".to_owned()),
        };
        self.pending_resume_seek = None;
        let seeking = resume_pos_sec > 0.0 && resume_pos_sec.is_finite();
        self.retire_source_events(&player);
        if let Err(error) = player.SetAutoPlay(false) {
            return ServiceOutcome::Failure {
                code: Some(error.code().0),
                message: format!("Could not set autoplay: {error}"),
            };
        }
        if let Err(err) = player.SetSource(source) {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("SetSource failed: {}", format_hresult(err.code().0)),
            };
        }
        self.bind_source_events(&player);
        let _ = player.SetVolume(self.volume_pct.min(100) as f64 / 100.0);
        let _ = player.SetIsMuted(self.muted);
        self.apply_playback_rate(&player);
        if seeking {
            self.active_track = Some(track.clone());
            self.pending_resume_seek = Some(ResumeSeek {
                target: resume_pos_sec,
                deadline: std::time::Instant::now() + std::time::Duration::from_secs(4),
                issued: false,
                confirmed: false,
            });
            return ServiceOutcome::Success(());
        }
        if let Err(err) = player.Play() {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("Play failed: {}", format_hresult(err.code().0)),
            };
        }
        self.active_track = Some(track.clone());
        ServiceOutcome::Success(())
    }

    pub fn can_seek(&self) -> bool {
        self.active_track.is_some()
            && self
                .player
                .as_ref()
                .and_then(|player| player.PlaybackSession().ok())
                .is_some_and(|session| session.CanSeek().unwrap_or(false))
            && self.seek_token.is_some()
    }

    pub fn confirm_resume_seek(&mut self) {
        if let Some(seek) = self.pending_resume_seek.as_mut()
            && seek.issued
        {
            seek.confirmed = true;
        }
    }

    pub fn resume_seek_pending(&self) -> bool {
        self.pending_resume_seek.is_some()
    }

    /// Called by the existing playback timer/state events. Never starts audio before a recovery seek is confirmed.
    pub fn finish_resume_seek(&mut self) -> Option<ServiceOutcome<()>> {
        let mut seek = self.pending_resume_seek.take()?;
        if !seek.issued
            && self
                .player
                .as_ref()
                .and_then(|player| player.PlaybackSession().ok())
                .is_some_and(|session| session.CanSeek().unwrap_or(false))
        {
            let outcome = self.seek(seek.target);
            if !outcome.is_ok() {
                return Some(outcome);
            }
            seek.issued = true;
        }
        let status = self.status();
        if seek.confirmed
            && status.position_valid
            && (status.position_sec - seek.target).abs() <= (seek.target * 0.25).min(0.5)
        {
            return Some(self.resume());
        }
        if std::time::Instant::now() >= seek.deadline {
            return Some(ServiceOutcome::Unavailable(format!(
                "Could not confirm resume seek to {:.1} seconds",
                seek.target
            )));
        }
        self.pending_resume_seek = Some(seek);
        None
    }

    pub fn status(&self) -> LocalPlaybackStatus {
        let Some(ref p) = self.player else {
            return LocalPlaybackStatus::default();
        };
        let Ok(sess) = p.PlaybackSession() else {
            return LocalPlaybackStatus::default();
        };
        let st = sess.PlaybackState().unwrap_or(MediaPlaybackState::None);
        let position = sess
            .Position()
            .ok()
            .map(|d| d.Duration.max(0) as f64 / 10_000_000.0);
        let dur = sess
            .NaturalDuration()
            .map(|d| d.Duration.max(0) as f64 / 10_000_000.0)
            .unwrap_or(0.0);
        LocalPlaybackStatus {
            is_playing: st == MediaPlaybackState::Playing,
            is_buffering: matches!(
                st,
                MediaPlaybackState::Opening | MediaPlaybackState::Buffering
            ),
            position_sec: position.unwrap_or(0.0),
            position_valid: position.is_some(),
            duration_sec: dur,
        }
    }
}

impl Drop for MediaFoundationPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Returns the friendly name of the default Windows audio output endpoint via registry lookup
/// (zero extra Cargo features). Falls back to `"System Default"`.
pub fn default_output_device_name() -> String {
    let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
        (unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) })
    else {
        return "System Default".to_owned();
    };
    let Ok(device) = (unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) }) else {
        return "System Default".to_owned();
    };
    let Ok(raw_id) = (unsafe { device.GetId() }) else {
        return "System Default".to_owned();
    };
    let id_str = unsafe { raw_id.to_string() }.unwrap_or_default();
    unsafe {
        CoTaskMemFree(Some(raw_id.0.cast()));
    }
    // Endpoint ID format: `{0.0.0.00000000}.{GUID}`
    let Some(guid) = id_str.split('.').next_back() else {
        return "System Default".to_owned();
    };
    if !guid.starts_with('{') || !guid.ends_with('}') {
        return "System Default".to_owned();
    }
    let subkey = format!(
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\MMDevices\\Audio\\Render\\{guid}\\Properties"
    );
    let sub_w = HSTRING::from(subkey);
    for val_name in [
        "{a45c254e-df1c-4efd-8020-67d146a850e0},14",
        "{a45c254e-df1c-4efd-8020-67d146a850e0},2",
    ] {
        let val_w = HSTRING::from(val_name);
        let mut buf = [0u16; 160];
        let mut cb = (buf.len() * 2) as u32;
        let st = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(sub_w.as_ptr()),
                PCWSTR(val_w.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut cb),
            )
        };
        if st.is_ok() && cb >= 2 {
            let len = (cb as usize / 2).saturating_sub(1);
            let name = String::from_utf16_lossy(&buf[..len]).trim().to_owned();
            if !name.is_empty() {
                return name;
            }
        }
    }
    "System Default".to_owned()
}

fn path_to_file_uri(path: &str) -> String {
    let norm = path.replace('\\', "/");
    let mut encoded = String::with_capacity(norm.len() + 12);
    encoded.push_str("file:///");
    for ch in norm.chars() {
        match ch {
            ' ' => encoded.push_str("%20"),
            '#' => encoded.push_str("%23"),
            '%' => encoded.push_str("%25"),
            '?' => encoded.push_str("%3F"),
            _ => encoded.push(ch),
        }
    }
    encoded
}

impl PlaybackBackend for MediaFoundationPlayer {
    fn load_and_play(&mut self, track: &TrackInfo) -> ServiceOutcome<()> {
        let is_stream = track.source == crate::media::TrackSource::YouTube;
        let uri_str = if is_stream {
            if !crate::media::ytdlp::is_valid_http_url(&track.reference) {
                return ServiceOutcome::Unavailable("Invalid audio stream URL".to_owned());
            }
            track.reference.clone()
        } else {
            if !Path::new(&track.reference).is_file() {
                return ServiceOutcome::Unavailable(format!("File not found: {}", track.title));
            }
            path_to_file_uri(&track.reference)
        };
        let player = match self.ensure_player() {
            ServiceOutcome::Success(p) => p,
            ServiceOutcome::Failure { code, message } => {
                return ServiceOutcome::Failure { code, message };
            }
            _ => return ServiceOutcome::Unavailable("MediaPlayer unavailable".to_owned()),
        };
        let uri = match Uri::CreateUri(&HSTRING::from(uri_str.as_str())) {
            Ok(u) => u,
            Err(err) => {
                return ServiceOutcome::Failure {
                    code: Some(err.code().0),
                    message: if is_stream {
                        "Invalid stream audio URI".to_owned()
                    } else {
                        "Invalid local audio path URI".to_owned()
                    },
                };
            }
        };
        let source = match MediaSource::CreateFromUri(&uri) {
            Ok(s) => s,
            Err(err) => {
                return ServiceOutcome::Failure {
                    code: Some(err.code().0),
                    message: format!("MediaSource error: {}", format_hresult(err.code().0)),
                };
            }
        };
        self.retire_source_events(&player);
        self.pending_resume_seek = None;
        let _ = player.SetAutoPlay(false);
        if let Err(err) = player.SetSource(&source) {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("SetSource failed: {}", format_hresult(err.code().0)),
            };
        }
        self.bind_source_events(&player);
        let _ = player.SetVolume(self.volume_pct.min(100) as f64 / 100.0);
        let _ = player.SetIsMuted(self.muted);
        self.apply_playback_rate(&player);
        if let Err(err) = player.Play() {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("Play failed: {}", format_hresult(err.code().0)),
            };
        }
        self.active_track = Some(track.clone());
        ServiceOutcome::Success(())
    }

    fn pause(&mut self) -> ServiceOutcome<()> {
        let Some(ref p) = self.player else {
            return ServiceOutcome::Unavailable("No active local track".to_owned());
        };
        match p.Pause() {
            Ok(()) => {
                self.pending_resume_seek = None;
                ServiceOutcome::Success(())
            }
            Err(err) => ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("Pause failed: {}", format_hresult(err.code().0)),
            },
        }
    }

    fn resume(&mut self) -> ServiceOutcome<()> {
        let Some(ref p) = self.player else {
            return ServiceOutcome::Unavailable("No active local track".to_owned());
        };
        match p.Play() {
            Ok(()) => ServiceOutcome::Success(()),
            Err(err) => ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("Resume failed: {}", format_hresult(err.code().0)),
            },
        }
    }

    fn seek(&mut self, position_sec: f64) -> ServiceOutcome<()> {
        if !position_sec.is_finite() || position_sec < 0.0 {
            return ServiceOutcome::Unavailable("Invalid seek position".to_owned());
        }
        let Some(ref p) = self.player else {
            return ServiceOutcome::Unavailable("No active local track".to_owned());
        };
        let Ok(sess) = p.PlaybackSession() else {
            return ServiceOutcome::Unavailable("Playback session unavailable".to_owned());
        };
        let ts = TimeSpan {
            Duration: (position_sec * 10_000_000.0).round() as i64,
        };
        match sess.SetPosition(ts) {
            Ok(()) => ServiceOutcome::Success(()),
            Err(err) => ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("Seek failed: {}", format_hresult(err.code().0)),
            },
        }
    }

    fn set_volume(&mut self, volume_pct: u8) -> ServiceOutcome<()> {
        self.volume_pct = volume_pct.min(100);
        if let Some(ref p) = self.player {
            let _ = p.SetVolume(self.volume_pct as f64 / 100.0);
        }
        ServiceOutcome::Success(())
    }
}

/// Safe read-only preview backend that honestly reports playback mutations as `Unavailable`.
#[derive(Debug, Default)]
pub struct PreviewPlaybackBackend;

impl PlaybackBackend for PreviewPlaybackBackend {
    fn load_and_play(&mut self, _track: &TrackInfo) -> ServiceOutcome<()> {
        ServiceOutcome::Unavailable("Preview mode is read-only".to_owned())
    }

    fn pause(&mut self) -> ServiceOutcome<()> {
        ServiceOutcome::Unavailable("Preview mode is read-only".to_owned())
    }

    fn resume(&mut self) -> ServiceOutcome<()> {
        ServiceOutcome::Unavailable("Preview mode is read-only".to_owned())
    }

    fn seek(&mut self, _position_sec: f64) -> ServiceOutcome<()> {
        ServiceOutcome::Unavailable("Preview mode is read-only".to_owned())
    }

    fn set_volume(&mut self, _volume_pct: u8) -> ServiceOutcome<()> {
        ServiceOutcome::Unavailable("Preview mode is read-only".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_windows_paths_into_valid_file_uris() {
        assert_eq!(
            path_to_file_uri(r"C:\Users\Harsh\My Music\Track #1 (100%).mp3"),
            "file:///C:/Users/Harsh/My%20Music/Track%20%231%20(100%25).mp3"
        );
    }
}
