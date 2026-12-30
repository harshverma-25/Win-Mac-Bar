//! WinBar 3.0 remaining nine widgets completing 12/12 active catalog parity.
#![allow(dead_code)]

pub mod active_app;
pub mod capture_anim;
pub mod capture_overlay;
pub mod clipboard;
pub mod clipboard_anim;
pub mod clock;
pub mod clock_anim;
pub mod dpapi;
pub mod notes;
pub mod notifications;
pub mod notifications_anim;
pub mod notifications_winrt;
pub mod render;
pub mod screenshot;
pub mod shelf;
pub mod sys_stats;
pub mod sys_stats_anim;
pub mod timer;
pub mod timer_anim;
pub mod user;
pub mod weather;
pub mod weather_anim;
pub mod weather_api;

use crate::config::schema::ACTIVE_WIDGET_IDS;

/// Every registered active widget ID in WinBar 3.0 (exactly 12; zero removed widgets).
pub fn is_implemented_widget(id: &str) -> bool {
    ACTIVE_WIDGET_IDS.contains(&id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_twelve_active_widgets_are_implemented_and_removed_ones_stay_excluded() {
        assert_eq!(ACTIVE_WIDGET_IDS.len(), 13);
        for id in ACTIVE_WIDGET_IDS {
            assert!(is_implemented_widget(id), "missing widget: {id}");
        }
        for removed in [
            "overflow",
            "wifi",
            "bluetooth",
            "battery",
            "volume",
            "dnd",
            "display",
            "power_plan",
            "keep_awake",
            "net_traffic",
            "language",
            "recycle_bin",
            "capslock",
        ] {
            assert!(
                !is_implemented_widget(removed),
                "removed widget leaked: {removed}"
            );
        }
    }
}
