//! **Notification Center** popup renderer (DND, Clear?, scrollable cards, permission guide).

use super::*;

/// Renders the **Notification Center popup** (`340 × 420 DIP`) with DND toggle,
/// Clear All confirmation, scrollable glass cards, hover × dismiss, empty state,
/// and a permission guide if Windows blocks `UserNotificationListener`.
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
