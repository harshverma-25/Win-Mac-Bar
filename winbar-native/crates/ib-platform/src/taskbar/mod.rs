//! WinBar 3.0 isolated taskbar adapter contract and mockable shell boundary.
//!
//! Automated tests and probes NEVER modify live Explorer registry keys or taskbar regions.
#![allow(dead_code)]

pub mod journal;
pub mod live;
pub mod watchdog;
pub mod win32_probe;

use serde::{Deserialize, Serialize};

pub const ADV_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
pub const SEARCH_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Search";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarAlignment {
    #[default]
    Center,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarSearchMode {
    Hidden,
    Icon,
    Box,
    #[default]
    Pill,
}

impl TaskbarSearchMode {
    pub fn from_reg(val: u32) -> Self {
        match val {
            0 => Self::Hidden,
            1 => Self::Icon,
            2 => Self::Box,
            _ => Self::Pill,
        }
    }

    pub fn to_reg(self) -> u32 {
        match self {
            Self::Hidden => 0,
            Self::Icon => 1,
            Self::Box => 2,
            Self::Pill => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarCombineMode {
    #[default]
    Always,
    Full,
    Never,
}

impl TaskbarCombineMode {
    pub fn from_reg(val: u32) -> Self {
        match val {
            1 => Self::Full,
            2 => Self::Never,
            _ => Self::Always,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarSize {
    Small,
    #[default]
    Normal,
}

/// Complete typed taskbar configuration snapshot matching WinBar v2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskbarState {
    pub alignment: TaskbarAlignment,
    pub auto_hide: bool,
    pub search_mode: TaskbarSearchMode,
    pub combine_mode: TaskbarCombineMode,
    pub size: TaskbarSize,
    pub show_task_view: bool,
    pub show_widgets: bool,
    pub show_chat: bool,
    pub show_clock: bool,
    pub show_tray: bool,
    pub pill_mode: bool,
}

impl Default for TaskbarState {
    fn default() -> Self {
        Self {
            alignment: TaskbarAlignment::Center,
            auto_hide: false,
            search_mode: TaskbarSearchMode::Pill,
            combine_mode: TaskbarCombineMode::Always,
            size: TaskbarSize::Normal,
            show_task_view: true,
            show_widgets: true,
            show_chat: false,
            show_clock: true,
            show_tray: true,
            pill_mode: false,
        }
    }
}

/// Read-only shell capability summary reported honestly in Settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskbarCapability {
    pub shell_tray_found: bool,
    pub shell_hwnd: isize,
    pub explorer_pid: u32,
    pub rect_w: i32,
    pub rect_h: i32,
    pub safe_mode_active: bool,
}

/// Mockable boundary for taskbar persistence and temporary window-region clipping.
pub trait TaskbarShellAdapter {
    fn read_state(&self) -> Result<TaskbarState, String>;
    fn apply_state(&mut self, state: &TaskbarState) -> Result<(), String>;
    fn apply_pill_region(&mut self, radius_px: i32, padding_px: i32) -> Result<(), String>;
    fn clear_pill_region(&mut self) -> Result<(), String>;
}

/// In-memory mock adapter used by automated unit/recovery tests.
#[derive(Debug, Default)]
pub struct MockTaskbarAdapter {
    pub state: TaskbarState,
    pub clip_applied: bool,
    pub last_radius: i32,
    pub clear_calls: usize,
    pub apply_calls: usize,
}

impl TaskbarShellAdapter for MockTaskbarAdapter {
    fn read_state(&self) -> Result<TaskbarState, String> {
        Ok(self.state.clone())
    }

    fn apply_state(&mut self, state: &TaskbarState) -> Result<(), String> {
        self.state = state.clone();
        self.apply_calls += 1;
        Ok(())
    }

    fn apply_pill_region(&mut self, radius_px: i32, _padding_px: i32) -> Result<(), String> {
        self.clip_applied = true;
        self.last_radius = radius_px;
        Ok(())
    }

    fn clear_pill_region(&mut self) -> Result<(), String> {
        self.clip_applied = false;
        self.clear_calls += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_and_combine_registry_mappings_round_trip() {
        for raw in 0..=3 {
            assert_eq!(TaskbarSearchMode::from_reg(raw).to_reg(), raw);
        }
        assert_eq!(TaskbarCombineMode::from_reg(0), TaskbarCombineMode::Always);
        assert_eq!(TaskbarCombineMode::from_reg(2), TaskbarCombineMode::Never);
    }
}
