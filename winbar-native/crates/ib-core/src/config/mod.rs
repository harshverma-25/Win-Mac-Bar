//! Typed configuration store with diffed dirty-key tracking, debounced saves, and unit tests.
#![allow(dead_code)]

pub mod migrate;
pub mod schema;
pub mod storage;

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use migrate::{MigrationReport, parse_and_migrate};
use schema::WinBarConfig;
use storage::{atomic_write_text, preserve_corrupt_file};

/// Manages WinBar 3.0 configuration inside an isolated directory (`~/.winbar-v3-dev/` in dev).
pub struct ConfigStore {
    path: PathBuf,
    config: WinBarConfig,
    last_report: MigrationReport,
    dirty_since: Option<Instant>,
    pub last_error: Option<String>,
}

impl ConfigStore {
    pub fn load_from_dir(data_dir: &Path) -> Self {
        let path = data_dir.join("config.json");
        let mut store = Self {
            path,
            config: WinBarConfig::default(),
            last_report: MigrationReport::default(),
            dirty_since: None,
            last_error: None,
        };
        store.reload();
        store
    }

    pub fn reload(&mut self) {
        if !self.path.exists() {
            self.config = WinBarConfig::default();
            self.last_report = MigrationReport::default();
            self.last_error = None;
            return;
        }
        let raw = match fs::read_to_string(&self.path) {
            Ok(txt) => txt,
            Err(err) => {
                self.last_error = Some(format!("Failed reading config: {err}"));
                return;
            }
        };
        match parse_and_migrate(&raw) {
            Ok((cfg, report)) => {
                self.config = cfg;
                self.last_report = report;
                self.last_error = None;
            }
            Err(err) => {
                let backup = preserve_corrupt_file(&self.path).ok();
                self.config = WinBarConfig::default();
                self.last_report = MigrationReport::default();
                self.last_error = Some(match backup {
                    Some(b) => format!("Corrupt config preserved at {}: {err}", b.display()),
                    None => format!("Corrupt config reset to defaults: {err}"),
                });
            }
        }
    }

    pub fn config(&self) -> &WinBarConfig {
        &self.config
    }

    pub fn last_report(&self) -> &MigrationReport {
        &self.last_report
    }

    /// Replaces the in-memory config, computes changed top-level keys, and marks dirty for debounce.
    pub fn apply_change(&mut self, next: WinBarConfig, now: Instant) -> BTreeSet<String> {
        let changed = diff_keys(&self.config, &next);
        if !changed.is_empty() {
            self.config = next;
            if self.dirty_since.is_none() {
                self.dirty_since = Some(now);
            }
        }
        changed
    }

    /// Returns `true` when pending edits have waited at least `debounce`.
    pub fn should_flush(&self, now: Instant, debounce: Duration) -> bool {
        self.dirty_since
            .is_some_and(|since| now.duration_since(since) >= debounce)
    }

    /// Persists immediately via atomic write with `.bak` backup.
    pub fn save_now(&mut self) -> io::Result<()> {
        let json = serde_json::to_string_pretty(&self.config)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        match atomic_write_text(&self.path, &json, true) {
            Ok(()) => {
                self.dirty_since = None;
                self.last_error = None;
                Ok(())
            }
            Err(err) => {
                self.last_error = Some(format!("Could not save settings: {err}"));
                Err(err)
            }
        }
    }

    /// Read-only import from a copied v2 JSON file (never modifies the source file).
    pub fn import_readonly_copy(&mut self, source: &Path) -> io::Result<MigrationReport> {
        if let Some(name) = source.file_name().and_then(|n| n.to_str())
            && migrate::is_forbidden_migration_file(name)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Refusing to import ephemeral/log/recovery file as config",
            ));
        }
        let raw = fs::read_to_string(source)?;
        let (cfg, report) =
            parse_and_migrate(&raw).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        self.config = cfg;
        self.last_report = report.clone();
        self.last_error = None;
        Ok(report)
    }
}

/// Computes top-level JSON keys that differ between two `WinBarConfig` values.
pub fn diff_keys(before: &WinBarConfig, after: &WinBarConfig) -> BTreeSet<String> {
    let mut changed = BTreeSet::new();
    let (Ok(serde_json::Value::Object(a)), Ok(serde_json::Value::Object(b))) =
        (serde_json::to_value(before), serde_json::to_value(after))
    else {
        return changed;
    };
    for (k, v) in &a {
        if b.get(k) != Some(v) {
            changed.insert(k.clone());
        }
    }
    for k in b.keys() {
        if !a.contains_key(k) {
            changed.insert(k.clone());
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::schema::{ACTIVE_WIDGET_IDS, BarStyle, CornerStyle, LAYOUT_PRESETS};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("winbar_v3_cfg_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    #[test]
    fn default_config_round_trips_with_49_v2_keys() {
        let cfg = WinBarConfig::default();
        let json = serde_json::to_string_pretty(&cfg).expect("serialize");
        let val: serde_json::Value = serde_json::from_str(&json).expect("parse");
        let obj = val.as_object().expect("object");
        // 49 v2 keys + schema_version + user_display_name + glass(2) + taskbar(8) = 61 top-level keys.
        assert_eq!(obj.len(), 61);

        let (parsed, report) = parse_and_migrate(&json).expect("migrate");
        assert_eq!(parsed, cfg);
        assert!(report.dropped_widget_ids.is_empty());
        assert!(report.clamped_keys.is_empty());
    }

    #[test]
    fn migrates_legacy_zones_removed_widgets_corner_and_unknown_keys() {
        let raw = "\u{feff}{\
            \"layout\": {\"left\": [\"active_app\", \"wifi\", \"volume\"], \"right\": [\"clock\", \"battery\"], \"overflow\": [\"weather\"], \"hidden\": [\"notes\"]},\
            \"corner_radius\": 4,\
            \"bar_height\": 999,\
            \"bar_opacity\": 0.01,\
            \"accent_color\": \"not-hex\",\
            \"popup_blur\": false,\
            \"future_custom_key\": \"keep-me\",\
            \"music_folders\": [\"C:/Music\", \"C:/Music\", \"  \", \"D:/Audio\"]\
        }";
        let (cfg, report) = parse_and_migrate(raw).expect("parse");
        assert!(report.migrated_corner_style);
        assert_eq!(cfg.corner_style, CornerStyle::Soft);
        assert!(report.migrated_legacy_zones);
        assert!(report.dropped_widget_ids.contains(&"wifi".to_owned()));
        assert!(report.dropped_widget_ids.contains(&"battery".to_owned()));
        assert_eq!(cfg.bar_height, 40);
        assert!((cfg.bar_opacity - 0.15).abs() < f64::EPSILON);
        assert_eq!(cfg.accent_color, "system");
        assert!(!cfg.popup_blur); // explicit false preserved!
        assert_eq!(cfg.music_folders, vec!["C:/Music", "D:/Audio"]);
        assert_eq!(
            cfg.extra.get("future_custom_key").and_then(|v| v.as_str()),
            Some("keep-me")
        );
        let all: Vec<&str> = cfg
            .layout
            .left
            .iter()
            .chain(&cfg.layout.right)
            .chain(&cfg.layout.disabled)
            .map(String::as_str)
            .collect();
        assert_eq!(all.len(), ACTIVE_WIDGET_IDS.len());
    }

    #[test]
    fn corrupt_config_is_preserved_and_atomic_backup_written() {
        let dir = temp_dir("corrupt");
        let cfg_path = dir.join("config.json");
        fs::write(&cfg_path, "{broken json").expect("write corrupt");

        let mut store = ConfigStore::load_from_dir(&dir);
        assert!(store.last_error.is_some());
        let corrupt_files: Vec<_> = fs::read_dir(&dir)
            .expect("readdir")
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains("corrupt"))
            .collect();
        assert_eq!(corrupt_files.len(), 1);

        store.save_now().expect("save 1");
        let mut next = store.config().clone();
        next.bar_style = BarStyle::Floating;
        let t0 = Instant::now();
        let diff = store.apply_change(next, t0);
        assert!(diff.contains("bar_style"));
        assert!(!store.should_flush(t0, Duration::from_millis(200)));
        assert!(store.should_flush(t0 + Duration::from_millis(250), Duration::from_millis(200)));
        store.save_now().expect("save 2");
        assert!(dir.join("config.json.bak").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn forbids_ephemeral_migration_files_and_validates_presets() {
        let dir = temp_dir("forbid");
        let flag = dir.join("clip_active.flag");
        fs::write(&flag, "12345").expect("write flag");
        let mut store = ConfigStore::load_from_dir(&dir);
        assert!(store.import_readonly_copy(&flag).is_err());

        for preset in LAYOUT_PRESETS {
            let total = preset.left.len() + preset.right.len() + preset.disabled.len();
            assert_eq!(total, ACTIVE_WIDGET_IDS.len(), "preset {}", preset.name);
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
