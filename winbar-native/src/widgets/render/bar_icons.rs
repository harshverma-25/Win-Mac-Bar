//! State-aware micro-animated Direct2D vector icons for the WinBar top bar:
//! - **01 · Focus Capture** (`screenshot`): Idle viewfinder / Capturing scanline / Saved emerald checkmark.
//! - **03 · Focus Orbit** (`timer` break glyph): Minimalist emerald coffee cup inside the Break orbit ring.
//! - **04 · Quick Memo** (`notes`): Idle folded page / Has-notes warm gold card / Editing blinking caret.

use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, ID2D1DeviceContext, ID2D1Factory1};
use windows_numerics::Vector2;

use crate::error::Result;
use crate::render::glass::Rgba;
use crate::ui::Rect;
use crate::ui::controls::{fill_rr, make_brush, stroke_rr};
use crate::widgets::render::timer_icons::make_round_stroke;

/// Draws **01 · Focus Capture** bar icon with smooth Idle -> Capturing -> Saved transitions.
///
/// - `capturing`: shows soft blue circular halo, contracted blue brackets, and sweeping scanline.
/// - `saved_t`: `0.0..1.0` plays the dark-teal circular badge + self-drawing mint checkmark (1.0 = idle).
#[allow(clippy::too_many_arguments)]
pub fn draw_focus_capture_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    fg: Rgba,
    hov_k: f32,
    capturing: bool,
    scan_phase: f32,
    saved_t: f32,
) -> Result<()> {
    let round_ss = make_round_stroke(factory);
    let ss = round_ss.as_ref();

    // ── Saved State: dark teal circular badge + self-drawing mint checkmark ──
    if saved_t < 1.0 {
        let fade_out = if saved_t > 0.78 {
            ((1.0 - saved_t) / 0.22).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let pop_in = (saved_t / 0.16).clamp(0.0, 1.0);
        // Slight overshoot pop on entry, smooth settle on exit.
        let badge_scale = if saved_t < 0.18 {
            let u = pop_in;
            0.62 + 0.46 * (u * std::f32::consts::FRAC_PI_2).sin()
        } else if saved_t < 0.30 {
            let u = (saved_t - 0.18) / 0.12;
            1.08 - 0.08 * u
        } else {
            0.88 + 0.12 * fade_out
        };
        let r = sz * 0.50 * badge_scale;
        let badge_fill = make_brush(
            dc,
            Rgba::new(0x10, 0x33, 0x2E, (242.0 * fade_out).round() as u8),
        )?;
        let badge_rim = make_brush(
            dc,
            Rgba::new(0x34, 0xD3, 0x99, (115.0 * fade_out).round() as u8),
        )?;
        unsafe {
            let el = D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: r,
                radiusY: r,
            };
            dc.FillEllipse(&el, &badge_fill);
            dc.DrawEllipse(&el, &badge_rim, 1.0, ss);
        }

        // Self-drawing checkmark path (0.06..0.32 draws the two strokes).
        let draw_p = ((saved_t - 0.05) / 0.24).clamp(0.0, 1.0);
        if draw_p > 0.01 {
            let p0 = Vector2 {
                X: cx - sz * 0.22 * badge_scale,
                Y: cy + sz * 0.01 * badge_scale,
            };
            let p1 = Vector2 {
                X: cx - sz * 0.06 * badge_scale,
                Y: cy + sz * 0.17 * badge_scale,
            };
            let p2 = Vector2 {
                X: cx + sz * 0.24 * badge_scale,
                Y: cy - sz * 0.16 * badge_scale,
            };
            let check_b = make_brush(
                dc,
                Rgba::new(0x34, 0xD3, 0x99, (255.0 * fade_out).round() as u8),
            )?;
            let sw = (sz * 0.125).clamp(1.7, 2.2);
            let seg1 = (draw_p / 0.42).clamp(0.0, 1.0);
            let seg2 = ((draw_p - 0.42) / 0.58).clamp(0.0, 1.0);
            unsafe {
                let mid = Vector2 {
                    X: p0.X + (p1.X - p0.X) * seg1,
                    Y: p0.Y + (p1.Y - p0.Y) * seg1,
                };
                dc.DrawLine(p0, mid, &check_b, sw, ss);
                if seg2 > 0.01 {
                    let end = Vector2 {
                        X: p1.X + (p2.X - p1.X) * seg2,
                        Y: p1.Y + (p2.Y - p1.Y) * seg2,
                    };
                    dc.DrawLine(p1, end, &check_b, sw, ss);
                }
            }
        }
        return Ok(());
    }

    // ── Idle / Capturing Viewfinder ──
    let accent_blue = Rgba::new(0x60, 0xA5, 0xFA, 255);
    let col = if capturing { accent_blue } else { fg };
    let sw = (sz * 0.105).clamp(1.4, 1.8);

    // Capturing halo & subtle tint behind brackets.
    if capturing {
        let halo_r = sz * 0.62;
        let pulse = 0.85 + 0.15 * scan_phase.sin().abs();
        let halo_b = make_brush(
            dc,
            Rgba::new(0x38, 0xBD, 0xF8, (36.0 * pulse).round() as u8),
        )?;
        let rim_b = make_brush(
            dc,
            Rgba::new(0x60, 0xA5, 0xFA, (68.0 * pulse).round() as u8),
        )?;
        unsafe {
            let el = D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: halo_r,
                radiusY: halo_r,
            };
            dc.FillEllipse(&el, &halo_b);
            dc.DrawEllipse(&el, &rim_b, 0.85, ss);
        }
    }

    // Corner viewfinder brackets contract gently on hover or capturing.
    let shrink = if capturing {
        0.07 + 0.02 * scan_phase.sin().abs()
    } else {
        hov_k * 0.035
    };
    let half = sz * (0.42 - shrink);
    let leg = sz * 0.22;
    let br_b = make_brush(dc, col)?;
    let corners: [(f32, f32, f32, f32); 4] = [
        (-1.0, -1.0, 1.0, 1.0),
        (1.0, -1.0, -1.0, 1.0),
        (-1.0, 1.0, 1.0, -1.0),
        (1.0, 1.0, -1.0, -1.0),
    ];
    unsafe {
        for (sx, sy, dx, dy) in corners {
            let vx = cx + sx * half;
            let vy = cy + sy * half;
            let cr = (sz * 0.09).clamp(1.1, 1.7);
            // Horizontal leg
            dc.DrawLine(
                Vector2 {
                    X: vx + dx * cr * 0.35,
                    Y: vy,
                },
                Vector2 {
                    X: vx + dx * leg,
                    Y: vy,
                },
                &br_b,
                sw,
                ss,
            );
            // Vertical leg
            dc.DrawLine(
                Vector2 {
                    X: vx,
                    Y: vy + dy * cr * 0.35,
                },
                Vector2 {
                    X: vx,
                    Y: vy + dy * leg,
                },
                &br_b,
                sw,
                ss,
            );
        }

        // Centered circular lens ring.
        let lens_r = sz * (if capturing { 0.145 } else { 0.155 });
        let lens_cy = if capturing { cy - sz * 0.02 } else { cy };
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: lens_cy },
                radiusX: lens_r,
                radiusY: lens_r,
            },
            &br_b,
            sw * 0.96,
            ss,
        );

        // Sweeping horizontal scan line during Capturing state.
        if capturing {
            let scan_t = 0.5 + 0.5 * scan_phase.sin();
            let scan_y = cy - half * 0.65 + scan_t * (half * 1.40);
            let scan_half_w = half * 0.72;
            let glow_b = make_brush(dc, Rgba::new(0x60, 0xA5, 0xFA, 95))?;
            dc.DrawLine(
                Vector2 {
                    X: cx - scan_half_w,
                    Y: scan_y,
                },
                Vector2 {
                    X: cx + scan_half_w,
                    Y: scan_y,
                },
                &glow_b,
                sw * 2.1,
                ss,
            );
            dc.DrawLine(
                Vector2 {
                    X: cx - scan_half_w,
                    Y: scan_y,
                },
                Vector2 {
                    X: cx + scan_half_w,
                    Y: scan_y,
                },
                &br_b,
                sw * 0.95,
                ss,
            );
        }
    }
    Ok(())
}

/// Draws a minimalist rounded coffee/tea cup inside the **03 · Focus Orbit** Break ring.
pub fn draw_coffee_cup_mini(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let round_ss = make_round_stroke(factory);
    let ss = round_ss.as_ref();
    let b = make_brush(dc, col)?;
    let sw = (sz * 0.14).clamp(1.0, 1.3);

    // Cup body (slightly left of center to balance handle on the right).
    let cw = sz * 0.62;
    let ch = sz * 0.50;
    let cup = Rect::new(cx - cw * 0.56, cy - ch * 0.45, cw, ch);
    stroke_rr(dc, cup, ch * 0.22, &b, sw);

    // Handle loop on the right side of the cup.
    let hx = cup.right() + sz * 0.02;
    let hy = cup.y + cup.h * 0.50;
    let hw = sz * 0.20;
    let hh = cup.h * 0.56;
    let handle = Rect::new(hx - hw * 0.35, hy - hh * 0.5, hw, hh);
    stroke_rr(dc, handle, hh * 0.35, &b, sw * 0.92);
    let _ = ss;
    Ok(())
}

/// Draws **04 · Quick Memo** bar icon with crisp Idle / Has-notes / Editing states.
///
/// - Idle (`!has_notes && !editing`): white folded-corner document page with 2 lines.
/// - Has notes (`has_notes && !editing`): warm amber/gold rounded doc with 3 graduated lines.
/// - Editing (`editing`): warm gold rounded doc with lines + pulsing vertical caret cursor.
#[allow(clippy::too_many_arguments)]
pub fn draw_quick_memo_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    fg: Rgba,
    hov_k: f32,
    has_notes: bool,
    editing: bool,
    cursor_phase: f32,
) -> Result<()> {
    let round_ss = make_round_stroke(factory);
    let ss = round_ss.as_ref();
    let sw = (sz * 0.095).clamp(1.25, 1.55);

    if !has_notes && !editing {
        // ── Idle: Crisp white folded-corner page + 2 lines ──
        let w = sz * 0.72;
        let h = sz * 0.88;
        let x0 = cx - w * 0.5;
        let y0 = cy - h * 0.5 - hov_k * 0.6;
        let x1 = x0 + w;
        let y1 = y0 + h;
        let fold = w * 0.34;
        let b = make_brush(dc, fg)?;

        if let Ok(path) = unsafe { factory.CreatePathGeometry() }
            && let Ok(sink) = unsafe { path.Open() }
        {
            unsafe {
                sink.BeginFigure(
                    Vector2 { X: x0, Y: y0 },
                    windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_HOLLOW,
                );
                sink.AddLine(Vector2 {
                    X: x1 - fold,
                    Y: y0,
                });
                sink.AddLine(Vector2 {
                    X: x1,
                    Y: y0 + fold,
                });
                sink.AddLine(Vector2 { X: x1, Y: y1 });
                sink.AddLine(Vector2 { X: x0, Y: y1 });
                sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
                let _ = sink.Close();
                dc.DrawGeometry(&path, &b, sw, ss);
                // Dog-ear crease.
                dc.DrawLine(
                    Vector2 {
                        X: x1 - fold,
                        Y: y0,
                    },
                    Vector2 {
                        X: x1 - fold,
                        Y: y0 + fold,
                    },
                    &b,
                    sw * 0.9,
                    ss,
                );
                dc.DrawLine(
                    Vector2 {
                        X: x1 - fold,
                        Y: y0 + fold,
                    },
                    Vector2 {
                        X: x1,
                        Y: y0 + fold,
                    },
                    &b,
                    sw * 0.9,
                    ss,
                );
            }
        }
        // 2 neat horizontal text lines.
        let lx0 = x0 + w * 0.24;
        let l1y = y0 + h * 0.53;
        let l2y = y0 + h * 0.72;
        unsafe {
            dc.DrawLine(
                Vector2 { X: lx0, Y: l1y },
                Vector2 {
                    X: x0 + w * 0.72,
                    Y: l1y,
                },
                &b,
                sw * 0.92,
                ss,
            );
            dc.DrawLine(
                Vector2 { X: lx0, Y: l2y },
                Vector2 {
                    X: x0 + w * 0.56,
                    Y: l2y,
                },
                &b,
                sw * 0.92,
                ss,
            );
        }
        return Ok(());
    }

    // ── Has notes / Editing: Warm gold rounded-rect document ──
    let gold = Rgba::new(0xE6, 0xC1, 0x70, 255);
    let gold_dim = Rgba::new(0xE6, 0xC1, 0x70, 145);
    let gold_fill = Rgba::new(0xE6, 0xC1, 0x70, if editing { 26 } else { 18 });
    let w = sz * 0.80;
    let h = sz * 0.88;
    let y_off = if editing { 0.0 } else { -hov_k * 0.6 };
    let doc = Rect::new(cx - w * 0.5, cy - h * 0.5 + y_off, w, h);

    let fill_b = make_brush(dc, gold_fill)?;
    let border_b = make_brush(dc, gold_dim)?;
    let line_b = make_brush(dc, gold)?;
    fill_rr(dc, doc, sz * 0.16, &fill_b);
    stroke_rr(dc, doc, sz * 0.16, &border_b, sw * 0.92);

    let lx0 = doc.x + doc.w * 0.22;
    let lx1_full = doc.x + doc.w * 0.78;
    let lx1_mid = doc.x + doc.w * 0.66;
    let lx1_short = doc.x + doc.w * 0.50;
    let y1 = doc.y + doc.h * 0.30;
    let y2 = doc.y + doc.h * 0.50;
    let y3 = doc.y + doc.h * 0.70;

    unsafe {
        if editing {
            // Top two crisp gold lines + smoothly pulsing vertical caret cursor at bottom-left.
            dc.DrawLine(
                Vector2 { X: lx0, Y: y1 },
                Vector2 { X: lx1_full, Y: y1 },
                &line_b,
                sw * 0.92,
                ss,
            );
            dc.DrawLine(
                Vector2 { X: lx0, Y: y2 },
                Vector2 { X: lx1_mid, Y: y2 },
                &line_b,
                sw * 0.92,
                ss,
            );
            let blink = 0.25 + 0.75 * (0.5 + 0.5 * cursor_phase.cos());
            let caret_b = make_brush(
                dc,
                Rgba::new(gold.r, gold.g, gold.b, (blink * 255.0).round() as u8),
            )?;
            dc.DrawLine(
                Vector2 {
                    X: lx0,
                    Y: y3 - sz * 0.11,
                },
                Vector2 {
                    X: lx0,
                    Y: y3 + sz * 0.08,
                },
                &caret_b,
                sw * 1.05,
                ss,
            );
        } else {
            // Has notes: 3 graduated warm gold lines.
            dc.DrawLine(
                Vector2 { X: lx0, Y: y1 },
                Vector2 { X: lx1_full, Y: y1 },
                &line_b,
                sw * 0.92,
                ss,
            );
            dc.DrawLine(
                Vector2 { X: lx0, Y: y2 },
                Vector2 { X: lx1_full, Y: y2 },
                &line_b,
                sw * 0.92,
                ss,
            );
            dc.DrawLine(
                Vector2 { X: lx0, Y: y3 },
                Vector2 {
                    X: lx1_short,
                    Y: y3,
                },
                &line_b,
                sw * 0.92,
                ss,
            );
        }
    }
    Ok(())
}

/// Draws the crisp **2×2 `⊞ Tools` grid icon** with live micro-state tints on each square:
/// - Top-left: Screenshot (pulses sky-blue while capturing, mint-emerald briefly when saved).
/// - Top-right: Clipboard (subtle accent pulse on `Ctrl+C` copy catch).
/// - Bottom-left: Quick Memo (warm gold `#E6C170` when notes contain saved content).
/// - Bottom-right: Timer / Tools (foreground white).
#[allow(clippy::too_many_arguments)]
pub fn draw_tools_grid_icon(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    sz: f32,
    fg: Rgba,
    accent: Rgba,
    screenshot_capturing: bool,
    screenshot_saved: bool,
    clipboard_pop: f32,
    notes_has_content: bool,
) -> Result<()> {
    let gap = (sz * 0.14).clamp(1.4, 2.2);
    let cell = (sz * 0.40).clamp(4.4, 5.8);
    let r = (cell * 0.28).clamp(1.0, 1.7);
    let sw = (sz * 0.095).clamp(1.15, 1.4);

    let x0 = cx - gap * 0.5 - cell;
    let x1 = cx + gap * 0.5;
    let y0 = cy - gap * 0.5 - cell;
    let y1 = cy + gap * 0.5;

    let tl_col = if screenshot_saved {
        Rgba::new(0x34, 0xD3, 0x99, 255)
    } else if screenshot_capturing {
        Rgba::new(0x60, 0xA5, 0xFA, 255)
    } else {
        fg
    };
    let tr_col = if clipboard_pop > 0.08 { accent } else { fg };
    let bl_col = if notes_has_content {
        Rgba::new(0xE6, 0xC1, 0x70, 255)
    } else {
        fg
    };
    let br_col = fg;

    let rects = [
        (
            Rect::new(x0, y0, cell, cell),
            tl_col,
            screenshot_saved || screenshot_capturing,
        ),
        (Rect::new(x1, y0, cell, cell), tr_col, clipboard_pop > 0.12),
        (Rect::new(x0, y1, cell, cell), bl_col, false),
        (Rect::new(x1, y1, cell, cell), br_col, false),
    ];
    for (rc, col, filled) in rects {
        if filled {
            let fb = make_brush(dc, Rgba::new(col.r, col.g, col.b, 95))?;
            fill_rr(dc, rc, r, &fb);
        }
        let sb = make_brush(dc, col)?;
        stroke_rr(dc, rc, r, &sb, sw);
    }
    Ok(())
}
