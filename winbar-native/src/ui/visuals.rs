//! Custom-painted WinBar primitives: battery pill, ring gauges, sparkline, equalizer bars, gradient art.

use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F, D2D1_GRADIENT_STOP};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1Factory1, ID2D1RenderTarget,
};
use windows_numerics::Vector2;

use crate::error::{Result, WinBarError};
use crate::render::glass::Rgba;
use crate::theme::icons::draw_catalog_icon;
use crate::theme::tokens::SemanticTokens;
use crate::ui::Rect;
use crate::ui::controls::{as_brush, fill_rr, make_brush, stroke_rr};

/// Draws the vector battery pill (shell + terminal nub + proportional fill + charging green).
pub fn draw_battery_pill(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    percent: u8,
    charging: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let bw = 24.0;
    let bh = 12.0;
    let body = Rect::new(x, y, bw, bh);
    let outline = make_brush(dc, tok.fg_muted)?;
    stroke_rr(dc, body, 3.0, &outline, 1.1);
    let nub = Rect::new(x + bw + 1.0, y + 3.5, 2.0, 5.0);
    fill_rr(dc, nub, 1.0, &outline);

    let pct = percent.min(100) as f32 / 100.0;
    let fill_color = if charging {
        tok.status_ok
    } else if percent <= 15 {
        tok.status_err
    } else {
        tok.fg
    };
    let fill = make_brush(dc, fill_color)?;
    let max_fw = bw - 4.0;
    let fw = (max_fw * pct).max(if percent > 0 { 2.0 } else { 0.0 });
    if fw > 0.0 {
        fill_rr(dc, Rect::new(x + 2.0, y + 2.0, fw, bh - 4.0), 1.5, &fill);
    }
    Ok(())
}

/// Draws a circular CPU/RAM telemetry ring gauge (`0.0..=1.0`).
pub fn draw_ring_gauge(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    radius: f32,
    value: f32,
    color: Rgba,
    tok: &SemanticTokens,
) -> Result<()> {
    let track = make_brush(dc, tok.control_hover)?;
    let active = make_brush(dc, color)?;
    unsafe {
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: radius,
                radiusY: radius,
            },
            &track,
            2.2,
            None,
        );
    }
    // Segment-approximated arc avoids PathGeometry allocation for small telemetry rings.
    let segs = 24usize;
    let active_segs = ((value.clamp(0.0, 1.0) * segs as f32).round() as usize).min(segs);
    let start = -std::f32::consts::FRAC_PI_2;
    let step = std::f32::consts::TAU / segs as f32;
    for i in 0..active_segs {
        let a0 = start + i as f32 * step;
        let a1 = start + (i + 1) as f32 * step;
        unsafe {
            dc.DrawLine(
                Vector2 {
                    X: cx + a0.cos() * radius,
                    Y: cy + a0.sin() * radius,
                },
                Vector2 {
                    X: cx + a1.cos() * radius,
                    Y: cy + a1.sin() * radius,
                },
                &active,
                2.2,
                None,
            );
        }
    }
    Ok(())
}

/// Draws a minimal Bento sparkline series normalized in `0.0..=1.0`.
pub fn draw_sparkline(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    samples: &[f32],
    color: Rgba,
    tok: &SemanticTokens,
) -> Result<()> {
    let bg = make_brush(dc, tok.surface_card)?;
    fill_rr(dc, rect, 6.0, &bg);
    if samples.len() < 2 {
        return Ok(());
    }
    let line = make_brush(dc, color)?;
    let pad = 6.0;
    let iw = (rect.w - pad * 2.0).max(1.0);
    let ih = (rect.h - pad * 2.0).max(1.0);
    let dx = iw / (samples.len() - 1) as f32;
    for i in 0..(samples.len() - 1) {
        let y0 = rect.bottom() - pad - samples[i].clamp(0.0, 1.0) * ih;
        let y1 = rect.bottom() - pad - samples[i + 1].clamp(0.0, 1.0) * ih;
        unsafe {
            dc.DrawLine(
                Vector2 {
                    X: rect.x + pad + i as f32 * dx,
                    Y: y0,
                },
                Vector2 {
                    X: rect.x + pad + (i + 1) as f32 * dx,
                    Y: y1,
                },
                &line,
                1.6,
                None,
            );
        }
    }
    Ok(())
}

/// Draws compact equalizer bars (`heights` normalized `0.0..=1.0`).
pub fn draw_equalizer_bars(
    dc: &ID2D1DeviceContext,
    x: f32,
    y: f32,
    height: f32,
    heights: &[f32],
    color: Rgba,
) -> Result<()> {
    let brush = make_brush(dc, color)?;
    for (i, &h) in heights.iter().enumerate() {
        let bh = (height * h.clamp(0.15, 1.0)).max(2.0);
        let rx = x + i as f32 * 5.0;
        let ry = y + (height - bh) * 0.5;
        let r = D2D_RECT_F {
            left: rx,
            top: ry,
            right: rx + 3.0,
            bottom: ry + bh,
        };
        unsafe {
            dc.FillRectangle(&r, &brush);
        }
    }
    Ok(())
}

/// Draws the shared coral→magenta→purple media artwork placeholder tile with music note glyph.
pub fn draw_gradient_art(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    rect: Rect,
    radius: f32,
    icon_sz: f32,
) -> Result<()> {
    let stops = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: D2D1_COLOR_F {
                r: 1.0,
                g: 0.42,
                b: 0.21,
                a: 1.0,
            },
        },
        D2D1_GRADIENT_STOP {
            position: 0.5,
            color: D2D1_COLOR_F {
                r: 1.0,
                g: 0.176,
                b: 0.333,
                a: 1.0,
            },
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: D2D1_COLOR_F {
                r: 0.635,
                g: 0.11,
                b: 0.686,
                a: 1.0,
            },
        },
    ];
    let gsc = unsafe {
        ID2D1RenderTarget::CreateGradientStopCollection(
            dc,
            &stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )
    }
    .map_err(|err| WinBarError::NativeHandle {
        operation: "CreateGradientStopCollection(media_art)",
        win_error: err.code().0 as u32,
    })?;
    let lg = unsafe {
        dc.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 {
                    X: rect.x,
                    Y: rect.y,
                },
                endPoint: Vector2 {
                    X: rect.right(),
                    Y: rect.bottom(),
                },
            },
            None,
            &gsc,
        )
    }
    .map_err(|err| WinBarError::NativeHandle {
        operation: "CreateLinearGradientBrush(media_art)",
        win_error: err.code().0 as u32,
    })?;
    let rr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: rect.x,
            top: rect.y,
            right: rect.right(),
            bottom: rect.bottom(),
        },
        radiusX: radius,
        radiusY: radius,
    };
    unsafe {
        dc.FillRoundedRectangle(&rr, &lg);
    }
    let white = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
    draw_catalog_icon(
        dc,
        factory,
        "music_note",
        rect.x + (rect.w - icon_sz) * 0.5,
        rect.y + (rect.h - icon_sz) * 0.5,
        icon_sz,
        &white,
    );
    Ok(())
}
