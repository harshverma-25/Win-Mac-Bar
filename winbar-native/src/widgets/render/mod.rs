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
    pub notifications: crate::widgets::notifications::NotificationsState,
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
    OpenTool(&'static str),
    NotifToggleDnd,
    NotifDismiss(u32),
    NotifClearAll,
    NotifOpen(u32),
    NotifOpenPrivacySettings,
    NotifOpenBannerSettings,
    NotifRetryAccess,
}

#[derive(Debug, Clone, Copy)]
pub struct WidgetHit {
    pub rect: Rect,
    pub action: WidgetAction,
}

/// Renders the vertical **Tools Hub list** (`300 × 288 DIP`) matching the clean macOS/Raycast
/// aesthetic: rounded-square tinted icon badges, indented hairline dividers, crisp chevrons,
/// live sub-labels, and smooth hover highlight with chevron nudge.
#[allow(clippy::too_many_arguments)]
fn draw_tools_hub(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    bundle: &mut WidgetPreviewBundle,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    use crate::widgets::timer::{TimerPhase, TimerStatus};

    let side = 10.0_f32;
    let hdr_h = 44.0_f32;
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let dim = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let rss = timer_icons::make_round_stroke(factory);

    text.draw_text(
        dc,
        "Tools",
        D2D_RECT_F {
            left: 16.0,
            top: 12.0,
            right: lw - 16.0,
            bottom: 36.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 0.5,
            semibold: true,
            centered: false,
        },
    )?;

    let clip_count = bundle.clipboard.entries().len();
    let clip_sub = if clip_count == 0 {
        "Empty history".to_owned()
    } else if clip_count == 1 {
        "1 saved item".to_owned()
    } else {
        format!("{clip_count} saved items")
    };

    let shot_count = bundle.screenshot.recent.len();
    let shot_sub = if shot_count == 0 {
        "Area & Screen".to_owned()
    } else if shot_count == 1 {
        "1 recent capture".to_owned()
    } else {
        format!("{shot_count} recent captures")
    };

    let has_notes = bundle.notes.has_content();
    let notes_sub = if has_notes {
        bundle
            .notes
            .notes
            .iter()
            .find(|n| !n.body.trim().is_empty())
            .map(|n| n.tab_title())
            .unwrap_or_else(|| "Saved notes".to_owned())
    } else {
        "Empty scratchpad".to_owned()
    };

    let now_ms = monotonic_now_ms();
    let st = bundle.timer.status;
    let timer_col = utility::timer_target_color(st, bundle.timer.phase, tok);
    let timer_sub = match st {
        TimerStatus::Idle => "Ready · 25 min focus".to_owned(),
        TimerStatus::Running => {
            let phase_lbl = match bundle.timer.phase {
                TimerPhase::Focus => "Focus",
                TimerPhase::ShortBreak => "Break",
                TimerPhase::LongBreak => "Long break",
            };
            format!(
                "{} · {}",
                bundle.timer.formatted_remaining(now_ms),
                phase_lbl
            )
        }
        TimerStatus::Paused => format!("{} · Paused", bundle.timer.formatted_remaining(now_ms)),
        TimerStatus::Expired => "Done! Click to reset".to_owned(),
    };

    let rows: [(&'static str, &str, String, Rgba); 4] = [
        (
            "screenshot",
            "Screenshot",
            shot_sub,
            Rgba::new(0x60, 0xA5, 0xFA, 255),
        ),
        (
            "clipboard",
            "Clipboard",
            clip_sub,
            Rgba::new(0x7D, 0xC4, 0xE4, 255),
        ),
        (
            "notes",
            "Notes",
            notes_sub,
            Rgba::new(0xE6, 0xC1, 0x70, 255),
        ),
        ("timer", "Pomodoro", timer_sub, timer_col),
    ];

    let avail_h = (lh - hdr_h - 10.0).max(160.0);
    let row_h = avail_h / 4.0;
    let div_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 18)
        } else {
            Rgba::new(0, 0, 0, 14)
        },
    )?;

    for (idx, (wid, title, sub, accent)) in rows.into_iter().enumerate() {
        let ry = hdr_h + idx as f32 * row_h;
        let row_rect = Rect::new(side - 2.0, ry + 2.0, lw - (side - 2.0) * 2.0, row_h - 4.0);
        let is_hov = bundle.tools_hovered == Some(wid);

        if is_hov {
            let hb = make_brush(
                dc,
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 22)
                } else {
                    Rgba::new(0, 0, 0, 14)
                },
            )?;
            let hr = make_brush(
                dc,
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 26)
                } else {
                    Rgba::new(0, 0, 0, 18)
                },
            )?;
            fill_rr(dc, row_rect, 12.0, &hb);
            stroke_rr(dc, row_rect, 12.0, &hr, 0.75);
        }

        // Indented subtle hairline separator between rows (skip when adjacent row is hovered).
        if idx + 1 < 4 {
            let next_hov = bundle.tools_hovered
                == Some(match idx + 1 {
                    1 => "clipboard",
                    2 => "notes",
                    _ => "timer",
                });
            if !is_hov && !next_hov {
                let dy = ry + row_h;
                unsafe {
                    dc.DrawLine(
                        Vector2 { X: 62.0, Y: dy },
                        Vector2 {
                            X: lw - 18.0,
                            Y: dy,
                        },
                        &div_b,
                        0.85,
                        None,
                    );
                }
            }
        }

        // Soft rounded-square tinted icon badge (`34 × 34 DIP`, `r = 10`).
        let badge_sz = 34.0_f32;
        let bx = 18.0_f32;
        let by = ry + (row_h - badge_sz) * 0.5;
        let badge_rect = Rect::new(bx, by, badge_sz, badge_sz);
        let badge_alpha = if is_hov { 46 } else { 30 };
        let badge_fill = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, badge_alpha))?;
        let badge_rim = make_brush(
            dc,
            Rgba::new(accent.r, accent.g, accent.b, if is_hov { 76 } else { 40 }),
        )?;
        fill_rr(dc, badge_rect, 10.0, &badge_fill);
        stroke_rr(dc, badge_rect, 10.0, &badge_rim, 0.75);

        let ic_x = bx + badge_sz * 0.5;
        let ic_y = by + badge_sz * 0.5;
        match wid {
            "screenshot" => {
                bar_icons::draw_focus_capture_icon(
                    dc,
                    factory,
                    ic_x,
                    ic_y,
                    17.5,
                    accent,
                    if is_hov { 1.0 } else { 0.0 },
                    false,
                    0.0,
                    1.0,
                )?;
            }
            "clipboard" => {
                clipboard_icons::draw_clipboard_bar_icon(
                    dc,
                    factory,
                    ic_x,
                    ic_y,
                    18.0,
                    accent,
                    accent,
                    bundle.clipboard.pinned_count() > 0,
                    is_hov,
                )?;
            }
            "notes" => {
                bar_icons::draw_quick_memo_icon(
                    dc,
                    factory,
                    ic_x,
                    ic_y,
                    17.5,
                    accent,
                    if is_hov { 1.0 } else { 0.0 },
                    true,
                    false,
                    0.0,
                )?;
            }
            "timer" => {
                if st == TimerStatus::Idle {
                    timer_icons::draw_stopwatch_icon(dc, factory, ic_x, ic_y, 18.0, accent)?;
                } else {
                    let frac = bundle.timer.progress_ratio(now_ms).clamp(0.0, 1.0);
                    let trk_b = make_brush(dc, Rgba::new(255, 255, 255, 42))?;
                    unsafe {
                        dc.DrawEllipse(
                            &D2D1_ELLIPSE {
                                point: Vector2 { X: ic_x, Y: ic_y },
                                radiusX: 8.5,
                                radiusY: 8.5,
                            },
                            &trk_b,
                            2.1,
                            None,
                        );
                    }
                    if frac > 0.015 {
                        timer_icons::draw_true_arc(
                            dc,
                            factory,
                            ic_x,
                            ic_y,
                            8.5,
                            -std::f32::consts::FRAC_PI_2,
                            frac * std::f32::consts::TAU,
                            2.1,
                            accent,
                        )?;
                    }
                    if st == TimerStatus::Running && bundle.timer.phase != TimerPhase::Focus {
                        bar_icons::draw_coffee_cup_mini(dc, factory, ic_x, ic_y, 8.2, accent)?;
                    }
                }
            }
            _ => {}
        }

        // Row title + live subtitle
        let tx = 64.0_f32;
        text.draw_text(
            dc,
            title,
            D2D_RECT_F {
                left: tx,
                top: ry + row_h * 0.5 - 16.0,
                right: lw - 34.0,
                bottom: ry + row_h * 0.5 + 2.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY + 1.0,
                semibold: true,
                centered: false,
            },
        )?;
        text.draw_text(
            dc,
            &sub,
            D2D_RECT_F {
                left: tx,
                top: ry + row_h * 0.5 + 1.5,
                right: lw - 34.0,
                bottom: ry + row_h * 0.5 + 17.5,
            },
            &dim,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.25,
                semibold: false,
                centered: false,
            },
        )?;

        // Crisp right chevron `›` that nudges +2.5 DIP on hover
        let chev_x = lw - 21.0 + if is_hov { 2.5 } else { 0.0 };
        let chev_y = ry + row_h * 0.5;
        let chev_b = make_brush(
            dc,
            if is_hov {
                tok.fg
            } else {
                Rgba::new(tok.fg_muted.r, tok.fg_muted.g, tok.fg_muted.b, 175)
            },
        )?;
        unsafe {
            dc.DrawLine(
                Vector2 {
                    X: chev_x - 3.0,
                    Y: chev_y - 4.5,
                },
                Vector2 {
                    X: chev_x + 1.5,
                    Y: chev_y,
                },
                &chev_b,
                1.35,
                rss.as_ref(),
            );
            dc.DrawLine(
                Vector2 {
                    X: chev_x + 1.5,
                    Y: chev_y,
                },
                Vector2 {
                    X: chev_x - 3.0,
                    Y: chev_y + 4.5,
                },
                &chev_b,
                1.35,
                rss.as_ref(),
            );
        }

        hits.push(WidgetHit {
            rect: row_rect,
            action: WidgetAction::OpenTool(wid),
        });
    }
    Ok(())
}

/// Renders the **Notification Center popup** (`340 × 420 DIP`) with DND toggle,
/// Clear All confirmation, scrollable glass cards, hover × dismiss, empty state,
/// and a permission guide if Windows blocks `UserNotificationListener`.
#[allow(clippy::too_many_arguments)]
fn draw_notifications(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    state: &crate::widgets::notifications::NotificationsState,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    use crate::widgets::notifications::{NotifAccessState, format_relative_time, now_epoch_sec};

    let pad = 14.0_f32;
    let hdr_h = 46.0_f32;
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let dim = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let rss = timer_icons::make_round_stroke(factory);

    // Header: Title + unread count pill
    text.draw_text(
        dc,
        "Notifications",
        D2D_RECT_F {
            left: pad,
            top: 12.0,
            right: 155.0,
            bottom: 36.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    if let Some(badge) = state.badge_label() {
        let pill = Rect::new(124.0, 16.0, if badge.len() > 1 { 26.0 } else { 20.0 }, 18.0);
        let bb = make_brush(dc, Rgba::new(0xF8, 0x71, 0x71, 225))?;
        let wb = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
        fill_rr(dc, pill, 9.0, &bb);
        text.draw_text(
            dc,
            &badge,
            D2D_RECT_F {
                left: pill.x,
                top: pill.y,
                right: pill.right(),
                bottom: pill.bottom(),
            },
            &wb,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 10.0,
                semibold: true,
                centered: true,
            },
        )?;
    }

    // Header right: Clear All + DND pill
    let clear_rect = Rect::new(lw - pad - 56.0, 13.0, 56.0, 24.0);
    let has_items = !state.items.is_empty();
    let clear_lbl = if state.confirm_clear_all {
        "Clear?"
    } else {
        "Clear"
    };
    let clear_col = if state.confirm_clear_all {
        Rgba::new(0xF8, 0x71, 0x71, 255)
    } else if has_items {
        tok.fg
    } else {
        tok.fg_muted
    };
    let clear_bg = make_brush(
        dc,
        if state.confirm_clear_all {
            Rgba::new(0xF8, 0x71, 0x71, 42)
        } else if state.hovered_header == Some("clear") && has_items {
            Rgba::new(255, 255, 255, 28)
        } else {
            Rgba::new(255, 255, 255, 14)
        },
    )?;
    fill_rr(dc, clear_rect, 8.0, &clear_bg);
    let cl_b = as_brush(&make_brush(dc, clear_col)?)?;
    text.draw_text(
        dc,
        clear_lbl,
        D2D_RECT_F {
            left: clear_rect.x,
            top: clear_rect.y,
            right: clear_rect.right(),
            bottom: clear_rect.bottom(),
        },
        &cl_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: state.confirm_clear_all,
            centered: true,
        },
    )?;
    if has_items {
        hits.push(WidgetHit {
            rect: clear_rect,
            action: WidgetAction::NotifClearAll,
        });
    }

    let dnd_rect = Rect::new(clear_rect.x - 54.0, 13.0, 48.0, 24.0);
    let dnd_bg = make_brush(
        dc,
        if state.dnd_enabled {
            Rgba::new(0xB7, 0x94, 0xF4, 56)
        } else if state.hovered_header == Some("dnd") {
            Rgba::new(255, 255, 255, 28)
        } else {
            Rgba::new(255, 255, 255, 14)
        },
    )?;
    fill_rr(dc, dnd_rect, 8.0, &dnd_bg);
    let dnd_col = if state.dnd_enabled {
        Rgba::new(0xC4, 0xB5, 0xFD, 255)
    } else {
        tok.fg_muted
    };
    let dnd_b = as_brush(&make_brush(dc, dnd_col)?)?;
    text.draw_text(
        dc,
        "DND",
        D2D_RECT_F {
            left: dnd_rect.x,
            top: dnd_rect.y,
            right: dnd_rect.right(),
            bottom: dnd_rect.bottom(),
        },
        &dnd_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: state.dnd_enabled,
            centered: true,
        },
    )?;
    hits.push(WidgetHit {
        rect: dnd_rect,
        action: WidgetAction::NotifToggleDnd,
    });

    // Hairline below header
    let div_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 20)
        } else {
            Rgba::new(0, 0, 0, 16)
        },
    )?;
    unsafe {
        dc.DrawLine(
            Vector2 { X: pad, Y: hdr_h },
            Vector2 {
                X: lw - pad,
                Y: hdr_h,
            },
            &div_b,
            0.85,
            None,
        );
    }

    // Permission denied / unavailable guidance view
    if matches!(
        state.access,
        NotifAccessState::Denied | NotifAccessState::Unavailable
    ) {
        let cy = hdr_h + (lh - hdr_h) * 0.40;
        notif_icons::draw_notif_empty_icon(
            dc,
            factory,
            lw * 0.5,
            cy - 44.0,
            34.0,
            Rgba::new(0xFB, 0xBF, 0x24, 255),
        )?;
        let msg = if state.access == NotifAccessState::Denied {
            "Notification access is off"
        } else {
            "Windows listener unavailable"
        };
        text.draw_text(
            dc,
            msg,
            D2D_RECT_F {
                left: 24.0,
                top: cy - 10.0,
                right: lw - 24.0,
                bottom: cy + 14.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY + 1.0,
                semibold: true,
                centered: true,
            },
        )?;
        text.draw_text(
            dc,
            "Enable notification access in Windows Privacy Settings to mirror live toasts here.",
            D2D_RECT_F {
                left: 28.0,
                top: cy + 16.0,
                right: lw - 28.0,
                bottom: cy + 56.0,
            },
            &dim,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: true,
            },
        )?;

        let btn_priv = Rect::new(36.0, cy + 68.0, lw - 72.0, 32.0);
        let acc_b = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 220))?;
        let wb = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
        fill_rr(dc, btn_priv, 9.0, &acc_b);
        text.draw_text(
            dc,
            "Open Privacy Settings",
            D2D_RECT_F {
                left: btn_priv.x,
                top: btn_priv.y,
                right: btn_priv.right(),
                bottom: btn_priv.bottom(),
            },
            &wb,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: true,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: btn_priv,
            action: WidgetAction::NotifOpenPrivacySettings,
        });

        let btn_retry = Rect::new(36.0, cy + 108.0, (lw - 80.0) * 0.5, 28.0);
        let btn_ban = Rect::new(btn_retry.right() + 8.0, cy + 108.0, (lw - 80.0) * 0.5, 28.0);
        let sub_bg = make_brush(dc, Rgba::new(255, 255, 255, 20))?;
        fill_rr(dc, btn_retry, 8.0, &sub_bg);
        fill_rr(dc, btn_ban, 8.0, &sub_bg);
        text.draw_text(
            dc,
            "Retry",
            D2D_RECT_F {
                left: btn_retry.x,
                top: btn_retry.y,
                right: btn_retry.right(),
                bottom: btn_retry.bottom(),
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: true,
                centered: true,
            },
        )?;
        text.draw_text(
            dc,
            "Banner Settings",
            D2D_RECT_F {
                left: btn_ban.x,
                top: btn_ban.y,
                right: btn_ban.right(),
                bottom: btn_ban.bottom(),
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: btn_retry,
            action: WidgetAction::NotifRetryAccess,
        });
        hits.push(WidgetHit {
            rect: btn_ban,
            action: WidgetAction::NotifOpenBannerSettings,
        });
        return Ok(());
    }

    // Empty state
    if state.items.is_empty() {
        let cy = hdr_h + (lh - hdr_h) * 0.45;
        notif_icons::draw_notif_empty_icon(
            dc,
            factory,
            lw * 0.5,
            cy - 22.0,
            34.0,
            Rgba::new(0x34, 0xD3, 0x99, 255),
        )?;
        text.draw_text(
            dc,
            if state.dnd_enabled {
                "Do Not Disturb is on"
            } else {
                "All caught up"
            },
            D2D_RECT_F {
                left: 20.0,
                top: cy + 12.0,
                right: lw - 20.0,
                bottom: cy + 34.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY + 1.0,
                semibold: true,
                centered: true,
            },
        )?;
        text.draw_text(
            dc,
            if state.dnd_enabled {
                "Popups are silenced until turned off"
            } else {
                "No new notifications"
            },
            D2D_RECT_F {
                left: 20.0,
                top: cy + 34.0,
                right: lw - 20.0,
                bottom: cy + 54.0,
            },
            &dim,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: true,
            },
        )?;
        return Ok(());
    }

    // Scrollable vertical cards list
    let list_top = hdr_h + 8.0;
    let list_bot = lh - 34.0;
    let card_h = 68.0_f32;
    let card_gap = 8.0_f32;
    let now_sec = now_epoch_sec();

    unsafe {
        dc.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: 0.0,
                top: list_top,
                right: lw,
                bottom: list_bot,
            },
            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );
    }

    for (idx, item) in state.items.iter().enumerate() {
        let cy0 = list_top + idx as f32 * (card_h + card_gap) - state.scroll_px;
        if cy0 + card_h < list_top - 4.0 || cy0 > list_bot + 4.0 {
            continue;
        }
        let card = Rect::new(pad - 2.0, cy0, lw - (pad - 2.0) * 2.0, card_h);
        let is_hov = state.hovered_id == Some(item.id);
        let bg = make_brush(
            dc,
            if is_hov {
                Rgba::new(255, 255, 255, 26)
            } else {
                Rgba::new(255, 255, 255, 14)
            },
        )?;
        let rim = make_brush(
            dc,
            if is_hov {
                Rgba::new(255, 255, 255, 42)
            } else {
                Rgba::new(255, 255, 255, 20)
            },
        )?;
        fill_rr(dc, card, 12.0, &bg);
        stroke_rr(dc, card, 12.0, &rim, 0.8);

        // App initial badge
        let ac = item.accent_color();
        let badge = Rect::new(card.x + 10.0, card.y + 12.0, 28.0, 28.0);
        let badge_bg = make_brush(dc, Rgba::new(ac.r, ac.g, ac.b, 42))?;
        let ac_b = as_brush(&make_brush(dc, ac)?)?;
        fill_rr(dc, badge, 8.0, &badge_bg);
        text.draw_text(
            dc,
            &item.initial(),
            D2D_RECT_F {
                left: badge.x,
                top: badge.y,
                right: badge.right(),
                bottom: badge.bottom(),
            },
            &ac_b,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 12.0,
                semibold: true,
                centered: true,
            },
        )?;

        // App name + relative time
        let rel = format_relative_time(item.created_epoch_sec, now_sec);
        let tx = badge.right() + 10.0;
        text.draw_text(
            dc,
            &item.app_name,
            D2D_RECT_F {
                left: tx,
                top: card.y + 7.0,
                right: card.right() - 56.0,
                bottom: card.y + 22.0,
            },
            &dim,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
                semibold: true,
                centered: false,
            },
        )?;
        text.draw_text(
            dc,
            &rel,
            D2D_RECT_F {
                left: card.right() - 54.0,
                top: card.y + 7.0,
                right: card.right() - if is_hov { 28.0 } else { 10.0 },
                bottom: card.y + 22.0,
            },
            &dim,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
                semibold: false,
                centered: true,
            },
        )?;

        // Title + body preview
        let title_str = if item.title.is_empty() {
            &item.app_name
        } else {
            &item.title
        };
        text.draw_text(
            dc,
            title_str,
            D2D_RECT_F {
                left: tx,
                top: card.y + 22.0,
                right: card.right() - 12.0,
                bottom: card.y + 40.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: true,
                centered: false,
            },
        )?;
        if !item.body.is_empty() {
            text.draw_text(
                dc,
                &item.body,
                D2D_RECT_F {
                    left: tx,
                    top: card.y + 40.0,
                    right: card.right() - 12.0,
                    bottom: card.bottom() - 6.0,
                },
                &dim,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION,
                    semibold: false,
                    centered: false,
                },
            )?;
        }

        // Hover × dismiss button
        if is_hov {
            let x_rect = Rect::new(card.right() - 24.0, card.y + 6.0, 18.0, 18.0);
            let x_hov = state.hovered_dismiss_id == Some(item.id);
            if x_hov {
                let xb = make_brush(dc, Rgba::new(0xF8, 0x71, 0x71, 55))?;
                fill_rr(dc, x_rect, 6.0, &xb);
            }
            let xc = make_brush(
                dc,
                if x_hov {
                    Rgba::new(0xF8, 0x71, 0x71, 255)
                } else {
                    tok.fg_muted
                },
            )?;
            let xcx = x_rect.x + 9.0;
            let xcy = x_rect.y + 9.0;
            unsafe {
                dc.DrawLine(
                    Vector2 {
                        X: xcx - 3.2,
                        Y: xcy - 3.2,
                    },
                    Vector2 {
                        X: xcx + 3.2,
                        Y: xcy + 3.2,
                    },
                    &xc,
                    1.3,
                    rss.as_ref(),
                );
                dc.DrawLine(
                    Vector2 {
                        X: xcx + 3.2,
                        Y: xcy - 3.2,
                    },
                    Vector2 {
                        X: xcx - 3.2,
                        Y: xcy + 3.2,
                    },
                    &xc,
                    1.3,
                    rss.as_ref(),
                );
            }
            hits.push(WidgetHit {
                rect: x_rect,
                action: WidgetAction::NotifDismiss(item.id),
            });
        }

        hits.push(WidgetHit {
            rect: card,
            action: WidgetAction::NotifOpen(item.id),
        });
    }

    unsafe {
        dc.PopAxisAlignedClip();
    }

    // Footer shortcut: Windows Banner Settings (avoid duplicate popups)
    let foot_rect = Rect::new(pad, lh - 28.0, lw - pad * 2.0, 22.0);
    text.draw_text(
        dc,
        "Turn off Windows banners ↗",
        D2D_RECT_F {
            left: foot_rect.x,
            top: foot_rect.y,
            right: foot_rect.right(),
            bottom: foot_rect.bottom(),
        },
        &dim,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.5,
            semibold: false,
            centered: true,
        },
    )?;
    hits.push(WidgetHit {
        rect: foot_rect,
        action: WidgetAction::NotifOpenBannerSettings,
    });
    Ok(())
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
        "user" => draw_user(dc, factory, text, lw, lh, &bundle.user, tok, &mut hits)?,
        "tools" => draw_tools_hub(dc, factory, text, lw, lh, bundle, tok, &mut hits)?,
        "notifications" => draw_notifications(
            dc,
            factory,
            text,
            lw,
            lh,
            &bundle.notifications,
            tok,
            &mut hits,
        )?,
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
use system::{draw_active_app, draw_sys_stats, draw_user};
use utility::{draw_clipboard, draw_notes, draw_screenshot, draw_timer, draw_weather};
