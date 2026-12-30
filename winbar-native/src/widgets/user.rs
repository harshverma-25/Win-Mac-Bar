//! `user` widget: real Windows account avatar, Settings route, and explicit power actions.

use std::fs;
use std::sync::Arc;

use crate::services::system_actions::PowerAction;

/// Explicit user-confirmed actions in the User Profile popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserPopupAction {
    OpenSettings,
    CheckUpdates,
    Power(PowerAction),
}

/// Account metadata + avatar + live update banner displayed by the `user` widget.
#[derive(Debug, Clone, PartialEq)]
pub struct UserState {
    pub display_name: String,
    pub initials: String,
    pub has_update: bool,
    pub avatar_bytes: Option<Arc<[u8]>>,
    pub update_tag: Option<String>,
    pub update_downloading: bool,
    pub update_progress: Option<f32>,
    pub update_status: Option<String>,
}

impl UserState {
    pub fn from_env() -> Self {
        let raw = std::env::var("USERNAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "User".to_owned());
        Self::with_name(raw, false)
    }

    pub fn with_name(display_name: String, has_update: bool) -> Self {
        let initials: String = display_name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        Self {
            initials: if initials.is_empty() {
                "U".to_owned()
            } else {
                initials
            },
            display_name,
            has_update,
            avatar_bytes: None,
            update_tag: None,
            update_downloading: false,
            update_progress: None,
            update_status: None,
        }
    }

    pub fn with_avatar(mut self, avatar_bytes: Option<Arc<[u8]>>) -> Self {
        self.avatar_bytes = avatar_bytes;
        self
    }

    pub fn with_update(
        mut self,
        update_tag: Option<String>,
        downloading: bool,
        progress: Option<f32>,
        status: Option<String>,
    ) -> Self {
        self.has_update = update_tag.is_some();
        self.update_tag = update_tag;
        self.update_downloading = downloading;
        self.update_progress = progress;
        self.update_status = status;
        self
    }
}

/// Reads the current Windows account picture JPEG bytes directly from the Windows Registry
/// (`HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\AccountPicture\Users\<SID>\Image192`),
/// falling back to `Image96` / `Image240`. Pure Win32, zero PowerShell.
pub fn load_windows_avatar_bytes() -> Option<Arc<[u8]>> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::core::{HSTRING, PCWSTR, PWSTR};

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn ConvertSidToStringSidW(
            sid: windows::Win32::Security::PSID,
            string_sid: *mut PWSTR,
        ) -> i32;
    }

    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut needed = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
        if needed == 0 {
            let _ = CloseHandle(token);
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            needed,
            &mut needed,
        );
        let _ = CloseHandle(token);
        if ok.is_err() {
            return None;
        }
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_pwstr = PWSTR::null();
        if ConvertSidToStringSidW(tu.User.Sid, &mut sid_pwstr) == 0 || sid_pwstr.is_null() {
            return None;
        }
        let sid = sid_pwstr.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(sid_pwstr.0.cast())));
        let sid = sid?;

        let subkey = HSTRING::from(format!(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\AccountPicture\Users\{sid}"
        ));
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }

        let mut bytes = None;
        for name in ["Image192", "Image240", "Image96", "Image448"] {
            let val_name = HSTRING::from(name);
            let mut val_type = REG_VALUE_TYPE(0);
            let mut data_len = 0u32;
            if RegQueryValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                Some(&mut val_type),
                None,
                Some(&mut data_len),
            )
            .is_ok()
                && data_len >= 4
            {
                let mut wbuf = vec![0u16; (data_len as usize).div_ceil(2)];
                if RegQueryValueExW(
                    hkey,
                    PCWSTR(val_name.as_ptr()),
                    None,
                    Some(&mut val_type),
                    Some(wbuf.as_mut_ptr().cast()),
                    Some(&mut data_len),
                )
                .is_ok()
                {
                    let end = wbuf.iter().position(|&c| c == 0).unwrap_or(wbuf.len());
                    let path_str = String::from_utf16_lossy(&wbuf[..end]);
                    if let Ok(raw) = fs::read(path_str.trim())
                        && !raw.is_empty()
                        && raw.len() <= 2 * 1024 * 1024
                    {
                        bytes = Some(Arc::<[u8]>::from(raw));
                        break;
                    }
                }
            }
        }
        let _ = RegCloseKey(hkey);
        bytes
    }
}

/// Returns whether an action requires explicit confirmation before execution (never automated).
pub fn requires_confirmation(action: UserPopupAction) -> bool {
    matches!(
        action,
        UserPopupAction::Power(PowerAction::Restart | PowerAction::Shutdown | PowerAction::SignOut)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_initials_and_flags_dangerous_power_actions() {
        let u = UserState::with_name("Harsh Patel".to_owned(), true);
        assert_eq!(u.initials, "HP");
        assert!(requires_confirmation(UserPopupAction::Power(
            PowerAction::Shutdown
        )));
        assert!(!requires_confirmation(UserPopupAction::OpenSettings));
    }
}
