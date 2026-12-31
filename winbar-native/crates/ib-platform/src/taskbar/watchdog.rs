//! Bounded crash-safe taskbar restoration watchdog logic (zero Explorer restart loops).

use std::path::Path;
use std::time::Duration;

use crate::taskbar::TaskbarShellAdapter;
use crate::taskbar::journal::TaskbarJournal;

/// Bounded retry policy preventing tight polling or runaway recovery loops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatchdogPolicy {
    pub initial_backoff: Duration,
    pub max_backoff: Duration,
    pub max_attempts: u32,
}

impl Default for WatchdogPolicy {
    fn default() -> Self {
        Self {
            initial_backoff: Duration::from_millis(250),
            max_backoff: Duration::from_millis(2000),
            max_attempts: 3,
        }
    }
}

impl WatchdogPolicy {
    pub fn backoff_for_attempt(self, attempt: u32) -> Duration {
        let mult = 1u32.checked_shl(attempt.min(4)).unwrap_or(16);
        self.initial_backoff
            .saturating_mul(mult)
            .min(self.max_backoff)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryOutcome {
    TargetStillAlive,
    NothingToRestore,
    RestoredTemporaryClip,
    RestoredAll,
}

/// Runs a single bounded recovery decision against an adapter + snapshot journal.
pub fn run_restore_check(
    adapter: &mut dyn TaskbarShellAdapter,
    journal_path: &Path,
    target_pid_alive: bool,
    restore_persistent: bool,
) -> Result<RecoveryOutcome, String> {
    if target_pid_alive {
        return Ok(RecoveryOutcome::TargetStillAlive);
    }
    let Some(mut journal) = TaskbarJournal::load(journal_path) else {
        return Ok(RecoveryOutcome::NothingToRestore);
    };
    if !journal.temp_clip_active && !(restore_persistent && journal.persistent_modified) {
        return Ok(RecoveryOutcome::NothingToRestore);
    }
    if journal.temp_clip_active {
        adapter.clear_pill_region()?;
        journal.mark_clip_cleared(journal_path)?;
    }
    if restore_persistent && journal.persistent_modified {
        adapter.apply_state(&journal.original_state)?;
        journal.persistent_modified = false;
        journal.save(journal_path)?;
        journal.clear_if_clean(journal_path);
        return Ok(RecoveryOutcome::RestoredAll);
    }
    journal.clear_if_clean(journal_path);
    Ok(RecoveryOutcome::RestoredTemporaryClip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taskbar::{MockTaskbarAdapter, TaskbarAlignment, TaskbarState};

    #[test]
    fn backoff_is_bounded_and_recovery_clears_orphaned_clip_only_when_dead() {
        let pol = WatchdogPolicy::default();
        assert_eq!(pol.backoff_for_attempt(0), Duration::from_millis(250));
        assert_eq!(pol.backoff_for_attempt(10), Duration::from_millis(2000));

        let p = std::env::temp_dir()
            .join(format!("winbar_v3_watchdog_{}", std::process::id()))
            .join("taskbar_snapshot.json");
        let _ = std::fs::remove_file(&p);

        let orig = TaskbarState {
            alignment: TaskbarAlignment::Center,
            ..Default::default()
        };
        let mut j = TaskbarJournal::begin_or_keep(&p, 999, 26300, orig).unwrap();
        j.mark_clip_active(&p).unwrap();

        let mut mock = MockTaskbarAdapter {
            clip_applied: true,
            ..Default::default()
        };
        // Alive target → no-op.
        assert_eq!(
            run_restore_check(&mut mock, &p, true, false).unwrap(),
            RecoveryOutcome::TargetStillAlive
        );
        assert!(mock.clip_applied);
        // Dead target → restores clip and removes clean journal.
        assert_eq!(
            run_restore_check(&mut mock, &p, false, false).unwrap(),
            RecoveryOutcome::RestoredTemporaryClip
        );
        assert!(!mock.clip_applied);
        assert_eq!(mock.clear_calls, 1);
        assert!(!p.exists());
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}
