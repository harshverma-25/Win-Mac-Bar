//! Read-only Windows microphone/camera privacy indicator check via ConsentStore registry.

use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::core::{HSTRING, PWSTR};

use crate::services::ServiceOutcome;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PrivacySnapshot {
    pub mic_active: bool,
    pub cam_active: bool,
}

const CONSENT_BASE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";

/// Detects active microphone & camera sessions (`LastUsedTimeStop == 0`).
pub fn query_privacy_indicators() -> ServiceOutcome<PrivacySnapshot> {
    let mic_active = is_capability_active(&format!(r"{CONSENT_BASE}\microphone"));
    let cam_active = is_capability_active(&format!(r"{CONSENT_BASE}\webcam"));
    ServiceOutcome::Success(PrivacySnapshot {
        mic_active,
        cam_active,
    })
}

fn is_capability_active(path: &str) -> bool {
    check_key_tree(path) || check_key_tree(&format!(r"{path}\NonPackaged"))
}

fn check_key_tree(path: &str) -> bool {
    let subkey = HSTRING::from(path);
    let mut root = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &subkey, Some(0), KEY_READ, &mut root) }.is_err() {
        return false;
    }
    let mut active = false;
    let mut idx = 0u32;
    loop {
        let mut name_buf = [0u16; 256];
        let mut name_len = name_buf.len() as u32;
        let res = unsafe {
            RegEnumKeyExW(
                root,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        };
        if res.is_err() {
            break;
        }
        idx += 1;
        let child = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let child_path = HSTRING::from(format!(r"{path}\{child}"));
        let mut ck = HKEY::default();
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &child_path, Some(0), KEY_READ, &mut ck) }
            .is_ok()
        {
            if is_last_used_stop_zero(ck) {
                active = true;
            }
            unsafe {
                let _ = RegCloseKey(ck);
            }
            if active {
                break;
            }
        }
    }
    unsafe {
        let _ = RegCloseKey(root);
    }
    active
}

fn read_u64_value(key: HKEY, name: &str) -> Option<u64> {
    let val_name = HSTRING::from(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut buf = [0u8; 8];
    let mut size = buf.len() as u32;
    if unsafe {
        RegQueryValueExW(
            key,
            &val_name,
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    }
    .is_ok()
        && size == 8
    {
        return Some(u64::from_le_bytes(buf));
    }
    None
}

/// Returns `true` only when a ConsentStore entry actually started (`start > 0`) and has not stopped.
pub fn is_capability_entry_active(start: u64, stop: u64) -> bool {
    start > 0 && stop == 0
}

fn is_last_used_stop_zero(key: HKEY) -> bool {
    let start = read_u64_value(key, "LastUsedTimeStart").unwrap_or(0);
    let stop = read_u64_value(key, "LastUsedTimeStop").unwrap_or(1);
    is_capability_entry_active(start, stop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_entry_requires_nonzero_start_and_zero_stop() {
        assert!(!is_capability_entry_active(0, 0));
        assert!(!is_capability_entry_active(0, 100));
        assert!(is_capability_entry_active(133_000_000, 0));
        assert!(!is_capability_entry_active(133_000_000, 133_000_500));
    }
}
