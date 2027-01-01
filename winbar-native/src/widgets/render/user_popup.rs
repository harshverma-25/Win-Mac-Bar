//! Refined v4-inspired **Home Panel** popup renderer (`456 DIP`, `22 DIP` rounded saturated glass).
//!
//! Features:
//! - Header: circular Windows avatar + greeting + date/focus subtitle + update pill + Settings `⚙`
//!   (**NO Power menu**).
//! - Original two-zone **Focus & Timer** Bento card (left gradient `Focus 25` hero button + right
//!   `5m / 15m / 45m` quick timer pills; transforms into ambient tinted wash card with glowing
//!   progress ring, large tabular countdown, `+1m` bump, Pause/Resume & End when active).
//! - Damped-spring 2-tab segmented bar: **`Clipboard`** | **`To do`** (**NO Notifications**).
//! - Rich **Clipboard / Stash** rows with drag-grip dots, real PNG thumbnails, metadata subtitles,
//!   hover-revealed **Preview (eye)** / **Pin** / **Delete** icon pills, `✓ Copied` emerald flash,
//!   and native OLE drag-and-drop straight into Discord/WhatsApp/Chrome/Explorer.
//! - Smooth inline **Live Preview overlay** (`preview_t: 0.0 -> 1.0`) with full uncropped aspect
//!   ratio screenshot display, color swatch RGB readout, wrapped text reader, and `Copy` /
//!   `Drag out` / `Open` / `Pin` / `Delete` actions.
//! - Upgraded **To-do** tab with pending count pill, `Clear done`, rounded task cards with drawn
//!   strikethrough on completed items, real **blinking caret**, `IBeam` cursor, and inline **`Add`**
//!   pill button.

use super::*;
use crate::widgets::clipboard::{
    ClipboardEntry, ClipboardKind, now_epoch_sec, relative_time_label,
};
use crate::widgets::timer::{TimerPhase, TimerStatus, monotonic_now_ms};
use crate::widgets::user::{HomePanelState, HomeTab};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP};
use windows::Win32::Graphics::Direct2D::{
    D2D1_CAP_STYLE_ROUND, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINE_JOIN_ROUND,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    ID2D1Bitmap, ID2D1RenderTarget,
};
use windows_numerics::Matrix3x2;

pub const HOME_POPUP_W_DIP: f32 = 456.0;
const PAD: f32 = 18.0;
const HEADER_H: f32 = 40.0;
const TIMER_H: f32 = 72.0;
const TABS_H: f32 = 36.0;
const LIST_H: f32 = 286.0;
const ROW_H: f32 = 52.0;
const ROW_GAP: f32 = 5.0;
const CLIPBOARD_PREVIEW_LIMIT: usize = 10;
const CLIPBOARD_FOOTER_RESERVED: f32 = 36.0;

fn clipboard_preview_height(count: usize) -> f32 {
    let rows = count.min(CLIPBOARD_PREVIEW_LIMIT);
    rows as f32 * ROW_H + rows.saturating_sub(1) as f32 * ROW_GAP
}

pub fn clipboard_scroll_limit(count: usize, popup_height: f32, has_update_banner: bool) -> f32 {
    let banner = if has_update_banner { 52.0 } else { 0.0 };
    let list_top = PAD + HEADER_H + 10.0 + banner + TIMER_H + 10.0 + TABS_H + 10.0;
    let viewport_height = (popup_height - list_top - 12.0 - CLIPBOARD_FOOTER_RESERVED).max(0.0);
    (clipboard_preview_height(count) - viewport_height).max(0.0)
}

pub fn clipboard_popup_height(count: usize, has_update_banner: bool) -> f32 {
    user_popup_height(has_update_banner)
        + (clipboard_preview_height(count) + CLIPBOARD_FOOTER_RESERVED - LIST_H).max(0.0)
}

/// Maps hovered Home Panel action to the exact mouse cursor (`IBeam` on To-do input).
pub fn home_cursor_for_action(act: Option<WidgetAction>) -> crate::ui::CursorKind {
    match act {
        Some(WidgetAction::HomeFocusTodoInput) => crate::ui::CursorKind::IBeam,
        Some(_) => crate::ui::CursorKind::Hand,
        None => crate::ui::CursorKind::Arrow,
    }
}

/// Draws `bytes` clipped neatly inside a circle centered at `(cx, cy)` with radius `r`.
pub fn draw_circular_avatar(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    key: &str,
    bytes: &[u8],
    cx: f32,
    cy: f32,
    r: f32,
) -> bool {
    let Some(bmp) = crate::media::art::get_or_decode_bitmap(dc, key, bytes) else {
        return false;
    };
    let Ok(geo) = (unsafe {
        factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
            point: Vector2 { X: cx, Y: cy },
            radiusX: r,
            radiusY: r,
        })
    }) else {
        return false;
    };
    let Ok(layer) = (unsafe { dc.CreateLayer(None) }) else {
        return false;
    };
    let dst = D2D_RECT_F {
        left: cx - r,
        top: cy - r,
        right: cx + r,
        bottom: cy + r,
    };
    unsafe {
        let rt: &ID2D1RenderTarget = dc;
        let mut params = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS {
            contentBounds: dst,
            geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
            maskAntialiasMode:
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS_NONE,
        };
        rt.PushLayer(&params, Some(&layer));
        rt.DrawBitmap(
            &bmp,
            Some(&dst),
            1.0,
            windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
        rt.PopLayer();
        std::mem::ManuallyDrop::drop(&mut params.geometricMask);
    }
    true
}

/// Returns the logical height of the upgraded Home Panel popup.
pub fn user_popup_height(has_update_banner: bool) -> f32 {
    let banner_h = if has_update_banner { 52.0 } else { 0.0 };
    PAD + HEADER_H + banner_h + 10.0 + TIMER_H + 10.0 + TABS_H + 10.0 + LIST_H + 14.0
}

fn rgba_f(c: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: c.a as f32 / 255.0,
    }
}

fn with_alpha(c: Rgba, a: f32) -> Rgba {
    Rgba::new(c.r, c.g, c.b, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn mix_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let k = t.clamp(0.0, 1.0);
    Rgba::new(
        (a.r as f32 + (b.r as f32 - a.r as f32) * k).round() as u8,
        (a.g as f32 + (b.g as f32 - a.g as f32) * k).round() as u8,
        (a.b as f32 + (b.b as f32 - a.b as f32) * k).round() as u8,
        (a.a as f32 + (b.a as f32 - a.a as f32) * k).round() as u8,
    )
}

fn on_accent_ink(col: Rgba) -> Rgba {
    let luma = 0.2126 * col.r as f32 + 0.7152 * col.g as f32 + 0.0722 * col.b as f32;
    if luma > 152.0 {
        Rgba::new(16, 18, 24, 255)
    } else {
        Rgba::new(255, 255, 255, 255)
    }
}

fn fill_linear_rr(dc: &ID2D1DeviceContext, rect: Rect, radius: f32, start: Rgba, end: Rgba) {
    let stops = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: rgba_f(start),
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: rgba_f(end),
        },
    ];
    let Ok(coll) = (unsafe {
        ID2D1RenderTarget::CreateGradientStopCollection(
            dc,
            &stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )
    }) else {
        return;
    };
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: Vector2 {
            X: rect.x,
            Y: rect.y,
        },
        endPoint: Vector2 {
            X: rect.right(),
            Y: rect.bottom(),
        },
    };
    let Ok(brush) = (unsafe { dc.CreateLinearGradientBrush(&props, None, &coll) }) else {
        return;
    };
    unsafe {
        dc.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: rect.x,
                    top: rect.y,
                    right: rect.right(),
                    bottom: rect.bottom(),
                },
                radiusX: radius,
                radiusY: radius,
            },
            &brush,
        );
    }
}

fn draw_glass_card(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    radius: f32,
    hovered: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let bg = if tok.is_dark {
        if hovered {
            Rgba::new(255, 255, 255, 22)
        } else {
            Rgba::new(255, 255, 255, 11)
        }
    } else if hovered {
        Rgba::new(255, 255, 255, 188)
    } else {
        Rgba::new(255, 255, 255, 128)
    };
    let bd = if tok.is_dark {
        Rgba::new(255, 255, 255, if hovered { 42 } else { 20 })
    } else {
        Rgba::new(0, 0, 0, if hovered { 28 } else { 15 })
    };
    let bg_b = make_brush(dc, bg)?;
    let bd_b = make_brush(dc, bd)?;
    fill_rr(dc, rect, radius, &bg_b);
    stroke_rr(dc, rect, radius, &bd_b, 0.9);
    Ok(())
}

/// Draws `bmp` aspect-fit (`contain`, zero cropping) inside `rect` with rounded corner clip.
fn draw_rounded_bitmap_fit(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    bmp: &ID2D1Bitmap,
    rect: Rect,
    radius: f32,
    alpha: f32,
) -> Option<Rect> {
    let sz = unsafe { bmp.GetSize() };
    if sz.width <= 0.0 || sz.height <= 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
        return None;
    }
    let scale = (rect.w / sz.width).min(rect.h / sz.height);
    let dw = (sz.width * scale).max(1.0);
    let dh = (sz.height * scale).max(1.0);
    let dx = rect.x + (rect.w - dw) * 0.5;
    let dy = rect.y + (rect.h - dh) * 0.5;
    let drawn = Rect::new(dx, dy, dw, dh);
    let r = radius.min(dw.min(dh) * 0.5);

    let Ok(geo) = (unsafe {
        factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: dx,
                top: dy,
                right: dx + dw,
                bottom: dy + dh,
            },
            radiusX: r,
            radiusY: r,
        })
    }) else {
        return None;
    };
    let Ok(layer) = (unsafe { dc.CreateLayer(None) }) else {
        return None;
    };
    let dst = D2D_RECT_F {
        left: dx,
        top: dy,
        right: dx + dw,
        bottom: dy + dh,
    };
    unsafe {
        let rt: &ID2D1RenderTarget = dc;
        let mut params = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS {
            contentBounds: dst,
            geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
            maskAntialiasMode:
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: alpha.clamp(0.0, 1.0),
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS_NONE,
        };
        rt.PushLayer(&params, Some(&layer));
        rt.DrawBitmap(
            bmp,
            Some(&dst),
            1.0,
            windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
        rt.PopLayer();
        std::mem::ManuallyDrop::drop(&mut params.geometricMask);
    }
    Some(drawn)
}

fn round_stroke(
    factory: &ID2D1Factory1,
) -> Option<windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle> {
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        ..Default::default()
    };
    unsafe {
        windows::Win32::Graphics::Direct2D::ID2D1Factory::CreateStrokeStyle(factory, &props, None)
            .ok()
    }
}

/// Crisp custom vector eye icon (for clipboard Live Preview).
fn draw_eye_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    r: f32,
    col: Rgba,
) {
    let Ok(b) = make_brush(dc, col) else { return };
    let stroke = round_stroke(factory);
    unsafe {
        if let Ok(path) = factory.CreatePathGeometry()
            && let Ok(sink) = path.Open()
        {
            sink.BeginFigure(
                Vector2 { X: cx - r, Y: cy },
                windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_HOLLOW,
            );
            sink.AddQuadraticBezier(
                &windows::Win32::Graphics::Direct2D::D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: Vector2 {
                        X: cx,
                        Y: cy - r * 0.92,
                    },
                    point2: Vector2 { X: cx + r, Y: cy },
                },
            );
            sink.AddQuadraticBezier(
                &windows::Win32::Graphics::Direct2D::D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: Vector2 {
                        X: cx,
                        Y: cy + r * 0.92,
                    },
                    point2: Vector2 { X: cx - r, Y: cy },
                },
            );
            sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_OPEN);
            if sink.Close().is_ok() {
                dc.DrawGeometry(&path, &b, 1.35, stroke.as_ref());
            }
        }
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: r * 0.34,
                radiusY: r * 0.34,
            },
            &b,
        );
    }
}

/// Crisp custom vector download arrow (for update pill).
fn draw_download_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    s: f32,
    col: Rgba,
) {
    let Ok(b) = make_brush(dc, col) else { return };
    let stroke = round_stroke(factory);
    let h = s * 0.5;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: cx,
                Y: cy - h * 0.9,
            },
            Vector2 {
                X: cx,
                Y: cy + h * 0.35,
            },
            &b,
            1.45,
            stroke.as_ref(),
        );
        dc.DrawLine(
            Vector2 {
                X: cx - h * 0.55,
                Y: cy - h * 0.1,
            },
            Vector2 {
                X: cx,
                Y: cy + h * 0.42,
            },
            &b,
            1.45,
            stroke.as_ref(),
        );
        dc.DrawLine(
            Vector2 {
                X: cx + h * 0.55,
                Y: cy - h * 0.1,
            },
            Vector2 {
                X: cx,
                Y: cy + h * 0.42,
            },
            &b,
            1.45,
            stroke.as_ref(),
        );
        dc.DrawLine(
            Vector2 {
                X: cx - h * 0.72,
                Y: cy + h * 0.85,
            },
            Vector2 {
                X: cx + h * 0.72,
                Y: cy + h * 0.85,
            },
            &b,
            1.45,
            stroke.as_ref(),
        );
    }
}

/// Subtle 6-dot vertical grip indicating drag-to-share support.
fn draw_grip_dots(dc: &ID2D1DeviceContext, x: f32, cy: f32, col: Rgba) {
    let Ok(b) = make_brush(dc, col) else { return };
    for dx in [0.0_f32, 4.0] {
        for dy in [-4.5_f32, 0.0, 4.5] {
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            X: x + dx,
                            Y: cy + dy,
                        },
                        radiusX: 1.05,
                        radiusY: 1.05,
                    },
                    &b,
                );
            }
        }
    }
}

/// Crisp vector `+` icon for the To-do composer button.
fn draw_plus_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    cx: f32,
    cy: f32,
    r: f32,
    col: Rgba,
) {
    let Ok(b) = make_brush(dc, col) else { return };
    let stroke = round_stroke(factory);
    unsafe {
        dc.DrawLine(
            Vector2 { X: cx - r, Y: cy },
            Vector2 { X: cx + r, Y: cy },
            &b,
            1.6,
            stroke.as_ref(),
        );
        dc.DrawLine(
            Vector2 { X: cx, Y: cy - r },
            Vector2 { X: cx, Y: cy + r },
            &b,
            1.6,
            stroke.as_ref(),
        );
    }
}

fn parse_hex_color(s: &str) -> Option<Rgba> {
    crate::widgets::clipboard::parse_hex_color(s)
}

fn fmt_mmss(sec: u64) -> String {
    let m = sec / 60;
    let s = sec % 60;
    format!("{m:02}:{s:02}")
}

fn fmt_bytes(n: usize) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f32 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{} KB", (n as f32 / 1024.0).round() as usize)
    } else {
        format!("{n} B")
    }
}

fn host_from_url(url: &str) -> String {
    let s = url
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.");
    s.split('/').next().unwrap_or(s).to_owned()
}

fn file_basename(path: &str) -> String {
    path.rsplit(['\\', '/'])
        .find(|p| !p.is_empty())
        .unwrap_or(path)
        .to_owned()
}

fn entry_title(entry: &ClipboardEntry) -> String {
    match entry.kind {
        ClipboardKind::Image => "Screenshot".to_owned(),
        ClipboardKind::Color => entry.content.trim().to_uppercase(),
        ClipboardKind::Link => host_from_url(&entry.content),
        ClipboardKind::Files => {
            if entry.file_paths.len() == 1 {
                file_basename(&entry.file_paths[0])
            } else if entry.file_paths.is_empty() {
                "Files".to_owned()
            } else {
                format!("{} files", entry.file_paths.len())
            }
        }
        ClipboardKind::Text => {
            let clean: String = entry.content.replace(['\r', '\n', '\t'], " ");
            clean.split_whitespace().collect::<Vec<_>>().join(" ")
        }
    }
}

fn entry_subtitle(entry: &ClipboardEntry, now: u64) -> String {
    let age = relative_time_label(entry.created_epoch, now);
    let pin = if entry.pinned { "Pinned · " } else { "" };
    match entry.kind {
        ClipboardKind::Image => {
            let sz = entry
                .image_bytes
                .as_ref()
                .map(|b| fmt_bytes(b.len()))
                .unwrap_or_else(|| "PNG".to_owned());
            format!("{pin}Image · {sz} · {age}")
        }
        ClipboardKind::Color => {
            if let Some(c) = parse_hex_color(&entry.content) {
                format!("{pin}RGB({}, {}, {}) · {age}", c.r, c.g, c.b)
            } else {
                format!("{pin}Color · {age}")
            }
        }
        ClipboardKind::Link => {
            let preview = crate::ui::layout::elide_text(entry.content.trim(), 34);
            format!("{pin}{preview} · {age}")
        }
        ClipboardKind::Files => {
            if let Some(p) = entry.file_paths.first() {
                let name = crate::ui::layout::elide_text(&file_basename(p), 28);
                format!("{pin}File · {name} · {age}")
            } else {
                format!("{pin}Files · {age}")
            }
        }
        ClipboardKind::Text => {
            let chars = entry.content.chars().count();
            let app = entry
                .source_app
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(|s| format!("{s} · "))
                .unwrap_or_default();
            format!("{pin}{app}{chars} chars · {age}")
        }
    }
}

/// Checks if `hovered` corresponds to any control belonging to clipboard row `id`.
fn is_clip_row_hovered(hov: Option<WidgetAction>, id: u64) -> bool {
    matches!(
        hov,
        Some(
            WidgetAction::HomeCopyClip(hid)
                | WidgetAction::HomePreviewClip(hid)
                | WidgetAction::HomePinClip(hid)
                | WidgetAction::HomeDeleteClip(hid)
                | WidgetAction::HomeDragClip(hid)
        ) if hid == id
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_home_panel(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    bundle: &mut WidgetPreviewBundle,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let cw = lw - PAD * 2.0;
    let user = &bundle.user;
    let timer_rem_ms = bundle.timer.remaining_ms(monotonic_now_ms());
    let home = &bundle.home;
    let hov = bundle.home_hovered;

    // ── 1. Header: Avatar + Greeting + Status Subtitle + Update badge + Settings gear ──
    let mut y = PAD;
    let av_r = 16.0;
    let av_cx = PAD + av_r;
    let av_cy = y + HEADER_H * 0.5;
    let mut av_drawn = false;
    if let Some(ref raw) = user.avatar_bytes {
        av_drawn = draw_circular_avatar(dc, factory, "home-user-avatar", raw, av_cx, av_cy, av_r);
    }
    if !av_drawn {
        let ab = make_brush(dc, with_alpha(tok.accent, 0.28))?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: av_cx, Y: av_cy },
                    radiusX: av_r,
                    radiusY: av_r,
                },
                &ab,
            );
        }
        let ab_ink = as_brush(&make_brush(dc, tok.accent)?)?;
        text.draw_text(
            dc,
            &user.initials,
            D2D_RECT_F {
                left: av_cx - av_r,
                top: av_cy - av_r,
                right: av_cx + av_r,
                bottom: av_cy + av_r,
            },
            &ab_ink,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 12.0,
                semibold: true,
                centered: true,
            },
        )?;
    }
    let av_rim = make_brush(
        dc,
        Rgba::new(255, 255, 255, if tok.is_dark { 48 } else { 90 }),
    )?;
    unsafe {
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: av_cx, Y: av_cy },
                radiusX: av_r,
                radiusY: av_r,
            },
            &av_rim,
            1.0,
            None,
        );
    }

    let gear_r = Rect::new(lw - PAD - 32.0, y + 4.0, 32.0, 32.0);
    if hov == Some(WidgetAction::OpenSettings) {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, gear_r, 16.0, &hb);
    }
    draw_catalog_icon(
        dc,
        factory,
        "settings",
        gear_r.x + 8.0,
        gear_r.y + 8.0,
        16.0,
        if hov == Some(WidgetAction::OpenSettings) {
            &fg
        } else {
            &muted
        },
    );
    hits.push(WidgetHit {
        rect: gear_r,
        action: WidgetAction::OpenSettings,
    });

    let mut title_right = gear_r.x - 8.0;
    if user.has_update || user.update_downloading {
        let u_r = Rect::new(gear_r.x - 36.0, y + 6.0, 28.0, 28.0);
        let ub = make_brush(dc, with_alpha(tok.accent, 0.22))?;
        fill_rr(dc, u_r, 14.0, &ub);
        draw_download_icon(dc, factory, u_r.x + 14.0, u_r.y + 14.0, 12.0, tok.accent);
        hits.push(WidgetHit {
            rect: u_r,
            action: WidgetAction::UserInstallUpdate,
        });
        title_right = u_r.x - 8.0;
    }

    let text_x = PAD + av_r * 2.0 + 11.0;
    text.draw_text(
        dc,
        &user.greeting,
        D2D_RECT_F {
            left: text_x,
            top: y + 1.0,
            right: title_right,
            bottom: y + 23.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 16.5,
            semibold: true,
            centered: false,
        },
    )?;
    let date_sub = if bundle.timer.status == TimerStatus::Running {
        match bundle.timer.phase {
            TimerPhase::Focus => "Deep Focus active · alerts quiet".to_owned(),
            TimerPhase::ShortBreak => "Short break running".to_owned(),
            TimerPhase::LongBreak => "Long break running".to_owned(),
        }
    } else {
        format!(
            "{}, {} {}",
            super::weekday_full(super::day_of_week_sun0(
                bundle.today.year,
                bundle.today.month,
                bundle.today.day,
            )),
            super::month_short(bundle.today.month),
            bundle.today.day
        )
    };
    text.draw_text(
        dc,
        &date_sub,
        D2D_RECT_F {
            left: text_x,
            top: y + 22.0,
            right: title_right,
            bottom: y + HEADER_H,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION + 0.25,
            semibold: false,
            centered: false,
        },
    )?;
    y += HEADER_H + 10.0;

    // Optional compact one-click Update banner.
    if user.has_update || user.update_downloading || user.update_status.is_some() {
        let br = Rect::new(PAD, y, cw, 44.0);
        fill_linear_rr(
            dc,
            br,
            13.0,
            with_alpha(tok.accent, 0.22),
            with_alpha(tok.accent, 0.08),
        );
        let ubd = make_brush(dc, with_alpha(tok.accent, 0.36))?;
        stroke_rr(dc, br, 13.0, &ubd, 0.9);
        let msg = if user.update_downloading {
            let pct = (user.update_progress.unwrap_or(0.0) * 100.0).round() as u32;
            format!("Downloading update… {pct}%")
        } else if let Some(ref st) = user.update_status {
            st.clone()
        } else {
            format!(
                "Infinity Bar {} available",
                user.update_tag.as_deref().unwrap_or("")
            )
        };
        text.draw_text(
            dc,
            &msg,
            D2D_RECT_F {
                left: br.x + 14.0,
                top: br.y,
                right: br.right() - 96.0,
                bottom: br.bottom(),
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: true,
                centered: false,
            },
        )?;
        if !user.update_downloading {
            let btn = Rect::new(br.right() - 86.0, br.y + 8.0, 76.0, 28.0);
            let bb = make_brush(dc, tok.accent)?;
            fill_rr(dc, btn, 9.0, &bb);
            let ink = as_brush(&make_brush(dc, on_accent_ink(tok.accent))?)?;
            text.draw_text(
                dc,
                "Update",
                D2D_RECT_F {
                    left: btn.x,
                    top: btn.y,
                    right: btn.right(),
                    bottom: btn.bottom(),
                },
                &ink,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION,
                    semibold: true,
                    centered: true,
                },
            )?;
            hits.push(WidgetHit {
                rect: btn,
                action: WidgetAction::UserInstallUpdate,
            });
        }
        y += 52.0;
    }

    // ── 2. Original Two-Zone Focus & Timer Bento Card ──
    let tc = Rect::new(PAD, y, cw, TIMER_H);
    draw_focus_timer_card(
        dc,
        factory,
        text,
        tc,
        bundle,
        timer_rem_ms,
        home,
        hov,
        tok,
        hits,
    )?;
    y += TIMER_H + 10.0;

    // ── 3. Damped-spring 2-tab segmented bar: Clipboard | To do ──
    let tabs_r = Rect::new(PAD, y, cw, TABS_H);
    let well_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 13)
        } else {
            Rgba::new(0, 0, 0, 11)
        },
    )?;
    let well_bd = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 18)
        } else {
            Rgba::new(0, 0, 0, 14)
        },
    )?;
    fill_rr(dc, tabs_r, 12.0, &well_b);
    stroke_rr(dc, tabs_r, 12.0, &well_bd, 0.8);

    let tw = (tabs_r.w - 6.0) / 2.0;
    let slide_idx = home.tab_pos.clamp(-0.08, 1.08);
    let sel_r = Rect::new(
        tabs_r.x + 3.0 + slide_idx * tw,
        tabs_r.y + 3.0,
        tw,
        tabs_r.h - 6.0,
    );
    let sel_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 38)
        } else {
            Rgba::new(255, 255, 255, 244)
        },
    )?;
    fill_rr(dc, sel_r, 9.5, &sel_b);
    let sel_rim = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 30)
        } else {
            Rgba::new(0, 0, 0, 14)
        },
    )?;
    stroke_rr(dc, sel_r, 9.5, &sel_rim, 0.75);

    let clip_cnt = bundle.clipboard.entries().len();
    let todo_cnt = bundle.todos.pending_count();
    let clip_lbl = if clip_cnt > 0 {
        format!("Clipboard  {clip_cnt}")
    } else {
        "Clipboard".to_owned()
    };
    let todo_lbl = if todo_cnt > 0 {
        format!("To do  {todo_cnt}")
    } else {
        "To do".to_owned()
    };
    for (idx, tab, lbl, act) in [
        (
            0,
            HomeTab::Clipboard,
            clip_lbl.as_str(),
            WidgetAction::HomeTab(HomeTab::Clipboard),
        ),
        (
            1,
            HomeTab::Todo,
            todo_lbl.as_str(),
            WidgetAction::HomeTab(HomeTab::Todo),
        ),
    ] {
        let tr = Rect::new(
            tabs_r.x + 3.0 + idx as f32 * tw,
            tabs_r.y + 3.0,
            tw,
            tabs_r.h - 6.0,
        );
        let selected = home.tab == tab;
        text.draw_text(
            dc,
            lbl,
            D2D_RECT_F {
                left: tr.x,
                top: tr.y,
                right: tr.right(),
                bottom: tr.bottom(),
            },
            if selected || hov == Some(act) {
                &fg
            } else {
                &muted
            },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: selected,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: tr,
            action: act,
        });
    }
    y += TABS_H + 10.0;

    // ── 4. Clipped directional sliding tab content (or smooth Live Preview overlay) ──
    let list_area = Rect::new(PAD, y, cw, (lh - y - 12.0).max(1.0));
    let clip_r = Rect::new(0.0, y - 2.0, lw, (lh - y + 2.0).max(1.0));
    let preview_entry = home
        .preview_clip_id
        .and_then(|id| bundle.clipboard.entry_by_id(id));

    if let Some(entry) = preview_entry
        && home.tab == HomeTab::Clipboard
    {
        let p_t = home.preview_eased();
        let scale = 0.94 + 0.06 * p_t;
        let cx = list_area.x + list_area.w * 0.5;
        let cy = list_area.y + list_area.h * 0.5;
        let xform = Matrix3x2 {
            M11: scale,
            M12: 0.0,
            M21: 0.0,
            M22: scale,
            M31: cx * (1.0 - scale),
            M32: cy * (1.0 - scale),
        };
        crate::render::d2d_helpers::with_axis_clip(dc, clip_r, |dc| {
            crate::render::d2d_helpers::with_transform(dc, xform, |dc| {
                draw_clip_preview_overlay(
                    dc, factory, text, list_area, entry, home, hov, tok, p_t, hits,
                )
            })
        })?;
        return Ok(());
    }

    let xform = Matrix3x2 {
        M11: 1.0,
        M12: 0.0,
        M21: 0.0,
        M22: 1.0,
        M31: home.slide_offset_x(),
        M32: 0.0,
    };
    crate::render::d2d_helpers::with_axis_clip(dc, clip_r, |dc| {
        crate::render::d2d_helpers::with_transform(dc, xform, |dc| match home.tab {
            HomeTab::Clipboard => {
                draw_stash_tab(dc, factory, text, list_area, bundle, home, hov, tok, hits)
            }
            HomeTab::Todo => {
                draw_todo_tab(dc, factory, text, list_area, bundle, home, hov, tok, hits)
            }
        })
    })
}

#[allow(clippy::too_many_arguments)]
fn draw_focus_timer_card(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    tc: Rect,
    bundle: &WidgetPreviewBundle,
    timer_rem_ms: u64,
    home: &HomePanelState,
    hov: Option<WidgetAction>,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let timer_active = bundle.timer.status != TimerStatus::Idle;

    if timer_active {
        let phase_col = match bundle.timer.status {
            TimerStatus::Expired => Rgba::new(0xFF, 0x9F, 0x0A, 255),
            TimerStatus::Paused => Rgba::new(0x98, 0xA2, 0xB3, 255),
            _ => match bundle.timer.phase {
                TimerPhase::Focus => tok.accent,
                TimerPhase::ShortBreak | TimerPhase::LongBreak => Rgba::new(0x30, 0xD1, 0x58, 255),
            },
        };
        let wash_a = with_alpha(phase_col, if tok.is_dark { 0.24 } else { 0.16 });
        let wash_b = if tok.is_dark {
            Rgba::new(255, 255, 255, 10)
        } else {
            Rgba::new(255, 255, 255, 136)
        };
        fill_linear_rr(dc, tc, 18.0, wash_a, wash_b);
        let bd = make_brush(dc, with_alpha(phase_col, 0.38))?;
        stroke_rr(dc, tc, 18.0, &bd, 1.0);

        let rem_sec = timer_rem_ms.div_ceil(1000);
        let total_ms = bundle.timer.total_ms.max(1) as f32;
        let prog = (timer_rem_ms as f32 / total_ms).clamp(0.0, 1.0);
        let ring_cx = tc.x + 36.0;
        let ring_cy = tc.y + tc.h * 0.5;
        let glow_mul = if bundle.timer.status == TimerStatus::Running {
            0.14 + 0.08 * home.focus_glow_phase.sin()
        } else {
            0.08
        };
        let halo_b = make_brush(dc, with_alpha(phase_col, glow_mul))?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: ring_cx,
                        Y: ring_cy,
                    },
                    radiusX: 25.0,
                    radiusY: 25.0,
                },
                &halo_b,
            );
        }
        let track_b = make_brush(
            dc,
            Rgba::new(255, 255, 255, if tok.is_dark { 30 } else { 36 }),
        )?;
        unsafe {
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: ring_cx,
                        Y: ring_cy,
                    },
                    radiusX: 19.5,
                    radiusY: 19.5,
                },
                &track_b,
                3.6,
                None,
            );
        }
        let _ = super::timer_icons::draw_true_arc(
            dc,
            factory,
            ring_cx,
            ring_cy,
            19.5,
            -90.0,
            360.0 * prog,
            3.6,
            phase_col,
        );
        let icon_key = if bundle.timer.status == TimerStatus::Expired {
            "sparkles"
        } else if bundle.timer.phase == TimerPhase::Focus {
            "dnd"
        } else {
            "timer"
        };
        let pc_b = as_brush(&make_brush(dc, phase_col)?)?;
        draw_catalog_icon(
            dc,
            factory,
            icon_key,
            ring_cx - 7.5,
            ring_cy - 7.5,
            15.0,
            &pc_b,
        );

        let time_s = if bundle.timer.status == TimerStatus::Expired {
            "Done!".to_owned()
        } else {
            fmt_mmss(rem_sec)
        };
        text.draw_text(
            dc,
            &time_s,
            D2D_RECT_F {
                left: tc.x + 70.0,
                top: tc.y + 10.0,
                right: tc.x + 195.0,
                bottom: tc.y + 42.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 26.0,
                semibold: true,
                centered: false,
            },
        )?;

        let chip_txt = match (bundle.timer.status, bundle.timer.phase) {
            (TimerStatus::Expired, _) => "SESSION COMPLETE",
            (TimerStatus::Paused, _) => "PAUSED",
            (_, TimerPhase::Focus) => "DEEP FOCUS · DND",
            (_, TimerPhase::ShortBreak) => "SHORT BREAK",
            (_, TimerPhase::LongBreak) => "LONG BREAK",
        };
        let chip_b = as_brush(&make_brush(dc, mix_rgba(phase_col, tok.fg, 0.25))?)?;
        text.draw_text(
            dc,
            chip_txt,
            D2D_RECT_F {
                left: tc.x + 71.0,
                top: tc.y + 43.0,
                right: tc.x + 220.0,
                bottom: tc.y + 62.0,
            },
            &chip_b,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 10.0,
                semibold: true,
                centered: false,
            },
        )?;

        // Right controls: `+1m` bump + Pause/Resume + End `×`
        let end_r = Rect::new(tc.right() - 44.0, tc.y + (tc.h - 34.0) * 0.5, 34.0, 34.0);
        draw_glass_card(dc, end_r, 17.0, hov == Some(WidgetAction::TimerReset), tok)?;
        draw_catalog_icon(
            dc,
            factory,
            "close_x",
            end_r.x + 11.5,
            end_r.y + 11.5,
            11.0,
            &fg,
        );
        hits.push(WidgetHit {
            rect: end_r,
            action: WidgetAction::TimerReset,
        });

        let pp_r = Rect::new(end_r.x - 42.0, tc.y + (tc.h - 34.0) * 0.5, 34.0, 34.0);
        let pp_bg = make_brush(
            dc,
            if hov == Some(WidgetAction::TimerToggle) {
                mix_rgba(phase_col, Rgba::new(255, 255, 255, 255), 0.14)
            } else {
                phase_col
            },
        )?;
        fill_rr(dc, pp_r, 17.0, &pp_bg);
        let pp_ink = as_brush(&make_brush(dc, on_accent_ink(phase_col))?)?;
        draw_catalog_icon(
            dc,
            factory,
            if bundle.timer.status == TimerStatus::Running {
                "transport_pause"
            } else {
                "transport_play"
            },
            pp_r.x + 10.5,
            pp_r.y + 10.5,
            13.0,
            &pp_ink,
        );
        hits.push(WidgetHit {
            rect: pp_r,
            action: WidgetAction::TimerToggle,
        });

        let bump_r = Rect::new(pp_r.x - 50.0, tc.y + (tc.h - 34.0) * 0.5, 42.0, 34.0);
        draw_glass_card(
            dc,
            bump_r,
            11.0,
            hov == Some(WidgetAction::HomeTimerBumpMin),
            tok,
        )?;
        text.draw_text(
            dc,
            "+1m",
            D2D_RECT_F {
                left: bump_r.x,
                top: bump_r.y,
                right: bump_r.right(),
                bottom: bump_r.bottom(),
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: true,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: bump_r,
            action: WidgetAction::HomeTimerBumpMin,
        });
    } else {
        // Idle: Original two-zone Focus hero card + Quick Timer presets.
        draw_glass_card(dc, tc, 18.0, false, tok)?;

        // Left hero button: Rich accent→indigo gradient `Focus 25` (`176 × 54`).
        let hero_r = Rect::new(tc.x + 9.0, tc.y + 9.0, 176.0, tc.h - 18.0);
        let hero_hov = hov == Some(WidgetAction::HomeStartFocus);
        let g_start = if hero_hov {
            mix_rgba(tok.accent, Rgba::new(255, 255, 255, 255), 0.14)
        } else {
            tok.accent
        };
        let g_end = mix_rgba(tok.accent, Rgba::new(112, 74, 240, 255), 0.52);
        fill_linear_rr(dc, hero_r, 13.0, g_start, g_end);
        let hero_rim = make_brush(
            dc,
            Rgba::new(255, 255, 255, if hero_hov { 105 } else { 58 }),
        )?;
        stroke_rr(dc, hero_r, 13.0, &hero_rim, 0.9);

        let badge = Rect::new(hero_r.x + 10.0, hero_r.y + 10.0, 34.0, 34.0);
        let bb = make_brush(dc, Rgba::new(255, 255, 255, 42))?;
        fill_rr(dc, badge, 11.0, &bb);
        let white_b = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
        let soft_w = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 205))?)?;
        draw_catalog_icon(
            dc,
            factory,
            "dnd",
            badge.x + 9.0,
            badge.y + 9.0,
            16.0,
            &white_b,
        );

        text.draw_text(
            dc,
            "Focus 25",
            D2D_RECT_F {
                left: badge.right() + 10.0,
                top: hero_r.y + 8.0,
                right: hero_r.right() - 10.0,
                bottom: hero_r.y + 29.0,
            },
            &white_b,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 15.0,
                semibold: true,
                centered: false,
            },
        )?;
        text.draw_text(
            dc,
            "Deep Focus · DND on",
            D2D_RECT_F {
                left: badge.right() + 10.0,
                top: hero_r.y + 28.0,
                right: hero_r.right() - 8.0,
                bottom: hero_r.y + 46.0,
            },
            &soft_w,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 10.5,
                semibold: false,
                centered: false,
            },
        )?;
        hits.push(WidgetHit {
            rect: hero_r,
            action: WidgetAction::HomeStartFocus,
        });

        // Right zone: `QUICK TIMER` caption + 3 sleek equal preset pills.
        let right_x = hero_r.right() + 12.0;
        let right_w = tc.right() - 10.0 - right_x;
        draw_catalog_icon(
            dc,
            factory,
            "timer",
            right_x + 1.0,
            tc.y + 11.5,
            11.5,
            &muted,
        );
        text.draw_text(
            dc,
            "QUICK TIMER",
            D2D_RECT_F {
                left: right_x + 16.0,
                top: tc.y + 9.0,
                right: right_x + right_w,
                bottom: tc.y + 25.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 9.5,
                semibold: true,
                centered: false,
            },
        )?;
        let gap = 6.0;
        let pw = (right_w - gap * 2.0) / 3.0;
        let py = tc.y + 28.0;
        let ph = 34.0;
        for (i, lbl, secs) in [(0, "5m", 5 * 60), (1, "15m", 15 * 60), (2, "45m", 45 * 60)] {
            let pr = Rect::new(right_x + i as f32 * (pw + gap), py, pw, ph);
            let act = WidgetAction::HomeStartTimer(secs);
            draw_glass_card(dc, pr, 10.5, hov == Some(act), tok)?;
            text.draw_text(
                dc,
                lbl,
                D2D_RECT_F {
                    left: pr.x,
                    top: pr.y,
                    right: pr.right(),
                    bottom: pr.bottom(),
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY,
                    semibold: true,
                    centered: true,
                },
            )?;
            hits.push(WidgetHit {
                rect: pr,
                action: act,
            });
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_stash_tab(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    area: Rect,
    bundle: &WidgetPreviewBundle,
    home: &HomePanelState,
    hov: Option<WidgetAction>,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let accent_b = as_brush(&make_brush(dc, tok.accent)?)?;
    let items = bundle.clipboard.entries();

    if items.is_empty() {
        draw_glass_card(dc, area, 16.0, false, tok)?;
        let cx = area.x + area.w * 0.5;
        let cy = area.y + area.h * 0.5 - 18.0;
        let badge = Rect::new(cx - 24.0, cy - 24.0, 48.0, 48.0);
        let bb = make_brush(dc, with_alpha(tok.accent, 0.16))?;
        fill_rr(dc, badge, 15.0, &bb);
        draw_catalog_icon(
            dc,
            factory,
            "clipboard",
            cx - 11.0,
            cy - 11.0,
            22.0,
            &accent_b,
        );
        text.draw_text(
            dc,
            "Your stash is clear",
            D2D_RECT_F {
                left: area.x + 16.0,
                top: cy + 32.0,
                right: area.right() - 16.0,
                bottom: cy + 52.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD,
                semibold: true,
                centered: true,
            },
        )?;
        text.draw_text(
            dc,
            "Screenshots, links, colors & text land here ready to drag or preview",
            D2D_RECT_F {
                left: area.x + 28.0,
                top: cy + 54.0,
                right: area.right() - 28.0,
                bottom: cy + 74.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.25,
                semibold: false,
                centered: true,
            },
        )?;
        return Ok(());
    }

    let now = now_epoch_sec();
    let viewport = Rect::new(
        area.x,
        area.y,
        area.w,
        (area.h - CLIPBOARD_FOOTER_RESERVED).max(0.0),
    );
    let scroll_limit = (clipboard_preview_height(items.len()) - viewport.h).max(0.0);
    let scroll = home.clipboard_scroll.clamp(0.0, scroll_limit);
    let first_row_hit = hits.len();

    if viewport.h > 0.0 {
        crate::render::d2d_helpers::with_axis_clip(dc, viewport, |dc| {
            for (index, entry) in items.iter().take(CLIPBOARD_PREVIEW_LIMIT).enumerate() {
                let rr = Rect::new(
                    area.x,
                    area.y + index as f32 * (ROW_H + ROW_GAP) - scroll,
                    area.w,
                    ROW_H,
                );
                if rr.bottom() <= viewport.y || rr.y >= viewport.bottom() {
                    continue;
                }
                let copy_act = WidgetAction::HomeCopyClip(entry.id);
                let prev_act = WidgetAction::HomePreviewClip(entry.id);
                let pin_act = WidgetAction::HomePinClip(entry.id);
                let del_act = WidgetAction::HomeDeleteClip(entry.id);
                let is_copied = home.is_copied(entry.id);
                let row_hov = is_clip_row_hovered(hov, entry.id);

                if is_copied {
                    let ok = Rgba::new(0x30, 0xD1, 0x58, 255);
                    let ok_bg = make_brush(dc, with_alpha(ok, 0.16))?;
                    let ok_bd = make_brush(dc, with_alpha(ok, 0.55))?;
                    fill_rr(dc, rr, 13.0, &ok_bg);
                    stroke_rr(dc, rr, 13.0, &ok_bd, 1.0);
                } else if entry.pinned {
                    fill_linear_rr(
                        dc,
                        rr,
                        13.0,
                        with_alpha(tok.accent, if row_hov { 0.16 } else { 0.10 }),
                        if tok.is_dark {
                            Rgba::new(255, 255, 255, if row_hov { 20 } else { 11 })
                        } else {
                            Rgba::new(255, 255, 255, if row_hov { 188 } else { 132 })
                        },
                    );
                    let bd = make_brush(
                        dc,
                        with_alpha(tok.accent, if row_hov { 0.44 } else { 0.25 }),
                    )?;
                    stroke_rr(dc, rr, 13.0, &bd, 0.9);
                } else {
                    draw_glass_card(dc, rr, 13.0, row_hov, tok)?;
                }

                // Subtle drag-grip dots on left edge so drag-and-drop feels tactile & discoverable.
                let grip_col = if row_hov {
                    with_alpha(tok.fg, 0.58)
                } else {
                    with_alpha(tok.fg_muted, 0.30)
                };
                draw_grip_dots(dc, rr.x + 8.5, rr.y + rr.h * 0.5, grip_col);

                // Thumbnail tile (`38×38`, `9 DIP` radius).
                let thumb = Rect::new(rr.x + 19.0, rr.y + (rr.h - 38.0) * 0.5, 38.0, 38.0);
                match entry.kind {
                    ClipboardKind::Image => {
                        let mut drawn = false;
                        if let Some(ref b) = entry.image_bytes {
                            let key = format!("home-clip-{}", entry.id);
                            if let Some(bmp) = crate::media::art::get_or_decode_bitmap(dc, &key, b)
                            {
                                crate::media::art::draw_rounded_bitmap(dc, &bmp, thumb, 9.0);
                                let rim = make_brush(dc, Rgba::new(255, 255, 255, 48))?;
                                stroke_rr(dc, thumb, 9.0, &rim, 0.85);
                                drawn = true;
                            }
                        }
                        if !drawn {
                            let pb = make_brush(dc, tok.control_bg)?;
                            fill_rr(dc, thumb, 9.0, &pb);
                            draw_catalog_icon(
                                dc,
                                factory,
                                "camera",
                                thumb.x + 11.0,
                                thumb.y + 11.0,
                                16.0,
                                &muted,
                            );
                        }
                    }
                    ClipboardKind::Color => {
                        let col = parse_hex_color(&entry.content).unwrap_or(tok.accent);
                        let cb = make_brush(dc, col)?;
                        fill_rr(dc, thumb, 9.0, &cb);
                        let rim = make_brush(dc, Rgba::new(255, 255, 255, 76))?;
                        stroke_rr(dc, thumb, 9.0, &rim, 1.0);
                    }
                    ClipboardKind::Link => {
                        let pb = make_brush(dc, with_alpha(tok.accent, 0.18))?;
                        fill_rr(dc, thumb, 9.0, &pb);
                        draw_catalog_icon(
                            dc,
                            factory,
                            "open_external",
                            thumb.x + 11.0,
                            thumb.y + 11.0,
                            16.0,
                            &accent_b,
                        );
                    }
                    ClipboardKind::Files => {
                        let pb =
                            make_brush(dc, with_alpha(Rgba::new(0xFF, 0x9F, 0x0A, 255), 0.18))?;
                        fill_rr(dc, thumb, 9.0, &pb);
                        let amber = as_brush(&make_brush(dc, Rgba::new(0xFF, 0xB3, 0x40, 255))?)?;
                        draw_catalog_icon(
                            dc,
                            factory,
                            "folder",
                            thumb.x + 11.0,
                            thumb.y + 11.0,
                            16.0,
                            &amber,
                        );
                    }
                    ClipboardKind::Text => {
                        let pb = make_brush(dc, tok.control_bg)?;
                        fill_rr(dc, thumb, 9.0, &pb);
                        text.draw_text(
                            dc,
                            "Aa",
                            D2D_RECT_F {
                                left: thumb.x,
                                top: thumb.y,
                                right: thumb.right(),
                                bottom: thumb.bottom(),
                            },
                            &fg,
                            TextStyle {
                                family: DEFAULT_FONT_FAMILY,
                                size_dip: 13.5,
                                semibold: true,
                                centered: true,
                            },
                        )?;
                    }
                }

                // Right side: when hovered, show crisp Preview / Pin / Delete pills; otherwise quiet age.
                let right_reserve = if row_hov { 94.0 } else { 44.0 };
                let title_str = if is_copied {
                    "✓ Copied to clipboard".to_owned()
                } else {
                    crate::ui::layout::elide_text(
                        &entry_title(entry),
                        if row_hov { 28 } else { 36 },
                    )
                };
                let sub_str = if is_copied {
                    "Ready to paste or drag out".to_owned()
                } else {
                    entry_subtitle(entry, now)
                };
                let title_col = if is_copied {
                    as_brush(&make_brush(dc, Rgba::new(0x30, 0xD1, 0x58, 255))?)?
                } else {
                    fg.clone()
                };
                text.draw_text(
                    dc,
                    &title_str,
                    D2D_RECT_F {
                        left: thumb.right() + 10.0,
                        top: rr.y + 8.0,
                        right: rr.right() - right_reserve,
                        bottom: rr.y + 28.0,
                    },
                    &title_col,
                    TextStyle {
                        family: DEFAULT_FONT_FAMILY,
                        size_dip: FONT_BODY + 0.25,
                        semibold: true,
                        centered: false,
                    },
                )?;
                text.draw_text(
                    dc,
                    &sub_str,
                    D2D_RECT_F {
                        left: thumb.right() + 10.0,
                        top: rr.y + 27.0,
                        right: rr.right() - right_reserve,
                        bottom: rr.y + 44.0,
                    },
                    &muted,
                    TextStyle {
                        family: DEFAULT_FONT_FAMILY,
                        size_dip: FONT_CAPTION - 0.25,
                        semibold: false,
                        centered: false,
                    },
                )?;

                // Push background row hit FIRST so inner buttons pushed AFTER win `.rev()` hit-testing!
                hits.push(WidgetHit {
                    rect: rr,
                    action: copy_act,
                });

                if row_hov {
                    let btn_y = rr.y + (rr.h - 26.0) * 0.5;
                    let del_r = Rect::new(rr.right() - 32.0, btn_y, 26.0, 26.0);
                    let pin_r = Rect::new(del_r.x - 29.0, btn_y, 26.0, 26.0);
                    let eye_r = Rect::new(pin_r.x - 29.0, btn_y, 26.0, 26.0);

                    // Preview button
                    let eye_bg = make_brush(
                        dc,
                        if hov == Some(prev_act) {
                            with_alpha(tok.accent, 0.30)
                        } else {
                            tok.control_bg
                        },
                    )?;
                    fill_rr(dc, eye_r, 8.0, &eye_bg);
                    draw_eye_icon(
                        dc,
                        factory,
                        eye_r.x + 13.0,
                        eye_r.y + 13.0,
                        6.2,
                        if hov == Some(prev_act) {
                            tok.accent
                        } else {
                            tok.fg
                        },
                    );
                    hits.push(WidgetHit {
                        rect: eye_r,
                        action: prev_act,
                    });

                    // Pin button
                    let pin_bg = make_brush(
                        dc,
                        if hov == Some(pin_act) || entry.pinned {
                            with_alpha(tok.accent, if hov == Some(pin_act) { 0.34 } else { 0.20 })
                        } else {
                            tok.control_bg
                        },
                    )?;
                    fill_rr(dc, pin_r, 8.0, &pin_bg);
                    draw_catalog_icon(
                        dc,
                        factory,
                        "pin",
                        pin_r.x + 7.0,
                        pin_r.y + 7.0,
                        12.0,
                        if entry.pinned || hov == Some(pin_act) {
                            &accent_b
                        } else {
                            &muted
                        },
                    );
                    hits.push(WidgetHit {
                        rect: pin_r,
                        action: pin_act,
                    });

                    // Delete button
                    let del_bg = make_brush(
                        dc,
                        if hov == Some(del_act) {
                            Rgba::new(0xFF, 0x45, 0x3A, 68)
                        } else {
                            tok.control_bg
                        },
                    )?;
                    fill_rr(dc, del_r, 8.0, &del_bg);
                    let del_ink = if hov == Some(del_act) {
                        as_brush(&make_brush(dc, Rgba::new(0xFF, 0x69, 0x61, 255))?)?
                    } else {
                        muted.clone()
                    };
                    draw_catalog_icon(
                        dc,
                        factory,
                        "close_x",
                        del_r.x + 8.0,
                        del_r.y + 8.0,
                        10.0,
                        &del_ink,
                    );
                    hits.push(WidgetHit {
                        rect: del_r,
                        action: del_act,
                    });
                } else if entry.pinned {
                    draw_catalog_icon(
                        dc,
                        factory,
                        "pin",
                        rr.right() - 26.0,
                        rr.y + (rr.h - 12.0) * 0.5,
                        12.0,
                        &accent_b,
                    );
                } else {
                    let age = relative_time_label(entry.created_epoch, now);
                    text.draw_text(
                        dc,
                        &age,
                        D2D_RECT_F {
                            left: rr.right() - 42.0,
                            top: rr.y,
                            right: rr.right() - 10.0,
                            bottom: rr.bottom(),
                        },
                        &muted,
                        TextStyle {
                            family: DEFAULT_FONT_FAMILY,
                            size_dip: FONT_CAPTION - 0.25,
                            semibold: false,
                            centered: true,
                        },
                    )?;
                }
            }
            Ok(())
        })?;
    }
    let mut index = first_row_hit;
    hits.retain_mut(|hit| {
        if index == 0 {
            hit.rect = hit.rect.intersect(&viewport);
            hit.rect.w > 0.0 && hit.rect.h > 0.0
        } else {
            index -= 1;
            true
        }
    });

    // Bottom footer: `Show all` · quiet drag hint · `Clear`
    let foot_y = area.bottom() - 26.0;
    let more_r = Rect::new(area.x, foot_y, 82.0, 26.0);
    if hov == Some(WidgetAction::HomeOpenAllClipboard) {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, more_r, 8.0, &hb);
    }
    text.draw_text(
        dc,
        "Show all",
        D2D_RECT_F {
            left: more_r.x,
            top: more_r.y,
            right: more_r.right(),
            bottom: more_r.bottom(),
        },
        if hov == Some(WidgetAction::HomeOpenAllClipboard) {
            &fg
        } else {
            &muted
        },
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION + 0.25,
            semibold: true,
            centered: true,
        },
    )?;
    hits.push(WidgetHit {
        rect: more_r,
        action: WidgetAction::HomeOpenAllClipboard,
    });

    text.draw_text(
        dc,
        "Click to copy · Drag out to share",
        D2D_RECT_F {
            left: more_r.right() + 4.0,
            top: foot_y,
            right: area.right() - 92.0,
            bottom: foot_y + 26.0,
        },
        &as_brush(&make_brush(dc, with_alpha(tok.fg_muted, 0.72))?)?,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 10.5,
            semibold: false,
            centered: true,
        },
    )?;

    let clr_lbl = if home.confirm_clear_stash {
        "Confirm?"
    } else {
        "Clear"
    };
    let clr_r = Rect::new(area.right() - 84.0, foot_y, 84.0, 26.0);
    if hov == Some(WidgetAction::HomeClearStash) || home.confirm_clear_stash {
        let hb = make_brush(dc, Rgba::new(0xFF, 0x45, 0x3A, 48))?;
        fill_rr(dc, clr_r, 8.0, &hb);
    }
    let clr_ink = if home.confirm_clear_stash {
        as_brush(&make_brush(dc, Rgba::new(0xFF, 0x69, 0x61, 255))?)?
    } else if hov == Some(WidgetAction::HomeClearStash) {
        fg
    } else {
        muted
    };
    text.draw_text(
        dc,
        clr_lbl,
        D2D_RECT_F {
            left: clr_r.x,
            top: clr_r.y,
            right: clr_r.right(),
            bottom: clr_r.bottom(),
        },
        &clr_ink,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION + 0.25,
            semibold: true,
            centered: true,
        },
    )?;
    hits.push(WidgetHit {
        rect: clr_r,
        action: WidgetAction::HomeClearStash,
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_clip_preview_overlay(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    area: Rect,
    entry: &ClipboardEntry,
    home: &HomePanelState,
    hov: Option<WidgetAction>,
    tok: &SemanticTokens,
    alpha: f32,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    let fg = as_brush(&make_brush(dc, with_alpha(tok.fg, alpha))?)?;
    let muted = as_brush(&make_brush(dc, with_alpha(tok.fg_muted, alpha))?)?;
    let accent_b = as_brush(&make_brush(dc, with_alpha(tok.accent, alpha))?)?;
    let is_copied = home.is_copied(entry.id);
    let now = now_epoch_sec();

    // Outer frosted glass frame.
    let card_bg = if tok.is_dark {
        Rgba::new(255, 255, 255, (16.0 * alpha) as u8)
    } else {
        Rgba::new(255, 255, 255, (186.0 * alpha) as u8)
    };
    let card_bd = if tok.is_dark {
        Rgba::new(255, 255, 255, (34.0 * alpha) as u8)
    } else {
        Rgba::new(0, 0, 0, (20.0 * alpha) as u8)
    };
    fill_rr(dc, area, 16.0, &make_brush(dc, card_bg)?);
    stroke_rr(dc, area, 16.0, &make_brush(dc, card_bd)?, 0.9);

    // Top bar: `← Back` + Metadata + Pin + Delete.
    let back_r = Rect::new(area.x + 10.0, area.y + 9.0, 68.0, 26.0);
    if hov == Some(WidgetAction::HomeClosePreview) {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, back_r, 8.0, &hb);
    }
    draw_catalog_icon(
        dc,
        factory,
        "chevron_left",
        back_r.x + 6.0,
        back_r.y + 6.5,
        13.0,
        &fg,
    );
    text.draw_text(
        dc,
        "Back",
        D2D_RECT_F {
            left: back_r.x + 20.0,
            top: back_r.y,
            right: back_r.right() - 4.0,
            bottom: back_r.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION + 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    hits.push(WidgetHit {
        rect: back_r,
        action: WidgetAction::HomeClosePreview,
    });

    let del_act = WidgetAction::HomeDeleteClip(entry.id);
    let pin_act = WidgetAction::HomePinClip(entry.id);
    let del_r = Rect::new(area.right() - 36.0, area.y + 9.0, 26.0, 26.0);
    let pin_r = Rect::new(del_r.x - 30.0, area.y + 9.0, 26.0, 26.0);

    let pin_bg = make_brush(
        dc,
        if entry.pinned || hov == Some(pin_act) {
            with_alpha(tok.accent, 0.24)
        } else {
            tok.control_bg
        },
    )?;
    fill_rr(dc, pin_r, 8.0, &pin_bg);
    draw_catalog_icon(
        dc,
        factory,
        "pin",
        pin_r.x + 7.0,
        pin_r.y + 7.0,
        12.0,
        if entry.pinned || hov == Some(pin_act) {
            &accent_b
        } else {
            &muted
        },
    );
    hits.push(WidgetHit {
        rect: pin_r,
        action: pin_act,
    });

    let del_bg = make_brush(
        dc,
        if hov == Some(del_act) {
            Rgba::new(0xFF, 0x45, 0x3A, 72)
        } else {
            tok.control_bg
        },
    )?;
    fill_rr(dc, del_r, 8.0, &del_bg);
    draw_catalog_icon(
        dc,
        factory,
        "trash",
        del_r.x + 6.5,
        del_r.y + 6.5,
        13.0,
        &muted,
    );
    hits.push(WidgetHit {
        rect: del_r,
        action: del_act,
    });

    let meta = entry_subtitle(entry, now);
    text.draw_text(
        dc,
        &crate::ui::layout::elide_text(&meta, 34),
        D2D_RECT_F {
            left: back_r.right() + 6.0,
            top: area.y + 9.0,
            right: pin_r.x - 8.0,
            bottom: area.y + 35.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.25,
            semibold: false,
            centered: true,
        },
    )?;

    // Center preview stage (draggable straight out into other apps!).
    let stage = Rect::new(area.x + 12.0, area.y + 42.0, area.w - 24.0, area.h - 94.0);
    let stage_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(0, 0, 0, (78.0 * alpha) as u8)
        } else {
            Rgba::new(0, 0, 0, (16.0 * alpha) as u8)
        },
    )?;
    fill_rr(dc, stage, 12.0, &stage_bg);
    let stage_bd = make_brush(
        dc,
        Rgba::new(255, 255, 255, if tok.is_dark { 18 } else { 42 }),
    )?;
    stroke_rr(dc, stage, 12.0, &stage_bd, 0.8);

    match entry.kind {
        ClipboardKind::Image => {
            if let Some(ref b) = entry.image_bytes {
                let key = format!("home-clip-{}", entry.id);
                if let Some(bmp) = crate::media::art::get_or_decode_bitmap(dc, &key, b) {
                    let inner =
                        Rect::new(stage.x + 6.0, stage.y + 6.0, stage.w - 12.0, stage.h - 12.0);
                    if let Some(drawn) =
                        draw_rounded_bitmap_fit(dc, factory, &bmp, inner, 8.0, alpha)
                    {
                        let rim = make_brush(dc, Rgba::new(255, 255, 255, (42.0 * alpha) as u8))?;
                        stroke_rr(dc, drawn, 8.0, &rim, 0.9);
                    }
                }
            }
        }
        ClipboardKind::Color => {
            let col = parse_hex_color(&entry.content).unwrap_or(tok.accent);
            let inner = Rect::new(
                stage.x + 12.0,
                stage.y + 12.0,
                stage.w - 24.0,
                stage.h - 24.0,
            );
            fill_rr(dc, inner, 12.0, &make_brush(dc, with_alpha(col, alpha))?);
            let ink = as_brush(&make_brush(dc, on_accent_ink(col))?)?;
            text.draw_text(
                dc,
                &entry.content.trim().to_uppercase(),
                D2D_RECT_F {
                    left: inner.x,
                    top: inner.y + inner.h * 0.5 - 20.0,
                    right: inner.right(),
                    bottom: inner.y + inner.h * 0.5 + 8.0,
                },
                &ink,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: 24.0,
                    semibold: true,
                    centered: true,
                },
            )?;
            text.draw_text(
                dc,
                &format!("RGB({}, {}, {})", col.r, col.g, col.b),
                D2D_RECT_F {
                    left: inner.x,
                    top: inner.y + inner.h * 0.5 + 10.0,
                    right: inner.right(),
                    bottom: inner.y + inner.h * 0.5 + 30.0,
                },
                &ink,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY,
                    semibold: false,
                    centered: true,
                },
            )?;
        }
        ClipboardKind::Files => {
            let mut fy = stage.y + 12.0;
            for fp in entry.file_paths.iter().take(6) {
                text.draw_text(
                    dc,
                    &crate::ui::layout::elide_text(fp, 54),
                    D2D_RECT_F {
                        left: stage.x + 14.0,
                        top: fy,
                        right: stage.right() - 14.0,
                        bottom: fy + 22.0,
                    },
                    &fg,
                    TextStyle {
                        family: DEFAULT_FONT_FAMILY,
                        size_dip: FONT_BODY,
                        semibold: false,
                        centered: false,
                    },
                )?;
                fy += 24.0;
            }
        }
        ClipboardKind::Link | ClipboardKind::Text => {
            let lines: Vec<String> = entry
                .content
                .lines()
                .take(7)
                .map(|l| crate::ui::layout::elide_text(l, 58))
                .collect();
            let mut ly = stage.y + 12.0;
            for line in lines {
                if ly + 20.0 > stage.bottom() - 6.0 {
                    break;
                }
                text.draw_text(
                    dc,
                    &line,
                    D2D_RECT_F {
                        left: stage.x + 14.0,
                        top: ly,
                        right: stage.right() - 14.0,
                        bottom: ly + 20.0,
                    },
                    if entry.kind == ClipboardKind::Link {
                        &accent_b
                    } else {
                        &fg
                    },
                    TextStyle {
                        family: DEFAULT_FONT_FAMILY,
                        size_dip: FONT_BODY,
                        semibold: false,
                        centered: false,
                    },
                )?;
                ly += 21.0;
            }
        }
    }
    // Dragging the preview canvas itself drags the item straight out to another app!
    hits.push(WidgetHit {
        rect: stage,
        action: WidgetAction::HomeDragClip(entry.id),
    });

    // Bottom action bar: `Copy` (primary accent) | `Drag out` | `Open`.
    let by = area.bottom() - 42.0;
    let bh = 32.0;
    let gap = 8.0;
    let has_open = matches!(
        entry.kind,
        ClipboardKind::Image | ClipboardKind::Files | ClipboardKind::Link
    );
    let btn_count = if has_open { 3.0 } else { 2.0 };
    let bw = (area.w - 24.0 - gap * (btn_count - 1.0)) / btn_count;

    let copy_r = Rect::new(area.x + 12.0, by, bw, bh);
    let copy_act = WidgetAction::HomeCopyClip(entry.id);
    let copy_col = if is_copied {
        Rgba::new(0x30, 0xD1, 0x58, 255)
    } else if hov == Some(copy_act) {
        mix_rgba(tok.accent, Rgba::new(255, 255, 255, 255), 0.12)
    } else {
        tok.accent
    };
    fill_rr(
        dc,
        copy_r,
        10.0,
        &make_brush(dc, with_alpha(copy_col, alpha))?,
    );
    let copy_ink = as_brush(&make_brush(dc, on_accent_ink(copy_col))?)?;
    text.draw_text(
        dc,
        if is_copied { "✓ Copied!" } else { "Copy" },
        D2D_RECT_F {
            left: copy_r.x,
            top: copy_r.y,
            right: copy_r.right(),
            bottom: copy_r.bottom(),
        },
        &copy_ink,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: true,
            centered: true,
        },
    )?;
    hits.push(WidgetHit {
        rect: copy_r,
        action: copy_act,
    });

    let drag_r = Rect::new(copy_r.right() + gap, by, bw, bh);
    let drag_act = WidgetAction::HomeDragClip(entry.id);
    draw_glass_card(dc, drag_r, 10.0, hov == Some(drag_act), tok)?;
    text.draw_text(
        dc,
        "Drag out",
        D2D_RECT_F {
            left: drag_r.x,
            top: drag_r.y,
            right: drag_r.right(),
            bottom: drag_r.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: true,
            centered: true,
        },
    )?;
    hits.push(WidgetHit {
        rect: drag_r,
        action: drag_act,
    });

    if has_open {
        let open_r = Rect::new(drag_r.right() + gap, by, bw, bh);
        let open_act = WidgetAction::HomeOpenClip(entry.id);
        draw_glass_card(dc, open_r, 10.0, hov == Some(open_act), tok)?;
        text.draw_text(
            dc,
            "Open",
            D2D_RECT_F {
                left: open_r.x,
                top: open_r.y,
                right: open_r.right(),
                bottom: open_r.bottom(),
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: true,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: open_r,
            action: open_act,
        });
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_todo_tab(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    area: Rect,
    bundle: &WidgetPreviewBundle,
    home: &HomePanelState,
    hov: Option<WidgetAction>,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let accent_b = as_brush(&make_brush(dc, tok.accent)?)?;
    let input_h = 42.0;
    let total = bundle.todos.items.len();
    let pending = bundle.todos.pending_count();
    let done = bundle.todos.done_count();

    // Top mini summary strip when items exist (`N left` + subtle progress bar + `Clear done`).
    let mut list_y = area.y;
    if total > 0 {
        let meta_h = 26.0;
        let dot_col = if pending == 0 {
            Rgba::new(0x30, 0xD1, 0x58, 255)
        } else {
            tok.accent
        };
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: area.x + 6.0,
                        Y: list_y + meta_h * 0.5,
                    },
                    radiusX: 3.5,
                    radiusY: 3.5,
                },
                &make_brush(dc, dot_col)?,
            );
        }
        let status_lbl = if pending == 0 {
            "All tasks completed!".to_owned()
        } else if pending == 1 {
            "1 task left".to_owned()
        } else {
            format!("{pending} tasks left")
        };
        text.draw_text(
            dc,
            &status_lbl,
            D2D_RECT_F {
                left: area.x + 16.0,
                top: list_y,
                right: area.x + 160.0,
                bottom: list_y + meta_h,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.25,
                semibold: true,
                centered: false,
            },
        )?;
        // Compact horizontal progress bar.
        let bar_w = 88.0;
        let bar_x = if done > 0 {
            area.right() - 88.0 - bar_w - 10.0
        } else {
            area.right() - bar_w
        };
        let bar_r = Rect::new(bar_x, list_y + (meta_h - 5.0) * 0.5, bar_w, 5.0);
        fill_rr(dc, bar_r, 2.5, &make_brush(dc, tok.control_bg)?);
        let ratio = (done as f32 / total as f32).clamp(0.0, 1.0);
        if ratio > 0.01 {
            let fill_r = Rect::new(bar_r.x, bar_r.y, (bar_r.w * ratio).max(5.0), bar_r.h);
            fill_rr(dc, fill_r, 2.5, &make_brush(dc, dot_col)?);
        }
        if done > 0 {
            let clr_r = Rect::new(area.right() - 82.0, list_y + 1.0, 82.0, 24.0);
            let act = WidgetAction::HomeClearDoneTodos;
            if hov == Some(act) {
                fill_rr(dc, clr_r, 8.0, &make_brush(dc, tok.control_hover)?);
            }
            text.draw_text(
                dc,
                &format!("Clear done ({done})"),
                D2D_RECT_F {
                    left: clr_r.x,
                    top: clr_r.y,
                    right: clr_r.right(),
                    bottom: clr_r.bottom(),
                },
                if hov == Some(act) { &fg } else { &muted },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: 10.5,
                    semibold: true,
                    centered: true,
                },
            )?;
            hits.push(WidgetHit {
                rect: clr_r,
                action: act,
            });
        }
        list_y += meta_h + 6.0;
    }

    let list_h = (area.bottom() - input_h - 10.0 - list_y).max(58.0);
    if bundle.todos.items.is_empty() {
        let empty = Rect::new(area.x, list_y, area.w, list_h);
        draw_glass_card(dc, empty, 16.0, false, tok)?;
        let cx = empty.x + empty.w * 0.5;
        let cy = empty.y + empty.h * 0.5 - 16.0;
        let badge = Rect::new(cx - 22.0, cy - 22.0, 44.0, 44.0);
        fill_rr(
            dc,
            badge,
            14.0,
            &make_brush(dc, with_alpha(tok.accent, 0.16))?,
        );
        draw_catalog_icon(dc, factory, "check", cx - 10.0, cy - 10.0, 20.0, &accent_b);
        text.draw_text(
            dc,
            "Clear head, fresh list",
            D2D_RECT_F {
                left: empty.x + 16.0,
                top: cy + 30.0,
                right: empty.right() - 16.0,
                bottom: cy + 50.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD,
                semibold: true,
                centered: true,
            },
        )?;
        text.draw_text(
            dc,
            "Type a task below and press Enter to add it",
            D2D_RECT_F {
                left: empty.x + 16.0,
                top: cy + 52.0,
                right: empty.right() - 16.0,
                bottom: cy + 70.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.25,
                semibold: false,
                centered: true,
            },
        )?;
    } else {
        let row_h = 42.0;
        let gap = 5.0;
        let max_rows = (list_h / (row_h + gap)).floor().max(1.0) as usize;
        let mut y = list_y;
        for item in bundle.todos.items.iter().take(max_rows) {
            let rr = Rect::new(area.x, y, area.w, row_h);
            let tog_act = WidgetAction::HomeTodoToggle(item.id);
            let del_act = WidgetAction::HomeTodoDelete(item.id);
            let row_hov = hov == Some(tog_act) || hov == Some(del_act);
            if item.done {
                let bg = if tok.is_dark {
                    Rgba::new(255, 255, 255, if row_hov { 14 } else { 7 })
                } else {
                    Rgba::new(255, 255, 255, if row_hov { 132 } else { 88 })
                };
                let bd = if tok.is_dark {
                    Rgba::new(255, 255, 255, 14)
                } else {
                    Rgba::new(0, 0, 0, 12)
                };
                fill_rr(dc, rr, 12.0, &make_brush(dc, bg)?);
                stroke_rr(dc, rr, 12.0, &make_brush(dc, bd)?, 0.8);
            } else {
                draw_glass_card(dc, rr, 12.0, row_hov, tok)?;
            }

            // Crisp circular checkbox.
            let cb_r = Rect::new(rr.x + 12.0, rr.y + (rr.h - 20.0) * 0.5, 20.0, 20.0);
            if item.done {
                fill_rr(dc, cb_r, 10.0, &make_brush(dc, tok.accent)?);
                let ink = as_brush(&make_brush(dc, on_accent_ink(tok.accent))?)?;
                draw_catalog_icon(dc, factory, "check", cb_r.x + 4.5, cb_r.y + 4.5, 11.0, &ink);
            } else {
                let ring_col = if row_hov {
                    tok.accent
                } else {
                    with_alpha(tok.fg_muted, 0.72)
                };
                stroke_rr(dc, cb_r, 10.0, &make_brush(dc, ring_col)?, 1.5);
            }

            let shown = crate::ui::layout::elide_text(&item.text, 44);
            let txt_style = TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY + 0.5,
                semibold: !item.done,
                centered: false,
            };
            let text_left = cb_r.right() + 11.0;
            let text_right = rr.right() - 36.0;
            let txt_ink = if item.done {
                as_brush(&make_brush(dc, with_alpha(tok.fg_muted, 0.76))?)?
            } else {
                fg.clone()
            };
            text.draw_text(
                dc,
                &shown,
                D2D_RECT_F {
                    left: text_left,
                    top: rr.y,
                    right: text_right,
                    bottom: rr.bottom(),
                },
                &txt_ink,
                txt_style,
            )?;
            // Actual drawn strikethrough across completed task text.
            if item.done {
                let tw = text
                    .measure_width(&shown, txt_style)
                    .min((text_right - text_left).max(0.0));
                if tw > 1.0 {
                    let sy = rr.y + rr.h * 0.5 + 0.5;
                    let sb = make_brush(dc, with_alpha(tok.fg_muted, 0.72))?;
                    unsafe {
                        dc.DrawLine(
                            Vector2 {
                                X: text_left,
                                Y: sy,
                            },
                            Vector2 {
                                X: text_left + tw,
                                Y: sy,
                            },
                            &sb,
                            1.25,
                            None,
                        );
                    }
                }
            }

            // Push row toggle hit FIRST so delete button pushed AFTER always wins `.rev()`!
            hits.push(WidgetHit {
                rect: rr,
                action: tog_act,
            });

            if row_hov {
                let del_r = Rect::new(rr.right() - 32.0, rr.y + (rr.h - 24.0) * 0.5, 24.0, 24.0);
                if hov == Some(del_act) {
                    fill_rr(
                        dc,
                        del_r,
                        8.0,
                        &make_brush(dc, Rgba::new(0xFF, 0x45, 0x3A, 68))?,
                    );
                }
                let del_ink = if hov == Some(del_act) {
                    as_brush(&make_brush(dc, Rgba::new(0xFF, 0x69, 0x61, 255))?)?
                } else {
                    muted.clone()
                };
                draw_catalog_icon(
                    dc,
                    factory,
                    "close_x",
                    del_r.x + 7.0,
                    del_r.y + 7.0,
                    10.0,
                    &del_ink,
                );
                hits.push(WidgetHit {
                    rect: del_r,
                    action: del_act,
                });
            }
            y += row_h + gap;
        }
    }

    // Bottom modern composer bar with blinking caret + `IBeam` cursor + inline `Add` pill button.
    let field_r = Rect::new(area.x, area.bottom() - input_h, area.w, input_h);
    let flash = home.todo_add_flash.clamp(0.0, 1.0);
    if home.todo_focused {
        let glow_r = Rect::new(
            field_r.x - 1.5,
            field_r.y - 1.5,
            field_r.w + 3.0,
            field_r.h + 3.0,
        );
        stroke_rr(
            dc,
            glow_r,
            14.5,
            &make_brush(dc, with_alpha(tok.accent, 0.28 + flash * 0.35))?,
            2.2,
        );
    }
    let fbg = make_brush(
        dc,
        if home.todo_focused {
            if tok.is_dark {
                Rgba::new(255, 255, 255, 24)
            } else {
                Rgba::new(255, 255, 255, 235)
            }
        } else if tok.is_dark {
            Rgba::new(255, 255, 255, 13)
        } else {
            Rgba::new(255, 255, 255, 148)
        },
    )?;
    let fbd = make_brush(
        dc,
        if home.todo_focused {
            tok.accent
        } else {
            tok.border_subtle
        },
    )?;
    fill_rr(dc, field_r, 13.0, &fbg);
    stroke_rr(
        dc,
        field_r,
        13.0,
        &fbd,
        if home.todo_focused { 1.3 } else { 0.85 },
    );

    let add_r = Rect::new(
        field_r.right() - 68.0,
        field_r.y + 6.0,
        62.0,
        field_r.h - 12.0,
    );
    let has_text = !home.todo_draft.trim().is_empty();
    let input_style = TextStyle {
        family: DEFAULT_FONT_FAMILY,
        size_dip: FONT_BODY + 0.5,
        semibold: false,
        centered: false,
    };
    let text_left = field_r.x + 14.0;
    let text_right = add_r.x - 10.0;
    let shown = if home.todo_draft.is_empty() {
        "Add a new task…"
    } else {
        home.todo_draft.as_str()
    };
    text.draw_text(
        dc,
        shown,
        D2D_RECT_F {
            left: text_left,
            top: field_r.y,
            right: text_right,
            bottom: field_r.bottom(),
        },
        if home.todo_draft.is_empty() {
            &muted
        } else {
            &fg
        },
        input_style,
    )?;

    // Crisp animated blinking vertical caret.
    if home.caret_visible() {
        let caret_offset = if home.todo_draft.is_empty() {
            0.0
        } else {
            text.measure_width(&home.todo_draft, input_style)
                .min((text_right - text_left).max(0.0))
        };
        let cx = text_left + caret_offset + 1.0;
        let cb = make_brush(dc, tok.accent)?;
        unsafe {
            dc.DrawLine(
                Vector2 {
                    X: cx,
                    Y: field_r.y + 11.0,
                },
                Vector2 {
                    X: cx,
                    Y: field_r.bottom() - 11.0,
                },
                &cb,
                1.6,
                None,
            );
        }
    }

    // Push field hit FIRST (gives `IBeam`), then `Add` pill AFTER (gives `Hand`).
    hits.push(WidgetHit {
        rect: field_r,
        action: WidgetAction::HomeFocusTodoInput,
    });

    let add_act = WidgetAction::HomeAddTodoSubmit;
    let add_col = if has_text {
        if hov == Some(add_act) {
            mix_rgba(tok.accent, Rgba::new(255, 255, 255, 255), 0.14)
        } else {
            tok.accent
        }
    } else if hov == Some(add_act) {
        tok.control_hover
    } else {
        tok.control_bg
    };
    fill_rr(dc, add_r, 9.0, &make_brush(dc, add_col)?);
    let add_ink_col = if has_text {
        on_accent_ink(add_col)
    } else {
        tok.fg_muted
    };
    draw_plus_icon(
        dc,
        factory,
        add_r.x + 14.0,
        add_r.y + add_r.h * 0.5,
        4.5,
        add_ink_col,
    );
    text.draw_text(
        dc,
        "Add",
        D2D_RECT_F {
            left: add_r.x + 22.0,
            top: add_r.y,
            right: add_r.right() - 6.0,
            bottom: add_r.bottom(),
        },
        &as_brush(&make_brush(dc, add_ink_col)?)?,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION + 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    hits.push(WidgetHit {
        rect: add_r,
        action: add_act,
    });
    Ok(())
}
