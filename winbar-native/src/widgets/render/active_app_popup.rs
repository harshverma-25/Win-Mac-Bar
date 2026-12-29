//! **Active App** window-actions popup renderer.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_active_app(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    _lh: f32,
    st: &ActiveAppState,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let div_b = make_brush(dc, tok.divider)?;

    text.draw_text(
        dc,
        st.display_label(),
        D2D_RECT_F {
            left: 14.0,
            top: 14.0,
            right: lw - 76.0,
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
    let chip = Rect::new(lw - 72.0, 14.0, 58.0, 20.0);
    let cbg = make_brush(dc, tok.control_bg)?;
    fill_rr(dc, chip, 10.0, &cbg);
    text.draw_text(
        dc,
        "Focused",
        D2D_RECT_F {
            left: chip.x,
            top: chip.y,
            right: chip.right(),
            bottom: chip.bottom(),
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.5,
            semibold: false,
            centered: true,
        },
    )?;

    let pin_label = if st.is_pinned {
        "Always on Top  ✓"
    } else {
        "Always on Top"
    };
    let rows = [
        ("window_min", "Minimize", false, WidgetAction::AppMinimize),
        (
            "window_max",
            "Maximize / Restore",
            false,
            WidgetAction::AppToggleMaximize,
        ),
        ("pin", pin_label, false, WidgetAction::AppToggleTopmost),
        ("window_close", "Close Window", true, WidgetAction::AppClose),
    ];
    for (i, (ic, lbl, danger, act)) in rows.iter().enumerate() {
        let rr = Rect::new(12.0, 48.0 + i as f32 * 40.0, lw - 24.0, 36.0);
        draw_menu_row(dc, factory, text, rr, ic, lbl, *danger, tok)?;
        hits.push(WidgetHit {
            rect: rr,
            action: *act,
        });
    }
    unsafe {
        dc.DrawLine(
            Vector2 { X: 14.0, Y: 214.0 },
            Vector2 {
                X: lw - 14.0,
                Y: 214.0,
            },
            &div_b,
            1.0,
            None,
        );
    }
    let sr = Rect::new(12.0, 224.0, lw - 24.0, 36.0);
    draw_menu_row(
        dc,
        factory,
        text,
        sr,
        "settings",
        "WinBar Settings…",
        false,
        tok,
    )?;
    hits.push(WidgetHit {
        rect: sr,
        action: WidgetAction::OpenSettings,
    });
    Ok(())
}
