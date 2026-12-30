//! **macOS frosted glass User Profile** popup renderer.
//! Shows the real circular Windows account picture and clean system/power actions.

use super::*;

/// Draws `bytes` clipped neatly inside a circle centered at `(cx, cy)` with radius `r`.
/// Falls back to `None` (caller draws initials) if decoding fails.
pub fn draw_circular_avatar(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    key: &str,
    bytes: &[u8],
    cx: f32,
    cy: f32,
    r: f32,
) -> bool {
    let Some(bmp) = crate::media::art::get_or_decode_bitmap(dc, key, bytes) else {
        return false;
    };
    let Ok(geo) = (unsafe {
        factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
            point: Vector2 { X: cx, Y: cy },
            radiusX: r,
            radiusY: r,
        })
    }) else {
        return false;
    };
    let Ok(layer) = (unsafe { dc.CreateLayer(None) }) else {
        return false;
    };
    let dst = D2D_RECT_F {
        left: cx - r,
        top: cy - r,
        right: cx + r,
        bottom: cy + r,
    };
    unsafe {
        use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;
        let rt: &ID2D1RenderTarget = dc;
        let mut params = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS {
            contentBounds: dst,
            geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
            maskAntialiasMode:
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: windows_numerics::Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS_NONE,
        };
        rt.PushLayer(&params, Some(&layer));
        rt.DrawBitmap(
            &bmp,
            Some(&dst),
            1.0,
            windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
        rt.PopLayer();
        std::mem::ManuallyDrop::drop(&mut params.geometricMask);
    }
    true
}

/// Returns the logical height of the User Profile popup.
pub fn user_popup_height(has_update_banner: bool) -> f32 {
    let banner_h = if has_update_banner { 56.0 } else { 0.0 };
    12.0 + 72.0 + banner_h + 12.0 + 8.0 + 5.0 * 38.0 + 10.0
}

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
    let pad = 12.0_f32;
    let cw = lw - pad * 2.0;

    let glass_fill = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 20)
        } else {
            Rgba::new(255, 255, 255, 155)
        },
    )?;
    let glass_rim = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 42)
        } else {
            Rgba::new(0, 0, 0, 20)
        },
    )?;

    // Top frosted hero card with real circular Windows avatar
    let card = Rect::new(pad, 12.0, cw, 72.0);
    fill_rr(dc, card, 18.0, &glass_fill);
    stroke_rr(dc, card, 18.0, &glass_rim, 0.85);

    let av_cx = card.x + 36.0;
    let av_cy = card.y + 36.0;
    let av_r = 23.0;
    let drew_photo = user.avatar_bytes.as_deref().is_some_and(|b| {
        draw_circular_avatar(dc, factory, "win-user-avatar", b, av_cx, av_cy, av_r)
    });
    if !drew_photo {
        let ab = make_brush(dc, tok.accent)?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: av_cx, Y: av_cy },
                    radiusX: av_r,
                    radiusY: av_r,
                },
                &ab,
            );
        }
        text.draw_text(
            dc,
            &user.initials,
            D2D_RECT_F {
                left: av_cx - av_r,
                top: av_cy - av_r,
                right: av_cx + av_r,
                bottom: av_cy + av_r,
            },
            &white,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 16.0,
                semibold: true,
                centered: true,
            },
        )?;
    }
    // Crisp specular ring around avatar
    let ring_b = make_brush(
        dc,
        Rgba::new(
            tok.accent.r,
            tok.accent.g,
            tok.accent.b,
            if tok.is_dark { 170 } else { 150 },
        ),
    )?;
    unsafe {
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: av_cx, Y: av_cy },
                radiusX: av_r + 1.0,
                radiusY: av_r + 1.0,
            },
            &ring_b,
            1.4,
            None,
        );
    }

    text.draw_text(
        dc,
        &user.display_name,
        D2D_RECT_F {
            left: card.x + 70.0,
            top: card.y + 18.0,
            right: card.right() - 12.0,
            bottom: card.y + 39.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 15.0,
            semibold: true,
            centered: false,
        },
    )?;
    let accent_b = as_brush(&make_brush(dc, tok.accent)?)?;
    let sub_text = if user.update_downloading {
        let pct = (user.update_progress.unwrap_or(0.0).clamp(0.0, 1.0) * 100.0).round() as u32;
        format!("Downloading update… {pct}%")
    } else if let Some(ref tag) = user.update_tag {
        format!("Update {tag} available")
    } else {
        "Windows Account".to_owned()
    };
    text.draw_text(
        dc,
        &sub_text,
        D2D_RECT_F {
            left: card.x + 70.0,
            top: card.y + 39.0,
            right: card.right() - 12.0,
            bottom: card.y + 57.0,
        },
        if user.has_update || user.update_downloading {
            &accent_b
        } else {
            &muted
        },
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: user.has_update || user.update_downloading,
            centered: false,
        },
    )?;

    // Highlighted frosted glass Update banner/button when an update is available or updating.
    let mut y = card.bottom() + 10.0;
    if user.update_tag.is_some() || user.update_downloading || user.update_status.is_some() {
        let ub_r = Rect::new(pad, y, cw, 44.0);
        let ub_bg = make_brush(
            dc,
            Rgba::new(
                tok.accent.r,
                tok.accent.g,
                tok.accent.b,
                if tok.is_dark { 56 } else { 38 },
            ),
        )?;
        let ub_rim = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 175))?;
        fill_rr(dc, ub_r, 14.0, &ub_bg);
        stroke_rr(dc, ub_r, 14.0, &ub_rim, 0.9);

        let btn_lbl = if user.update_downloading {
            let pct = (user.update_progress.unwrap_or(0.0).clamp(0.0, 1.0) * 100.0).round() as u32;
            format!("Updating… {pct}%")
        } else if let Some(ref st) = user.update_status {
            st.clone()
        } else if let Some(ref tag) = user.update_tag {
            format!("Update to {tag}")
        } else {
            "Check for Updates".to_owned()
        };
        text.draw_text(
            dc,
            &btn_lbl,
            D2D_RECT_F {
                left: ub_r.x + 14.0,
                top: ub_r.y,
                right: ub_r.right() - 14.0,
                bottom: ub_r.bottom() - if user.update_downloading { 6.0 } else { 0.0 },
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 12.5,
                semibold: true,
                centered: true,
            },
        )?;
        if user.update_downloading {
            let pct = user.update_progress.unwrap_or(0.0).clamp(0.0, 1.0);
            let track_r = Rect::new(ub_r.x + 14.0, ub_r.bottom() - 8.0, ub_r.w - 28.0, 4.0);
            let trk_b = make_brush(dc, Rgba::new(255, 255, 255, 45))?;
            let fl_b = make_brush(dc, tok.accent)?;
            fill_rr(dc, track_r, 2.0, &trk_b);
            fill_rr(
                dc,
                Rect::new(track_r.x, track_r.y, (track_r.w * pct).max(4.0), 4.0),
                2.0,
                &fl_b,
            );
        } else {
            hits.push(WidgetHit {
                rect: ub_r,
                action: WidgetAction::UserInstallUpdate,
            });
        }
        y = ub_r.bottom() + 10.0;
    } else {
        y = card.bottom() + 12.0;
    }

    // Subtle hairline separator before system rows
    let div_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 24)
        } else {
            Rgba::new(0, 0, 0, 18)
        },
    )?;
    unsafe {
        dc.DrawLine(
            Vector2 { X: pad + 4.0, Y: y },
            Vector2 {
                X: lw - pad - 4.0,
                Y: y,
            },
            &div_b,
            0.8,
            None,
        );
    }
    y += 8.0;

    let rows = [
        (
            "settings",
            "Infinity Bar Settings…",
            false,
            WidgetAction::OpenSettings,
        ),
        ("lock", "Lock Screen", false, WidgetAction::UserLock),
        ("dnd_outline", "Sleep", false, WidgetAction::UserSleep),
        ("power", "Restart…", false, WidgetAction::UserRestart),
        ("power", "Shut Down…", true, WidgetAction::UserShutdown),
    ];
    for (i, (ic, lbl, danger, act)) in rows.iter().enumerate() {
        let rr = Rect::new(pad, y + i as f32 * 38.0, cw, 34.0);
        draw_menu_row(dc, factory, text, rr, ic, lbl, *danger, tok)?;
        hits.push(WidgetHit {
            rect: rr,
            action: *act,
        });
    }
    Ok(())
}
