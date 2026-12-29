//! Native Win32 `EDIT` child control interop for full Unicode, IME, clipboard, selection,
//! password masking, multiline notes, and built-in UI Automation / Narrator support.
//!
//! Design decision (Phase 3): Rather than reimplementing IME composition, bidirectional
//! selection, undo/redo, and Narrator text patterns in custom DirectWrite code, WinBar 3.0
//! embeds native Win32 `EDIT` controls where text editing is required.

use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, ES_AUTOHSCROLL, ES_MULTILINE, ES_PASSWORD,
    GetWindowTextLengthW, GetWindowTextW, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
    SetWindowTextW, WINDOW_STYLE, WS_BORDER, WS_CHILD, WS_TABSTOP, WS_VISIBLE,
};
use windows::core::HSTRING;

use crate::error::{Result, WinBarError};

/// Options configuring a native Win32 `EDIT` child control.
#[derive(Debug, Clone, Copy, Default)]
pub struct TextBoxOptions {
    pub password: bool,
    pub multiline: bool,
}

/// RAII wrapper around a native Win32 `EDIT` child HWND.
pub struct NativeTextBox {
    hwnd: HWND,
}

impl NativeTextBox {
    pub fn create(
        parent: HWND,
        x_px: i32,
        y_px: i32,
        w_px: i32,
        h_px: i32,
        initial: &str,
        opts: TextBoxOptions,
    ) -> Result<Self> {
        let hmod = unsafe { GetModuleHandleW(None) }.map_err(|err| WinBarError::Window {
            operation: "GetModuleHandleW(EDIT)",
            win_error: err.code().0 as u32,
        })?;
        let mut style = WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | WS_BORDER.0;
        if opts.password {
            style |= ES_PASSWORD as u32;
        }
        if opts.multiline {
            style |= ES_MULTILINE as u32;
        } else {
            style |= ES_AUTOHSCROLL as u32;
        }
        let cls = HSTRING::from("EDIT");
        let txt = HSTRING::from(initial);
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                &cls,
                &txt,
                WINDOW_STYLE(style),
                x_px,
                y_px,
                w_px.max(10),
                h_px.max(16),
                Some(parent),
                None,
                Some(HINSTANCE(hmod.0)),
                None,
            )
        }
        .map_err(|err| WinBarError::Window {
            operation: "CreateWindowExW(EDIT)",
            win_error: err.code().0 as u32,
        })?;
        Ok(Self { hwnd })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn set_bounds(&self, x_px: i32, y_px: i32, w_px: i32, h_px: i32) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                x_px,
                y_px,
                w_px.max(10),
                h_px.max(16),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn set_text(&self, text: &str) {
        let wide = HSTRING::from(text);
        unsafe {
            let _ = SetWindowTextW(self.hwnd, &wide);
        }
    }

    pub fn text(&self) -> String {
        unsafe {
            let len = GetWindowTextLengthW(self.hwnd);
            if len <= 0 {
                return String::new();
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(self.hwnd, &mut buf);
            String::from_utf16_lossy(&buf[..copied.max(0) as usize])
        }
    }
}

impl Drop for NativeTextBox {
    fn drop(&mut self) {
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}
