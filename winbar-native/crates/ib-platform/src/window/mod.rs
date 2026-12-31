//! Multi-monitor selection, opt-in AppBar reservation, tray icon, and DPI helpers.
#![allow(dead_code)]

pub mod appbar;
pub mod monitors;
pub mod tray;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::HiDpi::GetDpiForWindow;

/// Returns the effective DPI for `hwnd` (96 fallback).
pub fn window_dpi(hwnd: HWND) -> u32 {
    // SAFETY: Valid HWND query.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 96 } else { dpi }
}
