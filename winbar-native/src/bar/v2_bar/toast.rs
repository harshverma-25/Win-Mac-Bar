//! Floating non-activating Win32 window for the top-edge **Notification Toast Banner**.

use super::*;
use crate::widgets::render::toast_banner::{
    TOAST_H_DIP, TOAST_RADIUS_DIP, TOAST_W_DIP, draw_toast_banner, toast_dismiss_rect,
};

const TOAST_CLASS: &str = "WinBarV3Toast";
static REGISTER_TOAST_CLASS: std::sync::Once = std::sync::Once::new();

unsafe extern "system" fn toast_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let bar_raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if bar_raw != 0 {
        let bar_hwnd = HWND(bar_raw as *mut _);
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_MOUSEMOVE => {
                unsafe {
                    use windows::Win32::UI::Input::KeyboardAndMouse::{
                        TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
                    };
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    let _ = PostMessageW(Some(bar_hwnd), WM_APP_TOAST_MOVE, wparam, lparam);
                }
                return LRESULT(0);
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                unsafe {
                    let _ = PostMessageW(Some(bar_hwnd), WM_APP_TOAST_LEAVE, WPARAM(0), LPARAM(0));
                }
                return LRESULT(0);
            }
            WM_SETCURSOR if (lparam.0 & 0xFFFF) == 1 => {
                if let Ok(cur) = unsafe { LoadCursorW(None, IDC_HAND) } {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::SetCursor(Some(cur));
                    }
                    return LRESULT(1);
                }
            }
            WM_LBUTTONUP => {
                unsafe {
                    let _ = PostMessageW(Some(bar_hwnd), WM_APP_TOAST_CLICK, wparam, lparam);
                }
                return LRESULT(0);
            }
            _ => {}
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

impl UnifiedBarState {
    pub(super) fn destroy_toast_window(&mut self) {
        self.toast_host = None;
        self.toast_hovered = false;
        self.toast_x_hovered = false;
        if let Some(th) = self.toast_hwnd.take() {
            unsafe {
                let _ = DestroyWindow(th);
            }
        }
    }

    pub(super) fn sync_toast_window(&mut self) {
        let notif_enabled = {
            let l = &self.runtime.config().layout;
            l.left.iter().any(|w| w == "notifications")
                || l.right.iter().any(|w| w == "notifications")
        };
        let should_show = notif_enabled
            && self.notif_state.active_toast.is_some()
            && !self.notif_state.dnd_enabled
            && !self.fullscreen_hidden
            && self.popups.active_widget() != Some("notifications");
        if !should_show {
            if self.toast_hwnd.is_some() {
                self.destroy_toast_window();
            }
            return;
        }
        let scale = self.dpi.max(96) as f32 / 96.0;
        let w_px = (TOAST_W_DIP * scale).round().max(1.0) as i32;
        let h_px = (TOAST_H_DIP * scale).round().max(1.0) as i32;
        // Follow the bell anchor, including customized left/right bar layouts.
        // Ease out from directly beneath the icon without elastic overshoot.
        let anchor = self
            .hits
            .iter()
            .find(|h| h.wid == "notifications")
            .map(|h| h.rect)
            .unwrap_or_else(|| Rect::new(self.screen_w - 44.0, 0.0, 28.0, self.window_height));
        let t = self.notif_anim.toast_t.clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        let anchor_x = anchor.x + anchor.w * 0.5;
        let target_x =
            (anchor_x - TOAST_W_DIP * 0.5).clamp(8.0, (self.screen_w - TOAST_W_DIP - 8.0).max(8.0));
        let start_x = anchor_x - TOAST_W_DIP * 0.5;
        let x_dip = start_x + (target_x - start_x) * eased;
        let x_px = self.monitor_bounds.left + (x_dip * scale).round() as i32;
        let y_dip = self.window_height + 8.0 - (1.0 - eased) * 24.0;
        let y_px = self.screen_y + (y_dip * scale).round() as i32;

        let mut newly_created = false;
        if self.toast_hwnd.is_none() {
            let hmod = match unsafe { GetModuleHandleW(None) } {
                Ok(h) => h,
                Err(_) => return,
            };
            let cls = HSTRING::from(TOAST_CLASS);
            REGISTER_TOAST_CLASS.call_once(|| {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(toast_wnd_proc),
                    hInstance: HINSTANCE(hmod.0),
                    lpszClassName: PCWSTR(cls.as_ptr()),
                    ..Default::default()
                };
                unsafe {
                    let _ = RegisterClassExW(&wc);
                }
            });
            let hwnd = match unsafe {
                CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                    &cls,
                    PCWSTR::null(),
                    WS_POPUP,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    None,
                    None,
                    Some(HINSTANCE(hmod.0)),
                    None,
                )
            } {
                Ok(h) => h,
                Err(_) => return,
            };
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, self.bar_hwnd.0 as isize);
            }
            let r_px = TOAST_RADIUS_DIP * scale;
            let host = match CompositionHost::new_with_options(
                hwnd,
                &self.gpu,
                w_px as u32,
                h_px as u32,
                r_px,
                false,
            ) {
                Ok(h) => h,
                Err(_) => {
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                    return;
                }
            };
            self.toast_hwnd = Some(hwnd);
            self.toast_host = Some(host);
            newly_created = true;
        } else if let Some(th) = self.toast_hwnd {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
                    th,
                    None,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
                );
            }
        }

        // Paint the first frame BEFORE showing the window so no blank frame can flash.
        let _ = self.render_toast_window();
        if newly_created && let Some(th) = self.toast_hwnd {
            unsafe {
                let _ = ShowWindow(th, SW_SHOWNOACTIVATE);
            }
        }
    }

    pub(super) fn render_toast_window(&mut self) -> Result<()> {
        let Some(ref item) = self.notif_state.active_toast else {
            return Ok(());
        };
        let Some(host) = self.toast_host.as_mut() else {
            return Ok(());
        };
        let tok = self.runtime.tokens();
        let cfg = self.runtime.config();
        let blur_on =
            !tok.high_contrast && self.transparency_on && cfg.popup_blur && cfg.blur_strength > 0;
        let glass = resolve_glass_for_tokens(
            if blur_on {
                GlassMaterial::Frosted
            } else {
                GlassMaterial::Solid
            },
            &tok,
            cfg.bar_opacity as f32,
            cfg.blur_strength,
            GlassSurface::Popup,
            true,
            self.transparency_on,
        );
        if let Some(th) = self.toast_hwnd {
            if blur_on {
                let blur_rgb =
                    crate::render::glass::acrylic_tint_rgb(tok.popup_bg_rgb, tok.is_dark);
                let eff_a = crate::render::glass::acrylic_tint_alpha(
                    cfg.bar_opacity as f32,
                    cfg.blur_strength,
                    tok.is_dark,
                );
                crate::render::win32_blur::apply_window_acrylic(
                    th,
                    blur_rgb,
                    eff_a,
                    cfg.blur_strength,
                );
            } else {
                crate::render::win32_blur::clear_window_blur(th);
            }
        }
        host.apply_glass(&glass)?;
        let factory = self.gpu.d2d_factory.clone();
        let dpi = self.dpi;
        let progress = self.notif_anim.toast_progress;
        let enter_t = self.notif_anim.toast_t.clamp(0.0, 1.0);
        let hovered = self.toast_hovered;
        let x_hov = self.toast_x_hovered;
        let text = &mut self.text;
        let item_ref = item;
        host.draw_content(dpi, |dc, _, _| {
            draw_toast_banner(
                dc, &factory, text, item_ref, progress, enter_t, hovered, x_hov, &tok,
            )
        })
    }

    pub(super) fn handle_toast_click(&mut self, lparam: LPARAM) {
        let scale = self.dpi.max(96) as f32 / 96.0;
        let x = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
        let hit_x = toast_dismiss_rect().contains(x, y);
        self.notif_state.dismiss_toast();
        if self.notif_state.active_toast.is_some() {
            self.notif_anim.toast_progress = 1.0;
        }
        self.sync_toast_window();
        self.sync_notif_anim_timer();
        if !hit_x {
            let anchor = self
                .hits
                .iter()
                .find(|h| h.wid == "notifications")
                .map(|h| h.rect)
                .unwrap_or_else(|| Rect::new(self.screen_w - 60.0, 0.0, 30.0, self.window_height));
            let _ = self.toggle_popup_for("notifications", anchor);
        }
    }
}
