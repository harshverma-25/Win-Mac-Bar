//! Signature click-through GPU animation: captured screenshot shrinks along a smooth curved
//! arc with rounded-corner morph, soft shadow, and shutter flash right into WinBar's Screenshot icon!

use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1Factory,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, PostMessageW, RegisterClassW, ULW_ALPHA,
    UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
};
use windows::core::{HSTRING, PCWSTR};

use crate::widgets::screenshot::{CapturedRegion, fly_anim_sample};

const FLY_CLASS: &str = "WinBarV3CaptureFlyOverlay";
static REGISTER_FLY: std::sync::Once = std::sync::Once::new();

unsafe extern "system" fn fly_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Spawns the non-blocking shrink-and-fly animation thread.
/// Posts `landed_msg` to `notify_hwnd` right as the thumbnail arrives at `(dst_cx_px, dst_cy_px)`.
#[allow(clippy::too_many_arguments)]
pub fn spawn_fly_to_icon_animation(
    region: CapturedRegion,
    monitor_bounds: RECT,
    dst_cx_px: f32,
    dst_cy_px: f32,
    dpi_scale: f32,
    duration_ms: u64,
    notify_hwnd: HWND,
    landed_msg: u32,
) {
    let notify_raw = notify_hwnd.0 as isize;
    if duration_ms == 0 {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(notify_raw as *mut _)),
                landed_msg,
                WPARAM(0),
                LPARAM(0),
            );
        }
        return;
    }

    let _ = thread::Builder::new()
        .name("winbar-v3-capture-fly".to_owned())
        .spawn(move || {
            let mon_w = monitor_bounds.right - monitor_bounds.left;
            let mon_h = monitor_bounds.bottom - monitor_bounds.top;
            if mon_w <= 0 || mon_h <= 0 {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(notify_raw as *mut _)),
                        landed_msg,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
                return;
            }

            let Ok(hinst) = (unsafe { GetModuleHandleW(None) }) else {
                return;
            };
            let cls_h = HSTRING::from(FLY_CLASS);
            REGISTER_FLY.call_once(|| {
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(fly_wndproc),
                    hInstance: hinst.into(),
                    lpszClassName: PCWSTR(cls_h.as_ptr()),
                    ..Default::default()
                };
                unsafe {
                    let _ = RegisterClassW(&wc);
                }
            });

            let Ok(hwnd) = (unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOPMOST,
                    PCWSTR(cls_h.as_ptr()),
                    PCWSTR::null(),
                    WS_POPUP | WS_VISIBLE,
                    monitor_bounds.left,
                    monitor_bounds.top,
                    mon_w,
                    mon_h,
                    None,
                    None,
                    Some(hinst.into()),
                    None,
                )
            }) else {
                return;
            };

            let Ok(factory) = (unsafe {
                D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
            }) else {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return;
            };

            let mem_dc = unsafe { CreateCompatibleDC(None) };
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: mon_w,
                    biHeight: -mon_h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let dib = unsafe { CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) };
            let Ok(dib) = dib else {
                unsafe {
                    let _ = DeleteDC(mem_dc);
                    let _ = DestroyWindow(hwnd);
                }
                return;
            };
            let old = unsafe { SelectObject(mem_dc, dib.into()) };

            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let Ok(dc_rt) = (unsafe { factory.CreateDCRenderTarget(&rt_props) }) else {
                unsafe {
                    SelectObject(mem_dc, old);
                    let _ = DeleteObject(dib.into());
                    let _ = DeleteDC(mem_dc);
                    let _ = DestroyWindow(hwnd);
                }
                return;
            };

            let bmp_props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let Ok(snap_bmp) = (unsafe {
                dc_rt.CreateBitmap(
                    D2D_SIZE_U {
                        width: region.w,
                        height: region.h,
                    },
                    Some(region.bgra.as_ptr().cast()),
                    region.w * 4,
                    &bmp_props,
                )
            }) else {
                unsafe {
                    SelectObject(mem_dc, old);
                    let _ = DeleteObject(dib.into());
                    let _ = DeleteDC(mem_dc);
                    let _ = DestroyWindow(hwnd);
                }
                return;
            };

            let src_rect = [
                (region.x - monitor_bounds.left) as f32,
                (region.y - monitor_bounds.top) as f32,
                region.w as f32,
                region.h as f32,
            ];
            let dst_cx = dst_cx_px - monitor_bounds.left as f32;
            let dst_cy = dst_cy_px - monitor_bounds.top as f32;
            let dst_size = 20.0 * dpi_scale;
            let full_rc = RECT {
                left: 0,
                top: 0,
                right: mon_w,
                bottom: mon_h,
            };
            let dst_pt = POINT {
                x: monitor_bounds.left,
                y: monitor_bounds.top,
            };
            let src_pt = POINT { x: 0, y: 0 };
            let win_sz = SIZE {
                cx: mon_w,
                cy: mon_h,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };

            let start = Instant::now();
            let total = Duration::from_millis(duration_ms);
            let mut fired_landed = false;
            let mut next_frame = start;
            let frame_step = Duration::from_millis(14);

            loop {
                let elapsed = start.elapsed();
                let t = (elapsed.as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0);
                let s = fly_anim_sample(t, src_rect, dst_cx, dst_cy, dst_size);

                if !fired_landed && t >= 0.84 {
                    fired_landed = true;
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(notify_raw as *mut _)),
                            landed_msg,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }

                unsafe {
                    if dc_rt.BindDC(mem_dc, &full_rc).is_ok() {
                        dc_rt.BeginDraw();
                        dc_rt.Clear(Some(&D2D1_COLOR_F {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.0,
                        }));

                        // Apply smooth 360° rotation around the flying card's live center!
                        let cx = s.x + s.w * 0.5;
                        let cy = s.y + s.h * 0.5;
                        let ang = s.angle_deg.to_radians();
                        let cos = ang.cos();
                        let sin = ang.sin();
                        let rot_m = windows_numerics::Matrix3x2 {
                            M11: cos,
                            M12: sin,
                            M21: -sin,
                            M22: cos,
                            M31: cx - cos * cx + sin * cy,
                            M32: cy - sin * cx - cos * cy,
                        };
                        dc_rt.SetTransform(&rot_m);

                        let rad = s.corner_radius * dpi_scale;
                        // Soft translucent drop shadow beneath spinning snapshot.
                        if s.shadow_alpha > 0.01 {
                            let sh_col = D2D1_COLOR_F {
                                r: 0.0,
                                g: 0.0,
                                b: 0.0,
                                a: s.shadow_alpha,
                            };
                            if let Ok(sh_b) = dc_rt.CreateSolidColorBrush(&sh_col, None) {
                                let pad = 6.0 * dpi_scale;
                                dc_rt.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: D2D_RECT_F {
                                            left: s.x - pad,
                                            top: s.y - pad + 4.0 * dpi_scale,
                                            right: s.x + s.w + pad,
                                            bottom: s.y + s.h + pad + 6.0 * dpi_scale,
                                        },
                                        radiusX: rad + 3.0 * dpi_scale,
                                        radiusY: rad + 3.0 * dpi_scale,
                                    },
                                    &sh_b,
                                );
                            }
                        }

                        // Rounded-clipped crisp screenshot image.
                        let dest_rect = D2D_RECT_F {
                            left: s.x,
                            top: s.y,
                            right: s.x + s.w,
                            bottom: s.y + s.h,
                        };
                        let rr = D2D1_ROUNDED_RECT {
                            rect: dest_rect,
                            radiusX: rad,
                            radiusY: rad,
                        };
                        if let Ok(geo) = factory.CreateRoundedRectangleGeometry(&rr) {
                            let mut layer_params = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS {
                                contentBounds: dest_rect,
                                geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
                                maskAntialiasMode: windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                maskTransform: windows_numerics::Matrix3x2::identity(),
                                opacity: s.opacity,
                                opacityBrush: std::mem::ManuallyDrop::new(None),
                                layerOptions: windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS_NONE,
                            };
                            if let Ok(layer) = dc_rt.CreateLayer(None) {
                                dc_rt.PushLayer(&layer_params, &layer);
                                dc_rt.DrawBitmap(
                                    &snap_bmp,
                                    Some(&dest_rect),
                                    1.0,
                                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                                    None,
                                );
                                dc_rt.PopLayer();
                            }
                            std::mem::ManuallyDrop::drop(&mut layer_params.geometricMask);
                            std::mem::ManuallyDrop::drop(&mut layer_params.opacityBrush);
                        }

                        // Crisp glowing white/specular border makes the spinning card look 3D & glossy!
                        let rim_a = (0.72 * s.opacity).max(s.shutter_alpha);
                        if rim_a > 0.02 {
                            let rim_col = D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: rim_a,
                            };
                            if let Ok(rb) = dc_rt.CreateSolidColorBrush(&rim_col, None) {
                                dc_rt.DrawRoundedRectangle(&rr, &rb, 1.8 * dpi_scale, None);
                            }
                        }

                        // Brief white shutter flash wash during phase 1 lift.
                        if s.shutter_alpha > 0.01 {
                            let fl_col = D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: s.shutter_alpha * 0.50,
                            };
                            if let Ok(fl_b) = dc_rt.CreateSolidColorBrush(&fl_col, None) {
                                dc_rt.FillRoundedRectangle(&rr, &fl_b);
                            }
                        }

                        dc_rt.SetTransform(&windows_numerics::Matrix3x2::identity());
                        let _ = dc_rt.EndDraw(None, None);
                    }
                    let _ = UpdateLayeredWindow(
                        hwnd,
                        None,
                        Some(&dst_pt),
                        Some(&win_sz),
                        Some(mem_dc),
                        Some(&src_pt),
                        COLORREF(0),
                        Some(&blend),
                        ULW_ALPHA,
                    );
                }

                if t >= 1.0 {
                    break;
                }
                next_frame += frame_step;
                let now = Instant::now();
                if next_frame > now {
                    thread::sleep(next_frame - now);
                } else {
                    next_frame = now;
                }
            }

            if !fired_landed {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(notify_raw as *mut _)),
                        landed_msg,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }

            unsafe {
                SelectObject(mem_dc, old);
                let _ = DeleteObject(dib.into());
                let _ = DeleteDC(mem_dc);
                let _ = DestroyWindow(hwnd);
            }
        });
}
