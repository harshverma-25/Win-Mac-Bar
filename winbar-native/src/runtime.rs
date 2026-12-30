//! Unified WinBar V3 `AppRuntime`: single-process ownership of config, theme, live services,
//! shared `BrightnessWorker`, media state, and isolated fast/slow bounded background telemetry.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::config::ConfigStore;
use crate::config::schema::{BarStyle, ConfigThemeMode, WinBarConfig};
use crate::media::{MediaSnapshot, SharedMediaState};
use crate::platform::com::ApartmentGuard;
use crate::services::ServiceOutcome;
use crate::services::active_app::{ActiveAppSnapshot, query_active_app};
use crate::services::audio::{AudioSnapshot, query_master_audio};
use crate::services::battery::{BatterySnapshot, query_battery};
use crate::services::brightness::BrightnessWorker;
use crate::services::privacy::{PrivacySnapshot, query_privacy_indicators};
use crate::services::radio::{RadioStateKind, query_bluetooth_radio_state, query_wifi_radio_state};
use crate::services::stats::{CpuSampler, SystemStatsSnapshot, query_system_stats};
use crate::services::theme_probe::{SystemThemeSnapshot, query_system_theme};
use crate::services::wifi::{WifiSnapshot, query_wifi_snapshot};
use crate::theme::tokens::{
    SemanticTokens, ThemeMode, ThemePresetId, build_tokens, parse_hex_rgb, read_system_accent,
    system_high_contrast,
};
use crate::widgets::clock::{SimpleDate, day_of_week_sun0, month_short, weekday_short};

/// Window message posted when background telemetry refreshes finish.
pub const WM_APP_RUNTIME_UPDATE: u32 = WM_APP + 101;
const RUNTIME_CHANNEL_CAP: usize = 16;

/// Live snapshot delivered asynchronously from isolated fast & slow background workers.
#[derive(Debug, Clone)]
pub enum RuntimeUpdate {
    Fast {
        stats: ServiceOutcome<SystemStatsSnapshot>,
        stats_is_new: bool,
        battery: ServiceOutcome<BatterySnapshot>,
        audio: ServiceOutcome<AudioSnapshot>,
        active_app: ServiceOutcome<ActiveAppSnapshot>,
        privacy: ServiceOutcome<PrivacySnapshot>,
        theme: ServiceOutcome<SystemThemeSnapshot>,
    },
    Slow {
        wifi: ServiceOutcome<WifiSnapshot>,
        wifi_radio: ServiceOutcome<RadioStateKind>,
        bt_radio: ServiceOutcome<RadioStateKind>,
        bt_connected_count: u32,
        media: ServiceOutcome<MediaSnapshot>,
    },
    Brightness(ServiceOutcome<u8>),
}

/// Complete UI-thread-owned runtime state shared by the top bar, popups, and Settings.
pub struct AppRuntime {
    pub data_dir: PathBuf,
    pub store: ConfigStore,
    pub battery: ServiceOutcome<BatterySnapshot>,
    pub stats: ServiceOutcome<SystemStatsSnapshot>,
    pub stats_seq: u64,
    pub active_app: ServiceOutcome<ActiveAppSnapshot>,
    pub privacy: ServiceOutcome<PrivacySnapshot>,
    pub theme: ServiceOutcome<SystemThemeSnapshot>,
    pub wifi: ServiceOutcome<WifiSnapshot>,
    pub wifi_radio: ServiceOutcome<RadioStateKind>,
    pub bt_radio: ServiceOutcome<RadioStateKind>,
    pub bt_connected_count: u32,
    pub audio: ServiceOutcome<AudioSnapshot>,
    pub brightness: ServiceOutcome<u8>,
    pub media: SharedMediaState,
    pub brightness_worker: Arc<Mutex<BrightnessWorker>>,
    pub rx: mpsc::Receiver<RuntimeUpdate>,
    tx: mpsc::SyncSender<RuntimeUpdate>,
    cancel: Arc<AtomicBool>,
    fast_done: Arc<(Mutex<bool>, Condvar)>,
    slow_done: Arc<(Mutex<bool>, Condvar)>,
    fast_worker: Option<JoinHandle<()>>,
    slow_worker: Option<JoinHandle<()>>,
    shutdown_called: bool,
    pub bar_style_override: Option<BarStyle>,
    pub theme_mode_override: Option<ThemeMode>,
    cached_accent: Option<(bool, crate::render::glass::Rgba)>,
    cached_high_contrast: Option<bool>,
    pub user_initials: String,
    pub user_name: String,
}

impl AppRuntime {
    /// Creates the unified runtime from an isolated dev directory (`~/.winbar-v3-dev/`).
    /// Defers COM/WinRT/WLAN/WMI queries to background workers so startup never blocks the UI thread.
    pub fn new(data_dir: PathBuf, bar_style_override: Option<BarStyle>) -> Self {
        let store = ConfigStore::load_from_dir(&data_dir);
        let (tx, rx) = mpsc::sync_channel(RUNTIME_CHANNEL_CAP);
        let cancel = Arc::new(AtomicBool::new(false));
        let user_name = std::env::var("USERNAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "User".to_owned());
        let user_initials: String = user_name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();

        // Only cheap local non-COM snapshots run synchronously for immediate first paint.
        let mut cpu = CpuSampler::default();
        let stats = query_system_stats(&mut cpu, "C:\\");
        let battery = query_battery();
        let active_app = query_active_app();
        let privacy = query_privacy_indicators();
        let theme = query_system_theme();
        let brightness_worker = Arc::new(Mutex::new(BrightnessWorker::new()));

        Self {
            data_dir,
            store,
            battery,
            stats,
            stats_seq: 1,
            active_app,
            privacy,
            theme,
            wifi: ServiceOutcome::Pending,
            wifi_radio: ServiceOutcome::Pending,
            bt_radio: ServiceOutcome::Pending,
            bt_connected_count: 0,
            audio: ServiceOutcome::Pending,
            brightness: ServiceOutcome::Pending,
            media: SharedMediaState::default(),
            brightness_worker,
            rx,
            tx,
            cancel,
            fast_done: Arc::new((Mutex::new(false), Condvar::new())),
            slow_done: Arc::new((Mutex::new(false), Condvar::new())),
            fast_worker: None,
            slow_worker: None,
            shutdown_called: false,
            bar_style_override,
            theme_mode_override: None,
            cached_accent: None,
            cached_high_contrast: None,
            user_initials: if user_initials.is_empty() {
                "U".to_owned()
            } else {
                user_initials
            },
            user_name,
        }
    }

    pub fn config(&self) -> &WinBarConfig {
        self.store.config()
    }

    pub fn effective_bar_style(&self) -> BarStyle {
        self.bar_style_override.unwrap_or(self.config().bar_style)
    }

    /// Invalidates cached OS accent and High Contrast probes (called on `WM_SETTINGCHANGE`).
    pub fn invalidate_theme_cache(&mut self) {
        self.cached_accent = None;
        self.cached_high_contrast = None;
    }

    /// Re-probes OS theme, accent, and High Contrast immediately (zero 4s lag on `WM_SETTINGCHANGE`).
    pub fn refresh_os_theme_now(&mut self) {
        self.theme = query_system_theme();
        self.invalidate_theme_cache();
    }

    /// Resolves semantic V2-parity theme tokens using cached OS accent & High Contrast probes
    /// (eliminating fresh `UISettings::new()` / `AccessibilitySettings::new()` on every paint).
    pub fn tokens(&mut self) -> SemanticTokens {
        let (preset_raw, theme_mode, accent_raw) = {
            let cfg = self.config();
            (cfg.preset.clone(), cfg.theme_mode, cfg.accent_color.clone())
        };
        let preset = ThemePresetId::parse(&preset_raw).unwrap_or(ThemePresetId::AdaptiveGlass);
        let mode = self.theme_mode_override.unwrap_or(match theme_mode {
            ConfigThemeMode::Auto => ThemeMode::Auto,
            ConfigThemeMode::Dark => ThemeMode::Dark,
            ConfigThemeMode::Light => ThemeMode::Light,
        });
        let sys_dark = self.theme.ok_ref().map(|t| t.system_dark).unwrap_or(true);
        let hc = match self.cached_high_contrast {
            Some(v) => v,
            None => {
                let v = system_high_contrast();
                self.cached_high_contrast = Some(v);
                v
            }
        };
        let accent = if accent_raw.eq_ignore_ascii_case("system") {
            let cached = match self.cached_accent {
                Some((d, c)) if d == sys_dark => c,
                _ => {
                    let c = read_system_accent(sys_dark);
                    self.cached_accent = Some((sys_dark, c));
                    c
                }
            };
            Some(cached)
        } else {
            parse_hex_rgb(&accent_raw)
        };
        build_tokens(preset, mode, accent, sys_dark, hc)
    }

    /// Formats the centered clock pill as `(time_part, date_part)` matching V2 `_update_clock`.
    pub fn clock_parts(&self) -> (String, String) {
        let cfg = self.config();
        let lt = unsafe { GetLocalTime() };
        let date = SimpleDate {
            year: lt.wYear as i32,
            month: lt.wMonth as u32,
            day: lt.wDay as u32,
        };
        let time_str = if cfg.clock_24h {
            if cfg.clock_show_seconds {
                format!("{:02}:{:02}:{:02}", lt.wHour, lt.wMinute, lt.wSecond)
            } else {
                format!("{:02}:{:02}", lt.wHour, lt.wMinute)
            }
        } else {
            let (h12, ampm) = match lt.wHour {
                0 => (12, "AM"),
                1..=11 => (lt.wHour, "AM"),
                12 => (12, "PM"),
                _ => (lt.wHour - 12, "PM"),
            };
            if cfg.clock_show_seconds {
                format!("{h12}:{:02}:{:02} {ampm}", lt.wMinute, lt.wSecond)
            } else {
                format!("{h12}:{:02} {ampm}", lt.wMinute)
            }
        };

        let dow = weekday_short(day_of_week_sun0(date.year, date.month, date.day));
        let mon = month_short(date.month);
        let date_str = match (cfg.clock_show_weekday, cfg.clock_show_date) {
            (true, true) => format!("{dow}, {} {mon}", date.day),
            (true, false) => dow.to_owned(),
            (false, true) => format!("{} {mon}", date.day),
            (false, false) => String::new(),
        };
        (time_str, date_str)
    }

    /// Starts isolated fast (local telemetry) and slow (WinRT/WLAN/WMI) background workers.
    /// A stalled radio/SMTC/WMI call never freezes CPU, RAM, battery, audio, or active app.
    pub fn start_scheduler(&mut self, notify_hwnd: HWND) {
        if self.fast_worker.is_none() {
            let tx = self.tx.clone();
            let cancel = Arc::clone(&self.cancel);
            let done = Arc::clone(&self.fast_done);
            let hwnd_raw = notify_hwnd.0 as isize;
            match thread::Builder::new()
                .name("winbar-v3-fast-telemetry".to_owned())
                .spawn(move || {
                    struct DoneFlag(Arc<(Mutex<bool>, Condvar)>);
                    impl Drop for DoneFlag {
                        fn drop(&mut self) {
                            let (l, cv) = &*self.0;
                            *l.lock().unwrap_or_else(|p| p.into_inner()) = true;
                            cv.notify_all();
                        }
                    }
                    let _done = DoneFlag(done);
                    let _apt = match ApartmentGuard::init_sta("fast-telemetry") {
                        Ok(g) => Some(g),
                        Err(err) => {
                            tracing::warn!(error = %err, "Fast telemetry STA init failed");
                            None
                        }
                    };
                    let mut cpu = CpuSampler::default();
                    let mut cached_stats = query_system_stats(&mut cpu, "C:\\");
                    let mut tick: u64 = 0;
                    while !cancel.load(Ordering::Acquire) {
                        // Sample CPU/RAM/GPU/Disk at Windows Task Manager's calm 1.0s cadence
                        // while keeping active app, audio, battery, and theme responsive at 500ms.
                        let stats_is_new = tick.is_multiple_of(2);
                        if stats_is_new {
                            cached_stats = query_system_stats(&mut cpu, "C:\\");
                        }
                        tick = tick.wrapping_add(1);
                        let fast = RuntimeUpdate::Fast {
                            stats: cached_stats.clone(),
                            stats_is_new,
                            battery: query_battery(),
                            audio: query_master_audio(),
                            active_app: query_active_app(),
                            privacy: query_privacy_indicators(),
                            theme: query_system_theme(),
                        };
                        let _ = tx.try_send(fast);
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(hwnd_raw as *mut _)),
                                WM_APP_RUNTIME_UPDATE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                        for _ in 0..10 {
                            if cancel.load(Ordering::Acquire) {
                                return;
                            }
                            thread::sleep(Duration::from_millis(50));
                        }
                    }
                }) {
                Ok(h) => self.fast_worker = Some(h),
                Err(err) => tracing::error!(error = %err, "Failed to spawn fast telemetry worker"),
            }
        }

        if self.slow_worker.is_none() {
            // Wire verified WMI brightness write readback/error straight into RuntimeUpdate.
            let cb_tx = self.tx.clone();
            let cb_hwnd_raw = notify_hwnd.0 as isize;
            if let Ok(bw) = self.brightness_worker.lock() {
                bw.set_write_callback(Arc::new(move |outcome| {
                    let _ = cb_tx.try_send(RuntimeUpdate::Brightness(outcome));
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(cb_hwnd_raw as *mut _)),
                            WM_APP_RUNTIME_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }));
            }
            let tx = self.tx.clone();
            let cancel = Arc::clone(&self.cancel);
            let done = Arc::clone(&self.slow_done);
            let br_worker = Arc::clone(&self.brightness_worker);
            let hwnd_raw = notify_hwnd.0 as isize;
            match thread::Builder::new()
                .name("winbar-v3-slow-services".to_owned())
                .spawn(move || {
                    struct DoneFlag(Arc<(Mutex<bool>, Condvar)>);
                    impl Drop for DoneFlag {
                        fn drop(&mut self) {
                            let (l, cv) = &*self.0;
                            *l.lock().unwrap_or_else(|p| p.into_inner()) = true;
                            cv.notify_all();
                        }
                    }
                    let _done = DoneFlag(done);
                    let _apt = match ApartmentGuard::init_sta("slow-services") {
                        Ok(g) => Some(g),
                        Err(err) => {
                            tracing::warn!(error = %err, "Slow services STA init failed");
                            None
                        }
                    };
                    let mut queried_brightness = false;
                    while !cancel.load(Ordering::Acquire) {
                        if !queried_brightness {
                            let br = br_worker.lock().unwrap_or_else(|p| p.into_inner()).get();
                            if !matches!(br, ServiceOutcome::Pending) {
                                queried_brightness = true;
                            }
                            let _ = tx.try_send(RuntimeUpdate::Brightness(br));
                            unsafe {
                                let _ = PostMessageW(
                                    Some(HWND(hwnd_raw as *mut _)),
                                    WM_APP_RUNTIME_UPDATE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                            if cancel.load(Ordering::Acquire) {
                                return;
                            }
                        }
                        let slow = RuntimeUpdate::Slow {
                            wifi: query_wifi_snapshot(),
                            wifi_radio: query_wifi_radio_state(),
                            bt_radio: query_bluetooth_radio_state(),
                            bt_connected_count:
                                crate::services::radio::query_bluetooth_connected_count(),
                            // SMTC is owned exclusively by `winbar-v3-smtc-mta` (with CoreAudio fallback)
                            // so this STA thread never floods or stalls on `NPSMSvc`.
                            media: ServiceOutcome::Pending,
                        };
                        let _ = tx.try_send(slow);
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(hwnd_raw as *mut _)),
                                WM_APP_RUNTIME_UPDATE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                        for _ in 0..80 {
                            if cancel.load(Ordering::Acquire) {
                                return;
                            }
                            thread::sleep(Duration::from_millis(50));
                        }
                    }
                }) {
                Ok(h) => self.slow_worker = Some(h),
                Err(err) => tracing::error!(error = %err, "Failed to spawn slow services worker"),
            }
        }
    }

    /// Drains all pending background snapshots on the UI thread; returns `true` only when
    /// visible telemetry actually changed (avoiding needless GPU repaints every 500 ms).
    pub fn drain_updates(&mut self) -> bool {
        let mut changed = false;
        while let Ok(upd) = self.rx.try_recv() {
            match upd {
                RuntimeUpdate::Fast {
                    stats,
                    stats_is_new,
                    battery,
                    audio,
                    active_app,
                    privacy,
                    theme,
                } => {
                    let stats_diff = stats_is_new
                        && (self
                            .stats
                            .ok_ref()
                            .map(|s| (s.cpu_pct, s.ram_pct, s.gpu_pct, s.disk_active_pct))
                            != stats
                                .ok_ref()
                                .map(|s| (s.cpu_pct, s.ram_pct, s.gpu_pct, s.disk_active_pct)));
                    if stats_is_new {
                        self.stats_seq = self.stats_seq.wrapping_add(1);
                        self.stats = stats;
                    }
                    let bat_diff = self
                        .battery
                        .ok_ref()
                        .map(|b| (b.percent, b.charging, b.plugged_in))
                        != battery
                            .ok_ref()
                            .map(|b| (b.percent, b.charging, b.plugged_in));
                    let audio_diff = self.audio.ok_ref().map(|a| (a.volume_pct, a.muted))
                        != audio.ok_ref().map(|a| (a.volume_pct, a.muted));
                    let is_self_focus = matches!(
                        &active_app,
                        ServiceOutcome::Unavailable(msg) if msg == "Self window focused"
                    );
                    let app_diff = !is_self_focus
                        && self.active_app.ok_ref().map(|a| a.app_name.as_str())
                            != active_app.ok_ref().map(|a| a.app_name.as_str());
                    let priv_diff = self.privacy.ok_ref().map(|p| (p.mic_active, p.cam_active))
                        != privacy.ok_ref().map(|p| (p.mic_active, p.cam_active));
                    let theme_diff = self
                        .theme
                        .ok_ref()
                        .map(|t| (t.system_dark, t.transparency_on))
                        != theme.ok_ref().map(|t| (t.system_dark, t.transparency_on));
                    self.battery = battery;
                    self.audio = audio;
                    if !is_self_focus {
                        self.active_app = active_app;
                    }
                    self.privacy = privacy;
                    self.theme = theme;
                    if let Some(a) = self.audio.ok_ref()
                        && !self.media.local_active
                    {
                        self.media.volume_pct = a.volume_pct;
                    }
                    if theme_diff {
                        self.invalidate_theme_cache();
                    }
                    if stats_diff || bat_diff || audio_diff || app_diff || priv_diff || theme_diff {
                        changed = true;
                    }
                }
                RuntimeUpdate::Slow {
                    wifi,
                    wifi_radio,
                    bt_radio,
                    bt_connected_count,
                    media,
                } => {
                    let bt_conn_diff = self.bt_connected_count != bt_connected_count;
                    self.bt_connected_count = bt_connected_count;
                    let wifi_diff = self
                        .wifi
                        .ok_ref()
                        .map(|w| (w.connected, w.signal, w.ssid.as_str()))
                        != wifi
                            .ok_ref()
                            .map(|w| (w.connected, w.signal, w.ssid.as_str()));
                    let wifi_r_diff = self.wifi_radio.ok_ref() != wifi_radio.ok_ref();
                    let bt_diff = self.bt_radio.ok_ref() != bt_radio.ok_ref();
                    let mut media_diff = false;
                    self.wifi = wifi;
                    self.wifi_radio = wifi_radio;
                    self.bt_radio = bt_radio;
                    if let Some(m) = media.ok_ref() {
                        let smtc_key = format!("{}::{}", m.app_id, m.title);
                        let blocked_by_dismiss =
                            if let Some(ref dis) = self.media.dismissed_smtc_key {
                                if dis == &smtc_key && !m.is_playing {
                                    true
                                } else {
                                    self.media.dismissed_smtc_key = None;
                                    false
                                }
                            } else {
                                false
                            };
                        // Protect active local/YouTube playback from self-SMTC or idle external polls.
                        if !blocked_by_dismiss
                            && should_apply_smtc_update_for(
                                self.media.local_active,
                                m.is_playing,
                                &m.app_id,
                            )
                        {
                            let same_track = m.app_id == self.media.snapshot.app_id
                                && m.title == self.media.snapshot.title;
                            media_diff = m.has_session != self.media.snapshot.has_session
                                || m.is_playing != self.media.snapshot.is_playing
                                || m.title != self.media.snapshot.title
                                || m.artist != self.media.snapshot.artist
                                || m.app_name != self.media.snapshot.app_name;
                            let prev_thumb = if same_track {
                                self.media.snapshot.thumb_bytes.clone()
                            } else {
                                None
                            };
                            if self.media.local_active && m.is_playing {
                                self.media.local_active = false;
                            }
                            self.media.snapshot = m.clone();
                            self.media.snapshot.thumb_bytes = prev_thumb;
                        }
                    }
                    if wifi_diff || wifi_r_diff || bt_diff || bt_conn_diff || media_diff {
                        changed = true;
                    }
                }
                RuntimeUpdate::Brightness(br) => {
                    let diff = self.brightness != br;
                    self.brightness = br;
                    if diff {
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// Stops background threads with bounded timeouts and shuts down `BrightnessWorker` cleanly.
    pub fn shutdown(&mut self) {
        if self.shutdown_called {
            return;
        }
        self.shutdown_called = true;
        self.cancel.store(true, Ordering::Release);
        Self::join_bounded(&mut self.fast_worker, &self.fast_done, "fast-telemetry");
        Self::join_bounded(&mut self.slow_worker, &self.slow_done, "slow-services");
        if let Ok(mut bw) = self.brightness_worker.lock() {
            bw.shutdown();
        }
    }

    fn join_bounded(
        handle: &mut Option<JoinHandle<()>>,
        done: &Arc<(Mutex<bool>, Condvar)>,
        label: &str,
    ) {
        let Some(h) = handle.take() else {
            return;
        };
        let (lock, cv) = &**done;
        let guard = lock.lock().unwrap_or_else(|p| p.into_inner());
        let (guard, to) = cv
            .wait_timeout_while(guard, Duration::from_millis(500), |d| !*d)
            .unwrap_or_else(|p| p.into_inner());
        let finished = *guard;
        drop(guard);
        if finished {
            let _ = h.join();
        } else if to.timed_out() {
            tracing::warn!(
                worker = label,
                "Worker did not exit within 500 ms; detaching"
            );
            drop(h);
        }
    }
}

/// Returns `true` when an incoming SMTC snapshot may update `media.snapshot`.
/// Active local playback is preserved unless a *non-WinBar* external SMTC session begins playing.
pub fn should_apply_smtc_update(local_active: bool, smtc_is_playing: bool) -> bool {
    !local_active || smtc_is_playing
}

/// Same guard as `should_apply_smtc_update`, also rejecting WinBar's own Media Foundation SMTC session.
pub fn should_apply_smtc_update_for(
    local_active: bool,
    smtc_is_playing: bool,
    app_id: &str,
) -> bool {
    if crate::media::smtc::is_own_winbar_session(app_id) {
        return false;
    }
    should_apply_smtc_update(local_active, smtc_is_playing)
}

impl Drop for AppRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_parts_respects_all_config_flags() {
        let dir = std::env::temp_dir().join(format!("winbar_v3_rt_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut rt = AppRuntime::new(dir.clone(), None);
        let (t, d) = rt.clock_parts();
        assert!(!t.is_empty());
        assert!(!d.is_empty()); // Default has weekday + date enabled
        let tok = rt.tokens();
        let expected_bg = if tok.is_dark {
            (10, 12, 20)
        } else {
            (243, 243, 243)
        };
        assert_eq!(tok.bar_bg_rgb, expected_bg);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn smtc_update_does_not_clobber_active_local_playback() {
        assert!(should_apply_smtc_update(false, false));
        assert!(should_apply_smtc_update(false, true));
        assert!(!should_apply_smtc_update(true, false));
        assert!(should_apply_smtc_update(true, true));
        assert!(!should_apply_smtc_update_for(
            false,
            true,
            "H:\\Project\\WinBar\\winbar-native\\target\\release\\winbar-native.exe"
        ));
        assert!(!should_apply_smtc_update_for(
            true,
            true,
            "winbar-native.exe"
        ));
        assert!(should_apply_smtc_update_for(
            true,
            true,
            "SpotifyAB.SpotifyMusic"
        ));
    }
}
