//! Pure application state machine, development isolation paths, and worker lifecycle.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::events::AppEvent;

/// Isolated development single-instance mutex (never collides with WinBar v2).
pub const DEV_MUTEX_NAME: &str = "WinBar_V3_Dev_Mutex";

/// Isolated development data directory name under the user profile.
pub use ib_core::service::DEV_DATA_DIR_NAME;

/// Centralized production & development data directory resolution.
/// - Debug builds stay isolated in `%USERPROFILE%\.winbar-v3-dev`.
/// - Production builds use `%LOCALAPPDATA%\InfinityBar` and non-destructively migrate
///   existing files from `%USERPROFILE%\.winbar-v3-dev` on first launch.
pub fn resolve_dev_data_dir() -> PathBuf {
    let legacy = if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        PathBuf::from(home).join(DEV_DATA_DIR_NAME)
    } else {
        std::env::temp_dir().join(DEV_DATA_DIR_NAME)
    };
    let exe_l = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let is_dev_build = cfg!(debug_assertions)
        || exe_l.contains("\\target\\debug\\")
        || exe_l.contains("\\target\\release\\");
    if is_dev_build {
        return legacy;
    }
    let prod = std::env::var_os("LOCALAPPDATA")
        .map(|base| PathBuf::from(base).join("InfinityBar"))
        .unwrap_or_else(|| legacy.clone());
    if prod != legacy {
        migrate_legacy_data_dir(&legacy, &prod);
    }
    prod
}

/// Non-destructively copies top-level user data files (`config.json`, `todos.json`,
/// `music_history.json`, notes, clipboard pins, `update_state.json`, etc.) from `legacy`
/// to `prod` without overwriting any files that already exist in `prod`.
fn migrate_legacy_data_dir(legacy: &Path, prod: &Path) {
    if !legacy.is_dir() {
        return;
    }
    if std::fs::create_dir_all(prod).is_err() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(legacy) else {
        return;
    };
    for entry in entries.flatten() {
        let src = entry.path();
        let name = entry.file_name();
        let name_s = name.to_string_lossy();
        if src.is_dir()
            && (name_s.eq_ignore_ascii_case("logs") || name_s.eq_ignore_ascii_case("bin"))
        {
            continue;
        }
        let dst = prod.join(&name);
        if dst.exists() {
            continue;
        }
        if src.is_file() {
            let _ = std::fs::copy(&src, &dst);
        }
    }
}

/// High-level lifecycle phase of the native shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecyclePhase {
    Starting,
    Running,
    ShuttingDown,
    Stopped,
}

/// Pure, UI-thread-owned state tracking Phase 1 foundation lifecycle.
#[derive(Debug)]
pub struct AppState {
    pub phase: LifecyclePhase,
    pub data_dir: PathBuf,
    pub hwnd: Option<isize>,
    pub dpi: u32,
    pub active_workers: usize,
    pub last_error: Option<String>,
}

impl AppState {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            phase: LifecyclePhase::Starting,
            data_dir,
            hwnd: None,
            dpi: 96,
            active_workers: 0,
            last_error: None,
        }
    }

    /// Applies one typed event; returns `true` when the shell should begin closing.
    pub fn apply(&mut self, event: AppEvent) -> bool {
        match event {
            AppEvent::WindowCreated { hwnd, dpi } => {
                self.hwnd = Some(hwnd);
                self.dpi = dpi.max(96);
                self.phase = LifecyclePhase::Running;
                false
            }
            AppEvent::DpiChanged { hwnd, dpi, .. } => {
                if self.hwnd == Some(hwnd) {
                    self.dpi = dpi.max(96);
                }
                false
            }
            AppEvent::WorkerStarted { .. } => {
                self.active_workers = self.active_workers.saturating_add(1);
                false
            }
            AppEvent::WorkerStopped { .. } => {
                self.active_workers = self.active_workers.saturating_sub(1);
                false
            }
            AppEvent::WorkerFailed { name, message } => {
                self.active_workers = self.active_workers.saturating_sub(1);
                self.last_error = Some(format!("{name}: {message}"));
                false
            }
            AppEvent::CloseRequested => {
                if self.phase != LifecyclePhase::Stopped {
                    self.phase = LifecyclePhase::ShuttingDown;
                }
                true
            }
            AppEvent::ShutdownComplete => {
                self.hwnd = None;
                self.phase = LifecyclePhase::Stopped;
                false
            }
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }
}

/// Owned background worker with cooperative cancellation and guaranteed join on drop.
pub struct WorkerHandle {
    name: String,
    cancel: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl WorkerHandle {
    /// Spawns a named cooperative worker emitting lifecycle events onto `tx`.
    pub fn spawn<F>(name: impl Into<String>, tx: Sender<AppEvent>, task: F) -> std::io::Result<Self>
    where
        F: FnOnce(Arc<AtomicBool>) + Send + 'static,
    {
        let name = name.into();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);
        let worker_name = name.clone();
        let join = thread::Builder::new()
            .name(format!("winbar-v3-{worker_name}"))
            .spawn(move || {
                let _ = tx.send(AppEvent::WorkerStarted {
                    name: worker_name.clone(),
                });
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    task(cancel_worker);
                }));
                match result {
                    Ok(()) => {
                        let _ = tx.send(AppEvent::WorkerStopped { name: worker_name });
                    }
                    Err(_) => {
                        let _ = tx.send(AppEvent::WorkerFailed {
                            name: worker_name,
                            message: "worker panicked".to_owned(),
                        });
                    }
                }
            })?;
        Ok(Self {
            name,
            cancel,
            join: Some(join),
        })
    }

    pub fn request_stop(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    pub fn stop_and_join(&mut self) {
        self.request_stop();
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

/// Optional CLI flag (`--smoke-close-ms <ms>`) for automated launch/exit verification.
pub fn parse_smoke_close_ms(args: &[String]) -> Option<Duration> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--smoke-close-ms"
            && let Some(val) = iter.next()
            && let Ok(ms) = val.parse::<u64>()
        {
            return Some(Duration::from_millis(ms.min(30_000)));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn app_state_tracks_lifecycle_and_workers() {
        let mut s = AppState::new(PathBuf::from("test-dev"));
        assert_eq!(s.phase, LifecyclePhase::Starting);
        assert!(!s.apply(AppEvent::WindowCreated { hwnd: 42, dpi: 120 }));
        assert_eq!(s.phase, LifecyclePhase::Running);
        assert_eq!(s.dpi, 120);
        s.apply(AppEvent::WorkerStarted {
            name: "hb".to_owned(),
        });
        assert_eq!(s.active_workers, 1);
        s.apply(AppEvent::WorkerFailed {
            name: "hb".to_owned(),
            message: "boom".to_owned(),
        });
        assert_eq!(s.active_workers, 0);
        assert_eq!(s.last_error.as_deref(), Some("hb: boom"));
        assert!(s.apply(AppEvent::CloseRequested));
        assert_eq!(s.phase, LifecyclePhase::ShuttingDown);
        s.apply(AppEvent::ShutdownComplete);
        assert_eq!(s.phase, LifecyclePhase::Stopped);
        assert_eq!(s.hwnd, None);
    }

    #[test]
    fn dev_isolation_constants_do_not_collide_with_v2() {
        assert_ne!(DEV_MUTEX_NAME, "WinBar_SingleInstance_Mutex_v1");
        assert_ne!(DEV_DATA_DIR_NAME, ".winbar");
    }

    #[test]
    fn worker_handle_stops_and_emits_lifecycle_events() {
        let (tx, rx) = mpsc::channel();
        let mut worker = WorkerHandle::spawn("test-worker", tx, |cancel| {
            while !cancel.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(5));
            }
        })
        .expect("spawn worker");
        worker.stop_and_join();
        let events: Vec<_> = rx.try_iter().collect();
        assert!(events.contains(&AppEvent::WorkerStarted {
            name: "test-worker".to_owned()
        }));
        assert!(events.contains(&AppEvent::WorkerStopped {
            name: "test-worker".to_owned()
        }));
    }

    #[test]
    fn parse_smoke_close_ms_parses_and_clamps() {
        assert_eq!(parse_smoke_close_ms(&[]), None);
        let args = vec!["exe".into(), "--smoke-close-ms".into(), "250".into()];
        assert_eq!(
            parse_smoke_close_ms(&args),
            Some(Duration::from_millis(250))
        );
        let big = vec!["exe".into(), "--smoke-close-ms".into(), "999999".into()];
        assert_eq!(
            parse_smoke_close_ms(&big),
            Some(Duration::from_millis(30_000))
        );
    }
}
