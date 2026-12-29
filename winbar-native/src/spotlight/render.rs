//! Redesigned Raycast × macOS Spotlight two-pane Direct2D glass renderer (`720×416` DIP).
//!
//! Features:
//! - Generous `66 DIP` search header with large `22 DIP` input, blinking caret, clear `×` button,
//!   and `Alt+Space` hotkey pill (amber tint when hotkey conflict is detected).
//! - Thin animated shimmer bar along the header hairline while searching files.
//! - Left pane with `Clear` / `Clear?` button for Recent Launches, gliding accent selection pill,
//!   and subtle hover glass wash on non-selected rows.
//! - Right preview pane with soft pop transition, hero `34 DIP` Math/Unit/FX result card,
//!   live file metadata (`size · age`), and crisp action pills (`Open`/`Copy`/`Run` + `Reveal`).

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, ID2D1Factory1};
use windows_numerics::Vector2;

use crate::error::Result;
use crate::render::glass::Rgba;
use crate::render::text::{TextRenderer, TextStyle};
use crate::spotlight::{SpotlightKind, SpotlightState};
use crate::theme::icons::draw_catalog_icon;
use crate::theme::tokens::SemanticTokens;
use crate::theme::{DEFAULT_FONT_FAMILY, FONT_BODY, FONT_CAPTION, FONT_SUBHEAD, FONT_TITLE};
use crate::ui::Rect;
use crate::ui::controls::{as_brush, fill_rr, make_brush, stroke_rr};

/// Interactive actions returned by the Spotlight renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpotlightHitKind {
    SelectRow(usize),
    ActivateSelected,
    RevealSelected,
    ClearQuery,
    ClearRecents,
}

#[derive(Debug, Clone, Copy)]
pub struct SpotlightHit {
    pub rect: Rect,
    pub index: usize,
    pub kind: SpotlightHitKind,
}

fn kind_preview_label(kind: SpotlightKind) -> &'static str {
    match kind {
        SpotlightKind::Math => "Calculation",
        SpotlightKind::Unit => "Unit Conversion",
        SpotlightKind::Currency => "Currency Conversion",
        SpotlightKind::App => "Application",
        SpotlightKind::Command => "Quick Command",
        SpotlightKind::File => "Document",
        SpotlightKind::Folder => "Folder",
        SpotlightKind::Clipboard => "Clipboard Item",
        SpotlightKind::Note => "Saved Note",
        SpotlightKind::Shelf => "File Shelf Item",
        SpotlightKind::Music => "Music",
        SpotlightKind::Web => "Web Search",
    }
}

fn kind_action_hint(kind: SpotlightKind) -> (&'static str, &'static str, Option<&'static str>) {
    match kind {
        SpotlightKind::Math | SpotlightKind::Unit | SpotlightKind::Currency => {
            ("Press Return to copy result", "Copy Result", None)
        }
        SpotlightKind::Clipboard => ("Press Return to copy item", "Copy Item", None),
        SpotlightKind::File | SpotlightKind::Folder | SpotlightKind::Shelf => {
            ("Press Return to open", "Open", Some("Reveal"))
        }
        SpotlightKind::App => ("Press Return to launch", "Launch", Some("Reveal")),
        SpotlightKind::Note => ("Press Return to edit note", "Open Note", None),
        SpotlightKind::Web => ("Press Return to open in browser", "Open URL", None),
        SpotlightKind::Command => ("Press Return to run command", "Run", None),
        SpotlightKind::Music => ("Press Return to play", "Play", None),
    }
}

fn cat_short(kind: SpotlightKind) -> &'static str {
    match kind {
        SpotlightKind::App => "App",
        SpotlightKind::Math => "Math",
        SpotlightKind::Unit => "Unit",
        SpotlightKind::Currency => "FX",
        SpotlightKind::Command => "Cmd",
        SpotlightKind::File => "File",
        SpotlightKind::Folder => "Dir",
        SpotlightKind::Clipboard => "Clip",
        SpotlightKind::Note => "Note",
        SpotlightKind::Shelf => "Shelf",
        SpotlightKind::Music => "Music",
        SpotlightKind::Web => "Web",
    }
}

/// Renders the redesigned two-pane centered Spotlight launcher window and returns hit targets.
#[allow(clippy::too_many_arguments)]
pub fn draw_spotlight(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    state: &SpotlightState,
    tok: &SemanticTokens,
) -> Result<Vec<SpotlightHit>> {
    let mut hits = Vec::new();
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let white = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
    let div_b = make_brush(dc, tok.divider)?;
    let pad = 18.0;

    // 1. Generous `66 DIP` search header.
    let header_h = 66.0;
    let accent_icon_b = as_brush(&make_brush(dc, tok.accent)?)?;
    draw_catalog_icon(
        dc,
        factory,
        "search",
        24.0,
        24.0,
        19.0,
        if state.query.is_empty() {
            &muted
        } else {
            &accent_icon_b
        },
    );

    // Hotkey badge on far right (soft amber warning if hotkey conflicted!).
    let badge_w = (text.measure_width(
        &state.hotkey_label,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: true,
            centered: false,
        },
    ) + 20.0)
        .max(70.0);
    let badge_r = Rect::new(lw - pad - badge_w, 19.0, badge_w, 28.0);
    let has_conflict = state.hotkey_conflict.is_some();
    let badge_bg = make_brush(
        dc,
        if has_conflict {
            Rgba::new(0xFB, 0xBF, 0x24, 42)
        } else if tok.is_dark {
            Rgba::new(255, 255, 255, 18)
        } else {
            Rgba::new(0, 0, 0, 12)
        },
    )?;
    let badge_bd = make_brush(
        dc,
        if has_conflict {
            Rgba::new(0xFB, 0xBF, 0x24, 150)
        } else {
            tok.border_subtle
        },
    )?;
    fill_rr(dc, badge_r, 8.0, &badge_bg);
    stroke_rr(dc, badge_r, 8.0, &badge_bd, 0.9);
    let badge_fg = if has_conflict {
        as_brush(&make_brush(dc, Rgba::new(0xFB, 0xBF, 0x24, 255))?)?
    } else {
        as_brush(&make_brush(dc, tok.fg_muted)?)?
    };
    text.draw_text(
        dc,
        &state.hotkey_label,
        D2D_RECT_F {
            left: badge_r.x,
            top: badge_r.y,
            right: badge_r.right(),
            bottom: badge_r.bottom(),
        },
        &badge_fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: true,
            centered: true,
        },
    )?;

    // Clear query `×` button when text is non-empty.
    let mut text_right = badge_r.x - 12.0;
    if !state.query.is_empty() {
        let clr_r = Rect::new(badge_r.x - 32.0, 21.0, 24.0, 24.0);
        text_right = clr_r.x - 8.0;
        let hov = state.hovered_control == 1;
        let cb = make_brush(
            dc,
            if hov {
                tok.control_hover
            } else {
                Rgba::new(255, 255, 255, if tok.is_dark { 22 } else { 14 })
            },
        )?;
        fill_rr(dc, clr_r, 12.0, &cb);
        let xb = make_brush(dc, if hov { tok.fg } else { tok.fg_muted })?;
        unsafe {
            dc.DrawLine(
                Vector2 {
                    X: clr_r.x + 8.0,
                    Y: clr_r.y + 8.0,
                },
                Vector2 {
                    X: clr_r.right() - 8.0,
                    Y: clr_r.bottom() - 8.0,
                },
                &xb,
                1.5,
                None,
            );
            dc.DrawLine(
                Vector2 {
                    X: clr_r.right() - 8.0,
                    Y: clr_r.y + 8.0,
                },
                Vector2 {
                    X: clr_r.x + 8.0,
                    Y: clr_r.bottom() - 8.0,
                },
                &xb,
                1.5,
                None,
            );
        }
        hits.push(SpotlightHit {
            rect: clr_r,
            index: 0,
            kind: SpotlightHitKind::ClearQuery,
        });
    }

    // Large search input text + smooth blinking caret.
    let input_style = TextStyle {
        family: DEFAULT_FONT_FAMILY,
        size_dip: FONT_TITLE + 5.0,
        semibold: !state.query.is_empty(),
        centered: false,
    };
    let display_q = if state.query.is_empty() {
        "Spotlight Search"
    } else {
        state.query.as_str()
    };
    text.draw_text(
        dc,
        display_q,
        D2D_RECT_F {
            left: 56.0,
            top: 12.0,
            right: text_right,
            bottom: header_h - 12.0,
        },
        if state.query.is_empty() { &muted } else { &fg },
        input_style,
    )?;
    let q_w = if state.query.is_empty() {
        0.0
    } else {
        text.measure_width(&state.query, input_style)
    };
    let caret_x = (56.0 + q_w + 2.0).min(text_right - 2.0);
    let caret_a = (state.anim.caret_alpha() * 235.0).round() as u8;
    let caret_b = make_brush(
        dc,
        Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, caret_a),
    )?;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: caret_x,
                Y: 20.0,
            },
            Vector2 {
                X: caret_x,
                Y: header_h - 20.0,
            },
            &caret_b,
            2.0,
            None,
        );
    }

    // Header bottom hairline + animated search shimmer while scanning files!
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: pad,
                Y: header_h,
            },
            Vector2 {
                X: lw - pad,
                Y: header_h,
            },
            &div_b,
            1.0,
            None,
        );
    }
    if state.is_loading {
        let span = lw - pad * 2.0;
        let seg_w = span * 0.28;
        let sx = pad + (span - seg_w) * state.anim.shimmer_phase;
        let sh_b = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 220))?;
        fill_rr(dc, Rect::new(sx, header_h - 1.0, seg_w, 2.2), 1.1, &sh_b);
    }

    // 2. Two-pane body (`318 DIP` list + divider + `350 DIP` preview).
    let footer_h = 36.0;
    let body_top = header_h + 12.0;
    let body_bottom = lh - footer_h - 10.0;
    let left_w = 316.0;
    let div_x = pad + left_w + 14.0;

    unsafe {
        dc.DrawLine(
            Vector2 {
                X: div_x,
                Y: body_top + 4.0,
            },
            Vector2 {
                X: div_x,
                Y: body_bottom,
            },
            &div_b,
            1.0,
            None,
        );
    }

    let items = state.active_items();
    let showing_recents = state.query.trim().is_empty();
    let section_lbl = if showing_recents {
        "Recent Launches"
    } else if state.is_loading {
        "Searching…"
    } else {
        "Top Hits"
    };
    text.draw_text(
        dc,
        section_lbl,
        D2D_RECT_F {
            left: pad + 6.0,
            top: body_top,
            right: pad + left_w - 64.0,
            bottom: body_top + 20.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: true,
            centered: false,
        },
    )?;

    // Inline `Clear` / `Clear?` button right next to Recent Launches!
    if showing_recents && !state.recent_launches.is_empty() {
        let confirming = state.confirm_clear_recents;
        let cw = if confirming { 52.0 } else { 44.0 };
        let cr = Rect::new(pad + left_w - cw, body_top - 1.0, cw, 20.0);
        let hov = state.hovered_control == 2;
        if confirming || hov {
            let bg = make_brush(
                dc,
                if confirming {
                    Rgba::new(0xF8, 0x71, 0x71, 228)
                } else {
                    tok.control_hover
                },
            )?;
            fill_rr(dc, cr, 6.0, &bg);
        }
        text.draw_text(
            dc,
            if confirming { "Clear?" } else { "Clear" },
            D2D_RECT_F {
                left: cr.x,
                top: cr.y,
                right: cr.right(),
                bottom: cr.bottom(),
            },
            if confirming {
                &white
            } else if hov {
                &fg
            } else {
                &muted
            },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
                semibold: confirming || hov,
                centered: true,
            },
        )?;
        hits.push(SpotlightHit {
            rect: cr,
            index: 0,
            kind: SpotlightHitKind::ClearRecents,
        });
    }

    // Left list rows with smooth gliding accent selection pill & hover wash.
    let list_top = body_top + 24.0;
    let row_h = 37.0;
    let max_rows = ((body_bottom - list_top) / row_h).floor().max(1.0) as usize;
    if items.is_empty() {
        let empty_msg = if showing_recents {
            "No recent launches yet.\n\nTry:\n• \"25 * 4.5\"  or  \"15% of 240\"\n• \"10km in mi\"  or  \"50 usd to inr\"\n• \"g rust\"  or  \"yt music\"\n• \"settings\"  ·  \"screenshot\"  ·  \"theme\""
        } else if state.is_loading {
            "Searching apps, files, notes & clipboard…"
        } else {
            "No matching results."
        };
        text.draw_text(
            dc,
            empty_msg,
            D2D_RECT_F {
                left: pad + 8.0,
                top: list_top + 10.0,
                right: pad + left_w - 4.0,
                bottom: body_bottom,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY - 0.5,
                semibold: false,
                centered: false,
            },
        )?;
    } else {
        // Draw gliding accent selection pill behind the rows.
        let sel_idx = state.selected.min(items.len().saturating_sub(1));
        if sel_idx < max_rows {
            let glide_idx = state.anim.sel_y_cur.clamp(0.0, (max_rows - 1) as f32);
            let sr = Rect::new(pad, list_top + glide_idx * row_h, left_w, row_h - 4.0);
            let sel_b = make_brush(dc, tok.accent)?;
            let sel_bd = make_brush(dc, Rgba::new(255, 255, 255, 58))?;
            fill_rr(dc, sr, 9.0, &sel_b);
            stroke_rr(dc, sr, 9.0, &sel_bd, 0.9);
        }

        for (idx, item) in items.iter().take(max_rows).enumerate() {
            let rr = Rect::new(pad, list_top + idx as f32 * row_h, left_w, row_h - 4.0);
            let sel = idx == sel_idx;
            if !sel && state.hovered_row == Some(idx) {
                let hb = make_brush(
                    dc,
                    if tok.is_dark {
                        Rgba::new(255, 255, 255, 18)
                    } else {
                        Rgba::new(0, 0, 0, 12)
                    },
                )?;
                fill_rr(dc, rr, 9.0, &hb);
            }
            draw_catalog_icon(
                dc,
                factory,
                item.kind.icon_key(),
                rr.x + 11.0,
                rr.y + 9.0,
                15.0,
                if sel { &white } else { &muted },
            );
            let tag = cat_short(item.kind);
            let tag_w = text.measure_width(
                tag,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 0.5,
                    semibold: false,
                    centered: false,
                },
            );
            text.draw_text(
                dc,
                &truncate_chars(&item.title, 28),
                D2D_RECT_F {
                    left: rr.x + 35.0,
                    top: rr.y,
                    right: rr.right() - tag_w - 18.0,
                    bottom: rr.bottom(),
                },
                if sel { &white } else { &fg },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_SUBHEAD - 0.5,
                    semibold: sel,
                    centered: false,
                },
            )?;
            text.draw_text(
                dc,
                tag,
                D2D_RECT_F {
                    left: rr.right() - tag_w - 11.0,
                    top: rr.y,
                    right: rr.right() - 10.0,
                    bottom: rr.bottom(),
                },
                if sel { &white } else { &muted },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 0.5,
                    semibold: false,
                    centered: false,
                },
            )?;
            hits.push(SpotlightHit {
                rect: rr,
                index: idx,
                kind: SpotlightHitKind::SelectRow(idx),
            });
        }
    }

    // 3. Right Preview Pane with subtle pop scale & hero Math/FX result card.
    let rx = div_x + 14.0;
    let rw = (lw - pad - rx).max(160.0);
    let rcx = rx + rw * 0.5;
    let p_card = Rect::new(rx, body_top, rw, (body_bottom - body_top).max(140.0));
    let pc_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 9)
        } else {
            Rgba::new(255, 255, 255, 110)
        },
    )?;
    let pc_bd = make_brush(dc, tok.border_subtle)?;
    fill_rr(dc, p_card, 14.0, &pc_bg);
    stroke_rr(dc, p_card, 14.0, &pc_bd, 0.9);

    if let Some(sel_item) = state.selected_result() {
        let p_sc = state.anim.preview_scale();
        let mut prev_xf = windows_numerics::Matrix3x2::identity();
        if (p_sc - 1.0).abs() > 0.002 {
            let pcy = p_card.y + p_card.h * 0.45;
            unsafe {
                dc.GetTransform(&mut prev_xf);
                dc.SetTransform(&windows_numerics::Matrix3x2 {
                    M11: p_sc,
                    M12: 0.0,
                    M21: 0.0,
                    M22: p_sc,
                    M31: rcx - p_sc * rcx,
                    M32: pcy - p_sc * pcy,
                });
            }
        }

        let is_calc = matches!(
            sel_item.kind,
            SpotlightKind::Math | SpotlightKind::Unit | SpotlightKind::Currency
        );
        let (cue, pri_lbl, sec_lbl) = kind_action_hint(sel_item.kind);

        if is_calc {
            // Hero calculation card!
            let hero_r = Rect::new(rx + 22.0, p_card.y + 34.0, rw - 44.0, 96.0);
            let hbg = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 32))?;
            let hbd = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 110))?;
            fill_rr(dc, hero_r, 14.0, &hbg);
            stroke_rr(dc, hero_r, 14.0, &hbd, 1.0);
            text.draw_text(
                dc,
                &truncate_chars(&sel_item.title, 18),
                D2D_RECT_F {
                    left: hero_r.x + 8.0,
                    top: hero_r.y + 12.0,
                    right: hero_r.right() - 8.0,
                    bottom: hero_r.y + 62.0,
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: 32.0,
                    semibold: true,
                    centered: true,
                },
            )?;
            text.draw_text(
                dc,
                &truncate_chars(&sel_item.subtitle, 34),
                D2D_RECT_F {
                    left: hero_r.x + 8.0,
                    top: hero_r.y + 64.0,
                    right: hero_r.right() - 8.0,
                    bottom: hero_r.bottom() - 8.0,
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: false,
                    centered: true,
                },
            )?;
        } else {
            let icon_box = Rect::new(rcx - 32.0, p_card.y + 28.0, 64.0, 64.0);
            let ibg = make_brush(
                dc,
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 18)
                } else {
                    Rgba::new(0, 0, 0, 10)
                },
            )?;
            let ibd = make_brush(dc, tok.border_subtle)?;
            fill_rr(dc, icon_box, 16.0, &ibg);
            stroke_rr(dc, icon_box, 16.0, &ibd, 0.9);
            draw_catalog_icon(
                dc,
                factory,
                sel_item.kind.icon_key(),
                icon_box.x + 17.0,
                icon_box.y + 17.0,
                30.0,
                &fg,
            );
            text.draw_text(
                dc,
                &truncate_chars(&sel_item.title, 26),
                D2D_RECT_F {
                    left: rx + 12.0,
                    top: icon_box.bottom() + 18.0,
                    right: rx + rw - 12.0,
                    bottom: icon_box.bottom() + 44.0,
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_TITLE + 1.0,
                    semibold: true,
                    centered: true,
                },
            )?;
            text.draw_text(
                dc,
                kind_preview_label(sel_item.kind),
                D2D_RECT_F {
                    left: rx + 12.0,
                    top: icon_box.bottom() + 44.0,
                    right: rx + rw - 12.0,
                    bottom: icon_box.bottom() + 62.0,
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY - 0.5,
                    semibold: false,
                    centered: true,
                },
            )?;
            let sub_meta = state
                .preview_meta
                .as_deref()
                .unwrap_or(sel_item.subtitle.as_str());
            text.draw_text(
                dc,
                &truncate_chars(sub_meta, 38),
                D2D_RECT_F {
                    left: rx + 14.0,
                    top: icon_box.bottom() + 66.0,
                    right: rx + rw - 14.0,
                    bottom: icon_box.bottom() + 86.0,
                },
                &muted,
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
            cue,
            D2D_RECT_F {
                left: rx + 12.0,
                top: p_card.bottom() - 74.0,
                right: rx + rw - 12.0,
                bottom: p_card.bottom() - 56.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: true,
            },
        )?;

        if (p_sc - 1.0).abs() > 0.002 {
            unsafe {
                dc.SetTransform(&prev_xf);
            }
        }

        // Action pills at bottom of preview card.
        let by = p_card.bottom() - 48.0;
        let bh = 30.0;
        if let Some(sec) = sec_lbl {
            let pw = 104.0;
            let sw = 92.0;
            let gap = 10.0;
            let x0 = rcx - (pw + sw + gap) * 0.5;
            let pr = Rect::new(x0, by, pw, bh);
            let sr = Rect::new(x0 + pw + gap, by, sw, bh);
            let pbg = make_brush(
                dc,
                if state.hovered_control == 3 {
                    tok.accent
                } else {
                    Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 210)
                },
            )?;
            fill_rr(dc, pr, 8.0, &pbg);
            text.draw_text(
                dc,
                pri_lbl,
                D2D_RECT_F {
                    left: pr.x,
                    top: pr.y,
                    right: pr.right(),
                    bottom: pr.bottom(),
                },
                &white,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: true,
                    centered: true,
                },
            )?;
            hits.push(SpotlightHit {
                rect: pr,
                index: state.selected,
                kind: SpotlightHitKind::ActivateSelected,
            });
            let sbg = make_brush(
                dc,
                if state.hovered_control == 4 {
                    tok.control_hover
                } else {
                    tok.control_bg
                },
            )?;
            let sbd = make_brush(dc, tok.border_subtle)?;
            fill_rr(dc, sr, 8.0, &sbg);
            stroke_rr(dc, sr, 8.0, &sbd, 0.9);
            text.draw_text(
                dc,
                sec,
                D2D_RECT_F {
                    left: sr.x,
                    top: sr.y,
                    right: sr.right(),
                    bottom: sr.bottom(),
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: false,
                    centered: true,
                },
            )?;
            hits.push(SpotlightHit {
                rect: sr,
                index: state.selected,
                kind: SpotlightHitKind::RevealSelected,
            });
        } else {
            let pw = 148.0;
            let pr = Rect::new(rcx - pw * 0.5, by, pw, bh);
            let pbg = make_brush(
                dc,
                if state.hovered_control == 3 {
                    tok.accent
                } else {
                    Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 210)
                },
            )?;
            fill_rr(dc, pr, 8.0, &pbg);
            text.draw_text(
                dc,
                pri_lbl,
                D2D_RECT_F {
                    left: pr.x,
                    top: pr.y,
                    right: pr.right(),
                    bottom: pr.bottom(),
                },
                &white,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: true,
                    centered: true,
                },
            )?;
            hits.push(SpotlightHit {
                rect: pr,
                index: state.selected,
                kind: SpotlightHitKind::ActivateSelected,
            });
        }
    } else {
        text.draw_text(
            dc,
            "Instant apps, math, units, files,\nnotes, shelf & clipboard",
            D2D_RECT_F {
                left: rx + 12.0,
                top: p_card.y,
                right: rx + rw - 12.0,
                bottom: p_card.bottom(),
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: false,
                centered: true,
            },
        )?;
    }

    // 4. Bottom divider + shortcut hint footer.
    let fy = lh - footer_h;
    unsafe {
        dc.DrawLine(
            Vector2 { X: pad, Y: fy },
            Vector2 { X: lw - pad, Y: fy },
            &div_b,
            1.0,
            None,
        );
    }
    let hint = "↑↓ Navigate  ·  ↵ Open  ·  Ctrl+↵ Reveal  ·  Tab Complete  ·  Esc Close";
    text.draw_text(
        dc,
        hint,
        D2D_RECT_F {
            left: pad,
            top: fy,
            right: lw - pad,
            bottom: lh,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: true,
        },
    )?;
    Ok(hits)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    crate::ui::layout::elide_text(s, max_chars)
}
