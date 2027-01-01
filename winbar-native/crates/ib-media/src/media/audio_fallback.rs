//! Zero-`NPSMSvc` CoreAudio + Window-Title fallback media detector.
//!
//! When Windows' `NPSMSvc` (`GlobalSystemMediaTransportControlsSessionManager::RequestAsync`)
//! hangs or times out, this module detects active audio streams directly via CoreAudio
//! (`IAudioSessionManager2` + `IAudioMeterInformation::GetPeakValue`) in `<1 ms`, resolves
//! the owning app's visible window title (handling Chromium multi-process audio utility PIDs
//! by matching executable basename), and provides `SendInput` media-key transport fallbacks.

use std::collections::HashSet;

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, IAudioSessionControl2, IAudioSessionEnumerator, IAudioSessionManager2,
    IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput,
    VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
};
use windows::core::{BOOL, Interface, PWSTR};

use crate::media::{MediaSessionInfo, MediaSnapshot, TrackSource};

/// Known browser executables whose audio often plays in a separate utility subprocess.
const BROWSER_EXES: &[&str] = &[
    "brave.exe",
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "opera.exe",
    "vivaldi.exe",
    "zen.exe",
    "arc.exe",
];

/// Known desktop media player executables.
const PLAYER_EXES: &[&str] = &[
    "spotify.exe",
    "vlc.exe",
    "mpv.exe",
    "wmplayer.exe",
    "foobar2000.exe",
    "musicbee.exe",
    "aimp.exe",
    "itunes.exe",
    "applemusic.exe",
];

fn is_media_exe(low_exe: &str) -> bool {
    BROWSER_EXES.contains(&low_exe) || PLAYER_EXES.contains(&low_exe)
}

fn friendly_exe_name(low_exe: &str) -> &'static str {
    match low_exe {
        "brave.exe" => "Brave",
        "chrome.exe" => "Chrome",
        "msedge.exe" => "Edge",
        "firefox.exe" => "Firefox",
        "opera.exe" => "Opera",
        "vivaldi.exe" => "Vivaldi",
        "zen.exe" => "Zen",
        "arc.exe" => "Arc",
        "spotify.exe" => "Spotify",
        "vlc.exe" => "VLC",
        "mpv.exe" => "MPV",
        "wmplayer.exe" => "Media Player",
        "foobar2000.exe" => "foobar2000",
        "musicbee.exe" => "MusicBee",
        "aimp.exe" => "AIMP",
        "itunes.exe" => "iTunes",
        "applemusic.exe" => "Apple Music",
        _ => "Media",
    }
}

fn process_exe_basename(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 260];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    }
    .is_ok();
    unsafe {
        let _ = CloseHandle(handle);
    }
    if !ok || len == 0 {
        return None;
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    full.rsplit(['\\', '/']).next().map(|s| s.to_owned())
}

struct EnumCtx {
    target_pid: u32,
    target_exe_low: String,
    exact_match: Option<String>,
    exe_match: Option<String>,
    exe_yt_match: Option<String>,
}

unsafe extern "system" fn enum_window_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut EnumCtx) };
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return BOOL(1);
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return BOOL(1);
    }
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if n <= 0 {
        return BOOL(1);
    }
    let title = String::from_utf16_lossy(&buf[..n as usize])
        .trim()
        .to_owned();
    if title.is_empty() || title == "Program Manager" || title == "Default IME" {
        return BOOL(1);
    }
    if pid == ctx.target_pid && ctx.exact_match.is_none() {
        ctx.exact_match = Some(title.clone());
    }
    if let Some(exe) = process_exe_basename(pid)
        && exe.eq_ignore_ascii_case(&ctx.target_exe_low)
    {
        let low_t = title.to_ascii_lowercase();
        if (low_t.contains("youtube") || low_t.contains("spotify") || low_t.contains("soundcloud"))
            && ctx.exe_yt_match.is_none()
        {
            ctx.exe_yt_match = Some(title.clone());
        }
        if ctx.exe_match.is_none() {
            ctx.exe_match = Some(title);
        }
    }
    BOOL(1)
}

fn find_window_title_for_app(target_pid: u32, low_exe: &str) -> Option<String> {
    let mut ctx = EnumCtx {
        target_pid,
        target_exe_low: low_exe.to_owned(),
        exact_match: None,
        exe_match: None,
        exe_yt_match: None,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_window_cb), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.exe_yt_match.or(ctx.exact_match).or(ctx.exe_match)
}

/// Strips leading browser unread counts like `"(3) "` or `"(12) "`.
fn strip_notification_prefix(s: &str) -> &str {
    let t = s.trim_start();
    if let Some(rest) = t.strip_prefix('(')
        && let Some(idx) = rest.find(')')
    {
        let num = &rest[..idx];
        if !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) {
            return rest[idx + 1..].trim_start();
        }
    }
    t
}

/// Cleans a raw browser/player window title into `(display_title, app_name, TrackSource)`.
pub fn clean_window_media_title(raw_title: &str, low_exe: &str) -> (String, String, TrackSource) {
    let mut s = raw_title
        .replace('\u{200B}', "") // Zero-width space inside "Microsoft​ Edge"
        .trim()
        .to_owned();

    let browser_suffixes = [
        " - Brave",
        " - Google Chrome",
        " - Microsoft Edge",
        " - Mozilla Firefox",
        " - Opera",
        " - Vivaldi",
        " - Zen Browser",
        " - Arc",
        " - VLC media player",
    ];
    for suf in browser_suffixes {
        if let Some(stripped) = s.strip_suffix(suf) {
            s = stripped.trim().to_owned();
            break;
        }
    }

    let mut source = TrackSource::Smtc;
    let mut app_name = friendly_exe_name(low_exe).to_owned();

    for (yt_suf, yt_app) in [
        (" - YouTube Music", "YouTube"),
        (" - YouTube", "YouTube"),
        (" — YouTube", "YouTube"),
        (" | YouTube", "YouTube"),
    ] {
        if let Some(stripped) = s.strip_suffix(yt_suf) {
            s = stripped.trim().to_owned();
            source = TrackSource::YouTube;
            app_name = yt_app.to_owned();
            break;
        }
    }

    s = strip_notification_prefix(&s).to_owned();
    if s.eq_ignore_ascii_case("YouTube") || s.eq_ignore_ascii_case("New Tab") {
        s = format!("{} Media", app_name);
    }
    (s, app_name, source)
}

/// Queries active non-WinBar audio sessions directly via CoreAudio (`<1 ms`, zero `NPSMSvc`).
/// Returns `Some(MediaSnapshot)` when an external browser or media app is actively outputting audio.
pub fn query_active_audio_media_snapshot() -> Option<MediaSnapshot> {
    let self_pid = std::process::id();
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) }.ok()?;
    let mgr: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None) }.ok()?;
    let sessions: IAudioSessionEnumerator = unsafe { mgr.GetSessionEnumerator() }.ok()?;
    let count = unsafe { sessions.GetCount() }.ok()?;

    let mut best: Option<(f32, bool, u32, String)> = None;
    let mut seen_apps = HashSet::new();
    let mut session_list = Vec::new();

    for i in 0..count {
        let Ok(ctrl) = (unsafe { sessions.GetSession(i) }) else {
            continue;
        };
        let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
            continue;
        };
        let Ok(pid) = (unsafe { ctrl2.GetProcessId() }) else {
            continue;
        };
        if pid == 0 || pid == self_pid {
            continue;
        }
        let Ok(state) = (unsafe { ctrl.GetState() }) else {
            continue;
        };
        if state != AudioSessionStateActive {
            continue;
        }
        let Some(exe) = process_exe_basename(pid) else {
            continue;
        };
        let low_exe = exe.to_ascii_lowercase();
        let known_media = is_media_exe(&low_exe);
        let peak = ctrl
            .cast::<IAudioMeterInformation>()
            .ok()
            .and_then(|m| unsafe { m.GetPeakValue() }.ok())
            .unwrap_or(0.0);

        if known_media && seen_apps.insert(low_exe.clone()) {
            session_list.push(MediaSessionInfo {
                app_id: format!("audio-fallback:{low_exe}"),
                app_name: friendly_exe_name(&low_exe).to_owned(),
            });
        }

        // Require actual audio output OR a known media player actively in AudioSessionStateActive.
        if peak < 0.002 && !known_media {
            continue;
        }
        // Score prefers audible known media apps over silent or system-utility sounds.
        let score_better = match &best {
            None => true,
            Some((b_peak, b_known, _, _)) => {
                (known_media && peak > 0.002 && !(*b_known && *b_peak > 0.002))
                    || (known_media == *b_known && peak > *b_peak + 0.005)
            }
        };
        if score_better {
            best = Some((peak, known_media, pid, low_exe));
        }
    }

    let (peak, _known, pid, low_exe) = best?;
    let raw_title = find_window_title_for_app(pid, &low_exe)
        .unwrap_or_else(|| friendly_exe_name(&low_exe).to_owned());
    let (title, app_name, source) = clean_window_media_title(&raw_title, &low_exe);

    Some(MediaSnapshot {
        smtc_session: None,
        has_session: true,
        app_id: format!("audio-fallback:{low_exe}"),
        app_name,
        source,
        title,
        artist: if peak > 0.002 {
            "Playing now".to_owned()
        } else {
            "Audio active".to_owned()
        },
        album: String::new(),
        is_playing: peak > 0.002,
        is_loading: false,
        position_sec: 0.0,
        duration_sec: 0.0,
        has_art: false,
        thumb_bytes: None,
        sessions: session_list,
        error_message: None,
    })
}

/// Sends a standard Windows hardware media key (`VK_MEDIA_*`) as a zero-`NPSMSvc` fallback.
pub fn send_media_key(vk: VIRTUAL_KEY) -> bool {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: KEYEVENTF_EXTENDEDKEY,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    sent == inputs.len() as u32
}

pub fn send_media_play_pause() -> bool {
    send_media_key(VK_MEDIA_PLAY_PAUSE)
}

pub fn send_media_next() -> bool {
    send_media_key(VK_MEDIA_NEXT_TRACK)
}

pub fn send_media_prev() -> bool {
    send_media_key(VK_MEDIA_PREV_TRACK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_browser_youtube_and_notification_prefixes() {
        let (t, app, src) = clean_window_media_title("(3) Kesariya - YouTube - Brave", "brave.exe");
        assert_eq!(t, "Kesariya");
        assert_eq!(app, "YouTube");
        assert_eq!(src, TrackSource::YouTube);

        let (t2, app2, src2) =
            clean_window_media_title("LoFi Beats - YouTube Music - Google Chrome", "chrome.exe");
        assert_eq!(t2, "LoFi Beats");
        assert_eq!(app2, "YouTube");
        assert_eq!(src2, TrackSource::YouTube);

        let (t3, app3, src3) =
            clean_window_media_title("Concert.mp4 - VLC media player", "vlc.exe");
        assert_eq!(t3, "Concert.mp4");
        assert_eq!(app3, "VLC");
        assert_eq!(src3, TrackSource::Smtc);

        let (t4, app4, _) =
            clean_window_media_title("FIDE World Blitz - Microsoft\u{200B} Edge", "msedge.exe");
        assert_eq!(t4, "FIDE World Blitz");
        assert_eq!(app4, "Edge");
    }
}
