//! Popup lifecycle manager: single active popup, nested subpage stack, Escape & theme refresh.
#![allow(dead_code)]

/// Tracks active popup identity, nested subpage navigation stack, and generation guard.
#[derive(Debug, Default)]
pub struct PopupManager {
    active_widget: Option<String>,
    page_stack: Vec<String>,
    request_seq: u64,
}

impl PopupManager {
    /// Opens a popup for `widget_id`, replacing any previously active popup and bumping `request_seq`.
    pub fn open(&mut self, widget_id: &str) -> u64 {
        self.active_widget = Some(widget_id.to_owned());
        self.page_stack.clear();
        self.page_stack.push("root".to_owned());
        self.request_seq = self.request_seq.wrapping_add(1);
        self.request_seq
    }

    /// Toggles `widget_id`: closes if already open, otherwise opens and returns new sequence token.
    pub fn toggle(&mut self, widget_id: &str) -> Option<u64> {
        if self.active_widget.as_deref() == Some(widget_id) {
            self.close();
            None
        } else {
            Some(self.open(widget_id))
        }
    }

    pub fn push_subpage(&mut self, page: &str) {
        if self.active_widget.is_some() {
            self.page_stack.push(page.to_owned());
        }
    }

    /// Pops nested subpage if present; returns `true` when already at root (caller may close).
    pub fn go_back_or_should_close(&mut self) -> bool {
        if self.page_stack.len() > 1 {
            self.page_stack.pop();
            false
        } else {
            self.close();
            true
        }
    }

    pub fn close(&mut self) {
        self.active_widget = None;
        self.page_stack.clear();
        self.request_seq = self.request_seq.wrapping_add(1);
    }

    pub fn active_widget(&self) -> Option<&str> {
        self.active_widget.as_deref()
    }

    pub fn current_page(&self) -> Option<&str> {
        self.page_stack.last().map(String::as_str)
    }

    pub fn is_fresh(&self, seq: u64) -> bool {
        self.active_widget.is_some() && self.request_seq == seq
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_manager_tracks_toggle_subpages_and_stale_tokens() {
        let mut pm = PopupManager::default();
        let s1 = pm.open("control_center");
        assert!(pm.is_fresh(s1));
        assert_eq!(pm.current_page(), Some("root"));

        pm.push_subpage("wifi");
        assert_eq!(pm.current_page(), Some("wifi"));
        assert!(!pm.go_back_or_should_close());
        assert_eq!(pm.current_page(), Some("root"));
        assert!(pm.go_back_or_should_close());
        assert!(!pm.is_fresh(s1));
        assert_eq!(pm.active_widget(), None);

        let s2 = pm.toggle("clock").expect("open clock");
        assert!(pm.is_fresh(s2));
        assert_eq!(pm.toggle("clock"), None);
        assert!(!pm.is_fresh(s2));
    }
}
