use super::*;

const INFINITY_BAR_LOGO_PNG: &[u8] = include_bytes!("../../../../assets/infinity-bar-obsidian.png");

pub(super) fn draw_brand_badge(
    dc: &ID2D1DeviceContext,
    r: Rect,
    rad: f32,
    c: &SettingsColors,
) -> Result<()> {
    if let Some(bmp) = crate::media::art::get_or_decode_bitmap(
        dc,
        "infinity-bar-obsidian-logo",
        INFINITY_BAR_LOGO_PNG,
    ) {
        let dst = D2D_RECT_F {
            left: r.x,
            top: r.y,
            right: r.right(),
            bottom: r.bottom(),
        };
        unsafe {
            dc.DrawBitmap(
                &bmp,
                Some(&dst),
                1.0,
                windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
        }
        return Ok(());
    }
    let bbg = make_brush(dc, c.brand_bg)?;
    let bbd = make_brush(dc, c.card_border)?;
    fill_rr(dc, r, rad, &bbg);
    stroke_rr(dc, r, rad, &bbd, 1.0);
    let top_bar = make_brush(dc, c.fg)?;
    let acc_b = make_brush(dc, c.accent)?;
    let pad_x = r.w * 0.19;
    fill_rr(
        dc,
        Rect::new(r.x + pad_x, r.y + r.h * 0.30, r.w - pad_x * 2.0, r.h * 0.16),
        r.h * 0.08,
        &top_bar,
    );
    fill_rr(
        dc,
        Rect::new(r.x + pad_x, r.y + r.h * 0.56, r.w * 0.27, r.h * 0.12),
        r.h * 0.06,
        &acc_b,
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_search_box(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    r: Rect,
    value: &str,
    placeholder: &str,
    focused: bool,
    focus_target: SearchFocus,
    c: &SettingsColors,
    hits: &mut Vec<SettingsHit>,
) -> Result<()> {
    let bg = make_brush(dc, if focused { c.card_bg } else { c.content_bg })?;
    let bd = make_brush(dc, if focused { c.accent } else { c.control_border })?;
    fill_rr(dc, r, 10.0, &bg);
    stroke_rr(dc, r, 10.0, &bd, if focused { 1.4 } else { 0.9 });
    let dim_b = as_brush(&make_brush(dc, c.dim)?)?;
    let fg_b = as_brush(&make_brush(dc, c.fg)?)?;
    draw_catalog_icon(
        dc,
        factory,
        "search",
        r.x + 10.0,
        r.y + (r.h - 13.0) * 0.5,
        13.0,
        if focused { &fg_b } else { &dim_b },
    );
    let text_x = r.x + 28.0;
    let right_pad = if !value.is_empty() { 26.0 } else { 10.0 };
    let display = if value.is_empty() {
        if focused { "" } else { placeholder }
    } else {
        value
    };
    let style = TextStyle {
        family: DEFAULT_FONT_FAMILY,
        size_dip: FONT_BODY,
        semibold: false,
        centered: false,
    };
    text.draw_text(
        dc,
        display,
        D2D_RECT_F {
            left: text_x,
            top: r.y,
            right: r.right() - right_pad,
            bottom: r.bottom(),
        },
        if value.is_empty() && !focused {
            &dim_b
        } else {
            &fg_b
        },
        style,
    )?;
    if focused {
        let tw = if value.is_empty() {
            0.0
        } else {
            text.measure_width(value, style)
        };
        let cx = (text_x + tw + 1.0).min(r.right() - right_pad - 2.0);
        let cb = make_brush(dc, c.accent)?;
        fill_rr(dc, Rect::new(cx, r.y + 8.0, 1.8, r.h - 16.0), 0.9, &cb);
    }
    if !value.is_empty() {
        let cr = Rect::new(r.right() - 24.0, r.y + 4.0, 20.0, r.h - 8.0);
        draw_catalog_icon(dc, factory, "close_x", cr.x + 5.0, cr.y + 7.0, 10.0, &dim_b);
        hits.push(SettingsHit {
            rect: cr,
            action: SettingsAction::ClearSearch(focus_target),
        });
    }
    hits.push(SettingsHit {
        rect: Rect::new(
            r.x,
            r.y,
            r.w - if !value.is_empty() { 24.0 } else { 0.0 },
            r.h,
        ),
        action: SettingsAction::FocusSearch(focus_target),
    });
    Ok(())
}

pub(super) fn draw_chevron_down(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    color: Rgba,
) -> Result<()> {
    let b = make_brush(dc, color)?;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: cx - 4.0,
                Y: cy - 2.0,
            },
            Vector2 { X: cx, Y: cy + 2.0 },
            &b,
            1.4,
            None,
        );
        dc.DrawLine(
            Vector2 { X: cx, Y: cy + 2.0 },
            Vector2 {
                X: cx + 4.0,
                Y: cy - 2.0,
            },
            &b,
            1.4,
            None,
        );
    }
    Ok(())
}

pub(super) fn draw_section_label(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    c: &SettingsColors,
) -> Result<f32> {
    let mb = as_brush(&make_brush(dc, c.muted)?)?;
    text.draw_text(
        dc,
        label,
        D2D_RECT_F {
            left: x + 2.0,
            top: y,
            right: x + w,
            bottom: y + 18.0,
        },
        &mb,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 10.5,
            semibold: true,
            centered: false,
        },
    )?;
    Ok(y + 26.0)
}

pub(super) fn draw_card_frame(dc: &ID2D1DeviceContext, r: Rect, c: &SettingsColors) -> Result<()> {
    let bg = make_brush(dc, c.card_bg)?;
    let bd = make_brush(dc, c.card_border)?;
    fill_rr(dc, r, CARD_RADIUS, &bg);
    stroke_rr(dc, r, CARD_RADIUS, &bd, 1.0);
    Ok(())
}

pub(super) fn draw_divider(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    c: &SettingsColors,
) -> Result<()> {
    let d = make_brush(dc, c.divider)?;
    unsafe {
        dc.DrawLine(
            Vector2 { X: x + 16.0, Y: y },
            Vector2 {
                X: x + w - 16.0,
                Y: y,
            },
            &d,
            1.0,
            None,
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_pill_btn(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    r: Rect,
    label: &str,
    active: bool,
    disabled: bool,
    hovered: bool,
    c: &SettingsColors,
) -> Result<()> {
    let bg_col = if active {
        Rgba::new(c.accent.r, c.accent.g, c.accent.b, 38)
    } else if hovered && !disabled {
        c.control_hover
    } else {
        c.control_bg
    };
    let bg = make_brush(dc, bg_col)?;
    let bd = make_brush(dc, if active { c.accent } else { c.control_border })?;
    let fg = as_brush(&make_brush(dc, if disabled { c.dim } else { c.fg })?)?;
    fill_rr(dc, r, CTRL_RADIUS, &bg);
    stroke_rr(dc, r, CTRL_RADIUS, &bd, 1.0);
    text.draw_text(
        dc,
        label,
        D2D_RECT_F {
            left: r.x + 8.0,
            top: r.y,
            right: r.right() - 8.0,
            bottom: r.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: active,
            centered: true,
        },
    )?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_v2_toggle_row(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    subtitle: Option<&str>,
    on: bool,
    c: &SettingsColors,
    tok: &SemanticTokens,
) -> Result<(f32, Rect)> {
    let rh = if subtitle.is_some() {
        ROW_H_SUB
    } else {
        ROW_H_COMPACT
    };
    let rr = Rect::new(x, y, w, rh);
    let fg = as_brush(&make_brush(dc, c.fg)?)?;
    let muted = as_brush(&make_brush(dc, c.muted)?)?;
    if let Some(sub) = subtitle {
        text.draw_text(
            dc,
            title,
            D2D_RECT_F {
                left: x + 18.0,
                top: y + 10.0,
                right: x + w - 108.0,
                bottom: y + 30.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD,
                semibold: true,
                centered: false,
            },
        )?;
        text.draw_text(
            dc,
            sub,
            D2D_RECT_F {
                left: x + 18.0,
                top: y + 30.0,
                right: x + w - 108.0,
                bottom: y + 52.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.5,
                semibold: false,
                centered: false,
            },
        )?;
    } else {
        text.draw_text(
            dc,
            title,
            D2D_RECT_F {
                left: x + 18.0,
                top: y,
                right: x + w - 108.0,
                bottom: y + rh,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD,
                semibold: true,
                centered: false,
            },
        )?;
    }
    text.draw_text(
        dc,
        if on { "On" } else { "Off" },
        D2D_RECT_F {
            left: x + w - 100.0,
            top: y,
            right: x + w - 64.0,
            bottom: y + rh,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: false,
            centered: true,
        },
    )?;
    let tr = Rect::new(x + w - 56.0, y + (rh - 22.0) * 0.5, 40.0, 22.0);
    draw_toggle(dc, tr, on, false, tok)?;
    Ok((rh, rr))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_v2_combo_row(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    value: &str,
    combo_w: f32,
    hovered: bool,
    c: &SettingsColors,
) -> Result<(f32, Rect)> {
    let rh = ROW_H_COMPACT;
    let fg = as_brush(&make_brush(dc, c.fg)?)?;
    text.draw_text(
        dc,
        title,
        D2D_RECT_F {
            left: x + 18.0,
            top: y,
            right: x + w - combo_w - 30.0,
            bottom: y + rh,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;
    let cr = Rect::new(x + w - combo_w - 16.0, y + 9.0, combo_w, 30.0);
    let bg = make_brush(
        dc,
        if hovered {
            c.control_hover
        } else {
            c.control_bg
        },
    )?;
    let bd = make_brush(dc, c.control_border)?;
    fill_rr(dc, cr, CTRL_RADIUS, &bg);
    stroke_rr(dc, cr, CTRL_RADIUS, &bd, 1.0);
    text.draw_text(
        dc,
        value,
        D2D_RECT_F {
            left: cr.x + 12.0,
            top: cr.y,
            right: cr.right() - 28.0,
            bottom: cr.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: false,
            centered: false,
        },
    )?;
    draw_chevron_down(dc, cr.right() - 15.0, cr.y + cr.h * 0.5, c.muted)?;
    Ok((rh, cr))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_v2_slider_row(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    left_lbl: &str,
    value_lbl: &str,
    ratio: f32,
    c: &SettingsColors,
) -> Result<(f32, Rect)> {
    let rh = ROW_H_COMPACT;
    let fg = as_brush(&make_brush(dc, c.fg)?)?;
    let muted = as_brush(&make_brush(dc, c.muted)?)?;
    text.draw_text(
        dc,
        title,
        D2D_RECT_F {
            left: x + 18.0,
            top: y,
            right: x + w - 280.0,
            bottom: y + rh,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        left_lbl,
        D2D_RECT_F {
            left: x + w - 274.0,
            top: y,
            right: x + w - 230.0,
            bottom: y + rh,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION + 0.5,
            semibold: false,
            centered: true,
        },
    )?;
    let track = Rect::new(x + w - 222.0, y + rh * 0.5 - 2.0, 152.0, 4.0);
    let tr_bg = make_brush(dc, c.slider_track)?;
    fill_rr(dc, track, 2.0, &tr_bg);
    let r = ratio.clamp(0.0, 1.0);
    let fill_b = make_brush(dc, c.accent)?;
    fill_rr(
        dc,
        Rect::new(track.x, track.y, track.w * r, track.h),
        2.0,
        &fill_b,
    );
    let thumb_x = track.x + track.w * r;
    let thumb_y = track.y + 2.0;
    let ring = make_brush(dc, c.thumb_ring)?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: thumb_x,
                    Y: thumb_y,
                },
                radiusX: 7.0,
                radiusY: 7.0,
            },
            &fill_b,
        );
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: thumb_x,
                    Y: thumb_y,
                },
                radiusX: 7.0,
                radiusY: 7.0,
            },
            &ring,
            1.4,
            None,
        );
    }
    text.draw_text(
        dc,
        value_lbl,
        D2D_RECT_F {
            left: x + w - 62.0,
            top: y,
            right: x + w - 16.0,
            bottom: y + rh,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION + 0.5,
            semibold: true,
            centered: true,
        },
    )?;
    let hit = Rect::new(track.x - 8.0, y + 8.0, track.w + 16.0, rh - 16.0);
    Ok((rh, hit))
}

/// Formats clock pill identically to live `AppRuntime::clock_parts()` (`"11:45 AM  •  Mon, 28 Dec"`).
pub(super) fn format_live_style_clock(state: &SettingsState) -> String {
    let cfg = &state.config;
    let lt_date = SimpleDate {
        year: 2026,
        month: 12,
        day: 28,
    };
    let time_str = if cfg.clock_24h {
        if cfg.clock_show_seconds {
            "11:45:08".to_owned()
        } else {
            "11:45".to_owned()
        }
    } else if cfg.clock_show_seconds {
        "11:45:08 AM".to_owned()
    } else {
        "11:45 AM".to_owned()
    };
    let dow = weekday_short(day_of_week_sun0(lt_date.year, lt_date.month, lt_date.day));
    let mon = month_short(lt_date.month);
    let date_str = match (cfg.clock_show_weekday, cfg.clock_show_date) {
        (true, true) => format!("{dow}, {} {mon}", lt_date.day),
        (true, false) => dow.to_owned(),
        (false, true) => format!("{} {mon}", lt_date.day),
        (false, false) => String::new(),
    };
    if date_str.is_empty() {
        time_str
    } else {
        format!("{time_str}  •  {date_str}")
    }
}

/// Renders a crisp **PixelPerch-style standalone setting toggle card** (`r = 10 DIP`).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_toggle_card(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    subtitle: Option<&str>,
    on: bool,
    hovered: bool,
    c: &SettingsColors,
    tok: &SemanticTokens,
) -> Result<(f32, Rect)> {
    let rh = if subtitle.is_some() { 62.0 } else { 52.0 };
    let r = Rect::new(x, y, w, rh);
    let bg = make_brush(dc, if hovered { c.control_bg } else { c.card_bg })?;
    let bd = make_brush(dc, c.card_border)?;
    fill_rr(dc, r, CARD_RADIUS, &bg);
    stroke_rr(dc, r, CARD_RADIUS, &bd, 1.0);
    let (_, hit) = draw_v2_toggle_row(dc, text, x, y, w, title, subtitle, on, c, tok)?;
    Ok((rh, Rect::new(hit.x, hit.y, hit.w, rh)))
}

/// Renders a **PixelPerch-style standalone segmented card** with **bottom accent underline indicator**.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_segmented_card(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    subtitle: Option<&str>,
    options: &[(&str, bool, SettingsAction)],
    hovered: Option<&SettingsAction>,
    c: &SettingsColors,
    hits: &mut Vec<SettingsHit>,
) -> Result<f32> {
    let rh = if subtitle.is_some() { 62.0 } else { 52.0 };
    let r = Rect::new(x, y, w, rh);
    draw_card_frame(dc, r, c)?;

    let fg = as_brush(&make_brush(dc, c.fg)?)?;
    let muted = as_brush(&make_brush(dc, c.muted)?)?;
    let pill_h = 32.0_f32;
    let total_w = (options.len() as f32 * 88.0).clamp(164.0, 340.0);
    let px = x + w - 18.0 - total_w;
    let py = y + (rh - pill_h) * 0.5;
    let right_limit = px - 16.0;

    if let Some(sub) = subtitle {
        text.draw_text(
            dc,
            title,
            D2D_RECT_F {
                left: x + 18.0,
                top: y + 11.0,
                right: right_limit,
                bottom: y + 31.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD,
                semibold: true,
                centered: false,
            },
        )?;
        text.draw_text(
            dc,
            sub,
            D2D_RECT_F {
                left: x + 18.0,
                top: y + 31.0,
                right: right_limit,
                bottom: y + 52.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.5,
                semibold: false,
                centered: false,
            },
        )?;
    } else {
        text.draw_text(
            dc,
            title,
            D2D_RECT_F {
                left: x + 18.0,
                top: y,
                right: right_limit,
                bottom: y + rh,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD,
                semibold: true,
                centered: false,
            },
        )?;
    }

    draw_underline_segmented(
        dc,
        text,
        Rect::new(px, py, total_w, pill_h),
        options,
        hovered,
        c,
        hits,
    )?;
    Ok(rh)
}

/// Draws PixelPerch's signature flat segmented track with a crisp **bottom accent bar** under the active tab.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_underline_segmented(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    track: Rect,
    options: &[(&str, bool, SettingsAction)],
    hovered: Option<&SettingsAction>,
    c: &SettingsColors,
    hits: &mut Vec<SettingsHit>,
) -> Result<()> {
    let fg = as_brush(&make_brush(dc, c.fg)?)?;
    let dim = as_brush(&make_brush(dc, c.muted)?)?;
    let track_bg = make_brush(
        dc,
        if c.is_dark {
            Rgba::new(255, 255, 255, 10)
        } else {
            Rgba::new(0, 0, 0, 10)
        },
    )?;
    let track_bd = make_brush(dc, c.control_border)?;
    fill_rr(dc, track, 8.0, &track_bg);
    stroke_rr(dc, track, 8.0, &track_bd, 0.9);

    let pad = 3.0_f32;
    let seg_w = (track.w - pad * 2.0) / (options.len().max(1) as f32);
    for (i, (opt_lbl, active, action)) in options.iter().enumerate() {
        let sx = track.x + pad + i as f32 * seg_w;
        let seg_r = Rect::new(sx, track.y + pad, seg_w, track.h - pad * 2.0);
        let is_hov = hovered == Some(action);
        if *active {
            let abg = make_brush(
                dc,
                if c.is_dark {
                    Rgba::new(255, 255, 255, 22)
                } else {
                    Rgba::new(255, 255, 255, 235)
                },
            )?;
            fill_rr(dc, seg_r, 6.0, &abg);
            // Signature PixelPerch crisp bottom accent underline bar!
            let bar_w = (seg_r.w * 0.42).clamp(16.0, 26.0);
            let acc_b = make_brush(dc, c.accent)?;
            fill_rr(
                dc,
                Rect::new(
                    seg_r.x + (seg_r.w - bar_w) * 0.5,
                    seg_r.bottom() - 2.5,
                    bar_w,
                    2.5,
                ),
                1.25,
                &acc_b,
            );
        } else if is_hov {
            let hbg = make_brush(
                dc,
                if c.is_dark {
                    Rgba::new(255, 255, 255, 12)
                } else {
                    Rgba::new(0, 0, 0, 10)
                },
            )?;
            fill_rr(dc, seg_r, 6.0, &hbg);
        }
        text.draw_text(
            dc,
            opt_lbl,
            D2D_RECT_F {
                left: seg_r.x + 2.0,
                top: seg_r.y - if *active { 1.0 } else { 0.0 },
                right: seg_r.right() - 2.0,
                bottom: seg_r.bottom() - if *active { 1.0 } else { 0.0 },
            },
            if *active || is_hov { &fg } else { &dim },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.3,
                semibold: *active,
                centered: true,
            },
        )?;
        hits.push(SettingsHit {
            rect: seg_r,
            action: action.clone(),
        });
    }
    Ok(())
}

/// Renders a standalone PixelPerch slider card (`r = 10 DIP`).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_slider_card(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    left_lbl: &str,
    value_lbl: &str,
    ratio: f32,
    c: &SettingsColors,
) -> Result<(f32, Rect)> {
    let r = Rect::new(x, y, w, ROW_H_COMPACT);
    draw_card_frame(dc, r, c)?;
    draw_v2_slider_row(dc, text, x, y, w, title, left_lbl, value_lbl, ratio, c)
}

/// Renders a crisp **PixelPerch-style segmented pill selector row** where every option
/// is visible directly instead of hidden behind a blind click-to-cycle combo box.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_segmented_pill_row(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    options: &[(&str, bool, SettingsAction)],
    hovered: Option<&SettingsAction>,
    c: &SettingsColors,
    hits: &mut Vec<SettingsHit>,
) -> Result<f32> {
    let fg = as_brush(&make_brush(dc, c.fg)?)?;
    text.draw_text(
        dc,
        label,
        D2D_RECT_F {
            left: x + 18.0,
            top: y,
            right: x + w - 280.0,
            bottom: y + ROW_H_COMPACT,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;

    let pill_h = 32.0_f32;
    let total_w = (options.len() as f32 * 84.0).clamp(164.0, 332.0);
    let px = x + w - 18.0 - total_w;
    let py = y + (ROW_H_COMPACT - pill_h) * 0.5;
    draw_underline_segmented(
        dc,
        text,
        Rect::new(px, py, total_w, pill_h),
        options,
        hovered,
        c,
        hits,
    )?;
    Ok(ROW_H_COMPACT)
}
