//! Lightweight persistent To-do checklist (`todos.json`) for the Home Panel popup.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Maximum retained to-do items.
pub const MAX_TODOS: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    pub id: u64,
    pub text: String,
    pub done: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TodosState {
    pub items: Vec<TodoItem>,
    #[serde(default)]
    next_id: u64,
}

impl TodosState {
    pub fn load(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut st: Self = serde_json::from_str(&raw).unwrap_or_default();
        let max_id = st.items.iter().map(|i| i.id).max().unwrap_or(0);
        if st.next_id <= max_id {
            st.next_id = max_id.saturating_add(1);
        }
        st
    }

    pub fn save(&self, path: &Path) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = crate::config::storage::atomic_write_text(path, &json, false);
        }
    }

    pub fn add(&mut self, raw: &str) -> bool {
        let text = raw.trim();
        if text.is_empty() {
            return false;
        }
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        self.items.insert(
            0,
            TodoItem {
                id,
                text: text.chars().take(120).collect(),
                done: false,
            },
        );
        self.items.truncate(MAX_TODOS);
        true
    }

    pub fn toggle(&mut self, id: u64) -> bool {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.done = !item.done;
            return true;
        }
        false
    }

    pub fn delete(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.id != id);
        self.items.len() != before
    }

    pub fn pending_count(&self) -> usize {
        self.items.iter().filter(|i| !i.done).count()
    }

    pub fn done_count(&self) -> usize {
        self.items.iter().filter(|i| i.done).count()
    }

    pub fn clear_done(&mut self) -> bool {
        let before = self.items.len();
        self.items.retain(|i| !i.done);
        self.items.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todo_add_toggle_delete_round_trip() {
        let mut t = TodosState::default();
        assert!(!t.add("   "));
        assert!(t.add("Finish Infinity Bar"));
        assert!(t.add("Ship release"));
        assert_eq!(t.pending_count(), 2);
        assert_eq!(t.done_count(), 0);
        let id = t.items[0].id;
        assert!(t.toggle(id));
        assert_eq!(t.pending_count(), 1);
        assert_eq!(t.done_count(), 1);
        assert!(t.clear_done());
        assert_eq!(t.items.len(), 1);
        assert!(!t.clear_done());
        let id2 = t.items[0].id;
        assert!(t.delete(id2));
        assert_eq!(t.items.len(), 0);
    }
}

