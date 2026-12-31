//! Keyboard focus traversal, Tab/Shift+Tab cycling, mouse capture, and visible focus ring state.

use crate::ui::ControlId;

/// Entry registered in tab order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusEntry {
    pub id: ControlId,
    pub enabled: bool,
}

/// Manages keyboard focus, Escape clear, and pointer capture for a window/popup.
#[derive(Debug, Default)]
pub struct FocusManager {
    order: Vec<FocusEntry>,
    focused: Option<ControlId>,
    keyboard_focus_visible: bool,
    captured: Option<ControlId>,
}

impl FocusManager {
    pub fn set_order(&mut self, entries: Vec<FocusEntry>) {
        self.order = entries;
        if let Some(cur) = self.focused
            && !self.order.iter().any(|e| e.id == cur && e.enabled)
        {
            self.focused = None;
        }
    }

    pub fn focused(&self) -> Option<ControlId> {
        self.focused
    }

    pub fn is_focus_ring_visible(&self, id: ControlId) -> bool {
        self.keyboard_focus_visible && self.focused == Some(id)
    }

    /// Moves focus forward (`Tab`) or backward (`Shift+Tab`), skipping disabled entries.
    pub fn move_focus(&mut self, reverse: bool) -> Option<ControlId> {
        let enabled: Vec<ControlId> = self
            .order
            .iter()
            .filter(|e| e.enabled)
            .map(|e| e.id)
            .collect();
        if enabled.is_empty() {
            self.focused = None;
            return None;
        }
        let next = match self
            .focused
            .and_then(|c| enabled.iter().position(|&id| id == c))
        {
            None => {
                if reverse {
                    enabled[enabled.len() - 1]
                } else {
                    enabled[0]
                }
            }
            Some(idx) => {
                if reverse {
                    enabled[(idx + enabled.len() - 1) % enabled.len()]
                } else {
                    enabled[(idx + 1) % enabled.len()]
                }
            }
        };
        self.focused = Some(next);
        self.keyboard_focus_visible = true;
        Some(next)
    }

    pub fn set_pointer_focus(&mut self, id: Option<ControlId>) {
        self.focused = id;
        self.keyboard_focus_visible = false;
    }

    pub fn set_capture(&mut self, id: Option<ControlId>) {
        self.captured = id;
    }

    pub fn captured(&self) -> Option<ControlId> {
        self.captured
    }

    pub fn clear(&mut self) {
        self.focused = None;
        self.keyboard_focus_visible = false;
        self.captured = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_traversal_skips_disabled_and_wraps() {
        let mut fm = FocusManager::default();
        fm.set_order(vec![
            FocusEntry {
                id: ControlId(1),
                enabled: true,
            },
            FocusEntry {
                id: ControlId(2),
                enabled: false,
            },
            FocusEntry {
                id: ControlId(3),
                enabled: true,
            },
        ]);
        assert_eq!(fm.move_focus(false), Some(ControlId(1)));
        assert!(fm.is_focus_ring_visible(ControlId(1)));
        assert_eq!(fm.move_focus(false), Some(ControlId(3)));
        assert_eq!(fm.move_focus(false), Some(ControlId(1)));
        assert_eq!(fm.move_focus(true), Some(ControlId(3)));
        fm.set_pointer_focus(Some(ControlId(1)));
        assert!(!fm.is_focus_ring_visible(ControlId(1)));
    }
}
