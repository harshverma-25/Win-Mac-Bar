//! UI Automation accessibility model and provider strategy for WinBar 3.0.
//!
//! Strategy:
//! - Text inputs and password/multiline editors use native Win32 `EDIT` child HWNDs,
//!   inheriting full Windows UI Automation, Narrator speech, selection, clipboard, and IME.
//! - Custom-painted Direct2D controls emit typed `AccessibleNode` descriptors mapped to
//!   UIA roles/states (`IRawElementProviderSimple` bridge wired incrementally as popups land
//!   in Phases 5–11 and verified with Narrator in Phase 15).

use crate::ui::ControlId;

/// Semantic UI Automation control roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum A11yRole {
    Button,
    ToggleButton,
    CheckBox,
    Slider,
    Tab,
    TextInput,
    PasswordInput,
    ListItem,
    Group,
    Text,
}

/// Complete accessibility descriptor for any reusable WinBar control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessibleNode {
    pub id: ControlId,
    pub role: A11yRole,
    pub name: String,
    pub value: Option<String>,
    pub enabled: bool,
    pub checked: Option<bool>,
    pub focusable: bool,
}

impl AccessibleNode {
    pub fn button(id: ControlId, name: impl Into<String>, enabled: bool) -> Self {
        Self {
            id,
            role: A11yRole::Button,
            name: name.into(),
            value: None,
            enabled,
            checked: None,
            focusable: enabled,
        }
    }

    pub fn toggle(id: ControlId, name: impl Into<String>, on: bool, enabled: bool) -> Self {
        Self {
            id,
            role: A11yRole::ToggleButton,
            name: name.into(),
            value: Some(if on { "On" } else { "Off" }.to_owned()),
            enabled,
            checked: Some(on),
            focusable: enabled,
        }
    }

    pub fn slider(id: ControlId, name: impl Into<String>, pct: u8, enabled: bool) -> Self {
        Self {
            id,
            role: A11yRole::Slider,
            name: name.into(),
            value: Some(format!("{pct}%")),
            enabled,
            checked: None,
            focusable: enabled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_and_slider_nodes_report_semantic_values() {
        let t = AccessibleNode::toggle(ControlId(1), "Wi-Fi", true, true);
        assert_eq!(t.role, A11yRole::ToggleButton);
        assert_eq!(t.checked, Some(true));
        assert_eq!(t.value.as_deref(), Some("On"));

        let s = AccessibleNode::slider(ControlId(2), "Volume", 65, true);
        assert_eq!(s.role, A11yRole::Slider);
        assert_eq!(s.value.as_deref(), Some("65%"));
    }
}
