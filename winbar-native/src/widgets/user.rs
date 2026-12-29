//! `user` widget: account identity, initials fallback, Settings route, and explicit power actions.

use crate::services::system_actions::PowerAction;

/// Explicit user-confirmed actions in the User Profile popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserPopupAction {
    OpenSettings,
    CheckUpdates,
    Power(PowerAction),
}

/// Account metadata displayed by the `user` widget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserState {
    pub display_name: String,
    pub initials: String,
    pub has_update: bool,
}

impl UserState {
    pub fn from_env() -> Self {
        let raw = std::env::var("USERNAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "User".to_owned());
        Self::with_name(raw, false)
    }

    pub fn with_name(display_name: String, has_update: bool) -> Self {
        let initials: String = display_name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        Self {
            initials: if initials.is_empty() {
                "U".to_owned()
            } else {
                initials
            },
            display_name,
            has_update,
        }
    }
}

/// Returns whether an action requires explicit confirmation before execution (never automated).
pub fn requires_confirmation(action: UserPopupAction) -> bool {
    matches!(
        action,
        UserPopupAction::Power(PowerAction::Restart | PowerAction::Shutdown | PowerAction::SignOut)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_initials_and_flags_dangerous_power_actions() {
        let u = UserState::with_name("Harsh Patel".to_owned(), true);
        assert_eq!(u.initials, "HP");
        assert!(requires_confirmation(UserPopupAction::Power(
            PowerAction::Shutdown
        )));
        assert!(!requires_confirmation(UserPopupAction::OpenSettings));
    }
}
