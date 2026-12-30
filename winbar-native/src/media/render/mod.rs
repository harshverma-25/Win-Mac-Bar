//! Exact WinBar V2 Direct2D renderer for the Media Player popup (`360 DIP`, `Player` / `Up Next` / `Local`).
//!
//! - Exact V2 cursor hints (`IBeam` on search text, `Hand` on buttons/tabs/rows/sliders, `Arrow` on bg).
//! - Search results overlay above tabs (`LOCAL LIBRARY` + `YOUTUBE` with `26×26` rounded art & `+` queue).
//! - Active `Player` tab enforces ONE fixed `84 DIP` hero card across loading, buffering,
//!   paused, and playing states (zero vertical jumping).

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, ID2D1DeviceContext, ID2D1Factory1};
use windows_numerics::Vector2;

use crate::error::Result;
use crate::media::art::{draw_rounded_bitmap_alpha, get_or_decode_bitmap};
use crate::media::library::filter_tracks;
use crate::media::{
    MediaTab, RepeatMode, SharedMediaState, TrackInfo, TrackSource, format_duration,
};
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
/// Sleep timer option labels matching V2.
pub const SLEEP_LABELS: &[&str] = &["Off", "15m", "30m", "60m", "End"];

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
        h += 18.0 + sug_n as f32 * 26.0;
    }
    if local_n > 0 {
        h += 18.0 + local_n as f32 * 36.0;
    }
    if state.online_searching {
        h += 18.0 + 30.0;
    } else if yt_n > 0 {
        h += 18.0 + yt_n as f32 * 36.0;
    } else if state.online_status.is_some() {
        h += 18.0 + 28.0;
    }
    if h > 0.0 {
        h += 14.0;
    }
    h.min(310.0)
}

/// Single authoritative popup height calculation shared by window resize and rendering.
pub fn compute_media_popup_height(state: &SharedMediaState) -> f32 {
    let overlay_h = compute_search_overlay_height(state);
    let overlay_gap = if overlay_h > 0.0 {
        overlay_h + 8.0
    } else {
        0.0
    };
    let base_y = 94.0 + overlay_gap;
    match state.active_tab {
        MediaTab::Player => {
            if !state.snapshot.has_session && !state.snapshot.is_loading {
                let hist_n = state.history.len().min(4);
                let hist_h = if hist_n > 0 {
                    24.0 + hist_n as f32 * 38.0
                } else {
                    0.0
                };
                (base_y + 132.0 + 48.0 + hist_h + 12.0).min(640.0)
            } else {
                let sess_h = if !state.local_active && state.snapshot.sessions.len() >= 2 {
                    28.0
                } else {
                    0.0
                };
                let banner_h = if state.status_banner.is_some() {
                    if state.status_is_error { 38.0 } else { 30.0 }
                } else {
                    0.0
                };
                let bottom_h = if !state.local_active && !state.history.is_empty() {
                    24.0 + state.history.len().min(3) as f32 * 36.0 + 8.0
                } else {
                    42.0
                };
                // Hero(84) + seek(36) + transport(64) + bottom(42 or recent switch)
                (base_y + sess_h + 84.0 + banner_h + 36.0 + 64.0 + bottom_h + 12.0).min(660.0)
            }
        }
        MediaTab::UpNext => (base_y + 300.0).min(620.0),
        MediaTab::Local => (base_y + 318.0).min(640.0),
    }
}

fn draw_bento_card(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    radius: f32,
    hovered: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let bg = if tok.is_dark {
        if hovered {
            Rgba::new(255, 255, 255, 18)
        } else {
            Rgba::new(255, 255, 255, 8)
        }
    } else if hovered {
        Rgba::new(255, 255, 255, 160)
    } else {
        Rgba::new(255, 255, 255, 96)
    };
    let bd = if hovered {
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
            1.4,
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
            1.4,
            None,
        );
    }
    Ok(())
}

/// Renders the Media Player popup and returns prioritized hit-test targets with `CursorKind`.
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
    let pad = 12.0;
    let content_w = lw - pad * 2.0;
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;

    // Top search bar pill (matches V2 media_popup.py with separate text/clear/search zones).
    let search_r = Rect::new(pad, 12.0, content_w, 34.0);
    let search_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 16)
        } else {
            Rgba::new(0, 0, 0, 12)
        },
    )?;
    fill_rr(dc, search_r, 8.0, &search_bg);
    if state.search_focused {
        let sbd = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 200))?;
        stroke_rr(dc, search_r, 8.0, &sbd, 1.25);
    } else if matches!(
        hovered,
        Some(MediaAction::FocusSearch | MediaAction::ClearSearch | MediaAction::SubmitSearch)
    ) {
        let sbd = make_brush(dc, tok.border_subtle)?;
        stroke_rr(dc, search_r, 8.0, &sbd, 1.0);
    }

    let has_query = !state.search_query.is_empty();
    let submit_r = Rect::new(search_r.right() - 30.0, search_r.y + 4.0, 26.0, 26.0);
    let clear_r = Rect::new(submit_r.x - 22.0, search_r.y + 6.0, 22.0, 22.0);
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
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, submit_r, 13.0, &hb);
    }
    let search_accent = as_brush(&make_brush(dc, tok.accent)?)?;
    draw_catalog_icon(
        dc,
        factory,
        "search",
        submit_r.x + 6.0,
        submit_r.y + 6.0,
        14.0,
        if state.search_focused || has_query || hovered == Some(MediaAction::SubmitSearch) {
            &search_accent
        } else {
            &fg
        },
    );
    hits.push(MediaHit {
        rect: submit_r,
        action: MediaAction::SubmitSearch,
        cursor: CursorKind::Hand,
    });

    if !state.search_edit_active {
        let search_txt = if !has_query {
            "Search YouTube or your Music folder…"
        } else {
            state.search_query.as_str()
        };
        text.draw_text(
            dc,
            search_txt,
            D2D_RECT_F {
                left: search_r.x + 12.0,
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
            let cx = (search_r.x + 12.0 + tw).min(text_right - 2.0);
            let caret_b = make_brush(dc, tok.accent)?;
            unsafe {
                dc.DrawLine(
                    Vector2 {
                        X: cx,
                        Y: search_r.y + 8.0,
                    },
                    Vector2 {
                        X: cx,
                        Y: search_r.bottom() - 8.0,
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
        let bar_y = search_r.bottom() + 2.0;
        let track_b = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, 18)
            } else {
                Rgba::new(0, 0, 0, 16)
            },
        )?;
        fill_rr(dc, Rect::new(pad, bar_y, content_w, 2.5), 1.25, &track_b);
        let seg_w = content_w * 0.40;
        let phase = state.anim.shimmer_phase.rem_euclid(1.0);
        let sx = pad + (content_w - seg_w) * phase;
        let (ar, ag, ab, _) = tok.accent.to_d2d();
        let stops = [
            windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                position: 0.0,
                color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                    r: ar,
                    g: ag,
                    b: ab,
                    a: 0.0,
                },
            },
            windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                position: 0.5,
                color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                    r: ar,
                    g: ag,
                    b: ab,
                    a: 1.0,
                },
            },
            windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                position: 1.0,
                color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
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
                windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
                windows::Win32::Graphics::Direct2D::D2D1_EXTEND_MODE_CLAMP,
            )
        } && let Ok(grad) = unsafe {
            dc.CreateLinearGradientBrush(
                &windows::Win32::Graphics::Direct2D::D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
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
                    &windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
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

    // Search results overlay ABOVE tabs (`LOCAL LIBRARY` + `YOUTUBE`).
    let mut tabs_y = 55.0;
    let overlay_h = compute_search_overlay_height(state);
    if overlay_h > 0.0 {
        let ov_r = Rect::new(pad, 52.0, content_w, overlay_h);
        draw_search_overlay(dc, factory, text, ov_r, state, hovered, tok, &mut hits)?;
        tabs_y = ov_r.bottom() + 8.0;
    }

    // Segmented 3-tab bar: Player | Up Next | Local.
    let tabs_r = Rect::new(pad, tabs_y, content_w, 28.0);
    let tab_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 12)
        } else {
            Rgba::new(0, 0, 0, 10)
        },
    )?;
    fill_rr(dc, tabs_r, 7.0, &tab_bg);
    // Sliding segmented 3-tab indicator pill: Player | Up Next | Local.
    let tw = tabs_r.w / 3.0;
    let slide_idx = state.anim.tab_indicator_pos.clamp(0.0, 2.0);
    let sel_r = Rect::new(
        tabs_r.x + slide_idx * tw + 2.0,
        tabs_r.y + 2.0,
        tw - 4.0,
        tabs_r.h - 4.0,
    );
    let sel_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 52)
        } else {
            Rgba::new(255, 255, 255, 235)
        },
    )?;
    fill_rr(dc, sel_r, 5.5, &sel_b);
    let tab_defs = [
        (0, MediaTab::Player, "Player", MediaAction::TabPlayer),
        (1, MediaTab::UpNext, "Up Next", MediaAction::TabUpNext),
        (2, MediaTab::Local, "Local", MediaAction::TabLocal),
    ];
    for (idx, tab, label, act) in tab_defs {
        let tr = Rect::new(
            tabs_r.x + idx as f32 * tw + 2.0,
            tabs_r.y + 2.0,
            tw - 4.0,
            tabs_r.h - 4.0,
        );
        let selected = state.active_tab == tab;
        text.draw_text(
            dc,
            label,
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
                size_dip: FONT_BODY - 0.5,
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

    let content_top = tabs_r.bottom() + 11.0;
    match state.active_tab {
        MediaTab::Player => {
            draw_player_tab(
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
            )?;
        }
        MediaTab::UpNext => {
            draw_up_next_tab(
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
            )?;
        }
        MediaTab::Local => {
            draw_local_tab(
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
            )?;
        }
    }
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
    draw_bento_card(dc, rect, 12.0, false, tok)?;
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let accent_b = as_brush(&make_brush(dc, tok.accent)?)?;
    let mut y = rect.y + 6.0;
    let max_y = rect.bottom() - 6.0;

    // Live YouTube autocomplete suggestions (shown while typing, before submitting search).
    if !state.search_suggestions.is_empty()
        && state.online_results.is_empty()
        && !state.online_searching
        && y + 18.0 <= max_y
    {
        text.draw_text(
            dc,
            "SUGGESTIONS",
            D2D_RECT_F {
                left: rect.x + 10.0,
                top: y,
                right: rect.right() - 10.0,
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
        y += 18.0;
        for (idx, sug) in state.search_suggestions.iter().take(5).enumerate() {
            if y + 24.0 > max_y {
                break;
            }
            let rr = Rect::new(rect.x + 6.0, y, rect.w - 12.0, 24.0);
            let act = MediaAction::PickSuggestion(idx);
            let is_sel = state.suggest_selected == Some(idx);
            if is_sel || hovered == Some(act) {
                let hb = make_brush(
                    dc,
                    if is_sel {
                        Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 46)
                    } else {
                        tok.control_hover
                    },
                )?;
                fill_rr(dc, rr, 6.0, &hb);
            }
            draw_catalog_icon(
                dc,
                factory,
                "search",
                rr.x + 8.0,
                rr.y + 6.0,
                12.0,
                if is_sel || hovered == Some(act) {
                    &accent_b
                } else {
                    &muted
                },
            );
            text.draw_text(
                dc,
                &truncate_chars(sug, 40),
                D2D_RECT_F {
                    left: rr.x + 26.0,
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
            y += 26.0;
        }
    }

    let local_hits: &[TrackInfo] = &state.search_local_hits;
    if !local_hits.is_empty() && y + 18.0 <= max_y {
        text.draw_text(
            dc,
            "LOCAL LIBRARY",
            D2D_RECT_F {
                left: rect.x + 10.0,
                top: y,
                right: rect.right() - 10.0,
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
        y += 18.0;
        for (idx, tr) in local_hits.iter().take(5).enumerate() {
            if y + 34.0 > max_y {
                break;
            }
            let rr = Rect::new(rect.x + 6.0, y, rect.w - 12.0, 34.0);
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
                MediaAction::PlaySearchLocalIndex(idx),
                MediaAction::QueueLocalIndex(idx),
                hovered,
                tok,
                &fg,
                &muted,
                &accent_b,
                hits,
            )?;
            y += 36.0;
        }
    }

    if (state.online_searching || !state.online_results.is_empty() || state.online_status.is_some())
        && y + 18.0 <= max_y
    {
        text.draw_text(
            dc,
            "YOUTUBE",
            D2D_RECT_F {
                left: rect.x + 10.0,
                top: y,
                right: rect.right() - 10.0,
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
        y += 18.0;
        if state.online_searching {
            text.draw_text(
                dc,
                "Searching YouTube…",
                D2D_RECT_F {
                    left: rect.x + 12.0,
                    top: y,
                    right: rect.right() - 12.0,
                    bottom: (y + 26.0).min(max_y),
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
                    &truncate_chars(msg, 56),
                    D2D_RECT_F {
                        left: rect.x + 12.0,
                        top: y,
                        right: rect.right() - 12.0,
                        bottom: (y + 26.0).min(max_y),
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
                if y + 34.0 > max_y {
                    break;
                }
                let rr = Rect::new(rect.x + 6.0, y, rect.w - 12.0, 34.0);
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
                    MediaAction::PlayOnlineIndex(idx),
                    MediaAction::QueueOnlineIndex(idx),
                    hovered,
                    tok,
                    &fg,
                    &muted,
                    &accent_b,
                    hits,
                )?;
                y += 36.0;
            }
        }
    }
    Ok(())
}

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
    play_act: MediaAction,
    queue_act: MediaAction,
    hovered: Option<MediaAction>,
    tok: &SemanticTokens,
    fg: &windows::Win32::Graphics::Direct2D::ID2D1Brush,
    muted: &windows::Win32::Graphics::Direct2D::ID2D1Brush,
    accent_b: &windows::Win32::Graphics::Direct2D::ID2D1Brush,
    hits: &mut Vec<MediaHit>,
) -> Result<()> {
    if is_current {
        let ab = make_brush(
            dc,
            Rgba::new(
                tok.accent.r,
                tok.accent.g,
                tok.accent.b,
                if tok.is_dark { 38 } else { 28 },
            ),
        )?;
        fill_rr(dc, rr, 7.0, &ab);
    } else if hovered == Some(play_act) || hovered == Some(queue_act) {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, rr, 7.0, &hb);
    }
    let art_r = Rect::new(rr.x + 4.0, rr.y + 4.0, 26.0, 26.0);
    draw_track_art_alpha(
        dc,
        factory,
        art_r,
        6.0,
        11.0,
        &tr.reference,
        thumb,
        thumb_alpha,
    )?;

    let add_r = Rect::new(rr.right() - 26.0, rr.y + 5.0, 24.0, 24.0);
    if queued_flash {
        let ok_bg = make_brush(dc, Rgba::new(0x30, 0xD1, 0x58, 56))?;
        fill_rr(dc, add_r, 12.0, &ok_bg);
        let ok_b = as_brush(&make_brush(dc, Rgba::new(0x30, 0xD1, 0x58, 255))?)?;
        draw_catalog_icon(
            dc,
            factory,
            "check",
            add_r.x + 6.0,
            add_r.y + 6.0,
            12.0,
            &ok_b,
        );
    } else {
        if hovered == Some(queue_act) {
            let hb = make_brush(dc, tok.control_hover)?;
            fill_rr(dc, add_r, 12.0, &hb);
        }
        draw_plus_icon(
            dc,
            add_r.x + add_r.w * 0.5,
            add_r.y + add_r.h * 0.5,
            4.5,
            if hovered == Some(queue_act) {
                tok.accent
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
    let meta_reserve = if meta_txt.is_empty() { 30.0 } else { 64.0 };
    text.draw_text(
        dc,
        &truncate_chars(&tr.title, 28),
        D2D_RECT_F {
            left: art_r.right() + 8.0,
            top: rr.y + 2.0,
            right: rr.right() - meta_reserve,
            bottom: rr.y + 18.0,
        },
        if is_current { accent_b } else { fg },
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY - 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &truncate_chars(&tr.artist, 26),
        D2D_RECT_F {
            left: art_r.right() + 8.0,
            top: rr.y + 17.0,
            right: rr.right() - meta_reserve,
            bottom: rr.y + 32.0,
        },
        muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.5,
            semibold: false,
            centered: false,
        },
    )?;
    if !meta_txt.is_empty() {
        text.draw_text(
            dc,
            &meta_txt,
            D2D_RECT_F {
                left: rr.right() - 62.0,
                top: rr.y,
                right: add_r.x - 2.0,
                bottom: rr.bottom(),
            },
            muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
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
        assert!((270.0..=340.0).contains(&h_idle));

        s.history.push(mk_track("rec1", TrackSource::YouTube));
        let h_hist = compute_media_popup_height(&s);
        assert!(h_hist > h_idle);

        s.search_query = "lofi".to_owned();
        s.search_local_hits
            .push(mk_track("loc1", TrackSource::Local));
        s.online_results.push(mk_track("yt1", TrackSource::YouTube));
        let ov = compute_search_overlay_height(&s);
        assert!(ov > 90.0 && ov <= 280.0);
        assert!(compute_media_popup_height(&s) > h_hist);

        // Active player height stays compact and grows cleanly only for error banner.
        s.search_query.clear();
        s.snapshot.has_session = true;
        s.local_active = true;
        let h_active = compute_media_popup_height(&s);
        s.status_banner = Some("Stream failed".to_owned());
        s.status_is_error = true;
        assert!(compute_media_popup_height(&s) > h_active);
    }
}
