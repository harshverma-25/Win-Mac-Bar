//! WinBar 3.0 widget registry (12 active widgets) and layout resolution.
#![allow(dead_code)]

pub mod geometry;
pub mod v2_bar;

use crate::config::schema::LayoutConfig;

/// Static metadata for one registered menu bar widget.
pub struct WidgetMeta {
    pub id: &'static str,
    pub label: &'static str,
    pub desc: &'static str,
    pub icon_key: &'static str,
    pub default_zone: &'static str,
    /// Higher priority stays visible first when the screen is very narrow.
    pub priority: u8,
}

/// Exact 12 active widgets matching `WIDGET_CATALOG` in `winbar/config.py`.
pub const WIDGET_REGISTRY: &[WidgetMeta] = &[
    WidgetMeta {
        id: "user",
        label: "User Profile",
        desc: "Windows account avatar with Lock & Power menu",
        icon_key: "user",
        default_zone: "left",
        priority: 60,
    },
    WidgetMeta {
        id: "active_app",
        label: "Active App",
        desc: "Focused app name with window actions menu",
        icon_key: "app_window",
        default_zone: "left",
        priority: 90,
    },
    WidgetMeta {
        id: "media",
        label: "Now Playing",
        desc: "Play/pause icon & media controls popover",
        icon_key: "media_play",
        default_zone: "left",
        priority: 50,
    },
    WidgetMeta {
        id: "sys_stats",
        label: "System Stats",
        desc: "Live CPU & RAM rings + detailed stats popover",
        icon_key: "activity",
        default_zone: "right",
        priority: 40,
    },
    WidgetMeta {
        id: "screenshot",
        label: "Screenshot",
        desc: "Region snip, gallery & Snipping Tool",
        icon_key: "camera",
        default_zone: "disabled",
        priority: 20,
    },
    WidgetMeta {
        id: "clipboard",
        label: "Clipboard",
        desc: "30-item DPAPI-encrypted history, pins & images",
        icon_key: "clipboard",
        default_zone: "disabled",
        priority: 25,
    },
    WidgetMeta {
        id: "timer",
        label: "Timer / Pomodoro",
        desc: "Countdown timer & 25m Pomodoro presets",
        icon_key: "timer",
        default_zone: "disabled",
        priority: 30,
    },
    WidgetMeta {
        id: "notes",
        label: "Quick Notes",
        desc: "Multi-note scratchpad & file drop shelf",
        icon_key: "notes",
        default_zone: "disabled",
        priority: 15,
    },
    WidgetMeta {
        id: "weather",
        label: "Weather",
        desc: "Live temperature & conditions (cached locally)",
        icon_key: "cloud",
        default_zone: "disabled",
        priority: 35,
    },
    WidgetMeta {
        id: "search",
        label: "Spotlight Search",
        desc: "Apps, math & commands (Alt+Space)",
        icon_key: "search",
        default_zone: "right",
        priority: 80,
    },
    WidgetMeta {
        id: "notifications",
        label: "Notifications",
        desc: "Bell icon, toast banner & DND center",
        icon_key: "bell",
        default_zone: "right",
        priority: 85,
    },
    WidgetMeta {
        id: "control_center",
        label: "Control Center",
        desc: "Wi-Fi, Bluetooth, Battery, Display & Sound",
        icon_key: "control_center",
        default_zone: "right",
        priority: 95,
    },
    WidgetMeta {
        id: "clock",
        label: "Date & Time",
        desc: "Clock & interactive monthly calendar",
        icon_key: "clock",
        default_zone: "right",
        priority: 100,
    },
];

pub fn find_widget(id: &str) -> Option<&'static WidgetMeta> {
    WIDGET_REGISTRY.iter().find(|w| w.id == id)
}

/// Resolved visual groups for rendering (`clock` auto-centers when `layout.center` is empty).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBarGroups {
    pub left: Vec<&'static str>,
    pub center: Option<&'static str>,
    pub center_items: Vec<&'static str>,
    pub right: Vec<&'static str>,
}

/// The 4 utility widgets collapsed into the sleek `⊞ Tools` capsule on the top bar.
pub const TOOLS_GROUP_IDS: [&str; 4] = ["screenshot", "clipboard", "timer", "notes"];

pub fn is_tools_member(wid: &str) -> bool {
    TOOLS_GROUP_IDS.contains(&wid)
}

/// Splits `LayoutConfig` into render groups, collapsing any visible utility widgets
/// (`screenshot`, `clipboard`, `timer`, `notes`) into a single `tools` capsule.
/// When `layout.center` is empty, `clock` is automatically promoted to dead center.
/// When the user drags widgets directly on the bar into `layout.center`, every section
/// renders its exact ordered list.
pub fn resolve_bar_groups(layout: &LayoutConfig) -> ResolvedBarGroups {
    let mut left = Vec::new();
    let mut center_items = Vec::new();
    let mut right = Vec::new();
    let mut center = None;
    let mut tools_placed = false;
    let custom_center = !layout.center.is_empty();

    let push_item = |target: &mut Vec<&'static str>, tools_placed: &mut bool, id: &'static str| {
        if is_tools_member(id) {
            if !*tools_placed {
                target.push("tools");
                *tools_placed = true;
            }
        } else {
            target.push(id);
        }
    };

    for wid in &layout.left {
        if let Some(meta) = find_widget(wid) {
            if meta.id == "clock" && !custom_center {
                center = Some("clock");
                center_items.push("clock");
            } else {
                push_item(&mut left, &mut tools_placed, meta.id);
            }
        }
    }
    for wid in &layout.center {
        if let Some(meta) = find_widget(wid) {
            if meta.id == "clock" {
                center = Some("clock");
            }
            push_item(&mut center_items, &mut tools_placed, meta.id);
        }
    }
    for wid in &layout.right {
        if let Some(meta) = find_widget(wid) {
            if meta.id == "clock" && !custom_center {
                center = Some("clock");
                center_items.push("clock");
            } else {
                push_item(&mut right, &mut tools_placed, meta.id);
            }
        }
    }
    ResolvedBarGroups {
        left,
        center,
        center_items,
        right,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_is_always_centered_regardless_of_stored_side() {
        assert_eq!(WIDGET_REGISTRY.len(), 13);
        let l = LayoutConfig {
            left: vec!["clock".into(), "active_app".into()],
            center: Vec::new(),
            right: vec!["control_center".into()],
            disabled: Vec::new(),
        };
        let g = resolve_bar_groups(&l);
        assert_eq!(g.center, Some("clock"));
        assert_eq!(g.center_items, vec!["clock"]);
        assert_eq!(g.left, vec!["active_app"]);
        assert_eq!(g.right, vec!["control_center"]);

        let off = LayoutConfig {
            left: vec!["active_app".into()],
            center: Vec::new(),
            right: vec!["control_center".into()],
            disabled: vec!["clock".into()],
        };
        assert_eq!(resolve_bar_groups(&off).center, None);
        assert!(resolve_bar_groups(&off).center_items.is_empty());
    }

    #[test]
    fn custom_center_zone_preserves_arbitrary_widget_order() {
        let l = LayoutConfig {
            left: vec!["user".into(), "active_app".into()],
            center: vec!["media".into(), "clock".into()],
            right: vec!["control_center".into()],
            disabled: Vec::new(),
        };
        let g = resolve_bar_groups(&l);
        assert_eq!(g.left, vec!["user", "active_app"]);
        assert_eq!(g.center_items, vec!["media", "clock"]);
        assert_eq!(g.right, vec!["control_center"]);
    }
}
