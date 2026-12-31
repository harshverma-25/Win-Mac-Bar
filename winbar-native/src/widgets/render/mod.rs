//! Exact WinBar V2 Direct2D Bento popup renderers for the remaining nine widgets.
//!
//! Dimensions and layouts match `docs/v3/screenshots/v2/popup_*.png`:
//! - `clock` (Calendar): `340×496` DIP, Monday-first (`Mo..Su`), live digital + analog dial, day progress, animated month slide & date selection.
//! - `sys_stats`: `356×476` DIP, CPU cubic-spline sparkline + Memory bar/trend + GPU ring (if present) + Disk I/O throughput + multi-drive Storage card.
//! - `user`: `250×302` DIP, profile card + Settings + Lock / Sleep / Restart / red Shut Down.
//! - `active_app`: `246×271` DIP, focused app header + Minimize / Max-Restore / Always on Top / red Close.
//! - `screenshot`: `246×173` DIP, Capture card with blue Region Snip + Snipping Tool + Screen Recorder.
//! - `clipboard`: `326×183` DIP, dark-mode memory-only history + Clear + search bar + rows.
//! - `timer`: `254×213` DIP, Timer/Pomodoro card + blue Start/Resume + Reset + 2×2 presets.
//! - `notes`: `336×257` DIP, Quick Notes + Saved + rounded dark scratchpad card.
//! - `weather`: `278×164` DIP, blue circular cloud badge + big temp + Refresh Forecast.

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, ID2D1DeviceContext, ID2D1Factory1};
use windows_numerics::Vector2;

use crate::error::Result;
use crate::render::glass::Rgba;
use crate::render::text::{TextRenderer, TextStyle};
use crate::services::stats::DriveInfo;
use crate::theme::icons::draw_catalog_icon;
use crate::theme::tokens::SemanticTokens;
use crate::theme::{DEFAULT_FONT_FAMILY, FONT_BODY, FONT_CAPTION, FONT_SUBHEAD};
use crate::ui::Rect;
use crate::ui::controls::{as_brush, fill_rr, make_brush, stroke_rr};
use crate::widgets::active_app::ActiveAppState;
use crate::widgets::clipboard::{ClipboardFilter, ClipboardHistory, ClipboardUiState};
use crate::widgets::clock::{
    SimpleDate, build_calendar_grid_mon0, day_of_week_sun0, day_of_year, days_between,
    iso_week_number, month_name, month_short, weekday_full, weekday_short,
};
use crate::widgets::clock_anim::ClockAnimState;
use crate::widgets::notes::NotesState;
use crate::widgets::screenshot::ScreenshotUiState;
use crate::widgets::shelf::ShelfState;
use crate::widgets::sys_stats::SysStatsState;
use crate::widgets::sys_stats_anim::SysStatsAnimState;
use crate::widgets::timer::{TIMER_PRESETS_SEC, TimerPhase, TimerState, monotonic_now_ms};
use crate::widgets::timer_anim::TimerAnimState;
use crate::widgets::user::UserState;
use crate::widgets::weather::{
    WeatherCache, WeatherUiState, WeatherUnit, format_age_label, format_temp_short,
    is_weather_stale, range_bar_span,
};

/// Transient UI state passed to the Date & Time calendar popup renderer.
#[derive(Debug, Clone)]
pub struct ClockUiState {
    pub selected_date: Option<SimpleDate>,
    pub hovered_action: Option<WidgetAction>,
    pub hovered_cell: Option<usize>,
    pub utc_offset: String,
    pub anim: ClockAnimState,
}

impl Default for ClockUiState {
    fn default() -> Self {
        Self {
            selected_date: None,
            hovered_action: None,
            hovered_cell: None,
            utc_offset: "UTC+00:00".to_owned(),
            anim: ClockAnimState::default(),
        }
    }
}

/// Transient UI state passed to the System Monitor popup renderer.
#[derive(Debug, Clone, Default)]
pub struct SysStatsUiState {
    pub hovered_action: Option<WidgetAction>,
    pub anim: SysStatsAnimState,
}

/// Transient UI state passed to the Pomodoro Timer popup renderer.
#[derive(Debug, Clone, Default)]
pub struct TimerUiState {
    pub hovered_action: Option<WidgetAction>,
    pub anim: TimerAnimState,
}

/// Combined state rendered by unified WinBar V3 for the 9 remaining widget popups.
pub struct WidgetPreviewBundle {
    pub widget_id: String,
    pub user: UserState,
    pub active_app: ActiveAppState,
    pub sys_stats: SysStatsState,
    pub sys_stats_ui: SysStatsUiState,
    pub drives: Vec<DriveInfo>,
    pub today: SimpleDate,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub clock_24h: bool,
    pub cal_view: Option<(i32, u32)>,
    pub clock_ui: ClockUiState,
    pub clipboard: ClipboardHistory,
    pub clipboard_ui: ClipboardUiState,
    pub screenshot: ScreenshotUiState,
    pub timer: TimerState,
    pub timer_ui: TimerUiState,
    pub notes: NotesState,
    pub shelf: ShelfState,
    pub notes_hovered: Option<WidgetAction>,
    pub notes_copied_toast: bool,
    pub tools_hovered: Option<&'static str>,
    pub weather: Option<WeatherCache>,
    pub weather_unit: WeatherUnit,
    pub weather_ui: WeatherUiState,
    pub todos: crate::widgets::todos::TodosState,
    pub home: crate::widgets::user::HomePanelState,
    pub home_hovered: Option<WidgetAction>,
}

/// Interactive button hit actions returned by the 9 widget popups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetAction {
    OpenSettings,
    OpenDateTimeSettings,
    CopyTodayIso,
    CalendarPrevMonth,
    CalendarToday,
    CalendarNextMonth,
    CalendarSelectDay(SimpleDate),
    OpenTaskManager,
    ToggleDiskMode,
    AppMinimize,
    AppToggleMaximize,
    AppToggleTopmost,
    AppClose,
    CaptureRegion,
    CaptureFullscreen,
    CaptureTool,
    CaptureRecord,
    CaptureOpenFolder,
    CaptureOpenRecent(usize),
    CaptureDeleteRecent(usize),
    ClipboardClear,
    ClipboardToggleCapture,
    ClipboardCopyIndex(usize),
    ClipboardCopyId(u64),
    ClipboardTab(ClipboardFilter),
    ClipboardPin(u64),
    ClipboardDelete(u64),
    ClipboardOpenLink(u64),
    ClipboardFocusSearch,
    ClipboardClearSearch,
    TimerToggle,
    TimerReset,
    TimerPreset(usize),
    TimerPhase(TimerPhase),
    TimerAdjust(i64),
    WeatherToggleUnit,
    WeatherRefresh,
    WeatherToggleSearch,
    WeatherSelectCity(usize),
    WeatherUseAutoLocation,
    NoteNew,
    NoteSelect(u64),
    NoteDelete(u64),
    NoteCopy,
    ShelfAddFile,
    ShelfOpen(u64),
    ShelfRemove(u64),
    ShelfClear,
    UserLock,
    UserSleep,
    UserRestart,
    UserShutdown,
    UserInstallUpdate,
    UserCheckUpdate,
    HomeTab(crate::widgets::user::HomeTab),
    HomeStartFocus,
    HomeStartTimer(u64),
    HomeTimerBumpMin,
    HomeCopyClip(u64),
    HomePreviewClip(u64),
    HomeClosePreview,
    HomeDragClip(u64),
    HomePinClip(u64),
    HomeOpenClip(u64),
    HomeDeleteClip(u64),
    HomeOpenAllClipboard,
    HomeClearStash,
    HomeTodoToggle(u64),
    HomeTodoDelete(u64),
    HomeFocusTodoInput,
    HomeAddTodoSubmit,
    HomeClearDoneTodos,
    OpenTool(&'static str),
}

#[derive(Debug, Clone, Copy)]
pub struct WidgetHit {
    pub rect: Rect,
    pub action: WidgetAction,
}

/// Renders one of the 9 widget popups and returns interactive hit targets.
#[allow(clippy::too_many_arguments)]
pub fn draw_widget_popup(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    bundle: &mut WidgetPreviewBundle,
    tok: &SemanticTokens,
) -> Result<Vec<WidgetHit>> {
    let mut hits = Vec::new();
    match bundle.widget_id.as_str() {
        "user" => draw_home_panel(dc, factory, text, lw, lh, bundle, tok, &mut hits)?,
        "tools" => draw_tools_hub(dc, factory, text, lw, lh, bundle, tok, &mut hits)?,
        "active_app" => draw_active_app(
            dc,
            factory,
            text,
            lw,
            lh,
            &bundle.active_app,
            tok,
            &mut hits,
        )?,
        "sys_stats" => draw_sys_stats(
            dc,
            factory,
            text,
            lw,
            lh,
            &bundle.sys_stats,
            &bundle.sys_stats_ui,
            &bundle.drives,
            tok,
            &mut hits,
        )?,
        "clock" => draw_calendar(
            dc,
            factory,
            text,
            lw,
            lh,
            bundle.today,
            bundle.hour,
            bundle.minute,
            bundle.second,
            bundle.clock_24h,
            bundle.cal_view,
            &bundle.clock_ui,
            tok,
            &mut hits,
        )?,
        "screenshot" => draw_screenshot(
            dc,
            factory,
            text,
            lw,
            lh,
            &bundle.screenshot,
            tok,
            &mut hits,
        )?,
        "clipboard" => draw_clipboard(
            dc,
            factory,
            text,
            lw,
            lh,
            &bundle.clipboard,
            &bundle.clipboard_ui,
            tok,
            &mut hits,
        )?,
        "timer" => draw_timer(
            dc,
            factory,
            text,
            lw,
            lh,
            &mut bundle.timer,
            &bundle.timer_ui,
            tok,
            &mut hits,
        )?,
        "notes" => draw_notes(
            dc,
            factory,
            text,
            lw,
            lh,
            &bundle.notes,
            &bundle.shelf,
            bundle.notes_hovered,
            bundle.notes_copied_toast,
            tok,
            &mut hits,
        )?,
        "weather" => draw_weather(
            dc,
            factory,
            text,
            lw,
            lh,
            bundle.weather.as_ref(),
            bundle.weather_unit,
            &bundle.weather_ui,
            tok,
            &mut hits,
        )?,
        _ => {}
    }
    Ok(hits)
}

#[allow(clippy::too_many_arguments)]
pub fn draw_widget_preview(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    bundle: &mut WidgetPreviewBundle,
    tok: &SemanticTokens,
) -> Result<()> {
    let _ = draw_widget_popup(dc, factory, text, lw, lh, bundle, tok)?;
    Ok(())
}

fn draw_bento_card(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    radius: f32,
    elevated: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let bg = if tok.is_dark {
        if elevated {
            Rgba::new(255, 255, 255, 12)
        } else {
            Rgba::new(255, 255, 255, 6)
        }
    } else if elevated {
        Rgba::new(255, 255, 255, 126)
    } else {
        Rgba::new(255, 255, 255, 92)
    };
    let bd = if elevated {
        tok.border_strong
    } else {
        tok.border_subtle
    };
    let bg_b = make_brush(dc, bg)?;
    let bd_b = make_brush(dc, bd)?;
    fill_rr(dc, rect, radius, &bg_b);
    stroke_rr(dc, rect, radius, &bd_b, 1.0);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_menu_row(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    rect: Rect,
    icon_key: &str,
    label: &str,
    danger: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let col = if danger {
        Rgba::new(0xFF, 0x45, 0x3A, 255)
    } else {
        tok.fg
    };
    let ink = as_brush(&make_brush(dc, col)?)?;
    draw_catalog_icon(
        dc,
        factory,
        icon_key,
        rect.x + 12.0,
        rect.y + (rect.h - 14.0) * 0.5,
        14.0,
        &ink,
    );
    text.draw_text(
        dc,
        label,
        D2D_RECT_F {
            left: rect.x + 36.0,
            top: rect.y,
            right: rect.right() - 10.0,
            bottom: rect.bottom(),
        },
        &ink,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY + 0.5,
            semibold: false,
            centered: false,
        },
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_grid_is_monday_first_with_42_cells() {
        let today = SimpleDate {
            year: 2026,
            month: 12,
            day: 28,
        };
        let grid = build_calendar_grid_mon0(2026, 12, today);
        assert_eq!(grid.len(), 42);
        // Dec 1, 2026 is a Tuesday, so Monday slot 0 must be Nov 30.
        assert_eq!(grid[0].date.month, 11);
        assert_eq!(grid[0].date.day, 30);
        assert!(
            grid.iter()
                .any(|c| c.in_current_month && c.is_today && c.date.day == 28)
        );
    }
}
pub mod bar_icons;
mod calendar;
pub mod clipboard_icons;
pub mod notif_icons;
mod system;
pub mod timer_icons;
pub mod utility;
pub mod weather_icons;

use calendar::draw_calendar;
use system::{draw_active_app, draw_home_panel, draw_sys_stats};
use utility::{draw_clipboard, draw_notes, draw_screenshot, draw_timer, draw_weather};
mod active_app_popup;
mod clipboard_popup;
mod notes_shelf_popup;
mod screenshot_popup;
mod sys_stats_popup;
mod timer_popup;
mod tools_popup;
pub mod user_popup;
mod weather_icons_scenic;
mod weather_popup;
use tools_popup::draw_tools_hub;
