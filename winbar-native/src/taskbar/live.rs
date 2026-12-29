//! Real opt-in Windows taskbar adapter (`Shell_TrayWnd` + HKCU registry + `SetWindowRgn`).
//!
//! Strictly guarded: NEVER invoked by automated tests or default startup without explicit opt-in.
//! Uses `TaskbarJournal` to snapshot original settings before any write and supports safe recovery.

use std::path::PathBuf;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, RegCloseKey, RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use windows::core::HSTRING;

use crate::taskbar::journal::TaskbarJournal;
use crate::taskbar::win32_probe::probe_taskbar_readonly;
use crate::taskbar::{
    ADV_KEY, SEARCH_KEY, TaskbarAlignment, TaskbarCombineMode, TaskbarShellAdapter, TaskbarSize,
    TaskbarState,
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
    let target = HSTRING::from("TraySettings");
    let mut res: usize = 0;
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND(0xffff_usize as *mut _),
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(target.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            250,
            Some(&mut res),
        );
    }
}

fn find_shell_tray() -> Option<HWND> {
    let cls = HSTRING::from("Shell_TrayWnd");
    let hwnd = unsafe { FindWindowW(&cls, None) }.unwrap_or_default();
    if hwnd.0.is_null() { None } else { Some(hwnd) }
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

fn apply_registry_state(state: &TaskbarState) -> Result<(), String> {
    let align_v = match state.alignment {
        TaskbarAlignment::Left => 0u32,
        TaskbarAlignment::Center => 1u32,
    };
    let size_v = match state.size {
        TaskbarSize::Small => 0u32,
        TaskbarSize::Normal => 1u32,
    };
    let combine_v = match state.combine_mode {
        TaskbarCombineMode::Always => 0u32,
        TaskbarCombineMode::Full => 1u32,
        TaskbarCombineMode::Never => 2u32,
    };
    write_hkcu_dword(ADV_KEY, "TaskbarAl", align_v)?;
    write_hkcu_dword(ADV_KEY, "TaskbarSi", size_v)?;
    write_hkcu_dword(ADV_KEY, "TaskbarGlomLevel", combine_v)?;
    write_hkcu_dword(
        SEARCH_KEY,
        "SearchboxTaskbarMode",
        state.search_mode.to_reg(),
    )?;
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
        let (cap, _) = probe_taskbar_readonly(false);
        let hwnd = find_shell_tray().ok_or_else(|| "Shell_TrayWnd not found".to_owned())?;
        let pad = padding_px.clamp(0, 64);
        let rad = radius_px.clamp(0, 32) * 2;
        if cap.rect_w <= pad * 2 || cap.rect_h <= 2 {
            return Err("Taskbar bounds too small for pill region".to_owned());
        }
        let rgn = unsafe { CreateRoundRectRgn(pad, 0, cap.rect_w - pad, cap.rect_h, rad, rad) };
        if rgn.0.is_null() {
            return Err("CreateRoundRectRgn failed".to_owned());
        }
        let applied = unsafe { SetWindowRgn(hwnd, Some(rgn), true) };
        if applied == 0 {
            return Err("SetWindowRgn failed".to_owned());
        }
        self.journal.mark_clip_active(&self.journal_path)
    }

    fn clear_pill_region(&mut self) -> Result<(), String> {
        if let Some(hwnd) = find_shell_tray() {
            unsafe {
                let _ = SetWindowRgn(hwnd, None, true);
            }
        }
        self.journal.mark_clip_cleared(&self.journal_path)
    }
}

/// Safe CLI recovery command (`--restore-taskbar`): clears any orphaned taskbar clipping
/// and restores journaled HKCU values if present in `journal_path`.
pub fn restore_taskbar_from_journal(journal_path: &std::path::Path) -> Result<String, String> {
    if let Some(hwnd) = find_shell_tray() {
        unsafe {
            let _ = SetWindowRgn(hwnd, None, true);
        }
    }
    if let Some(mut j) = TaskbarJournal::load(journal_path) {
        if j.persistent_modified {
            apply_registry_state(&j.original_state)?;
            j.persistent_modified = false;
        }
        j.temp_clip_active = false;
        j.save(journal_path)?;
        j.clear_if_clean(journal_path);
        Ok("Cleared taskbar clipping and restored journaled settings".to_owned())
    } else {
        Ok("Cleared any taskbar clipping (no active journal found)".to_owned())
    }
}
