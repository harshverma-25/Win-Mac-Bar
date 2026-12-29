use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_wifi_page(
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
    let wifi_on = state.wifi.ok_ref().is_some_and(|w| w.connected)
        || matches!(state.wifi_radio.ok_ref(), Some(RadioStateKind::On));
    draw_subpage_header(
        dc,
        factory,
        text,
        lw,
        "Wi-Fi",
        true,
        state.wifi_scanning,
        state.anim.spinner_rad,
        Some((state.anim.wifi_toggle_t, CcAction::ToggleWifi)),
        hovered,
        tok,
        &mut hits,
    )?;
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let div_b = make_brush(dc, tok.divider)?;

    if !wifi_on && state.wifi_password_target.is_none() {
        let card = Rect::new(12.0, 56.0, lw - 24.0, 148.0);
        draw_bento_card(dc, card, 14.0, false, false, tok)?;
        let cx = card.x + card.w * 0.5;
        let off_b = as_brush(&make_brush(dc, tok.fg_muted)?)?;
        draw_catalog_icon(
            dc,
            factory,
            "wifi_off",
            cx - 16.0,
            card.y + 24.0,
            32.0,
            &off_b,
        );
        text.draw_text(
            dc,
            "Wi-Fi is turned off",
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
        let btn = Rect::new(cx - 64.0, card.y + 98.0, 128.0, 32.0);
        draw_button(
            dc,
            text,
            btn,
            "Turn On Wi-Fi",
            if hovered == Some(CcAction::ToggleWifi) {
                crate::ui::ControlState::Hovered
            } else {
                crate::ui::ControlState::Normal
            },
            true,
            tok,
        )?;
        hits.push(CcHit {
            rect: btn,
            action: CcAction::ToggleWifi,
        });
    } else if let Some(target_ssid) = state.wifi_password_target.as_deref() {
        let card = Rect::new(12.0, 52.0, lw - 24.0, 146.0);
        draw_bento_card(dc, card, 14.0, false, false, tok)?;
        text.draw_text(
            dc,
            &format!("Password for {}", truncate_chars(target_ssid, 22)),
            D2D_RECT_F {
                left: card.x + 14.0,
                top: card.y + 14.0,
                right: card.right() - 14.0,
                bottom: card.y + 34.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD - 0.5,
                semibold: true,
                centered: false,
            },
        )?;
        let inp = Rect::new(card.x + 14.0, card.y + 44.0, card.w - 28.0, 36.0);
        let ibg = make_brush(dc, tok.control_bg)?;
        let ibd = make_brush(dc, tok.accent)?;
        fill_rr(dc, inp, 9.0, &ibg);
        stroke_rr(dc, inp, 9.0, &ibd, 1.2);
        let cancel_r = Rect::new(card.x + 14.0, card.bottom() - 46.0, 86.0, 32.0);
        let conn_r = Rect::new(card.right() - 104.0, card.bottom() - 46.0, 90.0, 32.0);
        draw_button(
            dc,
            text,
            cancel_r,
            "Cancel",
            crate::ui::ControlState::Normal,
            false,
            tok,
        )?;
        draw_button(
            dc,
            text,
            conn_r,
            "Connect",
            crate::ui::ControlState::Normal,
            true,
            tok,
        )?;
        hits.push(CcHit {
            rect: cancel_r,
            action: CcAction::CancelWifiPassword,
        });
        hits.push(CcHit {
            rect: conn_r,
            action: CcAction::SubmitWifiPassword,
        });
    } else if !state.wifi_networks.is_empty() {
        let shown = state.wifi_networks.len().min(6);
        let card_h = shown as f32 * 48.0 + 8.0;
        let card = Rect::new(12.0, 52.0, lw - 24.0, card_h);
        draw_bento_card(dc, card, 14.0, false, false, tok)?;
        for (i, net) in state.wifi_networks.iter().take(6).enumerate() {
            let rr = Rect::new(
                card.x + 4.0,
                card.y + 4.0 + i as f32 * 48.0,
                card.w - 8.0,
                48.0,
            );
            let is_connecting = state.connecting_wifi_ssid.as_deref() == Some(net.ssid.as_str());
            let is_failed = state.wifi_failed_ssid.as_deref() == Some(net.ssid.as_str());
            let ic = if net.signal >= 65 {
                "wifi_3"
            } else if net.signal >= 35 {
                "wifi_2"
            } else {
                "wifi_1"
            };
            let sub = if is_connecting {
                "Connecting…"
            } else if is_failed {
                "Failed · Tap to retry"
            } else if net.connected {
                "Connected"
            } else if net.saved {
                "Saved"
            } else if net.secured {
                "Secured"
            } else {
                "Open"
            };
            let act = CcAction::ConnectWifiIndex(i);
            draw_list_row(
                dc,
                factory,
                text,
                rr,
                ic,
                None,
                &net.ssid,
                sub,
                net.connected,
                false,
                is_connecting,
                is_failed,
                state.anim.spinner_rad,
                state.anim.shimmer_t,
                &format!("{}%", net.signal),
                hovered == Some(act),
                tok,
            )?;
            hits.push(CcHit {
                rect: rr,
                action: act,
            });
            if i + 1 < shown {
                let dy = rr.bottom();
                unsafe {
                    dc.DrawLine(
                        Vector2 {
                            X: card.x + 52.0,
                            Y: dy,
                        },
                        Vector2 {
                            X: card.right() - 12.0,
                            Y: dy,
                        },
                        &div_b,
                        1.0,
                        None,
                    );
                }
            }
        }
    } else {
        let card = Rect::new(12.0, 52.0, lw - 24.0, 68.0);
        draw_bento_card(dc, card, 14.0, false, false, tok)?;
        let empty = if state.wifi_scanning {
            "Scanning nearby networks…"
        } else {
            "No Wi-Fi networks found."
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

    if let Some(msg) = state.status_message.as_deref() {
        text.draw_text(
            dc,
            msg,
            D2D_RECT_F {
                left: 16.0,
                top: lh - 86.0,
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
        "Network Settings…",
        CcAction::OpenWifiSettings,
        hovered,
        tok,
        &mut hits,
    )?;
    Ok(hits)
}
