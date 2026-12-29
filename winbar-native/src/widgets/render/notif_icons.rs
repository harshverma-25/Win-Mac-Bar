//! Crisp Direct2D rounded-cap vector icons for the Notification System widget:
//! - Top-bar Bell icon with damped swing, unread count badge pill, and DND slash.
//! - Calm empty-state bell-check glyph.

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, ID2D1DeviceContext, ID2D1Factory1};
use windows_numerics::Vector2;

use crate::error::Result;
use crate::render::glass::Rgba;
use crate::render::text::{TextRenderer, TextStyle};
use crate::theme::DEFAULT_FONT_FAMILY;
use crate::ui::Rect;
use crate::ui::controls::{as_brush, fill_rr, make_brush};
use crate::widgets::render::timer_icons::make_round_stroke;

/// Draws the top-bar Bell icon centered at `(cx, cy)` with optional swing, DND slash,
/// and coral unread badge pill.
#[allow(clippy::too_many_arguments)]
pub fn draw_bell_bar_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    cx: f32,
    cy: f32,
    sz: f32,
    fg: Rgba,
    dnd: bool,
    swing_deg: f32,
    badge: Option<&str>,
    badge_scale: f32,
) -> Result<()> {
    let rss = make_round_stroke(factory);
    let ss = rss.as_ref();
    let sw = (sz * 0.105).clamp(1.3, 1.6);
    let col = if dnd {
        Rgba::new(0x94, 0xA3, 0xB8, 220)
    } else {
        fg
    };
    let b = make_brush(dc, col)?;

    let mut prev = windows_numerics::Matrix3x2::identity();
    let has_rot = swing_deg.abs() > 0.15;
    if has_rot {
        unsafe {
            dc.GetTransform(&mut prev);
            let rad = swing_deg.to_radians();
            let cos = rad.cos();
            let sin = rad.sin();
            let piv_y = cy - sz * 0.36;
            dc.SetTransform(&windows_numerics::Matrix3x2 {
                M11: cos,
                M12: sin,
                M21: -sin,
                M22: cos,
                M31: cx - cos * cx + sin * piv_y,
                M32: piv_y - sin * cx - cos * piv_y,
            });
        }
    }

    // Crisp classic bell silhouette
    if let Ok(path) = unsafe { factory.CreatePathGeometry() }
        && let Ok(sink) = unsafe { path.Open() }
    {
        unsafe {
            sink.BeginFigure(
                Vector2 {
                    X: cx - sz * 0.34,
                    Y: cy + sz * 0.22,
                },
                windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_HOLLOW,
            );
            sink.AddLine(Vector2 {
                X: cx - sz * 0.25,
                Y: cy + sz * 0.06,
            });
            sink.AddLine(Vector2 {
                X: cx - sz * 0.25,
                Y: cy - sz * 0.12,
            });
            sink.AddBezier(
                &windows::Win32::Graphics::Direct2D::Common::D2D1_BEZIER_SEGMENT {
                    point1: Vector2 {
                        X: cx - sz * 0.25,
                        Y: cy - sz * 0.42,
                    },
                    point2: Vector2 {
                        X: cx + sz * 0.25,
                        Y: cy - sz * 0.42,
                    },
                    point3: Vector2 {
                        X: cx + sz * 0.25,
                        Y: cy - sz * 0.12,
                    },
                },
            );
            sink.AddLine(Vector2 {
                X: cx + sz * 0.25,
                Y: cy + sz * 0.06,
            });
            sink.AddLine(Vector2 {
                X: cx + sz * 0.34,
                Y: cy + sz * 0.22,
            });
            sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            dc.DrawGeometry(&path, &b, sw, ss);
        }
    }
    unsafe {
        // Bottom brim
        dc.DrawLine(
            Vector2 {
                X: cx - sz * 0.38,
                Y: cy + sz * 0.22,
            },
            Vector2 {
                X: cx + sz * 0.38,
                Y: cy + sz * 0.22,
            },
            &b,
            sw,
            ss,
        );
        // Clapper dot
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx,
                    Y: cy + sz * 0.37,
                },
                radiusX: sz * 0.08,
                radiusY: sz * 0.08,
            },
            &b,
        );
    }

    if has_rot {
        unsafe {
            dc.SetTransform(&prev);
        }
    }

    // DND diagonal slash
    if dnd {
        unsafe {
            dc.DrawLine(
                Vector2 {
                    X: cx - sz * 0.38,
                    Y: cy - sz * 0.34,
                },
                Vector2 {
                    X: cx + sz * 0.38,
                    Y: cy + sz * 0.36,
                },
                &b,
                sw * 1.05,
                ss,
            );
        }
    }

    // Unread coral pill badge (top-right corner of bell)
    if let Some(lbl) = badge {
        let bh = 11.5 * badge_scale;
        let bw = (if lbl.len() == 1 { 11.5 } else { 15.5 }) * badge_scale;
        let bx = cx + sz * 0.06;
        let by = cy - sz * 0.56;
        let badge_col = Rgba::new(0xF8, 0x71, 0x71, 255);
        let bb = make_brush(dc, badge_col)?;
        fill_rr(dc, Rect::new(bx, by, bw, bh), bh * 0.5, &bb);
        let wb = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
        text.draw_text(
            dc,
            lbl,
            D2D_RECT_F {
                left: bx,
                top: by - 0.5,
                right: bx + bw,
                bottom: by + bh,
            },
            &wb,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 8.0 * badge_scale.clamp(0.8, 1.15),
                semibold: true,
                centered: true,
            },
        )?;
    }
    Ok(())
}

/// Calm centered bell-check icon for the empty Notification Center state.
pub fn draw_notif_empty_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let bg = make_brush(dc, Rgba::new(col.r, col.g, col.b, 26))?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: sz * 0.62,
                radiusY: sz * 0.62,
            },
            &bg,
        );
    }
    let rss = make_round_stroke(factory);
    let b = make_brush(dc, col)?;
    let sw = 2.0_f32;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: cx - sz * 0.22,
                Y: cy + sz * 0.02,
            },
            Vector2 {
                X: cx - sz * 0.06,
                Y: cy + sz * 0.18,
            },
            &b,
            sw,
            rss.as_ref(),
        );
        dc.DrawLine(
            Vector2 {
                X: cx - sz * 0.06,
                Y: cy + sz * 0.18,
            },
            Vector2 {
                X: cx + sz * 0.24,
                Y: cy - sz * 0.16,
            },
            &b,
            sw,
            rss.as_ref(),
        );
    }
    Ok(())
}
