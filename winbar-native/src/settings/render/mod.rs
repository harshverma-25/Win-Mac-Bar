//! Original WinBar V2 2-panel Direct2D Settings window renderer (`980 × 700` DIP) across all 8 pages.
//!
//! Consistent Dark & Light mode palette, fixed `224 DIP` sidebar, scrollable viewport, uniform
//! `196 DIP` combo boxes with vector chevrons, right-aligned accent swatches & live slider values,
//! hover states, search carets & empty states, disabled OFF rows, and live bar/clock/media previews.

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE, ID2D1DeviceContext, ID2D1Factory1,
};
use windows_numerics::Vector2;

use crate::config::schema::{
    BarStyle, ConfigThemeMode, LAYOUT_PRESETS, MediaBarStyle, MediaWheelAction, MotionPref,
    SpotlightHotkey, WeatherUnit,
};
use crate::error::Result;
use crate::render::glass::Rgba;
use crate::render::text::{TextRenderer, TextStyle};
use crate::settings::{
    ACCENT_SWATCHES, SearchFocus, SettingsPage, SettingsState, WidgetFilter, WidgetRowItem,
    WidgetSide, widget_label,
};
use crate::theme::icons::draw_catalog_icon;
use crate::theme::tokens::{SemanticTokens, ThemePresetId, parse_hex_rgb, read_system_accent};
use crate::theme::{
    DEFAULT_FONT_FAMILY, FONT_BODY, FONT_CAPTION, FONT_SUBHEAD, FONT_TITLE, RADIUS_CARD,
    RADIUS_CONTROL, SETTINGS_SIDEBAR_WIDTH,
};
use crate::ui::Rect;
use crate::ui::controls::{as_brush, draw_toggle, fill_rr, make_brush, stroke_rr};
use crate::widgets::clock::{SimpleDate, day_of_week_sun0, month_short, weekday_short};

const COMBO_W: f32 = 196.0;
const COMBO_W_WIDE: f32 = 264.0;
const CARD_RADIUS: f32 = RADIUS_CARD;
const CTRL_RADIUS: f32 = RADIUS_CONTROL;
const ROW_H_COMPACT: f32 = 48.0;
const ROW_H_SUB: f32 = 60.0;

/// Interactive slider identifiers for click-and-drag updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliderId {
    BarHeight,
    ItemSpacing,
    BarOpacity,
    BlurStrength,
    CornerRadius,
    TaskbarPillRadius,
    TaskbarPillPadding,
}

impl SliderId {
    pub fn bounds(self) -> (i32, i32) {
        match self {
            Self::BarHeight => (24, 40),
            Self::ItemSpacing => (0, 12),
            Self::BarOpacity => (15, 100),
            Self::BlurStrength => (0, 100),
            Self::CornerRadius => (0, 20),
            Self::TaskbarPillRadius => (0, 16),
            Self::TaskbarPillPadding => (0, 24),
        }
    }
}

/// Interactive hit-test actions emitted by the Settings window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsAction {
    SelectPage(SettingsPage),
    FocusSearch(SearchFocus),
    ClearSearch(SearchFocus),
    SetWidgetFilter(WidgetFilter),
    ApplyPreset(&'static str),
    ToggleWidget(&'static str),
    SetWidgetSide(&'static str, WidgetSide),
    SelectWidget(&'static str),
    StartDragWidget(&'static str),
    Undo,
    RestoreDefaults,
    // Taskbar
    ToggleTaskbarRestore,
    CycleTaskbarAlignment,
    CycleTaskbarSize,
    ToggleTaskbarAutoHide,
    CycleTaskbarSearch,
    CycleTaskbarCombine,
    CycleTaskbarTrimMode,
    // Appearance
    CycleThemeMode,
    SetThemeMode(ConfigThemeMode),
    SetAccentColor(&'static str),
    CycleBarStyle,
    SetBarStyle(BarStyle),
    CycleDisplayMonitor,
    TogglePopupBlur,
    ToggleReduceMotion,
    ToggleAdvancedAppearance,
    ToggleAdaptiveContrast,
    ToggleReactiveMediaTint,
    SetThemePreset(&'static str),
    // Date & Time
    ToggleClock24h,
    ToggleClockWeekday,
    ToggleClockDate,
    ToggleClockSeconds,
    // Widgets
    CycleMediaBarStyle,
    ToggleMediaShowArt,
    ToggleShowVisualizer,
    ToggleMediaScrollTitle,
    CycleMediaWheelAction,
    ToggleBatteryPercent,
    CycleWeatherUnit,
    SetWeatherUnit(WeatherUnit),
    OpenWindowsUrl(&'static str),
    AddMusicFolder,
    RemoveMusicFolder(usize),
    ToggleClipboardCapture,
    CycleSpotlightHotkey,
    ToggleSpotlightFiles,
    ToggleSpotlightConversions,
    ToggleSpotlightClipboard,
    ToggleSpotlightRecents,
    // General
    ToggleReserveSpace,
    ToggleAutoHideFullscreen,
    ToggleLaunchAtLogin,
    OpenConfigFolder,
    OpenCrashLog,
    ExportConfig,
    ImportConfig,
    // Updates
    CheckUpdates,
    InstallUpdate,
    SkipUpdateVersion,
    ToggleAutoCheckUpdates,
    // Sliders
    Slider(SliderId),
}

#[derive(Debug, Clone)]
pub struct SettingsHit {
    pub rect: Rect,
    pub action: SettingsAction,
}

#[derive(Debug, Clone)]
pub struct WidgetDropTarget {
    pub side: WidgetSide,
    pub index: usize,
    pub line_y: f32,
}

/// Layout output from a single Settings render frame.
pub struct SettingsFrameOutput {
    pub hits: Vec<SettingsHit>,
    pub drop_targets: Vec<WidgetDropTarget>,
    pub max_scroll_y: f32,
}

#[derive(Clone, Copy)]
struct SettingsColors {
    is_dark: bool,
    sidebar_bg: Rgba,
    content_bg: Rgba,
    card_bg: Rgba,
    card_border: Rgba,
    divider: Rgba,
    control_bg: Rgba,
    control_hover: Rgba,
    control_border: Rgba,
    nav_sel: Rgba,
    nav_hover: Rgba,
    fg: Rgba,
    muted: Rgba,
    dim: Rgba,
    accent: Rgba,
    brand_bg: Rgba,
    scroll_thumb: Rgba,
    slider_track: Rgba,
    thumb_ring: Rgba,
    drag_ghost: Rgba,
    preview_desk: Rgba,
    preview_bar: Rgba,
    preview_win: Rgba,
}

fn palette(tok: &SemanticTokens) -> SettingsColors {
    let shift = |rgb: (u8, u8, u8), d: i16| -> Rgba {
        Rgba::new(
            (rgb.0 as i16 + d).clamp(0, 255) as u8,
            (rgb.1 as i16 + d).clamp(0, 255) as u8,
            (rgb.2 as i16 + d).clamp(0, 255) as u8,
            255,
        )
    };
    if tok.high_contrast {
        return SettingsColors {
            is_dark: true,
            sidebar_bg: Rgba::new(0, 0, 0, 255),
            content_bg: Rgba::new(0, 0, 0, 255),
            card_bg: Rgba::new(0, 0, 0, 255),
            card_border: Rgba::new(255, 255, 255, 235),
            divider: Rgba::new(255, 255, 255, 180),
            control_bg: Rgba::new(0, 0, 0, 255),
            control_hover: Rgba::new(36, 36, 36, 255),
            control_border: Rgba::new(255, 255, 255, 255),
            nav_sel: Rgba::new(40, 40, 40, 255),
            nav_hover: Rgba::new(24, 24, 24, 255),
            fg: Rgba::new(255, 255, 255, 255),
            muted: Rgba::new(225, 225, 225, 255),
            dim: Rgba::new(190, 190, 190, 255),
            accent: tok.accent,
            brand_bg: Rgba::new(0, 0, 0, 255),
            scroll_thumb: Rgba::new(255, 255, 255, 190),
            slider_track: Rgba::new(255, 255, 255, 160),
            thumb_ring: Rgba::new(255, 255, 255, 255),
            drag_ghost: Rgba::new(16, 16, 16, 250),
            preview_desk: Rgba::new(0, 0, 0, 255),
            preview_bar: Rgba::new(0, 0, 0, 255),
            preview_win: Rgba::new(18, 18, 18, 255),
        };
    }
    if tok.is_dark {
        let win = tok.window_bg_rgb;
        let side = tok.sidebar_bg_rgb;
        let card = tok.card_bg_rgb;
        SettingsColors {
            is_dark: true,
            sidebar_bg: Rgba::new(side.0, side.1, side.2, 255),
            content_bg: Rgba::new(win.0, win.1, win.2, 255),
            card_bg: Rgba::new(card.0, card.1, card.2, 255),
            card_border: tok.border_subtle,
            divider: tok.divider,
            control_bg: shift(card, 10),
            control_hover: shift(card, 20),
            control_border: Rgba::new(255, 255, 255, 28),
            nav_sel: shift(side, 22),
            nav_hover: shift(side, 12),
            fg: tok.fg,
            muted: tok.fg_muted,
            dim: Rgba::new(tok.fg_muted.r, tok.fg_muted.g, tok.fg_muted.b, 175),
            accent: tok.accent,
            brand_bg: shift(side, 12),
            scroll_thumb: Rgba::new(255, 255, 255, 62),
            slider_track: Rgba::new(255, 255, 255, 42),
            thumb_ring: Rgba::new(255, 255, 255, 255),
            drag_ghost: Rgba::new(card.0, card.1, card.2, 238),
            preview_desk: shift(tok.bar_bg_rgb, 14),
            preview_bar: Rgba::new(tok.bar_bg_rgb.0, tok.bar_bg_rgb.1, tok.bar_bg_rgb.2, 225),
            preview_win: shift(card, 14),
        }
    } else {
        let win = tok.window_bg_rgb;
        let side = tok.sidebar_bg_rgb;
        let card = tok.card_bg_rgb;
        SettingsColors {
            is_dark: false,
            sidebar_bg: Rgba::new(side.0, side.1, side.2, 255),
            content_bg: Rgba::new(win.0, win.1, win.2, 255),
            card_bg: Rgba::new(card.0, card.1, card.2, 255),
            card_border: tok.border_subtle,
            divider: tok.divider,
            control_bg: shift(win, -10),
            control_hover: shift(win, -20),
            control_border: Rgba::new(0, 0, 0, 30),
            nav_sel: shift(side, -16),
            nav_hover: shift(side, -8),
            fg: tok.fg,
            muted: tok.fg_muted,
            dim: Rgba::new(tok.fg_muted.r, tok.fg_muted.g, tok.fg_muted.b, 175),
            accent: tok.accent,
            brand_bg: shift(side, -10),
            scroll_thumb: Rgba::new(0, 0, 0, 62),
            slider_track: Rgba::new(0, 0, 0, 34),
            thumb_ring: Rgba::new(255, 255, 255, 255),
            drag_ghost: Rgba::new(card.0, card.1, card.2, 240),
            preview_desk: shift(win, -36),
            preview_bar: Rgba::new(tok.bar_bg_rgb.0, tok.bar_bg_rgb.1, tok.bar_bg_rgb.2, 232),
            preview_win: Rgba::new(255, 255, 255, 238),
        }
    }
}

/// Renders the full 2-panel WinBar V2 Settings window (`980 × 700` DIP default).
#[allow(clippy::too_many_arguments)]
pub fn draw_settings_window(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    state: &SettingsState,
    hovered_action: Option<&SettingsAction>,
    tok: &SemanticTokens,
) -> Result<SettingsFrameOutput> {
    let c = palette(tok);
    let mut hits = Vec::new();
    let mut drop_targets = Vec::new();
    let sidebar_w = SETTINGS_SIDEBAR_WIDTH;

    let fg_b = as_brush(&make_brush(dc, c.fg)?)?;
    let muted_b = as_brush(&make_brush(dc, c.muted)?)?;
    let dim_b = as_brush(&make_brush(dc, c.dim)?)?;
    let div_s = make_brush(dc, c.divider)?;

    let sbg = make_brush(dc, c.sidebar_bg)?;
    let cbg = make_brush(dc, c.content_bg)?;
    fill_rr(dc, Rect::new(0.0, 0.0, sidebar_w, lh), 0.0, &sbg);
    fill_rr(dc, Rect::new(sidebar_w, 0.0, lw - sidebar_w, lh), 0.0, &cbg);
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: sidebar_w,
                Y: 0.0,
            },
            Vector2 {
                X: sidebar_w,
                Y: lh,
            },
            &div_s,
            1.0,
            None,
        );
    }

    // Sidebar branding badge (consistent with About hero card & Light/Dark aware).
    draw_brand_badge(dc, Rect::new(16.0, 18.0, 32.0, 32.0), 8.0, &c)?;
    text.draw_text(
        dc,
        "WinBar",
        D2D_RECT_F {
            left: 58.0,
            top: 17.0,
            right: sidebar_w - 14.0,
            bottom: 35.0,
        },
        &fg_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        "Settings",
        D2D_RECT_F {
            left: 58.0,
            top: 34.0,
            right: sidebar_w - 14.0,
            bottom: 50.0,
        },
        &muted_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;

    // Sidebar search box with caret & clear button.
    let search_r = Rect::new(14.0, 62.0, sidebar_w - 28.0, 32.0);
    draw_search_box(
        dc,
        factory,
        text,
        search_r,
        &state.nav_search,
        "Search settings…",
        state.search_focus == SearchFocus::Sidebar,
        SearchFocus::Sidebar,
        &c,
        &mut hits,
    )?;

    // Grouped navigation with empty-state handling.
    let mut ny = 114.0;
    let mut total_pages_shown = 0usize;
    for (group_label, items) in [
        ("PERSONALIZATION", SettingsPage::PERSONALIZATION),
        ("SYSTEM", SettingsPage::SYSTEM),
    ] {
        let visible: Vec<SettingsPage> = items
            .iter()
            .copied()
            .filter(|&p| state.page_matches_nav_search(p))
            .collect();
        if visible.is_empty() {
            continue;
        }
        total_pages_shown += visible.len();
        text.draw_text(
            dc,
            group_label,
            D2D_RECT_F {
                left: 16.0,
                top: ny,
                right: sidebar_w - 14.0,
                bottom: ny + 18.0,
            },
            &dim_b,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 10.5,
                semibold: true,
                centered: false,
            },
        )?;
        ny += 22.0;
        for pg in visible {
            let rr = Rect::new(12.0, ny, sidebar_w - 24.0, 36.0);
            let sel = state.active_page == pg;
            let hov = hovered_action == Some(&SettingsAction::SelectPage(pg));
            if sel {
                let sb = make_brush(dc, c.nav_sel)?;
                fill_rr(dc, rr, 10.0, &sb);
                let ind = make_brush(dc, c.accent)?;
                fill_rr(
                    dc,
                    Rect::new(rr.x + 2.0, rr.y + 9.0, 3.0, rr.h - 18.0),
                    1.5,
                    &ind,
                );
            } else if hov {
                let hb = make_brush(dc, c.nav_hover)?;
                fill_rr(dc, rr, 10.0, &hb);
            }
            // Crisp PixelPerch-style tinted rounded-square icon badge (`24 × 24 DIP`, `r = 7`).
            let tint = pg.icon_tint();
            let b_rect = Rect::new(rr.x + 9.0, rr.y + 6.0, 24.0, 24.0);
            let b_bg = make_brush(
                dc,
                Rgba::new(tint.r, tint.g, tint.b, if sel { 52 } else { 28 }),
            )?;
            let b_bd = make_brush(
                dc,
                Rgba::new(tint.r, tint.g, tint.b, if sel { 86 } else { 38 }),
            )?;
            fill_rr(dc, b_rect, 7.0, &b_bg);
            stroke_rr(dc, b_rect, 7.0, &b_bd, 0.7);
            let icon_b = as_brush(&make_brush(dc, tint)?)?;
            draw_catalog_icon(
                dc,
                factory,
                pg.icon_key(),
                b_rect.x + 5.0,
                b_rect.y + 5.0,
                14.0,
                &icon_b,
            );
            text.draw_text(
                dc,
                pg.title(),
                D2D_RECT_F {
                    left: rr.x + 41.0,
                    top: rr.y,
                    right: rr.right() - 8.0,
                    bottom: rr.bottom(),
                },
                if sel || hov { &fg_b } else { &muted_b },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY + 0.5,
                    semibold: sel,
                    centered: false,
                },
            )?;
            hits.push(SettingsHit {
                rect: rr,
                action: SettingsAction::SelectPage(pg),
            });
            ny += 40.0;
        }
        ny += 14.0;
    }
    if total_pages_shown == 0 {
        text.draw_text(
            dc,
            "No matching pages",
            D2D_RECT_F {
                left: 16.0,
                top: ny + 6.0,
                right: sidebar_w - 16.0,
                bottom: ny + 28.0,
            },
            &dim_b,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.5,
                semibold: false,
                centered: true,
            },
        )?;
    }

    // Bottom version footer.
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: 0.0,
                Y: lh - 44.0,
            },
            Vector2 {
                X: sidebar_w,
                Y: lh - 44.0,
            },
            &div_s,
            1.0,
            None,
        );
    }
    text.draw_text(
        dc,
        concat!("WinBar  v", env!("CARGO_PKG_VERSION")),
        D2D_RECT_F {
            left: 16.0,
            top: lh - 32.0,
            right: sidebar_w - 14.0,
            bottom: lh - 12.0,
        },
        &dim_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;

    // Main header with consistent save-status pill on ALL pages.
    let cx = sidebar_w + 38.0;
    let cw = (lw - cx - 38.0).max(320.0);
    text.draw_text(
        dc,
        state.active_page.title(),
        D2D_RECT_F {
            left: cx,
            top: 24.0,
            right: cx + cw - 190.0,
            bottom: 58.0,
        },
        &fg_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 26.0,
            semibold: true,
            centered: false,
        },
    )?;
    if let Some(status) = &state.save_status {
        let sw = (status.chars().count() as f32 * 6.4 + 22.0).clamp(64.0, 220.0);
        let sr = Rect::new(cx + cw - sw, 29.0, sw, 24.0);
        let sp_bg = make_brush(dc, c.control_bg)?;
        let sp_bd = make_brush(dc, c.card_border)?;
        fill_rr(dc, sr, 12.0, &sp_bg);
        stroke_rr(dc, sr, 12.0, &sp_bd, 1.0);
        text.draw_text(
            dc,
            status,
            D2D_RECT_F {
                left: sr.x + 8.0,
                top: sr.y,
                right: sr.right() - 8.0,
                bottom: sr.bottom(),
            },
            &muted_b,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: true,
            },
        )?;
    }
    text.draw_text(
        dc,
        state.active_page.subtitle(),
        D2D_RECT_F {
            left: cx,
            top: 60.0,
            right: cx + cw,
            bottom: 80.0,
        },
        &muted_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY + 0.5,
            semibold: false,
            centered: false,
        },
    )?;

    // Scrollable viewport.
    let view_top = 94.0;
    let view_bot = lh - 14.0;
    let view_h = (view_bot - view_top).max(120.0);
    let clip_rect = D2D_RECT_F {
        left: sidebar_w + 1.0,
        top: view_top,
        right: lw,
        bottom: view_bot,
    };

    let mut content_hits = Vec::new();
    let mut y = view_top - state.scroll_y;
    let start_y = y;

    unsafe {
        dc.PushAxisAlignedClip(&clip_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }

    match state.active_page {
        SettingsPage::MenuBar => {
            y = draw_menubar_page(
                dc,
                factory,
                text,
                cx,
                y,
                cw,
                state,
                hovered_action,
                &c,
                tok,
                &mut content_hits,
                &mut drop_targets,
            )?;
        }
        SettingsPage::Taskbar => {
            y = draw_taskbar_page(
                dc,
                text,
                cx,
                y,
                cw,
                state,
                hovered_action,
                &c,
                tok,
                &mut content_hits,
            )?;
        }
        SettingsPage::Appearance => {
            y = draw_appearance_page(
                dc,
                text,
                cx,
                y,
                cw,
                state,
                hovered_action,
                &c,
                tok,
                &mut content_hits,
            )?;
        }
        SettingsPage::DateTime => {
            y = draw_datetime_page(dc, text, cx, y, cw, state, &c, tok, &mut content_hits)?;
        }
        SettingsPage::Widgets => {
            y = draw_widgets_page(
                dc,
                factory,
                text,
                cx,
                y,
                cw,
                state,
                hovered_action,
                &c,
                tok,
                &mut content_hits,
            )?;
        }
        SettingsPage::General => {
            y = draw_general_page(
                dc,
                text,
                cx,
                y,
                cw,
                state,
                hovered_action,
                &c,
                tok,
                &mut content_hits,
            )?;
        }
        SettingsPage::Updates => {
            y = draw_updates_page(
                dc,
                text,
                cx,
                y,
                cw,
                state,
                hovered_action,
                &c,
                tok,
                &mut content_hits,
            )?;
        }
        SettingsPage::About => {
            y = draw_about_page(
                dc,
                text,
                cx,
                y,
                cw,
                state,
                hovered_action,
                &c,
                &mut content_hits,
            )?;
        }
    }

    // Drag ghost pill using widget display label & theme-aware surface.
    if let Some(drag) = &state.drag {
        if let Some(dt) = drop_targets
            .iter()
            .find(|t| t.side == drag.target_side && t.index == drag.target_index)
        {
            let line_b = make_brush(dc, c.accent)?;
            fill_rr(dc, Rect::new(cx, dt.line_y - 1.5, cw, 3.0), 1.5, &line_b);
        }
        let ghost_r = Rect::new(cx + 24.0, drag.curr_y - 18.0, cw - 48.0, 36.0);
        let gb = make_brush(dc, c.drag_ghost)?;
        let gbd = make_brush(dc, c.accent)?;
        fill_rr(dc, ghost_r, 8.0, &gb);
        stroke_rr(dc, ghost_r, 8.0, &gbd, 1.5);
        text.draw_text(
            dc,
            &format!("Moving {}", widget_label(drag.id)),
            D2D_RECT_F {
                left: ghost_r.x + 14.0,
                top: ghost_r.y,
                right: ghost_r.right() - 14.0,
                bottom: ghost_r.bottom(),
            },
            &fg_b,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: true,
                centered: false,
            },
        )?;
    }

    unsafe {
        dc.PopAxisAlignedClip();
    }

    for h in content_hits {
        if h.rect.bottom() > view_top && h.rect.y < view_bot {
            hits.push(h);
        }
    }

    let total_h = (y - start_y) + 24.0;
    let max_scroll_y = (total_h - view_h).max(0.0);

    // Theme-aware scrollbar thumb (visible in both Dark and Light modes).
    if max_scroll_y > 1.0 {
        let track_x = lw - 12.0;
        let thumb_h = ((view_h / total_h) * view_h).clamp(32.0, view_h);
        let ratio = (state.scroll_y / max_scroll_y).clamp(0.0, 1.0);
        let thumb_y = view_top + ratio * (view_h - thumb_h);
        let tb = make_brush(dc, c.scroll_thumb)?;
        fill_rr(dc, Rect::new(track_x, thumb_y, 5.0, thumb_h), 2.5, &tb);
    }

    Ok(SettingsFrameOutput {
        hits,
        drop_targets,
        max_scroll_y,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_tints_presets_and_respects_high_contrast() {
        let aurora = crate::theme::tokens::build_tokens(
            ThemePresetId::AuroraFrost,
            crate::theme::tokens::ThemeMode::Dark,
            None,
            true,
            false,
        );
        let sakura = crate::theme::tokens::build_tokens(
            ThemePresetId::SakuraGlass,
            crate::theme::tokens::ThemeMode::Dark,
            None,
            true,
            false,
        );
        let hc = crate::theme::tokens::build_tokens(
            ThemePresetId::AuroraFrost,
            crate::theme::tokens::ThemeMode::Dark,
            None,
            true,
            true,
        );
        let pa = palette(&aurora);
        let ps = palette(&sakura);
        let ph = palette(&hc);
        assert_ne!(
            (pa.content_bg.r, pa.content_bg.g, pa.content_bg.b),
            (ps.content_bg.r, ps.content_bg.g, ps.content_bg.b)
        );
        assert_eq!(
            (ph.content_bg.r, ph.content_bg.g, ph.content_bg.b),
            (0, 0, 0)
        );
        assert_eq!(
            (ph.sidebar_bg.r, ph.sidebar_bg.g, ph.sidebar_bg.b),
            (0, 0, 0)
        );
        assert_eq!(
            (ph.card_border.r, ph.card_border.g, ph.card_border.b),
            (255, 255, 255)
        );
    }
}
mod appearance_page;
mod controls;
mod menubar_page;
mod other_pages;
mod widgets_page;

use appearance_page::draw_appearance_page;
use controls::{
    draw_brand_badge, draw_card_frame, draw_divider, draw_pill_btn, draw_search_box,
    draw_section_label, draw_segmented_pill_row, draw_v2_combo_row, draw_v2_slider_row,
    draw_v2_toggle_row, format_live_style_clock,
};
use menubar_page::draw_menubar_page;
use other_pages::{
    draw_about_page, draw_datetime_page, draw_general_page, draw_taskbar_page, draw_updates_page,
};
use widgets_page::draw_widgets_page;
