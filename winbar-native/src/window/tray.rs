//! System tray icon descriptor and real Win32 context menu route table.
#![allow(dead_code)]

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Shell::{
    NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, MF_SEPARATOR, MF_STRING,
    SetForegroundWindow, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_USER,
};
use windows::core::HSTRING;

pub const WM_TRAY_CALLBACK: u32 = WM_USER + 212;

/// Registers the shell `TaskbarCreated` broadcast message so tray icons recover after Explorer restarts.
pub fn taskbar_created_msg() -> u32 {
    let name = HSTRING::from("TaskbarCreated");
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(windows::core::PCWSTR(
            name.as_ptr(),
        ))
    }
}

/// Tray context menu actions matching WinBar v2 (`bar_window.py::_setup_tray_icon`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    OpenSettings,
    FocusMenuBar,
    CheckUpdates,
    Restart,
    Quit,
}

pub const TRAY_MENU_ITEMS: &[(TrayAction, &str)] = &[
    (TrayAction::OpenSettings, "Infinity Bar Settings…"),
    (TrayAction::FocusMenuBar, "Focus Menu Bar"),
    (TrayAction::CheckUpdates, "Check for Updates…"),
    (TrayAction::Restart, "Restart"),
    (TrayAction::Quit, "Quit"),
];

/// Displays the native Win32 tray context menu and returns the chosen action.
pub fn show_tray_context_menu(hwnd: HWND) -> Option<TrayAction> {
    let menu = unsafe { CreatePopupMenu() }.ok()?;
    unsafe {
        let _ = AppendMenuW(menu, MF_STRING, 1, &HSTRING::from("Infinity Bar Settings…"));
        let _ = AppendMenuW(menu, MF_STRING, 2, &HSTRING::from("Focus Menu Bar"));
        let _ = AppendMenuW(menu, MF_STRING, 3, &HSTRING::from("Check for Updates…"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, 4, &HSTRING::from("Restart"));
        let _ = AppendMenuW(menu, MF_STRING, 5, &HSTRING::from("Quit"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        // Win32 requirement: post WM_NULL so clicking outside dismisses tray menus cleanly.
        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
            Some(hwnd),
            windows::Win32::UI::WindowsAndMessaging::WM_NULL,
            windows::Win32::Foundation::WPARAM(0),
            windows::Win32::Foundation::LPARAM(0),
        );
        match cmd.0 {
            1 => Some(TrayAction::OpenSettings),
            2 => Some(TrayAction::FocusMenuBar),
            3 => Some(TrayAction::CheckUpdates),
            4 => Some(TrayAction::Restart),
            5 => Some(TrayAction::Quit),
            _ => None,
        }
    }
}

/// RAII wrapper managing a Windows tray icon (`NIM_ADD` / `NIM_DELETE`).
pub struct TrayIconGuard {
    hwnd: HWND,
    id: u32,
    added: bool,
}

impl TrayIconGuard {
    fn add_icon(hwnd: HWND, id: u32, tooltip: &str) -> bool {
        let hicon = unsafe {
            let hmod = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok();
            let app_icon = hmod.and_then(|m| {
                windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                    Some(m.into()),
                    windows::core::PCWSTR(std::ptr::without_provenance::<u16>(1)),
                )
                .ok()
            });
            app_icon.or_else(|| {
                windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                    None,
                    windows::Win32::UI::WindowsAndMessaging::IDI_APPLICATION,
                )
                .ok()
            })
        }
        .unwrap_or_default();
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: id,
            uFlags: NIF_MESSAGE | NIF_TIP | windows::Win32::UI::Shell::NIF_ICON,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: hicon,
            ..Default::default()
        };
        let utf16: Vec<u16> = tooltip.encode_utf16().take(nid.szTip.len() - 1).collect();
        nid.szTip[..utf16.len()].copy_from_slice(&utf16);
        unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool()
    }

    pub fn add(hwnd: HWND, id: u32, tooltip: &str) -> Self {
        let added = Self::add_icon(hwnd, id, tooltip);
        Self { hwnd, id, added }
    }

    /// Re-adds the tray icon after an Explorer restart (`TaskbarCreated`).
    pub fn re_add(&mut self, tooltip: &str) {
        self.added = Self::add_icon(self.hwnd, self.id, tooltip);
    }
}

impl Drop for TrayIconGuard {
    fn drop(&mut self) {
        if self.added {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: self.id,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.added = false;
        }
    }
}
