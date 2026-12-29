//! **User Profile** popup renderer.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_user(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    _lh: f32,
    user: &UserState,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let white = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
    let card = Rect::new(12.0, 12.0, lw - 24.0, 68.0);
    draw_bento_card(dc, card, 14.0, false, tok)?;

    let ab = make_brush(dc, tok.accent)?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: card.x + 32.0,
                    Y: card.y + 34.0,
                },
                radiusX: 20.0,
                radiusY: 20.0,
            },
            &ab,
        );
    }
    text.draw_text(
        dc,
        &user.initials,
        D2D_RECT_F {
            left: card.x + 12.0,
            top: card.y + 14.0,
            right: card.x + 52.0,
            bottom: card.y + 54.0,
        },
        &white,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: true,
        },
    )?;
    text.draw_text(
        dc,
        &user.display_name,
        D2D_RECT_F {
            left: card.x + 62.0,
            top: card.y + 17.0,
            right: card.right() - 12.0,
            bottom: card.y + 36.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;
    let accent_b = as_brush(&make_brush(dc, tok.accent)?)?;
    text.draw_text(
        dc,
        if user.has_update {
            "Update available"
        } else {
            "Windows Account"
        },
        D2D_RECT_F {
            left: card.x + 62.0,
            top: card.y + 36.0,
            right: card.right() - 12.0,
            bottom: card.y + 54.0,
        },
        if user.has_update { &accent_b } else { &muted },
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: user.has_update,
            centered: false,
        },
    )?;

    let rows = [
        (
            "settings",
            "WinBar Settings…",
            false,
            WidgetAction::OpenSettings,
        ),
        ("lock", "Lock Screen", false, WidgetAction::UserLock),
        ("dnd", "Sleep", false, WidgetAction::UserSleep),
        ("power", "Restart…", false, WidgetAction::UserRestart),
        ("power", "Shut Down…", true, WidgetAction::UserShutdown),
    ];
    for (i, (ic, lbl, danger, act)) in rows.iter().enumerate() {
        let rr = Rect::new(12.0, 92.0 + i as f32 * 40.0, lw - 24.0, 36.0);
        draw_menu_row(dc, factory, text, rr, ic, lbl, *danger, tok)?;
        hits.push(WidgetHit {
            rect: rr,
            action: *act,
        });
    }
    Ok(())
}
