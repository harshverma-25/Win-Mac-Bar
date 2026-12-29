//! Atomic file persistence, `.bak` backup, corrupt JSON preservation, and safe read-only v2 import.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Writes UTF-8 text atomically (temp file in same directory → `sync_all` → optional `.bak` → rename).
pub fn atomic_write_text(path: &Path, text: &str, backup: bool) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    fs::create_dir_all(parent)?;

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.json");
    let tmp_path = parent.join(format!(".{fname}.{}.{stamp}.tmp", std::process::id()));

    let write_res = (|| -> io::Result<()> {
        let mut f = File::create(&tmp_path)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);

        if backup && path.exists() {
            let bak_path = parent.join(format!("{fname}.bak"));
            let _ = fs::copy(path, bak_path);
        }
        // On Windows, replace the destination atomically via `MoveFileExW` without deleting it
        // first, preventing data loss if the process crashes mid-write.
        #[cfg(windows)]
        {
            use windows::Win32::Storage::FileSystem::{
                MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
            };
            use windows::core::HSTRING;

            let src = HSTRING::from(tmp_path.as_os_str());
            let dst = HSTRING::from(path.as_os_str());
            unsafe {
                MoveFileExW(
                    &src,
                    &dst,
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            }
            .map_err(|err| io::Error::from_raw_os_error(err.code().0 & 0xFFFF))?;
        }
        #[cfg(not(windows))]
        {
            fs::rename(&tmp_path, path)?;
        }
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

/// Moves a corrupt configuration file aside so user data is never silently lost.
pub fn preserve_corrupt_file(path: &Path) -> io::Result<PathBuf> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let backup = parent.join(format!("config.corrupt.{secs}.json"));
    fs::rename(path, &backup)?;
    Ok(backup)
}
