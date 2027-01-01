//! v4-inspired Direct2D renderer for the WinBar V3 Media Player popup (`410 DIP`).
//!
//! Matches `infinity-v4`'s glass aesthetic & motion feel:
//! - Spacious `410 DIP` width, `16 DIP` padding, rounded `12 DIP` search bar & `34 DIP` tab strip.
//! - Left-to-right gradient `wash()` cards tinted by the playing track's cover color (`tint_color`).
//! - Damped-spring sliding tab indicator + directional horizontal slide on tab transitions.
//! - Individual rounded glass row cards (`34×34` rounded art) across Search, Up Next, Local & Recent.

use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F, D2D1_GRADIENT_STOP};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1Factory1,
};
use windows_numerics::{Matrix3x2, Vector2};

use crate::error::Result;
use crate::media::art::{draw_rounded_bitmap_alpha, get_or_decode_bitmap};
use crate::media::library::filter_tracks;
use crate::media::{
    MediaTab, RepeatMode, SharedMediaState, TrackInfo, TrackSource, format_duration,
};
use crate::render::d2d_helpers::{with_axis_clip, with_transform};
use crate::render::glass::Rgba;
use crate::render::text::{TextRenderer, TextStyle};
use crate::theme::icons::draw_catalog_icon;
use crate::theme::tokens::SemanticTokens;
use crate::theme::{DEFAULT_FONT_FAMILY, FONT_BODY, FONT_CAPTION, FONT_SUBHEAD};
use crate::ui::controls::{as_brush, fill_rr, make_brush, stroke_rr};
use crate::ui::visuals::draw_equalizer_bars;
use crate::ui::{CursorKind, Rect};

/// Playback speed options exposed in the `⋯` overflow menu.
pub const PLAYBACK_SPEEDS: &[f64] = &[0.75, 1.0, 1.25, 1.5, 2.0];
/// Sleep timer option labels matching V2/V3.
pub const SLEEP_LABELS: &[&str] = &["Off", "15m", "30m", "60m", "End"];

/// Outer horizontal padding shared across popup & tabs (matches v4 `PAD = 16.0`).
pub(super) const POPUP_PAD: f32 = 16.0;
/// Individual rounded row height for track lists.
pub(super) const ROW_H: f32 = 48.0;
/// Gap between individual row cards.
pub(super) const ROW_GAP: f32 = 4.0;

/// Interactive hit-test actions emitted by the Media Player popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    TabPlayer,
    TabUpNext,
    TabLocal,
    FocusSearch,
    ClearSearch,
    SubmitSearch,
    PickSuggestion(usize),
    TogglePlay,
    PrevTrack,
    NextTrack,
    ToggleShuffle,
    CycleRepeat,
    Seek,
    ToggleMute,
    DragVolume,
    DismissSession,
    OpenSpotify,
    OpenMusicFolder,
    OpenExternal,
    ToggleMoreMenu,
    SetSpeed(u8),
    SetSleep(u8),
    RetryStream,
    RestartStream,
    RetryYtdlp,
    SkipStream,
    ClearQueue,
    RefreshRadio,
    RescanLocal,
    ShuffleAllLocal,
    ShowMoreLocal,
    SelectQueueIndex(usize),
    RemoveQueueIndex(usize),
    PlayLocalIndex(usize),
    PlayOnlineIndex(usize),
    QueueLocalIndex(usize),
    QueueOnlineIndex(usize),
    PlaySearchLocalIndex(usize),
    PlayHistoryIndex(usize),
    RemoveHistoryIndex(usize),
    PauseExternalSession,
    SwitchSession(usize),
}

#[derive(Debug, Clone, Copy)]
pub struct MediaHit {
    pub rect: Rect,
    pub action: MediaAction,
    pub cursor: CursorKind,
}

/// Active accent tint: smoothed dominant album cover color when available, else `tok.accent`.
/// Matches `infinity-v4::views::bar::music_color`.
pub(super) fn tint_color(state: &SharedMediaState, tok: &SemanticTokens) -> Rgba {
    state
        .anim
        .current_ambient_rgba()
        .or(state.ambient_color)
        .unwrap_or(tok.accent)
}

/// Linear RGB+A mix between two colors (`t = 0.0 -> a`, `t = 1.0 -> b`).
pub(super) fn mix_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let k = t.clamp(0.0, 1.0);
    Rgba::new(
        (a.r as f32 + (b.r as f32 - a.r as f32) * k).round() as u8,
        (a.g as f32 + (b.g as f32 - a.g as f32) * k).round() as u8,
        (a.b as f32 + (b.b as f32 - a.b as f32) * k).round() as u8,
        (a.a as f32 + (b.a as f32 - a.a as f32) * k).round() as u8,
    )
}

/// Returns `col` with a fractional opacity (`0.0..=1.0`).
pub(super) fn with_alpha(col: Rgba, alpha: f32) -> Rgba {
    Rgba::new(
        col.r,
        col.g,
        col.b,
        (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// Contrasting glyph ink color placed on top of a solid tinted fill (e.g. Play button).
pub(super) fn on_tint_ink(tint: Rgba) -> Rgba {
    let luma = 0.2126 * tint.r as f32 + 0.7152 * tint.g as f32 + 0.0722 * tint.b as f32;
    if luma > 152.0 {
        Rgba::new(16, 18, 24, 255)
    } else {
        Rgba::new(255, 255, 255, 255)
    }
}

/// v4-style glass card with soft fill and crisp subtle specular border.
pub(super) fn draw_bento_card(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    radius: f32,
    hovered: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let bg = if tok.is_dark {
        if hovered {
            Rgba::new(255, 255, 255, 22)
        } else {
            Rgba::new(255, 255, 255, 11)
        }
    } else if hovered {
        Rgba::new(255, 255, 255, 178)
    } else {
        Rgba::new(255, 255, 255, 112)
    };
    let bd = if hovered {
        tok.border_strong
    } else if tok.is_dark {
        Rgba::new(255, 255, 255, 20)
    } else {
        Rgba::new(0, 0, 0, 18)
    };
    let bg_b = make_brush(dc, bg)?;
    let bd_b = make_brush(dc, bd)?;
    fill_rr(dc, rect, radius, &bg_b);
    stroke_rr(dc, rect, radius, &bd_b, 0.9);
    Ok(())
}

/// v4 `Ui::wash`: left-to-right linear-gradient ambient tint wash fading from `0.26 -> to_alpha`.
pub(super) fn draw_v4_wash(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    radius: f32,
    tint: Rgba,
    to_alpha: f32,
    tok: &SemanticTokens,
) -> Result<()> {
    let from_a = if tok.is_dark { 0.26 } else { 0.20 };
    let to_a = if tok.is_dark {
        to_alpha.clamp(0.0, 0.5)
    } else {
        (to_alpha * 0.72).clamp(0.0, 0.4)
    };
    let (r, g, b, _) = tint.to_d2d();
    let stops = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: D2D1_COLOR_F { r, g, b, a: from_a },
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: D2D1_COLOR_F { r, g, b, a: to_a },
        },
    ];
    if let Ok(gsc) = unsafe {
        windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateGradientStopCollection(
            dc,
            &stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )
    } && let Ok(grad) = unsafe {
        dc.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 {
                    X: rect.x,
                    Y: rect.y,
                },
                endPoint: Vector2 {
                    X: rect.right(),
                    Y: rect.y,
                },
            },
            None,
            &gsc,
        )
    } {
        unsafe {
            dc.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: rect.x,
                        top: rect.y,
                        right: rect.right(),
                        bottom: rect.bottom(),
                    },
                    radiusX: radius,
                    radiusY: radius,
                },
                &grad,
            );
        }
    } else {
        let fb = make_brush(dc, with_alpha(tint, (from_a + to_a) * 0.5))?;
        fill_rr(dc, rect, radius, &fb);
    }
    let bd = make_brush(dc, with_alpha(tint, if tok.is_dark { 0.28 } else { 0.22 }))?;
    stroke_rr(dc, rect, radius, &bd, 0.9);
    Ok(())
}

/// Draws a soft tinted icon plate (matching v4's rounded art fallback tile).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_icon_plate(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    rect: Rect,
    radius: f32,
    icon_name: &str,
    icon_sz: f32,
    icon_col: Rgba,
    tok: &SemanticTokens,
) -> Result<()> {
    let plate_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 18)
        } else {
            Rgba::new(0, 0, 0, 12)
        },
    )?;
    fill_rr(dc, rect, radius, &plate_bg);
    let ib = as_brush(&make_brush(dc, icon_col)?)?;
    draw_catalog_icon(
        dc,
        factory,
        icon_name,
        rect.x + (rect.w - icon_sz) * 0.5,
        rect.y + (rect.h - icon_sz) * 0.5,
        icon_sz,
        &ib,
    );
    Ok(())
}

/// Draws decoded album art bitmap with alpha fade-in if available, else the coral→magenta tile.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_track_art_alpha(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    rect: Rect,
    radius: f32,
    icon_sz: f32,
    cache_key: &str,
    bytes: Option<&[u8]>,
    alpha: f32,
) -> Result<()> {
    if let Some(b) = bytes
        && let Some(bmp) = get_or_decode_bitmap(dc, cache_key, b)
    {
        if alpha < 0.995 {
            let _ = crate::ui::visuals::draw_gradient_art(dc, factory, rect, radius, icon_sz);
        }
        draw_rounded_bitmap_alpha(dc, &bmp, rect, radius, alpha);
        return Ok(());
    }
    crate::ui::visuals::draw_gradient_art(dc, factory, rect, radius, icon_sz)
}

pub(super) fn draw_track_art(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    rect: Rect,
    radius: f32,
    icon_sz: f32,
    cache_key: &str,
    bytes: Option<&[u8]>,
) -> Result<()> {
    draw_track_art_alpha(dc, factory, rect, radius, icon_sz, cache_key, bytes, 1.0)
}

/// Draws a crisp `+` add-to-queue glyph using Direct2D lines.
fn draw_plus_icon(dc: &ID2D1DeviceContext, cx: f32, cy: f32, half: f32, col: Rgba) -> Result<()> {
    let b = make_brush(dc, col)?;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: cx - half,
                Y: cy,
            },
            Vector2 {
                X: cx + half,
                Y: cy,
            },
            &b,
            1.5,
            None,
        );
        dc.DrawLine(
            Vector2 {
                X: cx,
                Y: cy - half,
            },
            Vector2 {
                X: cx,
                Y: cy + half,
            },
            &b,
            1.5,
            None,
        );
    }
    Ok(())
}

/// Computes the exact overlay height above the tabs when the user has typed a search query.
pub fn compute_search_overlay_height(state: &SharedMediaState) -> f32 {
    if state.search_query.trim().is_empty() {
        return 0.0;
    }
    let sug_n = state.search_suggestions.len().min(5);
    let local_n = state.search_local_hits.len().min(5);
    let yt_n = state.online_results.len().min(5);
    let mut h = 0.0f32;
    if sug_n > 0 && yt_n == 0 && !state.online_searching {
        h += 20.0 + sug_n as f32 * 28.0;
    }
    if local_n > 0 {
        h += 20.0 + local_n as f32 * (ROW_H + ROW_GAP);
    }
    if state.online_searching {
        h += 20.0 + 34.0;
    } else if yt_n > 0 {
        h += 20.0 + yt_n as f32 * (ROW_H + ROW_GAP);
    } else if state.online_status.is_some() {
        h += 20.0 + 32.0;
    }
    if h > 0.0 {
        h += 14.0;
    }
    h.min(340.0)
}

/// Single authoritative popup height calculation shared by window resize and rendering.
pub fn compute_media_popup_height(state: &SharedMediaState) -> f32 {
    let overlay_h = compute_search_overlay_height(state);
    let overlay_gap = if overlay_h > 0.0 {
        overlay_h + 10.0
    } else {
        0.0
    };
    // top pad(14) + search(36) + gap(10) + tabs(34) + gap(12)
    let base_y = 106.0 + overlay_gap;
    match state.active_tab {
        MediaTab::Player => {
            if !state.snapshot.has_session && !state.snapshot.is_loading {
                let hist_n = state.history.len().min(4);
                let hist_h = if hist_n > 0 {
                    26.0 + hist_n as f32 * (ROW_H + ROW_GAP)
                } else {
                    0.0
                };
                // Empty card(156) + secondary row(36) + recent + bottom pad(16)
                (base_y + 156.0 + 44.0 + hist_h + 16.0).min(680.0)
            } else {
                let sess_h = if !state.local_active && state.snapshot.sessions.len() >= 2 {
                    30.0
                } else {
                    0.0
                };
                let banner_h = if state.status_banner.is_some() {
                    if state.status_is_error { 40.0 } else { 32.0 }
                } else {
                    0.0
                };
                let bottom_h = if !state.local_active && !state.history.is_empty() {
                    26.0 + state.history.len().min(3) as f32 * (ROW_H + ROW_GAP) + 8.0
                } else {
                    42.0
                };
                // Hero(110) + gap(12) + seek(24) + gap(10) + transport(48) + gap(10) + bottom + pad(16)
                (base_y + sess_h + 110.0 + banner_h + 24.0 + 12.0 + 48.0 + 14.0 + bottom_h + 16.0)
                    .min(680.0)
            }
        }
        MediaTab::UpNext => (base_y + 340.0).min(640.0),
        MediaTab::Local => (base_y + 356.0).min(660.0),
    }
}

pub const MUSIC_SETUP_HEIGHT: f32 = 280.0;

/// Renders the only available Music surface until the managed player is verified.
#[allow(clippy::too_many_arguments)]
pub fn draw_music_setup(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    width: f32,
    setup: &crate::media::ytdlp::SetupStatus,
    hovered: Option<MediaAction>,
    tok: &SemanticTokens,
    animate: bool,
) -> Result<Vec<MediaHit>> {
    use crate::media::ytdlp::{SetupStage, SetupStatus};
    use std::sync::OnceLock;
    use std::time::Instant;

    static ANIMATION_START: OnceLock<Instant> = OnceLock::new();
    let elapsed = if animate {
        ANIMATION_START
            .get_or_init(Instant::now)
            .elapsed()
            .as_secs_f32()
    } else {
        0.0
    };
    let card = Rect::new(16.0, 16.0, width - 32.0, MUSIC_SETUP_HEIGHT - 32.0);
    let center = width * 0.5;
    draw_bento_card(dc, card, 20.0, false, tok)?;
    draw_v4_wash(dc, card, 20.0, tok.accent, 0.14, tok)?;
    let accent = make_brush(dc, tok.accent)?;
    let accent_ink = as_brush(&accent)?;
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let glow = (40.0 + 16.0 * (elapsed * 3.0).sin()) as u8;
    let icon_plate = make_brush(
        dc,
        Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, glow),
    )?;
    fill_rr(
        dc,
        Rect::new(center - 24.0, 37.0, 48.0, 48.0),
        16.0,
        &icon_plate,
    );
    draw_catalog_icon(
        dc,
        factory,
        "music_note",
        center - 11.0,
        50.0,
        22.0,
        &accent_ink,
    );
    let failed = matches!(setup, SetupStatus::Failed(_));
    let title = if failed {
        "Music Player setup failed"
    } else {
        "Installing Music Player..."
    };
    let label = |text: &mut TextRenderer,
                 line: &str,
                 y: f32,
                 size: f32,
                 bold: bool,
                 brush: &windows::Win32::Graphics::Direct2D::ID2D1Brush| {
        text.draw_text(
            dc,
            line,
            D2D_RECT_F {
                left: card.x + 12.0,
                top: y,
                right: card.right() - 12.0,
                bottom: y + size + 9.0,
            },
            brush,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: size,
                semibold: bold,
                centered: true,
            },
        )
    };
    label(text, title, 95.0, FONT_SUBHEAD + 2.0, true, &fg)?;

    if let SetupStatus::Failed(error) = setup {
        let style = TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: true,
        };
        let mut line = String::new();
        let mut y = 132.0;
        for word in error.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && text.measure_width(&candidate, style) > card.w - 24.0 {
                label(text, &line, y, FONT_CAPTION, false, &muted)?;
                line = word.to_owned();
                y += 15.0;
                if y >= 207.0 {
                    break;
                }
            } else {
                line = candidate;
            }
        }
        if y < 207.0 {
            label(text, &line, y, FONT_CAPTION, false, &muted)?;
        }
        let retry = Rect::new(center - 55.0, 218.0, 110.0, 30.0);
        let brush = make_brush(
            dc,
            if hovered == Some(MediaAction::RetryYtdlp) {
                mix_rgba(tok.accent, Rgba::new(255, 255, 255, 255), 0.18)
            } else {
                tok.accent
            },
        )?;
        fill_rr(dc, retry, 10.0, &brush);
        let ink = as_brush(&make_brush(dc, on_tint_ink(tok.accent))?)?;
        label(text, "Retry", 222.0, FONT_BODY, true, &ink)?;
        return Ok(vec![MediaHit {
            rect: retry,
            action: MediaAction::RetryYtdlp,
            cursor: CursorKind::Hand,
        }]);
    }

    let (message, progress) = match setup {
        SetupStatus::Installing(SetupStage::Downloading {
            bytes,
            total: Some(total),
        }) if *total > 0 => {
            let percent = bytes
                .saturating_mul(100)
                .checked_div(*total)
                .unwrap_or(0)
                .min(100);
            (
                format!("Downloading · {percent}%"),
                Some((*bytes as f32 / *total as f32).clamp(0.0, 1.0)),
            )
        }
        SetupStatus::Installing(SetupStage::Downloading { bytes, .. }) if *bytes > 0 => (
            format!(
                "Downloading · {:.1} MB received",
                *bytes as f64 / 1_000_000.0
            ),
            None,
        ),
        SetupStatus::Installing(SetupStage::Downloading { .. }) => {
            ("Connecting to GitHub…".into(), None)
        }
        SetupStatus::Installing(SetupStage::Checksum) => {
            ("Retrieving the official checksum…".into(), None)
        }
        SetupStatus::Installing(SetupStage::Verifying) => ("Verifying the download…".into(), None),
        SetupStatus::Installing(SetupStage::Retrying { attempt }) => {
            (format!("Reconnecting · attempt {attempt} of 3"), None)
        }
        _ => ("Checking the existing installation…".into(), None),
    };
    label(text, &message, 135.0, FONT_BODY, true, &fg)?;
    let track = Rect::new(card.x + 28.0, 174.0, card.w - 56.0, 6.0);
    let trough = make_brush(dc, Rgba::new(tok.fg.r, tok.fg.g, tok.fg.b, 26))?;
    fill_rr(dc, track, 3.0, &trough);
    let (x, w) = if let Some(progress) = progress {
        (track.x, track.w * progress)
    } else {
        let travel = 0.5 - 0.5 * (elapsed * 4.0).cos();
        (track.x + track.w * 0.74 * travel, track.w * 0.26)
    };
    if w > 0.0 {
        fill_rr(dc, Rect::new(x, track.y, w, track.h), 3.0, &accent);
    }
    label(
        text,
        "A one-time setup for this Windows account.",
        203.0,
        FONT_CAPTION,
        false,
        &muted,
    )?;
    label(
        text,
        "You can close Music while setup continues.",
        222.0,
        FONT_CAPTION,
        false,
        &muted,
    )?;
    Ok(Vec::new())
}

/// Renders the v4-inspired Media Player popup and returns prioritized hit-test targets.
#[allow(clippy::too_many_arguments)]
pub fn draw_media_popup(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    state: &SharedMediaState,
    hovered: Option<MediaAction>,
    tok: &SemanticTokens,
) -> Result<Vec<MediaHit>> {
    let mut hits = Vec::new();
    let pad = POPUP_PAD;
    let content_w = lw - pad * 2.0;
    let tint = tint_color(state, tok);
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let tint_b = as_brush(&make_brush(dc, tint)?)?;

    // Top pill-rounded search bar (`36 DIP`, `12 DIP` radius, v4 glass well feel).
    let search_r = Rect::new(pad, 14.0, content_w, 36.0);
    let search_bg = make_brush(
        dc,
        if state.search_focused {
            if tok.is_dark {
                Rgba::new(255, 255, 255, 24)
            } else {
                Rgba::new(255, 255, 255, 210)
            }
        } else if tok.is_dark {
            Rgba::new(255, 255, 255, 13)
        } else {
            Rgba::new(0, 0, 0, 11)
        },
    )?;
    fill_rr(dc, search_r, 12.0, &search_bg);
    if state.search_focused {
        let sbd = make_brush(dc, with_alpha(tint, 0.78))?;
        stroke_rr(dc, search_r, 12.0, &sbd, 1.3);
    } else if matches!(
        hovered,
        Some(MediaAction::FocusSearch | MediaAction::ClearSearch | MediaAction::SubmitSearch)
    ) {
        let sbd = make_brush(dc, tok.border_strong)?;
        stroke_rr(dc, search_r, 12.0, &sbd, 1.0);
    } else {
        let sbd = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, 16)
            } else {
                Rgba::new(0, 0, 0, 14)
            },
        )?;
        stroke_rr(dc, search_r, 12.0, &sbd, 0.85);
    }

    let has_query = !state.search_query.is_empty();
    let submit_r = Rect::new(search_r.right() - 32.0, search_r.y + 5.0, 26.0, 26.0);
    let clear_r = Rect::new(submit_r.x - 24.0, search_r.y + 7.0, 22.0, 22.0);
    let text_right = if has_query {
        clear_r.x - 4.0
    } else {
        submit_r.x - 4.0
    };

    if has_query {
        if hovered == Some(MediaAction::ClearSearch) {
            let hb = make_brush(dc, tok.control_hover)?;
            fill_rr(dc, clear_r, 11.0, &hb);
        }
        draw_catalog_icon(
            dc,
            factory,
            "close_x",
            clear_r.x + 6.0,
            clear_r.y + 6.0,
            10.0,
            if hovered == Some(MediaAction::ClearSearch) {
                &fg
            } else {
                &muted
            },
        );
        hits.push(MediaHit {
            rect: clear_r,
            action: MediaAction::ClearSearch,
            cursor: CursorKind::Hand,
        });
    }

    if hovered == Some(MediaAction::SubmitSearch) {
        let hb = make_brush(dc, with_alpha(tint, 0.22))?;
        fill_rr(dc, submit_r, 13.0, &hb);
    }
    draw_catalog_icon(
        dc,
        factory,
        "search",
        submit_r.x + 6.0,
        submit_r.y + 6.0,
        14.0,
        if state.search_focused || has_query || hovered == Some(MediaAction::SubmitSearch) {
            &tint_b
        } else {
            &muted
        },
    );
    hits.push(MediaHit {
        rect: submit_r,
        action: MediaAction::SubmitSearch,
        cursor: CursorKind::Hand,
    });

    if !state.search_edit_active {
        let search_txt = if !has_query {
            "Search YouTube Music or local folder…"
        } else {
            state.search_query.as_str()
        };
        text.draw_text(
            dc,
            search_txt,
            D2D_RECT_F {
                left: search_r.x + 14.0,
                top: search_r.y,
                right: text_right,
                bottom: search_r.bottom(),
            },
            if !has_query { &muted } else { &fg },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: false,
                centered: false,
            },
        )?;
        if state.search_focused {
            let tw = if !has_query {
                0.0
            } else {
                text.measure_width(
                    state.search_query.as_str(),
                    TextStyle {
                        family: DEFAULT_FONT_FAMILY,
                        size_dip: FONT_BODY,
                        semibold: false,
                        centered: false,
                    },
                )
            };
            let cx = (search_r.x + 14.0 + tw).min(text_right - 2.0);
            let caret_b = make_brush(dc, tint)?;
            unsafe {
                dc.DrawLine(
                    Vector2 {
                        X: cx,
                        Y: search_r.y + 9.0,
                    },
                    Vector2 {
                        X: cx,
                        Y: search_r.bottom() - 9.0,
                    },
                    &caret_b,
                    1.5,
                    None,
                );
            }
        }
    }
    hits.push(MediaHit {
        rect: Rect::new(
            search_r.x,
            search_r.y,
            text_right - search_r.x + 4.0,
            search_r.h,
        ),
        action: MediaAction::FocusSearch,
        cursor: CursorKind::IBeam,
    });

    // Animated linear-gradient shimmer sweep during online YouTube search.
    if state.online_searching {
        let bar_y = search_r.bottom() + 2.5;
        let track_b = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, 18)
            } else {
                Rgba::new(0, 0, 0, 14)
            },
        )?;
        fill_rr(
            dc,
            Rect::new(pad + 6.0, bar_y, content_w - 12.0, 2.5),
            1.25,
            &track_b,
        );
        let seg_w = content_w * 0.38;
        let phase = state.anim.shimmer_phase.rem_euclid(1.0);
        let sx = pad + (content_w - seg_w) * phase;
        let (ar, ag, ab, _) = tint.to_d2d();
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: D2D1_COLOR_F {
                    r: ar,
                    g: ag,
                    b: ab,
                    a: 0.0,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 0.5,
                color: D2D1_COLOR_F {
                    r: ar,
                    g: ag,
                    b: ab,
                    a: 1.0,
                },
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: D2D1_COLOR_F {
                    r: ar,
                    g: ag,
                    b: ab,
                    a: 0.0,
                },
            },
        ];
        if let Ok(gsc) = unsafe {
            windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateGradientStopCollection(
                dc,
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )
        } && let Ok(grad) = unsafe {
            dc.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2 { X: sx, Y: bar_y },
                    endPoint: Vector2 {
                        X: sx + seg_w,
                        Y: bar_y,
                    },
                },
                None,
                &gsc,
            )
        } {
            unsafe {
                dc.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: sx,
                            top: bar_y,
                            right: sx + seg_w,
                            bottom: bar_y + 2.5,
                        },
                        radiusX: 1.25,
                        radiusY: 1.25,
                    },
                    &grad,
                );
            }
        }
    }

    // Search results overlay ABOVE tabs (`SUGGESTIONS` + `LOCAL LIBRARY` + `YOUTUBE`).
    let mut tabs_y = search_r.bottom() + 10.0;
    let overlay_h = compute_search_overlay_height(state);
    if overlay_h > 0.0 {
        let ov_r = Rect::new(pad, search_r.bottom() + 6.0, content_w, overlay_h);
        draw_search_overlay(dc, factory, text, ov_r, state, hovered, tok, &mut hits)?;
        tabs_y = ov_r.bottom() + 10.0;
    }

    // v4 Segmented 3-tab bar: Player | Up Next (N) | Local with damped-spring pill indicator.
    let tabs_r = Rect::new(pad, tabs_y, content_w, 34.0);
    let tab_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 13)
        } else {
            Rgba::new(0, 0, 0, 12)
        },
    )?;
    fill_rr(dc, tabs_r, 12.0, &tab_bg);
    let tab_bd = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 14)
        } else {
            Rgba::new(0, 0, 0, 12)
        },
    )?;
    stroke_rr(dc, tabs_r, 12.0, &tab_bd, 0.8);

    let tw = (tabs_r.w - 6.0) / 3.0;
    let slide_idx = state.anim.tab_indicator_pos.clamp(-0.08, 2.08);
    let sel_r = Rect::new(
        tabs_r.x + 3.0 + slide_idx * tw,
        tabs_r.y + 3.0,
        tw,
        tabs_r.h - 6.0,
    );
    let sel_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 42)
        } else {
            Rgba::new(255, 255, 255, 240)
        },
    )?;
    fill_rr(dc, sel_r, 9.5, &sel_b);
    let sel_rim = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 36)
        } else {
            Rgba::new(0, 0, 0, 16)
        },
    )?;
    stroke_rr(dc, sel_r, 9.5, &sel_rim, 0.75);

    let q_label = if state.queue.items().is_empty() {
        "Up Next".to_owned()
    } else {
        format!("Up Next ({})", state.queue.items().len())
    };
    let tab_defs = [
        (
            0,
            MediaTab::Player,
            "Player".to_owned(),
            MediaAction::TabPlayer,
        ),
        (1, MediaTab::UpNext, q_label, MediaAction::TabUpNext),
        (
            2,
            MediaTab::Local,
            "Local".to_owned(),
            MediaAction::TabLocal,
        ),
    ];
    for (idx, tab, label, act) in tab_defs {
        let tr = Rect::new(
            tabs_r.x + 3.0 + idx as f32 * tw,
            tabs_r.y + 3.0,
            tw,
            tabs_r.h - 6.0,
        );
        let selected = state.active_tab == tab;
        text.draw_text(
            dc,
            &label,
            D2D_RECT_F {
                left: tr.x,
                top: tr.y,
                right: tr.right(),
                bottom: tr.bottom(),
            },
            if selected || hovered == Some(act) {
                &fg
            } else {
                &muted
            },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: selected,
                centered: true,
            },
        )?;
        hits.push(MediaHit {
            rect: tr,
            action: act,
            cursor: CursorKind::Hand,
        });
    }

    // Tab body with v4-style clipped directional horizontal slide transition.
    let content_top = tabs_r.bottom() + 12.0;
    let clip_r = Rect::new(
        0.0,
        content_top - 4.0,
        lw,
        (lh - content_top + 4.0).max(1.0),
    );
    let slide_x = state.anim.tab_slide_offset_x();
    let xform = Matrix3x2 {
        M11: 1.0,
        M12: 0.0,
        M21: 0.0,
        M22: 1.0,
        M31: slide_x,
        M32: 0.0,
    };
    with_axis_clip(dc, clip_r, |dc| {
        with_transform(dc, xform, |dc| match state.active_tab {
            MediaTab::Player => draw_player_tab(
                dc,
                factory,
                text,
                pad,
                content_top,
                content_w,
                lh,
                state,
                hovered,
                tok,
                &mut hits,
            ),
            MediaTab::UpNext => draw_up_next_tab(
                dc,
                factory,
                text,
                pad,
                content_top,
                content_w,
                lh,
                state,
                hovered,
                tok,
                &mut hits,
            ),
            MediaTab::Local => draw_local_tab(
                dc,
                factory,
                text,
                pad,
                content_top,
                content_w,
                lh,
                state,
                hovered,
                tok,
                &mut hits,
            ),
        })
    })?;

    Ok(hits)
}

#[allow(clippy::too_many_arguments)]
fn draw_search_overlay(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    rect: Rect,
    state: &SharedMediaState,
    hovered: Option<MediaAction>,
    tok: &SemanticTokens,
    hits: &mut Vec<MediaHit>,
) -> Result<()> {
    draw_bento_card(dc, rect, 14.0, false, tok)?;
    let tint = tint_color(state, tok);
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let tint_b = as_brush(&make_brush(dc, tint)?)?;
    let mut y = rect.y + 8.0;
    let max_y = rect.bottom() - 8.0;

    if !state.search_suggestions.is_empty()
        && state.online_results.is_empty()
        && !state.online_searching
        && y + 18.0 <= max_y
    {
        text.draw_text(
            dc,
            "SUGGESTIONS",
            D2D_RECT_F {
                left: rect.x + 12.0,
                top: y,
                right: rect.right() - 12.0,
                bottom: y + 16.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 1.0,
                semibold: true,
                centered: false,
            },
        )?;
        y += 20.0;
        for (idx, sug) in state.search_suggestions.iter().take(5).enumerate() {
            if y + 26.0 > max_y {
                break;
            }
            let rr = Rect::new(rect.x + 6.0, y, rect.w - 12.0, 26.0);
            let act = MediaAction::PickSuggestion(idx);
            let is_sel = state.suggest_selected == Some(idx);
            if is_sel || hovered == Some(act) {
                let hb = make_brush(
                    dc,
                    if is_sel {
                        with_alpha(tint, 0.20)
                    } else {
                        tok.control_hover
                    },
                )?;
                fill_rr(dc, rr, 8.0, &hb);
            }
            draw_catalog_icon(
                dc,
                factory,
                "search",
                rr.x + 9.0,
                rr.y + 7.0,
                12.0,
                if is_sel || hovered == Some(act) {
                    &tint_b
                } else {
                    &muted
                },
            );
            text.draw_text(
                dc,
                &truncate_chars(sug, 44),
                D2D_RECT_F {
                    left: rr.x + 28.0,
                    top: rr.y,
                    right: rr.right() - 10.0,
                    bottom: rr.bottom(),
                },
                if is_sel { &fg } else { &muted },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY - 0.5,
                    semibold: is_sel,
                    centered: false,
                },
            )?;
            hits.push(MediaHit {
                rect: rr,
                action: act,
                cursor: CursorKind::Hand,
            });
            y += 28.0;
        }
    }

    let local_hits: &[TrackInfo] = &state.search_local_hits;
    if !local_hits.is_empty() && y + 18.0 <= max_y {
        text.draw_text(
            dc,
            "LOCAL LIBRARY",
            D2D_RECT_F {
                left: rect.x + 12.0,
                top: y,
                right: rect.right() - 12.0,
                bottom: y + 16.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 1.0,
                semibold: true,
                centered: false,
            },
        )?;
        y += 20.0;
        for (idx, tr) in local_hits.iter().take(5).enumerate() {
            if y + ROW_H > max_y {
                break;
            }
            let rr = Rect::new(rect.x + 6.0, y, rect.w - 12.0, ROW_H);
            draw_search_row(
                dc,
                factory,
                text,
                rr,
                tr,
                None,
                1.0,
                state.anim.is_queued_flash_active(&tr.reference),
                state.current_track_ref.as_deref() == Some(tr.reference.as_str()),
                tint,
                MediaAction::PlaySearchLocalIndex(idx),
                MediaAction::QueueLocalIndex(idx),
                hovered,
                tok,
                &fg,
                &muted,
                &tint_b,
                hits,
            )?;
            y += ROW_H + ROW_GAP;
        }
    }

    if (state.online_searching || !state.online_results.is_empty() || state.online_status.is_some())
        && y + 18.0 <= max_y
    {
        text.draw_text(
            dc,
            "YOUTUBE MUSIC",
            D2D_RECT_F {
                left: rect.x + 12.0,
                top: y,
                right: rect.right() - 12.0,
                bottom: y + 16.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 1.0,
                semibold: true,
                centered: false,
            },
        )?;
        y += 20.0;
        if state.online_searching {
            text.draw_text(
                dc,
                "Finding the best matches…",
                D2D_RECT_F {
                    left: rect.x + 12.0,
                    top: y,
                    right: rect.right() - 12.0,
                    bottom: (y + 28.0).min(max_y),
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: false,
                    centered: false,
                },
            )?;
        } else if state.online_results.is_empty() {
            if let Some(msg) = state.online_status.as_deref() {
                text.draw_text(
                    dc,
                    &truncate_chars(msg, 60),
                    D2D_RECT_F {
                        left: rect.x + 12.0,
                        top: y,
                        right: rect.right() - 12.0,
                        bottom: (y + 28.0).min(max_y),
                    },
                    &muted,
                    TextStyle {
                        family: DEFAULT_FONT_FAMILY,
                        size_dip: FONT_CAPTION,
                        semibold: false,
                        centered: false,
                    },
                )?;
            }
        } else {
            for (idx, tr) in state.online_results.iter().take(5).enumerate() {
                if y + ROW_H > max_y {
                    break;
                }
                let rr = Rect::new(rect.x + 6.0, y, rect.w - 12.0, ROW_H);
                let thumb = state.result_thumbs.get(&tr.thumb_url).map(|a| a.as_ref());
                let alpha = state.anim.thumb_alpha(&tr.thumb_url);
                let flashed = state.anim.is_queued_flash_active(&tr.reference);
                draw_search_row(
                    dc,
                    factory,
                    text,
                    rr,
                    tr,
                    thumb,
                    alpha,
                    flashed,
                    state.current_track_ref.as_deref() == Some(tr.reference.as_str()),
                    tint,
                    MediaAction::PlayOnlineIndex(idx),
                    MediaAction::QueueOnlineIndex(idx),
                    hovered,
                    tok,
                    &fg,
                    &muted,
                    &tint_b,
                    hits,
                )?;
                y += ROW_H + ROW_GAP;
            }
        }
    }
    Ok(())
}

/// v4-style individual rounded track row card (`34×34` rounded art, `wash()` active highlight).
#[allow(clippy::too_many_arguments)]
fn draw_search_row(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    rr: Rect,
    tr: &TrackInfo,
    thumb: Option<&[u8]>,
    thumb_alpha: f32,
    queued_flash: bool,
    is_current: bool,
    tint: Rgba,
    play_act: MediaAction,
    queue_act: MediaAction,
    hovered: Option<MediaAction>,
    tok: &SemanticTokens,
    fg: &windows::Win32::Graphics::Direct2D::ID2D1Brush,
    muted: &windows::Win32::Graphics::Direct2D::ID2D1Brush,
    tint_b: &windows::Win32::Graphics::Direct2D::ID2D1Brush,
    hits: &mut Vec<MediaHit>,
) -> Result<()> {
    let is_hov = hovered == Some(play_act) || hovered == Some(queue_act);
    if is_current {
        draw_v4_wash(dc, rr, 11.0, tint, 0.10, tok)?;
    } else {
        draw_bento_card(dc, rr, 11.0, is_hov, tok)?;
    }

    let art_r = Rect::new(rr.x + 7.0, rr.y + (rr.h - 34.0) * 0.5, 34.0, 34.0);
    if tr.source == TrackSource::Local && thumb.is_none() {
        draw_icon_plate(
            dc,
            factory,
            art_r,
            8.0,
            "folder",
            15.0,
            if is_current { tint } else { tok.fg_muted },
            tok,
        )?;
    } else {
        draw_track_art_alpha(
            dc,
            factory,
            art_r,
            8.0,
            13.0,
            &tr.reference,
            thumb,
            thumb_alpha,
        )?;
    }

    let add_r = Rect::new(rr.right() - 32.0, rr.y + (rr.h - 26.0) * 0.5, 26.0, 26.0);
    if queued_flash {
        let ok_bg = make_brush(dc, Rgba::new(0x30, 0xD1, 0x58, 56))?;
        fill_rr(dc, add_r, 13.0, &ok_bg);
        let ok_b = as_brush(&make_brush(dc, Rgba::new(0x30, 0xD1, 0x58, 255))?)?;
        draw_catalog_icon(
            dc,
            factory,
            "check",
            add_r.x + 7.0,
            add_r.y + 7.0,
            12.0,
            &ok_b,
        );
    } else {
        if hovered == Some(queue_act) {
            let hb = make_brush(dc, with_alpha(tint, 0.20))?;
            fill_rr(dc, add_r, 13.0, &hb);
        }
        draw_plus_icon(
            dc,
            add_r.x + add_r.w * 0.5,
            add_r.y + add_r.h * 0.5,
            4.5,
            if hovered == Some(queue_act) {
                tint
            } else {
                tok.fg_muted
            },
        )?;
    }
    hits.push(MediaHit {
        rect: add_r,
        action: queue_act,
        cursor: CursorKind::Hand,
    });

    let meta_txt = if tr.source == TrackSource::Local {
        "Local".to_owned()
    } else if tr.duration_sec > 0.0 {
        format_duration(tr.duration_sec)
    } else {
        String::new()
    };
    let meta_reserve = if meta_txt.is_empty() { 38.0 } else { 76.0 };
    text.draw_text(
        dc,
        &truncate_chars(&tr.title, 34),
        D2D_RECT_F {
            left: art_r.right() + 10.0,
            top: rr.y + 7.0,
            right: rr.right() - meta_reserve,
            bottom: rr.y + 25.0,
        },
        if is_current { tint_b } else { fg },
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: is_current,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &truncate_chars(&tr.artist, 32),
        D2D_RECT_F {
            left: art_r.right() + 10.0,
            top: rr.y + 25.0,
            right: rr.right() - meta_reserve,
            bottom: rr.y + 41.0,
        },
        muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;
    if !meta_txt.is_empty() {
        text.draw_text(
            dc,
            &meta_txt,
            D2D_RECT_F {
                left: rr.right() - 74.0,
                top: rr.y,
                right: add_r.x - 4.0,
                bottom: rr.bottom(),
            },
            muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: true,
            },
        )?;
    }
    hits.push(MediaHit {
        rect: rr,
        action: play_act,
        cursor: CursorKind::Hand,
    });
    Ok(())
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    crate::ui::layout::elide_text(s, max_chars)
}

mod local_tab;
mod player_tab;
mod up_next_tab;

use local_tab::draw_local_tab;
use player_tab::draw_player_tab;
use up_next_tab::draw_up_next_tab;

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_track(title: &str, src: TrackSource) -> TrackInfo {
        TrackInfo {
            source: src,
            title: title.to_owned(),
            artist: "Artist".to_owned(),
            reference: format!("https://www.youtube.com/watch?v={title:0>11}"),
            duration_sec: 180.0,
            thumb_url: String::new(),
        }
    }

    #[test]
    fn media_popup_height_expands_for_overlay_history_and_banners() {
        let mut s = SharedMediaState::default();
        let h_idle = compute_media_popup_height(&s);
        assert!((290.0..=360.0).contains(&h_idle));

        s.history.push(mk_track("rec1", TrackSource::YouTube));
        let h_hist = compute_media_popup_height(&s);
        assert!(h_hist > h_idle);

        s.search_query = "lofi".to_owned();
        s.search_local_hits
            .push(mk_track("loc1", TrackSource::Local));
        s.online_results.push(mk_track("yt1", TrackSource::YouTube));
        let ov = compute_search_overlay_height(&s);
        assert!(ov > 110.0 && ov <= 340.0);
        assert!(compute_media_popup_height(&s) > h_hist);

        s.search_query.clear();
        s.snapshot.has_session = true;
        s.local_active = true;
        let h_active = compute_media_popup_height(&s);
        s.status_banner = Some("Stream failed".to_owned());
        s.status_is_error = true;
        assert!(compute_media_popup_height(&s) > h_active);
    }
}
