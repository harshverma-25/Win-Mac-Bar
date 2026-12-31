//! Bounded local music folder indexer matching WinBar v2 supported audio extensions.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::media::{TrackInfo, TrackSource};

/// Supported local audio extensions matching WinBar v2 (`AUDIO_EXTS`).
pub const AUDIO_EXTS: &[&str] = &["mp3", "m4a", "wav", "flac", "ogg", "aac", "wma"];

const MAX_SCAN_DEPTH: usize = 4;
const MAX_TRACKS: usize = 2000;
const LOCAL_CACHE_TTL: Duration = Duration::from_secs(30);

struct LocalCache {
    roots_key: String,
    tracks: Vec<TrackInfo>,
    scanned_at: Instant,
}

fn local_cache() -> &'static Mutex<Option<LocalCache>> {
    static C: OnceLock<Mutex<Option<LocalCache>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}

/// Scans configured folders (falling back to `~/Music` when empty) with a 30 s TTL cache.
pub fn scan_configured_folders_cached(configured: &[String], force: bool) -> Vec<TrackInfo> {
    let roots: Vec<PathBuf> = if configured.is_empty() {
        default_music_dir().into_iter().collect()
    } else {
        configured
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect()
    };
    let key = roots
        .iter()
        .map(|p| p.to_string_lossy().to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join("|");
    if !force
        && let Ok(guard) = local_cache().lock()
        && let Some(ref c) = *guard
        && c.roots_key == key
        && c.scanned_at.elapsed() < LOCAL_CACHE_TTL
    {
        return c.tracks.clone();
    }
    let tracks = scan_local_folders(&roots);
    if let Ok(mut guard) = local_cache().lock() {
        *guard = Some(LocalCache {
            roots_key: key,
            tracks: tracks.clone(),
            scanned_at: Instant::now(),
        });
    }
    tracks
}

/// Returns the user's default `Music` directory without creating or mutating anything.
pub fn default_music_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Music"))
}

/// Checks whether a path has one of the supported audio extensions.
pub fn is_supported_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| AUDIO_EXTS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Scans configured local folders with strict depth/count bounds and zero symlink traversal.
pub fn scan_local_folders(roots: &[PathBuf]) -> Vec<TrackInfo> {
    let mut tracks = Vec::new();
    for root in roots {
        if tracks.len() >= MAX_TRACKS || !root.is_dir() {
            continue;
        }
        scan_dir_recursive(root, 0, &mut tracks);
    }
    tracks.sort_by(|a, b| {
        a.title
            .to_ascii_lowercase()
            .cmp(&b.title.to_ascii_lowercase())
    });
    tracks
}

fn scan_dir_recursive(dir: &Path, depth: usize, out: &mut Vec<TrackInfo>) {
    if depth > MAX_SCAN_DEPTH || out.len() >= MAX_TRACKS {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_TRACKS {
            break;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if ft.is_dir() {
            scan_dir_recursive(&path, depth + 1, out);
        } else if ft.is_file() && is_supported_audio(&path) {
            let (artist, title) = parse_track_filename(&path);
            out.push(TrackInfo {
                source: TrackSource::Local,
                title,
                artist,
                reference: path.to_string_lossy().into_owned(),
                duration_sec: 0.0,
                thumb_url: String::new(),
            });
        }
    }
}

/// Parses `"Artist - Title.ext"` safely, falling back to `"Local Library"` and file stem.
pub fn parse_track_filename(path: &Path) -> (String, String) {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown Track")
        .trim();
    if let Some((left, right)) = stem.split_once(" - ") {
        let artist = left.trim();
        let title = right.trim();
        if !artist.is_empty() && !title.is_empty() {
            return (artist.to_owned(), title.to_owned());
        }
    }
    ("Local Library".to_owned(), stem.to_owned())
}

/// Filters tracks by title or artist using case-insensitive substring matching.
pub fn filter_tracks<'a>(tracks: &'a [TrackInfo], query: &str) -> Vec<&'a TrackInfo> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return tracks.iter().collect();
    }
    tracks
        .iter()
        .filter(|t| {
            t.title.to_ascii_lowercase().contains(&q) || t.artist.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_bounded_audio_files_and_filters() {
        let root =
            std::env::temp_dir().join(format!("winbar_v3_music_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("Album")).unwrap();
        fs::write(root.join("Artist One - Song Alpha.mp3"), b"").unwrap();
        fs::write(root.join("Album").join("Track Beta.flac"), b"").unwrap();
        fs::write(root.join("ignore.txt"), b"").unwrap();

        let tracks = scan_local_folders(std::slice::from_ref(&root));
        assert_eq!(tracks.len(), 2);
        let alpha = tracks.iter().find(|t| t.title == "Song Alpha").unwrap();
        assert_eq!(alpha.artist, "Artist One");
        assert_eq!(filter_tracks(&tracks, "beta").len(), 1);
        assert_eq!(filter_tracks(&tracks, "nonexistent").len(), 0);

        let _ = fs::remove_dir_all(&root);
    }
}
