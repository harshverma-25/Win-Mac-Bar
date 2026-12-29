//! Foreground window / active application reader (strictly read-only).

use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId,
    WS_EX_TOPMOST,
};
use windows::core::PWSTR;

use crate::services::ServiceOutcome;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveAppSnapshot {
    pub hwnd: isize,
    pub pid: u32,
    pub app_name: String,
    pub window_title: String,
}

/// Queries the current foreground window and executable display name.
pub fn query_active_app() -> ServiceOutcome<ActiveAppSnapshot> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return ServiceOutcome::Unavailable("No foreground window".to_owned());
    }
    let mut title_buf = [0u16; 256];
    let title_len = unsafe { GetWindowTextW(hwnd, &mut title_buf) };
    let window_title = if title_len > 0 {
        String::from_utf16_lossy(&title_buf[..title_len as usize])
    } else {
        String::new()
    };

    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    // Never leak WinBar's own bar/popup windows as the focused external application.
    if pid != 0 && pid == std::process::id() {
        return ServiceOutcome::Unavailable("Self window focused".to_owned());
    }
    let exe_name = if pid != 0 {
        read_process_stem(pid)
    } else {
        None
    };
    let app_name = exe_name
        .filter(|s| !s.is_empty())
        .or_else(|| {
            if window_title.is_empty() {
                None
            } else {
                Some(window_title.clone())
            }
        })
        .unwrap_or_else(|| "Desktop".to_owned());

    ServiceOutcome::Success(ActiveAppSnapshot {
        hwnd: hwnd.0 as isize,
        pid,
        app_name,
        window_title,
    })
}

fn read_process_stem(pid: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 512];
    let mut size = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
    }
    .is_ok();
    unsafe {
        let _ = CloseHandle(handle);
    }
    if !ok || size == 0 {
        return None;
    }
    let full = String::from_utf16_lossy(&buf[..size as usize]);
    let fname = full.rsplit(['\\', '/']).next()?;
    let stem = if fname.len() >= 4 && fname[fname.len() - 4..].eq_ignore_ascii_case(".exe") {
        &fname[..fname.len() - 4]
    } else {
        fname
    };
    Some(title_case_stem(stem))
}

/// Returns `true` if `hwnd` currently has `WS_EX_TOPMOST` set.
pub fn is_window_topmost(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let ex = unsafe { GetWindowLongPtrW(HWND(hwnd as *mut _), GWL_EXSTYLE) } as u32;
    (ex & WS_EX_TOPMOST.0) != 0
}

fn title_case_stem(stem: &str) -> String {
    let mut chars = stem.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}
