//! **Pomodoro Timer** popup renderer (Apple Watch Chronograph dial & phase controls).

use super::*;

/// Returns the semantic target accent color for the current Pomodoro timer state & phase.
pub fn timer_target_color(
    status: crate::widgets::timer::TimerStatus,
    phase: TimerPhase,
    _tok: &SemanticTokens,
) -> Rgba {
    use crate::widgets::timer::TimerStatus;
    match status {
        TimerStatus::Expired => Rgba::new(0xF8, 0x71, 0x71, 255),
        TimerStatus::Paused => Rgba::new(0xFB, 0xBF, 0x24, 255),
        _ => match phase {
            TimerPhase::Focus => Rgba::new(0xB7, 0x94, 0xF4, 255),
            TimerPhase::ShortBreak => Rgba::new(0x34, 0xD3, 0x99, 255),
            TimerPhase::LongBreak => Rgba::new(0x38, 0xBD, 0xF8, 255),
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_timer(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    _lh: f32,
    timer: &mut TimerState,
    ui: &TimerUiState,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    use super::clipboard_icons::{draw_pause_icon, draw_play_icon};
    use super::timer_icons::{draw_reset_icon, draw_true_arc, make_round_stroke};
    use crate::widgets::timer::TimerStatus;

    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let pad = 18.0;
    let cw = lw - pad * 2.0;
    let target_col = timer_target_color(timer.status, timer.phase, tok);
    let accent = ui.anim.current_color(target_col);
    let round_ss = make_round_stroke(factory);
    let is_running = timer.status == TimerStatus::Running;
    let is_expired = timer.status == TimerStatus::Expired;
    let breath = if is_running || is_expired {
        0.5 + 0.5 * ui.anim.breath_phase.sin()
    } else {
        0.0
    };

    // 1. Clean header: "Timer" + tiny glowing dot status indicator (no boxy border).
    text.draw_text(
        dc,
        "Timer",
        D2D_RECT_F {
            left: pad,
            top: 13.0,
            right: lw - 110.0,
            bottom: 35.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 1.5,
            semibold: true,
            centered: false,
        },
    )?;
    let status_lbl = match timer.status {
        TimerStatus::Running => match timer.phase {
            TimerPhase::Focus => "Focusing",
            TimerPhase::ShortBreak => "Short Break",
            TimerPhase::LongBreak => "Long Break",
        },
        TimerStatus::Paused => "Paused",
        TimerStatus::Expired => "Done!",
        TimerStatus::Idle => "Ready",
    };
    let lbl_w = text.measure_width(
        status_lbl,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: true,
            centered: false,
        },
    );
    let dot_x = lw - pad - lbl_w - 10.0;
    let dot_y = 24.0;
    if is_running || is_expired {
        let halo_b = make_brush(
            dc,
            Rgba::new(
                accent.r,
                accent.g,
                accent.b,
                (38.0 + 44.0 * breath).round() as u8,
            ),
        )?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: dot_x, Y: dot_y },
                    radiusX: 5.5 + 1.8 * breath,
                    radiusY: 5.5 + 1.8 * breath,
                },
                &halo_b,
            );
        }
    }
    let dot_b = make_brush(
        dc,
        if timer.status == TimerStatus::Idle {
            Rgba::new(tok.fg_muted.r, tok.fg_muted.g, tok.fg_muted.b, 160)
        } else {
            accent
        },
    )?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: dot_x, Y: dot_y },
                radiusX: 3.1,
                radiusY: 3.1,
            },
            &dot_b,
        );
    }
    let st_txt_b = as_brush(&make_brush(
        dc,
        if timer.status == TimerStatus::Idle {
            tok.fg_muted
        } else {
            accent
        },
    )?)?;
    text.draw_text(
        dc,
        status_lbl,
        D2D_RECT_F {
            left: dot_x + 7.5,
            top: 13.0,
            right: lw - pad + 2.0,
            bottom: 35.0,
        },
        &st_txt_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: true,
            centered: false,
        },
    )?;

    // 2. Raised frosted Apple-glass segmented phase selector: Focus | Short | Long.
    let seg_r = Rect::new(pad, 44.0, cw, 34.0);
    let seg_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 13)
        } else {
            Rgba::new(0, 0, 0, 10)
        },
    )?;
    let seg_bd = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 18)
        } else {
            Rgba::new(0, 0, 0, 14)
        },
    )?;
    fill_rr(dc, seg_r, 17.0, &seg_bg);
    stroke_rr(dc, seg_r, 17.0, &seg_bd, 0.75);

    let tw = (seg_r.w - 6.0) / 3.0;
    let slide = ui.anim.tab_pos.clamp(0.0, 2.0);
    let thumb_r = Rect::new(seg_r.x + 3.0 + slide * tw, seg_r.y + 3.0, tw, seg_r.h - 6.0);
    let thumb_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 30)
        } else {
            Rgba::new(255, 255, 255, 224)
        },
    )?;
    let thumb_tint = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, 26))?;
    let thumb_bd = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 48)
        } else {
            Rgba::new(0, 0, 0, 22)
        },
    )?;
    fill_rr(dc, thumb_r, 14.0, &thumb_bg);
    fill_rr(dc, thumb_r, 14.0, &thumb_tint);
    stroke_rr(dc, thumb_r, 14.0, &thumb_bd, 0.75);

    for (idx, phase) in [
        TimerPhase::Focus,
        TimerPhase::ShortBreak,
        TimerPhase::LongBreak,
    ]
    .iter()
    .enumerate()
    {
        let tr = Rect::new(
            seg_r.x + 3.0 + idx as f32 * tw,
            seg_r.y + 3.0,
            tw,
            seg_r.h - 6.0,
        );
        let act = WidgetAction::TimerPhase(*phase);
        let selected = timer.phase == *phase;
        let lbl = match phase {
            TimerPhase::Focus => "Focus",
            TimerPhase::ShortBreak => "Short",
            TimerPhase::LongBreak => "Long",
        };
        text.draw_text(
            dc,
            lbl,
            D2D_RECT_F {
                left: tr.x,
                top: tr.y,
                right: tr.right(),
                bottom: tr.bottom(),
            },
            if selected || ui.hovered_action == Some(act) {
                &fg
            } else {
                &muted
            },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY - 0.5,
                semibold: selected,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: tr,
            action: act,
        });
    }

    // 3. Luxury 164 DIP Chronograph Dial (ambient glow + 60 ticks + true rounded-cap arc).
    let cx = lw * 0.5;
    let cy = 180.0;
    let ring_r = 74.0;
    let stroke_w = 6.5;
    let prog = ui.anim.display_progress.clamp(0.0, 1.0);
    let start_a = -std::f32::consts::FRAC_PI_2;
    let sweep = prog * std::f32::consts::TAU;

    // 3a. Soft breathing ambient radial glow behind the dial.
    let glow_a = if is_running || is_expired {
        0.13 + 0.10 * breath
    } else {
        0.075
    };
    let glow_r = 96.0 + 9.0 * breath;
    let stops = [
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 0.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: accent.r as f32 / 255.0,
                g: accent.g as f32 / 255.0,
                b: accent.b as f32 / 255.0,
                a: glow_a,
            },
        },
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 0.62,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: accent.r as f32 / 255.0,
                g: accent.g as f32 / 255.0,
                b: accent.b as f32 / 255.0,
                a: glow_a * 0.32,
            },
        },
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 1.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: accent.r as f32 / 255.0,
                g: accent.g as f32 / 255.0,
                b: accent.b as f32 / 255.0,
                a: 0.0,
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
        let rprops = windows::Win32::Graphics::Direct2D::D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: Vector2 { X: cx, Y: cy },
            gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
            radiusX: glow_r,
            radiusY: glow_r,
        };
        if let Ok(rad_b) = unsafe { dc.CreateRadialGradientBrush(&rprops, None, &sc) } {
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: cx, Y: cy },
                        radiusX: glow_r,
                        radiusY: glow_r,
                    },
                    &rad_b,
                );
            }
        }
    }

    // 3b. Start shockwave ring pulse when Play is clicked.
    if ui.anim.start_pulse_t < 1.0 {
        let t = ui.anim.start_pulse_t.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let pr = ring_r + 2.0 + 22.0 * ease;
        let pa = ((1.0 - t) * 145.0).round().clamp(0.0, 255.0) as u8;
        let pb = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, pa))?;
        unsafe {
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: pr,
                    radiusY: pr,
                },
                &pb,
                2.0 * (1.0 - 0.5 * ease),
                None,
            );
        }
    }

    // 3c. Triple staggered completion ripples when expired.
    if ui.anim.ripple_active || is_expired {
        let base_t = if ui.anim.ripple_active {
            ui.anim.ripple_t
        } else {
            (ui.anim.breath_phase / std::f32::consts::TAU).clamp(0.0, 1.0)
        };
        for offset in [0.0_f32, 0.33, 0.66] {
            let rt = (base_t + offset) % 1.0;
            let rr = ring_r + 5.0 + 24.0 * rt;
            let ra = ((1.0 - rt).powf(1.4) * 120.0).round().clamp(0.0, 255.0) as u8;
            if ra > 2 {
                let rip_b = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, ra))?;
                unsafe {
                    dc.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 { X: cx, Y: cy },
                            radiusX: rr,
                            radiusY: rr,
                        },
                        &rip_b,
                        1.8,
                        None,
                    );
                }
            }
        }
    }

    // 3d. 60 chronograph radial rim ticks (lit inside remaining arc, quiet outside).
    let tick_outer = ring_r + 12.5;
    let tick_maj_b = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, 128))?;
    let tick_min_b = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, 70))?;
    let tick_dim_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 28)
        } else {
            Rgba::new(0, 0, 0, 24)
        },
    )?;
    for i in 0..60 {
        let frac = i as f32 / 60.0;
        let a = start_a + frac * std::f32::consts::TAU;
        let is_major = i % 5 == 0;
        let len = if is_major { 4.8 } else { 2.4 };
        let r0 = tick_outer - len;
        let lit = prog > 0.002 && frac <= prog + 0.002;
        let tb = if lit {
            if is_major { &tick_maj_b } else { &tick_min_b }
        } else {
            &tick_dim_b
        };
        let sw_t = if is_major { 1.35 } else { 0.9 };
        unsafe {
            dc.DrawLine(
                Vector2 {
                    X: cx + r0 * a.cos(),
                    Y: cy + r0 * a.sin(),
                },
                Vector2 {
                    X: cx + tick_outer * a.cos(),
                    Y: cy + tick_outer * a.sin(),
                },
                tb,
                sw_t,
                round_ss.as_ref(),
            );
        }
    }

    // 3e. Recessed circular glass track.
    let track_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 22)
        } else {
            Rgba::new(0, 0, 0, 18)
        },
    )?;
    unsafe {
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: ring_r,
                radiusY: ring_r,
            },
            &track_b,
            stroke_w,
            None,
        );
    }

    // 3f. True rounded-cap Direct2D progress arc + soft glow pass + glowing tip bead.
    if prog > 0.004 {
        let glow_arc_a = if is_running {
            (40.0 + 26.0 * breath).round() as u8
        } else {
            28
        };
        draw_true_arc(
            dc,
            factory,
            cx,
            cy,
            ring_r,
            start_a,
            sweep,
            stroke_w + 5.5,
            Rgba::new(accent.r, accent.g, accent.b, glow_arc_a),
        )?;
        draw_true_arc(
            dc, factory, cx, cy, ring_r, start_a, sweep, stroke_w, accent,
        )?;

        let tip_a = start_a + sweep;
        let tip = Vector2 {
            X: cx + ring_r * tip_a.cos(),
            Y: cy + ring_r * tip_a.sin(),
        };
        let tip_halo_r = 7.0 + 3.0 * breath;
        let tip_halo_b = make_brush(
            dc,
            Rgba::new(
                accent.r,
                accent.g,
                accent.b,
                (70.0 + 55.0 * breath).round() as u8,
            ),
        )?;
        let tip_core_b = make_brush(dc, Rgba::new(255, 255, 255, 240))?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: tip,
                    radiusX: tip_halo_r,
                    radiusY: tip_halo_r,
                },
                &tip_halo_b,
            );
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: tip,
                    radiusX: 2.8,
                    radiusY: 2.8,
                },
                &tip_core_b,
            );
        }
    }

    // 3g. Center typography: uppercase micro label + large crisp white tabular digits + 4 cycle dots.
    let micro_lbl = match timer.status {
        TimerStatus::Running => match timer.phase {
            TimerPhase::Focus => "FOCUSING",
            TimerPhase::ShortBreak => "SHORT BREAK",
            TimerPhase::LongBreak => "LONG BREAK",
        },
        TimerStatus::Paused => "PAUSED",
        TimerStatus::Expired => "COMPLETE",
        TimerStatus::Idle => match timer.phase {
            TimerPhase::Focus => "FOCUS",
            TimerPhase::ShortBreak => "BREAK",
            TimerPhase::LongBreak => "REST",
        },
    };
    text.draw_text(
        dc,
        micro_lbl,
        D2D_RECT_F {
            left: cx - 56.0,
            top: cy - 39.0,
            right: cx + 56.0,
            bottom: cy - 22.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.0,
            semibold: true,
            centered: true,
        },
    )?;

    let rem = timer.formatted_remaining(monotonic_now_ms());
    let digits_b = as_brush(&make_brush(
        dc,
        if timer.status == TimerStatus::Paused {
            Rgba::new(tok.fg.r, tok.fg.g, tok.fg.b, 210)
        } else {
            tok.fg
        },
    )?)?;
    text.draw_text(
        dc,
        &rem,
        D2D_RECT_F {
            left: cx - 64.0,
            top: cy - 24.0,
            right: cx + 64.0,
            bottom: cy + 20.0,
        },
        &digits_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 35.0,
            semibold: true,
            centered: true,
        },
    )?;
    for d in 0..4u8 {
        let dx = cx - 16.5 + d as f32 * 11.0;
        let dy = cy + 30.0;
        let filled = d < timer.completed_sessions;
        let db = make_brush(
            dc,
            if filled {
                accent
            } else if tok.is_dark {
                Rgba::new(255, 255, 255, 38)
            } else {
                Rgba::new(0, 0, 0, 30)
            },
        )?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: dx, Y: dy },
                    radiusX: 3.1,
                    radiusY: 3.1,
                },
                &db,
            );
        }
    }

    // 4. Balanced symmetrical circular glass controls: (↺)  (−)  ( Hero Play/Pause )  (+)  (⏭)
    let btn_cy = 300.0;
    let draw_glass_circle = |ccx: f32, r: f32, hov: bool| -> Result<()> {
        let bg = make_brush(
            dc,
            if hov {
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 34)
                } else {
                    Rgba::new(0, 0, 0, 22)
                }
            } else if tok.is_dark {
                Rgba::new(255, 255, 255, 16)
            } else {
                Rgba::new(0, 0, 0, 12)
            },
        )?;
        let bd = make_brush(
            dc,
            if hov {
                Rgba::new(255, 255, 255, if tok.is_dark { 46 } else { 32 })
            } else if tok.is_dark {
                Rgba::new(255, 255, 255, 22)
            } else {
                Rgba::new(0, 0, 0, 16)
            },
        )?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: ccx, Y: btn_cy },
                    radiusX: r,
                    radiusY: r,
                },
                &bg,
            );
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: ccx, Y: btn_cy },
                    radiusX: r,
                    radiusY: r,
                },
                &bd,
                0.85,
                None,
            );
        }
        Ok(())
    };

    // 4a. Reset (far-left, cx - 104, r = 18)
    let reset_cx = cx - 104.0;
    let reset_r = Rect::new(reset_cx - 18.0, btn_cy - 18.0, 36.0, 36.0);
    let reset_hov = ui.hovered_action == Some(WidgetAction::TimerReset);
    draw_glass_circle(reset_cx, 18.0, reset_hov)?;
    draw_reset_icon(
        dc,
        factory,
        reset_cx,
        btn_cy,
        15.0,
        if reset_hov { tok.fg } else { tok.fg_muted },
    )?;
    hits.push(WidgetHit {
        rect: reset_r,
        action: WidgetAction::TimerReset,
    });

    // 4b. -1m (left inner, cx - 58, r = 19)
    let minus_cx = cx - 58.0;
    let minus_r = Rect::new(minus_cx - 19.0, btn_cy - 19.0, 38.0, 38.0);
    let minus_hov = ui.hovered_action == Some(WidgetAction::TimerAdjust(-60));
    draw_glass_circle(minus_cx, 19.0, minus_hov)?;
    let minus_b = make_brush(dc, if minus_hov { tok.fg } else { tok.fg_muted })?;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: minus_cx - 5.5,
                Y: btn_cy,
            },
            Vector2 {
                X: minus_cx + 5.5,
                Y: btn_cy,
            },
            &minus_b,
            1.7,
            round_ss.as_ref(),
        );
    }
    hits.push(WidgetHit {
        rect: minus_r,
        action: WidgetAction::TimerAdjust(-60),
    });

    // 4c. Hero Play / Pause circle (dead center cx, r = 27) with tactile press bounce & soft halo.
    let hero_r = 27.0 * ui.anim.press_scale;
    let hero_hit = Rect::new(cx - 27.0, btn_cy - 27.0, 54.0, 54.0);
    let hero_hov = ui.hovered_action == Some(WidgetAction::TimerToggle);
    let hero_halo = make_brush(
        dc,
        Rgba::new(accent.r, accent.g, accent.b, if hero_hov { 68 } else { 42 }),
    )?;
    let hero_bg = make_brush(dc, accent)?;
    let hero_rim = make_brush(dc, Rgba::new(255, 255, 255, if hero_hov { 85 } else { 52 }))?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: btn_cy },
                radiusX: hero_r + 5.0,
                radiusY: hero_r + 5.0,
            },
            &hero_halo,
        );
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: btn_cy },
                radiusX: hero_r,
                radiusY: hero_r,
            },
            &hero_bg,
        );
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: btn_cy },
                radiusX: hero_r - 0.5,
                radiusY: hero_r - 0.5,
            },
            &hero_rim,
            0.9,
            None,
        );
    }
    let white_col = Rgba::new(255, 255, 255, 255);
    if is_running {
        draw_pause_icon(dc, cx, btn_cy, 15.5, white_col)?;
    } else {
        draw_play_icon(dc, factory, cx + 1.5, btn_cy, 16.5, white_col)?;
    }
    hits.push(WidgetHit {
        rect: hero_hit,
        action: WidgetAction::TimerToggle,
    });

    // 4d. +1m (right inner, cx + 58, r = 19)
    let plus_cx = cx + 58.0;
    let plus_r = Rect::new(plus_cx - 19.0, btn_cy - 19.0, 38.0, 38.0);
    let plus_hov = ui.hovered_action == Some(WidgetAction::TimerAdjust(60));
    draw_glass_circle(plus_cx, 19.0, plus_hov)?;
    let plus_b = make_brush(dc, if plus_hov { tok.fg } else { tok.fg_muted })?;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: plus_cx - 5.5,
                Y: btn_cy,
            },
            Vector2 {
                X: plus_cx + 5.5,
                Y: btn_cy,
            },
            &plus_b,
            1.7,
            round_ss.as_ref(),
        );
        dc.DrawLine(
            Vector2 {
                X: plus_cx,
                Y: btn_cy - 5.5,
            },
            Vector2 {
                X: plus_cx,
                Y: btn_cy + 5.5,
            },
            &plus_b,
            1.7,
            round_ss.as_ref(),
        );
    }
    hits.push(WidgetHit {
        rect: plus_r,
        action: WidgetAction::TimerAdjust(60),
    });

    // 4e. Next Phase (far-right, cx + 104, r = 18) for clean mathematical symmetry.
    let next_phase = match timer.phase {
        TimerPhase::Focus => TimerPhase::ShortBreak,
        TimerPhase::ShortBreak => TimerPhase::LongBreak,
        TimerPhase::LongBreak => TimerPhase::Focus,
    };
    let skip_cx = cx + 104.0;
    let skip_r = Rect::new(skip_cx - 18.0, btn_cy - 18.0, 36.0, 36.0);
    let skip_act = WidgetAction::TimerPhase(next_phase);
    let skip_hov = ui.hovered_action == Some(skip_act);
    draw_glass_circle(skip_cx, 18.0, skip_hov)?;
    let skip_col = if skip_hov { tok.fg } else { tok.fg_muted };
    draw_play_icon(dc, factory, skip_cx - 2.0, btn_cy, 10.5, skip_col)?;
    let skip_bar_b = make_brush(dc, skip_col)?;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: skip_cx + 4.5,
                Y: btn_cy - 4.8,
            },
            Vector2 {
                X: skip_cx + 4.5,
                Y: btn_cy + 4.8,
            },
            &skip_bar_b,
            1.5,
            round_ss.as_ref(),
        );
    }
    hits.push(WidgetHit {
        rect: skip_r,
        action: skip_act,
    });

    // 5. Clean borderless frosted preset chips along bottom: 5m | 15m | 25m | 45m.
    let py = 342.0;
    let pg = 8.0;
    let pw = (cw - pg * 3.0) / 4.0;
    let labels = ["5m", "15m", "25m", "45m"];
    for (idx, (lbl, &(_, secs))) in labels.iter().zip(TIMER_PRESETS_SEC.iter()).enumerate() {
        let pr = Rect::new(pad + idx as f32 * (pw + pg), py, pw, 28.0);
        let act = WidgetAction::TimerPreset(idx);
        let active_p = timer.total_ms == secs * 1000 && timer.status == TimerStatus::Idle;
        let hov = ui.hovered_action == Some(act);
        let pb = make_brush(
            dc,
            if active_p {
                Rgba::new(accent.r, accent.g, accent.b, 38)
            } else if hov {
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 28)
                } else {
                    Rgba::new(0, 0, 0, 18)
                }
            } else if tok.is_dark {
                Rgba::new(255, 255, 255, 13)
            } else {
                Rgba::new(0, 0, 0, 9)
            },
        )?;
        fill_rr(dc, pr, 14.0, &pb);
        if active_p {
            let bd = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, 105))?;
            stroke_rr(dc, pr, 14.0, &bd, 0.8);
        }
        text.draw_text(
            dc,
            lbl,
            D2D_RECT_F {
                left: pr.x,
                top: pr.y,
                right: pr.right(),
                bottom: pr.bottom(),
            },
            if active_p || hov { &fg } else { &muted },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.5,
                semibold: active_p,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: pr,
            action: act,
        });
    }
    Ok(())
}
