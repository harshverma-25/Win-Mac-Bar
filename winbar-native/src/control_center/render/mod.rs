//! Refined frosted Bento Direct2D renderer for Control Center (`360×452` DIP) & subpages,
//! featuring inline On/Off toggles, spinning refresh icon, connecting row shimmer/spinners,
//! Bluetooth device category glyphs, and smooth directional subpage slide transitions.

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_F, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE, D2D1_CAP_STYLE_ROUND, D2D1_ELLIPSE,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION, ID2D1DeviceContext, ID2D1Factory1,
    ID2D1StrokeStyle,
};
use windows_numerics::Vector2;

use crate::control_center::{ControlCenterPage, ControlCenterState};
use crate::error::Result;
use crate::render::glass::Rgba;
use crate::render::text::{TextRenderer, TextStyle};
use crate::services::radio::{BtDeviceKind, RadioStateKind};
use crate::theme::icons::draw_catalog_icon;
use crate::theme::tokens::SemanticTokens;
use crate::theme::{DEFAULT_FONT_FAMILY, FONT_BODY, FONT_CAPTION, FONT_SUBHEAD};
use crate::ui::Rect;
use crate::ui::controls::{as_brush, draw_button, fill_rr, make_brush, stroke_rr};
use crate::ui::visuals::draw_battery_pill;

/// Interactive hit-test actions emitted by Control Center pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CcAction {
    OpenWifiPage,
    OpenBluetoothPage,
    OpenMixerPage,
    Back,
    ToggleWifi,
    ToggleBt,
    ToggleDnd,
    ToggleAwake,
    ToggleNightLight,
    OpenDisplaySettings,
    OpenProject,
    ToggleMute,
    DragBrightness,
    DragVolume,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    OpenSettings,
    OpenWifiSettings,
    OpenBtSettings,
    OpenBtDevice(usize),
    OpenSoundSettings,
    Rescan,
    ConnectWifiIndex(usize),
    SubmitWifiPassword,
    CancelWifiPassword,
    PairBtIndex(usize),
    ToggleAppMute(u32),
    DragAppVolume(u32),
    SelectAudioOutput(usize),
    LockSession,
    Close,
}

#[derive(Debug, Clone, Copy)]
pub struct CcHit {
    pub rect: Rect,
    pub action: CcAction,
}

/// Renders the active Control Center page with smooth directional slide transition.
#[allow(clippy::too_many_arguments)]
pub fn draw_control_center(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    state: &ControlCenterState,
    hovered: Option<CcAction>,
    tok: &SemanticTokens,
) -> Result<Vec<CcHit>> {
    let (slide_dx, _alpha) = state.anim.page_slide_transform();
    let use_slide = state.anim.page_slide_t < 0.995;
    if use_slide {
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: lw,
                    bottom: lh,
                },
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
            let m = windows_numerics::Matrix3x2 {
                M11: 1.0,
                M12: 0.0,
                M21: 0.0,
                M22: 1.0,
                M31: slide_dx,
                M32: 0.0,
            };
            dc.SetTransform(&m);
        }
    }
    let hits = match state.page {
        ControlCenterPage::Main => draw_main_page(dc, factory, text, lw, lh, state, hovered, tok),
        ControlCenterPage::Wifi => draw_wifi_page(dc, factory, text, lw, lh, state, hovered, tok),
        ControlCenterPage::Bluetooth => {
            draw_bt_page(dc, factory, text, lw, lh, state, hovered, tok)
        }
        ControlCenterPage::Mixer => draw_mixer_page(dc, factory, text, lw, lh, state, hovered, tok),
    };
    if use_slide {
        unsafe {
            dc.SetTransform(&windows_numerics::Matrix3x2::identity());
            dc.PopAxisAlignedClip();
        }
    }
    hits
}

fn round_stroke(factory: &ID2D1Factory1) -> Option<ID2D1StrokeStyle> {
    unsafe {
        windows::Win32::Graphics::Direct2D::ID2D1Factory::CreateStrokeStyle(
            factory,
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: windows::Win32::Graphics::Direct2D::D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            },
            None,
        )
        .ok()
    }
}

/// Public re-export for the top-bar Bluetooth connecting spinner.
#[allow(clippy::too_many_arguments)]
pub fn draw_spinner_arc_pub(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    r: f32,
    angle_rad: f32,
    col: Rgba,
    stroke_w: f32,
) {
    draw_spinner_arc(dc, factory, cx, cy, r, angle_rad, col, stroke_w);
}

/// Draws a silky rotating radial arc spinner.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_spinner_arc(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    r: f32,
    angle_rad: f32,
    col: Rgba,
    stroke_w: f32,
) {
    let track_a = (col.a as f32 * 0.22).round() as u8;
    if let Ok(tb) = make_brush(dc, Rgba::new(col.r, col.g, col.b, track_a)) {
        unsafe {
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: r,
                    radiusY: r,
                },
                &tb,
                stroke_w,
                None,
            );
        }
    }
    let sweep = std::f32::consts::PI * 0.85;
    let a0 = angle_rad;
    let a1 = angle_rad + sweep;
    let start = Vector2 {
        X: cx + a0.cos() * r,
        Y: cy + a0.sin() * r,
    };
    let end = Vector2 {
        X: cx + a1.cos() * r,
        Y: cy + a1.sin() * r,
    };
    if let (Ok(geo), Ok(fb)) = (unsafe { factory.CreatePathGeometry() }, make_brush(dc, col))
        && let Ok(sink) = (unsafe { geo.Open() })
    {
        let style = round_stroke(factory);
        unsafe {
            sink.BeginFigure(start, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: end,
                size: D2D_SIZE_F {
                    width: r,
                    height: r,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION(1),
                arcSize: D2D1_ARC_SIZE(0),
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            dc.DrawGeometry(&geo, &fb, stroke_w, style.as_ref());
        }
    }
}

/// Draws a subtle sliding shimmer band inside a connecting Wi-Fi / Bluetooth row.
pub(super) fn draw_row_shimmer(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    phase: f32,
    tok: &SemanticTokens,
) {
    let band_w = rect.w * 0.42;
    let bx = rect.x - band_w + (rect.w + band_w * 2.0) * phase.clamp(0.0, 1.0);
    unsafe {
        dc.PushAxisAlignedClip(
            &D2D_RECT_F {
                left: rect.x,
                top: rect.y,
                right: rect.right(),
                bottom: rect.bottom(),
            },
            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        );
    }
    let stops = [
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 0.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: tok.accent.r as f32 / 255.0,
                g: tok.accent.g as f32 / 255.0,
                b: tok.accent.b as f32 / 255.0,
                a: 0.0,
            },
        },
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 0.5,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: tok.accent.r as f32 / 255.0,
                g: tok.accent.g as f32 / 255.0,
                b: tok.accent.b as f32 / 255.0,
                a: if tok.is_dark { 0.16 } else { 0.12 },
            },
        },
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 1.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: tok.accent.r as f32 / 255.0,
                g: tok.accent.g as f32 / 255.0,
                b: tok.accent.b as f32 / 255.0,
                a: 0.0,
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
            startPoint: Vector2 { X: bx, Y: rect.y },
            endPoint: Vector2 {
                X: bx + band_w,
                Y: rect.y,
            },
        };
        if let Ok(grad) = unsafe { dc.CreateLinearGradientBrush(&props, None, &scol) } {
            let rr = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: rect.x,
                    top: rect.y,
                    right: rect.right(),
                    bottom: rect.bottom(),
                },
                radiusX: 10.0,
                radiusY: 10.0,
            };
            unsafe {
                dc.FillRoundedRectangle(&rr, &grad);
            }
        }
    }
    unsafe {
        dc.PopAxisAlignedClip();
    }
}

/// Draws a crisp rotatable circular refresh arrow icon.
pub(super) fn draw_refresh_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    r: f32,
    angle_rad: f32,
    col: Rgba,
) {
    let sweep = std::f32::consts::TAU * 0.76;
    let a0 = angle_rad - std::f32::consts::FRAC_PI_4;
    let a1 = a0 + sweep;
    let start = Vector2 {
        X: cx + a0.cos() * r,
        Y: cy + a0.sin() * r,
    };
    let end = Vector2 {
        X: cx + a1.cos() * r,
        Y: cy + a1.sin() * r,
    };
    if let (Ok(geo), Ok(fb)) = (unsafe { factory.CreatePathGeometry() }, make_brush(dc, col))
        && let Ok(sink) = (unsafe { geo.Open() })
    {
        let style = round_stroke(factory);
        unsafe {
            sink.BeginFigure(start, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: end,
                size: D2D_SIZE_F {
                    width: r,
                    height: r,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION(1),
                arcSize: D2D1_ARC_SIZE(1),
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            dc.DrawGeometry(&geo, &fb, 1.45, style.as_ref());
            // Arrowhead at end tangent
            let tx = -a1.sin();
            let ty = a1.cos();
            let nx = a1.cos();
            let ny = a1.sin();
            let tip = end;
            let p1 = Vector2 {
                X: tip.X - tx * 3.0 + nx * 2.2,
                Y: tip.Y - ty * 3.0 + ny * 2.2,
            };
            let p2 = Vector2 {
                X: tip.X - tx * 3.0 - nx * 2.0,
                Y: tip.Y - ty * 3.0 - ny * 2.0,
            };
            dc.DrawLine(tip, p1, &fb, 1.4, style.as_ref());
            dc.DrawLine(tip, p2, &fb, 1.4, style.as_ref());
        }
    }
}

/// Draws a sleek inline pill On/Off toggle switch with smooth animated knob slide & color lerp.
pub(super) fn draw_header_toggle(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    toggle_t: f32,
    hovered: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let t = toggle_t.clamp(0.0, 1.0);
    let r = rect.h * 0.5;
    let off_col = if tok.is_dark {
        Rgba::new(255, 255, 255, if hovered { 48 } else { 32 })
    } else {
        Rgba::new(15, 23, 42, if hovered { 42 } else { 28 })
    };
    let on_col = if hovered {
        Rgba::new(
            tok.accent.r.saturating_add(14),
            tok.accent.g.saturating_add(14),
            tok.accent.b.saturating_add(14),
            255,
        )
    } else {
        tok.accent
    };
    let lerp_u8 = |a: u8, b: u8| -> u8 {
        (a as f32 + (b as f32 - a as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    let bg = Rgba::new(
        lerp_u8(off_col.r, on_col.r),
        lerp_u8(off_col.g, on_col.g),
        lerp_u8(off_col.b, on_col.b),
        lerp_u8(off_col.a, on_col.a),
    );
    let bg_b = make_brush(dc, bg)?;
    fill_rr(dc, rect, r, &bg_b);
    let knob_r = r - 2.6;
    let knob_x = (rect.x + r) + (rect.w - rect.h) * t;
    let knob_y = rect.y + r;
    let white_b = make_brush(dc, Rgba::new(255, 255, 255, 255))?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: knob_x,
                    Y: knob_y,
                },
                radiusX: knob_r,
                radiusY: knob_r,
            },
            &white_b,
        );
    }
    Ok(())
}

/// Draws crisp category-specific Bluetooth device glyphs (falls back to catalog `bluetooth` / `keyboard`).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_bt_device_glyph(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    kind: BtDeviceKind,
    cx: f32,
    cy: f32,
    size: f32,
    col: Rgba,
) {
    let Ok(brush) = make_brush(dc, col) else {
        return;
    };
    let Ok(as_b) = as_brush(&brush) else {
        return;
    };
    let style = round_stroke(factory);
    let r = size * 0.42;
    match kind {
        BtDeviceKind::Generic => {
            draw_catalog_icon(
                dc,
                factory,
                "bluetooth",
                cx - size * 0.5,
                cy - size * 0.5,
                size,
                &as_b,
            );
        }
        BtDeviceKind::Keyboard => {
            draw_catalog_icon(
                dc,
                factory,
                "keyboard",
                cx - size * 0.5,
                cy - size * 0.44,
                size,
                &as_b,
            );
        }
        BtDeviceKind::Headphones => {
            if let Ok(geo) = unsafe { factory.CreatePathGeometry() }
                && let Ok(sink) = (unsafe { geo.Open() })
            {
                unsafe {
                    sink.BeginFigure(
                        Vector2 {
                            X: cx - r * 0.85,
                            Y: cy + r * 0.2,
                        },
                        D2D1_FIGURE_BEGIN_HOLLOW,
                    );
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: Vector2 {
                            X: cx + r * 0.85,
                            Y: cy + r * 0.2,
                        },
                        size: D2D_SIZE_F {
                            width: r * 0.85,
                            height: r * 0.9,
                        },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION(1),
                        arcSize: D2D1_ARC_SIZE(0),
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    dc.DrawGeometry(&geo, &brush, 1.45, style.as_ref());
                    fill_rr(dc, Rect::new(cx - r * 1.0, cy + 0.5, 3.0, 5.2), 1.4, &brush);
                    fill_rr(
                        dc,
                        Rect::new(cx + r * 1.0 - 3.0, cy + 0.5, 3.0, 5.2),
                        1.4,
                        &brush,
                    );
                }
            }
        }
        BtDeviceKind::Speaker => {
            let box_r = Rect::new(cx - 4.4, cy - 6.0, 8.8, 12.0);
            stroke_rr(dc, box_r, 2.0, &brush, 1.3);
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: cx, Y: cy - 2.6 },
                        radiusX: 1.0,
                        radiusY: 1.0,
                    },
                    &brush,
                );
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: cx, Y: cy + 2.1 },
                        radiusX: 2.3,
                        radiusY: 2.3,
                    },
                    &brush,
                    1.2,
                    None,
                );
            }
        }
        BtDeviceKind::Mouse => {
            let m_r = Rect::new(cx - 4.2, cy - 6.0, 8.4, 12.0);
            stroke_rr(dc, m_r, 4.2, &brush, 1.3);
            unsafe {
                dc.DrawLine(
                    Vector2 { X: cx, Y: cy - 3.6 },
                    Vector2 { X: cx, Y: cy - 1.0 },
                    &brush,
                    1.3,
                    style.as_ref(),
                );
            }
        }
        BtDeviceKind::Gamepad => {
            let g_r = Rect::new(cx - 6.4, cy - 3.8, 12.8, 7.6);
            stroke_rr(dc, g_r, 3.8, &brush, 1.3);
            unsafe {
                dc.DrawLine(
                    Vector2 { X: cx - 3.8, Y: cy },
                    Vector2 { X: cx - 1.4, Y: cy },
                    &brush,
                    1.2,
                    style.as_ref(),
                );
                dc.DrawLine(
                    Vector2 {
                        X: cx - 2.6,
                        Y: cy - 1.2,
                    },
                    Vector2 {
                        X: cx - 2.6,
                        Y: cy + 1.2,
                    },
                    &brush,
                    1.2,
                    style.as_ref(),
                );
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            X: cx + 2.4,
                            Y: cy - 0.8,
                        },
                        radiusX: 0.9,
                        radiusY: 0.9,
                    },
                    &brush,
                );
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            X: cx + 3.8,
                            Y: cy + 0.8,
                        },
                        radiusX: 0.9,
                        radiusY: 0.9,
                    },
                    &brush,
                );
            }
        }
        BtDeviceKind::Phone => {
            let p_r = Rect::new(cx - 4.0, cy - 6.2, 8.0, 12.4);
            stroke_rr(dc, p_r, 1.8, &brush, 1.3);
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: cx, Y: cy + 4.1 },
                        radiusX: 0.9,
                        radiusY: 0.9,
                    },
                    &brush,
                );
            }
        }
    }
}

fn draw_bento_card(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    radius: f32,
    elevated: bool,
    hovered: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let bg = if tok.is_dark {
        if hovered {
            Rgba::new(255, 255, 255, 18)
        } else if elevated {
            Rgba::new(255, 255, 255, 12)
        } else {
            Rgba::new(255, 255, 255, 6)
        }
    } else if hovered {
        Rgba::new(255, 255, 255, 156)
    } else if elevated {
        Rgba::new(255, 255, 255, 126)
    } else {
        Rgba::new(255, 255, 255, 92)
    };
    let bd = if tok.is_dark {
        if elevated || hovered {
            Rgba::new(255, 255, 255, 34)
        } else {
            Rgba::new(255, 255, 255, 20)
        }
    } else if elevated || hovered {
        Rgba::new(0, 0, 0, 26)
    } else {
        Rgba::new(0, 0, 0, 16)
    };
    let bg_b = make_brush(dc, bg)?;
    let bd_b = make_brush(dc, bd)?;
    fill_rr(dc, rect, radius, &bg_b);
    stroke_rr(dc, rect, radius, &bd_b, 1.0);
    Ok(())
}

fn on_accent_ink(col: Rgba) -> Rgba {
    let luma = 0.2126 * col.r as f32 + 0.7152 * col.g as f32 + 0.0722 * col.b as f32;
    if luma > 152.0 {
        Rgba::new(16, 18, 24, 255)
    } else {
        Rgba::new(255, 255, 255, 255)
    }
}

/// v4 wide connectivity/utility tile (`62 DIP` tall, `17 DIP` radius, `chosen()` accent wash,
/// circular `36 DIP` icon badge, split right-side `>` chevron).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_v4_wide_tile(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    rect: Rect,
    icon_key: &str,
    title: &str,
    subtitle: &str,
    active: bool,
    accent: Rgba,
    hovered_main: bool,
    hovered_more: bool,
    has_more: bool,
    tok: &SemanticTokens,
) -> Result<(Rect, Option<Rect>)> {
    let r = 17.0;
    if active {
        let a_bg = if tok.is_dark {
            if hovered_main { 76 } else { 58 }
        } else if hovered_main {
            64
        } else {
            46
        };
        let bg = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, a_bg))?;
        let bd = make_brush(
            dc,
            Rgba::new(
                accent.r,
                accent.g,
                accent.b,
                if hovered_main { 112 } else { 78 },
            ),
        )?;
        fill_rr(dc, rect, r, &bg);
        stroke_rr(dc, rect, r, &bd, 0.9);
    } else {
        draw_bento_card(dc, rect, r, false, hovered_main, tok)?;
    }

    let more_r = if has_more {
        let mr = Rect::new(rect.right() - 28.0, rect.y + 4.0, 24.0, rect.h - 8.0);
        if hovered_more {
            let hb = make_brush(dc, tok.control_hover)?;
            fill_rr(dc, mr, 10.0, &hb);
        }
        let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
        draw_catalog_icon(
            dc,
            factory,
            "chevron_right",
            mr.x + 6.0,
            mr.y + (mr.h - 12.0) * 0.5,
            12.0,
            &muted,
        );
        Some(mr)
    } else {
        None
    };

    let main_w = if has_more { rect.w - 30.0 } else { rect.w };
    let main_r = Rect::new(rect.x, rect.y, main_w, rect.h);

    let cx = rect.x + 29.0;
    let cy = rect.y + rect.h * 0.5;
    let badge_col = if active {
        accent
    } else if tok.is_dark {
        Rgba::new(255, 255, 255, 28)
    } else {
        Rgba::new(0, 0, 0, 18)
    };
    let badge_b = make_brush(dc, badge_col)?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: 18.0,
                radiusY: 18.0,
            },
            &badge_b,
        );
    }
    let ic_col = if active {
        on_accent_ink(accent)
    } else {
        tok.fg
    };
    let ic_b = as_brush(&make_brush(dc, ic_col)?)?;
    draw_catalog_icon(dc, factory, icon_key, cx - 8.0, cy - 8.0, 16.0, &ic_b);

    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let tx_r = rect.x + main_w - 4.0;
    text.draw_text(
        dc,
        title,
        D2D_RECT_F {
            left: rect.x + 56.0,
            top: cy - 17.0,
            right: tx_r,
            bottom: cy + 1.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY + 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        subtitle,
        D2D_RECT_F {
            left: rect.x + 56.0,
            top: cy + 1.0,
            right: tx_r,
            bottom: cy + 17.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;
    Ok((main_r, more_r))
}

/// v4 compact quick toggle tile (`64 DIP` tall, `15 DIP` radius, solid vibrant accent when ON).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_v4_small_tile(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    rect: Rect,
    icon_key: &str,
    label: &str,
    active: bool,
    accent: Rgba,
    hovered: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let r = 15.0;
    let ink_col = if active {
        let fill_col = if hovered {
            Rgba::new(
                accent.r.saturating_add(14),
                accent.g.saturating_add(14),
                accent.b.saturating_add(14),
                255,
            )
        } else {
            accent
        };
        let fb = make_brush(dc, fill_col)?;
        fill_rr(dc, rect, r, &fb);
        on_accent_ink(fill_col)
    } else {
        draw_bento_card(dc, rect, r, false, hovered, tok)?;
        tok.fg
    };
    let ic_b = as_brush(&make_brush(dc, ink_col)?)?;
    draw_catalog_icon(
        dc,
        factory,
        icon_key,
        rect.x + (rect.w - 17.0) * 0.5,
        rect.y + 13.0,
        17.0,
        &ic_b,
    );
    let lbl_col = if active {
        ink_col
    } else if hovered {
        tok.fg
    } else {
        tok.fg_muted
    };
    let lbl_b = as_brush(&make_brush(dc, lbl_col)?)?;
    text.draw_text(
        dc,
        label,
        D2D_RECT_F {
            left: rect.x + 2.0,
            top: rect.bottom() - 25.0,
            right: rect.right() - 2.0,
            bottom: rect.bottom() - 7.0,
        },
        &lbl_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.5,
            semibold: active,
            centered: true,
        },
    )?;
    Ok(())
}

/// v4 thick accent capsule slider (`38 DIP` tall, `r=19`) with embedded left icon and split-clipped
/// percentage label that flips color cleanly right as the fill bar crosses it!
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_v4_slider(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    rect: Rect,
    ratio: f32,
    icon_key: &str,
    label: &str,
    enabled: bool,
    tok: &SemanticTokens,
) -> Result<Rect> {
    let r = rect.h * 0.5;
    let clamped = ratio.clamp(0.0, 1.0);
    let track_col = if tok.is_dark {
        Rgba::new(255, 255, 255, if enabled { 28 } else { 15 })
    } else {
        Rgba::new(0, 0, 0, if enabled { 22 } else { 12 })
    };
    let track_b = make_brush(dc, track_col)?;
    fill_rr(dc, rect, r, &track_b);

    let fill_w = (rect.h + (rect.w - rect.h) * clamped)
        .max(rect.h)
        .min(rect.w);
    let fill_col = if !enabled {
        if tok.is_dark {
            Rgba::new(255, 255, 255, 42)
        } else {
            Rgba::new(0, 0, 0, 28)
        }
    } else {
        tok.accent
    };
    let fill_b = make_brush(dc, fill_col)?;
    let filled = Rect::new(rect.x, rect.y, fill_w, rect.h);
    fill_rr(dc, filled, r, &fill_b);

    let icon_col = if !enabled {
        tok.fg_muted
    } else {
        on_accent_ink(fill_col)
    };
    let icon_b = as_brush(&make_brush(dc, icon_col)?)?;
    let ic_sz = (rect.h * 0.44).clamp(13.0, 17.0);
    draw_catalog_icon(
        dc,
        factory,
        icon_key,
        rect.x + (rect.h - ic_sz) * 0.5,
        rect.y + (rect.h - ic_sz) * 0.5,
        ic_sz,
        &icon_b,
    );

    // Split-clipped percentage readout (matches `infinity-v4::views::quick::level`).
    let lbl_style = TextStyle {
        family: DEFAULT_FONT_FAMILY,
        size_dip: FONT_BODY - 0.5,
        semibold: true,
        centered: false,
    };
    let tw = text.measure_width(label, lbl_style);
    let tx_r = rect.right() - 14.0;
    let tx_l = (tx_r - tw - 4.0).max(rect.x + rect.h);
    let lbl_d2d = D2D_RECT_F {
        left: tx_l,
        top: rect.y,
        right: tx_r,
        bottom: rect.bottom(),
    };
    let rest_r = Rect::new(rect.x + fill_w, rect.y, (rect.w - fill_w).max(0.0), rect.h);
    let ink_on = as_brush(&make_brush(dc, on_accent_ink(fill_col))?)?;
    let ink_off = as_brush(&make_brush(
        dc,
        if enabled { tok.fg } else { tok.fg_muted },
    )?)?;
    if filled.w > 0.5 {
        let _ = crate::render::d2d_helpers::with_axis_clip(dc, filled, |dc| {
            text.draw_text(dc, label, lbl_d2d, &ink_on, lbl_style)
        });
    }
    if rest_r.w > 0.5 {
        let _ = crate::render::d2d_helpers::with_axis_clip(dc, rest_r, |dc| {
            text.draw_text(dc, label, lbl_d2d, &ink_off, lbl_style)
        });
    }

    Ok(Rect::new(rect.x, rect.y, rect.h, rect.h))
}

/// Draws thick flat capsule slider (`28 px` tall, `r=14`) with embedded icon on the left.
#[allow(clippy::too_many_arguments)]
fn draw_v2_capsule_slider(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    rect: Rect,
    ratio: f32,
    icon_key: &str,
    tok: &SemanticTokens,
) -> Result<Rect> {
    draw_v2_capsule_slider_enabled(dc, factory, rect, ratio, icon_key, true, tok)
}

#[allow(clippy::too_many_arguments)]
fn draw_v2_capsule_slider_enabled(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    rect: Rect,
    ratio: f32,
    icon_key: &str,
    enabled: bool,
    tok: &SemanticTokens,
) -> Result<Rect> {
    let r = rect.h * 0.5;
    let clamped = ratio.clamp(0.0, 1.0);
    let track_col = if tok.is_dark {
        Rgba::new(255, 255, 255, if enabled { 30 } else { 16 })
    } else {
        Rgba::new(0, 0, 0, if enabled { 28 } else { 14 })
    };
    let track_b = make_brush(dc, track_col)?;
    fill_rr(dc, rect, r, &track_b);

    let fill_w = (rect.w * clamped).max(rect.h);
    let fill_col = if !enabled {
        if tok.is_dark {
            Rgba::new(255, 255, 255, 42)
        } else {
            Rgba::new(0, 0, 0, 32)
        }
    } else if tok.is_dark {
        Rgba::new(248, 249, 252, 245)
    } else {
        Rgba::new(255, 255, 255, 250)
    };
    let fill_b = make_brush(dc, fill_col)?;
    let filled = Rect::new(rect.x, rect.y, fill_w.min(rect.w), rect.h);
    fill_rr(dc, filled, r, &fill_b);

    if !tok.is_dark {
        let bd = make_brush(dc, Rgba::new(0, 0, 0, 22))?;
        stroke_rr(dc, rect, r, &bd, 1.0);
    }

    let icon_col = if !enabled {
        tok.fg_muted
    } else if tok.is_dark {
        Rgba::new(24, 26, 36, 235)
    } else {
        Rgba::new(28, 30, 38, 235)
    };
    let icon_b = as_brush(&make_brush(dc, icon_col)?)?;
    let ic_sz = (rect.h * 0.5).clamp(11.0, 14.0);
    let ix = rect.x + (rect.h - ic_sz) * 0.5;
    let iy = rect.y + (rect.h - ic_sz) * 0.5;
    draw_catalog_icon(dc, factory, icon_key, ix, iy, ic_sz, &icon_b);

    Ok(Rect::new(rect.x, rect.y, rect.h, rect.h))
}

fn draw_media_gradient_badge(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    rect: Rect,
    radius: f32,
) -> Result<()> {
    crate::ui::visuals::draw_gradient_art(dc, factory, rect, radius, 18.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_split_conn_row(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    rect: Rect,
    icon_key: &str,
    title: &str,
    subtitle: &str,
    active: bool,
    hovered_toggle: bool,
    hovered_arrow: bool,
    tok: &SemanticTokens,
) -> Result<(Rect, Rect)> {
    let toggle_r = Rect::new(rect.x, rect.y, rect.w - 28.0, rect.h);
    let arrow_r = Rect::new(rect.right() - 26.0, rect.y + 10.0, 26.0, 48.0);
    if hovered_toggle {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, toggle_r, 10.0, &hb);
    }
    if hovered_arrow {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, arrow_r, 8.0, &hb);
    }

    let cx = toggle_r.x + 23.0;
    let cy = rect.y + rect.h * 0.5;
    let circle_col = if active {
        tok.accent
    } else if tok.is_dark {
        Rgba::new(255, 255, 255, 30)
    } else {
        Rgba::new(0, 0, 0, 20)
    };
    let circle_b = make_brush(dc, circle_col)?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: 17.0,
                radiusY: 17.0,
            },
            &circle_b,
        );
    }
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let white = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
    draw_catalog_icon(
        dc,
        factory,
        icon_key,
        cx - 8.0,
        cy - 8.0,
        16.0,
        if active { &white } else { &muted },
    );
    text.draw_text(
        dc,
        title,
        D2D_RECT_F {
            left: toggle_r.x + 48.0,
            top: rect.y + 16.0,
            right: toggle_r.right() - 4.0,
            bottom: rect.y + 35.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD - 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        subtitle,
        D2D_RECT_F {
            left: toggle_r.x + 48.0,
            top: rect.y + 35.0,
            right: toggle_r.right() - 4.0,
            bottom: rect.y + 52.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;
    draw_catalog_icon(
        dc,
        factory,
        "chevron_right",
        arrow_r.x + (if hovered_arrow { 8.0 } else { 6.5 }),
        arrow_r.y + 17.5,
        13.0,
        if hovered_arrow { &fg } else { &muted },
    );
    Ok((toggle_r, arrow_r))
}

#[allow(clippy::too_many_arguments)]
fn draw_subpage_header(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    title: &str,
    show_rescan: bool,
    scanning: bool,
    spinner_rad: f32,
    inline_toggle: Option<(f32, CcAction)>,
    hovered: Option<CcAction>,
    tok: &SemanticTokens,
    hits: &mut Vec<CcHit>,
) -> Result<()> {
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let back_r = Rect::new(12.0, 12.0, 28.0, 28.0);
    let bg = make_brush(
        dc,
        if hovered == Some(CcAction::Back) {
            tok.control_hover
        } else {
            tok.control_bg
        },
    )?;
    fill_rr(dc, back_r, 14.0, &bg);
    draw_catalog_icon(
        dc,
        factory,
        "chevron_left",
        back_r.x + 7.0,
        back_r.y + 7.0,
        14.0,
        &fg,
    );
    hits.push(CcHit {
        rect: back_r,
        action: CcAction::Back,
    });
    text.draw_text(
        dc,
        title,
        D2D_RECT_F {
            left: 48.0,
            top: 12.0,
            right: lw - 96.0,
            bottom: 40.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 1.0,
            semibold: true,
            centered: false,
        },
    )?;

    let mut right_edge = lw - 12.0;
    if let Some((toggle_t, act)) = inline_toggle {
        let tog_r = Rect::new(right_edge - 38.0, 15.0, 38.0, 22.0);
        draw_header_toggle(dc, tog_r, toggle_t, hovered == Some(act), tok)?;
        hits.push(CcHit {
            rect: tog_r,
            action: act,
        });
        right_edge = tog_r.x - 6.0;
    }

    if show_rescan {
        let scan_r = Rect::new(right_edge - 28.0, 12.0, 28.0, 28.0);
        if hovered == Some(CcAction::Rescan) {
            let hb = make_brush(dc, tok.control_hover)?;
            fill_rr(dc, scan_r, 14.0, &hb);
        }
        let col = if scanning {
            tok.accent
        } else if hovered == Some(CcAction::Rescan) {
            tok.fg
        } else {
            tok.fg_muted
        };
        draw_refresh_icon(
            dc,
            factory,
            scan_r.x + 14.0,
            scan_r.y + 14.0,
            6.0,
            if scanning { spinner_rad } else { 0.0 },
            col,
        );
        hits.push(CcHit {
            rect: scan_r,
            action: CcAction::Rescan,
        });
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_subpage_footer_btn(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    label: &str,
    action: CcAction,
    hovered: Option<CcAction>,
    tok: &SemanticTokens,
    hits: &mut Vec<CcHit>,
) -> Result<()> {
    let is_hov = hovered == Some(action);
    let r = Rect::new(12.0, lh - 50.0, lw - 24.0, 38.0);
    draw_bento_card(dc, r, 11.0, true, is_hov, tok)?;
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let acc = as_brush(&make_brush(dc, tok.accent)?)?;
    draw_catalog_icon(
        dc,
        factory,
        "settings",
        r.x + 12.0,
        r.y + 12.0,
        14.0,
        if is_hov { &fg } else { &muted },
    );
    text.draw_text(
        dc,
        label,
        D2D_RECT_F {
            left: r.x + 34.0,
            top: r.y,
            right: r.right() - 28.0,
            bottom: r.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: true,
            centered: false,
        },
    )?;
    draw_catalog_icon(
        dc,
        factory,
        "chevron_right",
        r.right() - (if is_hov { 21.0 } else { 24.0 }),
        r.y + 12.5,
        13.0,
        if is_hov { &acc } else { &muted },
    );
    hits.push(CcHit { rect: r, action });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_list_row(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    rect: Rect,
    icon_key: &str,
    bt_kind: Option<BtDeviceKind>,
    title: &str,
    subtitle: &str,
    active: bool,
    badge_accent: bool,
    connecting: bool,
    failed: bool,
    spinner_rad: f32,
    shimmer_t: f32,
    right_text: &str,
    hovered: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    if connecting {
        draw_row_shimmer(dc, rect, shimmer_t, tok);
    } else if hovered {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, rect, 10.0, &hb);
    }
    let cx = rect.x + 25.0;
    let cy = rect.y + rect.h * 0.5;
    let coral = Rgba::new(0xF8, 0x71, 0x71, 255);
    let badge_b = make_brush(
        dc,
        if active || badge_accent {
            tok.accent
        } else if failed {
            Rgba::new(coral.r, coral.g, coral.b, 42)
        } else if connecting {
            Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 42)
        } else if tok.is_dark {
            Rgba::new(255, 255, 255, 24)
        } else {
            Rgba::new(0, 0, 0, 18)
        },
    )?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: 15.0,
                radiusY: 15.0,
            },
            &badge_b,
        );
    }
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let white_col = Rgba::new(255, 255, 255, 255);
    let ok_b = as_brush(&make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(0x34, 0xD3, 0x99, 255)
        } else {
            Rgba::new(0x05, 0x96, 0x69, 255)
        },
    )?)?;
    let err_b = as_brush(&make_brush(dc, coral)?)?;
    let acc_b = as_brush(&make_brush(dc, tok.accent)?)?;

    if connecting {
        draw_spinner_arc(dc, factory, cx, cy, 8.0, spinner_rad, tok.accent, 2.0);
    } else {
        let ic_col = if active || badge_accent {
            white_col
        } else if failed {
            coral
        } else {
            tok.fg_muted
        };
        if let Some(kind) = bt_kind {
            draw_bt_device_glyph(dc, factory, kind, cx, cy, 15.0, ic_col);
        } else {
            let ic_b = as_brush(&make_brush(dc, ic_col)?)?;
            draw_catalog_icon(dc, factory, icon_key, cx - 7.5, cy - 7.5, 15.0, &ic_b);
        }
    }

    text.draw_text(
        dc,
        &truncate_chars(title, 22),
        D2D_RECT_F {
            left: rect.x + 48.0,
            top: rect.y + 7.0,
            right: rect.right() - 62.0,
            bottom: rect.y + 25.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: true,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        subtitle,
        D2D_RECT_F {
            left: rect.x + 48.0,
            top: rect.y + 25.0,
            right: rect.right() - 62.0,
            bottom: rect.y + 42.0,
        },
        if subtitle == "Connected" {
            &ok_b
        } else if connecting {
            &acc_b
        } else if failed {
            &err_b
        } else {
            &muted
        },
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: subtitle == "Connected" || connecting,
            centered: false,
        },
    )?;
    if !right_text.is_empty() {
        if matches!(right_text, "Pair" | "Connect" | "Disconnect") {
            let pw = if right_text == "Disconnect" {
                72.0
            } else if right_text == "Connect" {
                58.0
            } else {
                46.0
            };
            let pill = Rect::new(rect.right() - pw - 6.0, cy - 12.0, pw, 24.0);
            let pb = make_brush(
                dc,
                if right_text == "Disconnect" {
                    Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 36)
                } else {
                    tok.control_bg
                },
            )?;
            let pbd = make_brush(
                dc,
                if right_text == "Disconnect" {
                    Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 108)
                } else {
                    tok.border_subtle
                },
            )?;
            fill_rr(dc, pill, 12.0, &pb);
            stroke_rr(dc, pill, 12.0, &pbd, 1.0);
            text.draw_text(
                dc,
                right_text,
                D2D_RECT_F {
                    left: pill.x,
                    top: pill.y,
                    right: pill.right(),
                    bottom: pill.bottom(),
                },
                if right_text == "Disconnect" {
                    &acc_b
                } else {
                    &fg
                },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 0.5,
                    semibold: true,
                    centered: true,
                },
            )?;
        } else {
            let rw = text.measure_width(
                right_text,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION,
                    semibold: false,
                    centered: false,
                },
            );
            text.draw_text(
                dc,
                right_text,
                D2D_RECT_F {
                    left: rect.right() - 12.0 - rw.max(18.0),
                    top: rect.y,
                    right: rect.right() - 12.0,
                    bottom: rect.bottom(),
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION,
                    semibold: false,
                    centered: false,
                },
            )?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn truncate_chars(s: &str, max_chars: usize) -> String {
    crate::ui::layout::elide_text(s, max_chars)
}
mod bt_page;
mod main_page;
mod mixer_page;
mod wifi_page;

use bt_page::draw_bt_page;
use main_page::draw_main_page;
use mixer_page::draw_mixer_page;
use wifi_page::draw_wifi_page;
