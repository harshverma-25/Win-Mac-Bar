//! Per-monitor V2 DPI awareness and logical/physical pixel helpers.
#![allow(dead_code)]

use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};

pub const BASE_DPI: u32 = 96;

/// Enables Per-Monitor V2 DPI awareness before any HWND is created.
pub fn enable_per_monitor_v2() -> bool {
    // SAFETY: Process-wide DPI awareness call with a valid static sentinel handle.
    let ok = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
        .is_ok();
    if !ok {
        // E_ACCESSDENIED simply means PerMonitorV2 was already set by the app manifest.
        tracing::debug!(
            "SetProcessDpiAwarenessContext(PerMonitorV2) already set by process/manifest"
        );
    }
    ok
}

/// Returns the current system DPI (falls back to 96 if unavailable).
pub fn system_dpi() -> u32 {
    // SAFETY: Read-only Win32 query taking no pointers.
    let dpi = unsafe { GetDpiForSystem() };
    if dpi == 0 { BASE_DPI } else { dpi }
}

/// Converts logical pixels (96 DPI basis) to physical pixels at `dpi`.
pub fn scale_px(logical: i32, dpi: u32) -> i32 {
    let eff = dpi.max(BASE_DPI) as f64;
    (logical as f64 * (eff / BASE_DPI as f64)).round() as i32
}

/// Converts physical pixels at `dpi` back to logical pixels (96 DPI basis).
#[cfg(test)]
pub fn unscale_px(physical: i32, dpi: u32) -> f32 {
    let eff = dpi.max(BASE_DPI) as f32;
    physical as f32 * (BASE_DPI as f32 / eff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_and_unscale_round_trip() {
        assert_eq!(scale_px(100, 96), 100);
        assert_eq!(scale_px(100, 120), 125);
        assert_eq!(scale_px(100, 144), 150);
        assert!((unscale_px(125, 120) - 100.0).abs() < 0.01);
        assert_eq!(scale_px(100, 0), 100);
    }
}
