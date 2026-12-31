//! Atomic taskbar snapshot & restoration journal scoped to Explorer PID & user session.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::storage::atomic_write_text;
use crate::taskbar::TaskbarState;

/// Scoped snapshot saved BEFORE any live taskbar modification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskbarJournal {
    pub explorer_pid: u32,
    pub os_build: u32,
    pub original_state: TaskbarState,
    pub temp_clip_active: bool,
    pub persistent_modified: bool,
}

impl TaskbarJournal {
    pub fn load(path: &Path) -> Option<Self> {
        let raw = fs::read_to_string(path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json =
            serde_json::to_string_pretty(self).map_err(|e| format!("serialize journal: {e}"))?;
        atomic_write_text(path, &json, true).map_err(|e| format!("write journal: {e}"))
    }

    /// Captures the original baseline ONLY if no un-restored journal already exists.
    pub fn begin_or_keep(
        path: &Path,
        explorer_pid: u32,
        os_build: u32,
        current: TaskbarState,
    ) -> Result<Self, String> {
        if let Some(existing) = Self::load(path)
            && (existing.temp_clip_active || existing.persistent_modified)
        {
            // Never overwrite an active pre-modification snapshot after a crash!
            return Ok(existing);
        }
        let j = Self {
            explorer_pid,
            os_build,
            original_state: current,
            temp_clip_active: false,
            persistent_modified: false,
        };
        j.save(path)?;
        Ok(j)
    }

    pub fn mark_clip_active(&mut self, path: &Path) -> Result<(), String> {
        self.temp_clip_active = true;
        self.save(path)
    }

    pub fn mark_clip_cleared(&mut self, path: &Path) -> Result<(), String> {
        self.temp_clip_active = false;
        self.save(path)
    }

    pub fn mark_persistent_modified(&mut self, path: &Path) -> Result<(), String> {
        self.persistent_modified = true;
        self.save(path)
    }

    /// Removes the journal once both temporary and persistent states are cleanly restored.
    pub fn clear_if_clean(&self, path: &Path) {
        if !self.temp_clip_active && !self.persistent_modified {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taskbar::TaskbarAlignment;

    #[test]
    fn journal_preserves_original_snapshot_across_restarts_until_restored() {
        let p = std::env::temp_dir()
            .join(format!("winbar_v3_tb_journal_{}", std::process::id()))
            .join("taskbar_snapshot.json");
        let _ = fs::remove_file(&p);

        let orig = TaskbarState {
            alignment: TaskbarAlignment::Center,
            ..Default::default()
        };
        let mut j = TaskbarJournal::begin_or_keep(&p, 1000, 26300, orig.clone()).unwrap();
        j.mark_clip_active(&p).unwrap();

        // Simulate restart with modified current state — original snapshot MUST stay intact.
        let modified = TaskbarState {
            alignment: TaskbarAlignment::Left,
            pill_mode: true,
            ..Default::default()
        };
        let reloaded = TaskbarJournal::begin_or_keep(&p, 1000, 26300, modified).unwrap();
        assert_eq!(reloaded.original_state.alignment, TaskbarAlignment::Center);
        assert!(reloaded.temp_clip_active);

        let mut done = reloaded;
        done.mark_clip_cleared(&p).unwrap();
        done.clear_if_clean(&p);
        assert!(!p.exists());
        let _ = fs::remove_dir_all(p.parent().unwrap());
    }
}
