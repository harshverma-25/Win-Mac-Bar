//! **Weather** atmospheric glass popup renderer (sparkline, metrics, 5-day bars, search).

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_weather(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    cache: Option<&WeatherCache>,
    unit: WeatherUnit,
    ui: &crate::widgets::weather::WeatherUiState,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    use super::timer_icons::make_round_stroke;
    use super::weather_icons::{
        draw_location_pin, draw_refresh_icon, draw_search_icon, draw_weather_icon,
    };
    use crate::widgets::weather::WmoKind;

    let kind = cache
        .map(WeatherCache::kind)
        .unwrap_or(WmoKind::PartlyCloudy);
    let is_day = cache.map(|c| c.is_day).unwrap_or(true);
    let phase = ui.anim.phase;
    let lightning = if kind == WmoKind::Thunderstorm {
        ui.anim.lightning_flash()
    } else {
        0.0
    };

    // 1. Living atmospheric gradient wash layered softly over saturated frosted glass.
    let (sky_top, sky_bot) = ui.anim.current_sky(kind, is_day);
    let top_a = if tok.is_dark { 0.44 } else { 0.28 };
    let bot_a = if tok.is_dark { 0.30 } else { 0.18 };
    let stops = [
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 0.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: sky_top.r as f32 / 255.0,
                g: sky_top.g as f32 / 255.0,
                b: sky_top.b as f32 / 255.0,
                a: top_a,
            },
        },
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 1.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: sky_bot.r as f32 / 255.0,
                g: sky_bot.g as f32 / 255.0,
                b: sky_bot.b as f32 / 255.0,
                a: bot_a,
            },
        },
    ];
    if let Ok(sc) = unsafe {
        windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateGradientStopCollection(
            dc,
            &stops,
            windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
            windows::Win32::Graphics::Direct2D::D2D1_EXTEND_MODE_CLAMP,
        )
    } {
        let props = windows::Win32::Graphics::Direct2D::D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: 0.0, Y: 0.0 },
            endPoint: Vector2 {
                X: lw * 0.25,
                Y: lh,
            },
        };
        if let Ok(grad) = unsafe { dc.CreateLinearGradientBrush(&props, None, &sc) } {
            unsafe {
                dc.FillRoundedRectangle(
                    &windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 0.0,
                            top: 0.0,
                            right: lw,
                            bottom: lh,
                        },
                        radiusX: 0.0,
                        radiusY: 0.0,
                    },
                    &grad,
                );
            }
        }
    }
    if lightning > 0.08 {
        let flash_b = make_brush(
            dc,
            Rgba::new(220, 232, 255, (lightning * 52.0).round() as u8),
        )?;
        fill_rr(dc, Rect::new(0.0, 0.0, lw, lh), 0.0, &flash_b);
    }

    let fg_col = if tok.is_dark {
        tok.fg
    } else {
        Rgba::new(20, 24, 34, 255)
    };
    let muted_col = if tok.is_dark {
        Rgba::new(226, 232, 244, 178)
    } else {
        Rgba::new(40, 48, 64, 180)
    };
    let fg = as_brush(&make_brush(dc, fg_col)?)?;
    let muted = as_brush(&make_brush(dc, muted_col)?)?;
    let card_bg_col = if tok.is_dark {
        Rgba::new(255, 255, 255, 16)
    } else {
        Rgba::new(255, 255, 255, 118)
    };
    let card_bd_col = if tok.is_dark {
        Rgba::new(255, 255, 255, 26)
    } else {
        Rgba::new(0, 0, 0, 18)
    };
    let pad = 16.0;
    let cw = lw - pad * 2.0;

    let draw_glass_box = |rect: Rect, r: f32| -> Result<()> {
        let b = make_brush(dc, card_bg_col)?;
        let bd = make_brush(dc, card_bd_col)?;
        fill_rr(dc, rect, r, &b);
        stroke_rr(dc, rect, r, &bd, 0.75);
        Ok(())
    };

    // 2. Header: City selector pill + [°C/°F] + [↻] + [🔍]
    let search_btn_r = Rect::new(lw - pad - 26.0, 12.0, 26.0, 26.0);
    let refresh_btn_r = Rect::new(search_btn_r.x - 32.0, 12.0, 26.0, 26.0);
    let unit_btn_r = Rect::new(refresh_btn_r.x - 40.0, 13.0, 34.0, 24.0);
    let city_max_w = (unit_btn_r.x - pad - 8.0).max(80.0);
    let city_name = cache.map(WeatherCache::display_city).unwrap_or("Set City");
    let city_r = Rect::new(pad, 12.0, city_max_w, 26.0);
    if ui.hovered_action == Some(WidgetAction::WeatherToggleSearch) {
        let hb = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, 26)
            } else {
                Rgba::new(0, 0, 0, 18)
            },
        )?;
        fill_rr(dc, city_r, 9.0, &hb);
    }
    draw_location_pin(dc, factory, city_r.x + 9.0, city_r.y + 13.0, 13.0, fg_col)?;
    text.draw_text(
        dc,
        city_name,
        D2D_RECT_F {
            left: city_r.x + 21.0,
            top: city_r.y,
            right: city_r.right() - 4.0,
            bottom: city_r.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY + 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    hits.push(WidgetHit {
        rect: city_r,
        action: WidgetAction::WeatherToggleSearch,
    });

    // °C / °F pill
    let unit_hov = ui.hovered_action == Some(WidgetAction::WeatherToggleUnit);
    let ub = make_brush(
        dc,
        if unit_hov {
            Rgba::new(255, 255, 255, 38)
        } else {
            card_bg_col
        },
    )?;
    let ubd = make_brush(dc, card_bd_col)?;
    fill_rr(dc, unit_btn_r, 12.0, &ub);
    stroke_rr(dc, unit_btn_r, 12.0, &ubd, 0.75);
    text.draw_text(
        dc,
        unit.symbol(),
        D2D_RECT_F {
            left: unit_btn_r.x,
            top: unit_btn_r.y,
            right: unit_btn_r.right(),
            bottom: unit_btn_r.bottom(),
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
        rect: unit_btn_r,
        action: WidgetAction::WeatherToggleUnit,
    });

    // Refresh circular button (smooth 360° spin while fetching)
    let ref_hov = ui.hovered_action == Some(WidgetAction::WeatherRefresh);
    let rb = make_brush(
        dc,
        if ref_hov {
            Rgba::new(255, 255, 255, 38)
        } else {
            card_bg_col
        },
    )?;
    fill_rr(dc, refresh_btn_r, 13.0, &rb);
    draw_refresh_icon(
        dc,
        factory,
        refresh_btn_r.x + 13.0,
        refresh_btn_r.y + 13.0,
        13.5,
        ui.anim.refresh_spin_deg,
        if ref_hov || ui.is_refreshing {
            fg_col
        } else {
            muted_col
        },
    )?;
    hits.push(WidgetHit {
        rect: refresh_btn_r,
        action: WidgetAction::WeatherRefresh,
    });

    // Search city toggle circular button
    let sea_hov = ui.hovered_action == Some(WidgetAction::WeatherToggleSearch);
    let sb = make_brush(
        dc,
        if ui.search_open {
            Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 85)
        } else if sea_hov {
            Rgba::new(255, 255, 255, 38)
        } else {
            card_bg_col
        },
    )?;
    fill_rr(dc, search_btn_r, 13.0, &sb);
    draw_search_icon(
        dc,
        factory,
        search_btn_r.x + 13.0,
        search_btn_r.y + 13.0,
        13.0,
        if ui.search_open || sea_hov {
            fg_col
        } else {
            muted_col
        },
    )?;
    hits.push(WidgetHit {
        rect: search_btn_r,
        action: WidgetAction::WeatherToggleSearch,
    });

    // 3. Hero living weather scene + temperature + condition + H/L/Feels
    let hero_y = 48.0;
    draw_weather_icon(
        dc,
        factory,
        pad + 38.0,
        hero_y + 39.0,
        64.0,
        kind,
        is_day,
        phase,
        lightning,
    )?;

    let hero_temp = cache
        .map(|c| format_temp_short(c.temp_c, unit))
        .unwrap_or_else(|| "--°".to_owned());
    text.draw_text(
        dc,
        &hero_temp,
        D2D_RECT_F {
            left: pad + 88.0,
            top: hero_y + 2.0,
            right: pad + 188.0,
            bottom: hero_y + 54.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 44.0,
            semibold: true,
            centered: false,
        },
    )?;
    let cond_str = cache
        .map(|c| c.condition.as_str())
        .unwrap_or("Offline · Tap refresh");
    text.draw_text(
        dc,
        cond_str,
        D2D_RECT_F {
            left: pad + 184.0,
            top: hero_y + 16.0,
            right: lw - pad,
            bottom: hero_y + 38.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY + 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    let meta_str = if let Some(c) = cache {
        let mut parts = Vec::new();
        if let Some((hi, lo)) = c.today_hi_lo() {
            parts.push(format!(
                "H:{}  L:{}",
                format_temp_short(hi, unit),
                format_temp_short(lo, unit)
            ));
        }
        if let Some(fl) = c.feels_like_c {
            parts.push(format!("Feels {}", format_temp_short(fl, unit)));
        }
        if parts.is_empty() {
            "Tap ↻ to update forecast".to_owned()
        } else {
            parts.join("  ·  ")
        }
    } else {
        "Search a city or tap ↻".to_owned()
    };
    text.draw_text(
        dc,
        &meta_str,
        D2D_RECT_F {
            left: pad + 90.0,
            top: hero_y + 54.0,
            right: lw - pad,
            bottom: hero_y + 74.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;

    // 4. Hourly forecast card with animated bezier temperature sparkline
    let hr_card = Rect::new(pad, 132.0, cw, 94.0);
    draw_glass_box(hr_card, 13.0)?;
    text.draw_text(
        dc,
        "HOURLY",
        D2D_RECT_F {
            left: hr_card.x + 12.0,
            top: hr_card.y + 6.0,
            right: hr_card.right() - 12.0,
            bottom: hr_card.y + 20.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.0,
            semibold: true,
            centered: false,
        },
    )?;

    if let Some(c) = cache
        && !c.hourly.is_empty()
    {
        let n = c.hourly.len().min(6);
        let col_w = (hr_card.w - 16.0) / n as f32;
        let mut t_min = f64::INFINITY;
        let mut t_max = f64::NEG_INFINITY;
        for h in c.hourly.iter().take(n) {
            t_min = t_min.min(h.temp_c);
            t_max = t_max.max(h.temp_c);
        }
        let span = (t_max - t_min).max(1.0);
        let spark_top = hr_card.y + 68.0;
        let spark_h = 16.0;
        let mut pts = Vec::with_capacity(n);

        for (i, h) in c.hourly.iter().take(n).enumerate() {
            let col_x = hr_card.x + 8.0 + i as f32 * col_w;
            let cx = col_x + col_w * 0.5;
            text.draw_text(
                dc,
                &h.label,
                D2D_RECT_F {
                    left: col_x,
                    top: hr_card.y + 20.0,
                    right: col_x + col_w,
                    bottom: hr_card.y + 33.0,
                },
                if i == 0 { &fg } else { &muted },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: 9.5,
                    semibold: i == 0,
                    centered: true,
                },
            )?;
            let hk = crate::widgets::weather::WmoKind::from_wmo(h.weather_code);
            draw_weather_icon(
                dc,
                factory,
                cx,
                hr_card.y + 42.0,
                16.0,
                hk,
                h.is_day,
                phase,
                0.0,
            )?;
            let t_lbl = format_temp_short(h.temp_c, unit);
            text.draw_text(
                dc,
                &t_lbl,
                D2D_RECT_F {
                    left: col_x,
                    top: hr_card.y + 52.0,
                    right: col_x + col_w,
                    bottom: hr_card.y + 67.0,
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: 10.5,
                    semibold: i == 0,
                    centered: true,
                },
            )?;
            let norm = ((h.temp_c - t_min) / span) as f32;
            let sy = spark_top + spark_h * (1.0 - norm);
            pts.push(Vector2 { X: cx, Y: sy });
        }

        // Smooth sparkline revealed left-to-right on popup open!
        let rev = 1.0 - (1.0 - ui.anim.spark_reveal.clamp(0.0, 1.0)).powi(3);
        let clip_r = hr_card.x + hr_card.w * rev;
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: hr_card.x + 2.0,
                    top: spark_top - 6.0,
                    right: clip_r,
                    bottom: hr_card.bottom() - 2.0,
                },
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }
        let line_b = make_brush(dc, Rgba::new(0x7D, 0xD3, 0xFC, 210))?;
        let rss = make_round_stroke(factory);
        for w in pts.windows(2) {
            unsafe {
                dc.DrawLine(w[0], w[1], &line_b, 1.75, rss.as_ref());
            }
        }
        let dot_b = make_brush(dc, Rgba::new(255, 255, 255, 240))?;
        for (i, p) in pts.iter().enumerate() {
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: *p,
                        radiusX: if i == 0 { 2.8 } else { 1.9 },
                        radiusY: if i == 0 { 2.8 } else { 1.9 },
                    },
                    if i == 0 { &dot_b } else { &line_b },
                );
            }
        }
        unsafe {
            dc.PopAxisAlignedClip();
        }
    } else {
        text.draw_text(
            dc,
            "Hourly forecast loads automatically when online",
            D2D_RECT_F {
                left: hr_card.x + 12.0,
                top: hr_card.y + 34.0,
                right: hr_card.right() - 12.0,
                bottom: hr_card.bottom() - 12.0,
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

    // 5. Four compact bento metric tiles: Humidity · Wind · UV · Pressure
    let my = 236.0;
    let mg = 8.0;
    let mw = (cw - mg * 3.0) / 4.0;
    let hum_val = cache
        .and_then(|c| c.humidity_pct)
        .map(|v| format!("{v}%"))
        .unwrap_or_else(|| "--".to_owned());
    let wind_val = cache
        .and_then(|c| c.wind_kph)
        .map(|v| format!("{:.0}", v.round()))
        .unwrap_or_else(|| "--".to_owned());
    let uv_val = cache
        .and_then(|c| c.uv_index)
        .map(|v| format!("{:.0}", v.round()))
        .unwrap_or_else(|| "--".to_owned());
    let uv_sub = match cache.and_then(|c| c.uv_index) {
        Some(v) if v < 3.0 => "Low",
        Some(v) if v < 6.0 => "Mod",
        Some(v) if v < 8.0 => "High",
        Some(_) => "Very Hi",
        None => "UV",
    };
    let pres_val = cache
        .and_then(|c| c.pressure_hpa)
        .map(|v| format!("{:.0}", v.round()))
        .unwrap_or_else(|| "--".to_owned());
    let metrics = [
        ("HUMID", hum_val, "Moisture"),
        ("WIND", wind_val, "km/h"),
        ("UV IDX", uv_val, uv_sub),
        ("PRESS", pres_val, "hPa"),
    ];
    for (i, (k, val, sub)) in metrics.iter().enumerate() {
        let mr = Rect::new(pad + i as f32 * (mw + mg), my, mw, 56.0);
        draw_glass_box(mr, 11.0)?;
        text.draw_text(
            dc,
            k,
            D2D_RECT_F {
                left: mr.x + 4.0,
                top: mr.y + 6.0,
                right: mr.right() - 4.0,
                bottom: mr.y + 18.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 8.5,
                semibold: true,
                centered: true,
            },
        )?;
        text.draw_text(
            dc,
            val,
            D2D_RECT_F {
                left: mr.x + 4.0,
                top: mr.y + 18.0,
                right: mr.right() - 4.0,
                bottom: mr.y + 39.0,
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
            sub,
            D2D_RECT_F {
                left: mr.x + 4.0,
                top: mr.y + 38.0,
                right: mr.right() - 4.0,
                bottom: mr.bottom() - 4.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 9.0,
                semibold: false,
                centered: true,
            },
        )?;
    }

    // 6. 5-Day forecast card with gradient min→max range bars
    let dy = 302.0;
    let d_card = Rect::new(pad, dy, cw, 126.0);
    draw_glass_box(d_card, 13.0)?;
    text.draw_text(
        dc,
        "5-DAY FORECAST",
        D2D_RECT_F {
            left: d_card.x + 12.0,
            top: d_card.y + 6.0,
            right: d_card.right() - 12.0,
            bottom: d_card.y + 20.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.0,
            semibold: true,
            centered: false,
        },
    )?;

    if let Some(c) = cache
        && !c.daily.is_empty()
    {
        let (wk_lo, wk_hi) = c.week_temp_bounds();
        let trk_b = make_brush(
            dc,
            Rgba::new(255, 255, 255, if tok.is_dark { 26 } else { 32 }),
        )?;
        let dot_b = make_brush(dc, Rgba::new(255, 255, 255, 250))?;
        for (i, d) in c.daily.iter().take(5).enumerate() {
            let ry = d_card.y + 22.0 + i as f32 * 20.0;
            text.draw_text(
                dc,
                &d.day_label,
                D2D_RECT_F {
                    left: d_card.x + 12.0,
                    top: ry,
                    right: d_card.x + 56.0,
                    bottom: ry + 20.0,
                },
                if i == 0 { &fg } else { &muted },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: i == 0,
                    centered: false,
                },
            )?;
            let dk = crate::widgets::weather::WmoKind::from_wmo(d.weather_code);
            draw_weather_icon(
                dc,
                factory,
                d_card.x + 70.0,
                ry + 10.0,
                15.0,
                dk,
                true,
                phase,
                0.0,
            )?;
            let lo_s = format_temp_short(d.min_c, unit);
            let hi_s = format_temp_short(d.max_c, unit);
            text.draw_text(
                dc,
                &lo_s,
                D2D_RECT_F {
                    left: d_card.x + 86.0,
                    top: ry,
                    right: d_card.x + 118.0,
                    bottom: ry + 20.0,
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION,
                    semibold: false,
                    centered: true,
                },
            )?;
            let bar_x = d_card.x + 122.0;
            let bar_w = 114.0;
            let bar_y = ry + 8.0;
            fill_rr(dc, Rect::new(bar_x, bar_y, bar_w, 4.0), 2.0, &trk_b);
            let (s_frac, w_frac) = range_bar_span(d.min_c, d.max_c, wk_lo, wk_hi);
            let rx = bar_x + s_frac * bar_w;
            let rw = (w_frac * bar_w).max(6.0);
            let bar_stops = [
                windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                        r: 0.34,
                        g: 0.72,
                        b: 0.98,
                        a: 1.0,
                    },
                },
                windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                        r: 0.99,
                        g: 0.73,
                        b: 0.24,
                        a: 1.0,
                    },
                },
            ];
            if let Ok(sc) = unsafe {
                windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateGradientStopCollection(
                    dc,
                    &bar_stops,
                    windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
                    windows::Win32::Graphics::Direct2D::D2D1_EXTEND_MODE_CLAMP,
                )
            } {
                let gprops =
                    windows::Win32::Graphics::Direct2D::D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: Vector2 { X: bar_x, Y: bar_y },
                        endPoint: Vector2 {
                            X: bar_x + bar_w,
                            Y: bar_y,
                        },
                    };
                if let Ok(gb) = unsafe { dc.CreateLinearGradientBrush(&gprops, None, &sc) } {
                    unsafe {
                        dc.FillRoundedRectangle(
                            &windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: rx,
                                    top: bar_y,
                                    right: rx + rw,
                                    bottom: bar_y + 4.0,
                                },
                                radiusX: 2.0,
                                radiusY: 2.0,
                            },
                            &gb,
                        );
                    }
                }
            }
            if i == 0 {
                let span = (wk_hi - wk_lo).max(0.5);
                let cur_f = ((c.temp_c - wk_lo) / span).clamp(0.0, 1.0) as f32;
                let dx = bar_x + cur_f * bar_w;
                unsafe {
                    dc.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 {
                                X: dx,
                                Y: bar_y + 2.0,
                            },
                            radiusX: 3.3,
                            radiusY: 3.3,
                        },
                        &dot_b,
                    );
                }
            }
            text.draw_text(
                dc,
                &hi_s,
                D2D_RECT_F {
                    left: d_card.x + 240.0,
                    top: ry,
                    right: d_card.right() - 10.0,
                    bottom: ry + 20.0,
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION,
                    semibold: true,
                    centered: true,
                },
            )?;
        }
    } else {
        text.draw_text(
            dc,
            "5-day outlook will appear once refreshed",
            D2D_RECT_F {
                left: d_card.x + 12.0,
                top: d_card.y + 46.0,
                right: d_card.right() - 12.0,
                bottom: d_card.bottom() - 24.0,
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

    // 7. Quiet freshness footer
    let foot_lbl = if ui.is_refreshing {
        "Updating…".to_owned()
    } else if let Some(ref note) = ui.offline_note {
        note.clone()
    } else if let Some(c) = cache {
        if is_weather_stale(c) {
            format!("{} · Stale", format_age_label(c.ts))
        } else {
            format_age_label(c.ts)
        }
    } else {
        "No cached data".to_owned()
    };
    text.draw_text(
        dc,
        "Open-Meteo",
        D2D_RECT_F {
            left: pad + 2.0,
            top: 433.0,
            right: pad + 110.0,
            bottom: 451.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.0,
            semibold: false,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &foot_lbl,
        D2D_RECT_F {
            left: lw - pad - 150.0,
            top: 433.0,
            right: lw - pad - 2.0,
            bottom: 451.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.0,
            semibold: false,
            centered: false,
        },
    )?;

    // 8. Inline City Search Overlay (drawn cleanly on top when active)
    if ui.search_open || ui.anim.search_expand > 0.04 {
        let ex = ui.anim.search_expand.clamp(0.0, 1.0);
        let row_count = ui.search_results.len().min(5);
        let panel_h = (74.0 + row_count as f32 * 28.0) * ex;
        let panel = Rect::new(pad, 44.0, cw, panel_h.max(36.0));
        let pbg = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(20, 24, 34, 242)
            } else {
                Rgba::new(248, 250, 255, 246)
            },
        )?;
        let pbd = make_brush(
            dc,
            Rgba::new(255, 255, 255, if tok.is_dark { 42 } else { 90 }),
        )?;
        fill_rr(dc, panel, 12.0, &pbg);
        stroke_rr(dc, panel, 12.0, &pbd, 0.9);
        if ex > 0.35 {
            hits.clear();
            // Keep header search toggle clickable to close cleanly.
            hits.push(WidgetHit {
                rect: search_btn_r,
                action: WidgetAction::WeatherToggleSearch,
            });
            hits.push(WidgetHit {
                rect: city_r,
                action: WidgetAction::WeatherToggleSearch,
            });

            let inp = Rect::new(panel.x + 10.0, panel.y + 10.0, panel.w - 20.0, 28.0);
            let ib = make_brush(
                dc,
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 22)
                } else {
                    Rgba::new(0, 0, 0, 14)
                },
            )?;
            fill_rr(dc, inp, 8.0, &ib);
            let caret_on = ((phase * 2.0) as u32).is_multiple_of(2);
            let disp = if ui.search_query.is_empty() {
                "Type city name…".to_owned()
            } else if caret_on {
                format!("{}|", ui.search_query)
            } else {
                ui.search_query.clone()
            };
            text.draw_text(
                dc,
                &disp,
                D2D_RECT_F {
                    left: inp.x + 10.0,
                    top: inp.y,
                    right: inp.right() - 10.0,
                    bottom: inp.bottom(),
                },
                if ui.search_query.is_empty() {
                    &muted
                } else {
                    &fg
                },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY,
                    semibold: false,
                    centered: false,
                },
            )?;

            let mut ry = inp.bottom() + 4.0;
            for (idx, city) in ui.search_results.iter().take(5).enumerate() {
                let rr = Rect::new(panel.x + 6.0, ry, panel.w - 12.0, 26.0);
                let act = WidgetAction::WeatherSelectCity(idx);
                if ui.hovered_action == Some(act) {
                    let hb =
                        make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 64))?;
                    fill_rr(dc, rr, 7.0, &hb);
                }
                text.draw_text(
                    dc,
                    &city.display_label(),
                    D2D_RECT_F {
                        left: rr.x + 10.0,
                        top: rr.y,
                        right: rr.right() - 8.0,
                        bottom: rr.bottom(),
                    },
                    &fg,
                    TextStyle {
                        family: DEFAULT_FONT_FAMILY,
                        size_dip: FONT_CAPTION + 0.5,
                        semibold: false,
                        centered: false,
                    },
                )?;
                hits.push(WidgetHit {
                    rect: rr,
                    action: act,
                });
                ry += 28.0;
            }

            let auto_r = Rect::new(panel.x + 6.0, panel.bottom() - 30.0, panel.w - 12.0, 24.0);
            if ui.hovered_action == Some(WidgetAction::WeatherUseAutoLocation) {
                let hb = make_brush(dc, Rgba::new(255, 255, 255, 26))?;
                fill_rr(dc, auto_r, 7.0, &hb);
            }
            let auto_lbl = if ui.search_loading {
                "Searching cities…"
            } else {
                "Use Auto-Location"
            };
            text.draw_text(
                dc,
                auto_lbl,
                D2D_RECT_F {
                    left: auto_r.x + 10.0,
                    top: auto_r.y,
                    right: auto_r.right() - 10.0,
                    bottom: auto_r.bottom(),
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION,
                    semibold: true,
                    centered: true,
                },
            )?;
            hits.push(WidgetHit {
                rect: auto_r,
                action: WidgetAction::WeatherUseAutoLocation,
            });
        }
    }

    Ok(())
}
