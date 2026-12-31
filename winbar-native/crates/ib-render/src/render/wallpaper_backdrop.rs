//! Cached blurred desktop wallpaper backdrop (matching `infinity-v4`'s `Backdrop::Wallpaper`).
//!
//! Reads the actual monitor wallpaper via `IDesktopWallpaper` (fallback: `TranscodedWallpaper`),
//! crops to monitor aspect, downsamples to `320×180`, runs a fast 3-pass separable box blur once,
//! and draws the aligned slice for any bar/island/popup window with **zero per-frame blur cost**.

use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, ID2D1DeviceContext,
    ID2D1RenderTarget,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeLinear, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper};
use windows::core::{HSTRING, PCWSTR};

use crate::ui::Rect;

const BLUR_W: u32 = 320;
const BLUR_H: u32 = 180;
const BLUR_RADIUS: usize = 9;

#[derive(Clone)]
pub struct BlurredWallpaper {
    pub path: String,
    pub w: u32,
    pub h: u32,
    pub pbgra: Vec<u8>,
}

static WALLPAPER_CACHE: OnceLock<Mutex<Option<BlurredWallpaper>>> = OnceLock::new();

fn read_desktop_wallpaper_path() -> Option<String> {
    unsafe {
        let d: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).ok()?;
        let mut path = d.GetWallpaper(PCWSTR::null()).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            s
        })?;
        if !path.is_empty() && std::path::Path::new(&path).is_file() {
            return Some(path);
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let fallback = std::path::Path::new(&appdata)
                .join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
            if fallback.is_file() {
                path = fallback.to_string_lossy().into_owned();
                return Some(path);
            }
        }
        None
    }
}

fn decode_scaled_pbgra(path: &str, dst_w: u32, dst_h: u32) -> Option<Vec<u8>> {
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let wide = HSTRING::from(path);
        let decoder = wic
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, dst_w, dst_h, WICBitmapInterpolationModeLinear)
            .ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let stride = dst_w * 4;
        let mut buf = vec![0u8; (stride * dst_h) as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut buf).ok()?;
        Some(buf)
    }
}

/// Fast 3-pass separable box blur approximating a rich Gaussian wallpaper blur.
fn box_blur_pbgra(src: &mut [u8], w: usize, h: usize, radius: usize) {
    let mut tmp = vec![0u8; src.len()];
    let win = (radius * 2 + 1) as u32;
    for _ in 0..3 {
        // Horizontal pass.
        for y in 0..h {
            let row = y * w * 4;
            for x in 0..w {
                let mut sb = 0u32;
                let mut sg = 0u32;
                let mut sr = 0u32;
                let x0 = x as isize - radius as isize;
                for dx in 0..=(radius * 2) as isize {
                    let sx = (x0 + dx).clamp(0, w as isize - 1) as usize;
                    let idx = row + sx * 4;
                    sb += src[idx] as u32;
                    sg += src[idx + 1] as u32;
                    sr += src[idx + 2] as u32;
                }
                let out = row + x * 4;
                tmp[out] = (sb / win) as u8;
                tmp[out + 1] = (sg / win) as u8;
                tmp[out + 2] = (sr / win) as u8;
                tmp[out + 3] = 255;
            }
        }
        // Vertical pass.
        for x in 0..w {
            for y in 0..h {
                let mut sb = 0u32;
                let mut sg = 0u32;
                let mut sr = 0u32;
                let y0 = y as isize - radius as isize;
                for dy in 0..=(radius * 2) as isize {
                    let sy = (y0 + dy).clamp(0, h as isize - 1) as usize;
                    let idx = (sy * w + x) * 4;
                    sb += tmp[idx] as u32;
                    sg += tmp[idx + 1] as u8 as u32;
                    sr += tmp[idx + 2] as u32;
                }
                let out = (y * w + x) * 4;
                src[out] = (sb / win) as u8;
                src[out + 1] = (sg / win) as u8;
                src[out + 2] = (sr / win) as u8;
                src[out + 3] = 255;
            }
        }
    }
}

/// Returns the cached blurred desktop wallpaper (decoded & blurred once per wallpaper change).
pub fn get_blurred_wallpaper() -> Option<BlurredWallpaper> {
    let path = read_desktop_wallpaper_path()?;
    let lock = WALLPAPER_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = lock.lock()
        && let Some(ref cached) = *guard
        && cached.path == path
    {
        return Some(cached.clone());
    }
    let mut pbgra = decode_scaled_pbgra(&path, BLUR_W, BLUR_H)?;
    box_blur_pbgra(&mut pbgra, BLUR_W as usize, BLUR_H as usize, BLUR_RADIUS);
    let wall = BlurredWallpaper {
        path,
        w: BLUR_W,
        h: BLUR_H,
        pbgra,
    };
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(wall.clone());
    }
    Some(wall)
}

/// Clears the cached wallpaper so the next draw picks up a newly selected desktop picture.
pub fn invalidate_wallpaper_cache() {
    if let Some(lock) = WALLPAPER_CACHE.get()
        && let Ok(mut guard) = lock.lock()
    {
        *guard = None;
    }
}

/// Draws the aligned blurred wallpaper slice clipped to a rounded rectangle behind `dst_local`
/// (window-local DIPs) mapped from `win_screen_rect` relative to `mon_bounds`.
pub fn draw_wallpaper_slice(
    dc: &ID2D1DeviceContext,
    factory: &windows::Win32::Graphics::Direct2D::ID2D1Factory1,
    dst_local: Rect,
    radius: f32,
    win_screen_rect: RECT,
    mon_bounds: RECT,
) -> bool {
    let Some(wall) = get_blurred_wallpaper() else {
        return false;
    };
    let mw = (mon_bounds.right - mon_bounds.left).max(1) as f32;
    let mh = (mon_bounds.bottom - mon_bounds.top).max(1) as f32;
    let ww = (win_screen_rect.right - win_screen_rect.left).max(1) as f32;
    let wh = (win_screen_rect.bottom - win_screen_rect.top).max(1) as f32;

    let sx0 =
        ((win_screen_rect.left - mon_bounds.left) as f32 / mw).clamp(0.0, 1.0) * wall.w as f32;
    let sy0 = ((win_screen_rect.top - mon_bounds.top) as f32 / mh).clamp(0.0, 1.0) * wall.h as f32;
    let sx1 = ((win_screen_rect.left - mon_bounds.left) as f32 + ww) / mw * wall.w as f32;
    let sy1 = ((win_screen_rect.top - mon_bounds.top) as f32 + wh) / mh * wall.h as f32;

    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    let Ok(bmp) = (unsafe {
        let rt: &ID2D1RenderTarget = dc;
        rt.CreateBitmap(
            windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                width: wall.w,
                height: wall.h,
            },
            Some(wall.pbgra.as_ptr().cast()),
            wall.w * 4,
            &props,
        )
    }) else {
        return false;
    };

    let src_rect = D2D_RECT_F {
        left: sx0.clamp(0.0, wall.w as f32 - 1.0),
        top: sy0.clamp(0.0, wall.h as f32 - 1.0),
        right: sx1.clamp(1.0, wall.w as f32),
        bottom: sy1.clamp(1.0, wall.h as f32),
    };
    let dst_rect = D2D_RECT_F {
        left: dst_local.x,
        top: dst_local.y,
        right: dst_local.right(),
        bottom: dst_local.bottom(),
    };

    let r = radius.max(0.0).min(dst_local.w.min(dst_local.h) * 0.5);
    if r <= 0.5 {
        unsafe {
            let rt: &ID2D1RenderTarget = dc;
            rt.DrawBitmap(
                &bmp,
                Some(&dst_rect),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                Some(&src_rect),
            );
        }
        return true;
    }

    let Ok(geo) = (unsafe {
        factory.CreateRoundedRectangleGeometry(
            &windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                rect: dst_rect,
                radiusX: r,
                radiusY: r,
            },
        )
    }) else {
        return false;
    };
    let Ok(layer) = (unsafe { dc.CreateLayer(None) }) else {
        return false;
    };
    unsafe {
        let rt: &ID2D1RenderTarget = dc;
        let mut params = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS {
            contentBounds: dst_rect,
            geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
            maskAntialiasMode:
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: windows_numerics::Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS_NONE,
        };
        rt.PushLayer(&params, Some(&layer));
        rt.DrawBitmap(
            &bmp,
            Some(&dst_rect),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            Some(&src_rect),
        );
        rt.PopLayer();
        std::mem::ManuallyDrop::drop(&mut params.geometricMask);
    }
    true
}
