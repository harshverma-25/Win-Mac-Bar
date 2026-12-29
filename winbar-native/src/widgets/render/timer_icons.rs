//! Crisp Direct2D rounded-cap vector helpers & true `AddArc` geometry for the Pomodoro Timer.
//! Replaces jagged straight line-segment arcs and flat-cap shapes across bar & popup.

use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_ROUND, D2D1_ELLIPSE,
    D2D1_LINE_JOIN_ROUND, D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    ID2D1DeviceContext, ID2D1Factory, ID2D1Factory1, ID2D1StrokeStyle,
};
use windows_numerics::Vector2;

use crate::error::Result;
use crate::render::glass::Rgba;
use crate::ui::controls::make_brush;

/// Creates a rounded-cap, rounded-join stroke style so arcs & icons stay razor-sharp at any DPI.
pub fn make_round_stroke(factory: &ID2D1Factory1) -> Option<ID2D1StrokeStyle> {
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 2.0,
        ..Default::default()
    };
    unsafe { ID2D1Factory::CreateStrokeStyle(factory, &props, None).ok() }
}

/// Draws a silky true circular arc clockwise from `start_rad` over `sweep_rad` with round caps.
#[allow(clippy::too_many_arguments)]
pub fn draw_true_arc(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    radius: f32,
    start_rad: f32,
    sweep_rad: f32,
    stroke_w: f32,
    col: Rgba,
) -> Result<()> {
    let sw = sweep_rad.clamp(0.0, std::f32::consts::TAU);
    if sw < 0.008 || radius <= 0.5 {
        return Ok(());
    }
    let b = make_brush(dc, col)?;
    let round_ss = make_round_stroke(factory);
    if sw >= std::f32::consts::TAU - 0.004 {
        unsafe {
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: radius,
                    radiusY: radius,
                },
                &b,
                stroke_w,
                round_ss.as_ref(),
            );
        }
        return Ok(());
    }

    let Ok(path) = (unsafe { factory.CreatePathGeometry() }) else {
        return Ok(());
    };
    let Ok(sink) = (unsafe { path.Open() }) else {
        return Ok(());
    };
    let end_rad = start_rad + sw;
    let p0 = Vector2 {
        X: cx + radius * start_rad.cos(),
        Y: cy + radius * start_rad.sin(),
    };
    let p1 = Vector2 {
        X: cx + radius * end_rad.cos(),
        Y: cy + radius * end_rad.sin(),
    };
    let arc_size = if sw > std::f32::consts::PI {
        D2D1_ARC_SIZE_LARGE
    } else {
        D2D1_ARC_SIZE_SMALL
    };
    unsafe {
        sink.BeginFigure(
            p0,
            windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_HOLLOW,
        );
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: p1,
            size: D2D_SIZE_F {
                width: radius,
                height: radius,
            },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: arc_size,
        });
        sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_OPEN);
        let _ = sink.Close();
        dc.DrawGeometry(&path, &b, stroke_w, round_ss.as_ref());
    }
    Ok(())
}

/// Crisp Apple-grade rounded-cap stopwatch icon (crown + stem + side pusher + hands).
pub fn draw_stopwatch_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let b = make_brush(dc, col)?;
    let round_ss = make_round_stroke(factory);
    let ss = round_ss.as_ref();
    let stroke = (sz * 0.095).clamp(1.3, 1.6);
    let r = sz * 0.36;
    let body_cy = cy + sz * 0.08;
    unsafe {
        // Watch bezel circle.
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: body_cy },
                radiusX: r,
                radiusY: r,
            },
            &b,
            stroke,
            ss,
        );
        // Crown cap & tiny stem.
        let top_y = body_cy - r - sz * 0.14;
        dc.DrawLine(
            Vector2 {
                X: cx - sz * 0.13,
                Y: top_y,
            },
            Vector2 {
                X: cx + sz * 0.13,
                Y: top_y,
            },
            &b,
            stroke,
            ss,
        );
        dc.DrawLine(
            Vector2 { X: cx, Y: top_y },
            Vector2 {
                X: cx,
                Y: body_cy - r,
            },
            &b,
            stroke * 0.9,
            ss,
        );
        // Angled side pusher (45° top-right).
        let px0 = cx + r * 0.72;
        let py0 = body_cy - r * 0.72;
        dc.DrawLine(
            Vector2 { X: px0, Y: py0 },
            Vector2 {
                X: px0 + sz * 0.10,
                Y: py0 - sz * 0.10,
            },
            &b,
            stroke * 0.9,
            ss,
        );
        // Crisp rounded minute hand sweeping forward.
        dc.DrawLine(
            Vector2 { X: cx, Y: body_cy },
            Vector2 {
                X: cx,
                Y: body_cy - r * 0.56,
            },
            &b,
            stroke * 0.95,
            ss,
        );
        dc.DrawLine(
            Vector2 { X: cx, Y: body_cy },
            Vector2 {
                X: cx + r * 0.40,
                Y: body_cy + r * 0.24,
            },
            &b,
            stroke * 0.95,
            ss,
        );
    }
    Ok(())
}

/// Crisp circular curved-arrow Reset icon with rounded caps.
pub fn draw_reset_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let r = sz * 0.38;
    let stroke = (sz * 0.11).clamp(1.3, 1.65);
    // Sweep ~280° starting right after top-left gap.
    draw_true_arc(
        dc,
        factory,
        cx,
        cy,
        r,
        -std::f32::consts::FRAC_PI_2 + 0.55,
        std::f32::consts::TAU - 1.15,
        stroke,
        col,
    )?;
    // Arrowhead perched at the top-left start of the arc.
    let a = -std::f32::consts::FRAC_PI_2 + 0.55;
    let ax = cx + r * a.cos();
    let ay = cy + r * a.sin();
    let b = make_brush(dc, col)?;
    let round_ss = make_round_stroke(factory);
    let ss = round_ss.as_ref();
    let arm = sz * 0.22;
    unsafe {
        dc.DrawLine(
            Vector2 { X: ax, Y: ay },
            Vector2 {
                X: ax - arm,
                Y: ay - arm * 0.15,
            },
            &b,
            stroke,
            ss,
        );
        dc.DrawLine(
            Vector2 { X: ax, Y: ay },
            Vector2 {
                X: ax + arm * 0.15,
                Y: ay - arm,
            },
            &b,
            stroke,
            ss,
        );
    }
    Ok(())
}
