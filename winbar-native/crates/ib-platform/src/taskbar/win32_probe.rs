//! Strictly read-only Windows taskbar & registry observation probe (`--taskbar-probe`).
//!
//! Zero registry writes, zero `SetWindowRgn` calls, zero Explorer restarts.

use windows::Win32::Foundation::RECT;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_DWORD, RegCloseKey, RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowRect, GetWindowThreadProcessId,
};
use windows::core::{HSTRING, PCWSTR};

use crate::taskbar::{
    ADV_KEY, SEARCH_KEY, TaskbarAlignment, TaskbarCapability, TaskbarCombineMode,
    TaskbarSearchMode, TaskbarSize, TaskbarState,
};

fn read_hkcu_dword(subkey: &str, name: &str, default: u32) -> u32 {
    let sub = HSTRING::from(subkey);
    let val_name = HSTRING::from(name);
    let mut hkey = windows::Win32::System::Registry::HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &sub, Some(0), KEY_READ, &mut hkey) }.is_err() {
        return default;
    }
    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            hkey,
            PCWSTR::null(),
            &val_name,
            RRF_RT_REG_DWORD,
            None,
            Some((&mut data as *mut u32).cast()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if status.is_ok() { data } else { default }
}

/// Observes the live taskbar window and HKCU preferences strictly read-only.
pub fn probe_taskbar_readonly(safe_mode_active: bool) -> (TaskbarCapability, TaskbarState) {
    let class = HSTRING::from("Shell_TrayWnd");
    let hwnd = unsafe { FindWindowW(&class, None) }.unwrap_or_default();
    let mut pid = 0u32;
    let mut rc = RECT::default();
    let found = !hwnd.0.is_null();
    if found {
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let _ = GetWindowRect(hwnd, &mut rc);
        }
    }
    let cap = TaskbarCapability {
        shell_tray_found: found,
        shell_hwnd: hwnd.0 as isize,
        explorer_pid: pid,
        rect_w: (rc.right - rc.left).max(0),
        rect_h: (rc.bottom - rc.top).max(0),
        safe_mode_active,
    };

    let state = TaskbarState {
        alignment: if read_hkcu_dword(ADV_KEY, "TaskbarAl", 1) == 0 {
            TaskbarAlignment::Left
        } else {
            TaskbarAlignment::Center
        },
        auto_hide: super::live::taskbar_auto_hide(),
        search_mode: TaskbarSearchMode::from_reg(read_hkcu_dword(
            SEARCH_KEY,
            "SearchboxTaskbarMode",
            3,
        )),
        combine_mode: TaskbarCombineMode::from_reg(read_hkcu_dword(ADV_KEY, "TaskbarGlomLevel", 0)),
        size: if read_hkcu_dword(ADV_KEY, "TaskbarSize", 0) == 1 {
            TaskbarSize::Small
        } else {
            TaskbarSize::Normal
        },
        show_task_view: read_hkcu_dword(ADV_KEY, "ShowTaskViewButton", 1) != 0,
        show_widgets: read_hkcu_dword(ADV_KEY, "TaskbarDa", 1) != 0,
        show_chat: read_hkcu_dword(ADV_KEY, "TaskbarMn", 0) != 0,
        show_clock: true,
        show_tray: true,
        pill_mode: false,
    };
    (cap, state)
}
