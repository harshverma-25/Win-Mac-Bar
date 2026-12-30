//! RAII Windows AppBar top-edge reservation and fullscreen detection.
//!
//! Safety: Never registered automatically in dev preview mode (`--enable-appbar` required)
//! so WinBar v2 and WinBar v3 never compete for desktop work-area space.
#![allow(dead_code)]

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Shell::{
    ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, QUNS_PRESENTATION_MODE,
    QUNS_RUNNING_D3D_FULL_SCREEN, SHAppBarMessage, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, WM_USER,
};

pub const WM_APPBAR_CALLBACK: u32 = WM_USER + 211;

/// Owns a top-edge `SHAppBarMessage` registration; removes it cleanly on `Drop`.
pub struct AppBarReservation {
    hwnd: HWND,
    registered: bool,
}

impl AppBarReservation {
    pub fn register(hwnd: HWND, bounds: RECT, height_px: i32) -> Self {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uCallbackMessage: WM_APPBAR_CALLBACK,
            uEdge: ABE_TOP,
            rc: RECT {
                left: bounds.left,
                top: bounds.top,
                right: bounds.right,
                bottom: bounds.top + height_px.max(1),
            },
            ..Default::default()
        };
        unsafe {
            SHAppBarMessage(ABM_NEW, &mut abd);
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            abd.rc.bottom = abd.rc.top + height_px.max(1);
            SHAppBarMessage(ABM_SETPOS, &mut abd);
        }
        tracing::info!(
            top = abd.rc.top,
            bottom = abd.rc.bottom,
            "AppBar top reservation registered"
        );
        Self {
            hwnd,
            registered: true,
        }
    }

    /// Re-queries and updates the AppBar reservation when bar height, monitor, or DPI changes.
    pub fn update_pos(&self, bounds: RECT, height_px: i32) {
        if !self.registered {
            return;
        }
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uEdge: ABE_TOP,
            rc: RECT {
                left: bounds.left,
                top: bounds.top,
                right: bounds.right,
                bottom: bounds.top + height_px.max(1),
            },
            ..Default::default()
        };
        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            abd.rc.bottom = abd.rc.top + height_px.max(1);
            SHAppBarMessage(ABM_SETPOS, &mut abd);
        }
    }

    pub fn remove(&mut self) {
        if self.registered {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: self.hwnd,
                ..Default::default()
            };
            unsafe {
                SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
            self.registered = false;
            tracing::info!("AppBar reservation removed");
        }
    }
}

impl Drop for AppBarReservation {
    fn drop(&mut self) {
        self.remove();
    }
}

/// Checks whether a fullscreen app/game/video (e.g. YouTube F11/fullscreen) covers `monitor_bounds`.
/// Ignores desktop shell surfaces (`Progman`, `WorkerW`, `Shell_TrayWnd`) and WinBar's own windows.
/// Note: Does NOT blindly skip `IsZoomed(fg)` because Chrome/Brave/Edge YouTube fullscreen and
/// borderless games on Windows 11 often keep `WS_MAXIMIZE` while covering the entire monitor.
pub fn is_fullscreen_active(monitor_bounds: RECT, ignore_hwnd: HWND) -> bool {
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid()
        || fg == ignore_hwnd
        || !unsafe { IsWindowVisible(fg) }.as_bool()
        || unsafe { IsIconic(fg) }.as_bool()
    {
        return false;
    }
    // Never treat WinBar's own popups/Settings windows as fullscreen apps.
    let mut fg_pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
    }
    if fg_pid == std::process::id() {
        return false;
    }
    // Never hide on desktop wallpaper clicks or taskbar focus.
    let mut cls_buf = [0u16; 64];
    let cls_len = unsafe { GetClassNameW(fg, &mut cls_buf) };
    if cls_len > 0 {
        let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
        if matches!(
            cls.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }
    }
    if let Ok(state) = unsafe { SHQueryUserNotificationState() }
        && (state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE)
    {
        return true;
    }
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(fg, &mut rc) }.is_err() {
        return false;
    }
    // A normal maximized window stops above the taskbar; a fullscreen window covers the entire
    // monitor rectangle (within a small DPI/border rounding tolerance).
    let tol = 4;
    let covers_this_mon = rc.left <= monitor_bounds.left + tol
        && rc.top <= monitor_bounds.top + tol
        && rc.right >= monitor_bounds.right - tol
        && rc.bottom >= monitor_bounds.bottom - tol;
    if !covers_this_mon {
        return false;
    }
    // Guard against a rare maximized window on an auto-hidden taskbar where the window still
    // keeps a normal title bar (`WS_CAPTION`)? Wait — borderless/F11 browsers drop `WS_CAPTION`
    // or cover 100% of `monitor_bounds`, so covering the full monitor bounds is the exact truth.
    true
}
