//! Click-through floating overlay that flies a captured screenshot thumbnail along a smooth
//! spring arc straight into the `"user"` Home Panel bar pill (~320 ms).

use std::sync::Arc;
use std::time::Instant;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GWLP_USERDATA, PostMessageW, SW_SHOWNOACTIVATE, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    HWND_TOPMOST, RegisterClassExW, SWP_NOACTIVATE,
};
use windows::core::{HSTRING, PCWSTR};

use crate::render::compositor::CompositionHost;
use crate::render::glass::Rgba;
use crate::render::device::GpuDevice;
use crate::ui::Rect;
use crate::ui::controls::{make_brush, stroke_rr};

const FLY_CLASS: &str = "WinBarV3ShotFly";
static REGISTER_FLY: std::sync::Once = std::sync::Once::new();
pub const FLY_DURATION_SEC: f32 = 0.34;

pub struct ShotFlyAnim {
    pub hwnd: HWND,
    pub host: CompositionHost,
    pub image_bytes: Arc<[u8]>,
    pub cache_key: String,
    pub start_px: (f32, f32, f32, f32), // x, y, w, h in overlay-local px
    pub end_px: (f32, f32, f32, f32),
    pub win_w_dip: f32,
    pub win_h_dip: f32,
    pub started: Instant,
    pub finished: bool,
}

unsafe extern "system" fn fly_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Spawns a non-activating click-through overlay spanning the target monitor from `(mon_l, mon_t)`
/// that flies `image_bytes` into `dest_rect_px` (screen coords) and posts `done_msg` on arrival.
#[allow(clippy::too_many_arguments)]
pub fn spawn_shot_fly(
    gpu: &GpuDevice,
    mon_l: i32,
    mon_t: i32,
    mon_w: i32,
    mon_h: i32,
    dpi: u32,
    clip_id: u64,
    image_bytes: Arc<[u8]>,
    dest_screen_px: (f32, f32, f32, f32),
    bar_hwnd: HWND,
) -> Option<ShotFlyAnim> {
    let hmod = unsafe { GetModuleHandleW(None) }.ok()?;
    let cls = HSTRING::from(FLY_CLASS);
    let title = HSTRING::from("ShotFly");
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(fly_wnd_proc),
        hInstance: HINSTANCE(hmod.0),
        lpszClassName: PCWSTR(cls.as_ptr()),
        ..Default::default()
    };
    REGISTER_FLY.call_once(|| unsafe {
        let _ = RegisterClassExW(&wc);
    });
    let w_px = mon_w.max(1);
    let h_px = mon_h.max(1);
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_TOOLWINDOW
                | WS_EX_TOPMOST
                | WS_EX_TRANSPARENT
                | WS_EX_NOACTIVATE
                | WS_EX_LAYERED,
            &cls,
            &title,
            WS_POPUP,
            mon_l,
            mon_t,
            w_px,
            h_px,
            None,
            None,
            Some(HINSTANCE(hmod.0)),
            None,
        )
    }
    .ok()?;
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, bar_hwnd.0 as isize);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            mon_l,
            mon_t,
            w_px,
            h_px,
            SWP_NOACTIVATE,
        );
    }
    let host = match CompositionHost::new_with_options(hwnd, gpu, w_px as u32, h_px as u32, 0.0, false)
    {
        Ok(h) => h,
        Err(_) => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return None;
        }
    };
    let scale = dpi.max(96) as f32 / 96.0;
    let sw = 180.0 * scale;
    let sh = 112.0 * scale;
    let start_px = (
        (w_px as f32 - sw) * 0.5,
        (h_px as f32 - sh) * 0.44,
        sw,
        sh,
    );
    let end_px = (
        dest_screen_px.0 - mon_l as f32,
        dest_screen_px.1 - mon_t as f32,
        dest_screen_px.2.max(22.0 * scale),
        dest_screen_px.3.max(18.0 * scale),
    );
    let anim = ShotFlyAnim {
        hwnd,
        host,
        image_bytes,
        cache_key: format!("shot-fly-{clip_id}"),
        start_px,
        end_px,
        win_w_dip: w_px as f32 / scale,
        win_h_dip: h_px as f32 / scale,
        started: Instant::now(),
        finished: false,
    };
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    Some(anim)
}

impl ShotFlyAnim {
    /// Renders one frame of the arc-flight animation; returns `true` when complete.
    pub fn step_and_draw(&mut self, dpi: u32, accent: Rgba) -> bool {
        let raw_t = (self.started.elapsed().as_secs_f32() / FLY_DURATION_SEC).clamp(0.0, 1.0);
        // Smooth ease-in-out cubic with slight upward arc lift.
        let t = if raw_t < 0.5 {
            4.0 * raw_t * raw_t * raw_t
        } else {
            1.0 - (-2.0 * raw_t + 2.0).powi(3) * 0.5
        };
        let scale = dpi.max(96) as f32 / 96.0;
        let lerp = |a: f32, b: f32| a + (b - a) * t;
        let arc_lift = -26.0 * scale * (t * std::f32::consts::PI).sin();
        let x = lerp(self.start_px.0, self.end_px.0) / scale;
        let y = (lerp(self.start_px.1, self.end_px.1) + arc_lift) / scale;
        let w = lerp(self.start_px.2, self.end_px.2) / scale;
        let h = lerp(self.start_px.3, self.end_px.3) / scale;
        let radius = lerp(14.0, 5.5);
        let alpha = (1.0 - (raw_t - 0.80).max(0.0) / 0.20).clamp(0.0, 1.0);
        let dst = Rect::new(x, y, w, h);
        let key = self.cache_key.clone();
        let bytes = self.image_bytes.clone();
        let _ = self.host.draw_content(dpi, |dc, _, _| {
            if let Some(bmp) = crate::media::art::get_or_decode_bitmap(dc, &key, &bytes) {
                crate::media::art::draw_rounded_bitmap_alpha(dc, &bmp, dst, radius, alpha);
            }
            let rim = make_brush(
                dc,
                Rgba::new(accent.r, accent.g, accent.b, (185.0 * alpha).round() as u8),
            )?;
            stroke_rr(dc, dst, radius, &rim, 1.4);
            let _ = D2D_RECT_F::default();
            Ok(())
        });
        if raw_t >= 1.0 {
            self.finished = true;
            return true;
        }
        false
    }

    pub fn destroy(self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Posts a wakeup to `bar_hwnd` if needed (kept for completeness).
#[allow(dead_code)]
pub fn notify_landed(bar_hwnd: HWND, msg: u32) {
    unsafe {
        let _ = PostMessageW(Some(bar_hwnd), msg, WPARAM(0), LPARAM(0));
    }
}

