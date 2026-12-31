//! Reusable Direct2D-painted UI controls driven exclusively by `SemanticTokens`.

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1Brush, ID2D1DeviceContext, ID2D1SolidColorBrush,
};
use windows::core::Interface;
use windows_numerics::Vector2;

use crate::error::{Result, WinBarError};
use crate::render::glass::Rgba;
use crate::render::text::{TextRenderer, TextStyle};
use crate::theme::tokens::SemanticTokens;
use crate::theme::{DEFAULT_FONT_FAMILY, FONT_BODY, FONT_CAPTION, RADIUS_CARD, RADIUS_CONTROL};
use crate::ui::{ControlState, Rect};

/// Status banner variants for loading, empty, unavailable, and error states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Loading,
    Empty,
    Unavailable,
    Error,
}

/// Helper returning a cached Direct2D solid color brush from `Rgba`.
pub fn make_brush(dc: &ID2D1DeviceContext, c: Rgba) -> Result<ID2D1SolidColorBrush> {
    crate::render::cache::get_or_create_brush(dc, c)
}

pub fn as_brush(b: &ID2D1SolidColorBrush) -> Result<ID2D1Brush> {
    b.cast().map_err(|err| WinBarError::ComInit {
        hresult: err.code().0,
        context: "SolidBrush -> Brush",
    })
}

pub fn fill_rr(dc: &ID2D1DeviceContext, rect: Rect, radius: f32, brush: &ID2D1SolidColorBrush) {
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
        dc.FillRoundedRectangle(&rr, brush);
    }
}

pub fn stroke_rr(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    radius: f32,
    brush: &ID2D1SolidColorBrush,
    stroke_w: f32,
) {
    let rr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: rect.x + stroke_w * 0.5,
            top: rect.y + stroke_w * 0.5,
            right: rect.right() - stroke_w * 0.5,
            bottom: rect.bottom() - stroke_w * 0.5,
        },
        radiusX: radius,
        radiusY: radius,
    };
    unsafe {
        dc.DrawRoundedRectangle(&rr, brush, stroke_w, None);
    }
}

/// Draws a unified keyboard focus ring around `rect`.
pub fn draw_focus_ring(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    radius: f32,
    tok: &SemanticTokens,
) -> Result<()> {
    let ring = make_brush(dc, tok.focus_ring)?;
    stroke_rr(
        dc,
        Rect::new(rect.x - 2.0, rect.y - 2.0, rect.w + 4.0, rect.h + 4.0),
        radius + 2.0,
        &ring,
        1.8,
    );
    Ok(())
}

/// Draws a surface card container (`GlassCard`).
pub fn draw_card(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    elevated: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let bg = make_brush(
        dc,
        if elevated {
            tok.surface_card_elevated
        } else {
            tok.surface_card
        },
    )?;
    let border = make_brush(
        dc,
        if elevated {
            tok.border_strong
        } else {
            tok.border_subtle
        },
    )?;
    fill_rr(dc, rect, RADIUS_CARD, &bg);
    stroke_rr(dc, rect, RADIUS_CARD, &border, 1.0);
    Ok(())
}

/// Draws a rounded button or pill respecting hover, pressed, selected, disabled, and focus ring.
pub fn draw_button(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    rect: Rect,
    label: &str,
    state: ControlState,
    focused: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let (bg_c, fg_c, bold) = match state {
        ControlState::Selected => (tok.accent, tok.accent_fg, true),
        ControlState::Pressed => (tok.control_pressed, tok.fg, false),
        ControlState::Hovered => (tok.control_hover, tok.fg, false),
        ControlState::Disabled => (tok.control_bg, tok.fg_disabled, false),
        ControlState::Normal => (tok.control_bg, tok.fg, false),
    };
    let bg = make_brush(dc, bg_c)?;
    let fg = as_brush(&make_brush(dc, fg_c)?)?;
    fill_rr(dc, rect, RADIUS_CONTROL, &bg);
    text.draw_text(
        dc,
        label,
        D2D_RECT_F {
            left: rect.x + 8.0,
            top: rect.y,
            right: rect.right() - 8.0,
            bottom: rect.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: bold,
            centered: true,
        },
    )?;
    if focused {
        draw_focus_ring(dc, rect, RADIUS_CONTROL, tok)?;
    }
    Ok(())
}

/// Draws a pill toggle switch (`ToggleSwitch`).
pub fn draw_toggle(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    on: bool,
    focused: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let track_h = 20.0_f32.min(rect.h);
    let track_w = 38.0_f32.min(rect.w);
    let tr = Rect::new(
        rect.x + (rect.w - track_w) * 0.5,
        rect.y + (rect.h - track_h) * 0.5,
        track_w,
        track_h,
    );
    let bg = make_brush(dc, if on { tok.accent } else { tok.control_hover })?;
    fill_rr(dc, tr, track_h * 0.5, &bg);
    let knob_r = (track_h * 0.5) - 3.0;
    let cx = if on {
        tr.right() - knob_r - 3.0
    } else {
        tr.x + knob_r + 3.0
    };
    let knob = make_brush(dc, Rgba::new(255, 255, 255, 255))?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: cx,
                    Y: tr.y + track_h * 0.5,
                },
                radiusX: knob_r,
                radiusY: knob_r,
            },
            &knob,
        );
    }
    if focused {
        draw_focus_ring(dc, tr, track_h * 0.5, tok)?;
    }
    Ok(())
}

/// Draws a checkbox (`Checkbox`) with crisp check glyph.
pub fn draw_checkbox(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    checked: bool,
    focused: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let sz = 18.0_f32.min(rect.w).min(rect.h);
    let bx = Rect::new(rect.x, rect.y + (rect.h - sz) * 0.5, sz, sz);
    if checked {
        let fill = make_brush(dc, tok.accent)?;
        fill_rr(dc, bx, 4.0, &fill);
        let ck = make_brush(dc, tok.accent_fg)?;
        unsafe {
            dc.DrawLine(
                Vector2 {
                    X: bx.x + 4.5,
                    Y: bx.y + 9.2,
                },
                Vector2 {
                    X: bx.x + 7.6,
                    Y: bx.y + 12.6,
                },
                &ck,
                1.8,
                None,
            );
            dc.DrawLine(
                Vector2 {
                    X: bx.x + 7.6,
                    Y: bx.y + 12.6,
                },
                Vector2 {
                    X: bx.x + 13.5,
                    Y: bx.y + 5.5,
                },
                &ck,
                1.8,
                None,
            );
        }
    } else {
        let bg = make_brush(dc, tok.control_bg)?;
        let bd = make_brush(dc, tok.border_strong)?;
        fill_rr(dc, bx, 4.0, &bg);
        stroke_rr(dc, bx, 4.0, &bd, 1.2);
    }
    if focused {
        draw_focus_ring(dc, bx, 4.0, tok)?;
    }
    Ok(())
}

/// Draws a flat-pill capsule slider matching WinBar Control Center styling (`0.0..=1.0`).
pub fn draw_slider(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    value: f32,
    focused: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let clamped = value.clamp(0.0, 1.0);
    let radius = rect.h * 0.5;
    let track = make_brush(dc, tok.control_hover)?;
    fill_rr(dc, rect, radius, &track);
    let fill_w = (rect.w * clamped).max(rect.h.min(rect.w));
    if clamped > 0.001 {
        let fill = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(245, 246, 250, 235)
            } else {
                tok.accent
            },
        )?;
        fill_rr(dc, Rect::new(rect.x, rect.y, fill_w, rect.h), radius, &fill);
    }
    if focused {
        draw_focus_ring(dc, rect, radius, tok)?;
    }
    Ok(())
}

/// Draws a circular color swatch (`ColorSwatch`).
pub fn draw_swatch(
    dc: &ID2D1DeviceContext,
    cx: f32,
    cy: f32,
    radius: f32,
    color: Rgba,
    selected: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let fill = make_brush(dc, color)?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: radius,
                radiusY: radius,
            },
            &fill,
        );
    }
    if selected {
        let ring = make_brush(dc, tok.fg)?;
        unsafe {
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: radius + 3.0,
                    radiusY: radius + 3.0,
                },
                &ring,
                1.6,
                None,
            );
        }
    }
    Ok(())
}

/// Draws a semantic status banner (`Loading`, `Empty`, `Unavailable`, `Error`).
pub fn draw_status_banner(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    rect: Rect,
    kind: StatusKind,
    message: &str,
    tok: &SemanticTokens,
) -> Result<()> {
    let dot_color = match kind {
        StatusKind::Loading => tok.accent,
        StatusKind::Empty => tok.fg_muted,
        StatusKind::Unavailable => tok.status_warn,
        StatusKind::Error => tok.status_err,
    };
    let bg = make_brush(dc, tok.surface_card)?;
    fill_rr(dc, rect, RADIUS_CONTROL, &bg);
    let dot = make_brush(dc, dot_color)?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: rect.x + 14.0,
                    Y: rect.y + rect.h * 0.5,
                },
                radiusX: 4.0,
                radiusY: 4.0,
            },
            &dot,
        );
    }
    let fg = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    text.draw_text(
        dc,
        message,
        D2D_RECT_F {
            left: rect.x + 26.0,
            top: rect.y,
            right: rect.right() - 10.0,
            bottom: rect.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )
}

/// Draws a unified dropdown / combo box control with a crisp vector chevron.
pub fn draw_combo(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    rect: Rect,
    value: &str,
    hovered: bool,
    focused: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let bg = make_brush(
        dc,
        if hovered {
            tok.control_hover
        } else {
            tok.control_bg
        },
    )?;
    let bd = make_brush(dc, tok.border_subtle)?;
    fill_rr(dc, rect, RADIUS_CONTROL, &bg);
    stroke_rr(dc, rect, RADIUS_CONTROL, &bd, 1.0);
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    text.draw_text(
        dc,
        value,
        D2D_RECT_F {
            left: rect.x + 10.0,
            top: rect.y,
            right: rect.right() - 26.0,
            bottom: rect.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: false,
            centered: false,
        },
    )?;
    let cx = rect.right() - 14.0;
    let cy = rect.y + rect.h * 0.5;
    let ch = make_brush(dc, tok.fg_muted)?;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: cx - 3.5,
                Y: cy - 1.5,
            },
            Vector2 { X: cx, Y: cy + 2.0 },
            &ch,
            1.4,
            None,
        );
        dc.DrawLine(
            Vector2 { X: cx, Y: cy + 2.0 },
            Vector2 {
                X: cx + 3.5,
                Y: cy - 1.5,
            },
            &ch,
            1.4,
            None,
        );
    }
    if focused {
        draw_focus_ring(dc, rect, RADIUS_CONTROL, tok)?;
    }
    Ok(())
}

/// Draws a slim pill vertical scrollbar thumb inside `track` for `(scroll_y, max_scroll, view_h)`.
pub fn draw_scrollbar(
    dc: &ID2D1DeviceContext,
    track: Rect,
    scroll_y: f32,
    max_scroll: f32,
    view_h: f32,
    tok: &SemanticTokens,
) -> Result<()> {
    if max_scroll <= 0.5 || track.h <= 8.0 {
        return Ok(());
    }
    let content_h = (view_h + max_scroll).max(view_h);
    let thumb_h = ((view_h / content_h) * track.h).clamp(24.0, track.h);
    let ratio = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let thumb_y = track.y + ratio * (track.h - thumb_h);
    let thumb_col = if tok.is_dark {
        Rgba::new(255, 255, 255, 62)
    } else {
        Rgba::new(0, 0, 0, 62)
    };
    let thumb = make_brush(dc, thumb_col)?;
    fill_rr(
        dc,
        Rect::new(track.x, thumb_y, track.w, thumb_h),
        track.w * 0.5,
        &thumb,
    );
    Ok(())
}
