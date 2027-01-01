//! Native WinRT SMTC (`GlobalSystemMediaTransportControlsSessionManager`) service.
//!
//! Zero PowerShell, zero synthetic media keys, and zero playback mutations during automated probes.

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::HSTRING;

use std::time::Duration;

use crate::await_winrt_op;
use crate::error::format_hresult;
use crate::media::{MediaSessionInfo, MediaSnapshot, TrackSource, format_app_name};
use crate::services::ServiceOutcome;

const SMTC_TIMEOUT: Duration = Duration::from_secs(4);

fn request_manager()
-> std::result::Result<GlobalSystemMediaTransportControlsSessionManager, ServiceOutcome<()>> {
    let op = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().map_err(|err| {
        ServiceOutcome::Unavailable(format!(
            "SMTC RequestAsync failed: {}",
            format_hresult(err.code().0)
        ))
    })?;
    await_winrt_op!(op, SMTC_TIMEOUT)
}

/// Returns `true` if `app_id` belongs to WinBar's own built-in Media Foundation player.
pub fn is_own_winbar_session(app_id: &str) -> bool {
    let low = app_id.to_ascii_lowercase();
    low.contains("winbar-native")
        || low.contains("winbar.youtube")
        || low.contains("winbar.local")
        || low.ends_with("winbar.exe")
        || low.rsplit(['\\', '/']).next() == Some("infinitybar.exe")
}

/// Pure priority selector for external SMTC sessions.
/// Each tuple is `(is_preferred, is_playing, is_current, has_title)`.
/// Priority:
/// 1. User-preferred session if actively playing (or if no other external session is playing)
/// 2. Any actively **Playing** external session (so playing Brave/YouTube beats paused VLC!)
/// 3. Windows' `GetCurrentSession()` (non-WinBar)
/// 4. First external session with a non-empty title, else index 0.
pub fn select_best_session_index(candidates: &[(bool, bool, bool, bool)]) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }
    if let Some(i) = candidates.iter().position(|c| c.0 && c.1) {
        return Some(i);
    }
    if let Some(i) = candidates.iter().position(|c| c.1) {
        return Some(i);
    }
    if let Some(i) = candidates.iter().position(|c| c.0) {
        return Some(i);
    }
    if let Some(i) = candidates.iter().position(|c| c.2) {
        return Some(i);
    }
    candidates.iter().position(|c| c.3).or(Some(0))
}

fn find_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    preferred_app_id: Option<&str>,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    let cur_id = manager
        .GetCurrentSession()
        .ok()
        .and_then(|c| c.SourceAppUserModelId().ok())
        .map(|s| s.to_string_lossy())
        .filter(|id| !is_own_winbar_session(id));

    let pref = preferred_app_id.filter(|s| !s.is_empty() && !is_own_winbar_session(s));

    let mut ext_sessions = Vec::new();
    let mut meta = Vec::new();
    if let Ok(list) = manager.GetSessions()
        && let Ok(count) = list.Size()
    {
        for i in 0..count {
            let Ok(sess) = list.GetAt(i) else {
                continue;
            };
            let Ok(raw) = sess.SourceAppUserModelId() else {
                continue;
            };
            let app_id = raw.to_string_lossy();
            if is_own_winbar_session(&app_id) {
                continue;
            }
            let status = sess
                .GetPlaybackInfo()
                .and_then(|pi| pi.PlaybackStatus())
                .ok();
            // Skip explicitly closed sessions so dead tabs never shadow live playback.
            if status == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed) {
                continue;
            }
            let is_playing =
                status == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
            let is_preferred = pref.is_some_and(|p| app_id.eq_ignore_ascii_case(p));
            let is_current = cur_id
                .as_deref()
                .is_some_and(|c| app_id.eq_ignore_ascii_case(c));
            let has_title = sess
                .TryGetMediaPropertiesAsync()
                .ok()
                .and_then(|op| await_winrt_op!(op, Duration::from_millis(600)).ok())
                .and_then(|p| p.Title().ok())
                .is_some_and(|t| !t.to_string_lossy().trim().is_empty());
            ext_sessions.push(sess);
            meta.push((is_preferred, is_playing, is_current, has_title));
        }
    }

    if let Some(idx) = select_best_session_index(&meta) {
        return ext_sessions.into_iter().nth(idx);
    }

    if let Ok(cur) = manager.GetCurrentSession() {
        let is_self = cur
            .SourceAppUserModelId()
            .map(|s| is_own_winbar_session(&s.to_string_lossy()))
            .unwrap_or(false);
        if !is_self {
            return Some(cur);
        }
    }
    None
}

/// Queries the active Windows SMTC session and available session list without mutating playback.
pub fn query_smtc_snapshot() -> ServiceOutcome<MediaSnapshot> {
    query_smtc_snapshot_for(None)
}

/// Queries using an already-acquired `GlobalSystemMediaTransportControlsSessionManager` (fast `<1 ms`).
pub fn query_smtc_snapshot_with_manager(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    preferred_app_id: Option<&str>,
) -> ServiceOutcome<MediaSnapshot> {
    let mut sessions = Vec::new();
    if let Ok(list) = manager.GetSessions()
        && let Ok(count) = list.Size()
    {
        for i in 0..count {
            if let Ok(sess) = list.GetAt(i)
                && let Ok(raw_id) = sess.SourceAppUserModelId()
            {
                let app_id = raw_id.to_string_lossy();
                if is_own_winbar_session(&app_id) {
                    continue;
                }
                let app_name = format_app_name(&app_id);
                sessions.push(MediaSessionInfo { app_id, app_name });
            }
        }
    }

    let Some(current) = find_session(manager, preferred_app_id) else {
        return ServiceOutcome::Success(MediaSnapshot {
            has_session: false,
            sessions,
            ..Default::default()
        });
    };

    let app_id = current
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let app_name = format_app_name(&app_id);
    let source = if app_name.eq_ignore_ascii_case("YouTube") {
        TrackSource::YouTube
    } else {
        TrackSource::Smtc
    };

    let is_playing = current
        .GetPlaybackInfo()
        .and_then(|pi| pi.PlaybackStatus())
        .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);

    let (title, artist, album, has_art) = current
        .TryGetMediaPropertiesAsync()
        .ok()
        .and_then(|op| await_winrt_op!(op, SMTC_TIMEOUT).ok())
        .map(|props| {
            let t = props
                .Title()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default();
            let a = props
                .Artist()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default();
            let al = props
                .AlbumTitle()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default();
            let art = props.Thumbnail().is_ok();
            (t, a, al, art)
        })
        .unwrap_or_default();

    let (position_sec, duration_sec) = current
        .GetTimelineProperties()
        .map(|tl| {
            // `TimeSpan.Duration` is in 100 ns ticks.
            let pos = tl
                .Position()
                .map(|d| d.Duration.max(0) as f64 / 10_000_000.0)
                .unwrap_or(0.0);
            let end = tl
                .EndTime()
                .map(|d| d.Duration.max(0) as f64 / 10_000_000.0)
                .unwrap_or(0.0);
            (pos, end)
        })
        .unwrap_or((0.0, 0.0));

    ServiceOutcome::Success(MediaSnapshot {
        has_session: true,
        app_id,
        app_name,
        source,
        title,
        artist,
        album,
        is_playing,
        is_loading: false,
        position_sec,
        duration_sec,
        has_art,
        thumb_bytes: None,
        sessions,
        error_message: None,
    })
}

/// Acquires the SMTC session manager once for a long-lived MTA worker thread.
/// Logs `WARN` only once per outage transition to avoid spamming logs when `NPSMSvc` hangs.
pub fn request_smtc_manager() -> Option<GlobalSystemMediaTransportControlsSessionManager> {
    static SMTC_OUTAGE_LOGGED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    match request_manager() {
        Ok(m) => {
            if SMTC_OUTAGE_LOGGED.swap(false, std::sync::atomic::Ordering::Relaxed) {
                tracing::info!("SMTC session manager recovered");
            }
            Some(m)
        }
        Err(other) => {
            if !SMTC_OUTAGE_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                tracing::warn!(outcome = %other.user_message(), "SMTC RequestAsync failed (using CoreAudio fallback; further retries logged at debug)");
            } else {
                tracing::debug!(outcome = %other.user_message(), "SMTC RequestAsync still failing");
            }
            None
        }
    }
}

/// Queries the preferred SMTC session (falling back to any Playing external session) without mutating playback.
pub fn query_smtc_snapshot_for(preferred_app_id: Option<&str>) -> ServiceOutcome<MediaSnapshot> {
    let manager = match request_manager() {
        Ok(m) => m,
        Err(ServiceOutcome::Unavailable(msg)) => return ServiceOutcome::Unavailable(msg),
        Err(_) => return ServiceOutcome::Unavailable("SMTC unavailable".to_owned()),
    };
    query_smtc_snapshot_with_manager(&manager, preferred_app_id)
}

/// Reads raw encoded thumbnail bytes (capped at 2 MB) from the active SMTC session.
pub fn read_smtc_thumbnail_bytes(preferred_app_id: Option<&str>) -> Option<Vec<u8>> {
    let manager = request_manager().ok()?;
    let sess = find_session(&manager, preferred_app_id)?;
    let props_op = sess.TryGetMediaPropertiesAsync().ok()?;
    let props = await_winrt_op!(props_op, SMTC_TIMEOUT).ok()?;
    let thumb = props.Thumbnail().ok()?;
    let stream_op = thumb.OpenReadAsync().ok()?;
    let stream = await_winrt_op!(stream_op, SMTC_TIMEOUT).ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 2 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let load_op = reader.LoadAsync(size as u32).ok()?;
    let loaded = await_winrt_op!(load_op, SMTC_TIMEOUT).ok()?;
    if loaded == 0 {
        return None;
    }
    let mut buf = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(buf)
}

/// Toggles Play/Pause on the active or preferred SMTC session (falls back to `VK_MEDIA_PLAY_PAUSE`).
pub fn smtc_play_pause(preferred_app_id: Option<&str>) -> ServiceOutcome<bool> {
    let fallback = || {
        if crate::media::audio_fallback::send_media_play_pause() {
            ServiceOutcome::Success(true)
        } else {
            ServiceOutcome::Unavailable("No active media session".to_owned())
        }
    };
    if preferred_app_id.is_some_and(|s| s.starts_with("audio-fallback:")) {
        return fallback();
    }
    let manager = match request_manager() {
        Ok(m) => m,
        Err(_) => return fallback(),
    };
    let Some(sess) = find_session(&manager, preferred_app_id) else {
        return fallback();
    };
    let op = match sess.TryTogglePlayPauseAsync() {
        Ok(o) => o,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("Play/Pause failed: {}", format_hresult(err.code().0)),
            };
        }
    };
    match await_winrt_op!(op, SMTC_TIMEOUT) {
        Ok(ok) => ServiceOutcome::Success(ok),
        Err(ServiceOutcome::Timeout) => ServiceOutcome::Timeout,
        Err(ServiceOutcome::Cancelled) => ServiceOutcome::Cancelled,
        Err(ServiceOutcome::Failure { code, message }) => ServiceOutcome::Failure { code, message },
        Err(other) => ServiceOutcome::Unavailable(other.user_message()),
    }
}

/// Skips to the previous track on the active or preferred SMTC session (falls back to `VK_MEDIA_PREV_TRACK`).
pub fn smtc_prev(preferred_app_id: Option<&str>) -> ServiceOutcome<bool> {
    let fallback = || {
        if crate::media::audio_fallback::send_media_prev() {
            ServiceOutcome::Success(true)
        } else {
            ServiceOutcome::Unavailable("No active media session".to_owned())
        }
    };
    if preferred_app_id.is_some_and(|s| s.starts_with("audio-fallback:")) {
        return fallback();
    }
    let manager = match request_manager() {
        Ok(m) => m,
        Err(_) => return fallback(),
    };
    let Some(sess) = find_session(&manager, preferred_app_id) else {
        return fallback();
    };
    let op = match sess.TrySkipPreviousAsync() {
        Ok(o) => o,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("Previous track failed: {}", format_hresult(err.code().0)),
            };
        }
    };
    match await_winrt_op!(op, SMTC_TIMEOUT) {
        Ok(ok) => ServiceOutcome::Success(ok),
        Err(ServiceOutcome::Timeout) => ServiceOutcome::Timeout,
        Err(ServiceOutcome::Cancelled) => ServiceOutcome::Cancelled,
        Err(ServiceOutcome::Failure { code, message }) => ServiceOutcome::Failure { code, message },
        Err(other) => ServiceOutcome::Unavailable(other.user_message()),
    }
}

/// Skips to the next track on the active or preferred SMTC session (falls back to `VK_MEDIA_NEXT_TRACK`).
pub fn smtc_next(preferred_app_id: Option<&str>) -> ServiceOutcome<bool> {
    let fallback = || {
        if crate::media::audio_fallback::send_media_next() {
            ServiceOutcome::Success(true)
        } else {
            ServiceOutcome::Unavailable("No active media session".to_owned())
        }
    };
    if preferred_app_id.is_some_and(|s| s.starts_with("audio-fallback:")) {
        return fallback();
    }
    let manager = match request_manager() {
        Ok(m) => m,
        Err(_) => return fallback(),
    };
    let Some(sess) = find_session(&manager, preferred_app_id) else {
        return fallback();
    };
    let op = match sess.TrySkipNextAsync() {
        Ok(o) => o,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("Next track failed: {}", format_hresult(err.code().0)),
            };
        }
    };
    match await_winrt_op!(op, SMTC_TIMEOUT) {
        Ok(ok) => ServiceOutcome::Success(ok),
        Err(ServiceOutcome::Timeout) => ServiceOutcome::Timeout,
        Err(ServiceOutcome::Cancelled) => ServiceOutcome::Cancelled,
        Err(ServiceOutcome::Failure { code, message }) => ServiceOutcome::Failure { code, message },
        Err(other) => ServiceOutcome::Unavailable(other.user_message()),
    }
}

/// Seeks the active or preferred SMTC session to `position_sec`.
pub fn smtc_seek(preferred_app_id: Option<&str>, position_sec: f64) -> ServiceOutcome<bool> {
    if !position_sec.is_finite() || position_sec < 0.0 {
        return ServiceOutcome::Unavailable("Invalid seek position".to_owned());
    }
    let manager = match request_manager() {
        Ok(m) => m,
        Err(ServiceOutcome::Unavailable(msg)) => return ServiceOutcome::Unavailable(msg),
        Err(other) => return ServiceOutcome::Unavailable(other.user_message()),
    };
    let Some(sess) = find_session(&manager, preferred_app_id) else {
        return ServiceOutcome::Unavailable("No active media session".to_owned());
    };
    let ticks = (position_sec * 10_000_000.0).round() as i64;
    let op = match sess.TryChangePlaybackPositionAsync(ticks) {
        Ok(o) => o,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("Seek failed: {}", format_hresult(err.code().0)),
            };
        }
    };
    match await_winrt_op!(op, SMTC_TIMEOUT) {
        Ok(ok) => ServiceOutcome::Success(ok),
        Err(ServiceOutcome::Timeout) => ServiceOutcome::Timeout,
        Err(ServiceOutcome::Cancelled) => ServiceOutcome::Cancelled,
        Err(ServiceOutcome::Failure { code, message }) => ServiceOutcome::Failure { code, message },
        Err(other) => ServiceOutcome::Unavailable(other.user_message()),
    }
}

/// Launches Spotify using the registered `spotify:` protocol URI (no shell text).
pub fn open_spotify_app() -> ServiceOutcome<()> {
    let verb = HSTRING::from("open");
    let target = HSTRING::from("spotify:");
    let rc = unsafe { ShellExecuteW(None, &verb, &target, None, None, SW_SHOWNORMAL) };
    if rc.0 as isize > 32 {
        ServiceOutcome::Success(())
    } else {
        ServiceOutcome::Unavailable("Spotify app is not installed.".to_owned())
    }
}

/// Opens the user's Music folder in File Explorer (no shell text).
pub fn open_music_folder() -> ServiceOutcome<()> {
    let Some(dir) = crate::media::library::default_music_dir() else {
        return ServiceOutcome::Unavailable("Music folder unavailable.".to_owned());
    };
    let verb = HSTRING::from("open");
    let target = HSTRING::from(dir.to_string_lossy().as_ref());
    let rc = unsafe { ShellExecuteW(None, &verb, &target, None, None, SW_SHOWNORMAL) };
    if rc.0 as isize > 32 {
        ServiceOutcome::Success(())
    } else {
        ServiceOutcome::Failure {
            code: Some(rc.0 as i32),
            message: "Could not open Music folder.".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_playing_external_session_over_paused_current() {
        let cands = [
            (false, false, true, true), // Paused VLC (current)
            (false, true, false, true), // Playing Brave (YouTube Short)
        ];
        assert_eq!(select_best_session_index(&cands), Some(1));
        let pref_playing = [(true, true, false, true), (false, true, true, true)];
        assert_eq!(select_best_session_index(&pref_playing), Some(0));
        assert!(!is_own_winbar_session("Brave"));
        assert!(is_own_winbar_session("winbar-native.exe"));
        assert!(is_own_winbar_session("InfinityBar.exe"));
        assert!(is_own_winbar_session(r"C:\Apps\InfinityBar.exe"));
        assert!(!is_own_winbar_session("OtherInfinityBar.exe"));
    }
}
