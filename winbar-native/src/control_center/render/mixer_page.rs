use super::*;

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
        "Volume Mixer",
        true,
        false,
        state.anim.spinner_rad,
        None,
        hovered,
        tok,
        &mut hits,
    )?;
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let mut y = 52.0;

    if state.audio_sessions.is_empty() {
        let card = Rect::new(12.0, y, lw - 24.0, 68.0);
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
        for sess in state.audio_sessions.iter().take(5) {
            let card = Rect::new(12.0, y, lw - 24.0, 58.0);
            draw_bento_card(dc, card, 12.0, false, false, tok)?;
            let shown = if sess.muted { 0 } else { sess.volume_pct };
            text.draw_text(
                dc,
                &truncate_chars(&sess.name, 24),
                D2D_RECT_F {
                    left: card.x + 12.0,
                    top: card.y + 6.0,
                    right: card.right() - 56.0,
                    bottom: card.y + 23.0,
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
            let pct_w = text.measure_width(
                &pct_lbl,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION,
                    semibold: false,
                    centered: false,
                },
            );
            text.draw_text(
                dc,
                &pct_lbl,
                D2D_RECT_F {
                    left: card.right() - 12.0 - pct_w.max(24.0),
                    top: card.y + 6.0,
                    right: card.right() - 12.0,
                    bottom: card.y + 23.0,
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION,
                    semibold: false,
                    centered: false,
                },
            )?;
            let sl_r = Rect::new(card.x + 12.0, card.y + 27.0, card.w - 24.0, 22.0);
            let ic = if sess.muted || sess.volume_pct == 0 {
                "volume_mute"
            } else if sess.volume_pct < 35 {
                "volume_low"
            } else if sess.volume_pct < 70 {
                "volume_mid"
            } else {
                "volume_high"
            };
            let mute_r = draw_v2_capsule_slider(dc, factory, sl_r, shown as f32 / 100.0, ic, tok)?;
            hits.push(CcHit {
                rect: mute_r,
                action: CcAction::ToggleAppMute(sess.pid),
            });
            hits.push(CcHit {
                rect: sl_r,
                action: CcAction::DragAppVolume(sess.pid),
            });
            y += 66.0;
            if y + 58.0 > lh - 58.0 {
                break;
            }
        }
    }

    if let Some(msg) = state.status_message.as_deref() {
        let status_b = as_brush(&make_brush(dc, tok.accent)?)?;
        text.draw_text(
            dc,
            msg,
            D2D_RECT_F {
                left: 16.0,
                top: lh - 74.0,
                right: lw - 16.0,
                bottom: lh - 56.0,
            },
            &status_b,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: true,
            },
        )?;
    }

    draw_subpage_footer_btn(
        dc,
        factory,
        text,
        lw,
        lh,
        "Sound Settings…",
        CcAction::OpenSoundSettings,
        hovered,
        tok,
        &mut hits,
    )?;
    Ok(hits)
}
