//! **macOS-style frosted glass Notification Center** popup renderer (`380 × 440 DIP`).
//! Adapts automatically to WinBar's active theme & live Windows acrylic blur behind the popup:
//! translucent glass cards (`r = 18`), specular rims, macOS squircle app icons (`38×38`, `r = 10`),
//! header subtitle (`Today · N updates`), circular DND moon button, frosted `Clear` capsule,
//! and NO duplicate-Windows-banner footer link.

use super::*;

/// Renders the **macOS-style Notification Center popup** (`380 × 440 DIP`).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_notifications(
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
    use crate::widgets::render::toast_banner::draw_macos_app_squircle;

    let pad = 16.0_f32;
    let hdr_h = 62.0_f32;
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let dim = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let rss = timer_icons::make_round_stroke(factory);

    let glass_card = |dc: &ID2D1DeviceContext, hov: bool| -> Result<_> {
        make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, if hov { 34 } else { 20 })
            } else {
                Rgba::new(255, 255, 255, if hov { 188 } else { 150 })
            },
        )
    };
    let glass_rim = |dc: &ID2D1DeviceContext, hov: bool| -> Result<_> {
        make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, if hov { 66 } else { 40 })
            } else {
                Rgba::new(0, 0, 0, if hov { 30 } else { 18 })
            },
        )
    };
    let pill_bg = |dc: &ID2D1DeviceContext, active: bool, hov: bool| -> Result<_> {
        make_brush(
            dc,
            if active {
                Rgba::new(0xA7, 0x8B, 0xFA, 96)
            } else if tok.is_dark {
                Rgba::new(255, 255, 255, if hov { 40 } else { 24 })
            } else {
                Rgba::new(0, 0, 0, if hov { 26 } else { 14 })
            },
        )
    };

    // Header: Title + dynamic "Today · N updates" subtitle
    text.draw_text(
        dc,
        "Notifications",
        D2D_RECT_F {
            left: pad + 2.0,
            top: 12.0,
            right: 220.0,
            bottom: 38.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 20.0,
            semibold: true,
            centered: false,
        },
    )?;
    let count = state.items.len();
    let subtitle = if state.dnd_enabled {
        "Do Not Disturb is on".to_owned()
    } else if count == 0 {
        "No new updates".to_owned()
    } else if count == 1 {
        "Today · 1 update".to_owned()
    } else {
        format!("Today · {count} updates")
    };
    text.draw_text(
        dc,
        &subtitle,
        D2D_RECT_F {
            left: pad + 2.0,
            top: 38.0,
            right: 230.0,
            bottom: 54.0,
        },
        &dim,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 12.0,
            semibold: false,
            centered: false,
        },
    )?;

    // Header right: Circular DND moon button + frosted `Clear` capsule
    let has_items = !state.items.is_empty();
    let clear_lbl = if state.confirm_clear_all {
        "Clear?"
    } else {
        "Clear"
    };
    let clear_rect = Rect::new(lw - pad - 58.0, 14.0, 58.0, 30.0);
    let cl_bg = if state.confirm_clear_all {
        make_brush(dc, Rgba::new(0xF8, 0x71, 0x71, 60))?
    } else {
        pill_bg(
            dc,
            false,
            state.hovered_header == Some("clear") && has_items,
        )?
    };
    let cl_rim = if state.confirm_clear_all {
        make_brush(dc, Rgba::new(0xF8, 0x71, 0x71, 140))?
    } else {
        glass_rim(dc, state.hovered_header == Some("clear") && has_items)?
    };
    fill_rr(dc, clear_rect, 15.0, &cl_bg);
    stroke_rr(dc, clear_rect, 15.0, &cl_rim, 0.8);
    let cl_fg = as_brush(&make_brush(
        dc,
        if state.confirm_clear_all {
            Rgba::new(0xF8, 0x71, 0x71, 255)
        } else if has_items {
            tok.fg
        } else {
            tok.fg_muted
        },
    )?)?;
    text.draw_text(
        dc,
        clear_lbl,
        D2D_RECT_F {
            left: clear_rect.x,
            top: clear_rect.y,
            right: clear_rect.right(),
            bottom: clear_rect.bottom(),
        },
        &cl_fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 12.0,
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

    // Circular moon DND icon button
    let dnd_rect = Rect::new(clear_rect.x - 40.0, 14.0, 30.0, 30.0);
    let dnd_bg = pill_bg(dc, state.dnd_enabled, state.hovered_header == Some("dnd"))?;
    let dnd_rim = if state.dnd_enabled {
        make_brush(dc, Rgba::new(0xC4, 0xB5, 0xFD, 175))?
    } else {
        glass_rim(dc, state.hovered_header == Some("dnd"))?
    };
    fill_rr(dc, dnd_rect, 15.0, &dnd_bg);
    stroke_rr(dc, dnd_rect, 15.0, &dnd_rim, 0.8);
    let dnd_icon_b = as_brush(&make_brush(
        dc,
        if state.dnd_enabled {
            Rgba::new(0xF3, 0xE8, 0xFF, 255)
        } else {
            tok.fg
        },
    )?)?;
    draw_catalog_icon(
        dc,
        factory,
        "dnd_outline",
        dnd_rect.x + 8.0,
        dnd_rect.y + 8.0,
        14.0,
        &dnd_icon_b,
    );
    hits.push(WidgetHit {
        rect: dnd_rect,
        action: WidgetAction::NotifToggleDnd,
    });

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
            "Enable notification access in Windows Privacy Settings to mirror live alerts here.",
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

        let btn_priv = Rect::new(36.0, cy + 68.0, lw - 72.0, 34.0);
        let acc_b = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 225))?;
        let wb = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
        fill_rr(dc, btn_priv, 17.0, &acc_b);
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

        let btn_retry = Rect::new(36.0, cy + 110.0, lw - 72.0, 30.0);
        let r_bg = pill_bg(dc, false, false)?;
        let r_rim = glass_rim(dc, false)?;
        fill_rr(dc, btn_retry, 15.0, &r_bg);
        stroke_rr(dc, btn_retry, 15.0, &r_rim, 0.8);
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
        hits.push(WidgetHit {
            rect: btn_retry,
            action: WidgetAction::NotifRetryAccess,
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
            Rgba::new(0x3D, 0xDC, 0x97, 255),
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
                top: cy + 14.0,
                right: lw - 20.0,
                bottom: cy + 38.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 15.0,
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
                top: cy + 38.0,
                right: lw - 20.0,
                bottom: cy + 58.0,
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

    // Scrollable frosted glass cards list (no opaque backgrounds — real blur shows through!)
    let list_top = hdr_h + 2.0;
    let list_bot = lh - 12.0;
    let card_h = 84.0_f32;
    let card_gap = 10.0_f32;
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
        let is_chat = item.is_chat_style();
        let card = Rect::new(pad, cy0, lw - pad * 2.0, card_h);
        let is_hov = state.hovered_id == Some(item.id);

        let bg = glass_card(dc, is_hov)?;
        let rim = glass_rim(dc, is_hov)?;
        fill_rr(dc, card, 18.0, &bg);
        stroke_rr(dc, card, 18.0, &rim, 0.85);

        // macOS squircle app icon (`38×38`, `r = 10`)
        let icon_r = Rect::new(card.x + 14.0, card.y + 14.0, 38.0, 38.0);
        draw_macos_app_squircle(dc, factory, text, item, icon_r, tok.is_dark)?;

        let tx = icon_r.right() + 12.0;
        let rel = format_relative_time(item.created_epoch_sec, now_sec);
        let right_pad = if is_hov { 30.0 } else { 14.0 };

        // Top row: App name + relative time
        text.draw_text(
            dc,
            &item.app_name,
            D2D_RECT_F {
                left: tx,
                top: card.y + 11.0,
                right: card.right() - right_pad - 38.0,
                bottom: card.y + 26.0,
            },
            &dim,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 11.5,
                semibold: false,
                centered: false,
            },
        )?;
        text.draw_text(
            dc,
            &rel,
            D2D_RECT_F {
                left: card.right() - right_pad - 36.0,
                top: card.y + 11.0,
                right: card.right() - right_pad,
                bottom: card.y + 26.0,
            },
            &dim,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 11.5,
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
        let body_str = if item.body.is_empty() && is_chat {
            "Message preview unavailable."
        } else {
            item.body.as_str()
        };
        let text_right = if is_chat {
            card.right() - 78.0
        } else {
            card.right() - 14.0
        };
        text.draw_text(
            dc,
            title_str,
            D2D_RECT_F {
                left: tx,
                top: card.y + 27.0,
                right: card.right() - 14.0,
                bottom: card.y + 46.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 14.0,
                semibold: true,
                centered: false,
            },
        )?;
        if !body_str.is_empty() {
            text.draw_text(
                dc,
                body_str,
                D2D_RECT_F {
                    left: tx,
                    top: card.y + 47.0,
                    right: text_right,
                    bottom: card.bottom() - 12.0,
                },
                &dim,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: 12.5,
                    semibold: false,
                    centered: false,
                },
            )?;
        }

        // Frosted glass `Reply` pill only on messaging notifications (matches macOS screenshot!)
        if is_chat {
            let reply_r = Rect::new(card.right() - 68.0, card.bottom() - 34.0, 56.0, 24.0);
            let rp_bg = pill_bg(dc, false, is_hov)?;
            let rp_rim = glass_rim(dc, is_hov)?;
            fill_rr(dc, reply_r, 12.0, &rp_bg);
            stroke_rr(dc, reply_r, 12.0, &rp_rim, 0.75);
            text.draw_text(
                dc,
                "Reply",
                D2D_RECT_F {
                    left: reply_r.x,
                    top: reply_r.y,
                    right: reply_r.right(),
                    bottom: reply_r.bottom(),
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: 11.5,
                    semibold: true,
                    centered: true,
                },
            )?;
        }

        // Hover × dismiss button in top-right corner
        if is_hov {
            let x_rect = Rect::new(card.right() - 24.0, card.y + 8.0, 18.0, 18.0);
            let x_hov = state.hovered_dismiss_id == Some(item.id);
            let xb = make_brush(
                dc,
                if x_hov {
                    Rgba::new(0xF8, 0x71, 0x71, 70)
                } else if tok.is_dark {
                    Rgba::new(255, 255, 255, 32)
                } else {
                    Rgba::new(0, 0, 0, 20)
                },
            )?;
            fill_rr(dc, x_rect, 9.0, &xb);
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
                        X: xcx - 3.0,
                        Y: xcy - 3.0,
                    },
                    Vector2 {
                        X: xcx + 3.0,
                        Y: xcy + 3.0,
                    },
                    &xc,
                    1.3,
                    rss.as_ref(),
                );
                dc.DrawLine(
                    Vector2 {
                        X: xcx + 3.0,
                        Y: xcy - 3.0,
                    },
                    Vector2 {
                        X: xcx - 3.0,
                        Y: xcy + 3.0,
                    },
                    &xc,
                    1.3,
                    rss.as_ref(),
                );
            }
            let clamped_x = Rect::new(
                x_rect.x,
                x_rect.y.max(list_top),
                x_rect.w,
                (x_rect.bottom().min(list_bot) - x_rect.y.max(list_top)).max(0.0),
            );
            if clamped_x.h > 1.0 {
                hits.push(WidgetHit {
                    rect: clamped_x,
                    action: WidgetAction::NotifDismiss(item.id),
                });
            }
        }

        let clamped_card = Rect::new(
            card.x,
            card.y.max(list_top),
            card.w,
            (card.bottom().min(list_bot) - card.y.max(list_top)).max(0.0),
        );
        if clamped_card.h > 1.0 {
            hits.push(WidgetHit {
                rect: clamped_card,
                action: WidgetAction::NotifOpen(item.id),
            });
        }
    }

    unsafe {
        dc.PopAxisAlignedClip();
    }

    Ok(())
}
