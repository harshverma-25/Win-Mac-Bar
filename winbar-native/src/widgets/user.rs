//! `user` widget (v4-style Home Panel): real Windows avatar, customizable time-of-day greeting,
//! inline Focus/Timer bar, Clipboard/Stash + To-do tabs, and 2.8 s Screenshot Peek state.
//! No Power menu — clean minimal Home Panel matching `infinity-v4`.

use std::fs;
use std::sync::Arc;

use crate::render::anim::MotionMode;

/// Active tab inside the Home Panel popup (Notifications removed per user request).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HomeTab {
    #[default]
    Clipboard,
    Todo,
}

/// Interactive state & damped-spring animations for the Home Panel popup.
#[derive(Debug, Clone)]
pub struct HomePanelState {
    pub tab: HomeTab,
    pub tab_pos: f32,
    pub tab_target: f32,
    pub tab_vel: f32,
    pub tab_content_t: f32,
    pub tab_slide_dir: f32,
    pub todo_draft: String,
    pub todo_focused: bool,
    pub timer_draft: String,
    pub timer_focused: bool,
    pub copied_flash: Option<(u64, f32)>,
    pub clipboard_scroll: f32,
    pub clipboard_scroll_target: f32,
    pub confirm_clear_stash: bool,
    /// Currently previewed clipboard entry inside the inline Preview overlay.
    pub preview_clip_id: Option<u64>,
    /// Animated reveal progress (`0.0` hidden -> `1.0` fully visible) for Preview overlay.
    pub preview_t: f32,
    /// True while Preview overlay is smoothly fading/scaling out before clearing ID.
    pub preview_closing: bool,
    /// Blinking caret phase (`0.0..1.0`) while To-do input is focused.
    pub caret_phase: f32,
    /// Brief tactile pop flash (`1.0 -> 0.0`) after adding a new to-do item.
    pub todo_add_flash: f32,
    /// Continuous subtle breathing glow phase (`0.0..2π`) while Focus/Timer ring runs.
    pub focus_glow_phase: f32,
}

impl Default for HomePanelState {
    fn default() -> Self {
        Self {
            tab: HomeTab::Clipboard,
            tab_pos: 0.0,
            tab_target: 0.0,
            tab_vel: 0.0,
            tab_content_t: 1.0,
            tab_slide_dir: 1.0,
            todo_draft: String::new(),
            todo_focused: false,
            timer_draft: String::new(),
            timer_focused: false,
            copied_flash: None,
            clipboard_scroll: 0.0,
            clipboard_scroll_target: 0.0,
            confirm_clear_stash: false,
            preview_clip_id: None,
            preview_t: 0.0,
            preview_closing: false,
            caret_phase: 0.0,
            todo_add_flash: 0.0,
            focus_glow_phase: 0.0,
        }
    }
}

impl HomePanelState {
    pub fn on_tab_changed(&mut self, tab: HomeTab, mode: MotionMode) {
        let target = match tab {
            HomeTab::Clipboard => 0.0,
            HomeTab::Todo => 1.0,
        };
        if self.tab == tab {
            return;
        }
        self.tab_slide_dir = if target > self.tab_target { 1.0 } else { -1.0 };
        self.tab = tab;
        self.tab_target = target;
        self.confirm_clear_stash = false;
        if tab != HomeTab::Clipboard {
            self.preview_clip_id = None;
            self.preview_t = 0.0;
            self.preview_closing = false;
        }
        if tab != HomeTab::Todo {
            self.todo_focused = false;
        } else {
            self.caret_phase = 0.0;
        }
        if mode == MotionMode::Reduced {
            self.tab_pos = target;
            self.tab_vel = 0.0;
            self.tab_content_t = 1.0;
        } else {
            self.tab_content_t = 0.0;
        }
    }

    pub fn open_preview(&mut self, id: u64, mode: MotionMode) {
        self.preview_clip_id = Some(id);
        self.preview_closing = false;
        self.confirm_clear_stash = false;
        if mode == MotionMode::Reduced {
            self.preview_t = 1.0;
        } else {
            self.preview_t = 0.0;
        }
    }

    pub fn close_preview(&mut self, mode: MotionMode) {
        if self.preview_clip_id.is_none() {
            return;
        }
        if mode == MotionMode::Reduced {
            self.preview_clip_id = None;
            self.preview_t = 0.0;
            self.preview_closing = false;
        } else {
            self.preview_closing = true;
        }
    }

    pub fn clear_preview_immediate(&mut self) {
        self.preview_clip_id = None;
        self.preview_t = 0.0;
        self.preview_closing = false;
    }

    pub fn trigger_copied(&mut self, id: u64) {
        self.copied_flash = Some((id, 1.1));
    }

    pub fn trigger_todo_added(&mut self) {
        self.todo_add_flash = 1.0;
        self.caret_phase = 0.0;
    }

    pub fn is_copied(&self, id: u64) -> bool {
        self.copied_flash
            .is_some_and(|(cid, rem)| cid == id && rem > 0.0)
    }

    pub fn caret_visible(&self) -> bool {
        self.todo_focused && self.caret_phase < 0.56
    }

    pub fn slide_offset_x(&self) -> f32 {
        let t = self.tab_content_t.clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        (1.0 - eased) * 16.0 * self.tab_slide_dir
    }

    pub fn preview_eased(&self) -> f32 {
        let t = self.preview_t.clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }

    pub fn clamp_clipboard_scroll(&mut self, limit: f32) {
        self.clipboard_scroll = self.clipboard_scroll.clamp(0.0, limit);
        self.clipboard_scroll_target = self.clipboard_scroll_target.clamp(0.0, limit);
    }

    pub fn scroll_clipboard(&mut self, delta: f32, limit: f32, mode: MotionMode) {
        self.clipboard_scroll_target += delta;
        self.clamp_clipboard_scroll(limit);
        if mode == MotionMode::Reduced {
            self.clipboard_scroll = self.clipboard_scroll_target;
        }
    }

    pub fn needs_tick(&self) -> bool {
        let preview_anim =
            self.preview_clip_id.is_some() && (self.preview_closing || self.preview_t < 0.999);
        (self.tab_target - self.tab_pos).abs() > 0.002
            || self.tab_vel.abs() > 0.01
            || self.tab_content_t < 0.999
            || (self.clipboard_scroll_target - self.clipboard_scroll).abs() > 0.01
            || self.copied_flash.is_some()
            || preview_anim
            || self.todo_focused
            || self.todo_add_flash > 0.01
    }

    pub fn step_dt(&mut self, raw_dt: f32, mode: MotionMode) -> bool {
        let mut dirty = false;
        let scroll_delta = self.clipboard_scroll_target - self.clipboard_scroll;
        if scroll_delta != 0.0 {
            self.clipboard_scroll = if mode == MotionMode::Reduced || scroll_delta.abs() < 0.5 {
                self.clipboard_scroll_target
            } else {
                self.clipboard_scroll + scroll_delta * (1.0 - (-20.0 * raw_dt).exp())
            };
            dirty = true;
        }
        self.focus_glow_phase =
            (self.focus_glow_phase + raw_dt * 2.4).rem_euclid(std::f32::consts::TAU);
        if mode == MotionMode::Reduced {
            if (self.tab_pos - self.tab_target).abs() > 0.001 || self.tab_content_t < 1.0 {
                self.tab_pos = self.tab_target;
                self.tab_vel = 0.0;
                self.tab_content_t = 1.0;
                dirty = true;
            }
            if self.preview_clip_id.is_some() {
                if self.preview_closing {
                    self.clear_preview_immediate();
                    dirty = true;
                } else if self.preview_t < 1.0 {
                    self.preview_t = 1.0;
                    dirty = true;
                }
            }
            if self.todo_add_flash > 0.0 {
                self.todo_add_flash = 0.0;
                dirty = true;
            }
        } else {
            let diff = self.tab_target - self.tab_pos;
            if diff.abs() > 0.002 || self.tab_vel.abs() > 0.01 {
                let stiffness = if mode == MotionMode::Crisp {
                    320.0
                } else {
                    240.0
                };
                let damping = if mode == MotionMode::Crisp {
                    31.0
                } else {
                    25.0
                };
                let dt = raw_dt.min(0.033);
                let accel = stiffness * diff - damping * self.tab_vel;
                self.tab_vel += accel * dt;
                self.tab_pos += self.tab_vel * dt;
                if (self.tab_target - self.tab_pos).abs() < 0.002 && self.tab_vel.abs() < 0.01 {
                    self.tab_pos = self.tab_target;
                    self.tab_vel = 0.0;
                }
                dirty = true;
            }
            if self.tab_content_t < 0.999 {
                let mul = if mode == MotionMode::Crisp { 1.5 } else { 1.0 };
                self.tab_content_t = (self.tab_content_t + raw_dt * 4.6 * mul).min(1.0);
                dirty = true;
            }
            if self.preview_clip_id.is_some() {
                let speed = if mode == MotionMode::Crisp { 7.5 } else { 5.4 };
                if self.preview_closing {
                    self.preview_t = (self.preview_t - raw_dt * speed).max(0.0);
                    dirty = true;
                    if self.preview_t <= 0.001 {
                        self.clear_preview_immediate();
                    }
                } else if self.preview_t < 0.999 {
                    self.preview_t = (self.preview_t + raw_dt * speed).min(1.0);
                    dirty = true;
                }
            }
            if self.todo_add_flash > 0.01 {
                self.todo_add_flash = (self.todo_add_flash - raw_dt * 3.2).max(0.0);
                dirty = true;
            }
        }
        if self.todo_focused {
            let prev_vis = self.caret_visible();
            self.caret_phase = (self.caret_phase + raw_dt / 1.06).rem_euclid(1.0);
            if self.caret_visible() != prev_vis {
                dirty = true;
            }
        } else {
            self.caret_phase = 0.0;
        }
        if let Some((id, rem)) = self.copied_flash {
            let next = rem - raw_dt;
            if next <= 0.0 {
                self.copied_flash = None;
            } else {
                self.copied_flash = Some((id, next));
            }
            dirty = true;
        }
        dirty
    }
}

/// Active 2.8 s screenshot preview shown inside the `"user"` bar pill after taking a screenshot.
#[derive(Debug, Clone)]
pub struct ScreenshotPeekState {
    pub image_bytes: Arc<[u8]>,
    pub clip_id: u64,
    pub cache_key: String,
    pub remaining_sec: f32,
    pub total_sec: f32,
    pub arrive_t: f32,
    pub waiting_for_fly: bool,
}

impl ScreenshotPeekState {
    pub fn new(clip_id: u64, image_bytes: Arc<[u8]>, waiting_for_fly: bool) -> Self {
        Self {
            cache_key: format!("shot-peek-{clip_id}"),
            image_bytes,
            clip_id,
            remaining_sec: 2.8,
            total_sec: 2.8,
            arrive_t: if waiting_for_fly { 0.0 } else { 1.0 },
            waiting_for_fly,
        }
    }

    pub fn progress_ratio(&self) -> f32 {
        (self.remaining_sec / self.total_sec.max(0.1)).clamp(0.0, 1.0)
    }

    /// Subtle arrival pop scale (`1.0 -> 1.08 -> 1.0`) when the flying screenshot lands in the pill.
    pub fn arrive_scale(&self) -> f32 {
        let t = self.arrive_t.clamp(0.0, 1.0);
        if t >= 1.0 {
            1.0
        } else {
            1.0 + 0.08 * (t * std::f32::consts::PI).sin() * (1.0 - t * 0.4)
        }
    }
}

/// Resolves the greeting display name: custom setting if non-blank, else Windows account name.
pub fn effective_display_name(custom: &str, env_fallback: &str) -> String {
    let c = custom.trim();
    if !c.is_empty() {
        return c.to_owned();
    }
    let e = env_fallback.trim();
    if !e.is_empty() {
        e.to_owned()
    } else {
        "User".to_owned()
    }
}

/// Returns a natural time-of-day greeting matching `infinity-v4`.
pub fn greeting_for_hour(hour: u16, name: &str) -> String {
    let prefix = match hour {
        5..=11 => "Good morning",
        12..=16 => "Good afternoon",
        17..=21 => "Good evening",
        _ => "Good night",
    };
    format!("{prefix}, {name}")
}

/// Account metadata + avatar + live update banner displayed by the `user` widget.
#[derive(Debug, Clone, PartialEq)]
pub struct UserState {
    pub display_name: String,
    pub greeting: String,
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
        let greeting = greeting_for_hour(12, &display_name);
        Self {
            initials: if initials.is_empty() {
                "U".to_owned()
            } else {
                initials
            },
            greeting,
            display_name,
            has_update,
            avatar_bytes: None,
            update_tag: None,
            update_downloading: false,
            update_progress: None,
            update_status: None,
        }
    }

    pub fn with_greeting(mut self, hour: u16) -> Self {
        self.greeting = greeting_for_hour(hour, &self.display_name);
        self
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_initials_and_greetings_with_custom_override() {
        let u = UserState::with_name("Harsh Patel".to_owned(), true);
        assert_eq!(u.initials, "HP");
        assert_eq!(effective_display_name("", "HARSH"), "HARSH");
        assert_eq!(effective_display_name("  Alex  ", "HARSH"), "Alex");
        assert_eq!(greeting_for_hour(8, "Harsh"), "Good morning, Harsh");
        assert_eq!(greeting_for_hour(14, "Harsh"), "Good afternoon, Harsh");
        assert_eq!(greeting_for_hour(19, "Harsh"), "Good evening, Harsh");
        assert_eq!(greeting_for_hour(2, "Harsh"), "Good night, Harsh");
    }

    #[test]
    fn home_tab_spring_and_slide_settle_cleanly() {
        let mut h = HomePanelState::default();
        h.on_tab_changed(HomeTab::Todo, MotionMode::Expressive);
        assert_eq!(h.tab_slide_dir, 1.0);
        assert!(h.needs_tick());
        for _ in 0..90 {
            h.step_dt(0.016, MotionMode::Expressive);
        }
        assert!((h.tab_pos - 1.0).abs() < 0.005);
        assert_eq!(h.tab_content_t, 1.0);
        assert!(!h.needs_tick());
    }

    #[test]
    fn home_preview_and_caret_animate_cleanly() {
        let mut h = HomePanelState::default();
        h.open_preview(42, MotionMode::Expressive);
        assert_eq!(h.preview_clip_id, Some(42));
        assert!(h.needs_tick());
        for _ in 0..40 {
            h.step_dt(0.016, MotionMode::Expressive);
        }
        assert!((h.preview_t - 1.0).abs() < 0.01);
        h.close_preview(MotionMode::Expressive);
        for _ in 0..40 {
            h.step_dt(0.016, MotionMode::Expressive);
        }
        assert_eq!(h.preview_clip_id, None);
        h.todo_focused = true;
        assert!(h.caret_visible());
        h.step_dt(0.7, MotionMode::Expressive);
        assert!(!h.caret_visible());
    }
}
