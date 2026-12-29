//! Win32 multi-monitor enumeration, display-target selection, and disconnect fallback.
#![allow(dead_code)]

use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::core::BOOL;

/// Physical monitor descriptor retrieved from Windows.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorDesc {
    pub name: String,
    pub primary: bool,
    pub bounds: RECT,
    pub work_area: RECT,
    pub dpi: u32,
}

const MONITORINFOF_PRIMARY: u32 = 1;

/// Enumerates all connected displays with bounds, work area, and effective DPI.
pub fn enumerate_monitors() -> Vec<MonitorDesc> {
    let mut list: Vec<MonitorDesc> = Vec::new();
    let ptr = (&mut list as *mut Vec<MonitorDesc>) as isize;
    // SAFETY: Synchronous callback completes strictly before `EnumDisplayMonitors` returns.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(monitor_cb), LPARAM(ptr));
    }
    list
}

unsafe extern "system" fn monitor_cb(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = unsafe { &mut *(lparam.0 as *mut Vec<MonitorDesc>) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut _ as *mut _) }.as_bool() {
        let end = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let name = String::from_utf16_lossy(&info.szDevice[..end]);
        let mut dx = 96u32;
        let mut dy = 96u32;
        let _ = unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
        list.push(MonitorDesc {
            name,
            primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
            bounds: info.monitorInfo.rcMonitor,
            work_area: info.monitorInfo.rcWork,
            dpi: dx.max(96),
        });
    }
    BOOL(1)
}

/// Selects the configured `display_target`, safely falling back to primary on disconnect.
pub fn select_target_monitor<'a>(
    monitors: &'a [MonitorDesc],
    target: &str,
) -> Option<&'a MonitorDesc> {
    if target != "primary"
        && let Some(m) = monitors
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case(target))
    {
        return Some(m);
    }
    monitors
        .iter()
        .find(|m| m.primary)
        .or_else(|| monitors.first())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(name: &str, primary: bool) -> MonitorDesc {
        MonitorDesc {
            name: name.to_owned(),
            primary,
            bounds: RECT::default(),
            work_area: RECT::default(),
            dpi: 96,
        }
    }

    #[test]
    fn target_selection_falls_back_to_primary_on_disconnect() {
        let mons = vec![mk("DISPLAY1", true), mk("DISPLAY2", false)];
        assert_eq!(
            select_target_monitor(&mons, "primary").unwrap().name,
            "DISPLAY1"
        );
        assert_eq!(
            select_target_monitor(&mons, "DISPLAY2").unwrap().name,
            "DISPLAY2"
        );
        assert_eq!(
            select_target_monitor(&mons, "DISPLAY9").unwrap().name,
            "DISPLAY1"
        );
    }
}
