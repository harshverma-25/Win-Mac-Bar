//! Bounded rotating file logging, tracing initialization, and rate-limited diagnostics.
//!
//! Security rule: never log passwords, Wi-Fi profile XML, notes, clipboard text, or secrets.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
const MAX_BACKUPS: usize = 3;

/// Thread-safe rotating file writer (`winbar-v3.log`, `.1`, `.2`, `.3`).
#[derive(Clone)]
pub struct RotatingLogWriter {
    inner: Arc<Mutex<RotatingInner>>,
}

struct RotatingInner {
    path: PathBuf,
    max_bytes: u64,
    max_backups: usize,
    file: Option<File>,
    current_len: u64,
}

impl RotatingLogWriter {
    pub fn new(path: PathBuf, max_bytes: u64, max_backups: usize) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let current_len = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self {
            inner: Arc::new(Mutex::new(RotatingInner {
                path,
                max_bytes,
                max_backups,
                file: Some(file),
                current_len,
            })),
        })
    }

    fn rotate_locked(inner: &mut RotatingInner) -> io::Result<()> {
        inner.file.take();
        for idx in (1..=inner.max_backups).rev() {
            let dst = backup_path(&inner.path, idx);
            let src = if idx == 1 {
                inner.path.clone()
            } else {
                backup_path(&inner.path, idx - 1)
            };
            if src.exists() {
                let _ = fs::remove_file(&dst);
                let _ = fs::rename(&src, &dst);
            }
        }
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&inner.path)?;
        inner.file = Some(file);
        inner.current_len = 0;
        Ok(())
    }
}

fn backup_path(base: &Path, idx: usize) -> PathBuf {
    let mut name = base.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{idx}"));
    base.with_file_name(name)
}

pub struct RotatingGuard {
    inner: Arc<Mutex<RotatingInner>>,
}

impl Write for RotatingGuard {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if inner.current_len + buf.len() as u64 > inner.max_bytes && inner.current_len > 0 {
            RotatingLogWriter::rotate_locked(&mut inner)?;
        }
        if let Some(ref mut file) = inner.file {
            let written = file.write(buf)?;
            inner.current_len += written as u64;
            Ok(written)
        } else {
            Ok(buf.len())
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(ref mut file) = inner.file {
            file.flush()?;
        }
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for RotatingLogWriter {
    type Writer = RotatingGuard;

    fn make_writer(&'a self) -> Self::Writer {
        RotatingGuard {
            inner: Arc::clone(&self.inner),
        }
    }
}

/// Rate-limiter preventing repeated warning storms for noisy native errors.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Default)]
pub struct RateLimiter {
    entries: Mutex<HashMap<String, (Instant, u64)>>,
}

#[cfg_attr(not(test), allow(dead_code))]
impl RateLimiter {
    /// Returns `Some(suppressed_count)` when a message for `key` should be emitted now.
    pub fn allow(&self, key: &str, interval: Duration, now: Instant) -> Option<u64> {
        let mut map = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        match map.get_mut(key) {
            Some((last, suppressed)) if now.duration_since(*last) < interval => {
                *suppressed += 1;
                None
            }
            Some((last, suppressed)) => {
                let prev = *suppressed;
                *last = now;
                *suppressed = 0;
                Some(prev)
            }
            None => {
                map.insert(key.to_owned(), (now, 0));
                Some(0)
            }
        }
    }
}

/// Initializes structured tracing to `<data_dir>/logs/winbar-v3.log` and installs a panic hook.
pub fn init(data_dir: &Path) -> io::Result<PathBuf> {
    let log_path = data_dir.join("logs").join("winbar-v3.log");
    let writer = RotatingLogWriter::new(log_path.clone(), MAX_LOG_BYTES, MAX_BACKUPS)?;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_target(true)
        .with_thread_names(true)
        .with_writer(writer)
        .try_init();

    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        let loc = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown".to_owned());
        tracing::error!(thread = name, location = %loc, "Unhandled panic: {}", info);
        prev_hook(info);
    }));

    Ok(log_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limiter_suppresses_and_reports_count() {
        let rl = RateLimiter::default();
        let t0 = Instant::now();
        let interval = Duration::from_secs(10);
        assert_eq!(rl.allow("k", interval, t0), Some(0));
        assert_eq!(rl.allow("k", interval, t0 + Duration::from_secs(1)), None);
        assert_eq!(rl.allow("k", interval, t0 + Duration::from_secs(5)), None);
        assert_eq!(
            rl.allow("k", interval, t0 + Duration::from_secs(11)),
            Some(2)
        );
    }

    #[test]
    fn rotating_writer_rolls_backups() {
        let dir = std::env::temp_dir().join(format!("winbar_v3_log_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("test.log");
        let writer = RotatingLogWriter::new(path.clone(), 20, 2).expect("create writer");
        let mut w = writer.make_writer();
        w.write_all(b"012345678901234\n").expect("write 1");
        w.write_all(b"abcdefghijklmno\n").expect("write 2");
        w.write_all(b"ABCDEFGHIJKLMNO\n").expect("write 3");
        w.flush().expect("flush");
        assert!(path.exists());
        assert!(backup_path(&path, 1).exists());
        assert!(backup_path(&path, 2).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
