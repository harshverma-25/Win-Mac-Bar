//! Native Windows 11 Acrylic / Blur-Behind backdrop helper (`SetWindowCompositionAttribute` + DWM).
//!
//! Uses the exact proven technique from WinBar V2 (`winbar/appbar.py`):
//! 1. Extends DWM frame across the full client area (`MARGINS { -1, -1, -1, -1 }`).
//! 2. Clears `DWMWA_SYSTEMBACKDROP_TYPE` to `DWMSBT_NONE` so DWM doesn't override WCA with thick grey.
//! 3. Applies `WCA_ACCENT_POLICY` with `ACCENT_ENABLE_ACRYLICBLURBEHIND` (`blur_strength >= 30`)
//!    or `ACCENT_ENABLE_BLURBEHIND` (`1..=29`) and light ABGR tint alpha.
//! 4. Falls back to `DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW` only if WCA is missing.
//! 5. For `Floating` / `Islands` bars, clips the blur strictly to pill rects via `SetWindowRgn`
//!    so inter-island gaps stay 100% transparent and unblurred.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWCP_ROUNDSMALL, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRoundRectRgn, DeleteObject, HGDIOBJ, RGN_OR, SetWindowRgn,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows::core::s;

#[repr(C)]
struct Margins {
    cx_left_width: i32,
    cx_right_width: i32,
    cy_top_height: i32,
    cy_bottom_height: i32,
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmExtendFrameIntoClientArea(hwnd: HWND, p_mar_inset: *const Margins) -> i32;
}

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
const ACCENT_FLAG_ALL_BORDERS: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attribute: u32,
    data: *mut c_void,
    size_of_data: usize,
}

type SetWcaFn = unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> i32;

fn load_set_wca() -> Option<SetWcaFn> {
    static FN: OnceLock<Option<usize>> = OnceLock::new();
    let ptr = *FN.get_or_init(|| unsafe {
        let user32 = GetModuleHandleA(s!("user32.dll")).ok()?;
        let proc = GetProcAddress(user32, s!("SetWindowCompositionAttribute"))?;
        Some(proc as usize)
    });
    ptr.map(|addr| unsafe { std::mem::transmute::<usize, SetWcaFn>(addr) })
}

/// Extends the DWM glass frame into the entire client area so transparent pixels show blur.
pub fn extend_frame_full(hwnd: HWND) {
    let margins = Margins {
        cx_left_width: -1,
        cx_right_width: -1,
        cy_top_height: -1,
        cy_bottom_height: -1,
    };
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CachedAcrylic {
    enabled: bool,
    rgb: (u8, u8, u8),
    alpha_u8: u8,
    blur_strength: i32,
}

fn acrylic_cache() -> &'static Mutex<HashMap<isize, CachedAcrylic>> {
    static C: OnceLock<Mutex<HashMap<isize, CachedAcrylic>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

type RgnRect = (i32, i32, i32, i32, i32);
type RegionCacheMap = HashMap<isize, Vec<RgnRect>>;

fn region_cache() -> &'static Mutex<RegionCacheMap> {
    static C: OnceLock<Mutex<RegionCacheMap>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Drops cached blur/region state for a destroyed HWND so entries never leak across popup cycles.
pub fn forget_window_blur_state(hwnd: HWND) {
    let key = hwnd.0 as isize;
    if let Ok(mut c) = acrylic_cache().lock() {
        c.remove(&key);
    }
    if let Ok(mut c) = region_cache().lock() {
        c.remove(&key);
    }
}

/// Applies real Windows 11 Acrylic / Blur-Behind to `hwnd` using ABGR tint `(rgb, alpha)`.
/// Dirty-checked so repeated animation frames never invoke DWM redundantly.
/// Returns `true` when native blur is active.
pub fn apply_window_acrylic(
    hwnd: HWND,
    rgb: (u8, u8, u8),
    eff_alpha: f32,
    blur_strength: i32,
) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    if blur_strength <= 0 || eff_alpha <= 0.001 {
        clear_window_blur(hwnd);
        return false;
    }
    let a_u8 = (eff_alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    let state = CachedAcrylic {
        enabled: true,
        rgb,
        alpha_u8: a_u8,
        blur_strength,
    };
    let key = hwnd.0 as isize;
    if let Ok(c) = acrylic_cache().lock()
        && c.get(&key).copied() == Some(state)
    {
        return true;
    }

    extend_frame_full(hwnd);
    let wca = load_set_wca();

    let Some(set_wca) = wca else {
        let backdrop = DWMSBT_TRANSIENTWINDOW;
        let hr = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&backdrop as *const _) as *const c_void,
                std::mem::size_of_val(&backdrop) as u32,
            )
        };
        if hr.is_ok()
            && let Ok(mut c) = acrylic_cache().lock()
        {
            c.insert(key, state);
        }
        return hr.is_ok();
    };

    // Disable DWM SystemBackdrop first so Win11 doesn't override WCA with thick opaque grey.
    let none_bd = DWMSBT_NONE;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&none_bd as *const _) as *const c_void,
            std::mem::size_of_val(&none_bd) as u32,
        );
    }

    let a = a_u8 as u32;
    let (r, g, b) = (rgb.0 as u32, rgb.1 as u32, rgb.2 as u32);
    // Win32 ACCENT_POLICY GradientColor is ABGR.
    let gradient = (a << 24) | (b << 16) | (g << 8) | r;

    let call_wca = |accent_state: u32| -> bool {
        let mut policy = AccentPolicy {
            accent_state,
            accent_flags: ACCENT_FLAG_ALL_BORDERS,
            gradient_color: gradient,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attribute: WCA_ACCENT_POLICY,
            data: (&mut policy as *mut AccentPolicy).cast::<c_void>(),
            size_of_data: std::mem::size_of::<AccentPolicy>(),
        };
        unsafe { set_wca(hwnd, &mut data) != 0 }
    };

    let primary = if blur_strength >= 30 {
        ACCENT_ENABLE_ACRYLICBLURBEHIND
    } else {
        ACCENT_ENABLE_BLURBEHIND
    };
    let ok = call_wca(primary)
        || (primary != ACCENT_ENABLE_BLURBEHIND && call_wca(ACCENT_ENABLE_BLURBEHIND));
    if ok && let Ok(mut c) = acrylic_cache().lock() {
        c.insert(key, state);
    }
    ok
}

/// Disables WCA Acrylic / DWM SystemBackdrop on `hwnd`.
pub fn clear_window_blur(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    let key = hwnd.0 as isize;
    let off = CachedAcrylic {
        enabled: false,
        rgb: (0, 0, 0),
        alpha_u8: 0,
        blur_strength: 0,
    };
    if let Ok(c) = acrylic_cache().lock()
        && c.get(&key).copied() == Some(off)
    {
        return;
    }
    if let Some(set_wca) = load_set_wca() {
        let mut policy = AccentPolicy {
            accent_state: ACCENT_DISABLED,
            accent_flags: 0,
            gradient_color: 0,
            animation_id: 0,
        };
        let mut data = WindowCompositionAttribData {
            attribute: WCA_ACCENT_POLICY,
            data: (&mut policy as *mut AccentPolicy).cast::<c_void>(),
            size_of_data: std::mem::size_of::<AccentPolicy>(),
        };
        unsafe {
            let _ = set_wca(hwnd, &mut data);
        }
    }
    let none_bd = DWMSBT_NONE;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&none_bd as *const _) as *const c_void,
            std::mem::size_of_val(&none_bd) as u32,
        );
    }
    if let Ok(mut c) = acrylic_cache().lock() {
        c.insert(key, off);
    }
}

/// Sets Windows 11 native anti-aliased DWM corner rounding matching `radius_dip`.
///
/// - `<= 0.5`: `DWMWCP_DONOTROUND` (sharp / custom `SetWindowRgn`)
/// - `<= 5.0`: `DWMWCP_ROUNDSMALL` (4 DIP)
/// - `>  5.0`: `DWMWCP_ROUND` (8 DIP)
pub fn apply_window_corner_preference(hwnd: HWND, radius_dip: f32) {
    if hwnd.0.is_null() {
        return;
    }
    let pref = if radius_dip <= 0.5 {
        DWMWCP_DONOTROUND
    } else if radius_dip <= 5.0 {
        DWMWCP_ROUNDSMALL
    } else {
        DWMWCP_ROUND
    };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&pref as *const _) as *const c_void,
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

/// Clips `hwnd` (and its Acrylic blur!) strictly to rounded rectangles in physical pixels.
/// Dirty-checked so animation ticks never churn `SetWindowRgn` when bounds haven't changed.
/// Pass an empty slice to clear the region (full window, e.g. `Docked` bar).
pub fn apply_window_region_rects(hwnd: HWND, rects_px: &[(f32, f32, f32, f32, f32)]) {
    if hwnd.0.is_null() {
        return;
    }
    let key = hwnd.0 as isize;
    let rounded: Vec<(i32, i32, i32, i32, i32)> = rects_px
        .iter()
        .filter(|&&(_, _, w, h, _)| w > 0.5 && h > 0.5)
        .map(|&(x, y, w, h, r)| {
            let l = x.round() as i32;
            let t = y.round() as i32;
            let rr = (x + w).round() as i32;
            let b = (y + h).round() as i32;
            let diam = (r * 2.0).round().clamp(0.0, (b - t).max(0) as f32) as i32;
            (l, t, rr, b, diam)
        })
        .collect();
    if let Ok(c) = region_cache().lock()
        && c.get(&key).map(|v| v.as_slice()) == Some(rounded.as_slice())
    {
        return;
    }
    if rounded.is_empty() {
        unsafe {
            let _ = SetWindowRgn(hwnd, None, true);
        }
        if let Ok(mut c) = region_cache().lock() {
            c.insert(key, rounded);
        }
        return;
    }
    let mut combined = None;
    for &(l, t, rr, b, diam) in &rounded {
        let part = unsafe { CreateRoundRectRgn(l, t, rr, b, diam, diam) };
        if part.is_invalid() {
            continue;
        }
        if let Some(acc) = combined {
            unsafe {
                let _ = CombineRgn(Some(acc), Some(acc), Some(part), RGN_OR);
                let _ = DeleteObject(HGDIOBJ(part.0));
            }
        } else {
            combined = Some(part);
        }
    }
    if let Some(rgn) = combined {
        // SetWindowRgn takes ownership of `rgn` on success; delete only on failure.
        let applied = unsafe { SetWindowRgn(hwnd, Some(rgn), true) };
        if applied == 0 {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(rgn.0));
            }
        }
    }
    if let Ok(mut c) = region_cache().lock() {
        c.insert(key, rounded);
    }
}
