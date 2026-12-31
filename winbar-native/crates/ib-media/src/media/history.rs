//! Persistent Recently Played music history matching WinBar V2 (`music_history.json`).
//!
//! Uses V2-compatible JSON keys (`source`, `title`, `artist`, `ref`, `duration`, `thumb_url`),
//! capped at `MAX_HISTORY = 20`, written atomically under the isolated V3 data directory.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::media::{TrackInfo, TrackSource};

pub const MAX_HISTORY: usize = 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HistoryRecord {
    #[serde(default = "default_source")]
    source: String,
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(rename = "ref")]
    reference: String,
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    thumb_url: String,
}

fn default_source() -> String {
    "youtube".to_owned()
}

impl From<&TrackInfo> for HistoryRecord {
    fn from(t: &TrackInfo) -> Self {
        Self {
            source: match t.source {
                TrackSource::Local => "local".to_owned(),
                TrackSource::YouTube => "youtube".to_owned(),
                TrackSource::Smtc => "youtube".to_owned(),
            },
            title: t.title.clone(),
            artist: t.artist.clone(),
            reference: t.reference.clone(),
            duration: if t.duration_sec.is_finite() && t.duration_sec >= 0.0 {
                t.duration_sec
            } else {
                0.0
            },
            thumb_url: t.thumb_url.clone(),
        }
    }
}

impl HistoryRecord {
    fn into_track(self) -> Option<TrackInfo> {
        if self.title.trim().is_empty() || self.reference.trim().is_empty() {
            return None;
        }
        let source = if self.source.eq_ignore_ascii_case("local") {
            TrackSource::Local
        } else {
            TrackSource::YouTube
        };
        Some(TrackInfo {
            source,
            title: self.title,
            artist: self.artist,
            reference: self.reference,
            duration_sec: if self.duration.is_finite() && self.duration >= 0.0 {
                self.duration
            } else {
                0.0
            },
            thumb_url: self.thumb_url,
        })
    }
}

/// Loads up to `MAX_HISTORY` tracks from `path`, returning an empty list on missing/corrupt data.
pub fn load_history(path: &Path) -> Vec<TrackInfo> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(records) = serde_json::from_str::<Vec<HistoryRecord>>(&raw) else {
        return Vec::new();
    };
    records
        .into_iter()
        .take(MAX_HISTORY)
        .filter_map(HistoryRecord::into_track)
        .collect()
}

/// Deduplicates `track` to the front of `history`, enforces `MAX_HISTORY`, and persists atomically.
pub fn record_history(history: &mut Vec<TrackInfo>, track: &TrackInfo, path: &Path) {
    history.retain(|t| t.reference != track.reference);
    history.insert(0, track.clone());
    history.truncate(MAX_HISTORY);
    let _ = save_history(history, path);
}

/// Removes a single entry by `reference` from `history` and persists `music_history.json` atomically.
/// Returns `true` when an entry was removed.
pub fn remove_history_entry(history: &mut Vec<TrackInfo>, reference: &str, path: &Path) -> bool {
    let before = history.len();
    history.retain(|t| t.reference != reference);
    if history.len() != before {
        let _ = save_history(history, path);
        true
    } else {
        false
    }
}

/// Saves `history` atomically via temp file + rename.
pub fn save_history(history: &[TrackInfo], path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let records: Vec<HistoryRecord> = history
        .iter()
        .take(MAX_HISTORY)
        .map(HistoryRecord::from)
        .collect();
    let json = serde_json::to_string_pretty(&records).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json.as_bytes())?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_round_trips_dedups_and_caps_at_20() {
        let dir = std::env::temp_dir().join(format!("winbar_v3_hist_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("music_history.json");
        let mut hist = Vec::new();
        for i in 0..25 {
            record_history(
                &mut hist,
                &TrackInfo {
                    source: if i % 2 == 0 {
                        TrackSource::YouTube
                    } else {
                        TrackSource::Local
                    },
                    title: format!("Track {i}"),
                    artist: "Artist".to_owned(),
                    reference: format!("https://www.youtube.com/watch?v=id{i:09}"),
                    duration_sec: 120.0 + i as f64,
                    thumb_url: format!("https://i.ytimg.com/vi/id{i:09}/hqdefault.jpg"),
                },
                &path,
            );
        }
        assert_eq!(hist.len(), MAX_HISTORY);
        assert_eq!(hist[0].title, "Track 24");

        // Re-playing an older track promotes it to index 0 without duplicating.
        let promoted = hist[5].clone();
        record_history(&mut hist, &promoted, &path);
        assert_eq!(hist.len(), MAX_HISTORY);
        assert_eq!(hist[0].reference, promoted.reference);

        let reloaded = load_history(&path);
        assert_eq!(reloaded.len(), MAX_HISTORY);
        assert_eq!(reloaded[0].reference, promoted.reference);
        assert!(reloaded[0].thumb_url.starts_with("https://"));

        // Verify V2 key compatibility (`ref`, `duration`).
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains("\"ref\""));
        assert!(raw.contains("\"duration\""));
        assert!(raw.contains("\"thumb_url\""));

        // Verify single-entry removal persists atomically.
        let target_ref = reloaded[0].reference.clone();
        assert!(remove_history_entry(&mut hist, &target_ref, &path));
        assert!(!remove_history_entry(&mut hist, &target_ref, &path));
        assert_eq!(hist.len(), MAX_HISTORY - 1);
        let after_remove = load_history(&path);
        assert_eq!(after_remove.len(), MAX_HISTORY - 1);
        assert!(after_remove.iter().all(|t| t.reference != target_ref));

        let _ = fs::remove_dir_all(&dir);
    }
}
