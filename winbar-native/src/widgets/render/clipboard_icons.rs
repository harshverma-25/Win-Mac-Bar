//! Crisp uniform Direct2D vector icons for the Clipboard widget (`1.4 px` rounded stroke grid).
//! Replaces all inconsistent ASCII/Unicode placeholders (`||`, `▸`, `●`, `⊘`, `↗`).

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1Factory1,
};
use windows_numerics::Vector2;

use crate::error::Result;
use crate::render::glass::Rgba;
use crate::ui::controls::make_brush;

/// Crisp two-bar Pause icon centered inside `(cx, cy)` with height `sz`.
pub(super) fn draw_pause_icon(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let b = make_brush(dc, col)?;
    let bar_w = (sz * 0.22).max(2.0);
    let bar_h = sz * 0.86;
    let gap = sz * 0.20;
    let r = bar_w * 0.5;
    unsafe {
        dc.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - gap * 0.5 - bar_w,
                    top: cy - bar_h * 0.5,
                    right: cx - gap * 0.5,
                    bottom: cy + bar_h * 0.5,
                },
                radiusX: r,
                radiusY: r,
            },
            &b,
        );
        dc.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx + gap * 0.5,
                    top: cy - bar_h * 0.5,
                    right: cx + gap * 0.5 + bar_w,
                    bottom: cy + bar_h * 0.5,
                },
                radiusX: r,
                radiusY: r,
            },
            &b,
        );
    }
    Ok(())
}

/// Crisp filled right-pointing Play triangle centered inside `(cx, cy)`.
pub(super) fn draw_play_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let b = make_brush(dc, col)?;
    let Ok(path) = (unsafe { factory.CreatePathGeometry() }) else {
        return Ok(());
    };
    let Ok(sink) = (unsafe { path.Open() }) else {
        return Ok(());
    };
    let dx = sz * 0.38;
    let dy = sz * 0.42;
    unsafe {
        sink.BeginFigure(
            Vector2 {
                X: cx - dx * 0.72,
                Y: cy - dy,
            },
            windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
        );
        sink.AddLine(Vector2 {
            X: cx + dx * 1.1,
            Y: cy,
        });
        sink.AddLine(Vector2 {
            X: cx - dx * 0.72,
            Y: cy + dy,
        });
        sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
        let _ = sink.Close();
        dc.FillGeometry(&path, &b, None);
    }
    Ok(())
}

/// Crisp Trash Can icon (lid + handle + rounded bin + 2 slats) centered at `(cx, cy)`.
pub(super) fn draw_trash_icon(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let b = make_brush(dc, col)?;
    let stroke = (sz * 0.11).clamp(1.1, 1.45);
    let w = sz * 0.72;
    let h = sz * 0.68;
    let top = cy - sz * 0.24;
    let left = cx - w * 0.5;
    unsafe {
        // Lid bar + small top handle.
        dc.DrawLine(
            Vector2 {
                X: left - sz * 0.10,
                Y: top,
            },
            Vector2 {
                X: left + w + sz * 0.10,
                Y: top,
            },
            &b,
            stroke,
            None,
        );
        dc.DrawLine(
            Vector2 {
                X: cx - sz * 0.15,
                Y: top - sz * 0.16,
            },
            Vector2 {
                X: cx + sz * 0.15,
                Y: top - sz * 0.16,
            },
            &b,
            stroke,
            None,
        );
        dc.DrawLine(
            Vector2 {
                X: cx - sz * 0.15,
                Y: top - sz * 0.16,
            },
            Vector2 {
                X: cx - sz * 0.15,
                Y: top,
            },
            &b,
            stroke,
            None,
        );
        dc.DrawLine(
            Vector2 {
                X: cx + sz * 0.15,
                Y: top - sz * 0.16,
            },
            Vector2 {
                X: cx + sz * 0.15,
                Y: top,
            },
            &b,
            stroke,
            None,
        );
        // Rounded bin body.
        dc.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left,
                    top: top + stroke * 0.7,
                    right: left + w,
                    bottom: top + h,
                },
                radiusX: sz * 0.12,
                radiusY: sz * 0.12,
            },
            &b,
            stroke,
            None,
        );
        // Two vertical slats inside.
        let slat_top = top + sz * 0.22;
        let slat_bot = top + h - sz * 0.16;
        for sx in [cx - sz * 0.14, cx + sz * 0.14] {
            dc.DrawLine(
                Vector2 { X: sx, Y: slat_top },
                Vector2 { X: sx, Y: slat_bot },
                &b,
                stroke * 0.9,
                None,
            );
        }
    }
    Ok(())
}

/// Crisp Pushpin icon (`45°` tilted when unpinned, upright + filled when pinned).
pub(super) fn draw_pushpin_icon(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
    pinned: bool,
) -> Result<()> {
    let b = make_brush(dc, col)?;
    let stroke = (sz * 0.11).clamp(1.1, 1.4);
    let mut prev = windows_numerics::Matrix3x2::identity();
    let angle = if pinned { 0.0_f32 } else { 32.0_f32 }.to_radians();
    let cos = angle.cos();
    let sin = angle.sin();
    unsafe {
        dc.GetTransform(&mut prev);
        let m = windows_numerics::Matrix3x2 {
            M11: cos,
            M12: sin,
            M21: -sin,
            M22: cos,
            M31: cx - cos * cx + sin * cy,
            M32: cy - sin * cx - cos * cy,
        };
        dc.SetTransform(&m);

        let head = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: cx - sz * 0.26,
                top: cy - sz * 0.42,
                right: cx + sz * 0.26,
                bottom: cy - sz * 0.04,
            },
            radiusX: sz * 0.09,
            radiusY: sz * 0.09,
        };
        if pinned {
            dc.FillRoundedRectangle(&head, &b);
        } else {
            dc.DrawRoundedRectangle(&head, &b, stroke, None);
        }
        // Collar ledge.
        dc.DrawLine(
            Vector2 {
                X: cx - sz * 0.34,
                Y: cy + sz * 0.02,
            },
            Vector2 {
                X: cx + sz * 0.34,
                Y: cy + sz * 0.02,
            },
            &b,
            stroke * 1.1,
            None,
        );
        // Needle tip.
        dc.DrawLine(
            Vector2 {
                X: cx,
                Y: cy + sz * 0.02,
            },
            Vector2 {
                X: cx,
                Y: cy + sz * 0.46,
            },
            &b,
            stroke,
            None,
        );

        dc.SetTransform(&prev);
    }
    Ok(())
}

/// Mini rounded document icon for `Text` cards.
pub(super) fn draw_doc_icon(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let b = make_brush(dc, col)?;
    let stroke = 1.15;
    let hw = sz * 0.33;
    let hh = sz * 0.42;
    unsafe {
        dc.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - hw,
                    top: cy - hh,
                    right: cx + hw,
                    bottom: cy + hh,
                },
                radiusX: 1.5,
                radiusY: 1.5,
            },
            &b,
            stroke,
            None,
        );
        dc.DrawLine(
            Vector2 {
                X: cx - hw * 0.55,
                Y: cy - hh * 0.25,
            },
            Vector2 {
                X: cx + hw * 0.55,
                Y: cy - hh * 0.25,
            },
            &b,
            1.0,
            None,
        );
        dc.DrawLine(
            Vector2 {
                X: cx - hw * 0.55,
                Y: cy + hh * 0.25,
            },
            Vector2 {
                X: cx + hw * 0.25,
                Y: cy + hh * 0.25,
            },
            &b,
            1.0,
            None,
        );
    }
    Ok(())
}

/// Mini interlocked chain icon for `Link` cards.
pub(super) fn draw_link_icon(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let b = make_brush(dc, col)?;
    let stroke = 1.2;
    unsafe {
        dc.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - sz * 0.46,
                    top: cy - sz * 0.20,
                    right: cx + sz * 0.06,
                    bottom: cy + sz * 0.20,
                },
                radiusX: sz * 0.18,
                radiusY: sz * 0.18,
            },
            &b,
            stroke,
            None,
        );
        dc.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - sz * 0.06,
                    top: cy - sz * 0.20,
                    right: cx + sz * 0.46,
                    bottom: cy + sz * 0.20,
                },
                radiusX: sz * 0.18,
                radiusY: sz * 0.18,
            },
            &b,
            stroke,
            None,
        );
    }
    Ok(())
}

/// Mini photo-frame icon for `Image` cards.
pub(super) fn draw_image_icon(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let b = make_brush(dc, col)?;
    let hw = sz * 0.42;
    let hh = sz * 0.36;
    unsafe {
        dc.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - hw,
                    top: cy - hh,
                    right: cx + hw,
                    bottom: cy + hh,
                },
                radiusX: 1.8,
                radiusY: 1.8,
            },
            &b,
            1.15,
            None,
        );
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx - hw * 0.42,
                    Y: cy - hh * 0.32,
                },
                radiusX: 1.1,
                radiusY: 1.1,
            },
            &b,
        );
        dc.DrawLine(
            Vector2 {
                X: cx - hw * 0.65,
                Y: cy + hh * 0.65,
            },
            Vector2 {
                X: cx - hw * 0.10,
                Y: cy + hh * 0.05,
            },
            &b,
            1.1,
            None,
        );
        dc.DrawLine(
            Vector2 {
                X: cx - hw * 0.10,
                Y: cy + hh * 0.05,
            },
            Vector2 {
                X: cx + hw * 0.25,
                Y: cy + hh * 0.45,
            },
            &b,
            1.1,
            None,
        );
        dc.DrawLine(
            Vector2 {
                X: cx + hw * 0.25,
                Y: cy + hh * 0.45,
            },
            Vector2 {
                X: cx + hw * 0.62,
                Y: cy + hh * 0.15,
            },
            &b,
            1.1,
            None,
        );
    }
    Ok(())
}

/// Live colored swatch dot for `Color` cards.
pub(super) fn draw_color_dot_icon(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    sz: f32,
    swatch: Rgba,
    ring: Rgba,
) -> Result<()> {
    let sb = make_brush(dc, swatch)?;
    let rb = make_brush(dc, ring)?;
    let r = sz * 0.36;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: r,
                radiusY: r,
            },
            &sb,
        );
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: r,
                radiusY: r,
            },
            &rb,
            1.0,
            None,
        );
    }
    Ok(())
}

/// Crisp Apple-style rounded-cap vector Clipboard icon for the WinBar top menu bar.
/// Sleek rounded board + centered metallic pill clip + subtle staggered document lines.
#[allow(clippy::too_many_arguments)]
pub fn draw_clipboard_bar_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
    accent: Rgba,
    has_pins: bool,
    hovered: bool,
) -> Result<()> {
    let rss = super::timer_icons::make_round_stroke(factory);
    let ss = rss.as_ref();
    let sw = (sz * 0.088).clamp(1.25, 1.55);
    let board_w = sz * 0.66;
    let board_h = sz * 0.72;
    let bx = cx - board_w * 0.5;
    let by = cy - board_h * 0.42;

    if hovered {
        let wash = make_brush(dc, Rgba::new(col.r, col.g, col.b, 26))?;
        unsafe {
            dc.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: bx,
                        top: by,
                        right: bx + board_w,
                        bottom: by + board_h,
                    },
                    radiusX: 2.6,
                    radiusY: 2.6,
                },
                &wash,
            );
        }
    }

    let b = make_brush(dc, col)?;
    let clip_w = board_w * 0.46;
    let clip_h = sz * 0.18;
    let clip_x = cx - clip_w * 0.5;
    let clip_y = by - clip_h * 0.48;

    unsafe {
        // Outer rounded clipboard body.
        dc.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: bx,
                    top: by,
                    right: bx + board_w,
                    bottom: by + board_h,
                },
                radiusX: 2.6,
                radiusY: 2.6,
            },
            &b,
            sw,
            ss,
        );
        // Solid tiny inner backing behind clip so top border reads cleanly without overlap clutter.
        let clip_bg = make_brush(dc, if hovered { accent } else { col })?;
        dc.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: clip_x,
                    top: clip_y,
                    right: clip_x + clip_w,
                    bottom: clip_y + clip_h,
                },
                radiusX: clip_h * 0.45,
                radiusY: clip_h * 0.45,
            },
            &clip_bg,
        );
        // Two staggered crisp rounded document lines inside the board.
        let lx0 = bx + board_w * 0.24;
        let line1_y = by + board_h * 0.46;
        let line2_y = by + board_h * 0.68;
        dc.DrawLine(
            Vector2 { X: lx0, Y: line1_y },
            Vector2 {
                X: bx + board_w * 0.76,
                Y: line1_y,
            },
            &b,
            sw * 0.85,
            ss,
        );
        dc.DrawLine(
            Vector2 { X: lx0, Y: line2_y },
            Vector2 {
                X: bx + board_w * 0.58,
                Y: line2_y,
            },
            &b,
            sw * 0.85,
            ss,
        );
        // Quiet accent pin indicator dot on bottom-right corner when pins exist.
        if has_pins {
            let dot_b = make_brush(dc, accent)?;
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: bx + board_w + 0.5,
                        Y: by + board_h - 0.5,
                    },
                    radiusX: 2.2,
                    radiusY: 2.2,
                },
                &dot_b,
            );
        }
    }
    Ok(())
}

/// Crisp upward tray drop arrow icon for the File Hold Shelf drop zone.
pub fn draw_upload_drop_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let rss = super::timer_icons::make_round_stroke(factory);
    let ss = rss.as_ref();
    let b = make_brush(dc, col)?;
    let sw = (sz * 0.085).clamp(1.3, 1.8);
    let r = sz * 0.34;
    unsafe {
        // Tray floor + sides.
        dc.DrawLine(
            Vector2 {
                X: cx - r,
                Y: cy + r * 0.35,
            },
            Vector2 {
                X: cx - r,
                Y: cy + r * 0.82,
            },
            &b,
            sw,
            ss,
        );
        dc.DrawLine(
            Vector2 {
                X: cx - r,
                Y: cy + r * 0.82,
            },
            Vector2 {
                X: cx + r,
                Y: cy + r * 0.82,
            },
            &b,
            sw,
            ss,
        );
        dc.DrawLine(
            Vector2 {
                X: cx + r,
                Y: cy + r * 0.82,
            },
            Vector2 {
                X: cx + r,
                Y: cy + r * 0.35,
            },
            &b,
            sw,
            ss,
        );
        // Down arrow into tray (signals drop target clearly!).
        dc.DrawLine(
            Vector2 {
                X: cx,
                Y: cy - r * 0.90,
            },
            Vector2 {
                X: cx,
                Y: cy + r * 0.25,
            },
            &b,
            sw,
            ss,
        );
        dc.DrawLine(
            Vector2 {
                X: cx - r * 0.44,
                Y: cy - r * 0.14,
            },
            Vector2 {
                X: cx,
                Y: cy + r * 0.28,
            },
            &b,
            sw,
            ss,
        );
        dc.DrawLine(
            Vector2 {
                X: cx + r * 0.44,
                Y: cy - r * 0.14,
            },
            Vector2 {
                X: cx,
                Y: cy + r * 0.28,
            },
            &b,
            sw,
            ss,
        );
    }
    Ok(())
}

/// Crisp colored badge icon for each File Hold Shelf file type.
pub fn draw_shelf_file_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    sz: f32,
    kind: crate::widgets::shelf::ShelfFileKind,
) -> Result<()> {
    use crate::widgets::shelf::ShelfFileKind;
    let tint = match kind {
        ShelfFileKind::Pdf => Rgba::new(0xF8, 0x71, 0x71, 255),
        ShelfFileKind::Image => Rgba::new(0xA7, 0x8B, 0xFA, 255),
        ShelfFileKind::Document => Rgba::new(0x60, 0xA5, 0xFA, 255),
        ShelfFileKind::Video => Rgba::new(0xFB, 0x92, 0x3C, 255),
        ShelfFileKind::Audio => Rgba::new(0x34, 0xD3, 0x99, 255),
        ShelfFileKind::Archive => Rgba::new(0xFB, 0xBF, 0x24, 255),
        ShelfFileKind::Folder => Rgba::new(0x38, 0xBD, 0xF8, 255),
        ShelfFileKind::Other => Rgba::new(0xCB, 0xD5, 0xE1, 255),
    };
    let bg = make_brush(dc, Rgba::new(tint.r, tint.g, tint.b, 42))?;
    let bd = make_brush(dc, Rgba::new(tint.r, tint.g, tint.b, 105))?;
    let rr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: cx - sz * 0.5,
            top: cy - sz * 0.5,
            right: cx + sz * 0.5,
            bottom: cy + sz * 0.5,
        },
        radiusX: 7.0,
        radiusY: 7.0,
    };
    unsafe {
        dc.FillRoundedRectangle(&rr, &bg);
        dc.DrawRoundedRectangle(&rr, &bd, 0.85, None);
    }
    let rss = super::timer_icons::make_round_stroke(factory);
    let ss = rss.as_ref();
    let b = make_brush(dc, tint)?;
    if kind == ShelfFileKind::Folder {
        let w = sz * 0.50;
        let h = sz * 0.36;
        unsafe {
            dc.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cx - w * 0.5,
                        top: cy - h * 0.4,
                        right: cx + w * 0.5,
                        bottom: cy + h * 0.6,
                    },
                    radiusX: 1.8,
                    radiusY: 1.8,
                },
                &b,
                1.25,
                ss,
            );
            dc.DrawLine(
                Vector2 {
                    X: cx - w * 0.5,
                    Y: cy - h * 0.4,
                },
                Vector2 {
                    X: cx - w * 0.10,
                    Y: cy - h * 0.62,
                },
                &b,
                1.25,
                ss,
            );
        }
    } else if kind == ShelfFileKind::Image {
        draw_image_icon(dc, cx, cy, sz * 0.52, tint)?;
    } else {
        draw_doc_icon(dc, cx, cy, sz * 0.50, tint)?;
    }
    Ok(())
}

/// Crisp mini Copy icon (two overlapping rounded sheets).
pub fn draw_copy_mini_icon(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    sz: f32,
    col: Rgba,
) -> Result<()> {
    let b = make_brush(dc, col)?;
    let s = sz * 0.54;
    unsafe {
        dc.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - s * 0.72,
                    top: cy - s * 0.72,
                    right: cx + s * 0.32,
                    bottom: cy + s * 0.32,
                },
                radiusX: 1.4,
                radiusY: 1.4,
            },
            &b,
            1.15,
            None,
        );
        dc.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - s * 0.28,
                    top: cy - s * 0.28,
                    right: cx + s * 0.76,
                    bottom: cy + s * 0.76,
                },
                radiusX: 1.4,
                radiusY: 1.4,
            },
            &b,
            1.15,
            None,
        );
    }
    Ok(())
}
