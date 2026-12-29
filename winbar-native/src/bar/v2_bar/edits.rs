use super::*;

impl UnifiedBarState {
    pub(super) fn destroy_pw_edit(&mut self) {
        if let Some(eh) = self.cc_pw_hwnd.take() {
            unsafe {
                let _ = DestroyWindow(eh);
            }
        }
    }

    pub(super) fn read_notes_edit_text(&self) -> Option<String> {
        let eh = self.notes_edit_hwnd?;
        let len = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowTextLengthW(eh) };
        if len < 0 {
            return None;
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let got = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(eh, &mut buf) };
        Some(String::from_utf16_lossy(&buf[..(got.max(0) as usize)]))
    }

    pub(super) fn flush_notes_save(&mut self) {
        if let Some(txt) = self.read_notes_edit_text() {
            self.widget_notes_cache.set_text(txt);
        }
        if self.widget_notes_cache.dirty {
            let path = self.runtime.data_dir.join("notes.json");
            if let Err(err) = self.widget_notes_cache.save_atomic(&path) {
                self.widget_notes_cache.last_error = Some(err.clone());
                tracing::warn!(error = %err, "Notes atomic save failed");
            }
        }
    }

    pub(super) fn set_notes_edit_text(&self, text: &str) {
        if let Some(eh) = self.notes_edit_hwnd {
            let wide = HSTRING::from(text);
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(eh, &wide);
            }
        }
    }

    pub(super) fn destroy_notes_edit(&mut self) {
        if self.notes_edit_hwnd.is_some() {
            self.flush_notes_save();
        }
        if let Some(eh) = self.notes_edit_hwnd.take() {
            unsafe {
                let _ = DestroyWindow(eh);
            }
        }
    }

    pub(super) fn sync_notes_edit(&mut self) {
        if self.popups.active_widget() != Some("notes") {
            self.destroy_notes_edit();
            return;
        }
        if self.notes_edit_hwnd.is_some() {
            return;
        }
        let Some(parent) = self.popup_hwnd else {
            return;
        };
        let scale = self.dpi.max(96) as f32 / 96.0;
        // Sit neatly inside the LEFT split panel (`344 DIP` divider), leaving File Shelf open!
        let x = ((14.0 + 10.0) * scale).round() as i32;
        let y = ((74.0 + 10.0) * scale).round() as i32;
        let w = ((320.0 - 20.0) * scale).round().max(60.0) as i32;
        let h = ((self.popup_h_dip - 102.0 - 20.0) * scale)
            .round()
            .max(40.0) as i32;
        let cls = HSTRING::from("EDIT");
        let initial = HSTRING::from(self.widget_notes_cache.text.as_str());
        let hmod = unsafe { GetModuleHandleW(None) }
            .ok()
            .map(|m| HINSTANCE(m.0));
        // ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | WS_VSCROLL
        let style_bits: u32 = 0x0004 | 0x0040 | 0x1000 | 0x0020_0000;
        if let Ok(eh) = unsafe {
            CreateWindowExW(
                Default::default(),
                &cls,
                &initial,
                WS_CHILD
                    | WS_VISIBLE
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(style_bits),
                x,
                y,
                w,
                h,
                Some(parent),
                None,
                hmod,
                None,
            )
        } {
            self.apply_edit_theme(eh, 12.0);
            self.notes_edit_hwnd = Some(eh);
            unsafe {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(eh));
            }
        }
    }

    pub(super) fn apply_edit_theme(&mut self, eh: HWND, font_dip: f32) {
        let dark = self.runtime.tokens().is_dark;
        let scale = self.dpi.max(96) as f32 / 96.0;
        let h_px = -(font_dip * scale).round().max(12.0) as i32;
        if let Some(old_f) = self.edit_font.take() {
            unsafe {
                let _ = DeleteObject(old_f);
            }
        }
        let fam = HSTRING::from("Segoe UI Variable Text");
        let font = unsafe {
            CreateFontW(
                h_px,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                windows::Win32::Graphics::Gdi::FONT_CHARSET(1),
                windows::Win32::Graphics::Gdi::FONT_OUTPUT_PRECISION(0),
                windows::Win32::Graphics::Gdi::FONT_CLIP_PRECISION(0),
                windows::Win32::Graphics::Gdi::FONT_QUALITY(5),
                0,
                PCWSTR(fam.as_ptr()),
            )
        };
        if !font.0.is_null() {
            let hobj = HGDIOBJ(font.0);
            unsafe {
                let _ = SendMessageW(
                    eh,
                    WM_SETFONT,
                    Some(WPARAM(hobj.0 as usize)),
                    Some(LPARAM(1)),
                );
            }
            self.edit_font = Some(hobj);
        }
        if let Some(old_b) = self.edit_bg_brush.take() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(old_b.0));
            }
        }
        let bg_rgb =
            crate::render::glass::acrylic_tint_rgb(self.runtime.tokens().popup_bg_rgb, dark);
        let fg_rgb = self.runtime.tokens().fg;
        let colorref = windows::Win32::Foundation::COLORREF(
            ((bg_rgb.2 as u32) << 16) | ((bg_rgb.1 as u32) << 8) | (bg_rgb.0 as u32),
        );
        let fg_ref = ((fg_rgb.b as u32) << 16) | ((fg_rgb.g as u32) << 8) | (fg_rgb.r as u32);
        let hbrush = unsafe { CreateSolidBrush(colorref) };
        self.edit_bg_brush = Some(hbrush);
        if let Some(ph) = self.popup_hwnd {
            let prop_d = HSTRING::from(PROP_POPUP_DARK);
            let prop_b = HSTRING::from(PROP_POPUP_BRUSH);
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::SetPropW(
                    ph,
                    PCWSTR(prop_d.as_ptr()),
                    Some(windows::Win32::Foundation::HANDLE(
                        ((fg_ref << 1) | u32::from(dark)) as usize as *mut _,
                    )),
                );
                let _ = windows::Win32::UI::WindowsAndMessaging::SetPropW(
                    ph,
                    PCWSTR(prop_b.as_ptr()),
                    Some(windows::Win32::Foundation::HANDLE(hbrush.0)),
                );
            }
        }
    }

    pub(super) fn sync_pw_edit(&mut self) {
        let wants = self.popups.active_widget() == Some("control_center")
            && self.cc_state.page == ControlCenterPage::Wifi
            && self.cc_state.wifi_password_target.is_some();
        if !wants {
            self.destroy_pw_edit();
            return;
        }
        if self.cc_pw_hwnd.is_some() {
            return;
        }
        let Some(parent) = self.popup_hwnd else {
            return;
        };
        let scale = self.dpi.max(96) as f32 / 96.0;
        let x = ((12.0 + 14.0 + 8.0) * scale).round() as i32;
        let y = ((52.0 + 44.0 + 6.0) * scale).round() as i32;
        let w = ((self.popup_w_dip - 24.0 - 28.0 - 16.0) * scale)
            .round()
            .max(60.0) as i32;
        let h = ((36.0 - 12.0) * scale).round().max(18.0) as i32;
        let cls = HSTRING::from("EDIT");
        let empty = HSTRING::from("");
        let hmod = unsafe { GetModuleHandleW(None) }
            .ok()
            .map(|m| HINSTANCE(m.0));
        if let Ok(eh) = unsafe {
            CreateWindowExW(
                Default::default(),
                &cls,
                &empty,
                WS_CHILD
                    | WS_VISIBLE
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                        ES_PASSWORD | ES_AUTOHSCROLL,
                    ),
                x,
                y,
                w,
                h,
                Some(parent),
                None,
                hmod,
                None,
            )
        } {
            self.apply_edit_theme(eh, 13.0);
            let cue = HSTRING::from("Enter Wi-Fi password");
            unsafe {
                SetWindowLongPtrW(eh, windows::Win32::UI::WindowsAndMessaging::GWLP_ID, 3);
                let _ = SetWindowSubclass(
                    eh,
                    Some(edit_subclass_proc),
                    EDIT_SUBCLASS_ID,
                    self.bar_hwnd.0 as usize,
                );
                let _ = SendMessageW(
                    eh,
                    EM_SETCUEBANNER,
                    Some(WPARAM(1)),
                    Some(LPARAM(cue.as_ptr() as isize)),
                );
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(eh));
            }
            self.cc_pw_hwnd = Some(eh);
        }
    }

    pub(super) fn read_pw_edit_text(&self) -> String {
        let Some(eh) = self.cc_pw_hwnd else {
            return String::new();
        };
        let len = unsafe { GetWindowTextLengthW(eh) };
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let got = unsafe { GetWindowTextW(eh, &mut buf) };
        if got <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..got as usize])
    }

    pub(super) fn destroy_spot_edit(&mut self) {
        if let Some(eh) = self.spot_edit_hwnd.take() {
            unsafe {
                let _ = DestroyWindow(eh);
            }
        }
    }

    pub(super) fn sync_spot_edit(&mut self) {
        // Rendered directly in Direct2D over WS_EX_NOREDIRECTIONBITMAP so text and placeholder
        // always composite cleanly on frosted Acrylic glass (no invisible GDI child).
        self.destroy_spot_edit();
        self.spot_state.native_edit_active = false;
    }

    pub(super) fn read_spot_edit_text(&self) -> String {
        let Some(eh) = self.spot_edit_hwnd else {
            return String::new();
        };
        let len = unsafe { GetWindowTextLengthW(eh) };
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let got = unsafe { GetWindowTextW(eh, &mut buf) };
        if got <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..got as usize])
    }

    pub(super) fn set_spot_edit_text(&self, text: &str) {
        if let Some(eh) = self.spot_edit_hwnd {
            let wide = HSTRING::from(text);
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(eh, &wide);
            }
        }
    }

    pub(super) fn destroy_media_edit(&mut self) {
        if let Some(eh) = self.media_edit_hwnd.take() {
            unsafe {
                let _ = DestroyWindow(eh);
            }
        }
        self.runtime.media.search_edit_active = false;
    }

    pub(super) fn sync_media_edit(&mut self) {
        // Rendered directly in Direct2D over WS_EX_NOREDIRECTIONBITMAP so text, placeholder,
        // and caret always composite cleanly on frosted Acrylic glass (no invisible GDI child).
        self.destroy_media_edit();
        self.runtime.media.search_edit_active = false;
    }

    pub(super) fn read_media_edit_text(&self) -> String {
        let Some(eh) = self.media_edit_hwnd else {
            return String::new();
        };
        let len = unsafe { GetWindowTextLengthW(eh) };
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let got = unsafe { GetWindowTextW(eh, &mut buf) };
        if got <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..got as usize])
    }
}
