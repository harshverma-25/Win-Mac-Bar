//! Utility widget popup renderers facade (split from the former 3,694-line `utility.rs`).

pub(super) use super::clipboard_popup::draw_clipboard;
pub use super::clipboard_popup::{clipboard_max_scroll, clipboard_tab_rect};
pub(super) use super::notes_shelf_popup::draw_notes;
pub(super) use super::screenshot_popup::draw_screenshot;
pub(super) use super::timer_popup::draw_timer;
pub use super::timer_popup::timer_target_color;
pub(super) use super::weather_popup::draw_weather;
