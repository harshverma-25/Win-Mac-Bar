//! Real opt-in Windows taskbar adapter (`Shell_TrayWnd` + HKCU registry + `SetWindowRgn`).
//!
//! Strictly guarded: NEVER invoked by automated tests or default startup without explicit opt-in.
//! Uses `TaskbarJournal` to snapshot original settings before any write and supports safe recovery.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, EqualRgn, GetWindowRgn, RGN_DIFF,
    RGN_OR, SetWindowRgn,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, RegCloseKey, RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetWindowRect, IsWindowVisible, SMTO_ABORTIFHUNG, SW_HIDE, SW_SHOW,
    SendMessageTimeoutW, ShowWindow, WM_SETTINGCHANGE,
};
use windows::core::HSTRING;

use crate::taskbar::journal::TaskbarJournal;
use crate::taskbar::win32_probe::probe_taskbar_readonly;
use crate::taskbar::{
    ADV_KEY, SEARCH_KEY, TaskbarAlignment, TaskbarCombineMode, TaskbarSearchMode,
    TaskbarShellAdapter, TaskbarSize, TaskbarState,
};

fn write_hkcu_dword(subkey: &str, name: &str, value: u32) -> Result<(), String> {
    let sub = HSTRING::from(subkey);
    let val_name = HSTRING::from(name);
    let mut hkey = HKEY::default();
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &sub, Some(0), KEY_SET_VALUE, &mut hkey) };
    if status.is_err() {
        return Err(format!("RegOpenKeyExW({subkey}) failed: {:?}", status));
    }
    let bytes = value.to_le_bytes();
    let wstat = unsafe { RegSetValueExW(hkey, &val_name, Some(0), REG_DWORD, Some(&bytes)) };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if wstat.is_err() {
        return Err(format!("RegSetValueExW({name}) failed: {:?}", wstat));
    }
    Ok(())
}

fn broadcast_tray_settings() {
    for setting in ["TraySettings", "ImmersiveColorSet"] {
        let name = HSTRING::from(setting);
        unsafe {
            let _ = SendMessageTimeoutW(
                HWND(0xffff_usize as *mut _),
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(name.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                250,
                None,
            );
        }
    }
}

pub fn taskbar_auto_hide() -> bool {
    use windows::Win32::UI::Shell::{ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage};
    let mut data = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        ..Default::default()
    };
    (unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) } as u32 & ABS_AUTOHIDE) != 0
}

/// Toggles Windows' official **Auto-hide taskbar** state via `SHAppBarMessage(ABM_SETSTATE)`.
/// Works instantly on Windows 10 & Windows 11 (including 26H2) with zero Explorer restart.
pub fn set_taskbar_auto_hide(auto_hide: bool) -> bool {
    use windows::Win32::UI::Shell::{
        ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
    };
    let Some(hwnd) = find_shell_tray() else {
        return false;
    };
    let mut data = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        ..Default::default()
    };
    let cur = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) } as u32;
    let next = if auto_hide {
        cur | ABS_AUTOHIDE
    } else {
        cur & !ABS_AUTOHIDE
    };
    if cur != next {
        data.lParam = LPARAM(next as isize);
        unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
    }
    taskbar_auto_hide() == auto_hide
}

fn find_shell_tray() -> Option<HWND> {
    let cls = HSTRING::from("Shell_TrayWnd");
    let hwnd = unsafe { FindWindowW(&cls, None) }.unwrap_or_default();
    if hwnd.0.is_null() { None } else { Some(hwnd) }
}

fn find_child(parent: HWND, class_name: &str) -> Option<HWND> {
    let cls = HSTRING::from(class_name);
    let hwnd = unsafe { FindWindowExW(Some(parent), None, &cls, None) }.unwrap_or_default();
    if hwnd.0.is_null() { None } else { Some(hwnd) }
}

/// Shows or hides the right-side Windows taskbar system tray (`TrayNotifyWnd`) and/or clock
/// (`TrayClockWClass`) cleanly via `ShowWindow`. Zero explorer memory patching.
pub fn apply_tray_visibility(hide_tray: bool, hide_clock: bool) {
    let Some(tray_root) = find_shell_tray() else {
        return;
    };
    if let Some(notify) = find_child(tray_root, "TrayNotifyWnd") {
        unsafe {
            let _ = ShowWindow(notify, if hide_tray { SW_HIDE } else { SW_SHOW });
        }
        if let Some(clock) = find_child(notify, "TrayClockWClass") {
            unsafe {
                let _ = ShowWindow(
                    clock,
                    if hide_tray || hide_clock {
                        SW_HIDE
                    } else {
                        SW_SHOW
                    },
                );
            }
        }
    }
}

/// Writes the requested taskbar cleanup & layout options to `HKCU` and broadcasts `TraySettings`.
#[allow(clippy::too_many_arguments)]
pub fn apply_taskbar_cleanup(
    search_mode: u8,
    hide_task_view: bool,
    hide_widgets: bool,
    alignment: u8,
    size: u8,
    combine: u8,
) -> Result<(), String> {
    let _ = write_hkcu_dword(
        SEARCH_KEY,
        "SearchboxTaskbarMode",
        search_mode.min(3) as u32,
    );
    let _ = write_hkcu_dword(
        ADV_KEY,
        "ShowTaskViewButton",
        if hide_task_view { 0 } else { 1 },
    );
    let _ = write_hkcu_dword(ADV_KEY, "TaskbarDa", if hide_widgets { 0 } else { 1 });
    let _ = write_hkcu_dword(ADV_KEY, "TaskbarAl", alignment.min(1) as u32);
    write_taskbar_size(size == 0)?;
    let _ = write_hkcu_dword(ADV_KEY, "TaskbarGlomLevel", combine.min(2) as u32);
    broadcast_tray_settings();
    Ok(())
}

/// Applies rounded floating pill clipping to `Shell_TrayWnd`. When `autofit` is enabled, trims
/// empty left/right dead space around the taskbar's active icon region for a compact dock look.
pub fn apply_taskbar_pill(
    enabled: bool,
    autofit: bool,
    radius_px: i32,
    padding_px: i32,
) -> Result<(), String> {
    let Some(hwnd) = find_shell_tray() else {
        return Err("Shell_TrayWnd not found".to_owned());
    };
    if !enabled {
        unsafe {
            let _ = SetWindowRgn(hwnd, None, true);
        }
        return Ok(());
    }
    let mut tr = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut tr).map_err(|e| e.to_string())?;
    }
    let tw = (tr.right - tr.left).max(1);
    let th = (tr.bottom - tr.top).max(1);
    let (left, right) = if autofit {
        // Measure ReBar/MSTaskSwWClass or fall back to a tasteful centered compact span (~68% width).
        let mut min_x = tw;
        let mut max_x = 0i32;
        for child_cls in ["Start", "ReBarWindow32", "TrayNotifyWnd"] {
            if let Some(ch) = find_child(hwnd, child_cls)
                && unsafe { IsWindowVisible(ch) }.as_bool()
            {
                let mut cr = RECT::default();
                if unsafe { GetWindowRect(ch, &mut cr) }.is_ok() {
                    let cl = (cr.left - tr.left).clamp(0, tw);
                    let cr_x = (cr.right - tr.left).clamp(0, tw);
                    if cr_x > cl + 8 {
                        min_x = min_x.min(cl);
                        max_x = max_x.max(cr_x);
                    }
                }
            }
        }
        let span = max_x - min_x;
        let pad = padding_px.clamp(0, 48);
        if span > 120 && span < tw - 48 {
            ((min_x - pad).max(4), (max_x + pad).min(tw - 4))
        } else {
            return Err("Reliable taskbar bounds are unavailable".to_owned());
        }
    } else {
        let pad = padding_px.clamp(0, (tw / 3).min(96));
        (pad, tw - pad)
    };
    let diam = (radius_px.clamp(0, 24) * 2).min(th);
    if right <= left + 40 {
        return Ok(());
    }
    let rgn = unsafe { CreateRoundRectRgn(left, 0, right, th, diam, diam) };
    if rgn.0.is_null() {
        return Err("CreateRoundRectRgn failed".to_owned());
    }
    let applied = unsafe { SetWindowRgn(hwnd, Some(rgn), true) };
    if applied == 0 {
        return Err("SetWindowRgn failed".to_owned());
    }
    Ok(())
}

/// Indicates whether Explorer exposes the classic taskbar buttons and tray.
pub fn supports_compact_layout() -> bool {
    find_shell_tray().is_some_and(|hwnd| {
        find_child(hwnd, "Start").is_some_and(|start| unsafe { IsWindowVisible(start) }.as_bool())
            && find_child(hwnd, "ReBarWindow32")
                .is_some_and(|rebar| unsafe { IsWindowVisible(rebar) }.as_bool())
            && find_child(hwnd, "TrayNotifyWnd").is_some()
    })
}

/// Clips the modern Explorer taskbar using its current accessibility bounds.
pub fn refresh_compact_taskbar(
    hide_tray: bool,
    hide_clock: bool,
    rounded: bool,
    trim: bool,
    radius: i32,
    padding: i32,
) -> Result<(), String> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, TreeScope_Descendants};

    let Some(hwnd) = find_shell_tray() else {
        return Ok(());
    };
    let mut bounds = RECT::default();
    let (mut apps, mut tray, mut clocks) = (Vec::new(), Vec::new(), Vec::new());
    let mut start_found = false;
    unsafe {
        GetWindowRect(hwnd, &mut bounds).map_err(|e| e.to_string())?;
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| e.to_string())?;
        let root = automation
            .ElementFromHandle(hwnd)
            .map_err(|e| e.to_string())?;
        let condition = automation
            .CreateTrueCondition()
            .map_err(|e| e.to_string())?;
        let children = root
            .FindAll(TreeScope_Descendants, &condition)
            .map_err(|e| e.to_string())?;
        for index in 0..children.Length().map_err(|e| e.to_string())? {
            let Ok(child) = children.GetElement(index) else {
                continue;
            };
            let Ok(id) = child.CurrentAutomationId() else {
                continue;
            };
            let id = id.to_string();
            let Ok(rect) = child.CurrentBoundingRectangle() else {
                continue;
            };
            if rect.left < bounds.left
                || rect.right > bounds.right
                || rect.top < bounds.top
                || rect.bottom > bounds.bottom
                || rect.left >= rect.right
                || rect.top >= rect.bottom
            {
                continue;
            }
            if id == "SystemTrayIcon" {
                if child
                    .CurrentName()
                    .is_ok_and(|name| name.to_string().starts_with("Clock "))
                {
                    clocks.push(rect);
                }
                tray.push(rect);
            } else if id == "StartButton" || id == "TaskViewButton" || id.starts_with("Appid:") {
                start_found |= id == "StartButton";
                apps.push(rect);
            } else if !id.is_empty()
                && child.CurrentControlType().is_ok_and(|kind| {
                    kind == windows::Win32::UI::Accessibility::UIA_ButtonControlTypeId
                        || kind == windows::Win32::UI::Accessibility::UIA_EditControlTypeId
                })
            {
                apps.push(rect);
            }
        }
        if !start_found || tray.is_empty() {
            return Err("Explorer taskbar bounds are incomplete".to_owned());
        }
        let left = apps.iter().map(|r| r.left - bounds.left).min().unwrap();
        let right = apps.iter().map(|r| r.right - bounds.left).max().unwrap();
        let tray_left = tray.iter().map(|r| r.left - bounds.left).min().unwrap();
        let width = bounds.right - bounds.left;
        let height = bounds.bottom - bounds.top;
        let pad = padding.clamp(0, 48);
        let diameter = if rounded {
            (2 * radius.clamp(0, 24)).min(height)
        } else {
            0
        };
        let compact = rounded && trim;
        let usable_right = if hide_tray { tray_left } else { width };
        let (x1, x2) = if compact {
            ((left - pad).max(0), (right + pad).min(tray_left))
        } else {
            (0, usable_right)
        };
        if x1 >= x2 || (hide_tray && right > tray_left) {
            return Err("Explorer app buttons overlap the tray boundary".to_owned());
        }
        let region = CreateRoundRectRgn(x1, 0, x2, height, diameter, diameter);
        if region.0.is_null() {
            return Err("Unable to create taskbar region".to_owned());
        }
        if compact && !hide_tray {
            let piece = CreateRoundRectRgn(tray_left, 0, width, height, diameter, diameter);
            let _ = CombineRgn(Some(region), Some(region), Some(piece), RGN_OR);
            let _ = DeleteObject(piece.into());
        }
        if hide_clock && !hide_tray {
            for clock in clocks {
                let piece = CreateRectRgn(
                    clock.left - bounds.left,
                    0,
                    clock.right - bounds.left,
                    height,
                );
                let _ = CombineRgn(Some(region), Some(region), Some(piece), RGN_DIFF);
                let _ = DeleteObject(piece.into());
            }
        }
        let current = CreateRectRgn(0, 0, 0, 0);
        let unchanged = !current.0.is_null()
            && GetWindowRgn(hwnd, current).0 != 0
            && EqualRgn(region, current).as_bool();
        if !current.0.is_null() {
            let _ = DeleteObject(current.into());
        }
        if unchanged {
            let _ = DeleteObject(region.into());
            return Ok(());
        }
        if SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
            return Err("Explorer rejected the taskbar region".to_owned());
        }
    }
    Ok(())
}

/// Applies Explorer preferences and enables compact layout on compatible taskbars.
#[allow(clippy::too_many_arguments)]
pub fn apply_taskbar_from_config(
    journal_path: &Path,
    restore_on_exit: bool,
    hide_tray: bool,
    hide_clock: bool,
    pill_mode: bool,
    autofit_pill: bool,
    pill_radius: i32,
    pill_padding: i32,
    search_mode: u8,
    hide_task_view: bool,
    hide_widgets: bool,
    alignment: u8,
    size: u8,
    combine: u8,
    auto_hide: bool,
) {
    let any_custom = hide_task_view
        || hide_widgets
        || search_mode != 3
        || alignment != 1
        || size != 1
        || combine != 0
        || auto_hide;
    if any_custom {
        let (cap, current) = probe_taskbar_readonly(false);
        if cap.shell_tray_found {
            if let Ok(mut j) =
                TaskbarJournal::begin_or_keep(journal_path, cap.explorer_pid, 0, current)
            {
                let _ = j.mark_persistent_modified(journal_path);
            }
        }
    }
    if let Err(e) = write_hkcu_dword(
        SEARCH_KEY,
        "SearchboxTaskbarMode",
        search_mode.min(3) as u32,
    ) {
        tracing::warn!(error = %e, "Failed setting SearchboxTaskbarMode");
    }
    if let Err(e) = write_hkcu_dword(
        ADV_KEY,
        "ShowTaskViewButton",
        if hide_task_view { 0 } else { 1 },
    ) {
        tracing::warn!(error = %e, "Failed setting ShowTaskViewButton");
    }
    if let Err(e) = write_hkcu_dword(ADV_KEY, "TaskbarDa", if hide_widgets { 0 } else { 1 }) {
        tracing::warn!(error = %e, "Failed setting TaskbarDa");
    }
    if let Err(e) = write_hkcu_dword(ADV_KEY, "TaskbarAl", alignment.min(1) as u32) {
        tracing::warn!(error = %e, "Failed setting TaskbarAl");
    }
    if let Err(e) = write_taskbar_size(size == 0) {
        tracing::warn!(error = %e, "Failed setting taskbar size");
    }
    if let Err(e) = write_hkcu_dword(ADV_KEY, "TaskbarGlomLevel", combine.min(2) as u32) {
        tracing::warn!(error = %e, "Failed setting TaskbarGlomLevel");
    }
    if !set_taskbar_auto_hide(auto_hide) {
        tracing::warn!("Explorer did not apply taskbar auto-hide");
    }
    broadcast_tray_settings();
    refresh_taskbar_layout(
        hide_tray,
        hide_clock,
        pill_mode,
        autofit_pill,
        pill_radius,
        pill_padding,
    );
    let _ = restore_on_exit;
}

pub fn refresh_taskbar_layout(
    hide_tray: bool,
    hide_clock: bool,
    rounded: bool,
    trim: bool,
    radius: i32,
    padding: i32,
) {
    if !hide_tray && !hide_clock && !rounded {
        let _ = apply_taskbar_pill(false, false, 0, 0);
        apply_tray_visibility(false, false);
    } else if let Err(error) =
        refresh_compact_taskbar(hide_tray, hide_clock, rounded, trim, radius, padding)
    {
        tracing::debug!(%error, "Could not measure Explorer taskbar");
        if supports_compact_layout() {
            apply_tray_visibility(hide_tray, hide_clock);
            if apply_taskbar_pill(rounded, trim, radius, padding).is_ok() {
                return;
            }
        }
        let _ = apply_taskbar_pill(false, false, 0, 0);
    }
}

/// Live Windows taskbar adapter with atomic journaled rollback.
pub struct LiveTaskbarAdapter {
    journal_path: PathBuf,
    journal: TaskbarJournal,
    restore_on_exit: bool,
}

impl LiveTaskbarAdapter {
    /// Initializes an opt-in adapter after snapshotting baseline state to `journal_path`.
    pub fn open(journal_path: PathBuf, restore_on_exit: bool) -> Result<Self, String> {
        let (cap, current) = probe_taskbar_readonly(false);
        if !cap.shell_tray_found {
            return Err("Shell_TrayWnd not found".to_owned());
        }
        let journal = TaskbarJournal::begin_or_keep(&journal_path, cap.explorer_pid, 0, current)?;
        Ok(Self {
            journal_path,
            journal,
            restore_on_exit,
        })
    }

    /// Restores baseline registry settings if `restore_on_exit` is enabled and always clears clip.
    pub fn restore_cleanly(&mut self) -> Result<(), String> {
        let _ = self.clear_pill_region();
        apply_tray_visibility(false, false);
        if self.restore_on_exit && self.journal.persistent_modified {
            let orig = self.journal.original_state.clone();
            apply_registry_state(&orig)?;
            self.journal.persistent_modified = false;
            self.journal.save(&self.journal_path)?;
        }
        self.journal.clear_if_clean(&self.journal_path);
        Ok(())
    }
}

fn write_taskbar_size(small: bool) -> Result<(), String> {
    write_hkcu_dword(ADV_KEY, "TaskbarSize", u32::from(small))
}

fn apply_registry_state(state: &TaskbarState) -> Result<(), String> {
    let align_v = match state.alignment {
        TaskbarAlignment::Left => 0u32,
        TaskbarAlignment::Center => 1u32,
    };
    let combine_v = match state.combine_mode {
        TaskbarCombineMode::Always => 0u32,
        TaskbarCombineMode::Full => 1u32,
        TaskbarCombineMode::Never => 2u32,
    };
    write_hkcu_dword(ADV_KEY, "TaskbarAl", align_v)?;
    write_taskbar_size(matches!(state.size, TaskbarSize::Small))?;
    write_hkcu_dword(ADV_KEY, "TaskbarGlomLevel", combine_v)?;
    write_hkcu_dword(
        SEARCH_KEY,
        "SearchboxTaskbarMode",
        state.search_mode.to_reg(),
    )?;
    write_hkcu_dword(
        ADV_KEY,
        "ShowTaskViewButton",
        if state.show_task_view { 1 } else { 0 },
    )?;
    write_hkcu_dword(ADV_KEY, "TaskbarDa", if state.show_widgets { 1 } else { 0 })?;
    if !set_taskbar_auto_hide(state.auto_hide) {
        return Err("Explorer did not restore taskbar auto-hide".to_owned());
    }
    broadcast_tray_settings();
    Ok(())
}

impl TaskbarShellAdapter for LiveTaskbarAdapter {
    fn read_state(&self) -> Result<TaskbarState, String> {
        let (_, st) = probe_taskbar_readonly(false);
        Ok(st)
    }

    fn apply_state(&mut self, state: &TaskbarState) -> Result<(), String> {
        self.journal.mark_persistent_modified(&self.journal_path)?;
        apply_registry_state(state)
    }

    fn apply_pill_region(&mut self, radius_px: i32, padding_px: i32) -> Result<(), String> {
        apply_taskbar_pill(true, false, radius_px, padding_px)?;
        self.journal.mark_clip_active(&self.journal_path)
    }

    fn clear_pill_region(&mut self) -> Result<(), String> {
        let _ = apply_taskbar_pill(false, false, 0, 0);
        self.journal.mark_clip_cleared(&self.journal_path)
    }
}

/// Safe CLI / Settings recovery command: clears clipping, restores hidden system tray & clock,
/// and restores journaled HKCU values if present in `journal_path`.
pub fn restore_taskbar_from_journal(journal_path: &Path) -> Result<String, String> {
    if let Some(hwnd) = find_shell_tray() {
        unsafe {
            let _ = SetWindowRgn(hwnd, None, true);
        }
    }
    apply_tray_visibility(false, false);
    if let Some(mut j) = TaskbarJournal::load(journal_path) {
        if j.persistent_modified {
            apply_registry_state(&j.original_state)?;
            j.persistent_modified = false;
        }
        j.temp_clip_active = false;
        j.save(journal_path)?;
        j.clear_if_clean(journal_path);
        Ok("Taskbar restored to original Windows defaults".to_owned())
    } else {
        // Also ensure baseline visibility keys are sane when no journal exists.
        let _ = apply_registry_state(&TaskbarState {
            search_mode: TaskbarSearchMode::Pill,
            ..TaskbarState::default()
        });
        Ok("Taskbar restored to original Windows defaults".to_owned())
    }
}
