//! **Scenic Sky Weather Pill** renderer for the top bar (all 8 conditions + bottom waves).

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
use crate::widgets::render::timer_icons::make_round_stroke;
use crate::widgets::weather::WmoKind;

/// Returns `(sky_top, sky_bottom, wave_front, wave_back)` for the Scenic Sky Weather Pill.
pub fn scenic_sky_palette(kind: WmoKind, is_day: bool) -> (Rgba, Rgba, Rgba, Rgba) {
    match (kind, is_day) {
        (WmoKind::Clear, true) => (
            Rgba::new(0x16, 0x62, 0xC4, 255),
            Rgba::new(0x2E, 0x86, 0xE5, 255),
            Rgba::new(0x5B, 0xA7, 0xF5, 118),
            Rgba::new(0x7D, 0xBE, 0xFA, 62),
        ),
        (WmoKind::Clear, false) => (
            Rgba::new(0x13, 0x1D, 0x45, 255),
            Rgba::new(0x26, 0x39, 0x76, 255),
            Rgba::new(0x4F, 0x6C, 0xC9, 96),
            Rgba::new(0x79, 0x92, 0xE0, 50),
        ),
        (WmoKind::PartlyCloudy, true) => (
            Rgba::new(0x16, 0x5E, 0xBE, 255),
            Rgba::new(0x2A, 0x7B, 0xD8, 255),
            Rgba::new(0x57, 0x9F, 0xEE, 122),
            Rgba::new(0x82, 0xBB, 0xF5, 64),
        ),
        (WmoKind::PartlyCloudy, false) => (
            Rgba::new(0x18, 0x24, 0x4B, 255),
            Rgba::new(0x2E, 0x42, 0x78, 255),
            Rgba::new(0x54, 0x6E, 0xBA, 96),
            Rgba::new(0x7B, 0x94, 0xD6, 50),
        ),
        (WmoKind::Cloudy, _) => (
            Rgba::new(0x36, 0x4B, 0x69, 255),
            Rgba::new(0x50, 0x67, 0x87, 255),
            Rgba::new(0x7B, 0x96, 0xB8, 92),
            Rgba::new(0xA4, 0xB8, 0xD1, 48),
        ),
        (WmoKind::Fog, _) => (
            Rgba::new(0x45, 0x58, 0x6E, 255),
            Rgba::new(0x63, 0x78, 0x8F, 255),
            Rgba::new(0xA5, 0xB8, 0xCC, 98),
            Rgba::new(0xC6, 0xD3, 0xE0, 56),
        ),
        (WmoKind::Drizzle, _) => (
            Rgba::new(0x1D, 0x46, 0x6E, 255),
            Rgba::new(0x30, 0x61, 0x8F, 255),
            Rgba::new(0x5E, 0x9A, 0xCF, 106),
            Rgba::new(0x88, 0xBA, 0xE4, 54),
        ),
        (WmoKind::Rain, _) => (
            Rgba::new(0x16, 0x39, 0x5D, 255),
            Rgba::new(0x26, 0x53, 0x80, 255),
            Rgba::new(0x4D, 0x8C, 0xC8, 112),
            Rgba::new(0x76, 0xAB, 0xDC, 58),
        ),
        (WmoKind::Snow, _) => (
            Rgba::new(0x2A, 0x4D, 0x78, 255),
            Rgba::new(0x4C, 0x78, 0xA8, 255),
            Rgba::new(0xE2, 0xF1, 0xFF, 168),
            Rgba::new(0xFF, 0xFF, 0xFF, 82),
        ),
        (WmoKind::Thunderstorm, _) => (
            Rgba::new(0x1F, 0x20, 0x44, 255),
            Rgba::new(0x38, 0x34, 0x6B, 255),
            Rgba::new(0x76, 0x68, 0xE8, 86),
            Rgba::new(0xA7, 0x9B, 0xFA, 44),
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_wave_ribbon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    base_y_frac: f32,
    amp: f32,
    freq: f32,
    phase: f32,
    col: Rgba,
) -> Result<()> {
    let Ok(path) = (unsafe { factory.CreatePathGeometry() }) else {
        return Ok(());
    };
    let Ok(sink) = (unsafe { path.Open() }) else {
        return Ok(());
    };
    let steps = 22usize;
    let base_y = y + h * base_y_frac;
    unsafe {
        let y0 = base_y + (phase).sin() * amp;
        sink.BeginFigure(
            Vector2 { X: x, Y: y0 },
            windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
        );
        for i in 1..=steps {
            let u = i as f32 / steps as f32;
            let px = x + u * w;
            let py = base_y + (u * std::f32::consts::TAU * freq - phase).sin() * amp;
            sink.AddLine(Vector2 { X: px, Y: py });
        }
        sink.AddLine(Vector2 {
            X: x + w,
            Y: y + h + 2.0,
        });
        sink.AddLine(Vector2 {
            X: x,
            Y: y + h + 2.0,
        });
        sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
        let _ = sink.Close();
        let b = make_brush(dc, col)?;
        dc.FillGeometry(&path, &b, None);
    }
    Ok(())
}

fn draw_halo_sun(dc: &ID2D1DeviceContext, cx: f32, cy: f32, r: f32, breath: f32) -> Result<()> {
    let outer_r = r * (1.58 + breath * 0.14);
    let halo_b = make_brush(dc, Rgba::new(0xFF, 0xE0, 0x82, 82))?;
    let core_b = make_brush(dc, Rgba::new(0xFF, 0xD5, 0x4F, 255))?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: outer_r,
                radiusY: outer_r,
            },
            &halo_b,
        );
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: r,
                radiusY: r,
            },
            &core_b,
        );
    }
    Ok(())
}

fn draw_puffy_cloud(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    scale: f32,
    top_col: Rgba,
) -> Result<()> {
    let b = make_brush(dc, top_col)?;
    unsafe {
        // Bottom flat pill base
        dc.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - 5.2 * scale,
                    top: cy - 0.6 * scale,
                    right: cx + 5.2 * scale,
                    bottom: cy + 3.2 * scale,
                },
                radiusX: 1.9 * scale,
                radiusY: 1.9 * scale,
            },
            &b,
        );
        // Center main puff
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx - 0.3 * scale,
                    Y: cy - 0.9 * scale,
                },
                radiusX: 3.1 * scale,
                radiusY: 2.9 * scale,
            },
            &b,
        );
        // Left puff
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx - 3.0 * scale,
                    Y: cy + 0.5 * scale,
                },
                radiusX: 2.1 * scale,
                radiusY: 2.0 * scale,
            },
            &b,
        );
        // Right puff
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx + 2.9 * scale,
                    Y: cy + 0.6 * scale,
                },
                radiusX: 2.2 * scale,
                radiusY: 2.0 * scale,
            },
            &b,
        );
    }
    Ok(())
}

fn draw_mini_crescent(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    r: f32,
    sky_mask: Rgba,
    moon_col: Rgba,
) -> Result<()> {
    let halo_b = make_brush(dc, Rgba::new(0xE2, 0xE8, 0xF0, 42))?;
    let mb = make_brush(dc, moon_col)?;
    let cut = make_brush(dc, sky_mask)?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: r * 1.55,
                radiusY: r * 1.55,
            },
            &halo_b,
        );
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: r,
                radiusY: r,
            },
            &mb,
        );
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx + r * 0.42,
                    Y: cy - r * 0.30,
                },
                radiusX: r * 0.85,
                radiusY: r * 0.85,
            },
            &cut,
        );
    }
    Ok(())
}

fn draw_twinkle_dot(dc: &ID2D1DeviceContext, cx: f32, cy: f32, r: f32, alpha: f32) -> Result<()> {
    let b = make_brush(dc, Rgba::new(255, 255, 255, (alpha * 235.0).round() as u8))?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: r,
                radiusY: r,
            },
            &b,
        );
    }
    Ok(())
}

/// Renders the **Scenic Sky Weather Pill**: vibrant clipped stadium sky capsule with
/// bold white temperature on the left, live animated weather scene on the right, and
/// a gently undulating translucent horizon wave along the bottom.
#[allow(clippy::too_many_arguments)]
pub fn draw_scenic_weather_pill(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut crate::render::text::TextRenderer,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    kind: WmoKind,
    is_day: bool,
    phase: f32,
    lightning: f32,
    temp_label: Option<&str>,
    active: bool,
) -> Result<()> {
    use windows::Win32::Graphics::Direct2D::{
        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
        D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
        ID2D1Geometry, ID2D1RenderTarget,
    };
    use windows::core::Interface;

    let r = h * 0.5;
    let cy = y + r;
    let (sky_top, sky_bot, wave_front, wave_back) = scenic_sky_palette(kind, is_day);

    let rr_struct = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        },
        radiusX: r,
        radiusY: r,
    };
    let clip_geom = unsafe { factory.CreateRoundedRectangleGeometry(&rr_struct) }.ok();

    if let Some(geom) = clip_geom {
        let mask_iface: ID2D1Geometry =
            geom.cast()
                .map_err(|err| crate::error::WinBarError::ComInit {
                    hresult: err.code().0,
                    context: "cast(scenic_weather_rr)",
                })?;
        let params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F {
                left: x - 1.0,
                top: y - 1.0,
                right: x + w + 1.0,
                bottom: y + h + 1.0,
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

        // 1. Vibrant diagonal/vertical sky gradient.
        let stops = [
            windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                position: 0.0,
                color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                    r: sky_top.r as f32 / 255.0,
                    g: sky_top.g as f32 / 255.0,
                    b: sky_top.b as f32 / 255.0,
                    a: 1.0,
                },
            },
            windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                position: 1.0,
                color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                    r: sky_bot.r as f32 / 255.0,
                    g: sky_bot.g as f32 / 255.0,
                    b: sky_bot.b as f32 / 255.0,
                    a: 1.0,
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
            let lprops = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { X: x, Y: y },
                endPoint: Vector2 { X: x + w, Y: y + h },
            };
            if let Ok(grad) = unsafe { dc.CreateLinearGradientBrush(&lprops, None, &sc) } {
                unsafe {
                    dc.FillRectangle(
                        &D2D_RECT_F {
                            left: x,
                            top: y,
                            right: x + w,
                            bottom: y + h,
                        },
                        &grad,
                    );
                }
            }
        }

        // 2. Subtle thunderstorm lightning sky flash wash.
        if lightning > 0.04 {
            let fl = make_brush(
                dc,
                Rgba::new(235, 240, 255, (lightning * 110.0).round() as u8),
            )?;
            unsafe {
                dc.FillRectangle(
                    &D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    },
                    &fl,
                );
            }
        }

        // 3. Gently undulating dual bottom horizon waves (signature scenic detail).
        draw_wave_ribbon(
            dc,
            factory,
            x,
            y,
            w,
            h,
            0.80,
            1.5,
            1.65,
            phase * 0.85 + 1.2,
            wave_back,
        )?;
        draw_wave_ribbon(
            dc,
            factory,
            x,
            y,
            w,
            h,
            0.84,
            1.35,
            2.15,
            phase * 1.25,
            wave_front,
        )?;

        // 4. Right-side live animated weather micro-scene (or centered when no temp).
        let scx = if temp_label.is_some() {
            x + w - 16.0
        } else {
            x + w * 0.5
        };
        let breath = 0.5 + 0.5 * (phase * 1.3).sin();
        let bob_a = (phase * 1.05).sin() * 1.0;
        let drift_x = (phase * 0.72).sin() * 1.4;
        let rss = make_round_stroke(factory);

        match (kind, is_day) {
            (WmoKind::Clear, true) => {
                draw_halo_sun(dc, scx, cy - 0.8, 4.4, breath)?;
            }
            (WmoKind::Clear, false) => {
                draw_mini_crescent(
                    dc,
                    scx + 0.8,
                    cy - 0.8,
                    4.3,
                    sky_top,
                    Rgba::new(0xFD, 0xE6, 0x8A, 255),
                )?;
                draw_twinkle_dot(
                    dc,
                    scx - 7.5,
                    cy - 4.2,
                    0.9,
                    0.45 + 0.55 * (phase * 1.7).sin().abs(),
                )?;
                draw_twinkle_dot(
                    dc,
                    scx - 5.2,
                    cy + 2.8,
                    0.7,
                    0.35 + 0.65 * (phase * 2.1 + 1.3).sin().abs(),
                )?;
                draw_twinkle_dot(
                    dc,
                    scx + 6.8,
                    cy - 5.0,
                    0.75,
                    0.4 + 0.6 * (phase * 1.4 + 2.4).sin().abs(),
                )?;
            }
            (WmoKind::PartlyCloudy, true) => {
                // Exact signature layout: golden halo sun on upper-right + puffy white cloud front-left.
                draw_halo_sun(dc, scx + 3.2, cy - 1.6, 3.6, breath)?;
                draw_puffy_cloud(
                    dc,
                    scx - 4.4 + drift_x * 0.5,
                    cy + 2.2 + bob_a * 0.35,
                    0.82,
                    Rgba::new(0xF1, 0xF5, 0xFF, 255),
                )?;
            }
            (WmoKind::PartlyCloudy, false) => {
                draw_mini_crescent(
                    dc,
                    scx + 3.4,
                    cy - 2.2,
                    3.5,
                    sky_top,
                    Rgba::new(0xE2, 0xE8, 0xF0, 255),
                )?;
                draw_twinkle_dot(
                    dc,
                    scx - 6.8,
                    cy - 4.8,
                    0.75,
                    0.4 + 0.6 * (phase * 1.8).sin().abs(),
                )?;
                draw_puffy_cloud(
                    dc,
                    scx - 4.2 + drift_x * 0.5,
                    cy + 2.4 + bob_a * 0.35,
                    0.80,
                    Rgba::new(0xD8, 0xE2, 0xF2, 248),
                )?;
            }
            (WmoKind::Cloudy, _) => {
                draw_puffy_cloud(
                    dc,
                    scx + 2.4 - drift_x * 0.45,
                    cy - 1.8,
                    0.76,
                    Rgba::new(0xB8, 0xC6, 0xDA, 220),
                )?;
                draw_puffy_cloud(
                    dc,
                    scx - 3.6 + drift_x * 0.55,
                    cy + 1.8 + bob_a * 0.25,
                    0.88,
                    Rgba::new(0xEA, 0xF0, 0xF8, 252),
                )?;
            }
            (WmoKind::Fog, _) => {
                let mist_b = make_brush(dc, Rgba::new(0xE2, 0xEC, 0xF5, 225))?;
                let mist_dim = make_brush(dc, Rgba::new(0xCB, 0xD8, 0xE6, 175))?;
                unsafe {
                    for (i, (yy, hw, b)) in [
                        (cy - 3.5, 6.2, &mist_dim),
                        (cy, 7.6, &mist_b),
                        (cy + 3.5, 5.4, &mist_dim),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let ox = (phase * 0.8 + i as f32 * 1.6).sin() * 2.0;
                        dc.DrawLine(
                            Vector2 {
                                X: scx - hw + ox,
                                Y: yy,
                            },
                            Vector2 {
                                X: scx + hw + ox,
                                Y: yy,
                            },
                            b,
                            1.9,
                            rss.as_ref(),
                        );
                    }
                }
            }
            (WmoKind::Drizzle, _) => {
                draw_puffy_cloud(
                    dc,
                    scx + drift_x * 0.35,
                    cy - 1.4,
                    0.86,
                    Rgba::new(0xDC, 0xE7, 0xF5, 248),
                )?;
                let drop_b = make_brush(dc, Rgba::new(0x93, 0xD5, 0xFF, 235))?;
                unsafe {
                    for i in 0..3 {
                        let t = ((phase * 0.95 + i as f32 * 0.33) % 1.0).max(0.0);
                        let dx = scx - 3.8 + i as f32 * 3.8 - t * 1.2;
                        let dy = cy + 2.2 + t * 5.2;
                        dc.DrawLine(
                            Vector2 { X: dx, Y: dy },
                            Vector2 {
                                X: dx - 0.8,
                                Y: dy + 2.2,
                            },
                            &drop_b,
                            1.25,
                            rss.as_ref(),
                        );
                    }
                }
            }
            (WmoKind::Rain, _) => {
                draw_puffy_cloud(
                    dc,
                    scx + drift_x * 0.35,
                    cy - 1.8,
                    0.88,
                    Rgba::new(0xC7, 0xD8, 0xEE, 248),
                )?;
                let drop_b = make_brush(dc, Rgba::new(0x7D, 0xCF, 0xFF, 245))?;
                unsafe {
                    for i in 0..4 {
                        let t = ((phase * 1.35 + i as f32 * 0.25) % 1.0).max(0.0);
                        let dx = scx - 5.0 + i as f32 * 3.3 - t * 1.8;
                        let dy = cy + 1.8 + t * 6.0;
                        dc.DrawLine(
                            Vector2 { X: dx, Y: dy },
                            Vector2 {
                                X: dx - 1.2,
                                Y: dy + 3.0,
                            },
                            &drop_b,
                            1.35,
                            rss.as_ref(),
                        );
                    }
                }
            }
            (WmoKind::Snow, _) => {
                draw_puffy_cloud(
                    dc,
                    scx + drift_x * 0.3,
                    cy - 1.8,
                    0.86,
                    Rgba::new(0xED, 0xF5, 0xFF, 250),
                )?;
                let flk_b = make_brush(dc, Rgba::new(255, 255, 255, 240))?;
                unsafe {
                    for i in 0..4 {
                        let t = ((phase * 0.55 + i as f32 * 0.25) % 1.0).max(0.0);
                        let sway = (phase * 1.6 + i as f32 * 1.9).sin() * 1.4;
                        let fx = scx - 4.8 + i as f32 * 3.2 + sway;
                        let fy = cy + 1.8 + t * 6.2;
                        dc.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: Vector2 { X: fx, Y: fy },
                                radiusX: 1.05,
                                radiusY: 1.05,
                            },
                            &flk_b,
                        );
                    }
                }
            }
            (WmoKind::Thunderstorm, _) => {
                draw_puffy_cloud(
                    dc,
                    scx + drift_x * 0.3,
                    cy - 2.0,
                    0.90,
                    Rgba::new(0xA4, 0xB2, 0xD0, 242),
                )?;
                let drop_b = make_brush(dc, Rgba::new(0x93, 0xC5, 0xFD, 200))?;
                unsafe {
                    for i in 0..2 {
                        let t = ((phase * 1.5 + i as f32 * 0.5) % 1.0).max(0.0);
                        let dx = scx - 4.8 + i as f32 * 9.0 - t * 1.5;
                        let dy = cy + 2.0 + t * 5.2;
                        dc.DrawLine(
                            Vector2 { X: dx, Y: dy },
                            Vector2 {
                                X: dx - 1.1,
                                Y: dy + 2.8,
                            },
                            &drop_b,
                            1.2,
                            rss.as_ref(),
                        );
                    }
                    // Crisp golden-white lightning bolt
                    let bolt_a = if lightning > 0.08 { 255 } else { 195 };
                    let bolt_b = make_brush(dc, Rgba::new(0xFD, 0xE0, 0x47, bolt_a))?;
                    dc.DrawLine(
                        Vector2 {
                            X: scx + 0.5,
                            Y: cy + 0.4,
                        },
                        Vector2 {
                            X: scx - 1.6,
                            Y: cy + 3.6,
                        },
                        &bolt_b,
                        1.6,
                        rss.as_ref(),
                    );
                    dc.DrawLine(
                        Vector2 {
                            X: scx - 1.6,
                            Y: cy + 3.6,
                        },
                        Vector2 {
                            X: scx + 0.9,
                            Y: cy + 3.6,
                        },
                        &bolt_b,
                        1.4,
                        rss.as_ref(),
                    );
                    dc.DrawLine(
                        Vector2 {
                            X: scx + 0.9,
                            Y: cy + 3.6,
                        },
                        Vector2 {
                            X: scx - 1.2,
                            Y: cy + 7.2,
                        },
                        &bolt_b,
                        1.5,
                        rss.as_ref(),
                    );
                }
            }
        }

        // 5. Left-side crisp bold white temperature label with subtle drop shadow.
        if let Some(lbl) = temp_label {
            let shadow_b = crate::ui::controls::as_brush(&make_brush(dc, Rgba::new(0, 0, 0, 56))?)?;
            let white_b =
                crate::ui::controls::as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
            let style = crate::render::text::TextStyle {
                family: crate::theme::DEFAULT_FONT_FAMILY,
                size_dip: 11.5,
                semibold: true,
                centered: false,
            };
            text.draw_text(
                dc,
                lbl,
                D2D_RECT_F {
                    left: x + 8.0,
                    top: y + 0.7,
                    right: x + w - 26.0,
                    bottom: y + h + 0.7,
                },
                &shadow_b,
                style,
            )?;
            text.draw_text(
                dc,
                lbl,
                D2D_RECT_F {
                    left: x + 8.0,
                    top: y,
                    right: x + w - 26.0,
                    bottom: y + h,
                },
                &white_b,
                style,
            )?;
        }

        // Pop clip layer and explicitly drop ManuallyDrop mask.
        unsafe {
            dc.PopLayer();
            let mut mask = params.geometricMask;
            let mut op = params.opacityBrush;
            std::mem::ManuallyDrop::drop(&mut mask);
            std::mem::ManuallyDrop::drop(&mut op);
        }
    }

    // 6. Subtle glass rim & hover brightness outline.
    let rim_a = if active { 112 } else { 52 };
    let rim_b = make_brush(dc, Rgba::new(255, 255, 255, rim_a))?;
    unsafe {
        dc.DrawRoundedRectangle(&rr_struct, &rim_b, 0.9, None);
    }
    Ok(())
}
