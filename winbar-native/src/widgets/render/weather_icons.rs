//! Crisp Direct2D animated vector weather icons (`16 DIP` bar pill through `64 DIP` hero scene).
//! Zero flat emojis; razor-sharp rounded-cap strokes at any Windows DPI.

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1Factory1,
};
use windows_numerics::Vector2;

use crate::error::Result;
use crate::render::glass::Rgba;
use crate::ui::controls::make_brush;
use crate::widgets::render::timer_icons::{draw_true_arc, make_round_stroke};
use crate::widgets::weather::WmoKind;

/// Draws a live animated weather icon centered at `(cx, cy)` with bounding size `sz`.
#[allow(clippy::too_many_arguments)]
pub fn draw_weather_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    kind: WmoKind,
    is_day: bool,
    phase: f32,
    lightning: f32,
) -> Result<()> {
    let drift_a = (phase * 0.95).sin() * sz * 0.04;
    let drift_b = (phase * 0.65 + 1.4).sin() * sz * 0.05;
    let breath = 0.5 + 0.5 * (phase * 1.55).sin();
    let is_hero = sz >= 32.0;

    match (kind, is_day) {
        (WmoKind::Clear, true) => draw_sun(dc, factory, cx, cy, sz * 0.86, phase, breath, is_hero)?,
        (WmoKind::Clear, false) => draw_moon_stars(dc, factory, cx, cy, sz * 0.86, phase, is_hero)?,
        (WmoKind::PartlyCloudy, true) => {
            draw_sun(
                dc,
                factory,
                cx + sz * 0.16,
                cy - sz * 0.14,
                sz * 0.52,
                phase,
                breath,
                is_hero,
            )?;
            draw_cloud_layer(
                dc,
                cx - sz * 0.05 + drift_a,
                cy + sz * 0.13,
                sz * 0.72,
                Rgba::new(236, 244, 255, 250),
                Rgba::new(196, 212, 232, 255),
            )?;
        }
        (WmoKind::PartlyCloudy, false) => {
            draw_moon_stars(
                dc,
                factory,
                cx + sz * 0.17,
                cy - sz * 0.15,
                sz * 0.52,
                phase,
                false,
            )?;
            draw_cloud_layer(
                dc,
                cx - sz * 0.06 + drift_a,
                cy + sz * 0.14,
                sz * 0.72,
                Rgba::new(206, 218, 238, 246),
                Rgba::new(152, 168, 196, 255),
            )?;
        }
        (WmoKind::Cloudy, _) => {
            draw_cloud_layer(
                dc,
                cx + sz * 0.11 + drift_b,
                cy - sz * 0.09,
                sz * 0.56,
                Rgba::new(178, 190, 210, 220),
                Rgba::new(138, 152, 174, 220),
            )?;
            draw_cloud_layer(
                dc,
                cx - sz * 0.04 + drift_a,
                cy + sz * 0.11,
                sz * 0.74,
                Rgba::new(226, 234, 246, 248),
                Rgba::new(172, 188, 212, 255),
            )?;
        }
        (WmoKind::Fog, _) => {
            draw_mist(dc, factory, cx, cy, sz, phase)?;
        }
        (WmoKind::Drizzle, _) => {
            draw_cloud_layer(
                dc,
                cx + drift_a * 0.6,
                cy - sz * 0.10,
                sz * 0.74,
                Rgba::new(208, 224, 242, 246),
                Rgba::new(146, 170, 200, 255),
            )?;
            draw_rain_drops(dc, factory, cx, cy + sz * 0.22, sz, phase, 2, true)?;
        }
        (WmoKind::Rain, _) => {
            draw_cloud_layer(
                dc,
                cx + drift_a * 0.6,
                cy - sz * 0.12,
                sz * 0.76,
                Rgba::new(192, 210, 232, 246),
                Rgba::new(124, 148, 178, 255),
            )?;
            draw_rain_drops(dc, factory, cx, cy + sz * 0.22, sz, phase, 3, false)?;
        }
        (WmoKind::Snow, _) => {
            draw_cloud_layer(
                dc,
                cx + drift_a * 0.6,
                cy - sz * 0.12,
                sz * 0.76,
                Rgba::new(224, 236, 250, 248),
                Rgba::new(168, 188, 216, 255),
            )?;
            draw_snowflakes(
                dc,
                cx,
                cy + sz * 0.22,
                sz,
                phase,
                if is_hero { 5 } else { 3 },
            )?;
        }
        (WmoKind::Thunderstorm, _) => {
            draw_cloud_layer(
                dc,
                cx + drift_a * 0.5,
                cy - sz * 0.13,
                sz * 0.78,
                if lightning > 0.2 {
                    Rgba::new(212, 222, 248, 255)
                } else {
                    Rgba::new(144, 156, 184, 250)
                },
                Rgba::new(92, 106, 136, 255),
            )?;
            draw_rain_drops(dc, factory, cx, cy + sz * 0.23, sz, phase, 2, true)?;
            draw_lightning_bolt(dc, factory, cx, cy + sz * 0.18, sz * 0.44, lightning)?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_sun(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    phase: f32,
    breath: f32,
    is_hero: bool,
) -> Result<()> {
    let core_r = sz * 0.25;
    let halo_r = core_r * (1.75 + 0.28 * breath);
    let halo_a = if is_hero {
        (56.0 + 36.0 * breath).round() as u8
    } else {
        (40.0 + 26.0 * breath).round() as u8
    };
    let halo_b = make_brush(dc, Rgba::new(0xFB, 0xBF, 0x24, halo_a))?;
    let sun_b = make_brush(dc, Rgba::new(0xFD, 0xC8, 0x3D, 255))?;
    let hi_b = make_brush(dc, Rgba::new(0xFF, 0xEE, 0xA8, 175))?;
    let ray_b = make_brush(dc, Rgba::new(0xFB, 0xBF, 0x24, 232))?;
    let round_ss = make_round_stroke(factory);

    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: halo_r,
                radiusY: halo_r,
            },
            &halo_b,
        );
        // 8 slowly orbiting rounded rays.
        let ray_r0 = core_r * 1.28;
        let ray_r1 = core_r * 1.66;
        let ray_sw = (sz * 0.085).clamp(1.2, 2.8);
        let rot = phase * (std::f32::consts::TAU / 18.0);
        for i in 0..8 {
            let a = rot + i as f32 * (std::f32::consts::TAU / 8.0);
            dc.DrawLine(
                Vector2 {
                    X: cx + ray_r0 * a.cos(),
                    Y: cy + ray_r0 * a.sin(),
                },
                Vector2 {
                    X: cx + ray_r1 * a.cos(),
                    Y: cy + ray_r1 * a.sin(),
                },
                &ray_b,
                ray_sw,
                round_ss.as_ref(),
            );
        }
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: core_r,
                radiusY: core_r,
            },
            &sun_b,
        );
        // Subtle upper-left specular warmth dot.
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx - core_r * 0.28,
                    Y: cy - core_r * 0.28,
                },
                radiusX: core_r * 0.34,
                radiusY: core_r * 0.34,
            },
            &hi_b,
        );
    }
    Ok(())
}

fn draw_moon_stars(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    phase: f32,
    is_hero: bool,
) -> Result<()> {
    let r = sz * 0.28;
    let glow_b = make_brush(
        dc,
        Rgba::new(0x93, 0xC5, 0xFD, if is_hero { 44 } else { 30 }),
    )?;
    let moon_b = make_brush(dc, Rgba::new(0xE0, 0xE7, 0xFF, 255))?;
    // Crisp crescent built cleanly with a rounded arc stroke for consistent DPI sharpness.
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: r * 1.65,
                radiusY: r * 1.65,
            },
            &glow_b,
        );
    }
    draw_true_arc(
        dc,
        factory,
        cx,
        cy,
        r,
        0.55,
        std::f32::consts::PI * 1.25,
        (r * 0.72).clamp(2.2, 11.0),
        Rgba::new(0xE2, 0xEA, 0xFF, 255),
    )?;
    // Subtle rim dot to sharpen crescent horn.
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx - r * 0.45,
                    Y: cy + r * 0.35,
                },
                radiusX: r * 0.24,
                radiusY: r * 0.24,
            },
            &moon_b,
        );
    }

    // Gently twinkling micro stars.
    let stars: &[(f32, f32, f32, f32)] = if is_hero {
        &[
            (0.30, -0.30, 0.06, 0.0),
            (0.42, -0.02, 0.04, 1.9),
            (-0.36, -0.26, 0.045, 3.3),
            (0.16, -0.44, 0.032, 4.7),
        ]
    } else {
        &[(0.34, -0.26, 0.08, 0.0), (-0.30, -0.30, 0.06, 2.2)]
    };
    for &(ox, oy, sr, ph) in stars {
        let tw = 0.35 + 0.65 * (0.5 + 0.5 * (phase * 2.1 + ph).sin());
        let sb = make_brush(dc, Rgba::new(0xF8, 0xFA, 0xFC, (tw * 235.0).round() as u8))?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: cx + ox * sz,
                        Y: cy + oy * sz,
                    },
                    radiusX: (sr * sz * (0.7 + 0.35 * tw)).max(0.8),
                    radiusY: (sr * sz * (0.7 + 0.35 * tw)).max(0.8),
                },
                &sb,
            );
        }
    }
    Ok(())
}

fn draw_cloud_layer(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    w: f32,
    top_col: Rgba,
    bot_col: Rgba,
) -> Result<()> {
    let base_h = w * 0.34;
    let bot_b = make_brush(dc, bot_col)?;
    let top_b = make_brush(dc, top_col)?;
    // Bottom pill body gives soft cloud base shade.
    let body = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - w * 0.5,
            top: cy - base_h * 0.35,
            right: cx + w * 0.5,
            bottom: cy + base_h * 0.65,
        },
        radiusX: base_h * 0.5,
        radiusY: base_h * 0.5,
    };
    unsafe {
        dc.FillRoundedRectangle(&body, &bot_b);
        // Upper puffs create crisp layered volume.
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx - w * 0.21,
                    Y: cy - base_h * 0.08,
                },
                radiusX: w * 0.21,
                radiusY: w * 0.19,
            },
            &top_b,
        );
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx + w * 0.05,
                    Y: cy - base_h * 0.36,
                },
                radiusX: w * 0.25,
                radiusY: w * 0.24,
            },
            &top_b,
        );
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx + w * 0.28,
                    Y: cy - base_h * 0.04,
                },
                radiusX: w * 0.18,
                radiusY: w * 0.17,
            },
            &top_b,
        );
        let top_cap = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - w * 0.44,
                top: cy - base_h * 0.32,
                right: cx + w * 0.44,
                bottom: cy + base_h * 0.42,
            },
            radiusX: base_h * 0.36,
            radiusY: base_h * 0.36,
        };
        dc.FillRoundedRectangle(&top_cap, &top_b);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_rain_drops(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    y0: f32,
    sz: f32,
    phase: f32,
    count: usize,
    light: bool,
) -> Result<()> {
    let round_ss = make_round_stroke(factory);
    let sw = (sz * 0.075).clamp(1.15, 2.2);
    let span_x = sz * 0.46;
    let fall_h = sz * 0.24;
    let len = if light { sz * 0.11 } else { sz * 0.14 };
    let speed = if light { 1.45 } else { 2.05 };
    for i in 0..count {
        let t = (phase * speed + i as f32 * 0.37) % 1.0;
        let a = (t * std::f32::consts::PI).sin().clamp(0.0, 1.0);
        let fx = if count == 1 {
            0.0
        } else {
            (i as f32 / (count - 1) as f32) - 0.5
        };
        let x = cx + fx * span_x - t * sz * 0.08;
        let y = y0 + t * fall_h;
        let col = if light {
            Rgba::new(0x7D, 0xD3, 0xFC, (a * 225.0).round() as u8)
        } else {
            Rgba::new(0x38, 0xBD, 0xF8, (a * 245.0).round() as u8)
        };
        let b = make_brush(dc, col)?;
        unsafe {
            dc.DrawLine(
                Vector2 { X: x, Y: y },
                Vector2 {
                    X: x - len * 0.34,
                    Y: y + len,
                },
                &b,
                sw,
                round_ss.as_ref(),
            );
        }
    }
    Ok(())
}

fn draw_snowflakes(
    dc: &ID2D1DeviceContext,
    cx: f32,
    y0: f32,
    sz: f32,
    phase: f32,
    count: usize,
) -> Result<()> {
    let span_x = sz * 0.52;
    let fall_h = sz * 0.26;
    let r = (sz * 0.055).clamp(1.0, 2.4);
    for i in 0..count {
        let t = (phase * 0.58 + i as f32 * (1.0 / count as f32)) % 1.0;
        let a = (t * std::f32::consts::PI).sin().clamp(0.0, 1.0);
        let fx = if count <= 1 {
            0.0
        } else {
            (i as f32 / (count - 1) as f32) - 0.5
        };
        let sway = (phase * 2.2 + i as f32 * 1.7).sin() * sz * 0.05;
        let x = cx + fx * span_x + sway;
        let y = y0 + t * fall_h;
        let b = make_brush(dc, Rgba::new(0xF1, 0xF5, 0xF9, (a * 240.0).round() as u8))?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: x, Y: y },
                    radiusX: r * (0.7 + 0.3 * a),
                    radiusY: r * (0.7 + 0.3 * a),
                },
                &b,
            );
        }
    }
    Ok(())
}

fn draw_lightning_bolt(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    flash: f32,
) -> Result<()> {
    let alpha = (180.0 + 75.0 * flash).round().clamp(0.0, 255.0) as u8;
    let col = if flash > 0.35 {
        Rgba::new(0xFF, 0xF7, 0xCC, 255)
    } else {
        Rgba::new(0xFB, 0xBF, 0x24, alpha)
    };
    let b = make_brush(dc, col)?;
    let Ok(path) = (unsafe { factory.CreatePathGeometry() }) else {
        return Ok(());
    };
    let Ok(sink) = (unsafe { path.Open() }) else {
        return Ok(());
    };
    unsafe {
        sink.BeginFigure(
            Vector2 {
                X: cx + sz * 0.08,
                Y: cy - sz * 0.42,
            },
            windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
        );
        sink.AddLine(Vector2 {
            X: cx - sz * 0.24,
            Y: cy + sz * 0.04,
        });
        sink.AddLine(Vector2 {
            X: cx - sz * 0.01,
            Y: cy + sz * 0.04,
        });
        sink.AddLine(Vector2 {
            X: cx - sz * 0.14,
            Y: cy + sz * 0.48,
        });
        sink.AddLine(Vector2 {
            X: cx + sz * 0.24,
            Y: cy - sz * 0.04,
        });
        sink.AddLine(Vector2 {
            X: cx + sz * 0.02,
            Y: cy - sz * 0.04,
        });
        sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
        let _ = sink.Close();
        dc.FillGeometry(&path, &b, None);
    }
    Ok(())
}

fn draw_mist(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    phase: f32,
) -> Result<()> {
    let round_ss = make_round_stroke(factory);
    let sw = (sz * 0.10).clamp(1.4, 3.6);
    let rows = [
        (-0.22_f32, 0.58_f32, 0.0_f32, 215u8),
        (0.0, 0.72, 1.8, 175),
        (0.22, 0.50, 3.4, 145),
    ];
    for (oy, w_frac, ph, a) in rows {
        let sx = (phase * 0.85 + ph).sin() * sz * 0.08;
        let hw = sz * w_frac * 0.5;
        let y = cy + oy * sz;
        let b = make_brush(dc, Rgba::new(0xCB, 0xD5, 0xE1, a))?;
        unsafe {
            dc.DrawLine(
                Vector2 {
                    X: cx - hw + sx,
                    Y: y,
                },
                Vector2 {
                    X: cx + hw + sx,
                    Y: y,
                },
                &b,
                sw,
                round_ss.as_ref(),
            );
        }
    }
    Ok(())
}

/// Crisp mini location pin icon centered at `(cx, cy)`.
pub fn draw_location_pin(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let b = make_brush(dc, col)?;
    let rss = make_round_stroke(factory);
    let r = sz * 0.30;
    let top_cy = cy - sz * 0.10;
    unsafe {
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: top_cy },
                radiusX: r,
                radiusY: r,
            },
            &b,
            1.25,
            rss.as_ref(),
        );
        dc.DrawLine(
            Vector2 {
                X: cx - r * 0.72,
                Y: top_cy + r * 0.65,
            },
            Vector2 {
                X: cx,
                Y: cy + sz * 0.42,
            },
            &b,
            1.25,
            rss.as_ref(),
        );
        dc.DrawLine(
            Vector2 {
                X: cx + r * 0.72,
                Y: top_cy + r * 0.65,
            },
            Vector2 {
                X: cx,
                Y: cy + sz * 0.42,
            },
            &b,
            1.25,
            rss.as_ref(),
        );
    }
    Ok(())
}

/// Crisp magnifying glass icon centered at `(cx, cy)`.
pub fn draw_search_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let b = make_brush(dc, col)?;
    let rss = make_round_stroke(factory);
    let r = sz * 0.28;
    let gx = cx - sz * 0.08;
    let gy = cy - sz * 0.08;
    unsafe {
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: gx, Y: gy },
                radiusX: r,
                radiusY: r,
            },
            &b,
            1.3,
            rss.as_ref(),
        );
        dc.DrawLine(
            Vector2 {
                X: gx + r * 0.72,
                Y: gy + r * 0.72,
            },
            Vector2 {
                X: cx + sz * 0.36,
                Y: cy + sz * 0.36,
            },
            &b,
            1.3,
            rss.as_ref(),
        );
    }
    Ok(())
}

/// Rotatable circular refresh arrow icon centered at `(cx, cy)`.
pub fn draw_refresh_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    angle_deg: f32,
    col: Rgba,
) -> Result<()> {
    let mut prev = windows_numerics::Matrix3x2::identity();
    if angle_deg.abs() > 0.2 {
        unsafe {
            dc.GetTransform(&mut prev);
            let rad = angle_deg.to_radians();
            let cos = rad.cos();
            let sin = rad.sin();
            dc.SetTransform(&windows_numerics::Matrix3x2 {
                M11: cos,
                M12: sin,
                M21: -sin,
                M22: cos,
                M31: cx - cos * cx + sin * cy,
                M32: cy - sin * cx - cos * cy,
            });
        }
    }
    let _ = crate::widgets::render::timer_icons::draw_reset_icon(dc, factory, cx, cy, sz, col);
    if angle_deg.abs() > 0.2 {
        unsafe {
            dc.SetTransform(&prev);
        }
    }
    Ok(())
}

pub use super::weather_icons_scenic::draw_scenic_weather_pill;
