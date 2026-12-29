//! **Clipboard** popup renderer (DPAPI-encrypted history, tabs, search, cards).

use super::*;

/// Computes exact `(x, w)` geometry of each Clipboard filter pill (shared by render & anim).
pub fn clipboard_tab_rect(flt: crate::widgets::clipboard::ClipboardFilter) -> (f32, f32) {
    use crate::widgets::clipboard::ClipboardFilter;
    let mut tx = 14.0;
    for &f in ClipboardFilter::ALL {
        let tw = (f.label().len() as f32 * 6.8 + 20.0).max(40.0);
        if f == flt {
            return (tx, tw);
        }
        tx += tw + 4.0;
    }
    (14.0, 40.0)
}

/// Computes maximum horizontal scroll offset for the Clipboard gallery (`660 DIP` width).
pub fn clipboard_max_scroll(item_count: usize, lw: f32) -> f32 {
    let pad = 14.0;
    let card_w = 152.0;
    let card_gap = 10.0;
    ((item_count as f32 * (card_w + card_gap) - card_gap) - (lw - pad * 2.0)).max(0.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_clipboard(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    _lh: f32,
    clip: &ClipboardHistory,
    ui: &ClipboardUiState,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    use super::clipboard_icons::{
        draw_color_dot_icon, draw_doc_icon, draw_image_icon, draw_link_icon, draw_pause_icon,
        draw_play_icon, draw_pushpin_icon, draw_trash_icon,
    };
    use crate::widgets::clipboard::{
        ClipboardFilter, ClipboardKind, now_epoch_sec, parse_hex_color, relative_time_label,
    };

    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let accent_b = as_brush(&make_brush(dc, tok.accent)?)?;
    let pad = 14.0;
    let ty = 12.0;
    let th = 26.0;
    let red_col = Rgba::new(0xF8, 0x71, 0x71, 255);
    let amber_col = Rgba::new(0xF5, 0x9E, 0x0B, 255);

    // 1. Sliding frosted active tab pill behind [All | Text | Links | Images | Files].
    let slide_x = if ui.anim.tab_seeded {
        ui.anim.tab_x
    } else {
        clipboard_tab_rect(ui.filter).0
    };
    let slide_w = if ui.anim.tab_seeded {
        ui.anim.tab_w
    } else {
        clipboard_tab_rect(ui.filter).1
    };
    let active_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 42)
        } else {
            Rgba::new(0, 0, 0, 26)
        },
    )?;
    fill_rr(
        dc,
        Rect::new(slide_x, ty, slide_w, th),
        th * 0.5,
        &active_bg,
    );

    let mut tx = pad;
    for &flt in ClipboardFilter::ALL {
        let lbl = flt.label();
        let tw = (lbl.len() as f32 * 6.8 + 20.0).max(40.0);
        let tr = Rect::new(tx, ty, tw, th);
        let act = WidgetAction::ClipboardTab(flt);
        let active = ui.filter == flt;
        let hov = ui.hovered_action == Some(act);
        if !active && hov {
            let hb = make_brush(dc, tok.control_hover)?;
            fill_rr(dc, tr, th * 0.5, &hb);
        }
        text.draw_text(
            dc,
            lbl,
            D2D_RECT_F {
                left: tr.x,
                top: tr.y,
                right: tr.right(),
                bottom: tr.bottom(),
            },
            if active || hov { &fg } else { &muted },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY - 0.5,
                semibold: active,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: tr,
            action: act,
        });
        tx += tw + 4.0;
    }

    // 2. Right header controls: proper vector Pause/Play + Trash Clear (with confirm) + Search.
    let clr_w = if ui.confirm_clear { 56.0 } else { 28.0 };
    let clr_r = Rect::new(lw - pad - clr_w, ty - 1.0, clr_w, 28.0);
    let pause_r = Rect::new(clr_r.x - 32.0, ty - 1.0, 28.0, 28.0);
    let clr_hov = ui.hovered_action == Some(WidgetAction::ClipboardClear);
    let pause_hov = ui.hovered_action == Some(WidgetAction::ClipboardToggleCapture);
    if ui.confirm_clear || clr_hov {
        let hb = make_brush(
            dc,
            if ui.confirm_clear {
                Rgba::new(0xF8, 0x71, 0x71, 224)
            } else {
                Rgba::new(0xF8, 0x71, 0x71, 52)
            },
        )?;
        fill_rr(dc, clr_r, 8.0, &hb);
    }
    if pause_hov || !clip.capture_enabled {
        let hb = make_brush(
            dc,
            if !clip.capture_enabled {
                Rgba::new(0xF5, 0x9E, 0x0B, 52)
            } else {
                tok.control_hover
            },
        )?;
        fill_rr(dc, pause_r, 8.0, &hb);
    }
    if ui.confirm_clear {
        let white = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
        text.draw_text(
            dc,
            "Clear?",
            D2D_RECT_F {
                left: clr_r.x,
                top: clr_r.y,
                right: clr_r.right(),
                bottom: clr_r.bottom(),
            },
            &white,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: true,
                centered: true,
            },
        )?;
    } else {
        draw_trash_icon(
            dc,
            clr_r.x + clr_r.w * 0.5,
            clr_r.y + clr_r.h * 0.5,
            13.5,
            if clr_hov { red_col } else { tok.fg_muted },
        )?;
    }
    if clip.capture_enabled {
        draw_pause_icon(
            dc,
            pause_r.x + pause_r.w * 0.5,
            pause_r.y + pause_r.h * 0.5,
            11.5,
            if pause_hov { tok.fg } else { tok.fg_muted },
        )?;
    } else {
        draw_play_icon(
            dc,
            factory,
            pause_r.x + pause_r.w * 0.5 + 0.8,
            pause_r.y + pause_r.h * 0.5,
            12.0,
            amber_col,
        )?;
    }
    hits.push(WidgetHit {
        rect: clr_r,
        action: WidgetAction::ClipboardClear,
    });
    hits.push(WidgetHit {
        rect: pause_r,
        action: WidgetAction::ClipboardToggleCapture,
    });

    // Inline Search pill with working typing, blinking caret & clear `×`.
    let search_w = 198.0;
    let search_r = Rect::new(
        (pause_r.x - 10.0 - search_w).max(tx + 8.0),
        ty,
        search_w,
        th,
    );
    let sbg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 18)
        } else {
            Rgba::new(0, 0, 0, 12)
        },
    )?;
    fill_rr(dc, search_r, th * 0.5, &sbg);
    if ui.search_focused {
        let sbd = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 195))?;
        stroke_rr(dc, search_r, th * 0.5, &sbd, 1.15);
    }
    draw_catalog_icon(
        dc,
        factory,
        "search",
        search_r.x + 10.0,
        search_r.y + 7.0,
        12.0,
        if ui.search_focused { &accent_b } else { &muted },
    );
    let has_q = !ui.search_query.is_empty();
    let txt_right = if has_q {
        search_r.right() - 26.0
    } else {
        search_r.right() - 10.0
    };
    let s_txt = if !has_q {
        "Search"
    } else {
        ui.search_query.as_str()
    };
    let s_style = TextStyle {
        family: DEFAULT_FONT_FAMILY,
        size_dip: FONT_CAPTION + 0.5,
        semibold: false,
        centered: false,
    };
    text.draw_text(
        dc,
        s_txt,
        D2D_RECT_F {
            left: search_r.x + 26.0,
            top: search_r.y,
            right: txt_right,
            bottom: search_r.bottom(),
        },
        if !has_q { &muted } else { &fg },
        s_style,
    )?;
    if ui.search_focused && ui.anim.caret_phase.sin() >= -0.15 {
        let tw = if !has_q {
            0.0
        } else {
            text.measure_width(ui.search_query.as_str(), s_style)
        };
        let cx = (search_r.x + 26.0 + tw).min(txt_right - 1.0);
        let cb = make_brush(dc, tok.accent)?;
        unsafe {
            dc.DrawLine(
                Vector2 {
                    X: cx,
                    Y: search_r.y + 6.5,
                },
                Vector2 {
                    X: cx,
                    Y: search_r.bottom() - 6.5,
                },
                &cb,
                1.35,
                None,
            );
        }
    }
    if has_q {
        let x_r = Rect::new(search_r.right() - 22.0, search_r.y + 3.0, 20.0, 20.0);
        if ui.hovered_action == Some(WidgetAction::ClipboardClearSearch) {
            let hb = make_brush(dc, tok.control_hover)?;
            fill_rr(dc, x_r, 10.0, &hb);
        }
        draw_catalog_icon(
            dc,
            factory,
            "close_x",
            x_r.x + 5.5,
            x_r.y + 5.5,
            9.0,
            &muted,
        );
        hits.push(WidgetHit {
            rect: x_r,
            action: WidgetAction::ClipboardClearSearch,
        });
    }
    hits.push(WidgetHit {
        rect: Rect::new(search_r.x, search_r.y, txt_right - search_r.x, search_r.h),
        action: WidgetAction::ClipboardFocusSearch,
    });

    // 3. Horizontal rich card gallery with smooth glide scroll & hover lift.
    let items = clip.filtered(ui.filter, &ui.search_query);
    let strip_y = 50.0;
    let card_w = 152.0;
    let card_h = 150.0;
    let card_gap = 10.0;
    if items.is_empty() {
        let msg = if !clip.capture_enabled {
            "Clipboard capture is paused — click Play to resume."
        } else if has_q {
            "No matching clipboard items."
        } else {
            "Copy text, links, #colors, images, or files to see them here."
        };
        text.draw_text(
            dc,
            msg,
            D2D_RECT_F {
                left: pad,
                top: strip_y + 42.0,
                right: lw - pad,
                bottom: strip_y + 82.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: false,
                centered: true,
            },
        )?;
    } else {
        let now_s = now_epoch_sec();
        let max_scroll = clipboard_max_scroll(items.len(), lw);
        let scroll_x = ui.anim.scroll_x.clamp(0.0, max_scroll);

        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: pad - 2.0,
                    top: strip_y - 5.0,
                    right: lw - pad + 2.0,
                    bottom: strip_y + card_h + 4.0,
                },
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        for (i, entry) in items.iter().enumerate() {
            let cx = pad + i as f32 * (card_w + card_gap) - scroll_x;
            if cx + card_w < pad - 8.0 || cx > lw - pad + 8.0 {
                continue;
            }
            let copy_act = WidgetAction::ClipboardCopyId(entry.id);
            let pin_act = WidgetAction::ClipboardPin(entry.id);
            let del_act = WidgetAction::ClipboardDelete(entry.id);
            let open_act = WidgetAction::ClipboardOpenLink(entry.id);
            let is_hov = ui.hovered_action == Some(copy_act)
                || ui.hovered_action == Some(pin_act)
                || ui.hovered_action == Some(del_act)
                || ui.hovered_action == Some(open_act)
                || ui.confirm_delete_id == Some(entry.id);
            let lift = ui.anim.hover_lift_for(entry.id) * 2.2;
            let cr = Rect::new(cx, strip_y - lift, card_w, card_h);

            let bg = make_brush(
                dc,
                if tok.is_dark {
                    if is_hov {
                        Rgba::new(255, 255, 255, 28)
                    } else {
                        Rgba::new(255, 255, 255, 16)
                    }
                } else if is_hov {
                    Rgba::new(255, 255, 255, 220)
                } else {
                    Rgba::new(255, 255, 255, 148)
                },
            )?;
            let bd = make_brush(
                dc,
                if entry.pinned {
                    Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 185)
                } else if is_hov {
                    tok.border_strong
                } else {
                    tok.border_subtle
                },
            )?;
            fill_rr(dc, cr, 14.0, &bg);
            stroke_rr(dc, cr, 14.0, &bd, if entry.pinned { 1.3 } else { 0.9 });

            let body_r = Rect::new(cr.x + 10.0, cr.y + 10.0, cr.w - 20.0, cr.h - 42.0);
            match entry.kind {
                ClipboardKind::Image => {
                    if let Some(ref b) = entry.image_bytes {
                        let key = format!("clip_img:{}", entry.id);
                        if let Some(bmp) = crate::media::art::get_or_decode_bitmap(dc, &key, b) {
                            crate::media::art::draw_rounded_bitmap(dc, &bmp, body_r, 9.0);
                        }
                    }
                }
                ClipboardKind::Color => {
                    if let Some(sw) = parse_hex_color(&entry.content) {
                        let sw_r = Rect::new(body_r.x, body_r.y, body_r.w, 66.0);
                        let sw_b = make_brush(dc, sw)?;
                        fill_rr(dc, sw_r, 9.0, &sw_b);
                        let rim = make_brush(dc, Rgba::new(255, 255, 255, 70))?;
                        stroke_rr(dc, sw_r, 9.0, &rim, 0.9);
                        text.draw_text(
                            dc,
                            entry.content.trim(),
                            D2D_RECT_F {
                                left: body_r.x,
                                top: sw_r.bottom() + 6.0,
                                right: body_r.right(),
                                bottom: body_r.bottom(),
                            },
                            &fg,
                            TextStyle {
                                family: DEFAULT_FONT_FAMILY,
                                size_dip: FONT_BODY,
                                semibold: true,
                                centered: true,
                            },
                        )?;
                    }
                }
                ClipboardKind::Link => {
                    text.draw_text(
                        dc,
                        &entry.content,
                        D2D_RECT_F {
                            left: body_r.x,
                            top: body_r.y + 4.0,
                            right: body_r.right(),
                            bottom: body_r.bottom() - 26.0,
                        },
                        &accent_b,
                        TextStyle {
                            family: DEFAULT_FONT_FAMILY,
                            size_dip: FONT_CAPTION + 0.5,
                            semibold: true,
                            centered: false,
                        },
                    )?;
                    let op_r = Rect::new(body_r.x, body_r.bottom() - 22.0, 62.0, 20.0);
                    let obg = make_brush(
                        dc,
                        Rgba::new(
                            tok.accent.r,
                            tok.accent.g,
                            tok.accent.b,
                            if ui.hovered_action == Some(open_act) {
                                72
                            } else {
                                40
                            },
                        ),
                    )?;
                    fill_rr(dc, op_r, 6.0, &obg);
                    text.draw_text(
                        dc,
                        "Open",
                        D2D_RECT_F {
                            left: op_r.x + 8.0,
                            top: op_r.y,
                            right: op_r.right() - 18.0,
                            bottom: op_r.bottom(),
                        },
                        &accent_b,
                        TextStyle {
                            family: DEFAULT_FONT_FAMILY,
                            size_dip: FONT_CAPTION - 0.5,
                            semibold: true,
                            centered: false,
                        },
                    )?;
                    draw_catalog_icon(
                        dc,
                        factory,
                        "open_external",
                        op_r.right() - 17.0,
                        op_r.y + 4.5,
                        11.0,
                        &accent_b,
                    );
                    hits.push(WidgetHit {
                        rect: op_r,
                        action: open_act,
                    });
                }
                ClipboardKind::Files => {
                    draw_catalog_icon(
                        dc,
                        factory,
                        "folder",
                        body_r.x + 2.0,
                        body_r.y + 6.0,
                        22.0,
                        &accent_b,
                    );
                    text.draw_text(
                        dc,
                        &entry.content,
                        D2D_RECT_F {
                            left: body_r.x,
                            top: body_r.y + 34.0,
                            right: body_r.right(),
                            bottom: body_r.bottom(),
                        },
                        &fg,
                        TextStyle {
                            family: DEFAULT_FONT_FAMILY,
                            size_dip: FONT_BODY - 0.5,
                            semibold: true,
                            centered: false,
                        },
                    )?;
                }
                ClipboardKind::Text => {
                    text.draw_text(
                        dc,
                        &entry.content,
                        D2D_RECT_F {
                            left: body_r.x,
                            top: body_r.y + 4.0,
                            right: body_r.right(),
                            bottom: body_r.bottom(),
                        },
                        &fg,
                        TextStyle {
                            family: DEFAULT_FONT_FAMILY,
                            size_dip: FONT_BODY - 0.5,
                            semibold: false,
                            centered: false,
                        },
                    )?;
                }
            }

            // Crisp non-overlapping card footer: [vector icon + time]     [⊘] [pin] [trash]
            let fy = cr.bottom() - 25.0;
            let ic_cx = cr.x + 15.0;
            let ic_cy = fy + 9.0;
            let icon_col = if is_hov { tok.fg } else { tok.fg_muted };
            match entry.kind {
                ClipboardKind::Text => draw_doc_icon(dc, ic_cx, ic_cy, 11.5, icon_col)?,
                ClipboardKind::Link => draw_link_icon(dc, ic_cx, ic_cy, 12.0, icon_col)?,
                ClipboardKind::Image => draw_image_icon(dc, ic_cx, ic_cy, 12.0, icon_col)?,
                ClipboardKind::Files => {
                    draw_catalog_icon(
                        dc,
                        factory,
                        "folder",
                        ic_cx - 6.0,
                        ic_cy - 6.0,
                        12.0,
                        &muted,
                    );
                }
                ClipboardKind::Color => {
                    let sw = parse_hex_color(&entry.content).unwrap_or(tok.accent);
                    draw_color_dot_icon(dc, ic_cx, ic_cy, 11.5, sw, tok.border_strong)?;
                }
            }
            let ts = relative_time_label(entry.created_epoch, now_s);
            let confirming_del = ui.confirm_delete_id == Some(entry.id);
            let del_r = if confirming_del {
                Rect::new(cr.right() - 56.0, fy, 46.0, 18.0)
            } else {
                Rect::new(cr.right() - 24.0, fy, 18.0, 18.0)
            };
            let pin_r = Rect::new(del_r.x - 22.0, fy, 18.0, 18.0);
            text.draw_text(
                dc,
                &ts,
                D2D_RECT_F {
                    left: ic_cx + 10.0,
                    top: fy,
                    right: pin_r.x - 4.0,
                    bottom: fy + 18.0,
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 1.0,
                    semibold: false,
                    centered: false,
                },
            )?;

            // Subtle "Drag to share" hint pill above footer on hover when not confirming delete.
            if is_hov && !confirming_del && entry.kind != ClipboardKind::Link {
                let hint_r = Rect::new(cr.x + 12.0, fy - 20.0, cr.w - 24.0, 16.0);
                let hbg = make_brush(dc, Rgba::new(10, 12, 18, 178))?;
                fill_rr(dc, hint_r, 8.0, &hbg);
                let white = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 240))?)?;
                text.draw_text(
                    dc,
                    "Drag to share",
                    D2D_RECT_F {
                        left: hint_r.x,
                        top: hint_r.y,
                        right: hint_r.right(),
                        bottom: hint_r.bottom(),
                    },
                    &white,
                    TextStyle {
                        family: DEFAULT_FONT_FAMILY,
                        size_dip: FONT_CAPTION - 1.5,
                        semibold: true,
                        centered: true,
                    },
                )?;
            }

            let pin_sc = ui.anim.pin_scale_for(entry.id);
            let mut prev_xf = None;
            if (pin_sc - 1.0).abs() > 0.01 {
                let mut cur = windows_numerics::Matrix3x2::identity();
                let pcx = pin_r.x + 9.0;
                let pcy = pin_r.y + 9.0;
                unsafe {
                    dc.GetTransform(&mut cur);
                    dc.SetTransform(&windows_numerics::Matrix3x2 {
                        M11: pin_sc,
                        M12: 0.0,
                        M21: 0.0,
                        M22: pin_sc,
                        M31: pcx - pin_sc * pcx,
                        M32: pcy - pin_sc * pcy,
                    });
                }
                prev_xf = Some(cur);
            }
            draw_pushpin_icon(
                dc,
                pin_r.x + 9.0,
                pin_r.y + 9.0,
                11.5,
                if entry.pinned || ui.hovered_action == Some(pin_act) {
                    tok.accent
                } else if is_hov {
                    tok.fg_muted
                } else {
                    Rgba::new(tok.fg_muted.r, tok.fg_muted.g, tok.fg_muted.b, 130)
                },
                entry.pinned,
            )?;
            if let Some(prev) = prev_xf {
                unsafe {
                    dc.SetTransform(&prev);
                }
            }
            hits.push(WidgetHit {
                rect: pin_r,
                action: pin_act,
            });
            if confirming_del {
                let db = make_brush(dc, Rgba::new(0xF8, 0x71, 0x71, 230))?;
                fill_rr(dc, del_r, 9.0, &db);
                let white = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
                text.draw_text(
                    dc,
                    "Del?",
                    D2D_RECT_F {
                        left: del_r.x,
                        top: del_r.y,
                        right: del_r.right(),
                        bottom: del_r.bottom(),
                    },
                    &white,
                    TextStyle {
                        family: DEFAULT_FONT_FAMILY,
                        size_dip: FONT_CAPTION - 1.5,
                        semibold: true,
                        centered: true,
                    },
                )?;
            } else {
                draw_trash_icon(
                    dc,
                    del_r.x + 9.0,
                    del_r.y + 9.0,
                    11.5,
                    if ui.hovered_action == Some(del_act) {
                        red_col
                    } else if is_hov {
                        tok.fg_muted
                    } else {
                        Rgba::new(tok.fg_muted.r, tok.fg_muted.g, tok.fg_muted.b, 130)
                    },
                )?;
            }
            hits.push(WidgetHit {
                rect: del_r,
                action: del_act,
            });

            hits.push(WidgetHit {
                rect: cr,
                action: copy_act,
            });
        }

        unsafe {
            dc.PopAxisAlignedClip();
        }
    }

    // 4. Subtle fading status toast pill (`"Ignored <App>"`, `"Copied!"`, `"Cleared"`).
    let ta = ui.anim.toast_alpha();
    if ta > 0.02
        && let Some(ref msg) = ui.status_hint
    {
        let tw = (msg.len() as f32 * 6.4 + 24.0).clamp(80.0, 240.0);
        let tr = Rect::new((lw - tw) * 0.5, 44.0, tw, 22.0);
        let tbg = make_brush(dc, Rgba::new(20, 22, 30, (220.0 * ta).round() as u8))?;
        let tbd = make_brush(
            dc,
            Rgba::new(
                tok.accent.r,
                tok.accent.g,
                tok.accent.b,
                (170.0 * ta).round() as u8,
            ),
        )?;
        fill_rr(dc, tr, 11.0, &tbg);
        stroke_rr(dc, tr, 11.0, &tbd, 0.9);
        let tfg = as_brush(&make_brush(
            dc,
            Rgba::new(255, 255, 255, (255.0 * ta).round() as u8),
        )?)?;
        text.draw_text(
            dc,
            msg,
            D2D_RECT_F {
                left: tr.x + 4.0,
                top: tr.y,
                right: tr.right() - 4.0,
                bottom: tr.bottom(),
            },
            &tfg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
                semibold: true,
                centered: true,
            },
        )?;
    }

    Ok(())
}
