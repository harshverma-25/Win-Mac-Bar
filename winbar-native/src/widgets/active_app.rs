//! `active_app` widget: foreground HWND metadata and safe window action descriptors.

use crate::services::ServiceOutcome;
use crate::services::active_app::ActiveAppSnapshot;

/// Window management actions offered in the Active App popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowAction {
    Minimize,
    MaximizeRestore,
    TogglePinTopmost,
    Close,
}

#[derive(Debug, Clone, Default)]
pub struct ActiveAppState {
    pub current: Option<ActiveAppSnapshot>,
    pub is_pinned: bool,
    pub status: Option<String>,
}

impl ActiveAppState {
    pub fn update(&mut self, outcome: ServiceOutcome<ActiveAppSnapshot>) {
        match outcome {
            ServiceOutcome::Success(snap) => {
                self.current = Some(snap);
                self.status = None;
            }
            ServiceOutcome::Unavailable(msg) => {
                self.current = None;
                self.status = Some(msg);
            }
            _ => {}
        }
    }

    pub fn display_label(&self) -> &str {
        self.current
            .as_ref()
            .map(|c| {
                if c.app_name.is_empty() {
                    "Desktop"
                } else {
                    c.app_name.as_str()
                }
            })
            .unwrap_or("Desktop")
    }

    /// Validates that a foreground HWND target is non-zero before attempting any window action.
    pub fn has_valid_target(&self) -> bool {
        self.current.as_ref().is_some_and(|c| c.hwnd != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_missing_and_valid_foreground_targets() {
        let mut st = ActiveAppState::default();
        assert!(!st.has_valid_target());
        assert_eq!(st.display_label(), "Desktop");
        st.update(ServiceOutcome::Success(ActiveAppSnapshot {
            hwnd: 0x1234,
            pid: 42,
            app_name: "Code".to_owned(),
            window_title: "main.rs".to_owned(),
        }));
        assert!(st.has_valid_target());
        assert_eq!(st.display_label(), "Code");
    }
}
