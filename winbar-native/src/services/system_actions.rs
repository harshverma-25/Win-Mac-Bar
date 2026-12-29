//! Safe allowlisted `ms-settings:*` URIs, Keep Awake, Night Light (CloudStore), and power actions.
//!
//! No live system mutations are ever executed during automated tests.

use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetSuspendState,
    SetThreadExecutionState,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_DWORD, REG_OPTION_NON_VOLATILE,
    REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_TOPMOST, MB_YESNO, MessageBoxW, SW_HIDE,
    SW_SHOWNORMAL,
};
use windows::core::{HSTRING, PCWSTR};

use crate::services::ServiceOutcome;

#[link(name = "user32")]
unsafe extern "system" {
    fn LockWorkStation() -> i32;
}

const NOTIF_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\PushNotifications";

/// Exact 10 Windows Settings fallback URIs matching WinBar v2.
pub const SETTINGS_URIS: &[(&str, &str)] = &[
    ("battery", "ms-settings:batterysaver"),
    ("bluetooth", "ms-settings:bluetooth"),
    ("datetime", "ms-settings:dateandtime"),
    ("display", "ms-settings:display"),
    ("network", "ms-settings:network"),
    ("wifi", "ms-settings:network-wifi"),
    ("nightlight", "ms-settings:nightlight"),
    ("dnd", "ms-settings:quiethours"),
    ("language", "ms-settings:regionlanguage"),
    ("sound", "ms-settings:sound"),
];

const NIGHT_LIGHT_KEY: &str = concat!(
    "Software\\Microsoft\\Windows\\CurrentVersion\\CloudStore\\Store\\DefaultAccount\\Current\\",
    "default$windows.data.bluelightreduction.bluelightreductionstate\\",
    "windows.data.bluelightreduction.bluelightreductionstate"
);

pub fn lookup_settings_uri(kind: &str) -> Option<&'static str> {
    SETTINGS_URIS
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, uri)| *uri)
}

/// Validates that an external URI belongs strictly to the allowlisted `ms-settings:` scheme.
pub fn is_allowed_settings_uri(uri: &str) -> bool {
    SETTINGS_URIS.iter().any(|(_, allowed)| *allowed == uri)
}

/// Opens a strictly allowlisted `ms-settings:*` URI using `ShellExecuteW`.
pub fn open_windows_settings(kind_or_uri: &str) -> ServiceOutcome<()> {
    let uri = if kind_or_uri.starts_with("ms-settings:") {
        kind_or_uri
    } else if let Some(found) = lookup_settings_uri(kind_or_uri) {
        found
    } else {
        return ServiceOutcome::PermissionDenied("Settings URI is not allowlisted.".to_owned());
    };
    if !is_allowed_settings_uri(uri) {
        return ServiceOutcome::PermissionDenied("Settings URI is not allowlisted.".to_owned());
    }
    let verb = HSTRING::from("open");
    let target = HSTRING::from(uri);
    let rc = unsafe { ShellExecuteW(None, &verb, &target, None, None, SW_SHOWNORMAL) };
    if rc.0 as isize > 32 {
        ServiceOutcome::Success(())
    } else {
        ServiceOutcome::Failure {
            code: Some(rc.0 as i32),
            message: format!("Could not open {uri}."),
        }
    }
}

/// Launches Windows DisplaySwitch projection flyout (`DisplaySwitch.exe`).
pub fn launch_display_switch() -> ServiceOutcome<()> {
    let verb = HSTRING::from("open");
    let exe = HSTRING::from("DisplaySwitch.exe");
    let rc = unsafe { ShellExecuteW(None, &verb, &exe, None, None, SW_SHOWNORMAL) };
    if rc.0 as isize > 32 {
        ServiceOutcome::Success(())
    } else {
        open_windows_settings("display")
    }
}

/// Reads Windows 10/11 Night Light state from CloudStore registry bytes (strictly read-only).
pub fn get_night_light_state() -> Option<bool> {
    let sub = HSTRING::from(NIGHT_LIGHT_KEY);
    let val = HSTRING::from("Data");
    let mut hkey = windows::Win32::System::Registry::HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &sub, None, KEY_READ, &mut hkey) }.is_err() {
        return None;
    }
    let mut size = 0u32;
    let _ = unsafe { RegQueryValueExW(hkey, &val, None, None, None, Some(&mut size)) };
    if !(19..=4096).contains(&size) {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            &val,
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if ok.is_err() {
        return None;
    }
    match buf.get(18).copied() {
        Some(0x15) => Some(true),
        Some(0x13) => Some(false),
        _ => None,
    }
}

/// Toggles Windows 10/11 Night Light via CloudStore registry bytes (matching WinBar v2).
/// Returns verified resulting state, or `None` if unavailable (caller should open Settings).
pub fn toggle_night_light() -> Option<bool> {
    let sub = HSTRING::from(NIGHT_LIGHT_KEY);
    let val = HSTRING::from("Data");
    let mut hkey = windows::Win32::System::Registry::HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &sub,
            None,
            KEY_READ | KEY_SET_VALUE,
            &mut hkey,
        )
    }
    .is_err()
    {
        return None;
    }
    let mut size = 0u32;
    let _ = unsafe { RegQueryValueExW(hkey, &val, None, None, None, Some(&mut size)) };
    if !(25..=4096).contains(&size) {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            &val,
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if ok.is_err() {
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        return None;
    }
    buf.truncate(size as usize);
    let _enable = toggle_night_light_bytes(&mut buf)?;
    let set_ok =
        unsafe { RegSetValueExW(hkey, PCWSTR(val.as_ptr()), None, REG_BINARY, Some(&buf)) };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if set_ok.is_err() {
        None
    } else {
        get_night_light_state()
    }
}

/// Safely toggles CloudStore Night Light bytes in memory after validating minimum buffer length.
pub fn toggle_night_light_bytes(buf: &mut Vec<u8>) -> Option<bool> {
    if buf.len() < 25 {
        return None;
    }
    let enable = buf[18] != 0x15;
    if enable {
        buf[18] = 0x15;
        if buf.get(23..25) != Some(&[0x10, 0x00][..]) {
            buf.insert(23, 0x00);
            buf.insert(23, 0x10);
        }
    } else {
        buf[18] = 0x13;
        if buf.get(23..25) == Some(&[0x10, 0x00][..]) {
            buf.remove(23);
            buf.remove(23);
        }
    }
    buf[10] = buf[10].wrapping_add(1);
    Some(enable)
}

/// Applies Keep Awake execution state on the calling thread (`false` restores normal sleep).
pub fn set_keep_awake(enable: bool) -> ServiceOutcome<bool> {
    let flags = if enable {
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    let prev = unsafe { SetThreadExecutionState(flags) };
    if prev.0 == 0 {
        ServiceOutcome::Failure {
            code: None,
            message: "SetThreadExecutionState returned 0".to_owned(),
        }
    } else {
        ServiceOutcome::Success(enable)
    }
}

/// Reports Night Light control capability honestly (no public OS schedule toggle API).
pub fn night_light_toggle_capability() -> ServiceOutcome<()> {
    ServiceOutcome::Unavailable(
        "Night Light schedule is owned by Windows; open ms-settings:nightlight".to_owned(),
    )
}

/// Parses Windows `ToastEnabled` DWORD (`0` means Do Not Disturb / Focus is ON).
pub fn parse_toast_enabled_dnd(raw: u32) -> bool {
    raw == 0
}

/// Reads Windows Do Not Disturb state from `HKCU\...\PushNotifications\ToastEnabled` (read-only).
pub fn get_dnd_state() -> bool {
    let sub = HSTRING::from(NOTIF_KEY);
    let val = HSTRING::from("ToastEnabled");
    let mut hkey = windows::Win32::System::Registry::HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &sub, None, KEY_READ, &mut hkey) }.is_err() {
        return false;
    }
    let mut kind = REG_VALUE_TYPE::default();
    let mut buf = [0u8; 4];
    let mut size = buf.len() as u32;
    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            &val,
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if ok.is_ok() && size == 4 {
        parse_toast_enabled_dnd(u32::from_le_bytes(buf))
    } else {
        false
    }
}

/// Writes `ToastEnabled` (`0` = DND ON, `1` = DND OFF) and verifies via readback.
pub fn set_dnd_state(enabled: bool) -> ServiceOutcome<bool> {
    let sub = HSTRING::from(NOTIF_KEY);
    let val = HSTRING::from("ToastEnabled");
    let mut hkey = windows::Win32::System::Registry::HKEY::default();
    if let Err(err) = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &sub,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_READ,
            None,
            &mut hkey,
            None,
        )
        .ok()
    } {
        return ServiceOutcome::Failure {
            code: Some(err.code().0),
            message: format!(
                "Could not open notification settings (0x{:08X})",
                err.code().0 as u32
            ),
        };
    }
    let dword: u32 = if enabled { 0 } else { 1 };
    let bytes = dword.to_le_bytes();
    let res = unsafe { RegSetValueExW(hkey, PCWSTR(val.as_ptr()), None, REG_DWORD, Some(&bytes)) };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if let Err(err) = res.ok() {
        return ServiceOutcome::Failure {
            code: Some(err.code().0),
            message: format!("Could not update Focus/DND (0x{:08X})", err.code().0 as u32),
        };
    }
    ServiceOutcome::Success(get_dnd_state())
}

/// Returns confirmation modal `(title, body)` for destructive power actions matching V2.
pub fn power_action_confirmation(action: PowerAction) -> Option<(&'static str, &'static str)> {
    match action {
        PowerAction::Restart => Some(("Restart", "Restart your PC now?")),
        PowerAction::Shutdown => Some(("Shut Down", "Shut down your PC now?")),
        PowerAction::SignOut => Some(("Sign Out", "Sign out of Windows now?")),
        PowerAction::Lock | PowerAction::Sleep => None,
    }
}

/// Executes a Windows power action with mandatory topmost `No`-default confirmation for
/// destructive actions (matching V2 `QMessageBox` behavior). Never called in automated tests.
pub fn execute_power_action(action: PowerAction) -> ServiceOutcome<()> {
    if let Some((title, msg)) = power_action_confirmation(action) {
        let t_w = HSTRING::from(title);
        let m_w = HSTRING::from(msg);
        let ans = unsafe {
            MessageBoxW(
                None,
                &m_w,
                &t_w,
                MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST,
            )
        };
        if ans != IDYES {
            return ServiceOutcome::Cancelled;
        }
    }
    match action {
        PowerAction::Lock => {
            let rc = unsafe { LockWorkStation() };
            if rc != 0 {
                ServiceOutcome::Success(())
            } else {
                ServiceOutcome::Failure {
                    code: None,
                    message: "LockWorkStation failed.".to_owned(),
                }
            }
        }
        PowerAction::Sleep => {
            let ok = unsafe { SetSuspendState(false, false, false) };
            if ok {
                ServiceOutcome::Success(())
            } else {
                ServiceOutcome::Failure {
                    code: None,
                    message: "Sleep request denied or unavailable.".to_owned(),
                }
            }
        }
        PowerAction::Restart => launch_shutdown_cmd("/r /t 0"),
        PowerAction::Shutdown => launch_shutdown_cmd("/s /t 0"),
        PowerAction::SignOut => launch_shutdown_cmd("/l"),
    }
}

fn launch_shutdown_cmd(fixed_args: &'static str) -> ServiceOutcome<()> {
    let verb = HSTRING::from("open");
    let exe = HSTRING::from("shutdown.exe");
    let args = HSTRING::from(fixed_args);
    let rc = unsafe { ShellExecuteW(None, &verb, &exe, &args, None, SW_HIDE) };
    if rc.0 as isize > 32 {
        ServiceOutcome::Success(())
    } else {
        ServiceOutcome::Failure {
            code: Some(rc.0 as i32),
            message: "Could not invoke shutdown.exe.".to_owned(),
        }
    }
}

/// Explicit user-confirmed power actions (never triggered automatically).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Lock,
    Sleep,
    Restart,
    Shutdown,
    SignOut,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_uris_are_strictly_allowlisted() {
        assert_eq!(SETTINGS_URIS.len(), 10);
        assert_eq!(
            lookup_settings_uri("wifi"),
            Some("ms-settings:network-wifi")
        );
        assert!(is_allowed_settings_uri("ms-settings:nightlight"));
        assert!(!is_allowed_settings_uri("cmd.exe /c whoami"));
        assert!(!is_allowed_settings_uri("https://evil.example"));
    }

    #[test]
    fn night_light_reports_unavailable_honestly() {
        assert_eq!(
            night_light_toggle_capability().status_label(),
            "unavailable"
        );
    }

    #[test]
    fn toggle_night_light_bytes_rejects_short_buffers_without_panic() {
        for len in 0..25 {
            let mut short = vec![0u8; len];
            assert_eq!(toggle_night_light_bytes(&mut short), None);
        }
        let mut valid = vec![0u8; 40];
        valid[18] = 0x13;
        assert_eq!(toggle_night_light_bytes(&mut valid), Some(true));
        assert_eq!(valid[18], 0x15);
        assert_eq!(valid[10], 1);
        assert_eq!(toggle_night_light_bytes(&mut valid), Some(false));
        assert_eq!(valid[18], 0x13);
        assert_eq!(valid[10], 2);
    }

    #[test]
    fn dnd_and_power_confirmation_rules_match_v2() {
        assert!(parse_toast_enabled_dnd(0));
        assert!(!parse_toast_enabled_dnd(1));
        assert!(power_action_confirmation(PowerAction::Lock).is_none());
        assert!(power_action_confirmation(PowerAction::Sleep).is_none());
        assert!(power_action_confirmation(PowerAction::Restart).is_some());
        assert!(power_action_confirmation(PowerAction::Shutdown).is_some());
    }
}
