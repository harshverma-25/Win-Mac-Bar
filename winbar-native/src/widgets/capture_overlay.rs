//! Built-in instant frozen-frame capture overlay (zero Snipping Tool cold-start!).
//!
//! Matches PixelPerch's fast zero-dependency Windows stack:
//! - Instant `BitBlt` -> top-down BGRA frozen frame (`~8-20 ms`).
//! - Top-level window snapping via `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)`.
//! - Hardware Direct2D `ID2D1HwndRenderTarget` with crisp dimmed cutout, accent outline,
//!   corner handles, and live `W × H px` pill.
//! - Interactions: drag area, click hovered window, `Enter` fullscreen, `Esc`/right-click cancel.

use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_PROPERTIES, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_IMMEDIATELY, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, GWLP_USERDATA,
    GetClassNameW, GetMessageW, GetWindowLongPtrW, IDC_CROSS, IsIconic, IsWindowVisible,
    LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SW_SHOW, SetCursor, SetForegroundWindow,
    SetWindowLongPtrW, TranslateMessage, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    WS_VISIBLE,
};
use windows::core::BOOL;
use windows::core::{HSTRING, PCWSTR};
use windows_numerics::Vector2;

use crate::widgets::screenshot::{CapturedRegion, capture_monitor_bgra, crop_bgra};

const OVERLAY_CLASS: &str = "WinBarV3CaptureOverlay";
const WM_ERASEBKGND: u32 = 0x0014;
const WM_PAINT: u32 = 0x000F;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_KEYDOWN: u32 = 0x0100;
const WM_SETCURSOR: u32 = 0x0020;
const VK_ESCAPE: usize = 0x1B;
const VK_RETURN: usize = 0x0D;

static REGISTER_CLASS: std::sync::Once = std::sync::Once::new();

#[derive(Debug, Clone, Copy)]
struct SnapRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl SnapRect {
    fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
    fn width(&self) -> i32 {
        (self.right - self.left).max(0)
    }
    fn height(&self) -> i32 {
        (self.bottom - self.top).max(0)
    }
}

struct EnumCtx {
    mon_left: i32,
    mon_top: i32,
    mon_right: i32,
    mon_bottom: i32,
    my_pid: u32,
    out: Vec<SnapRect>,
}

unsafe extern "system" fn enum_windows_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut EnumCtx) };
    if unsafe { !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() } {
        return BOOL(1);
    }
    let mut pid = 0u32;
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == ctx.my_pid {
        return BOOL(1);
    }
    let mut cloaked: u32 = 0;
    let _ = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    if cloaked != 0 {
        return BOOL(1);
    }
    let mut cls_buf = [0u16; 64];
    let cls_len = unsafe { GetClassNameW(hwnd, &mut cls_buf) };
    if cls_len > 0 {
        let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
        if matches!(
            cls.as_str(),
            "Progman"
                | "WorkerW"
                | "Shell_TrayWnd"
                | "Shell_SecondaryTrayWnd"
                | "Windows.UI.Core.CoreWindow"
                | OVERLAY_CLASS
        ) {
            return BOOL(1);
        }
    }
    let mut rc = RECT::default();
    let ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut rc as *mut RECT).cast::<c_void>(),
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .is_ok();
    if !ok {
        return BOOL(1);
    }
    let left = rc.left.max(ctx.mon_left) - ctx.mon_left;
    let top = rc.top.max(ctx.mon_top) - ctx.mon_top;
    let right = rc.right.min(ctx.mon_right) - ctx.mon_left;
    let bottom = rc.bottom.min(ctx.mon_bottom) - ctx.mon_top;
    if right - left >= 24 && bottom - top >= 24 {
        ctx.out.push(SnapRect {
            left,
            top,
            right,
            bottom,
        });
    }
    BOOL(1)
}

fn enumerate_snap_windows(mon: RECT) -> Vec<SnapRect> {
    let mut ctx = EnumCtx {
        mon_left: mon.left,
        mon_top: mon.top,
        mon_right: mon.right,
        mon_bottom: mon.bottom,
        my_pid: std::process::id(),
        out: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_windows_cb),
            LPARAM(&mut ctx as *mut EnumCtx as isize),
        );
    }
    ctx.out
}

struct OverlayState {
    frame: CapturedRegion,
    snap_rects: Vec<SnapRect>,
    rt: ID2D1HwndRenderTarget,
    bg_bmp: ID2D1Bitmap,
    text_fmt: Option<IDWriteTextFormat>,
    accent: D2D1_COLOR_F,
    dpi_scale: f32,
    dragging: bool,
    drag_start: (i32, i32),
    drag_cur: (i32, i32),
    hover_win: Option<SnapRect>,
    result: Option<CapturedRegion>,
    done: bool,
}

impl OverlayState {
    fn active_selection(&self) -> Option<SnapRect> {
        if self.dragging {
            let left = self.drag_start.0.min(self.drag_cur.0);
            let top = self.drag_start.1.min(self.drag_cur.1);
            let right = self.drag_start.0.max(self.drag_cur.0);
            let bottom = self.drag_start.1.max(self.drag_cur.1);
            if right - left >= 4 && bottom - top >= 4 {
                return Some(SnapRect {
                    left,
                    top,
                    right,
                    bottom,
                });
            }
        }
        self.hover_win
    }

    fn paint(&self) {
        let w = self.frame.w as f32;
        let h = self.frame.h as f32;
        unsafe {
            self.rt.BeginDraw();
            // 1. Frozen desktop screenshot 1:1 (zero lag, zero tearing).
            self.rt.DrawBitmap(
                &self.bg_bmp,
                Some(&D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: w,
                    bottom: h,
                }),
                1.0,
                windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                None,
            );

            let dim_col = D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.44,
            };
            if let Ok(dim_b) = self.rt.CreateSolidColorBrush(&dim_col, None) {
                if let Some(sel) = self.active_selection() {
                    let (sl, st, sr, sb) = (
                        sel.left as f32,
                        sel.top as f32,
                        sel.right as f32,
                        sel.bottom as f32,
                    );
                    // 4 crisp outer dimmed bands around clear cutout.
                    self.rt.FillRectangle(
                        &D2D_RECT_F {
                            left: 0.0,
                            top: 0.0,
                            right: w,
                            bottom: st,
                        },
                        &dim_b,
                    );
                    self.rt.FillRectangle(
                        &D2D_RECT_F {
                            left: 0.0,
                            top: sb,
                            right: w,
                            bottom: h,
                        },
                        &dim_b,
                    );
                    self.rt.FillRectangle(
                        &D2D_RECT_F {
                            left: 0.0,
                            top: st,
                            right: sl,
                            bottom: sb,
                        },
                        &dim_b,
                    );
                    self.rt.FillRectangle(
                        &D2D_RECT_F {
                            left: sr,
                            top: st,
                            right: w,
                            bottom: sb,
                        },
                        &dim_b,
                    );

                    // Crisp accent selection border + corner ticks.
                    if let Ok(acc_b) = self.rt.CreateSolidColorBrush(&self.accent, None) {
                        let stroke = (2.0 * self.dpi_scale).max(1.5);
                        self.rt.DrawRectangle(
                            &D2D_RECT_F {
                                left: sl,
                                top: st,
                                right: sr,
                                bottom: sb,
                            },
                            &acc_b,
                            stroke,
                            None,
                        );
                        // Corner ticks while actively dragging.
                        if self.dragging {
                            let tick = (14.0 * self.dpi_scale)
                                .min((sr - sl) * 0.3)
                                .min((sb - st) * 0.3);
                            let thick = stroke * 1.9;
                            let white = D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: 0.96,
                            };
                            if let Ok(wb) = self.rt.CreateSolidColorBrush(&white, None) {
                                for (cx, cy, dx, dy) in [
                                    (sl, st, 1.0, 1.0),
                                    (sr, st, -1.0, 1.0),
                                    (sl, sb, 1.0, -1.0),
                                    (sr, sb, -1.0, -1.0),
                                ] {
                                    self.rt.DrawLine(
                                        Vector2 { X: cx, Y: cy },
                                        Vector2 {
                                            X: cx + dx * tick,
                                            Y: cy,
                                        },
                                        &wb,
                                        thick,
                                        None,
                                    );
                                    self.rt.DrawLine(
                                        Vector2 { X: cx, Y: cy },
                                        Vector2 {
                                            X: cx,
                                            Y: cy + dy * tick,
                                        },
                                        &wb,
                                        thick,
                                        None,
                                    );
                                }
                            }
                        }

                        // Floating `W × H px` pill badge above or inside selection.
                        if let Some(ref tf) = self.text_fmt {
                            let label = format!("{} × {}", sel.width(), sel.height());
                            let pw = 92.0 * self.dpi_scale;
                            let ph = 24.0 * self.dpi_scale;
                            let py = if st > ph + 10.0 {
                                st - ph - 6.0
                            } else {
                                st + 8.0
                            };
                            let px = sl.clamp(6.0, (w - pw - 6.0).max(6.0));
                            let pill_r = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: px,
                                    top: py,
                                    right: px + pw,
                                    bottom: py + ph,
                                },
                                radiusX: 6.0 * self.dpi_scale,
                                radiusY: 6.0 * self.dpi_scale,
                            };
                            let pill_bg = D2D1_COLOR_F {
                                r: 0.08,
                                g: 0.09,
                                b: 0.12,
                                a: 0.88,
                            };
                            if let Ok(pbg) = self.rt.CreateSolidColorBrush(&pill_bg, None) {
                                self.rt.FillRoundedRectangle(&pill_r, &pbg);
                            }
                            let white = D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: 1.0,
                            };
                            if let Ok(wb) = self.rt.CreateSolidColorBrush(&white, None) {
                                let txt_w: Vec<u16> = label.encode_utf16().collect();
                                self.rt.DrawText(
                                    &txt_w,
                                    tf,
                                    &pill_r.rect,
                                    &wb,
                                    windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE,
                                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                );
                            }
                        }
                    }
                } else {
                    self.rt.FillRectangle(
                        &D2D_RECT_F {
                            left: 0.0,
                            top: 0.0,
                            right: w,
                            bottom: h,
                        },
                        &dim_b,
                    );
                }
            }
            let _ = self.rt.EndDraw(None, None);
        }
    }
}

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut OverlayState;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *ptr };

    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_SETCURSOR => {
            if let Ok(cur) = unsafe { LoadCursorW(None, IDC_CROSS) } {
                unsafe { SetCursor(Some(cur)) };
            }
            return LRESULT(1);
        }
        WM_PAINT => {
            st.paint();
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::ValidateRect(Some(hwnd), None);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if st.dragging {
                st.drag_cur = (x, y);
            } else {
                st.hover_win = st.snap_rects.iter().find(|r| r.contains(x, y)).copied();
            }
            st.paint();
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            st.dragging = true;
            st.drag_start = (x, y);
            st.drag_cur = (x, y);
            unsafe {
                let _ = SetCapture(hwnd);
            }
            st.paint();
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if st.dragging {
                st.drag_cur = (x, y);
                let sel = st.active_selection();
                st.dragging = false;
                if let Some(r) = sel {
                    st.result = crop_bgra(
                        &st.frame.bgra,
                        st.frame.w,
                        st.frame.h,
                        st.frame.x,
                        st.frame.y,
                        r.left,
                        r.top,
                        r.width() as u32,
                        r.height() as u32,
                    );
                }
                st.done = true;
            }
            // Drop `&mut OverlayState` borrow before calling `ReleaseCapture()` (avoids re-entrant UB).
            let done = st.done;
            let _ = st;
            unsafe {
                let _ = ReleaseCapture();
            }
            if done {
                unsafe { PostQuitMessage(0) };
            }
            return LRESULT(0);
        }
        0x0215 /* WM_CAPTURECHANGED */ => {
            st.dragging = false;
            return LRESULT(0);
        }
        0x0010 /* WM_CLOSE */ => {
            st.result = None;
            st.done = true;
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        0x0002 /* WM_DESTROY */ => {
            st.done = true;
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        WM_RBUTTONDOWN => {
            st.result = None;
            st.done = true;
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE {
                st.result = None;
                st.done = true;
                unsafe { PostQuitMessage(0) };
                return LRESULT(0);
            }
            if wparam.0 == VK_RETURN {
                st.result = Some(st.frame.clone());
                st.done = true;
                unsafe { PostQuitMessage(0) };
                return LRESULT(0);
            }
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Runs the instant frozen-frame capture overlay over `monitor_bounds`.
/// Returns `Some(CapturedRegion)` on drag / window click / `Enter`, or `None` on `Esc` / right-click.
pub fn run_capture_overlay(
    monitor_bounds: RECT,
    dpi: u32,
    accent_rgba: (u8, u8, u8),
) -> Option<CapturedRegion> {
    let w = monitor_bounds.right - monitor_bounds.left;
    let h = monitor_bounds.bottom - monitor_bounds.top;
    if w <= 0 || h <= 0 {
        return None;
    }

    // 1. Capture desktop BEFORE creating overlay window (zero Snipping Tool!).
    let frame = capture_monitor_bgra(monitor_bounds.left, monitor_bounds.top, w, h).ok()?;
    let snap_rects = enumerate_snap_windows(monitor_bounds);
    let dpi_scale = dpi.max(96) as f32 / 96.0;

    let hinst = unsafe { GetModuleHandleW(None) }.ok()?;
    let cls_h = HSTRING::from(OVERLAY_CLASS);
    REGISTER_CLASS.call_once(|| {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(overlay_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(cls_h.as_ptr()),
            hCursor: unsafe { LoadCursorW(None, IDC_CROSS) }.unwrap_or_default(),
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassW(&wc);
        }
    });

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(cls_h.as_ptr()),
            PCWSTR::null(),
            WS_POPUP | WS_VISIBLE,
            monitor_bounds.left,
            monitor_bounds.top,
            w,
            h,
            None,
            None,
            Some(hinst.into()),
            None,
        )
    }
    .ok()?;
    struct DestroyOnDrop(HWND);
    impl Drop for DestroyOnDrop {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }
    let _hwnd_guard = DestroyOnDrop(hwnd);

    let factory: ID2D1Factory =
        unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }.ok()?;
    let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
        dpiX: 96.0,
        dpiY: 96.0,
        ..Default::default()
    };
    let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
        hwnd,
        pixelSize: D2D_SIZE_U {
            width: w as u32,
            height: h as u32,
        },
        presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
    };
    let rt = unsafe { factory.CreateHwndRenderTarget(&rt_props, &hwnd_props) }.ok()?;
    let bmp_props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_IGNORE,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    let bg_bmp = unsafe {
        rt.CreateBitmap(
            D2D_SIZE_U {
                width: frame.w,
                height: frame.h,
            },
            Some(frame.bgra.as_ptr().cast()),
            frame.w * 4,
            &bmp_props,
        )
    }
    .ok()?;

    let dw_factory: Option<IDWriteFactory> =
        unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.ok();
    let text_fmt = dw_factory.and_then(|dw| {
        let fam = HSTRING::from("Segoe UI");
        let loc = HSTRING::from("");
        let fmt = unsafe {
            dw.CreateTextFormat(
                &fam,
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                12.0 * dpi_scale,
                &loc,
            )
        }
        .ok()?;
        unsafe {
            let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        Some(fmt)
    });

    let mut state = Box::new(OverlayState {
        frame,
        snap_rects,
        rt,
        bg_bmp,
        text_fmt,
        accent: D2D1_COLOR_F {
            r: accent_rgba.0 as f32 / 255.0,
            g: accent_rgba.1 as f32 / 255.0,
            b: accent_rgba.2 as f32 / 255.0,
            a: 0.96,
        },
        dpi_scale,
        dragging: false,
        drag_start: (0, 0),
        drag_cur: (0, 0),
        hover_win: None,
        result: None,
        done: false,
    });

    unsafe {
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            (&mut *state as *mut OverlayState) as isize,
        );
        let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
    state.paint();

    let mut msg = MSG::default();
    loop {
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
    }
    state.result.take()
}
