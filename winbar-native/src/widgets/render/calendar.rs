//! Upgraded glass **Date & Time** popup renderer (`356 × 512 DIP`, `22 DIP` rounded glass).
//!
//! Design:
//! - Ambient accent-tinted linear gradient hero card: crisp `31 DIP` digital clock + `:ss` +
//!   `AM/PM` glass pill + full weekday/date + `58 DIP` live sweeping analog watchface dial.
//! - ISO week / UTC offset strip with properly right-aligned `% of day` + glowing day progress bar.
//! - Smoothly sliding Monday-first 6×7 calendar card with magnetic gliding hover circle and
//!   breathing accent halo on Today.
//! - Frosted contextual date insight card (`Today · Day 365 of 2026` / relative offset) with
//!   morphing **`Copy`** → emerald **`✓ Copied`** ISO pill button.
//! - Sleek **`Date & Time Settings`** footer row with animated chevron nudge.

use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP};
use windows::Win32::Graphics::Direct2D::{
    D2D1_CAP_STYLE_ROUND, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    ID2D1RenderTarget, ID2D1StrokeStyle,
};

use super::*;

const PAD: f32 = 16.0;
const HERO_Y: f32 = 14.0;
const HERO_H: f32 = 90.0;
const CAL_Y: f32 = 164.0;
const CAL_H: f32 = 238.0;

fn rgba_f(c: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: c.a as f32 / 255.0,
    }
}

fn with_alpha(c: Rgba, a: f32) -> Rgba {
    Rgba::new(c.r, c.g, c.b, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn fill_linear_rr(dc: &ID2D1DeviceContext, rect: Rect, radius: f32, start: Rgba, end: Rgba) {
    let stops = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: rgba_f(start),
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: rgba_f(end),
        },
    ];
    let Ok(coll) = (unsafe {
        ID2D1RenderTarget::CreateGradientStopCollection(
            dc,
            &stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )
    }) else {
        return;
    };
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: Vector2 {
            X: rect.x,
            Y: rect.y,
        },
        endPoint: Vector2 {
            X: rect.right(),
            Y: rect.bottom(),
        },
    };
    let Ok(brush) = (unsafe { dc.CreateLinearGradientBrush(&props, None, &coll) }) else {
        return;
    };
    unsafe {
        dc.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: rect.x,
                    top: rect.y,
                    right: rect.right(),
                    bottom: rect.bottom(),
                },
                radiusX: radius,
                radiusY: radius,
            },
            &brush,
        );
    }
}

fn draw_glass_card(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    radius: f32,
    hovered: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let bg = if tok.is_dark {
        if hovered {
            Rgba::new(255, 255, 255, 24)
        } else {
            Rgba::new(255, 255, 255, 11)
        }
    } else if hovered {
        Rgba::new(255, 255, 255, 192)
    } else {
        Rgba::new(255, 255, 255, 128)
    };
    let bd = if tok.is_dark {
        Rgba::new(255, 255, 255, if hovered { 44 } else { 20 })
    } else {
        Rgba::new(0, 0, 0, if hovered { 26 } else { 15 })
    };
    fill_rr(dc, rect, radius, &make_brush(dc, bg)?);
    stroke_rr(dc, rect, radius, &make_brush(dc, bd)?, 0.9);
    Ok(())
}

/// Computes the exact pixel/DIP rectangle for each of the 42 calendar cells.
pub fn calendar_cell_rect(lw: f32, index: usize) -> Rect {
    let cal_card_w = lw - PAD * 2.0;
    let cw = (cal_card_w - 16.0) / 7.0;
    let gx = PAD + 8.0;
    let col = (index % 7) as f32;
    let row = (index / 7) as f32;
    Rect::new(gx + col * cw, CAL_Y + 30.0 + row * 33.5, cw, 31.0)
}

/// Draws a refined minimalist analog watchface dial with sweeping second hand.
#[allow(clippy::too_many_arguments)]
fn draw_analog_dial(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    radius: f32,
    hour: u16,
    minute: u16,
    smooth_second: f32,
    breathe: f32,
    tok: &SemanticTokens,
) -> Result<()> {
    let dial_bg = if tok.is_dark {
        Rgba::new(255, 255, 255, 14)
    } else {
        Rgba::new(255, 255, 255, 185)
    };
    let dial_rim = if tok.is_dark {
        Rgba::new(255, 255, 255, 48)
    } else {
        Rgba::new(15, 23, 42, 34)
    };
    let halo_alpha = (20.0 + breathe * 18.0).round() as u8;
    let halo_b = make_brush(
        dc,
        Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, halo_alpha),
    )?;
    let bg_b = make_brush(dc, dial_bg)?;
    let rim_b = make_brush(dc, dial_rim)?;
    let tick_b = make_brush(
        dc,
        Rgba::new(
            tok.fg_muted.r,
            tok.fg_muted.g,
            tok.fg_muted.b,
            if tok.is_dark { 130 } else { 150 },
        ),
    )?;
    let major_tick_b = make_brush(
        dc,
        Rgba::new(
            tok.fg.r,
            tok.fg.g,
            tok.fg.b,
            if tok.is_dark { 195 } else { 210 },
        ),
    )?;
    let hand_b = make_brush(dc, tok.fg)?;
    let accent_b = make_brush(dc, tok.accent)?;

    let round_style: Option<ID2D1StrokeStyle> = unsafe {
        windows::Win32::Graphics::Direct2D::ID2D1Factory::CreateStrokeStyle(
            factory,
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                ..Default::default()
            },
            None,
        )
        .ok()
    };

    unsafe {
        // Ambient halo
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: radius + 4.0,
                radiusY: radius + 4.0,
            },
            &halo_b,
        );
        // Frosted glass dial face + rim
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: radius,
                radiusY: radius,
            },
            &bg_b,
        );
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: radius,
                radiusY: radius,
            },
            &rim_b,
            1.0,
            None,
        );
        // 12 hour markers
        for i in 0..12 {
            let angle = (i as f32) * (std::f32::consts::TAU / 12.0) - std::f32::consts::FRAC_PI_2;
            let is_major = i % 3 == 0;
            let r_outer = radius - 3.2;
            let r_inner = if is_major { radius - 7.5 } else { radius - 5.2 };
            let (sin_a, cos_a) = angle.sin_cos();
            dc.DrawLine(
                Vector2 {
                    X: cx + cos_a * r_inner,
                    Y: cy + sin_a * r_inner,
                },
                Vector2 {
                    X: cx + cos_a * r_outer,
                    Y: cy + sin_a * r_outer,
                },
                if is_major { &major_tick_b } else { &tick_b },
                if is_major { 1.6 } else { 0.9 },
                round_style.as_ref(),
            );
        }

        // Hour hand
        let h_frac = ((hour % 12) as f32) + (minute as f32 / 60.0) + (smooth_second / 3600.0);
        let h_ang = (h_frac / 12.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let (hs, hc) = h_ang.sin_cos();
        dc.DrawLine(
            Vector2 { X: cx, Y: cy },
            Vector2 {
                X: cx + hc * (radius * 0.48),
                Y: cy + hs * (radius * 0.48),
            },
            &hand_b,
            2.5,
            round_style.as_ref(),
        );

        // Minute hand
        let m_frac = (minute as f32) + (smooth_second / 60.0);
        let m_ang = (m_frac / 60.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let (ms, mc) = m_ang.sin_cos();
        dc.DrawLine(
            Vector2 { X: cx, Y: cy },
            Vector2 {
                X: cx + mc * (radius * 0.70),
                Y: cy + ms * (radius * 0.70),
            },
            &hand_b,
            1.75,
            round_style.as_ref(),
        );

        // Sweeping accent second hand with counterweight tail
        let s_ang = (smooth_second / 60.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let (ss, sc) = s_ang.sin_cos();
        dc.DrawLine(
            Vector2 {
                X: cx - sc * (radius * 0.17),
                Y: cy - ss * (radius * 0.17),
            },
            Vector2 {
                X: cx + sc * (radius * 0.80),
                Y: cy + ss * (radius * 0.80),
            },
            &accent_b,
            1.15,
            round_style.as_ref(),
        );

        // Specular center cap
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: 2.8,
                radiusY: 2.8,
            },
            &accent_b,
        );
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: 1.2,
                radiusY: 1.2,
            },
            &hand_b,
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_calendar(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    today: SimpleDate,
    hour: u16,
    minute: u16,
    second: u16,
    clock_24h: bool,
    cal_view: Option<(i32, u32)>,
    ui: &ClockUiState,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let accent_txt = as_brush(&make_brush(dc, tok.accent)?)?;
    let white = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
    let accent_b = make_brush(dc, tok.accent)?;
    let wp_b = make_brush(dc, tok.control_bg)?;
    let wp_hover_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 28)
        } else {
            Rgba::new(15, 23, 42, 22)
        },
    )?;
    let wp_bd = make_brush(dc, tok.border_subtle)?;
    let emerald = Rgba::new(48, 209, 88, 255);

    let (view_year, view_month) = cal_view.unwrap_or((today.year, today.month));
    let is_viewing_today_month = view_year == today.year && view_month == today.month;
    let breathe = ui.anim.breathe();
    let cw_full = lw - PAD * 2.0;

    // 1. Ambient Accent-Tinted Gradient Hero Card
    let hero_r = Rect::new(PAD, HERO_Y, cw_full, HERO_H);
    let wash_a = with_alpha(tok.accent, if tok.is_dark { 0.22 } else { 0.14 });
    let wash_b = if tok.is_dark {
        Rgba::new(255, 255, 255, 11)
    } else {
        Rgba::new(255, 255, 255, 165)
    };
    fill_linear_rr(dc, hero_r, 18.0, wash_a, wash_b);
    stroke_rr(
        dc,
        hero_r,
        18.0,
        &make_brush(
            dc,
            with_alpha(tok.accent, if tok.is_dark { 0.34 } else { 0.24 }),
        )?,
        0.95,
    );

    let (hm_str, ampm_opt) = if clock_24h {
        (format!("{hour:02}:{minute:02}"), None)
    } else {
        let (h12, ap) = match hour {
            0 => (12, "AM"),
            1..=11 => (hour, "AM"),
            12 => (12, "PM"),
            _ => (hour - 12, "PM"),
        };
        (format!("{h12}:{minute:02}"), Some(ap))
    };
    let sec_str = format!(":{second:02}");

    let hm_style = TextStyle {
        family: DEFAULT_FONT_FAMILY,
        size_dip: 31.0,
        semibold: true,
        centered: false,
    };
    let hm_w = text.measure_width(&hm_str, hm_style);
    text.draw_text(
        dc,
        &hm_str,
        D2D_RECT_F {
            left: hero_r.x + 16.0,
            top: hero_r.y + 14.0,
            right: hero_r.x + 16.0 + hm_w + 6.0,
            bottom: hero_r.y + 52.0,
        },
        &fg,
        hm_style,
    )?;

    let sec_x = hero_r.x + 16.0 + hm_w + 1.0;
    let sec_style = TextStyle {
        family: DEFAULT_FONT_FAMILY,
        size_dip: 17.0,
        semibold: true,
        centered: false,
    };
    let sec_w = text.measure_width(&sec_str, sec_style);
    text.draw_text(
        dc,
        &sec_str,
        D2D_RECT_F {
            left: sec_x,
            top: hero_r.y + 24.0,
            right: sec_x + sec_w + 6.0,
            bottom: hero_r.y + 48.0,
        },
        &accent_txt,
        sec_style,
    )?;

    if let Some(ap) = ampm_opt {
        let ap_r = Rect::new(sec_x + sec_w + 6.0, hero_r.y + 27.0, 30.0, 17.5);
        fill_rr(
            dc,
            ap_r,
            6.0,
            &make_brush(dc, with_alpha(tok.accent, 0.22))?,
        );
        stroke_rr(
            dc,
            ap_r,
            6.0,
            &make_brush(dc, with_alpha(tok.accent, 0.48))?,
            0.8,
        );
        text.draw_text(
            dc,
            ap,
            D2D_RECT_F {
                left: ap_r.x,
                top: ap_r.y,
                right: ap_r.right(),
                bottom: ap_r.bottom(),
            },
            &accent_txt,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 9.5,
                semibold: true,
                centered: true,
            },
        )?;
    }

    let dow = weekday_full(day_of_week_sun0(today.year, today.month, today.day));
    let date_sub = format!(
        "{dow}, {} {}, {}",
        month_name(today.month),
        today.day,
        today.year
    );
    text.draw_text(
        dc,
        &date_sub,
        D2D_RECT_F {
            left: hero_r.x + 16.0,
            top: hero_r.y + 55.0,
            right: hero_r.right() - 82.0,
            bottom: hero_r.y + 76.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: false,
            centered: false,
        },
    )?;

    draw_analog_dial(
        dc,
        factory,
        hero_r.right() - 44.0,
        hero_r.y + hero_r.h * 0.5,
        29.0,
        hour,
        minute,
        ui.anim.smooth_second,
        breathe,
        tok,
    )?;

    // 2. ISO Week / UTC Offset & Right-Aligned Day Progress Bar
    let strip_y = hero_r.bottom() + 9.0;
    let wk = iso_week_number(today);
    let badge_lbl = format!("W{wk:02} · Local · {}", ui.utc_offset);
    let sec_of_day = (hour as f32) * 3600.0 + (minute as f32) * 60.0 + ui.anim.smooth_second;
    let day_pct = (sec_of_day / 86_400.0).clamp(0.0, 1.0);
    let pct_lbl = format!("{:.0}% of day", day_pct * 100.0);
    let cap_style = TextStyle {
        family: DEFAULT_FONT_FAMILY,
        size_dip: FONT_CAPTION - 0.25,
        semibold: true,
        centered: false,
    };
    let pct_w = text.measure_width(&pct_lbl, cap_style);

    text.draw_text(
        dc,
        &badge_lbl,
        D2D_RECT_F {
            left: PAD + 2.0,
            top: strip_y,
            right: lw - PAD - pct_w - 10.0,
            bottom: strip_y + 15.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.25,
            semibold: false,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &pct_lbl,
        D2D_RECT_F {
            left: lw - PAD - 2.0 - pct_w,
            top: strip_y,
            right: lw - PAD,
            bottom: strip_y + 15.0,
        },
        &accent_txt,
        cap_style,
    )?;

    let bar_r = Rect::new(PAD + 2.0, strip_y + 17.0, cw_full - 4.0, 4.0);
    let track_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 22)
        } else {
            Rgba::new(15, 23, 42, 18)
        },
    )?;
    fill_rr(dc, bar_r, 2.0, &track_b);
    let fill_w = (bar_r.w * day_pct).max(4.0);
    let fill_r = Rect::new(bar_r.x, bar_r.y, fill_w, bar_r.h);
    fill_linear_rr(dc, fill_r, 2.0, with_alpha(tok.accent, 0.72), tok.accent);
    // Subtle luminous end-cap dot on the day progress bar.
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: fill_r.right(),
                    Y: bar_r.y + bar_r.h * 0.5,
                },
                radiusX: 3.1,
                radiusY: 3.1,
            },
            &accent_b,
        );
    }

    // 3. Month Navigation Bar (grouped rounded glass cluster)
    let nav_y = strip_y + 29.0;
    let slide_eased = ui.anim.month_slide_eased();
    let slide_dx = ui.anim.month_slide_dir * (1.0 - slide_eased) * 20.0;
    let slide_alpha = 0.35 + 0.65 * slide_eased;

    let heading_fg = as_brush(&make_brush(
        dc,
        Rgba::new(
            tok.fg.r,
            tok.fg.g,
            tok.fg.b,
            (tok.fg.a as f32 * slide_alpha).round() as u8,
        ),
    )?)?;
    text.draw_text(
        dc,
        &format!("{} {view_year}", month_name(view_month)),
        D2D_RECT_F {
            left: PAD + 2.0 + slide_dx * 0.45,
            top: nav_y,
            right: lw - 126.0,
            bottom: nav_y + 26.0,
        },
        &heading_fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 2.0,
            semibold: true,
            centered: false,
        },
    )?;

    let next_r = Rect::new(lw - PAD - 26.0, nav_y, 26.0, 26.0);
    let today_pill = Rect::new(next_r.x - 56.0, nav_y, 52.0, 26.0);
    let prev_r = Rect::new(today_pill.x - 30.0, nav_y, 26.0, 26.0);

    let prev_hov = ui.hovered_action == Some(WidgetAction::CalendarPrevMonth);
    let next_hov = ui.hovered_action == Some(WidgetAction::CalendarNextMonth);
    let today_hov = ui.hovered_action == Some(WidgetAction::CalendarToday);

    draw_glass_card(dc, prev_r, 8.5, prev_hov, tok)?;
    draw_catalog_icon(
        dc,
        factory,
        "chevron_left",
        prev_r.x + 6.5,
        prev_r.y + 6.5,
        13.0,
        &fg,
    );
    hits.push(WidgetHit {
        rect: prev_r,
        action: WidgetAction::CalendarPrevMonth,
    });

    if !is_viewing_today_month {
        let ab = make_brush(
            dc,
            with_alpha(tok.accent, if today_hov { 0.30 } else { 0.18 }),
        )?;
        let abd = make_brush(dc, with_alpha(tok.accent, 0.55))?;
        fill_rr(dc, today_pill, 8.5, &ab);
        stroke_rr(dc, today_pill, 8.5, &abd, 0.9);
    } else {
        draw_glass_card(dc, today_pill, 8.5, today_hov, tok)?;
    }
    text.draw_text(
        dc,
        "Today",
        D2D_RECT_F {
            left: today_pill.x,
            top: today_pill.y,
            right: today_pill.right(),
            bottom: today_pill.bottom(),
        },
        if !is_viewing_today_month {
            &accent_txt
        } else {
            &fg
        },
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: true,
            centered: true,
        },
    )?;
    hits.push(WidgetHit {
        rect: today_pill,
        action: WidgetAction::CalendarToday,
    });

    draw_glass_card(dc, next_r, 8.5, next_hov, tok)?;
    draw_catalog_icon(
        dc,
        factory,
        "chevron_right",
        next_r.x + 6.5,
        next_r.y + 6.5,
        13.0,
        &fg,
    );
    hits.push(WidgetHit {
        rect: next_r,
        action: WidgetAction::CalendarNextMonth,
    });

    // 4. Interactive 6×7 Calendar Glass Card (Monday-first)
    let cal_card = Rect::new(PAD, CAL_Y, cw_full, CAL_H);
    draw_glass_card(dc, cal_card, 16.0, false, tok)?;
    let cw = (cal_card.w - 16.0) / 7.0;
    let gx = cal_card.x + 8.0;
    let today_mon0 = ((day_of_week_sun0(today.year, today.month, today.day) + 6) % 7) as usize;

    for (i, lbl) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
        .iter()
        .enumerate()
    {
        let is_today_col = is_viewing_today_month && i == today_mon0;
        text.draw_text(
            dc,
            lbl,
            D2D_RECT_F {
                left: gx + i as f32 * cw,
                top: cal_card.y + 8.0,
                right: gx + (i + 1) as f32 * cw,
                bottom: cal_card.y + 26.0,
            },
            if is_today_col { &accent_txt } else { &muted },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: is_today_col,
                centered: true,
            },
        )?;
    }

    unsafe {
        dc.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: cal_card.x + 2.0,
                top: cal_card.y + 26.0,
                right: cal_card.right() - 2.0,
                bottom: cal_card.bottom() - 2.0,
            },
            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );
    }

    // Smooth magnetic gliding hover circle
    if ui.anim.hover_cell_alpha > 0.01 {
        let ha = (ui.anim.hover_cell_alpha * if tok.is_dark { 30.0 } else { 20.0 }).round() as u8;
        let h_fill = make_brush(dc, Rgba::new(tok.fg.r, tok.fg.g, tok.fg.b, ha))?;
        let h_ring = make_brush(
            dc,
            Rgba::new(
                tok.fg.r,
                tok.fg.g,
                tok.fg.b,
                (ui.anim.hover_cell_alpha * 52.0).round() as u8,
            ),
        )?;
        unsafe {
            let e = D2D1_ELLIPSE {
                point: Vector2 {
                    X: ui.anim.hover_cell_x,
                    Y: ui.anim.hover_cell_y,
                },
                radiusX: 14.2,
                radiusY: 14.2,
            };
            dc.FillEllipse(&e, &h_fill);
            dc.DrawEllipse(&e, &h_ring, 0.9, None);
        }
    }

    let grid = build_calendar_grid_mon0(view_year, view_month, today);
    let halo_r = 15.8 + breathe * 1.9;
    let halo_a = (32.0 + breathe * 26.0).round() as u8;
    let halo_b = make_brush(
        dc,
        Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, halo_a),
    )?;
    let ring_b = make_brush(
        dc,
        with_alpha(tok.accent, if tok.is_dark { 0.62 } else { 0.52 }),
    )?;
    let sel_fill_b = make_brush(
        dc,
        with_alpha(tok.accent, if tok.is_dark { 0.20 } else { 0.14 }),
    )?;
    let cell_fg_b = as_brush(&make_brush(
        dc,
        Rgba::new(
            tok.fg.r,
            tok.fg.g,
            tok.fg.b,
            (tok.fg.a as f32 * slide_alpha).round() as u8,
        ),
    )?)?;
    let cell_muted_b = as_brush(&make_brush(
        dc,
        Rgba::new(
            tok.fg_muted.r,
            tok.fg_muted.g,
            tok.fg_muted.b,
            (tok.fg_muted.a as f32 * slide_alpha).round() as u8,
        ),
    )?)?;
    let dim_out_b = as_brush(&make_brush(
        dc,
        Rgba::new(
            tok.fg_muted.r,
            tok.fg_muted.g,
            tok.fg_muted.b,
            ((if tok.is_dark { 92.0 } else { 102.0 }) * slide_alpha).round() as u8,
        ),
    )?)?;

    for (idx, cell) in grid.iter().enumerate() {
        let r = calendar_cell_rect(lw, idx);
        let is_weekend = (idx % 7) >= 5;
        let is_selected = ui.selected_date == Some(cell.date) && !cell.is_today;
        let cx = r.x + r.w * 0.5 + slide_dx;
        let cy = r.y + r.h * 0.5;

        if cell.is_today {
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: cx, Y: cy },
                        radiusX: halo_r,
                        radiusY: halo_r,
                    },
                    &halo_b,
                );
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: cx, Y: cy },
                        radiusX: 15.2,
                        radiusY: 15.2,
                    },
                    &ring_b,
                    1.15,
                    None,
                );
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: cx, Y: cy },
                        radiusX: 13.0,
                        radiusY: 13.0,
                    },
                    &accent_b,
                );
            }
        } else if is_selected {
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: cx, Y: cy },
                        radiusX: 13.6,
                        radiusY: 13.6,
                    },
                    &sel_fill_b,
                );
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: cx, Y: cy },
                        radiusX: 13.6,
                        radiusY: 13.6,
                    },
                    &ring_b,
                    1.2,
                    None,
                );
            }
        }

        text.draw_text(
            dc,
            &format!("{}", cell.date.day),
            D2D_RECT_F {
                left: r.x + slide_dx,
                top: r.y,
                right: r.right() + slide_dx,
                bottom: r.bottom(),
            },
            if cell.is_today {
                &white
            } else if is_selected {
                &accent_txt
            } else if !cell.in_current_month {
                &dim_out_b
            } else if is_weekend {
                &cell_muted_b
            } else {
                &cell_fg_b
            },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY - 0.25,
                semibold: cell.is_today || is_selected,
                centered: true,
            },
        )?;

        hits.push(WidgetHit {
            rect: r,
            action: WidgetAction::CalendarSelectDay(cell.date),
        });
    }

    unsafe {
        dc.PopAxisAlignedClip();
    }

    // 5. Frosted Contextual Date Insight Card + Animated Copy ISO Pill
    let active_date = ui.selected_date.unwrap_or(today);
    let insight_r = Rect::new(PAD, cal_card.bottom() + 10.0, cw_full, 46.0);
    draw_glass_card(dc, insight_r, 13.0, false, tok)?;

    let footer_main = if active_date == today {
        let doy = day_of_year(today);
        format!("Today · Day {doy} of {}", today.year)
    } else {
        let diff = days_between(today, active_date);
        let rel = match diff {
            1 => "Tomorrow".to_owned(),
            -1 => "Yesterday".to_owned(),
            d if d > 1 => format!("In {d} days"),
            d => format!("{} days ago", -d),
        };
        let dw = weekday_short(day_of_week_sun0(
            active_date.year,
            active_date.month,
            active_date.day,
        ));
        format!(
            "{dw}, {} {} · {rel}",
            month_short(active_date.month),
            active_date.day
        )
    };
    let footer_sub = format!(
        "ISO {} · W{:02}",
        crate::widgets::clock::format_iso_date(active_date),
        iso_week_number(active_date)
    );

    let copied_a = ui.anim.copied_badge_alpha();
    let copy_hov = ui.hovered_action == Some(WidgetAction::CopyTodayIso);
    let copy_w = if copied_a > 0.05 { 80.0 } else { 64.0 };
    let copy_r = Rect::new(
        insight_r.right() - copy_w - 8.0,
        insight_r.y + 9.0,
        copy_w,
        28.0,
    );

    text.draw_text(
        dc,
        &footer_main,
        D2D_RECT_F {
            left: insight_r.x + 12.0,
            top: insight_r.y + 7.0,
            right: copy_r.x - 8.0,
            bottom: insight_r.y + 25.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: true,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &footer_sub,
        D2D_RECT_F {
            left: insight_r.x + 12.0,
            top: insight_r.y + 24.0,
            right: copy_r.x - 8.0,
            bottom: insight_r.y + 40.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.25,
            semibold: false,
            centered: false,
        },
    )?;

    if copied_a > 0.05 {
        let cb_bg = make_brush(dc, with_alpha(emerald, copied_a * 0.20))?;
        let cb_bd = make_brush(dc, with_alpha(emerald, copied_a * 0.65))?;
        let em_txt = as_brush(&make_brush(dc, emerald)?)?;
        fill_rr(dc, copy_r, 8.5, &cb_bg);
        stroke_rr(dc, copy_r, 8.5, &cb_bd, 1.0);
        draw_catalog_icon(
            dc,
            factory,
            "check",
            copy_r.x + 9.0,
            copy_r.y + 7.5,
            13.0,
            &em_txt,
        );
        text.draw_text(
            dc,
            "Copied",
            D2D_RECT_F {
                left: copy_r.x + 25.0,
                top: copy_r.y,
                right: copy_r.right() - 6.0,
                bottom: copy_r.bottom(),
            },
            &em_txt,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: true,
                centered: false,
            },
        )?;
    } else {
        fill_rr(dc, copy_r, 8.5, if copy_hov { &wp_hover_b } else { &wp_b });
        stroke_rr(dc, copy_r, 8.5, &wp_bd, 0.9);
        draw_catalog_icon(
            dc,
            factory,
            "clipboard",
            copy_r.x + 9.0,
            copy_r.y + 7.5,
            13.0,
            &fg,
        );
        text.draw_text(
            dc,
            "Copy",
            D2D_RECT_F {
                left: copy_r.x + 25.0,
                top: copy_r.y,
                right: copy_r.right() - 6.0,
                bottom: copy_r.bottom(),
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: true,
                centered: false,
            },
        )?;
    }
    hits.push(WidgetHit {
        rect: copy_r,
        action: WidgetAction::CopyTodayIso,
    });

    // 6. Sleek Date & Time Settings Footer Row
    let settings_hov = ui.hovered_action == Some(WidgetAction::OpenDateTimeSettings);
    let btn = Rect::new(PAD, lh - 44.0, cw_full, 32.0);
    draw_glass_card(dc, btn, 10.5, settings_hov, tok)?;
    draw_catalog_icon(
        dc,
        factory,
        "settings",
        btn.x + 12.0,
        btn.y + 9.0,
        14.0,
        if settings_hov { &fg } else { &muted },
    );
    text.draw_text(
        dc,
        "Date & Time Settings",
        D2D_RECT_F {
            left: btn.x + 34.0,
            top: btn.y,
            right: btn.right() - 28.0,
            bottom: btn.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: true,
            centered: false,
        },
    )?;
    draw_catalog_icon(
        dc,
        factory,
        "chevron_right",
        btn.right() - (if settings_hov { 20.0 } else { 23.0 }),
        btn.y + 9.5,
        13.0,
        if settings_hov { &accent_txt } else { &muted },
    );
    hits.push(WidgetHit {
        rect: btn,
        action: WidgetAction::OpenDateTimeSettings,
    });
    Ok(())
}
