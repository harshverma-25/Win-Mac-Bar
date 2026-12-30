//! Floating top-edge **macOS-style frosted glass Notification Toast Banner** (`360 × 84 DIP`, `r = 18`).
//! Adapts to WinBar's live theme & acrylic blur glass: translucent glass card with crisp specular
//! rim, macOS squircle app icon (`38×38`, `r = 10`), clean 3-line hierarchy, subtle glass
//! `Reply`/`Open` pill, hover `×` dismiss, and faint bottom countdown strip.

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, ID2D1DeviceContext, ID2D1Factory1};
use windows_numerics::Vector2;

use crate::error::Result;
use crate::render::glass::Rgba;
use crate::render::text::{TextRenderer, TextStyle};
use crate::theme::tokens::SemanticTokens;
use crate::theme::{DEFAULT_FONT_FAMILY, FONT_CAPTION};
use crate::ui::Rect;
use crate::ui::controls::{as_brush, fill_rr, make_brush, stroke_rr};
use crate::widgets::notifications::NotificationItem;
use crate::widgets::render::timer_icons;

pub const TOAST_W_DIP: f32 = 360.0;
pub const TOAST_H_DIP: f32 = 84.0;
pub const TOAST_RADIUS_DIP: f32 = 18.0;

/// Returns the `×` dismiss hit rect in local toast DIP coordinates.
pub fn toast_dismiss_rect() -> Rect {
    Rect::new(TOAST_W_DIP - 26.0, 8.0, 18.0, 18.0)
}

/// Shared macOS-style squircle app icon (`r = size * 0.26`) used by both the Notification Center
/// and the floating Toast Banner:
/// - **Chat / WhatsApp:** `#25D366` green squircle with crisp white speech bubble.
/// - **Code / Antigravity / VS Code:** `#3B6CB7` blue squircle with crisp white `</>` glyph.
/// - **Snipping Tool / Screenshot:** `#6C728F` slate squircle with crisp white capture brackets.
/// - **Other apps:** Soft app-accent tinted squircle with crisp bold initial.
#[allow(clippy::too_many_arguments)]
pub fn draw_macos_app_squircle(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    item: &NotificationItem,
    rect: Rect,
    _is_dark: bool,
) -> Result<()> {
    let r = rect.w * 0.27;
    // Prefer the sending app's actual Windows icon when available.
    if let Some(bytes) = item.icon_bytes.as_ref() {
        let key = format!("notif_icon_{}", item.app_id);
        if let Some(bmp) = crate::media::art::get_or_decode_bitmap(dc, &key, bytes) {
            crate::media::art::draw_rounded_bitmap(dc, &bmp, rect, r);
            let rim = make_brush(dc, Rgba::new(255, 255, 255, 42))?;
            stroke_rr(dc, rect, r, &rim, 0.75);
            return Ok(());
        }
    }
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;
    let rss = timer_icons::make_round_stroke(factory);
    let white = make_brush(dc, Rgba::new(255, 255, 255, 255))?;
    let white_b = as_brush(&white)?;

    let app_l = item.app_name.to_ascii_lowercase();
    let is_snip = app_l.contains("snipping") || app_l.contains("screenshot");

    if item.is_chat_style() {
        let bg = make_brush(dc, Rgba::new(0x25, 0xD3, 0x66, 245))?;
        let rim = make_brush(dc, Rgba::new(255, 255, 255, 58))?;
        fill_rr(dc, rect, r, &bg);
        stroke_rr(dc, rect, r, &rim, 0.75);
        let br = rect.w * 0.24;
        unsafe {
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy - 0.6 },
                    radiusX: br,
                    radiusY: br * 0.90,
                },
                &white,
                1.9,
                rss.as_ref(),
            );
            dc.DrawLine(
                Vector2 {
                    X: cx - br * 0.55,
                    Y: cy + br * 0.66,
                },
                Vector2 {
                    X: cx - br * 0.94,
                    Y: cy + br * 1.04,
                },
                &white,
                1.9,
                rss.as_ref(),
            );
            dc.DrawLine(
                Vector2 {
                    X: cx - br * 0.94,
                    Y: cy + br * 1.04,
                },
                Vector2 {
                    X: cx - br * 0.14,
                    Y: cy + br * 0.84,
                },
                &white,
                1.9,
                rss.as_ref(),
            );
        }
        return Ok(());
    }

    if item.is_done_style() || app_l.contains("visual studio") || app_l.contains("antigravity") {
        let bg = make_brush(dc, Rgba::new(0x3B, 0x6C, 0xB7, 242))?;
        let rim = make_brush(dc, Rgba::new(255, 255, 255, 52))?;
        fill_rr(dc, rect, r, &bg);
        stroke_rr(dc, rect, r, &rim, 0.75);
        // Crisp `</>` vector glyph.
        let s = rect.w / 38.0;
        unsafe {
            // `<`
            dc.DrawLine(
                Vector2 {
                    X: cx - 5.2 * s,
                    Y: cy - 4.2 * s,
                },
                Vector2 {
                    X: cx - 9.4 * s,
                    Y: cy,
                },
                &white,
                1.9 * s,
                rss.as_ref(),
            );
            dc.DrawLine(
                Vector2 {
                    X: cx - 9.4 * s,
                    Y: cy,
                },
                Vector2 {
                    X: cx - 5.2 * s,
                    Y: cy + 4.2 * s,
                },
                &white,
                1.9 * s,
                rss.as_ref(),
            );
            // `/`
            dc.DrawLine(
                Vector2 {
                    X: cx + 1.8 * s,
                    Y: cy - 5.6 * s,
                },
                Vector2 {
                    X: cx - 1.8 * s,
                    Y: cy + 5.6 * s,
                },
                &white,
                1.8 * s,
                rss.as_ref(),
            );
            // `>`
            dc.DrawLine(
                Vector2 {
                    X: cx + 5.2 * s,
                    Y: cy - 4.2 * s,
                },
                Vector2 {
                    X: cx + 9.4 * s,
                    Y: cy,
                },
                &white,
                1.9 * s,
                rss.as_ref(),
            );
            dc.DrawLine(
                Vector2 {
                    X: cx + 9.4 * s,
                    Y: cy,
                },
                Vector2 {
                    X: cx + 5.2 * s,
                    Y: cy + 4.2 * s,
                },
                &white,
                1.9 * s,
                rss.as_ref(),
            );
        }
        return Ok(());
    }

    if is_snip {
        let bg = make_brush(dc, Rgba::new(0x6C, 0x72, 0x8F, 240))?;
        let rim = make_brush(dc, Rgba::new(255, 255, 255, 52))?;
        fill_rr(dc, rect, r, &bg);
        stroke_rr(dc, rect, r, &rim, 0.75);
        let s = rect.w / 38.0;
        let o = 7.2 * s;
        let l = 3.6 * s;
        unsafe {
            // Top-left bracket
            dc.DrawLine(
                Vector2 {
                    X: cx - o,
                    Y: cy - o + l,
                },
                Vector2 {
                    X: cx - o,
                    Y: cy - o,
                },
                &white,
                1.8 * s,
                rss.as_ref(),
            );
            dc.DrawLine(
                Vector2 {
                    X: cx - o,
                    Y: cy - o,
                },
                Vector2 {
                    X: cx - o + l,
                    Y: cy - o,
                },
                &white,
                1.8 * s,
                rss.as_ref(),
            );
            // Top-right bracket
            dc.DrawLine(
                Vector2 {
                    X: cx + o - l,
                    Y: cy - o,
                },
                Vector2 {
                    X: cx + o,
                    Y: cy - o,
                },
                &white,
                1.8 * s,
                rss.as_ref(),
            );
            dc.DrawLine(
                Vector2 {
                    X: cx + o,
                    Y: cy - o,
                },
                Vector2 {
                    X: cx + o,
                    Y: cy - o + l,
                },
                &white,
                1.8 * s,
                rss.as_ref(),
            );
            // Bottom-left bracket
            dc.DrawLine(
                Vector2 {
                    X: cx - o,
                    Y: cy + o - l,
                },
                Vector2 {
                    X: cx - o,
                    Y: cy + o,
                },
                &white,
                1.8 * s,
                rss.as_ref(),
            );
            dc.DrawLine(
                Vector2 {
                    X: cx - o,
                    Y: cy + o,
                },
                Vector2 {
                    X: cx - o + l,
                    Y: cy + o,
                },
                &white,
                1.8 * s,
                rss.as_ref(),
            );
            // Bottom-right bracket
            dc.DrawLine(
                Vector2 {
                    X: cx + o - l,
                    Y: cy + o,
                },
                Vector2 {
                    X: cx + o,
                    Y: cy + o,
                },
                &white,
                1.8 * s,
                rss.as_ref(),
            );
            dc.DrawLine(
                Vector2 {
                    X: cx + o,
                    Y: cy + o - l,
                },
                Vector2 {
                    X: cx + o,
                    Y: cy + o,
                },
                &white,
                1.8 * s,
                rss.as_ref(),
            );
            // Center focus ring
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: 3.1 * s,
                    radiusY: 3.1 * s,
                },
                &white,
                1.7 * s,
                None,
            );
        }
        return Ok(());
    }

    let ac = item.accent_color();
    let bg = make_brush(dc, Rgba::new(ac.r, ac.g, ac.b, 225))?;
    let rim = make_brush(dc, Rgba::new(255, 255, 255, 52))?;
    fill_rr(dc, rect, r, &bg);
    stroke_rr(dc, rect, r, &rim, 0.75);
    text.draw_text(
        dc,
        &item.initial(),
        D2D_RECT_F {
            left: rect.x,
            top: rect.y,
            right: rect.right(),
            bottom: rect.bottom(),
        },
        &white_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: (rect.w * 0.42).clamp(13.0, 18.0),
            semibold: true,
            centered: true,
        },
    )
}

/// Draws the macOS-style frosted glass floating notification toast banner (`360 × 84 DIP`).
#[allow(clippy::too_many_arguments)]
pub fn draw_toast_banner(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    item: &NotificationItem,
    progress: f32,
    _enter_t: f32,
    hovered: bool,
    x_hovered: bool,
    tok: &SemanticTokens,
) -> Result<()> {
    let w = TOAST_W_DIP;
    let h = TOAST_H_DIP;
    let r = TOAST_RADIUS_DIP;

    // Translucent frosted tint lets the live desktop acrylic blur shine through.
    let card_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, if hovered { 34 } else { 22 })
        } else {
            Rgba::new(255, 255, 255, if hovered { 196 } else { 172 })
        },
    )?;
    let rim = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, if hovered { 68 } else { 44 })
        } else {
            Rgba::new(0, 0, 0, if hovered { 32 } else { 20 })
        },
    )?;
    fill_rr(dc, Rect::new(0.5, 0.5, w - 1.0, h - 1.0), r, &card_bg);
    stroke_rr(dc, Rect::new(0.5, 0.5, w - 1.0, h - 1.0), r, &rim, 0.9);

    // macOS squircle icon on the left (`38x38`, `r=10`).
    let icon_r = Rect::new(14.0, 14.0, 38.0, 38.0);
    draw_macos_app_squircle(dc, factory, text, item, icon_r, tok.is_dark)?;

    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let dim = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let tx = icon_r.right() + 12.0;
    let right_pad = if hovered { 32.0 } else { 14.0 };

    // Top row: App name + "now"
    text.draw_text(
        dc,
        &item.app_name,
        D2D_RECT_F {
            left: tx,
            top: 11.0,
            right: w - right_pad - 34.0,
            bottom: 26.0,
        },
        &dim,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 11.5,
            semibold: false,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        "now",
        D2D_RECT_F {
            left: w - right_pad - 32.0,
            top: 11.0,
            right: w - right_pad,
            bottom: 26.0,
        },
        &dim,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 11.5,
            semibold: false,
            centered: true,
        },
    )?;

    // Title + body
    let title_str = if item.title.is_empty() {
        &item.app_name
    } else {
        &item.title
    };
    text.draw_text(
        dc,
        title_str,
        D2D_RECT_F {
            left: tx,
            top: 27.0,
            right: w - 14.0,
            bottom: 46.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 14.0,
            semibold: true,
            centered: false,
        },
    )?;
    let body_str = if item.body.is_empty() && item.is_chat_style() {
        "Message preview unavailable."
    } else {
        item.body.as_str()
    };
    if !body_str.is_empty() {
        text.draw_text(
            dc,
            body_str,
            D2D_RECT_F {
                left: tx,
                top: 47.0,
                right: w - 14.0,
                bottom: h - 14.0,
            },
            &dim,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: false,
            },
        )?;
    }

    // Hover × dismiss pill.
    if hovered {
        let xr = toast_dismiss_rect();
        let xb = make_brush(
            dc,
            if x_hovered {
                Rgba::new(0xF8, 0x71, 0x71, 70)
            } else if tok.is_dark {
                Rgba::new(255, 255, 255, 32)
            } else {
                Rgba::new(0, 0, 0, 22)
            },
        )?;
        fill_rr(dc, xr, 9.0, &xb);
        let xc = make_brush(
            dc,
            if x_hovered {
                Rgba::new(0xF8, 0x71, 0x71, 255)
            } else {
                tok.fg_muted
            },
        )?;
        let rss = timer_icons::make_round_stroke(factory);
        let cx = xr.x + xr.w * 0.5;
        let cy = xr.y + xr.h * 0.5;
        unsafe {
            dc.DrawLine(
                Vector2 {
                    X: cx - 3.0,
                    Y: cy - 3.0,
                },
                Vector2 {
                    X: cx + 3.0,
                    Y: cy + 3.0,
                },
                &xc,
                1.35,
                rss.as_ref(),
            );
            dc.DrawLine(
                Vector2 {
                    X: cx + 3.0,
                    Y: cy - 3.0,
                },
                Vector2 {
                    X: cx - 3.0,
                    Y: cy + 3.0,
                },
                &xc,
                1.35,
                rss.as_ref(),
            );
        }
    }

    // Faint bottom auto-dismiss countdown strip.
    let p = progress.clamp(0.0, 1.0);
    if p > 0.01 {
        let track_w = w - r * 2.0;
        let pb = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, 95)
            } else {
                Rgba::new(0, 0, 0, 70)
            },
        )?;
        fill_rr(dc, Rect::new(r, h - 3.5, track_w * p, 2.0), 1.0, &pb);
    }

    Ok(())
}
