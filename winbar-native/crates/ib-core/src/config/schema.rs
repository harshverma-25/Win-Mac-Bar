//! Typed WinBar 3.0 configuration schema preserving 100% of v2.0.3's 49 keys.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Current native configuration schema version.
pub const SCHEMA_VERSION: u32 = 1;

/// Exact 12 active widget IDs (notifications widget removed).
pub const ACTIVE_WIDGET_IDS: &[&str] = &[
    "active_app",
    "user",
    "media",
    "sys_stats",
    "screenshot",
    "clipboard",
    "timer",
    "notes",
    "weather",
    "search",
    "control_center",
    "clock",
];

/// Validated `bar_style` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BarStyle {
    #[default]
    Docked,
    Floating,
    Islands,
}

/// Validated `theme_mode` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConfigThemeMode {
    #[default]
    Auto,
    Dark,
    Light,
}

/// Validated `glass_background` mode (`Live` blurs behind; `Wallpaper` uses cached wallpaper tint; `Solid` opaque).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GlassBackground {
    #[default]
    Live,
    Wallpaper,
    Solid,
}

/// Validated `corner_style` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CornerStyle {
    Sharp,
    Soft,
    #[default]
    Rounded,
}

/// Validated `motion_mode` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MotionPref {
    #[default]
    Expressive,
    Crisp,
    Reduced,
}

/// Validated `preview_wallpaper` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PreviewWallpaper {
    Aurora,
    Midnight,
    Sunset,
    Ocean,
    #[default]
    Daylight,
}

/// Validated `media_bar_style` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MediaBarStyle {
    DynamicIcon,
    Controls,
    Compact,
    #[default]
    Full,
}

/// Validated `media_wheel_action` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MediaWheelAction {
    #[default]
    Volume,
    Skip,
}

/// Validated `media_repeat` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MediaRepeat {
    #[default]
    Off,
    All,
    One,
}

/// Validated `weather_unit` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WeatherUnit {
    #[default]
    C,
    F,
}

/// Validated `spotlight_hotkey` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SpotlightHotkey {
    #[default]
    AltSpace,
    CtrlSpace,
}

/// Three-zone widget layout (legacy `overflow`/`hidden` migrate to `disabled`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutConfig {
    pub left: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub center: Vec<String>,
    pub right: Vec<String>,
    pub disabled: Vec<String>,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            left: vec!["user".into(), "active_app".into(), "media".into()],
            center: Vec::new(),
            right: vec![
                "sys_stats".into(),
                "search".into(),
                "control_center".into(),
                "clock".into(),
            ],
            disabled: vec![
                "screenshot".into(),
                "clipboard".into(),
                "timer".into(),
                "notes".into(),
                "weather".into(),
            ],
        }
    }
}

/// Named layout preset preserving exact v2.0.3 definitions.
pub struct LayoutPreset {
    pub name: &'static str,
    pub desc: &'static str,
    pub left: &'static [&'static str],
    pub right: &'static [&'static str],
    pub disabled: &'static [&'static str],
}

pub const LAYOUT_PRESETS: &[LayoutPreset] = &[
    LayoutPreset {
        name: "Win11 Tray",
        desc: "Balanced tray & status",
        left: &["user", "active_app", "media"],
        right: &["sys_stats", "search", "control_center", "clock"],
        disabled: &["timer", "notes", "clipboard", "screenshot", "weather"],
    },
    LayoutPreset {
        name: "Compact",
        desc: "Essential status icons",
        left: &["active_app"],
        right: &["control_center", "clock"],
        disabled: &[
            "user",
            "media",
            "sys_stats",
            "search",
            "screenshot",
            "clipboard",
            "timer",
            "notes",
            "weather",
        ],
    },
    LayoutPreset {
        name: "Minimal",
        desc: "Clean & distraction-free",
        left: &["active_app"],
        right: &["clock"],
        disabled: &[
            "control_center",
            "search",
            "screenshot",
            "clipboard",
            "timer",
            "notes",
            "weather",
            "user",
            "media",
            "sys_stats",
        ],
    },
    LayoutPreset {
        name: "Work",
        desc: "Focus & system stats",
        left: &["active_app", "user"],
        right: &["sys_stats", "search", "control_center", "clock"],
        disabled: &[
            "screenshot",
            "clipboard",
            "timer",
            "notes",
            "weather",
            "media",
        ],
    },
    LayoutPreset {
        name: "Media",
        desc: "Now Playing front & center",
        left: &["active_app", "media"],
        right: &["search", "control_center", "clock"],
        disabled: &[
            "user",
            "sys_stats",
            "screenshot",
            "clipboard",
            "timer",
            "notes",
            "weather",
        ],
    },
];

/// Complete typed WinBar 3.0 configuration (49 v2 keys + `schema_version` + unknown preservation).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WinBarConfig {
    pub schema_version: u32,
    pub preset: String,
    pub bar_style: BarStyle,
    pub theme_mode: ConfigThemeMode,
    pub corner_style: CornerStyle,
    pub corner_radius: i32,
    pub glass_background: GlassBackground,
    pub glass_tint: i32,
    pub blur_strength: i32,
    pub bar_height: i32,
    pub item_spacing: i32,
    pub bar_opacity: f64,
    pub accent_color: String,
    pub adaptive_contrast: bool,
    pub reactive_media_tint: bool,
    pub show_visualizer: bool,
    pub media_bar_style: MediaBarStyle,
    pub media_show_art: bool,
    pub media_scroll_title: bool,
    pub media_wheel_action: MediaWheelAction,
    pub media_volume: i32,
    pub media_shuffle: bool,
    pub media_repeat: MediaRepeat,
    pub music_folders: Vec<String>,
    pub clipboard_capture: bool,
    pub taskbar_restore_on_exit: bool,
    pub spotlight_hotkey: SpotlightHotkey,
    pub spotlight_files: bool,
    pub spotlight_conversions: bool,
    pub spotlight_clipboard: bool,
    pub spotlight_recents: bool,
    pub taskbar_hide_tray: bool,
    pub taskbar_hide_clock: bool,
    pub taskbar_pill_mode: bool,
    pub taskbar_autofit_pill: bool,
    pub taskbar_pill_radius: i32,
    pub taskbar_pill_padding: i32,
    pub taskbar_hide_task_view: bool,
    pub taskbar_hide_widgets: bool,
    pub taskbar_search_mode: u8,
    pub taskbar_alignment: u8,
    pub taskbar_size: u8,
    pub taskbar_combine: u8,
    pub taskbar_auto_hide: bool,
    pub popup_blur: bool,
    pub motion_mode: MotionPref,
    pub preview_wallpaper: PreviewWallpaper,
    pub font_family: String,
    pub font_size: f64,
    pub show_battery_percent: bool,
    pub weather_unit: WeatherUnit,
    pub clock_24h: bool,
    pub clock_show_weekday: bool,
    pub clock_show_date: bool,
    pub clock_show_seconds: bool,
    pub auto_hide_fullscreen: bool,
    pub reserve_screen_space: bool,
    pub auto_check_updates: bool,
    pub display_target: String,
    /// Optional custom greeting name shown on the Profile bar pill & Home Panel (empty = Windows account name).
    pub user_display_name: String,
    pub layout: LayoutConfig,
    /// Unknown/extra JSON fields preserved verbatim across load/save round-trips.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for WinBarConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            preset: "adaptive_glass".into(),
            bar_style: BarStyle::Docked,
            theme_mode: ConfigThemeMode::Auto,
            corner_style: CornerStyle::Rounded,
            corner_radius: 10,
            glass_background: GlassBackground::Live,
            glass_tint: 55,
            blur_strength: 100,
            bar_height: 28,
            item_spacing: 2,
            bar_opacity: 0.48,
            accent_color: "system".into(),
            adaptive_contrast: true,
            reactive_media_tint: false,
            show_visualizer: true,
            media_bar_style: MediaBarStyle::Full,
            media_show_art: true,
            media_scroll_title: true,
            media_wheel_action: MediaWheelAction::Volume,
            media_volume: 85,
            media_shuffle: false,
            media_repeat: MediaRepeat::Off,
            music_folders: Vec::new(),
            clipboard_capture: true,
            taskbar_restore_on_exit: false,
            spotlight_hotkey: SpotlightHotkey::AltSpace,
            spotlight_files: true,
            spotlight_conversions: true,
            spotlight_clipboard: true,
            spotlight_recents: true,
            taskbar_hide_tray: false,
            taskbar_hide_clock: true,
            taskbar_pill_mode: false,
            taskbar_autofit_pill: true,
            taskbar_pill_radius: 11,
            taskbar_pill_padding: 10,
            taskbar_hide_task_view: false,
            taskbar_hide_widgets: false,
            taskbar_search_mode: 3,
            taskbar_alignment: 1,
            taskbar_size: 1,
            taskbar_combine: 0,
            taskbar_auto_hide: false,
            popup_blur: true,
            motion_mode: MotionPref::Expressive,
            preview_wallpaper: PreviewWallpaper::Daylight,
            font_family: "Segoe UI Variable Text".into(),
            font_size: 12.5,
            show_battery_percent: true,
            weather_unit: WeatherUnit::C,
            clock_24h: false,
            clock_show_weekday: true,
            clock_show_date: true,
            clock_show_seconds: false,
            auto_hide_fullscreen: true,
            reserve_screen_space: true,
            auto_check_updates: true,
            display_target: "primary".into(),
            user_display_name: String::new(),
            layout: LayoutConfig::default(),
            extra: BTreeMap::new(),
        }
    }
}
