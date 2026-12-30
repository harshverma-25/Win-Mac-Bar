use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_bt_page(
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
    let bt_on = matches!(state.bt_radio.ok_ref(), Some(RadioStateKind::On));
    draw_subpage_header(
        dc,
        factory,
        text,
        lw,
        "Bluetooth",
        bt_on,
        state.bt_scanning,
        state.anim.spinner_rad,
        Some((state.anim.bt_toggle_t, CcAction::ToggleBt)),
        hovered,
        tok,
        &mut hits,
    )?;
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let div_b = make_brush(dc, tok.divider)?;
    let mut y = 52.0;

    if !bt_on {
        let card = Rect::new(12.0, y + 6.0, lw - 24.0, 152.0);
        draw_bento_card(dc, card, 14.0, false, false, tok)?;
        let cx = card.x + card.w * 0.5;
        let off_b = as_brush(&make_brush(dc, tok.fg_muted)?)?;
        draw_catalog_icon(
            dc,
            factory,
            "bluetooth",
            cx - 16.0,
            card.y + 24.0,
            32.0,
            &off_b,
        );
        text.draw_text(
            dc,
            "Bluetooth is turned off",
            D2D_RECT_F {
                left: card.x + 12.0,
                top: card.y + 62.0,
                right: card.right() - 12.0,
                bottom: card.y + 84.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD - 0.5,
                semibold: true,
                centered: true,
            },
        )?;
        let btn = Rect::new(cx - 72.0, card.y + 98.0, 144.0, 32.0);
        draw_button(
            dc,
            text,
            btn,
            "Turn On Bluetooth",
            if hovered == Some(CcAction::ToggleBt) {
                crate::ui::ControlState::Hovered
            } else {
                crate::ui::ControlState::Normal
            },
            true,
            tok,
        )?;
        hits.push(CcHit {
            rect: btn,
            action: CcAction::ToggleBt,
        });
    } else {
        if !state.bt_paired.is_empty() {
            text.draw_text(
                dc,
                "PAIRED DEVICES",
                D2D_RECT_F {
                    left: 16.0,
                    top: y,
                    right: lw - 16.0,
                    bottom: y + 18.0,
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 0.5,
                    semibold: true,
                    centered: false,
                },
            )?;
            y += 20.0;
            let shown = state.bt_paired.len().min(4);
            let card = Rect::new(12.0, y, lw - 24.0, shown as f32 * 48.0 + 8.0);
            draw_bento_card(dc, card, 14.0, false, false, tok)?;
            for (i, dev) in state.bt_paired.iter().take(4).enumerate() {
                let rr = Rect::new(
                    card.x + 4.0,
                    card.y + 4.0 + i as f32 * 48.0,
                    card.w - 8.0,
                    48.0,
                );
                let row_act = CcAction::OpenBtDevice(i);
                let is_hov = hovered == Some(row_act);
                let is_connecting = state.connecting_bt_id.as_deref() == Some(dev.id.as_str());
                let is_failed = state.bt_failed_id.as_deref() == Some(dev.id.as_str());
                let sub = if is_connecting {
                    if dev.connected {
                        "Disconnecting…"
                    } else {
                        "Connecting…"
                    }
                } else if is_failed {
                    "Tap to manage"
                } else if dev.connected {
                    "Connected"
                } else {
                    "Paired"
                };
                let pill = if is_connecting {
                    ""
                } else if is_hov {
                    if dev.connected {
                        "Disconnect"
                    } else {
                        "Connect"
                    }
                } else {
                    ""
                };
                draw_list_row(
                    dc,
                    factory,
                    text,
                    rr,
                    dev.kind.icon_key(),
                    Some(dev.kind),
                    &dev.name,
                    sub,
                    dev.connected,
                    false,
                    is_connecting,
                    is_failed,
                    state.anim.spinner_rad,
                    state.anim.shimmer_t,
                    pill,
                    is_hov,
                    tok,
                )?;
                hits.push(CcHit {
                    rect: rr,
                    action: row_act,
                });
                if i + 1 < shown {
                    unsafe {
                        dc.DrawLine(
                            Vector2 {
                                X: card.x + 52.0,
                                Y: rr.bottom(),
                            },
                            Vector2 {
                                X: card.right() - 12.0,
                                Y: rr.bottom(),
                            },
                            &div_b,
                            1.0,
                            None,
                        );
                    }
                }
            }
            y = card.bottom() + 10.0;
        }

        if !state.bt_nearby.is_empty() && y + 76.0 < lh - 70.0 {
            text.draw_text(
                dc,
                "NEARBY TO PAIR",
                D2D_RECT_F {
                    left: 16.0,
                    top: y,
                    right: lw - 16.0,
                    bottom: y + 18.0,
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 0.5,
                    semibold: true,
                    centered: false,
                },
            )?;
            y += 20.0;
            let bot_limit = if state.status_message.is_some() {
                lh - 98.0
            } else {
                lh - 80.0
            };
            let max_rows = (((bot_limit - y) / 48.0).floor().max(1.0) as usize).min(3);
            let shown = state.bt_nearby.len().min(max_rows);
            let card = Rect::new(12.0, y, lw - 24.0, shown as f32 * 48.0 + 8.0);
            draw_bento_card(dc, card, 14.0, false, false, tok)?;
            for (i, dev) in state.bt_nearby.iter().take(shown).enumerate() {
                let rr = Rect::new(
                    card.x + 4.0,
                    card.y + 4.0 + i as f32 * 48.0,
                    card.w - 8.0,
                    48.0,
                );
                let act = CcAction::PairBtIndex(i);
                let is_connecting = state.connecting_bt_id.as_deref() == Some(dev.id.as_str());
                draw_list_row(
                    dc,
                    factory,
                    text,
                    rr,
                    dev.kind.icon_key(),
                    Some(dev.kind),
                    &dev.name,
                    if is_connecting {
                        "Pairing…"
                    } else {
                        "Available nearby"
                    },
                    false,
                    true,
                    is_connecting,
                    false,
                    state.anim.spinner_rad,
                    state.anim.shimmer_t,
                    if is_connecting { "" } else { "Pair" },
                    hovered == Some(act),
                    tok,
                )?;
                hits.push(CcHit {
                    rect: rr,
                    action: act,
                });
                if i + 1 < shown {
                    unsafe {
                        dc.DrawLine(
                            Vector2 {
                                X: card.x + 52.0,
                                Y: rr.bottom(),
                            },
                            Vector2 {
                                X: card.right() - 12.0,
                                Y: rr.bottom(),
                            },
                            &div_b,
                            1.0,
                            None,
                        );
                    }
                }
            }
        } else if state.bt_paired.is_empty() {
            let card = Rect::new(12.0, y + 4.0, lw - 24.0, 68.0);
            draw_bento_card(dc, card, 14.0, false, false, tok)?;
            let empty = if state.bt_scanning {
                "Searching for nearby pairable devices…"
            } else {
                "No paired Bluetooth devices."
            };
            text.draw_text(
                dc,
                empty,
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
        }
    }

    if let Some(msg) = state.status_message.as_deref() {
        text.draw_text(
            dc,
            msg,
            D2D_RECT_F {
                left: 16.0,
                top: lh - 84.0,
                right: lw - 16.0,
                bottom: lh - 56.0,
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

    draw_subpage_footer_btn(
        dc,
        factory,
        text,
        lw,
        lh,
        "Bluetooth Settings…",
        CcAction::OpenBtSettings,
        hovered,
        tok,
        &mut hits,
    )?;
    Ok(hits)
}
