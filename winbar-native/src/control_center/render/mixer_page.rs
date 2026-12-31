use super::*;

/// v4-style **Sound** subpage: instant Audio Output endpoint switcher (`IPolicyConfig`)
/// + per-app Volume Mixer with split-clipped accent capsule sliders.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_mixer_page(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    state: &ControlCenterState,
    hovered: Option<CcAction>,
    tok: &SemanticTokens,
) -> Result<Vec<CcHit>> {
    let mut hits = Vec::new();
    draw_subpage_header(
        dc,
        factory,
        text,
        lw,
        "Sound",
        true,
        false,
        state.anim.spinner_rad,
        None,
        hovered,
        tok,
        &mut hits,
    )?;
    let pad = 16.0;
    let cw = lw - pad * 2.0;
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let accent_b = as_brush(&make_brush(dc, tok.accent)?)?;
    let mut y = 52.0;

    // ── Output devices section (matches v4 Quick::Sound) ──
    if !state.audio_outputs.is_empty() {
        text.draw_text(
            dc,
            "OUTPUT DEVICE",
            D2D_RECT_F {
                left: pad + 2.0,
                top: y,
                right: lw - pad,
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
        for (idx, dev) in state.audio_outputs.iter().take(4).enumerate() {
            if y + 40.0 > lh - 120.0 {
                break;
            }
            let rr = Rect::new(pad, y, cw, 38.0);
            let act = CcAction::SelectAudioOutput(idx);
            let is_hov = hovered == Some(act);
            if dev.active {
                let bg = make_brush(
                    dc,
                    Rgba::new(
                        tok.accent.r,
                        tok.accent.g,
                        tok.accent.b,
                        if tok.is_dark { 58 } else { 42 },
                    ),
                )?;
                let bd = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 92))?;
                fill_rr(dc, rr, 11.0, &bg);
                stroke_rr(dc, rr, 11.0, &bd, 0.9);
            } else {
                draw_bento_card(dc, rr, 11.0, false, is_hov, tok)?;
            }
            let ic = if dev.headphones {
                "headphones"
            } else {
                "volume_high"
            };
            draw_catalog_icon(
                dc,
                factory,
                ic,
                rr.x + 12.0,
                rr.y + 11.0,
                16.0,
                if dev.active { &accent_b } else { &muted },
            );
            text.draw_text(
                dc,
                &truncate_chars(&dev.name, 34),
                D2D_RECT_F {
                    left: rr.x + 36.0,
                    top: rr.y,
                    right: rr.right() - 30.0,
                    bottom: rr.bottom(),
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY,
                    semibold: dev.active,
                    centered: false,
                },
            )?;
            if dev.active {
                draw_catalog_icon(
                    dc,
                    factory,
                    "check",
                    rr.right() - 24.0,
                    rr.y + 13.0,
                    12.0,
                    &accent_b,
                );
            }
            hits.push(CcHit {
                rect: rr,
                action: act,
            });
            y += 42.0;
        }
        y += 8.0;
    }

    // ── Per-app volume mixer ──
    text.draw_text(
        dc,
        "VOLUME MIXER",
        D2D_RECT_F {
            left: pad + 2.0,
            top: y,
            right: lw - pad,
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

    if state.audio_sessions.is_empty() {
        let card = Rect::new(pad, y, cw, 56.0);
        draw_bento_card(dc, card, 14.0, false, false, tok)?;
        text.draw_text(
            dc,
            "No active audio apps right now.",
            D2D_RECT_F {
                left: card.x + 12.0,
                top: card.y,
                right: card.right() - 12.0,
                bottom: card.bottom(),
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: false,
                centered: true,
            },
        )?;
    } else {
        for sess in &state.audio_sessions {
            if y + 58.0 > lh - 46.0 {
                break;
            }
            let card = Rect::new(pad, y, cw, 54.0);
            draw_bento_card(dc, card, 12.0, false, false, tok)?;
            let shown = if sess.muted { 0 } else { sess.volume_pct };
            text.draw_text(
                dc,
                &truncate_chars(&sess.name, 26),
                D2D_RECT_F {
                    left: card.x + 12.0,
                    top: card.y + 4.0,
                    right: card.right() - 12.0,
                    bottom: card.y + 20.0,
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: true,
                    centered: false,
                },
            )?;
            let pct_lbl = if sess.muted {
                "Muted".to_owned()
            } else {
                format!("{shown}%")
            };
            let ic = if sess.muted || shown == 0 {
                "volume_mute"
            } else {
                "volume_mid"
            };
            let sl = Rect::new(card.x + 10.0, card.y + 22.0, card.w - 20.0, 26.0);
            let mute_r = draw_v4_slider(
                dc,
                factory,
                text,
                sl,
                shown as f32 / 100.0,
                ic,
                &pct_lbl,
                true,
                tok,
            )?;
            hits.push(CcHit {
                rect: mute_r,
                action: CcAction::ToggleAppMute(sess.pid),
            });
            hits.push(CcHit {
                rect: sl,
                action: CcAction::DragAppVolume(sess.pid),
            });
            y += 58.0;
        }
    }

    let btn = Rect::new(pad, lh - 42.0, cw, 32.0);
    draw_button(
        dc,
        text,
        btn,
        "Open Sound Settings",
        if hovered == Some(CcAction::OpenSoundSettings) {
            crate::ui::ControlState::Hovered
        } else {
            crate::ui::ControlState::Normal
        },
        false,
        tok,
    )?;
    hits.push(CcHit {
        rect: btn,
        action: CcAction::OpenSoundSettings,
    });
    Ok(hits)
}
