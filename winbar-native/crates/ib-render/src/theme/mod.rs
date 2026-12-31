//! Centralized WinBar 3.0 design tokens, 7 theme presets, and SVG icon catalog.
#![allow(dead_code)]

pub mod icons;
pub mod icons_catalog;
pub mod tokens;

// Verified geometry & typography scale matching winbar/theme.py verbatim.
pub const RADIUS_SHELL: f32 = 16.0;
pub const RADIUS_BAR: f32 = 8.0;
pub const RADIUS_POPUP: f32 = RADIUS_SHELL;
pub const RADIUS_CARD: f32 = 8.0;
pub const RADIUS_TILE: f32 = 8.0;
pub const RADIUS_CONTROL: f32 = 6.0;
pub const RADIUS_BUTTON: f32 = RADIUS_CONTROL;
pub const RADIUS_PILL: f32 = 6.0;
pub const POPUP_PADDING: f32 = 12.0;
pub const POPUP_GAP: f32 = 8.0;
pub const ROW_HEIGHT: f32 = 36.0;
pub const ICON_SIZE_LIST: f32 = 16.0;
pub const ICON_SIZE_BAR: f32 = 14.0;
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;
pub const SPACE_LG: f32 = 16.0;
pub const FONT_CAPTION: f32 = 11.0;
pub const FONT_SMALL: f32 = 11.0;
pub const FONT_BODY: f32 = 12.0;
pub const FONT_SUBHEAD: f32 = 13.0;
pub const FONT_TITLE: f32 = 14.0;
pub const FONT_HEADING: f32 = 18.0;
pub const DEFAULT_FONT_FAMILY: &str = "Segoe UI Variable Text";

// Exact V2 popup & shell dimensions (winbar/popups/*.py, winbar/ui/*.py, winbar/settings_window.py).
pub const DEFAULT_BAR_HEIGHT: f32 = 28.0;
pub const CC_POPUP_WIDTH: f32 = 360.0;
pub const MEDIA_POPUP_WIDTH: f32 = 360.0;
pub const SPOTLIGHT_POPUP_WIDTH: f32 = 680.0;
pub const SPOTLIGHT_LIST_WIDTH: f32 = 286.0;
pub const SPOTLIGHT_PREVIEW_WIDTH: f32 = 346.0;
pub const CALENDAR_POPUP_WIDTH: f32 = 320.0;
pub const SYS_STATS_POPUP_WIDTH: f32 = 340.0;
pub const USER_POPUP_WIDTH: f32 = 250.0;
pub const ACTIVE_APP_POPUP_WIDTH: f32 = 246.0;
pub const SCREENSHOT_POPUP_WIDTH: f32 = 246.0;
pub const CLIPBOARD_POPUP_WIDTH: f32 = 326.0;
pub const TIMER_POPUP_WIDTH: f32 = 254.0;
pub const NOTES_POPUP_WIDTH: f32 = 336.0;
pub const WEATHER_POPUP_WIDTH: f32 = 278.0;
pub const SETTINGS_WIDTH: f32 = 980.0;
pub const SETTINGS_HEIGHT: f32 = 700.0;
pub const SETTINGS_MIN_WIDTH: f32 = 780.0;
pub const SETTINGS_MIN_HEIGHT: f32 = 520.0;
pub const SETTINGS_SIDEBAR_WIDTH: f32 = 224.0;
