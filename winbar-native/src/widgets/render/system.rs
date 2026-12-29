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

use crate::services::perf_counters::format_throughput;

/// Draws a Windows Task Manager–style continuously scrolling performance graph with faint grid,
/// clipped viewport, gradient fill, smooth curve, and optional pulsing live endpoint dot.
#[allow(clippy::too_many_arguments)]
fn draw_taskmgr_graph(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    samples: &[f32],
    x0: f32,
    y_bot: f32,
    w: f32,
    h: f32,
    col: Rgba,
    fill_alpha: f32,
    is_dark: bool,
    scroll_phase: f32,
    grid_tick: u32,
    show_live_dot: bool,
    breathe: f32,
) {
    const WINDOW_SLOTS: usize = 29; // 30 samples -> 29 intervals (30s Task Manager timeline)
    let y_top = y_bot - h;
    let dx = w / WINDOW_SLOTS as f32;
    let scroll_px = scroll_phase.clamp(0.0, 1.0) * dx;

    // Clipped inner chart box matching Windows Task Manager Performance cards.
    let box_rect = Rect::new(x0, y_top, w, h);
    if let Ok(bg_b) = make_brush(
        dc,
        if is_dark {
            Rgba::new(255, 255, 255, 6)
        } else {
            Rgba::new(15, 23, 42, 6)
        },
    ) {
        fill_rr(dc, box_rect, 4.0, &bg_b);
    }
    if let Ok(bd_b) = make_brush(
        dc,
        Rgba::new(col.r, col.g, col.b, if is_dark { 42 } else { 52 }),
    ) {
        stroke_rr(dc, box_rect, 4.0, &bd_b, 0.75);
    }

    unsafe {
        dc.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: x0,
                top: y_top,
                right: x0 + w,
                bottom: y_bot,
            },
            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );
    }

    // Faint Task Manager horizontal gridlines (25%, 50%, 75%) & smoothly scrolling vertical lines.
    if let Ok(grid_b) = make_brush(
        dc,
        if is_dark {
            Rgba::new(255, 255, 255, 16)
        } else {
            Rgba::new(15, 23, 42, 16)
        },
    ) {
        for frac in [0.25_f32, 0.50, 0.75] {
            let gy = y_bot - h * frac;
            unsafe {
                dc.DrawLine(
                    Vector2 { X: x0, Y: gy },
                    Vector2 { X: x0 + w, Y: gy },
                    &grid_b,
                    0.6,
                    None,
                );
            }
        }
        let v_step_slots = 5u32;
        let v_step_px = dx * v_step_slots as f32;
        let offset = (((grid_tick % v_step_slots) as f32) + scroll_phase.clamp(0.0, 1.0)) * dx;
        let mut vx = x0 + w - offset;
        while vx > x0 - v_step_px {
            if vx >= x0 && vx <= x0 + w {
                unsafe {
                    dc.DrawLine(
                        Vector2 { X: vx, Y: y_top },
                        Vector2 { X: vx, Y: y_bot },
                        &grid_b,
                        0.6,
                        None,
                    );
                }
            }
            vx -= v_step_px;
        }
    }

    // Build right-anchored scrolling sample points (newest sample smoothly glides left with scroll_phase).
    let n = samples.len();
    let pts: Vec<Vector2> = if n >= 2 {
        samples
            .iter()
            .enumerate()
            .map(|(i, &s)| {
                let slots_from_right = (n - 1 - i) as f32;
                let px = x0 + w - slots_from_right * dx - scroll_px + dx * 0.5;
                let py = y_bot - s.clamp(0.02, 0.98) * (h - 2.0) - 1.0;
                Vector2 { X: px, Y: py }
            })
            .collect()
    } else {
        let v = samples.first().copied().unwrap_or(0.0).clamp(0.02, 0.98);
        let py = y_bot - v * (h - 2.0) - 1.0;
        vec![Vector2 { X: x0, Y: py }, Vector2 { X: x0 + w, Y: py }]
    };

    if let (Ok(fill_geo), Ok(stroke_geo)) = (unsafe { factory.CreatePathGeometry() }, unsafe {
        factory.CreatePathGeometry()
    }) && let (Ok(fsink), Ok(ssink)) = (unsafe { fill_geo.Open() }, unsafe { stroke_geo.Open() })
    {
        let last = *pts.last().unwrap();
        let right_edge_pt = Vector2 {
            X: x0 + w,
            Y: last.Y,
        };
        unsafe {
            fsink.BeginFigure(
                Vector2 {
                    X: pts[0].X,
                    Y: y_bot,
                },
                windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
            );
            fsink.AddLine(pts[0]);
            ssink.BeginFigure(
                pts[0],
                windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_HOLLOW,
            );
            for i in 0..pts.len() - 1 {
                let p0 = pts[i];
                let p1 = pts[i + 1];
                let cx = (p0.X + p1.X) * 0.5;
                let bez = windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                    point1: Vector2 { X: cx, Y: p0.Y },
                    point2: Vector2 { X: cx, Y: p1.Y },
                    point3: p1,
                };
                fsink.AddBezier(&bez);
                ssink.AddBezier(&bez);
            }
            if last.X < x0 + w {
                fsink.AddLine(right_edge_pt);
                ssink.AddLine(right_edge_pt);
            }
            fsink.AddLine(Vector2 {
                X: x0 + w,
                Y: y_bot,
            });
            fsink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
            ssink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_OPEN);
            let _ = fsink.Close();
            let _ = ssink.Close();
        }
        let stops = [
            windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                position: 0.0,
                color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                    r: col.r as f32 / 255.0,
                    g: col.g as f32 / 255.0,
                    b: col.b as f32 / 255.0,
                    a: fill_alpha,
                },
            },
            windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                position: 1.0,
                color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                    r: col.r as f32 / 255.0,
                    g: col.g as f32 / 255.0,
                    b: col.b as f32 / 255.0,
                    a: 0.02,
                },
            },
        ];
        if let Ok(scol) = unsafe {
            windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateGradientStopCollection(
                dc,
                &stops,
                windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
                windows::Win32::Graphics::Direct2D::D2D1_EXTEND_MODE_CLAMP,
            )
        } {
            let props = windows::Win32::Graphics::Direct2D::D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { X: x0, Y: y_top },
                endPoint: Vector2 { X: x0, Y: y_bot },
            };
            if let Ok(grad) = unsafe { dc.CreateLinearGradientBrush(&props, None, &scol) } {
                unsafe {
                    dc.FillGeometry(&fill_geo, &grad, None);
                }
            }
        }
        if let Ok(line_b) = make_brush(dc, col) {
            let round_props = windows::Win32::Graphics::Direct2D::D2D1_STROKE_STYLE_PROPERTIES {
                startCap: windows::Win32::Graphics::Direct2D::D2D1_CAP_STYLE_ROUND,
                endCap: windows::Win32::Graphics::Direct2D::D2D1_CAP_STYLE_ROUND,
                lineJoin: windows::Win32::Graphics::Direct2D::D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            };
            let st_style = unsafe {
                windows::Win32::Graphics::Direct2D::ID2D1Factory::CreateStrokeStyle(
                    factory,
                    &round_props,
                    None,
                )
                .ok()
            };
            unsafe {
                dc.DrawGeometry(&stroke_geo, &line_b, 1.7, st_style.as_ref());
            }
            if show_live_dot {
                let dot_pt = Vector2 {
                    X: x0 + w - 2.0,
                    Y: last.Y,
                };
                let halo_a = (45.0 + breathe * 60.0).round() as u8;
                if let Ok(halo_b) = make_brush(dc, Rgba::new(col.r, col.g, col.b, halo_a)) {
                    unsafe {
                        dc.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: dot_pt,
                                radiusX: 4.2 + breathe * 1.4,
                                radiusY: 4.2 + breathe * 1.4,
                            },
                            &halo_b,
                        );
                        dc.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: dot_pt,
                                radiusX: 2.1,
                                radiusY: 2.1,
                            },
                            &line_b,
                        );
                    }
                }
            }
        }
    }

    unsafe {
        dc.PopAxisAlignedClip();
    }
}

/// Draws a crisp anti-aliased radial gauge ring inside a Bento card.
#[allow(clippy::too_many_arguments)]
fn draw_card_ring(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    r: f32,
    pct: f32,
    track: Rgba,
    col: Rgba,
) {
    if let Ok(tb) = make_brush(dc, track) {
        unsafe {
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: r,
                    radiusY: r,
                },
                &tb,
                3.6,
                None,
            );
        }
    }
    let frac = (pct / 100.0).clamp(0.0, 1.0);
    if frac <= 0.005 {
        return;
    }
    let sweep = (frac * std::f32::consts::TAU).min(std::f32::consts::TAU - 0.001);
    let a0 = -std::f32::consts::FRAC_PI_2;
    let a1 = a0 + sweep;
    let start = Vector2 {
        X: cx + a0.cos() * r,
        Y: cy + a0.sin() * r,
    };
    let end = Vector2 {
        X: cx + a1.cos() * r,
        Y: cy + a1.sin() * r,
    };
    let (Ok(geo), Ok(fb)) = (unsafe { factory.CreatePathGeometry() }, make_brush(dc, col)) else {
        return;
    };
    let Ok(sink) = (unsafe { geo.Open() }) else {
        return;
    };
    let st_props = windows::Win32::Graphics::Direct2D::D2D1_STROKE_STYLE_PROPERTIES {
        startCap: windows::Win32::Graphics::Direct2D::D2D1_CAP_STYLE_ROUND,
        endCap: windows::Win32::Graphics::Direct2D::D2D1_CAP_STYLE_ROUND,
        ..Default::default()
    };
    let style = unsafe {
        windows::Win32::Graphics::Direct2D::ID2D1Factory::CreateStrokeStyle(
            factory, &st_props, None,
        )
        .ok()
    };
    unsafe {
        sink.BeginFigure(
            start,
            windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_HOLLOW,
        );
        sink.AddArc(&windows::Win32::Graphics::Direct2D::D2D1_ARC_SEGMENT {
            point: end,
            size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                width: r,
                height: r,
            },
            rotationAngle: 0.0,
            sweepDirection: windows::Win32::Graphics::Direct2D::D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: if sweep > std::f32::consts::PI {
                windows::Win32::Graphics::Direct2D::D2D1_ARC_SIZE_LARGE
            } else {
                windows::Win32::Graphics::Direct2D::D2D1_ARC_SIZE_SMALL
            },
        });
        sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_OPEN);
        let _ = sink.Close();
        dc.DrawGeometry(&geo, &fb, 3.6, style.as_ref());
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_sys_stats(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    st: &SysStatsState,
    ui: &SysStatsUiState,
    drives: &[DriveInfo],
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let wp_hover_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 26)
        } else {
            Rgba::new(15, 23, 42, 20)
        },
    )?;
    let track_col = if tok.is_dark {
        Rgba::new(255, 255, 255, 26)
    } else {
        Rgba::new(0, 0, 0, 22)
    };
    let track_b = make_brush(dc, track_col)?;
    let emerald = Rgba::new(0x34, 0xD3, 0x99, 255);
    let cyan = Rgba::new(0x38, 0xBD, 0xF8, 255);
    let purple = Rgba::new(0x81, 0x8C, 0xF8, 255);
    let violet = Rgba::new(0xA7, 0x8B, 0xFA, 255);
    let amber = Rgba::new(0xF5, 0x9E, 0x0B, 255);

    let pad = 12.0;
    let gap = 9.0;
    let breathe = ui.anim.breathe();

    // Header: breathing emerald dot + "System Monitor" + "Live" pill.
    let dot_halo = make_brush(
        dc,
        Rgba::new(
            emerald.r,
            emerald.g,
            emerald.b,
            (40.0 + breathe * 65.0).round() as u8,
        ),
    )?;
    let dot_b = make_brush(dc, emerald)?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: pad + 7.0,
                    Y: 23.0,
                },
                radiusX: 5.5 + breathe * 2.2,
                radiusY: 5.5 + breathe * 2.2,
            },
            &dot_halo,
        );
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: pad + 7.0,
                    Y: 23.0,
                },
                radiusX: 3.6,
                radiusY: 3.6,
            },
            &dot_b,
        );
    }
    text.draw_text(
        dc,
        "System Monitor",
        D2D_RECT_F {
            left: pad + 18.0,
            top: 11.0,
            right: lw - 78.0,
            bottom: 35.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 1.0,
            semibold: true,
            centered: false,
        },
    )?;
    let live_pill = Rect::new(lw - pad - 44.0, 13.0, 44.0, 20.0);
    let lp_bg = make_brush(dc, Rgba::new(emerald.r, emerald.g, emerald.b, 32))?;
    let lp_bd = make_brush(dc, Rgba::new(emerald.r, emerald.g, emerald.b, 92))?;
    let em_txt = as_brush(&make_brush(dc, emerald)?)?;
    fill_rr(dc, live_pill, 10.0, &lp_bg);
    stroke_rr(dc, live_pill, 10.0, &lp_bd, 0.8);
    text.draw_text(
        dc,
        "Live",
        D2D_RECT_F {
            left: live_pill.x,
            top: live_pill.y,
            right: live_pill.right(),
            bottom: live_pill.bottom(),
        },
        &em_txt,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.5,
            semibold: true,
            centered: true,
        },
    )?;

    let snap = st.latest.as_ref();
    let cpu_disp = ui.anim.disp_cpu.round().clamp(0.0, 100.0) as u8;
    let ram_disp = ui.anim.disp_ram.round().clamp(0.0, 100.0) as u8;
    let gpu_disp = ui.anim.disp_gpu.round().clamp(0.0, 100.0) as u8;
    let disk_disp = ui.anim.disp_disk.round().clamp(0.0, 100.0) as u8;
    let ram_used = snap.map(|s| s.ram_used_gb).unwrap_or(0.0);
    let ram_tot = snap.map(|s| s.ram_total_gb).unwrap_or(0.0);
    let (cpu_avg, cpu_peak) = st.cpu_avg_peak();
    let has_gpu = snap.is_some_and(|s| s.gpu_name.is_some());

    // Row 1: CPU smooth spline + Memory bar & trend.
    let half = (lw - pad * 2.0 - gap) * 0.5;
    let c_card = Rect::new(pad, 42.0, half, 112.0);
    let r_card = Rect::new(pad + half + gap, 42.0, half, 112.0);
    draw_bento_card(dc, c_card, 14.0, false, tok)?;
    draw_bento_card(dc, r_card, 14.0, false, tok)?;

    text.draw_text(
        dc,
        "CPU",
        D2D_RECT_F {
            left: c_card.x + 12.0,
            top: c_card.y + 9.0,
            right: c_card.x + 58.0,
            bottom: c_card.y + 24.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &format!("Avg {cpu_avg}% · Pk {cpu_peak}%"),
        D2D_RECT_F {
            left: c_card.x + 48.0,
            top: c_card.y + 10.0,
            right: c_card.right() - 10.0,
            bottom: c_card.y + 24.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.5,
            semibold: false,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &format!("{cpu_disp}%"),
        D2D_RECT_F {
            left: c_card.x + 12.0,
            top: c_card.y + 25.0,
            right: c_card.right() - 12.0,
            bottom: c_card.y + 58.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 24.0,
            semibold: true,
            centered: false,
        },
    )?;
    let cpu_samples: Vec<f32> = st.cpu_history.iter().copied().collect();
    draw_taskmgr_graph(
        dc,
        factory,
        &cpu_samples,
        c_card.x + 12.0,
        c_card.bottom() - 10.0,
        c_card.w - 24.0,
        39.0,
        if cpu_disp >= 85 { amber } else { cyan },
        if tok.is_dark { 0.34 } else { 0.24 },
        tok.is_dark,
        ui.anim.scroll_phase,
        ui.anim.grid_tick,
        true,
        breathe,
    );

    // Memory card
    text.draw_text(
        dc,
        "Memory",
        D2D_RECT_F {
            left: r_card.x + 12.0,
            top: r_card.y + 9.0,
            right: r_card.x + 80.0,
            bottom: r_card.y + 24.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &format!("{ram_used:.1} / {ram_tot:.0} GB"),
        D2D_RECT_F {
            left: r_card.right() - 78.0,
            top: r_card.y + 10.0,
            right: r_card.right() - 10.0,
            bottom: r_card.y + 24.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.5,
            semibold: false,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &format!("{ram_disp}%"),
        D2D_RECT_F {
            left: r_card.x + 12.0,
            top: r_card.y + 25.0,
            right: r_card.right() - 12.0,
            bottom: r_card.y + 58.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 24.0,
            semibold: true,
            centered: false,
        },
    )?;
    let ram_samples: Vec<f32> = st.ram_history.iter().copied().collect();
    draw_taskmgr_graph(
        dc,
        factory,
        &ram_samples,
        r_card.x + 12.0,
        r_card.bottom() - 21.0,
        r_card.w - 24.0,
        29.0,
        purple,
        if tok.is_dark { 0.28 } else { 0.18 },
        tok.is_dark,
        ui.anim.scroll_phase,
        ui.anim.grid_tick,
        false,
        breathe,
    );
    let purple_b = make_brush(dc, if ram_disp >= 85 { amber } else { purple })?;
    let rbar = Rect::new(
        r_card.x + 12.0,
        r_card.bottom() - 14.0,
        r_card.w - 24.0,
        4.5,
    );
    fill_rr(dc, rbar, 2.25, &track_b);
    if ui.anim.disp_ram > 0.2 {
        fill_rr(
            dc,
            Rect::new(
                rbar.x,
                rbar.y,
                (rbar.w * (ui.anim.disp_ram / 100.0)).clamp(4.5, rbar.w),
                4.5,
            ),
            2.25,
            &purple_b,
        );
    }

    // Row 2: GPU Card (if hardware GPU detected) + Disk I/O Activity Card.
    let row2_y = c_card.bottom() + gap;
    let row2_h = 84.0;
    let d_card = if has_gpu {
        let g_card = Rect::new(pad, row2_y, half, row2_h);
        draw_bento_card(dc, g_card, 14.0, false, tok)?;
        let gpu_name = snap
            .and_then(|s| s.gpu_name.as_deref())
            .unwrap_or("Graphics");
        let gpu_vram = snap.map(|s| s.gpu_vram_gb).unwrap_or(0.0);
        let gpu_val = snap.and_then(|s| s.gpu_pct);

        text.draw_text(
            dc,
            "GPU",
            D2D_RECT_F {
                left: g_card.x + 12.0,
                top: g_card.y + 9.0,
                right: g_card.x + 56.0,
                bottom: g_card.y + 24.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: false,
            },
        )?;
        let gpu_ring_col = if gpu_disp >= 85 { amber } else { emerald };
        draw_card_ring(
            dc,
            factory,
            g_card.right() - 28.0,
            g_card.y + 42.0,
            17.5,
            if gpu_val.is_some() {
                ui.anim.disp_gpu
            } else {
                0.0
            },
            track_col,
            gpu_ring_col,
        );
        let g_center_txt = gpu_val
            .map(|_| format!("{gpu_disp}%"))
            .unwrap_or_else(|| "—".to_owned());
        text.draw_text(
            dc,
            &g_center_txt,
            D2D_RECT_F {
                left: g_card.right() - 48.0,
                top: g_card.y + 32.0,
                right: g_card.right() - 8.0,
                bottom: g_card.y + 52.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 10.5,
                semibold: true,
                centered: true,
            },
        )?;
        let g_short = crate::ui::layout::elide_text(gpu_name, 16);
        text.draw_text(
            dc,
            &g_short,
            D2D_RECT_F {
                left: g_card.x + 12.0,
                top: g_card.y + 28.0,
                right: g_card.right() - 52.0,
                bottom: g_card.y + 52.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY - 0.5,
                semibold: true,
                centered: false,
            },
        )?;
        let vram_txt = if gpu_vram >= 0.1 {
            format!("{gpu_vram:.1} GB mem")
        } else {
            "3D Engine".to_owned()
        };
        text.draw_text(
            dc,
            &vram_txt,
            D2D_RECT_F {
                left: g_card.x + 12.0,
                top: g_card.y + 56.0,
                right: g_card.right() - 52.0,
                bottom: g_card.bottom() - 8.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 9.5,
                semibold: false,
                centered: false,
            },
        )?;
        Rect::new(pad + half + gap, row2_y, half, row2_h)
    } else {
        Rect::new(pad, row2_y, lw - pad * 2.0, row2_h)
    };

    // Disk I/O Activity Card
    draw_bento_card(dc, d_card, 14.0, false, tok)?;
    text.draw_text(
        dc,
        "Disk I/O",
        D2D_RECT_F {
            left: d_card.x + 12.0,
            top: d_card.y + 9.0,
            right: d_card.x + 88.0,
            bottom: d_card.y + 24.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;
    let d_pct_txt = snap
        .and_then(|s| s.disk_active_pct)
        .map(|_| format!("{disk_disp}%"))
        .unwrap_or_else(|| "Idle".to_owned());
    text.draw_text(
        dc,
        &d_pct_txt,
        D2D_RECT_F {
            left: d_card.x + 12.0,
            top: d_card.y + 25.0,
            right: d_card.right() - 12.0,
            bottom: d_card.y + 49.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 19.0,
            semibold: true,
            centered: false,
        },
    )?;
    let dbar = Rect::new(d_card.x + 12.0, d_card.y + 52.0, d_card.w - 24.0, 4.5);
    fill_rr(dc, dbar, 2.25, &track_b);
    let violet_b = make_brush(dc, if disk_disp >= 85 { amber } else { violet })?;
    if ui.anim.disp_disk > 0.2 {
        fill_rr(
            dc,
            Rect::new(
                dbar.x,
                dbar.y,
                (dbar.w * (ui.anim.disp_disk / 100.0)).clamp(4.5, dbar.w),
                4.5,
            ),
            2.25,
            &violet_b,
        );
    }
    let read_s = snap
        .and_then(|s| s.disk_read_bps)
        .map(format_throughput)
        .unwrap_or_else(|| "0 B/s".to_owned());
    let write_s = snap
        .and_then(|s| s.disk_write_bps)
        .map(format_throughput)
        .unwrap_or_else(|| "0 B/s".to_owned());
    text.draw_text(
        dc,
        &format!("↓ {read_s}  ↑ {write_s}"),
        D2D_RECT_F {
            left: d_card.x + 12.0,
            top: d_card.y + 60.0,
            right: d_card.right() - 10.0,
            bottom: d_card.bottom() - 6.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.5,
            semibold: false,
            centered: false,
        },
    )?;

    // Storage Card (multi-drive C:, H:, etc.)
    let st_y = row2_y + row2_h + gap;
    let st_card = Rect::new(pad, st_y, lw - pad * 2.0, (lh - st_y - 54.0).max(96.0));
    draw_bento_card(dc, st_card, 14.0, false, tok)?;
    text.draw_text(
        dc,
        "Storage",
        D2D_RECT_F {
            left: st_card.x + 14.0,
            top: st_card.y + 10.0,
            right: st_card.x + 100.0,
            bottom: st_card.y + 28.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION + 0.5,
            semibold: false,
            centered: false,
        },
    )?;
    if drives.is_empty() {
        text.draw_text(
            dc,
            "Reading drives…",
            D2D_RECT_F {
                left: st_card.x + 14.0,
                top: st_card.y + 42.0,
                right: st_card.right() - 14.0,
                bottom: st_card.y + 66.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY - 0.5,
                semibold: false,
                centered: false,
            },
        )?;
    } else {
        let tot_free: f32 = drives.iter().map(|d| d.free_gb).sum();
        let tot_all: f32 = drives.iter().map(|d| d.total_gb).sum();
        let avg_used = if tot_all > 0.0 {
            (((tot_all - tot_free) / tot_all) * 100.0).round() as u8
        } else {
            0
        };
        let chip_rect = Rect::new(st_card.right() - 88.0, st_card.y + 8.0, 74.0, 22.0);
        let chip_hov = ui.hovered_action == Some(WidgetAction::ToggleDiskMode);
        let chip_bg = make_brush(dc, tok.control_bg)?;
        let chip_bd = make_brush(dc, tok.border_subtle)?;
        fill_rr(
            dc,
            chip_rect,
            6.0,
            if chip_hov { &wp_hover_b } else { &chip_bg },
        );
        stroke_rr(dc, chip_rect, 6.0, &chip_bd, 1.0);
        let chip_lbl = if st.show_disk_free {
            let avg_free = 100u8.saturating_sub(avg_used);
            format!("{avg_free}% free")
        } else {
            format!("{avg_used}% used")
        };
        text.draw_text(
            dc,
            &chip_lbl,
            D2D_RECT_F {
                left: chip_rect.x,
                top: chip_rect.y,
                right: chip_rect.right(),
                bottom: chip_rect.bottom(),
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
            rect: chip_rect,
            action: WidgetAction::ToggleDiskMode,
        });
        for (i, d) in drives.iter().take(2).enumerate() {
            let dy = st_card.y + 38.0 + i as f32 * 56.0;
            text.draw_text(
                dc,
                &format!("Disk {}:", d.letter),
                D2D_RECT_F {
                    left: st_card.x + 14.0,
                    top: dy,
                    right: st_card.x + 140.0,
                    bottom: dy + 18.0,
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY - 0.5,
                    semibold: true,
                    centered: false,
                },
            )?;
            let right_lbl = if st.show_disk_free {
                format!("{:.0} GB free", d.free_gb)
            } else {
                format!("{}%", d.used_pct)
            };
            let rl_w = text.measure_width(
                &right_lbl,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY - 0.5,
                    semibold: true,
                    centered: false,
                },
            );
            text.draw_text(
                dc,
                &right_lbl,
                D2D_RECT_F {
                    left: st_card.right() - 14.0 - rl_w.max(24.0),
                    top: dy,
                    right: st_card.right() - 14.0,
                    bottom: dy + 18.0,
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY - 0.5,
                    semibold: true,
                    centered: false,
                },
            )?;
            let bar = Rect::new(st_card.x + 14.0, dy + 22.0, st_card.w - 28.0, 5.0);
            fill_rr(dc, bar, 2.5, &track_b);
            let fill_col = if d.used_pct >= 75 {
                amber
            } else if tok.is_dark {
                emerald
            } else {
                Rgba::new(0x05, 0x96, 0x69, 255)
            };
            let db = make_brush(dc, fill_col)?;
            if d.used_pct > 0 {
                fill_rr(
                    dc,
                    Rect::new(
                        bar.x,
                        bar.y,
                        (bar.w * (d.used_pct as f32 / 100.0)).max(5.0).min(bar.w),
                        5.0,
                    ),
                    2.5,
                    &db,
                );
            }
            text.draw_text(
                dc,
                &format!("{:.1} GB free of {:.0} GB", d.free_gb, d.total_gb),
                D2D_RECT_F {
                    left: st_card.x + 14.0,
                    top: dy + 31.0,
                    right: st_card.right() - 14.0,
                    bottom: dy + 47.0,
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 0.5,
                    semibold: false,
                    centered: false,
                },
            )?;
        }
    }

    // Bottom Open Task Manager button with hover lift + chevron nudge.
    let tm_hov = ui.hovered_action == Some(WidgetAction::OpenTaskManager);
    let tm = Rect::new(pad, lh - 46.0, lw - pad * 2.0, 34.0);
    draw_bento_card(dc, tm, 10.0, true, tok)?;
    if tm_hov {
        fill_rr(dc, tm, 10.0, &wp_hover_b);
    }
    draw_catalog_icon(
        dc,
        factory,
        "activity",
        tm.x + 12.0,
        tm.y + 10.0,
        14.0,
        if tm_hov { &fg } else { &muted },
    );
    text.draw_text(
        dc,
        "Open Task Manager",
        D2D_RECT_F {
            left: tm.x + 34.0,
            top: tm.y,
            right: tm.right() - 28.0,
            bottom: tm.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: true,
            centered: false,
        },
    )?;
    let ch_col = as_brush(&make_brush(
        dc,
        if tm_hov { tok.accent } else { tok.fg_muted },
    )?)?;
    draw_catalog_icon(
        dc,
        factory,
        "chevron_right",
        tm.right() - (if tm_hov { 21.0 } else { 24.0 }),
        tm.y + 10.5,
        13.0,
        &ch_col,
    );
    hits.push(WidgetHit {
        rect: tm,
        action: WidgetAction::OpenTaskManager,
    });
    Ok(())
}
