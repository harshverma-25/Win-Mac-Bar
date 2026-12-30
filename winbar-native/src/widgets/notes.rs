//! `notes` widget: persistent saved multi-notes (`notes.json`) with atomic `.tmp` + `.bak` saves
//! and automatic migration from legacy single-file `notes.md`.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const MAX_NOTES: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteEntry {
    pub id: u64,
    pub body: String,
    pub updated_epoch: u64,
}

impl NoteEntry {
    /// Clean short tab label derived from the first non-empty line.
    pub fn tab_title(&self) -> String {
        let first = self
            .body
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("New Note");
        let trimmed = first.trim_start_matches(['#', '-', '*', '•', ' ']);
        let src = if trimmed.is_empty() { first } else { trimmed };
        if src.chars().count() <= 14 {
            src.to_owned()
        } else {
            let cut: String = src.chars().take(13).collect();
            format!("{}…", cut.trim_end())
        }
    }

    pub fn word_count(&self) -> usize {
        self.body.split_whitespace().count()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotesState {
    #[serde(default)]
    pub notes: Vec<NoteEntry>,
    #[serde(default)]
    pub active_id: u64,
    #[serde(default = "default_next_id")]
    pub next_id: u64,
    #[serde(skip)]
    pub text: String,
    #[serde(skip)]
    pub dirty: bool,
    #[serde(skip)]
    pub confirm_delete_id: Option<u64>,
    #[serde(skip)]
    pub last_error: Option<String>,
}

fn default_next_id() -> u64 {
    2
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Default for NotesState {
    fn default() -> Self {
        let first = NoteEntry {
            id: 1,
            body: String::new(),
            updated_epoch: now_epoch(),
        };
        Self {
            notes: vec![first],
            active_id: 1,
            next_id: 2,
            text: String::new(),
            dirty: false,
            confirm_delete_id: None,
            last_error: None,
        }
    }
}

impl NotesState {
    /// Loads saved multi-notes from `notes.json`, auto-migrating legacy `notes.md` when present.
    pub fn load_from(path: &Path) -> Self {
        let json_path = if path.extension().and_then(|e| e.to_str()) == Some("md") {
            path.with_extension("json")
        } else {
            path.to_path_buf()
        };
        let try_parse = |p: &Path| -> Option<Self> {
            let raw = fs::read_to_string(p).ok()?;
            serde_json::from_str::<Self>(&raw).ok()
        };
        if let Some(mut st) =
            try_parse(&json_path).or_else(|| try_parse(&json_path.with_extension("json.bak")))
        {
            if st.notes.is_empty() {
                st = Self::default();
            } else {
                let max_id = st.notes.iter().map(|n| n.id).max().unwrap_or(0);
                if st.next_id <= max_id {
                    st.next_id = max_id + 1;
                }
                if !st.notes.iter().any(|n| n.id == st.active_id) {
                    st.active_id = st.notes[0].id;
                }
                st.sync_active_text();
            }
            return st;
        }
        // Fallback: migrate legacy single-file `notes.md`.
        let legacy_md = if path.extension().and_then(|e| e.to_str()) == Some("md") {
            path.to_path_buf()
        } else {
            path.with_extension("md")
        };
        match fs::read_to_string(&legacy_md) {
            Ok(text) => Self {
                notes: vec![NoteEntry {
                    id: 1,
                    body: text.clone(),
                    updated_epoch: now_epoch(),
                }],
                active_id: 1,
                next_id: 2,
                text,
                dirty: true,
                confirm_delete_id: None,
                last_error: None,
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(err) => Self {
                last_error: Some(format!("Failed to load notes: {err}")),
                ..Default::default()
            },
        }
    }

    pub fn sync_active_text(&mut self) {
        if let Some(n) = self.notes.iter().find(|n| n.id == self.active_id) {
            self.text = n.body.clone();
        } else if let Some(first) = self.notes.first() {
            self.active_id = first.id;
            self.text = first.body.clone();
        } else {
            self.text.clear();
        }
    }

    pub fn active_note(&self) -> Option<&NoteEntry> {
        self.notes.iter().find(|n| n.id == self.active_id)
    }

    pub fn set_text(&mut self, next: String) {
        if next != self.text {
            self.text = next.clone();
            if let Some(n) = self.notes.iter_mut().find(|n| n.id == self.active_id) {
                n.body = next;
                n.updated_epoch = now_epoch();
            }
            self.dirty = true;
        }
    }

    pub fn add_note(&mut self) -> u64 {
        if self.notes.len() >= MAX_NOTES {
            return self.active_id;
        }
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        self.notes.push(NoteEntry {
            id,
            body: String::new(),
            updated_epoch: now_epoch(),
        });
        self.active_id = id;
        self.text.clear();
        self.confirm_delete_id = None;
        self.dirty = true;
        id
    }

    pub fn select_note(&mut self, id: u64) -> bool {
        if self.notes.iter().any(|n| n.id == id) {
            self.active_id = id;
            self.confirm_delete_id = None;
            self.sync_active_text();
            true
        } else {
            false
        }
    }

    pub fn delete_note(&mut self, id: u64) -> bool {
        if self.notes.len() <= 1 {
            // Keep at least one scratchpad note, just clear it cleanly.
            self.set_text(String::new());
            self.confirm_delete_id = None;
            return true;
        }
        let before = self.notes.len();
        self.notes.retain(|n| n.id != id);
        if self.notes.len() != before {
            if self.active_id == id {
                self.active_id = self.notes[0].id;
            }
            self.confirm_delete_id = None;
            self.sync_active_text();
            self.dirty = true;
            true
        } else {
            false
        }
    }

    /// Returns `true` if any saved note or the active scratchpad has non-whitespace content.
    pub fn has_content(&self) -> bool {
        !self.text.trim().is_empty() || self.notes.iter().any(|n| !n.body.trim().is_empty())
    }

    /// Writes `notes.json` atomically via `.tmp` + `.bak` replacement.
    pub fn save_atomic(&mut self, path: &Path) -> Result<(), String> {
        let target = if path.extension().and_then(|e| e.to_str()) == Some("md") {
            path.with_extension("json")
        } else {
            path.to_path_buf()
        };
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
        }
        let tmp = target.with_extension("json.tmp");
        let bak = target.with_extension("json.bak");
        let json =
            serde_json::to_string_pretty(self).map_err(|e| format!("serialize failed: {e}"))?;
        fs::write(&tmp, json.as_bytes()).map_err(|e| format!("temp write failed: {e}"))?;
        if target.exists() {
            let _ = fs::copy(&target, &bak);
        }
        fs::rename(&tmp, &target).map_err(|e| format!("atomic rename failed: {e}"))?;
        self.dirty = false;
        self.last_error = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_reloads_unicode_notes_atomically() {
        let dir = std::env::temp_dir().join(format!("winbar_v3_notes_test_{}", std::process::id()));
        let p = dir.join("notes.json");
        let mut n = NotesState::default();
        n.set_text("नमस्ते — Rust 3.0 notes 🚀".to_owned());
        let id2 = n.add_note();
        n.set_text("Second saved note".to_owned());
        assert!(n.dirty);
        n.save_atomic(&p).unwrap();
        assert!(!n.dirty);

        let loaded = NotesState::load_from(&p);
        assert_eq!(loaded.notes.len(), 2);
        assert_eq!(loaded.active_id, id2);
        assert_eq!(loaded.text, "Second saved note");
        assert!(loaded.last_error.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn has_content_tracks_non_empty_notes() {
        let mut n = NotesState::default();
        assert!(!n.has_content());
        n.set_text("   ".to_owned());
        assert!(!n.has_content());
        n.set_text("Buy milk".to_owned());
        assert!(n.has_content());
    }

    #[test]
    fn migrates_legacy_notes_md_and_derives_tab_titles() {
        let dir = std::env::temp_dir().join(format!("winbar_v3_notes_mig_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let md = dir.join("notes.md");
        fs::write(&md, "# Meeting Plan\nSend PDF to team").unwrap();
        let st = NotesState::load_from(&md);
        assert_eq!(st.notes.len(), 1);
        assert_eq!(st.notes[0].tab_title(), "Meeting Plan");
        assert_eq!(st.notes[0].word_count(), 7);
        let _ = fs::remove_dir_all(&dir);
    }
}
