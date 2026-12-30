//! Standalone Direct2D bar-item drawing primitives (split from paint.rs).

use super::*;

/// Draws a smooth gradient top-edge glass specular sheen fading cleanly toward the rounded corners.
pub(super) fn draw_specular_top_edge(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    w: f32,
    corner_radius: f32,
    color: Rgba,
) {
    let inset = corner_radius.max(2.0).min(w * 0.25);
    let span = (w - inset * 2.0).max(0.0);
    if span <= 4.0 || color.a == 0 {
        return;
    }
    let (r, g, b, a) = color.to_d2d();
    let stops = [
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 0.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r, g, b, a: 0.0 },
        },
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 0.14,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r, g, b, a },
        },
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 0.86,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r, g, b, a },
        },
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 1.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r, g, b, a: 0.0 },
        },
    ];
    let x0 = x + inset;
    let x1 = x + w - inset;
    let stop_col = unsafe {
        windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateGradientStopCollection(
            dc,
            &stops,
            windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
            windows::Win32::Graphics::Direct2D::D2D1_EXTEND_MODE_CLAMP,
        )
    };
    let Ok(stop_col) = stop_col else {
        return;
    };
    let props = windows::Win32::Graphics::Direct2D::D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: Vector2 { X: x0, Y: y },
        endPoint: Vector2 { X: x1, Y: y },
    };
    if let Ok(grad) = unsafe { dc.CreateLinearGradientBrush(&props, None, &stop_col) } {
        unsafe {
            dc.DrawLine(
                Vector2 { X: x0, Y: y },
                Vector2 { X: x1, Y: y },
                &grad,
                1.0,
                None,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_mini_vinyl_disc(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    radius: f32,
    angle_deg: f32,
    is_playing: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let disc_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(0x1E, 0x1E, 0x24, 255)
        } else {
            Rgba::new(0x2E, 0x2E, 0x34, 255)
        },
    )?;
    let groove = make_brush(dc, Rgba::new(255, 255, 255, 28))?;
    let ring = make_brush(dc, Rgba::new(255, 255, 255, 86))?;
    let shine = make_brush(
        dc,
        Rgba::new(255, 255, 255, if is_playing { 145 } else { 85 }),
    )?;
    let dot = make_brush(dc, tok.accent)?;
    let hole = make_brush(dc, Rgba::new(255, 255, 255, 255))?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: radius,
                radiusY: radius,
            },
            &disc_bg,
        );
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: radius * 0.72,
                radiusY: radius * 0.72,
            },
            &groove,
            0.7,
            None,
        );
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: radius,
                radiusY: radius,
            },
            &ring,
            0.85,
            None,
        );
        let rad = angle_deg.to_radians();
        let gx = cx + rad.cos() * radius * 0.54;
        let gy = cy + rad.sin() * radius * 0.54;
        let gx2 = cx - rad.cos() * radius * 0.54;
        let gy2 = cy - rad.sin() * radius * 0.54;
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: gx, Y: gy },
                radiusX: 1.25,
                radiusY: 1.25,
            },
            &shine,
        );
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: gx2, Y: gy2 },
                radiusX: 0.9,
                radiusY: 0.9,
            },
            &groove,
        );
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: 2.7,
                radiusY: 2.7,
            },
            &dot,
        );
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: 0.95,
                radiusY: 0.95,
            },
            &hole,
        );
    }
    Ok(())
}

/// Renders a soft radial artwork color bleed across the left `55%` of the playing media capsule.
pub(super) fn draw_pill_radial_wash(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    pill: Rect,
    color: Rgba,
    peak_alpha: f32,
) {
    use windows::Win32::Graphics::Direct2D::{
        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
        D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
        D2D1_ROUNDED_RECT, ID2D1Geometry, ID2D1RenderTarget,
    };
    use windows::core::Interface;

    let r = pill.h * 0.5;
    let Ok(rr_geom) = (unsafe {
        factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: pill.x,
                top: pill.y,
                right: pill.right(),
                bottom: pill.bottom(),
            },
            radiusX: r,
            radiusY: r,
        })
    }) else {
        return;
    };
    let Ok(mask_iface) = rr_geom.cast::<ID2D1Geometry>() else {
        return;
    };
    let params = D2D1_LAYER_PARAMETERS1 {
        contentBounds: D2D_RECT_F {
            left: pill.x - 1.0,
            top: pill.y - 1.0,
            right: pill.right() + 1.0,
            bottom: pill.bottom() + 1.0,
        },
        geometricMask: std::mem::ManuallyDrop::new(Some(mask_iface)),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: windows_numerics::Matrix3x2::identity(),
        opacity: 1.0,
        opacityBrush: std::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    unsafe {
        dc.PushLayer(&params, None);
    }
    let stops = [
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 0.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: color.r as f32 / 255.0,
                g: color.g as f32 / 255.0,
                b: color.b as f32 / 255.0,
                a: peak_alpha.clamp(0.0, 0.5),
            },
        },
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 0.55,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: color.r as f32 / 255.0,
                g: color.g as f32 / 255.0,
                b: color.b as f32 / 255.0,
                a: (peak_alpha * 0.38).clamp(0.0, 0.5),
            },
        },
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 1.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: color.r as f32 / 255.0,
                g: color.g as f32 / 255.0,
                b: color.b as f32 / 255.0,
                a: 0.0,
            },
        },
    ];
    if let Ok(sc) = unsafe {
        ID2D1RenderTarget::CreateGradientStopCollection(
            dc,
            &stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )
    } {
        let rprops = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: Vector2 {
                X: pill.x + 14.0,
                Y: pill.y + pill.h * 0.5,
            },
            gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
            radiusX: (pill.w * 0.58).max(40.0),
            radiusY: pill.h * 1.45,
        };
        if let Ok(grad) = unsafe { dc.CreateRadialGradientBrush(&rprops, None, &sc) } {
            unsafe {
                dc.FillRectangle(
                    &D2D_RECT_F {
                        left: pill.x,
                        top: pill.y,
                        right: pill.right(),
                        bottom: pill.bottom(),
                    },
                    &grad,
                );
            }
        }
    }
    unsafe {
        dc.PopLayer();
        drop(std::mem::ManuallyDrop::into_inner(params.geometricMask));
        drop(std::mem::ManuallyDrop::into_inner(params.opacityBrush));
    }
}

/// Renders a crisp circular Liquid Orb with dual layered animated sine waves
/// clipped cleanly to an exact Direct2D circle (`ID2D1EllipseGeometry`).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_liquid_orb(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    r: f32,
    level: f32,
    phase: f32,
    phase_offset: f32,
    fill_col: Rgba,
    bg_col: Rgba,
    rim_col: Rgba,
) -> Result<()> {
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    };
    use windows::Win32::Graphics::Direct2D::{
        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
        ID2D1Geometry,
    };
    use windows::core::Interface;

    let bg_b = make_brush(dc, bg_col)?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: r,
                radiusY: r,
            },
            &bg_b,
        );
    }

    let lv = level.clamp(0.06, 0.96);
    let base_y = cy + r - (2.0 * r * lv);
    let left = cx - r - 1.0;
    let right = cx + r + 1.0;
    let bottom = cy + r + 2.0;

    let build_wave = |amp: f32, freq: f32, ph: f32, y_shift: f32| {
        let Ok(path) = (unsafe { factory.CreatePathGeometry() }) else {
            return None;
        };
        let Ok(sink) = (unsafe { path.Open() }) else {
            return None;
        };
        let steps = 20usize;
        let span = right - left;
        let y0 = base_y + y_shift + (ph).sin() * amp;
        unsafe {
            sink.BeginFigure(Vector2 { X: left, Y: y0 }, D2D1_FIGURE_BEGIN_FILLED);
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                let x = left + span * t;
                let y = base_y + y_shift + (ph + t * std::f32::consts::TAU * freq).sin() * amp;
                sink.AddLine(Vector2 { X: x, Y: y });
            }
            sink.AddLine(Vector2 {
                X: right,
                Y: bottom,
            });
            sink.AddLine(Vector2 { X: left, Y: bottom });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
        }
        Some(path)
    };

    if let Ok(clip_ell) = unsafe {
        factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
            point: Vector2 { X: cx, Y: cy },
            radiusX: r,
            radiusY: r,
        })
    } {
        let mask_iface: ID2D1Geometry = clip_ell.cast().map_err(|err| WinBarError::ComInit {
            hresult: err.code().0,
            context: "cast(ID2D1EllipseGeometry)",
        })?;
        let params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F {
                left: cx - r - 1.0,
                top: cy - r - 1.0,
                right: cx + r + 1.0,
                bottom: cy + r + 1.0,
            },
            geometricMask: std::mem::ManuallyDrop::new(Some(mask_iface)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: windows_numerics::Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            dc.PushLayer(&params, None);
        }
        // Subtle drifting back wave for depth.
        if let Some(back_path) = build_wave(1.5, 1.05, -phase * 0.85 + phase_offset + 1.7, -0.7)
            && let Ok(bb) = make_brush(dc, Rgba::new(fill_col.r, fill_col.g, fill_col.b, 125))
        {
            unsafe {
                dc.FillGeometry(&back_path, &bb, None);
            }
        }
        // Crisp primary front wave.
        if let Some(front_path) = build_wave(1.7, 1.0, phase + phase_offset, 0.0)
            && let Ok(fb) = make_brush(dc, fill_col)
        {
            unsafe {
                dc.FillGeometry(&front_path, &fb, None);
            }
        }
        unsafe {
            dc.PopLayer();
            drop(std::mem::ManuallyDrop::into_inner(params.geometricMask));
            drop(std::mem::ManuallyDrop::into_inner(params.opacityBrush));
        }
    }

    let rim_b = make_brush(dc, rim_col)?;
    unsafe {
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: r - 0.4,
                radiusY: r - 0.4,
            },
            &rim_b,
            0.8,
            None,
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_v2_ring(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    radius: f32,
    pct: u8,
    track: Rgba,
    color: Rgba,
) -> Result<()> {
    let track_b = make_brush(dc, track)?;
    let fg_b = make_brush(dc, color)?;
    unsafe {
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: radius,
                radiusY: radius,
            },
            &track_b,
            2.1,
            None,
        );
    }
    let clamped = pct.min(100) as f32;
    if clamped <= 0.0 {
        return Ok(());
    }
    if clamped >= 99.5 {
        unsafe {
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: radius,
                    radiusY: radius,
                },
                &fg_b,
                2.1,
                None,
            );
        }
        return Ok(());
    }
    let angle = (clamped / 100.0) * std::f32::consts::TAU;
    let start = Vector2 {
        X: cx,
        Y: cy - radius,
    };
    let end = Vector2 {
        X: cx + radius * angle.sin(),
        Y: cy - radius * angle.cos(),
    };
    let path =
        unsafe { factory.CreatePathGeometry() }.map_err(|err| WinBarError::NativeHandle {
            operation: "CreatePathGeometry(ring)",
            win_error: err.code().0 as u32,
        })?;
    let sink = unsafe { path.Open() }.map_err(|err| WinBarError::NativeHandle {
        operation: "PathGeometry::Open(ring)",
        win_error: err.code().0 as u32,
    })?;
    unsafe {
        sink.BeginFigure(start, D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: end,
            size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                width: radius,
                height: radius,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION(1),
            arcSize: D2D1_ARC_SIZE(i32::from(clamped > 50.0)),
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        let _ = sink.Close();
        let round_props = windows::Win32::Graphics::Direct2D::D2D1_STROKE_STYLE_PROPERTIES {
            startCap: windows::Win32::Graphics::Direct2D::D2D1_CAP_STYLE_ROUND,
            endCap: windows::Win32::Graphics::Direct2D::D2D1_CAP_STYLE_ROUND,
            dashCap: windows::Win32::Graphics::Direct2D::D2D1_CAP_STYLE_ROUND,
            lineJoin: windows::Win32::Graphics::Direct2D::D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            ..Default::default()
        };
        let style = windows::Win32::Graphics::Direct2D::ID2D1Factory::CreateStrokeStyle(
            factory,
            &round_props,
            None,
        )
        .ok();
        dc.DrawGeometry(&path, &fg_b, 2.1, style.as_ref());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_v2_battery_pill(
    dc: &ID2D1DeviceContext,
    _factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    x: f32,
    y: f32,
    percent: u8,
    anim_fill_pct: f32,
    charge_shimmer: f32,
    charging: bool,
    show_pct: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let pct = percent.min(100);
    let fill_pct = anim_fill_pct.clamp(0.0, 100.0);
    let critical = !charging && pct <= 12;
    let low = !charging && pct <= 25;
    let fill = if charging {
        Rgba::new(0x30, 0xD1, 0x58, 255) // Clean vibrant iOS/macOS green
    } else if critical {
        Rgba::new(0xFF, 0x45, 0x3A, 255)
    } else if low {
        Rgba::new(0xFF, 0x9F, 0x0A, 255)
    } else {
        tok.fg
    };
    let shell_col = if tok.is_dark {
        Rgba::new(200, 204, 212, 220)
    } else {
        Rgba::new(60, 66, 78, 210)
    };
    let h = 22.0;
    // Clean minimal battery icon matching reference: rounded outline + detached nub + solid fill, NO outer pill.
    let bw = 24.0;
    let bh = 12.5;
    let sx = x + 1.0;
    let sy = y + (h - bh) * 0.5;
    let shell_b = make_brush(dc, shell_col)?;
    stroke_rr(dc, Rect::new(sx, sy, bw, bh), 3.6, &shell_b, 1.35);
    fill_rr(
        dc,
        Rect::new(sx + bw + 1.6, sy + 3.6, 2.0, 5.3),
        1.0,
        &shell_b,
    );

    let max_fw = bw - 4.4;
    let fw = (max_fw * (fill_pct / 100.0)).max(if pct > 0 { 2.4 } else { 0.0 });
    if fw > 0.0 {
        let fill_r = Rect::new(sx + 2.2, sy + 2.2, fw, bh - 4.4);
        let fill_b = make_brush(dc, fill)?;
        fill_rr(dc, fill_r, 1.9, &fill_b);
        if charging && fw > 6.0 {
            let sx_shimmer = fill_r.x + (fill_r.w - 4.0) * charge_shimmer.clamp(0.0, 1.0);
            let sh_b = make_brush(dc, Rgba::new(255, 255, 255, 62))?;
            fill_rr(
                dc,
                Rect::new(sx_shimmer, fill_r.y, 4.0, fill_r.h),
                1.9,
                &sh_b,
            );
        }
    }

    if show_pct {
        let ink_b = as_brush(&make_brush(dc, tok.fg)?)?;
        text.draw_text(
            dc,
            &format!("{pct}%"),
            D2D_RECT_F {
                left: sx + bw + 8.5,
                top: y,
                right: sx + bw + 51.0,
                bottom: y + h,
            },
            &ink_b,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: true,
                centered: false,
            },
        )?;
    }
    Ok(())
}
