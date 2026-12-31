//! Read-only Windows theme/accent probe and clipboard change sequence tracker.

use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows::core::HSTRING;

use crate::render::glass::{Rgba, system_transparency_enabled};
use crate::services::ServiceOutcome;
use crate::theme::tokens::{read_system_accent, system_high_contrast};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemThemeSnapshot {
    pub apps_dark: bool,
    pub system_dark: bool,
    pub transparency_on: bool,
    pub high_contrast: bool,
    pub accent: Rgba,
    pub clipboard_seq: u32,
}

const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// Reads current Windows light/dark theme, accent, transparency, high-contrast, and clipboard seq.
pub fn query_system_theme() -> ServiceOutcome<SystemThemeSnapshot> {
    let apps_dark = !read_hkcu_dword(PERSONALIZE_KEY, "AppsUseLightTheme").unwrap_or(false);
    let system_dark = !read_hkcu_dword(PERSONALIZE_KEY, "SystemUsesLightTheme").unwrap_or(false);
    let transparency_on = system_transparency_enabled();
    let high_contrast = system_high_contrast();
    let accent = read_system_accent(system_dark);
    let clipboard_seq = unsafe { GetClipboardSequenceNumber() };

    ServiceOutcome::Success(SystemThemeSnapshot {
        apps_dark,
        system_dark,
        transparency_on,
        high_contrast,
        accent,
        clipboard_seq,
    })
}

fn read_hkcu_dword(path: &str, value: &str) -> Option<bool> {
    let subkey = HSTRING::from(path);
    let val_name = HSTRING::from(value);
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &subkey, Some(0), KEY_READ, &mut key) }.is_err() {
        return None;
    }
    let mut kind = REG_VALUE_TYPE::default();
    let mut buf = [0u8; 4];
    let mut size = buf.len() as u32;
    let ok = unsafe {
        RegQueryValueExW(
            key,
            &val_name,
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    }
    .is_ok();
    unsafe {
        let _ = RegCloseKey(key);
    }
    if ok && size == 4 {
        Some(u32::from_le_bytes(buf) != 0)
    } else {
        None
    }
}
