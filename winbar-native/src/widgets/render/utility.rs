use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_screenshot(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    _lh: f32,
    ss: &crate::widgets::screenshot::ScreenshotUiState,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let pad = 14.0;
    let cw = lw - pad * 2.0;

    // Header: "Screenshot" + shortcut hint + Open Folder button.
    text.draw_text(
        dc,
        "Screenshot",
        D2D_RECT_F {
            left: pad,
            top: 12.0,
            right: pad + 120.0,
            bottom: 34.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 1.0,
            semibold: true,
            centered: false,
        },
    )?;
    let folder_r = Rect::new(lw - pad - 28.0, 10.0, 28.0, 26.0);
    if ss.hovered_action == Some(WidgetAction::CaptureOpenFolder) {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, folder_r, 8.0, &hb);
    }
    draw_catalog_icon(
        dc,
        factory,
        "folder",
        folder_r.x + 6.5,
        folder_r.y + 5.5,
        15.0,
        if ss.hovered_action == Some(WidgetAction::CaptureOpenFolder) {
            &fg
        } else {
            &muted
        },
    );
    hits.push(WidgetHit {
        rect: folder_r,
        action: WidgetAction::CaptureOpenFolder,
    });
    text.draw_text(
        dc,
        ss.status_hint.as_deref().unwrap_or("Drag · Window · Enter"),
        D2D_RECT_F {
            left: pad + 100.0,
            top: 12.0,
            right: folder_r.x - 6.0,
            bottom: 34.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;

    // Two large side-by-side rounded pill buttons: Area | Screen.
    let gap = 10.0;
    let bw = (cw - gap) * 0.5;
    let py = 44.0;
    let ph = 38.0;
    let area_r = Rect::new(pad, py, bw, ph);
    let screen_r = Rect::new(pad + bw + gap, py, bw, ph);

    let pill_bg = |hov: bool| {
        if hov {
            if tok.is_dark {
                Rgba::new(255, 255, 255, 42)
            } else {
                Rgba::new(0, 0, 0, 28)
            }
        } else if tok.is_dark {
            Rgba::new(255, 255, 255, 24)
        } else {
            Rgba::new(0, 0, 0, 14)
        }
    };
    let mut draw_pill = |rect: Rect, label: &str, act: WidgetAction, is_area: bool| -> Result<()> {
        let hov = ss.hovered_action == Some(act);
        let bg = make_brush(dc, pill_bg(hov))?;
        let bd = make_brush(
            dc,
            if hov {
                tok.border_strong
            } else {
                tok.border_subtle
            },
        )?;
        fill_rr(dc, rect, rect.h * 0.5, &bg);
        stroke_rr(dc, rect, rect.h * 0.5, &bd, 1.0);
        // Distinct crisp icons: dashed crop box (`Area`) vs monitor (`Screen`).
        let ic_x = rect.x + 26.0;
        let ic_y = rect.y + (rect.h - 15.0) * 0.5;
        let ic_b = make_brush(dc, tok.fg)?;
        if is_area {
            let box_r = Rect::new(ic_x, ic_y + 1.0, 13.0, 13.0);
            stroke_rr(dc, box_r, 3.0, &ic_b, 1.4);
            unsafe {
                dc.DrawLine(
                    Vector2 {
                        X: box_r.right() - 1.0,
                        Y: box_r.y - 2.0,
                    },
                    Vector2 {
                        X: box_r.right() - 1.0,
                        Y: box_r.y + 4.0,
                    },
                    &ic_b,
                    1.4,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        X: box_r.right() - 4.0,
                        Y: box_r.y + 1.0,
                    },
                    Vector2 {
                        X: box_r.right() + 2.0,
                        Y: box_r.y + 1.0,
                    },
                    &ic_b,
                    1.4,
                    None,
                );
            }
        } else {
            let mon_r = Rect::new(ic_x - 1.0, ic_y + 1.0, 15.0, 10.5);
            stroke_rr(dc, mon_r, 2.0, &ic_b, 1.4);
            unsafe {
                dc.DrawLine(
                    Vector2 {
                        X: mon_r.x + 4.5,
                        Y: mon_r.bottom() + 2.8,
                    },
                    Vector2 {
                        X: mon_r.right() - 4.5,
                        Y: mon_r.bottom() + 2.8,
                    },
                    &ic_b,
                    1.4,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        X: mon_r.x + mon_r.w * 0.5,
                        Y: mon_r.bottom(),
                    },
                    Vector2 {
                        X: mon_r.x + mon_r.w * 0.5,
                        Y: mon_r.bottom() + 2.8,
                    },
                    &ic_b,
                    1.4,
                    None,
                );
            }
        }
        text.draw_text(
            dc,
            label,
            D2D_RECT_F {
                left: ic_x + 21.0,
                top: rect.y,
                right: rect.right() - 10.0,
                bottom: rect.bottom(),
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY + 0.5,
                semibold: true,
                centered: false,
            },
        )?;
        Ok(())
    };

    draw_pill(area_r, "Area", WidgetAction::CaptureRegion, true)?;
    hits.push(WidgetHit {
        rect: area_r,
        action: WidgetAction::CaptureRegion,
    });
    draw_pill(screen_r, "Screen", WidgetAction::CaptureFullscreen, false)?;
    hits.push(WidgetHit {
        rect: screen_r,
        action: WidgetAction::CaptureFullscreen,
    });

    // Slim secondary Record Screen pill (WinBar bonus over PixelPerch!).
    let rec_r = Rect::new(pad, area_r.bottom() + 8.0, cw, 28.0);
    let rec_hov = ss.hovered_action == Some(WidgetAction::CaptureRecord);
    let rec_bg = make_brush(dc, pill_bg(rec_hov))?;
    let rec_bd = make_brush(
        dc,
        if rec_hov {
            tok.border_strong
        } else {
            tok.border_subtle
        },
    )?;
    fill_rr(dc, rec_r, 9.0, &rec_bg);
    stroke_rr(dc, rec_r, 9.0, &rec_bd, 0.85);
    let dot_b = make_brush(dc, Rgba::new(0xF8, 0x71, 0x71, 240))?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: rec_r.x + 15.0,
                    Y: rec_r.y + rec_r.h * 0.5,
                },
                radiusX: 4.0,
                radiusY: 4.0,
            },
            &dot_b,
        );
    }
    text.draw_text(
        dc,
        "Record Screen",
        D2D_RECT_F {
            left: rec_r.x + 28.0,
            top: rec_r.y,
            right: rec_r.right() - 78.0,
            bottom: rec_r.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY - 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        "Win+Alt+R",
        D2D_RECT_F {
            left: rec_r.right() - 76.0,
            top: rec_r.y,
            right: rec_r.right() - 10.0,
            bottom: rec_r.bottom(),
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.5,
            semibold: false,
            centered: false,
        },
    )?;
    hits.push(WidgetHit {
        rect: rec_r,
        action: WidgetAction::CaptureRecord,
    });

    // 2-column Recent Screenshots thumbnail gallery (exact PixelPerch visual balance).
    let gy = rec_r.bottom() + 10.0;
    if ss.recent.is_empty() {
        let empty_r = Rect::new(pad, gy, cw, 38.0);
        let eb = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, 10)
            } else {
                Rgba::new(0, 0, 0, 8)
            },
        )?;
        fill_rr(dc, empty_r, 10.0, &eb);
        text.draw_text(
            dc,
            "No recent captures yet — click Area or Screen.",
            D2D_RECT_F {
                left: empty_r.x + 8.0,
                top: empty_r.y,
                right: empty_r.right() - 8.0,
                bottom: empty_r.bottom(),
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: true,
            },
        )?;
    } else {
        let tw = (cw - gap) * 0.5;
        let th = 104.0;
        for (i, item) in ss.recent.iter().take(2).enumerate() {
            let tr = Rect::new(pad + i as f32 * (tw + gap), gy, tw, th);
            let open_act = WidgetAction::CaptureOpenRecent(i);
            let del_act = WidgetAction::CaptureDeleteRecent(i);
            let is_hov = ss.hovered_action == Some(open_act) || ss.hovered_action == Some(del_act);
            let card_bg = make_brush(
                dc,
                if tok.is_dark {
                    Rgba::new(255, 255, 255, if is_hov { 24 } else { 14 })
                } else {
                    Rgba::new(0, 0, 0, if is_hov { 18 } else { 10 })
                },
            )?;
            fill_rr(dc, tr, 10.0, &card_bg);
            if let Some(ref b) = item.bytes
                && let Some(bmp) = crate::media::art::get_or_decode_bitmap(dc, &item.cache_key, b)
            {
                let img_r = Rect::new(tr.x + 4.0, tr.y + 4.0, tr.w - 8.0, tr.h - 8.0);
                crate::media::art::draw_rounded_bitmap(dc, &bmp, img_r, 7.0);
            }
            let bd = make_brush(
                dc,
                if is_hov {
                    tok.border_strong
                } else {
                    tok.border_subtle
                },
            )?;
            stroke_rr(dc, tr, 10.0, &bd, 1.0);
            if is_hov || ss.confirm_delete_idx == Some(i) {
                let confirming = ss.confirm_delete_idx == Some(i);
                let del_r = if confirming {
                    Rect::new(tr.right() - 46.0, tr.y + 6.0, 40.0, 18.0)
                } else {
                    Rect::new(tr.right() - 24.0, tr.y + 6.0, 18.0, 18.0)
                };
                let del_hov = ss.hovered_action == Some(del_act);
                let db = make_brush(
                    dc,
                    if confirming || del_hov {
                        Rgba::new(0xF8, 0x71, 0x71, 232)
                    } else {
                        Rgba::new(0, 0, 0, 165)
                    },
                )?;
                fill_rr(dc, del_r, 9.0, &db);
                let white = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
                if confirming {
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
                    draw_catalog_icon(
                        dc,
                        factory,
                        "close_x",
                        del_r.x + 4.5,
                        del_r.y + 4.5,
                        9.0,
                        &white,
                    );
                }
                hits.push(WidgetHit {
                    rect: del_r,
                    action: del_act,
                });
                // Subtle translucent "Drag to share" hint pill along bottom of hovered thumbnail.
                let hint_r = Rect::new(tr.x + 8.0, tr.bottom() - 22.0, tr.w - 16.0, 16.0);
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
            hits.push(WidgetHit {
                rect: tr,
                action: open_act,
            });
        }
    }
    Ok(())
}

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

/// Returns the semantic target accent color for the current Pomodoro timer state & phase.
pub fn timer_target_color(
    status: crate::widgets::timer::TimerStatus,
    phase: TimerPhase,
    _tok: &SemanticTokens,
) -> Rgba {
    use crate::widgets::timer::TimerStatus;
    match status {
        TimerStatus::Expired => Rgba::new(0xF8, 0x71, 0x71, 255),
        TimerStatus::Paused => Rgba::new(0xFB, 0xBF, 0x24, 255),
        _ => match phase {
            TimerPhase::Focus => Rgba::new(0xB7, 0x94, 0xF4, 255),
            TimerPhase::ShortBreak => Rgba::new(0x34, 0xD3, 0x99, 255),
            TimerPhase::LongBreak => Rgba::new(0x38, 0xBD, 0xF8, 255),
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_timer(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    _lh: f32,
    timer: &mut TimerState,
    ui: &TimerUiState,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    use super::clipboard_icons::{draw_pause_icon, draw_play_icon};
    use super::timer_icons::{draw_reset_icon, draw_true_arc, make_round_stroke};
    use crate::widgets::timer::TimerStatus;

    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let pad = 18.0;
    let cw = lw - pad * 2.0;
    let target_col = timer_target_color(timer.status, timer.phase, tok);
    let accent = ui.anim.current_color(target_col);
    let round_ss = make_round_stroke(factory);
    let is_running = timer.status == TimerStatus::Running;
    let is_expired = timer.status == TimerStatus::Expired;
    let breath = if is_running || is_expired {
        0.5 + 0.5 * ui.anim.breath_phase.sin()
    } else {
        0.0
    };

    // 1. Clean header: "Timer" + tiny glowing dot status indicator (no boxy border).
    text.draw_text(
        dc,
        "Timer",
        D2D_RECT_F {
            left: pad,
            top: 13.0,
            right: lw - 110.0,
            bottom: 35.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 1.5,
            semibold: true,
            centered: false,
        },
    )?;
    let status_lbl = match timer.status {
        TimerStatus::Running => match timer.phase {
            TimerPhase::Focus => "Focusing",
            TimerPhase::ShortBreak => "Short Break",
            TimerPhase::LongBreak => "Long Break",
        },
        TimerStatus::Paused => "Paused",
        TimerStatus::Expired => "Done!",
        TimerStatus::Idle => "Ready",
    };
    let lbl_w = text.measure_width(
        status_lbl,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: true,
            centered: false,
        },
    );
    let dot_x = lw - pad - lbl_w - 10.0;
    let dot_y = 24.0;
    if is_running || is_expired {
        let halo_b = make_brush(
            dc,
            Rgba::new(
                accent.r,
                accent.g,
                accent.b,
                (38.0 + 44.0 * breath).round() as u8,
            ),
        )?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: dot_x, Y: dot_y },
                    radiusX: 5.5 + 1.8 * breath,
                    radiusY: 5.5 + 1.8 * breath,
                },
                &halo_b,
            );
        }
    }
    let dot_b = make_brush(
        dc,
        if timer.status == TimerStatus::Idle {
            Rgba::new(tok.fg_muted.r, tok.fg_muted.g, tok.fg_muted.b, 160)
        } else {
            accent
        },
    )?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: dot_x, Y: dot_y },
                radiusX: 3.1,
                radiusY: 3.1,
            },
            &dot_b,
        );
    }
    let st_txt_b = as_brush(&make_brush(
        dc,
        if timer.status == TimerStatus::Idle {
            tok.fg_muted
        } else {
            accent
        },
    )?)?;
    text.draw_text(
        dc,
        status_lbl,
        D2D_RECT_F {
            left: dot_x + 7.5,
            top: 13.0,
            right: lw - pad + 2.0,
            bottom: 35.0,
        },
        &st_txt_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: true,
            centered: false,
        },
    )?;

    // 2. Raised frosted Apple-glass segmented phase selector: Focus | Short | Long.
    let seg_r = Rect::new(pad, 44.0, cw, 34.0);
    let seg_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 13)
        } else {
            Rgba::new(0, 0, 0, 10)
        },
    )?;
    let seg_bd = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 18)
        } else {
            Rgba::new(0, 0, 0, 14)
        },
    )?;
    fill_rr(dc, seg_r, 17.0, &seg_bg);
    stroke_rr(dc, seg_r, 17.0, &seg_bd, 0.75);

    let tw = (seg_r.w - 6.0) / 3.0;
    let slide = ui.anim.tab_pos.clamp(0.0, 2.0);
    let thumb_r = Rect::new(seg_r.x + 3.0 + slide * tw, seg_r.y + 3.0, tw, seg_r.h - 6.0);
    let thumb_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 30)
        } else {
            Rgba::new(255, 255, 255, 224)
        },
    )?;
    let thumb_tint = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, 26))?;
    let thumb_bd = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 48)
        } else {
            Rgba::new(0, 0, 0, 22)
        },
    )?;
    fill_rr(dc, thumb_r, 14.0, &thumb_bg);
    fill_rr(dc, thumb_r, 14.0, &thumb_tint);
    stroke_rr(dc, thumb_r, 14.0, &thumb_bd, 0.75);

    for (idx, phase) in [
        TimerPhase::Focus,
        TimerPhase::ShortBreak,
        TimerPhase::LongBreak,
    ]
    .iter()
    .enumerate()
    {
        let tr = Rect::new(
            seg_r.x + 3.0 + idx as f32 * tw,
            seg_r.y + 3.0,
            tw,
            seg_r.h - 6.0,
        );
        let act = WidgetAction::TimerPhase(*phase);
        let selected = timer.phase == *phase;
        let lbl = match phase {
            TimerPhase::Focus => "Focus",
            TimerPhase::ShortBreak => "Short",
            TimerPhase::LongBreak => "Long",
        };
        text.draw_text(
            dc,
            lbl,
            D2D_RECT_F {
                left: tr.x,
                top: tr.y,
                right: tr.right(),
                bottom: tr.bottom(),
            },
            if selected || ui.hovered_action == Some(act) {
                &fg
            } else {
                &muted
            },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY - 0.5,
                semibold: selected,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: tr,
            action: act,
        });
    }

    // 3. Luxury 164 DIP Chronograph Dial (ambient glow + 60 ticks + true rounded-cap arc).
    let cx = lw * 0.5;
    let cy = 180.0;
    let ring_r = 74.0;
    let stroke_w = 6.5;
    let prog = ui.anim.display_progress.clamp(0.0, 1.0);
    let start_a = -std::f32::consts::FRAC_PI_2;
    let sweep = prog * std::f32::consts::TAU;

    // 3a. Soft breathing ambient radial glow behind the dial.
    let glow_a = if is_running || is_expired {
        0.13 + 0.10 * breath
    } else {
        0.075
    };
    let glow_r = 96.0 + 9.0 * breath;
    let stops = [
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 0.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: accent.r as f32 / 255.0,
                g: accent.g as f32 / 255.0,
                b: accent.b as f32 / 255.0,
                a: glow_a,
            },
        },
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 0.62,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: accent.r as f32 / 255.0,
                g: accent.g as f32 / 255.0,
                b: accent.b as f32 / 255.0,
                a: glow_a * 0.32,
            },
        },
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 1.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: accent.r as f32 / 255.0,
                g: accent.g as f32 / 255.0,
                b: accent.b as f32 / 255.0,
                a: 0.0,
            },
        },
    ];
    if let Ok(sc) = unsafe {
        windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateGradientStopCollection(
            dc,
            &stops,
            windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
            windows::Win32::Graphics::Direct2D::D2D1_EXTEND_MODE_CLAMP,
        )
    } {
        let rprops = windows::Win32::Graphics::Direct2D::D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: Vector2 { X: cx, Y: cy },
            gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
            radiusX: glow_r,
            radiusY: glow_r,
        };
        if let Ok(rad_b) = unsafe { dc.CreateRadialGradientBrush(&rprops, None, &sc) } {
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: cx, Y: cy },
                        radiusX: glow_r,
                        radiusY: glow_r,
                    },
                    &rad_b,
                );
            }
        }
    }

    // 3b. Start shockwave ring pulse when Play is clicked.
    if ui.anim.start_pulse_t < 1.0 {
        let t = ui.anim.start_pulse_t.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let pr = ring_r + 2.0 + 22.0 * ease;
        let pa = ((1.0 - t) * 145.0).round().clamp(0.0, 255.0) as u8;
        let pb = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, pa))?;
        unsafe {
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: pr,
                    radiusY: pr,
                },
                &pb,
                2.0 * (1.0 - 0.5 * ease),
                None,
            );
        }
    }

    // 3c. Triple staggered completion ripples when expired.
    if ui.anim.ripple_active || is_expired {
        let base_t = if ui.anim.ripple_active {
            ui.anim.ripple_t
        } else {
            (ui.anim.breath_phase / std::f32::consts::TAU).clamp(0.0, 1.0)
        };
        for offset in [0.0_f32, 0.33, 0.66] {
            let rt = (base_t + offset) % 1.0;
            let rr = ring_r + 5.0 + 24.0 * rt;
            let ra = ((1.0 - rt).powf(1.4) * 120.0).round().clamp(0.0, 255.0) as u8;
            if ra > 2 {
                let rip_b = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, ra))?;
                unsafe {
                    dc.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 { X: cx, Y: cy },
                            radiusX: rr,
                            radiusY: rr,
                        },
                        &rip_b,
                        1.8,
                        None,
                    );
                }
            }
        }
    }

    // 3d. 60 chronograph radial rim ticks (lit inside remaining arc, quiet outside).
    let tick_outer = ring_r + 12.5;
    let tick_maj_b = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, 128))?;
    let tick_min_b = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, 70))?;
    let tick_dim_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 28)
        } else {
            Rgba::new(0, 0, 0, 24)
        },
    )?;
    for i in 0..60 {
        let frac = i as f32 / 60.0;
        let a = start_a + frac * std::f32::consts::TAU;
        let is_major = i % 5 == 0;
        let len = if is_major { 4.8 } else { 2.4 };
        let r0 = tick_outer - len;
        let lit = prog > 0.002 && frac <= prog + 0.002;
        let tb = if lit {
            if is_major { &tick_maj_b } else { &tick_min_b }
        } else {
            &tick_dim_b
        };
        let sw_t = if is_major { 1.35 } else { 0.9 };
        unsafe {
            dc.DrawLine(
                Vector2 {
                    X: cx + r0 * a.cos(),
                    Y: cy + r0 * a.sin(),
                },
                Vector2 {
                    X: cx + tick_outer * a.cos(),
                    Y: cy + tick_outer * a.sin(),
                },
                tb,
                sw_t,
                round_ss.as_ref(),
            );
        }
    }

    // 3e. Recessed circular glass track.
    let track_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 22)
        } else {
            Rgba::new(0, 0, 0, 18)
        },
    )?;
    unsafe {
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: cy },
                radiusX: ring_r,
                radiusY: ring_r,
            },
            &track_b,
            stroke_w,
            None,
        );
    }

    // 3f. True rounded-cap Direct2D progress arc + soft glow pass + glowing tip bead.
    if prog > 0.004 {
        let glow_arc_a = if is_running {
            (40.0 + 26.0 * breath).round() as u8
        } else {
            28
        };
        draw_true_arc(
            dc,
            factory,
            cx,
            cy,
            ring_r,
            start_a,
            sweep,
            stroke_w + 5.5,
            Rgba::new(accent.r, accent.g, accent.b, glow_arc_a),
        )?;
        draw_true_arc(
            dc, factory, cx, cy, ring_r, start_a, sweep, stroke_w, accent,
        )?;

        let tip_a = start_a + sweep;
        let tip = Vector2 {
            X: cx + ring_r * tip_a.cos(),
            Y: cy + ring_r * tip_a.sin(),
        };
        let tip_halo_r = 7.0 + 3.0 * breath;
        let tip_halo_b = make_brush(
            dc,
            Rgba::new(
                accent.r,
                accent.g,
                accent.b,
                (70.0 + 55.0 * breath).round() as u8,
            ),
        )?;
        let tip_core_b = make_brush(dc, Rgba::new(255, 255, 255, 240))?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: tip,
                    radiusX: tip_halo_r,
                    radiusY: tip_halo_r,
                },
                &tip_halo_b,
            );
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: tip,
                    radiusX: 2.8,
                    radiusY: 2.8,
                },
                &tip_core_b,
            );
        }
    }

    // 3g. Center typography: uppercase micro label + large crisp white tabular digits + 4 cycle dots.
    let micro_lbl = match timer.status {
        TimerStatus::Running => match timer.phase {
            TimerPhase::Focus => "FOCUSING",
            TimerPhase::ShortBreak => "SHORT BREAK",
            TimerPhase::LongBreak => "LONG BREAK",
        },
        TimerStatus::Paused => "PAUSED",
        TimerStatus::Expired => "COMPLETE",
        TimerStatus::Idle => match timer.phase {
            TimerPhase::Focus => "FOCUS",
            TimerPhase::ShortBreak => "BREAK",
            TimerPhase::LongBreak => "REST",
        },
    };
    text.draw_text(
        dc,
        micro_lbl,
        D2D_RECT_F {
            left: cx - 56.0,
            top: cy - 39.0,
            right: cx + 56.0,
            bottom: cy - 22.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.0,
            semibold: true,
            centered: true,
        },
    )?;

    let rem = timer.formatted_remaining(monotonic_now_ms());
    let digits_b = as_brush(&make_brush(
        dc,
        if timer.status == TimerStatus::Paused {
            Rgba::new(tok.fg.r, tok.fg.g, tok.fg.b, 210)
        } else {
            tok.fg
        },
    )?)?;
    text.draw_text(
        dc,
        &rem,
        D2D_RECT_F {
            left: cx - 64.0,
            top: cy - 24.0,
            right: cx + 64.0,
            bottom: cy + 20.0,
        },
        &digits_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 35.0,
            semibold: true,
            centered: true,
        },
    )?;
    for d in 0..4u8 {
        let dx = cx - 16.5 + d as f32 * 11.0;
        let dy = cy + 30.0;
        let filled = d < timer.completed_sessions;
        let db = make_brush(
            dc,
            if filled {
                accent
            } else if tok.is_dark {
                Rgba::new(255, 255, 255, 38)
            } else {
                Rgba::new(0, 0, 0, 30)
            },
        )?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: dx, Y: dy },
                    radiusX: 3.1,
                    radiusY: 3.1,
                },
                &db,
            );
        }
    }

    // 4. Balanced symmetrical circular glass controls: (↺)  (−)  ( Hero Play/Pause )  (+)  (⏭)
    let btn_cy = 300.0;
    let draw_glass_circle = |ccx: f32, r: f32, hov: bool| -> Result<()> {
        let bg = make_brush(
            dc,
            if hov {
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 34)
                } else {
                    Rgba::new(0, 0, 0, 22)
                }
            } else if tok.is_dark {
                Rgba::new(255, 255, 255, 16)
            } else {
                Rgba::new(0, 0, 0, 12)
            },
        )?;
        let bd = make_brush(
            dc,
            if hov {
                Rgba::new(255, 255, 255, if tok.is_dark { 46 } else { 32 })
            } else if tok.is_dark {
                Rgba::new(255, 255, 255, 22)
            } else {
                Rgba::new(0, 0, 0, 16)
            },
        )?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: ccx, Y: btn_cy },
                    radiusX: r,
                    radiusY: r,
                },
                &bg,
            );
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: ccx, Y: btn_cy },
                    radiusX: r,
                    radiusY: r,
                },
                &bd,
                0.85,
                None,
            );
        }
        Ok(())
    };

    // 4a. Reset (far-left, cx - 104, r = 18)
    let reset_cx = cx - 104.0;
    let reset_r = Rect::new(reset_cx - 18.0, btn_cy - 18.0, 36.0, 36.0);
    let reset_hov = ui.hovered_action == Some(WidgetAction::TimerReset);
    draw_glass_circle(reset_cx, 18.0, reset_hov)?;
    draw_reset_icon(
        dc,
        factory,
        reset_cx,
        btn_cy,
        15.0,
        if reset_hov { tok.fg } else { tok.fg_muted },
    )?;
    hits.push(WidgetHit {
        rect: reset_r,
        action: WidgetAction::TimerReset,
    });

    // 4b. -1m (left inner, cx - 58, r = 19)
    let minus_cx = cx - 58.0;
    let minus_r = Rect::new(minus_cx - 19.0, btn_cy - 19.0, 38.0, 38.0);
    let minus_hov = ui.hovered_action == Some(WidgetAction::TimerAdjust(-60));
    draw_glass_circle(minus_cx, 19.0, minus_hov)?;
    let minus_b = make_brush(dc, if minus_hov { tok.fg } else { tok.fg_muted })?;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: minus_cx - 5.5,
                Y: btn_cy,
            },
            Vector2 {
                X: minus_cx + 5.5,
                Y: btn_cy,
            },
            &minus_b,
            1.7,
            round_ss.as_ref(),
        );
    }
    hits.push(WidgetHit {
        rect: minus_r,
        action: WidgetAction::TimerAdjust(-60),
    });

    // 4c. Hero Play / Pause circle (dead center cx, r = 27) with tactile press bounce & soft halo.
    let hero_r = 27.0 * ui.anim.press_scale;
    let hero_hit = Rect::new(cx - 27.0, btn_cy - 27.0, 54.0, 54.0);
    let hero_hov = ui.hovered_action == Some(WidgetAction::TimerToggle);
    let hero_halo = make_brush(
        dc,
        Rgba::new(accent.r, accent.g, accent.b, if hero_hov { 68 } else { 42 }),
    )?;
    let hero_bg = make_brush(dc, accent)?;
    let hero_rim = make_brush(dc, Rgba::new(255, 255, 255, if hero_hov { 85 } else { 52 }))?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: btn_cy },
                radiusX: hero_r + 5.0,
                radiusY: hero_r + 5.0,
            },
            &hero_halo,
        );
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: btn_cy },
                radiusX: hero_r,
                radiusY: hero_r,
            },
            &hero_bg,
        );
        dc.DrawEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: btn_cy },
                radiusX: hero_r - 0.5,
                radiusY: hero_r - 0.5,
            },
            &hero_rim,
            0.9,
            None,
        );
    }
    let white_col = Rgba::new(255, 255, 255, 255);
    if is_running {
        draw_pause_icon(dc, cx, btn_cy, 15.5, white_col)?;
    } else {
        draw_play_icon(dc, factory, cx + 1.5, btn_cy, 16.5, white_col)?;
    }
    hits.push(WidgetHit {
        rect: hero_hit,
        action: WidgetAction::TimerToggle,
    });

    // 4d. +1m (right inner, cx + 58, r = 19)
    let plus_cx = cx + 58.0;
    let plus_r = Rect::new(plus_cx - 19.0, btn_cy - 19.0, 38.0, 38.0);
    let plus_hov = ui.hovered_action == Some(WidgetAction::TimerAdjust(60));
    draw_glass_circle(plus_cx, 19.0, plus_hov)?;
    let plus_b = make_brush(dc, if plus_hov { tok.fg } else { tok.fg_muted })?;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: plus_cx - 5.5,
                Y: btn_cy,
            },
            Vector2 {
                X: plus_cx + 5.5,
                Y: btn_cy,
            },
            &plus_b,
            1.7,
            round_ss.as_ref(),
        );
        dc.DrawLine(
            Vector2 {
                X: plus_cx,
                Y: btn_cy - 5.5,
            },
            Vector2 {
                X: plus_cx,
                Y: btn_cy + 5.5,
            },
            &plus_b,
            1.7,
            round_ss.as_ref(),
        );
    }
    hits.push(WidgetHit {
        rect: plus_r,
        action: WidgetAction::TimerAdjust(60),
    });

    // 4e. Next Phase (far-right, cx + 104, r = 18) for clean mathematical symmetry.
    let next_phase = match timer.phase {
        TimerPhase::Focus => TimerPhase::ShortBreak,
        TimerPhase::ShortBreak => TimerPhase::LongBreak,
        TimerPhase::LongBreak => TimerPhase::Focus,
    };
    let skip_cx = cx + 104.0;
    let skip_r = Rect::new(skip_cx - 18.0, btn_cy - 18.0, 36.0, 36.0);
    let skip_act = WidgetAction::TimerPhase(next_phase);
    let skip_hov = ui.hovered_action == Some(skip_act);
    draw_glass_circle(skip_cx, 18.0, skip_hov)?;
    let skip_col = if skip_hov { tok.fg } else { tok.fg_muted };
    draw_play_icon(dc, factory, skip_cx - 2.0, btn_cy, 10.5, skip_col)?;
    let skip_bar_b = make_brush(dc, skip_col)?;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: skip_cx + 4.5,
                Y: btn_cy - 4.8,
            },
            Vector2 {
                X: skip_cx + 4.5,
                Y: btn_cy + 4.8,
            },
            &skip_bar_b,
            1.5,
            round_ss.as_ref(),
        );
    }
    hits.push(WidgetHit {
        rect: skip_r,
        action: skip_act,
    });

    // 5. Clean borderless frosted preset chips along bottom: 5m | 15m | 25m | 45m.
    let py = 342.0;
    let pg = 8.0;
    let pw = (cw - pg * 3.0) / 4.0;
    let labels = ["5m", "15m", "25m", "45m"];
    for (idx, (lbl, &(_, secs))) in labels.iter().zip(TIMER_PRESETS_SEC.iter()).enumerate() {
        let pr = Rect::new(pad + idx as f32 * (pw + pg), py, pw, 28.0);
        let act = WidgetAction::TimerPreset(idx);
        let active_p = timer.total_ms == secs * 1000 && timer.status == TimerStatus::Idle;
        let hov = ui.hovered_action == Some(act);
        let pb = make_brush(
            dc,
            if active_p {
                Rgba::new(accent.r, accent.g, accent.b, 38)
            } else if hov {
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 28)
                } else {
                    Rgba::new(0, 0, 0, 18)
                }
            } else if tok.is_dark {
                Rgba::new(255, 255, 255, 13)
            } else {
                Rgba::new(0, 0, 0, 9)
            },
        )?;
        fill_rr(dc, pr, 14.0, &pb);
        if active_p {
            let bd = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, 105))?;
            stroke_rr(dc, pr, 14.0, &bd, 0.8);
        }
        text.draw_text(
            dc,
            lbl,
            D2D_RECT_F {
                left: pr.x,
                top: pr.y,
                right: pr.right(),
                bottom: pr.bottom(),
            },
            if active_p || hov { &fg } else { &muted },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.5,
                semibold: active_p,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: pr,
            action: act,
        });
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_notes(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    notes: &NotesState,
    shelf: &ShelfState,
    hovered: Option<WidgetAction>,
    copied_toast: bool,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    use super::clipboard_icons::{
        draw_copy_mini_icon, draw_shelf_file_icon, draw_trash_icon, draw_upload_drop_icon,
    };
    use crate::widgets::shelf::format_file_size;

    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let pad = 14.0;
    let split_x = 344.0; // Left: 344 DIP Notes | Right: 256 DIP File Hold Shelf (total 600 DIP)
    let left_w = split_x - pad - 10.0;
    let right_x = split_x + 12.0;
    let right_w = lw - right_x - pad;

    // Vertical hairline divider between Notes & File Shelf.
    let div_b = make_brush(dc, tok.divider)?;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: split_x,
                Y: 14.0,
            },
            Vector2 {
                X: split_x,
                Y: lh - 14.0,
            },
            &div_b,
            1.0,
            None,
        );
    }

    // ─────────────────── LEFT SIDE: SAVED MULTI-NOTES ───────────────────
    text.draw_text(
        dc,
        "Notes",
        D2D_RECT_F {
            left: pad,
            top: 12.0,
            right: pad + 72.0,
            bottom: 34.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 1.0,
            semibold: true,
            centered: false,
        },
    )?;

    // Header actions: [+ New] [Copy] [Del/Del?]
    let del_confirming = notes.confirm_delete_id == Some(notes.active_id);
    let del_w = if del_confirming { 40.0 } else { 24.0 };
    let del_r = Rect::new(pad + left_w - del_w, 11.0, del_w, 24.0);
    let copy_r = Rect::new(del_r.x - 28.0, 11.0, 24.0, 24.0);
    let new_r = Rect::new(copy_r.x - 52.0, 11.0, 48.0, 24.0);

    let new_hov = hovered == Some(WidgetAction::NoteNew);
    let nb = make_brush(
        dc,
        if new_hov {
            Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 85)
        } else {
            tok.control_bg
        },
    )?;
    fill_rr(dc, new_r, 8.0, &nb);
    text.draw_text(
        dc,
        "+ New",
        D2D_RECT_F {
            left: new_r.x,
            top: new_r.y,
            right: new_r.right(),
            bottom: new_r.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.5,
            semibold: true,
            centered: true,
        },
    )?;
    hits.push(WidgetHit {
        rect: new_r,
        action: WidgetAction::NoteNew,
    });

    let copy_hov = hovered == Some(WidgetAction::NoteCopy);
    if copy_hov {
        let cb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, copy_r, 8.0, &cb);
    }
    draw_copy_mini_icon(
        dc,
        copy_r.x + 12.0,
        copy_r.y + 12.0,
        13.5,
        if copied_toast || copy_hov {
            tok.accent
        } else {
            tok.fg_muted
        },
    )?;
    hits.push(WidgetHit {
        rect: copy_r,
        action: WidgetAction::NoteCopy,
    });

    let del_act = WidgetAction::NoteDelete(notes.active_id);
    let del_hov = hovered == Some(del_act);
    if del_confirming || del_hov {
        let db = make_brush(
            dc,
            if del_confirming {
                Rgba::new(0xF8, 0x71, 0x71, 228)
            } else {
                tok.control_hover
            },
        )?;
        fill_rr(dc, del_r, 8.0, &db);
    }
    if del_confirming {
        let wb = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
        text.draw_text(
            dc,
            "Del?",
            D2D_RECT_F {
                left: del_r.x,
                top: del_r.y,
                right: del_r.right(),
                bottom: del_r.bottom(),
            },
            &wb,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 1.0,
                semibold: true,
                centered: true,
            },
        )?;
    } else {
        draw_trash_icon(
            dc,
            del_r.x + 12.0,
            del_r.y + 12.0,
            12.5,
            if del_hov {
                Rgba::new(0xF8, 0x71, 0x71, 255)
            } else {
                tok.fg_muted
            },
        )?;
    }
    hits.push(WidgetHit {
        rect: del_r,
        action: del_act,
    });

    // Horizontal saved-note pill tabs strip (up to 4 visible tabs comfortably).
    let tab_y = 42.0;
    let mut tx = pad;
    let tab_max_x = pad + left_w;
    for note in notes.notes.iter().take(5) {
        let title = note.tab_title();
        let tw = (title.chars().count() as f32 * 6.0 + 18.0).clamp(48.0, 96.0);
        if tx + tw > tab_max_x {
            break;
        }
        let tr = Rect::new(tx, tab_y, tw, 24.0);
        let act = WidgetAction::NoteSelect(note.id);
        let selected = note.id == notes.active_id;
        let hov = hovered == Some(act);
        let tb = make_brush(
            dc,
            if selected {
                Rgba::new(
                    tok.accent.r,
                    tok.accent.g,
                    tok.accent.b,
                    if tok.is_dark { 62 } else { 42 },
                )
            } else if hov {
                tok.control_hover
            } else {
                tok.control_bg
            },
        )?;
        fill_rr(dc, tr, 12.0, &tb);
        if selected {
            let tbd = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 130))?;
            stroke_rr(dc, tr, 12.0, &tbd, 0.85);
        }
        text.draw_text(
            dc,
            &title,
            D2D_RECT_F {
                left: tr.x + 6.0,
                top: tr.y,
                right: tr.right() - 6.0,
                bottom: tr.bottom(),
            },
            if selected || hov { &fg } else { &muted },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
                semibold: selected,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: tr,
            action: act,
        });
        tx += tw + 6.0;
    }

    // Main scratchpad glass card (native multiline Win32 EDIT sits cleanly inside it!).
    let card = Rect::new(pad, 74.0, left_w, lh - 102.0);
    draw_bento_card(dc, card, 12.0, false, tok)?;
    if notes.text.is_empty() {
        text.draw_text(
            dc,
            "Write a note… (saved automatically)",
            D2D_RECT_F {
                left: card.x + 12.0,
                top: card.y + 10.0,
                right: card.right() - 12.0,
                bottom: card.y + 30.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: false,
                centered: false,
            },
        )?;
    }

    // Quiet left footer: status + note count + word count.
    let err_b = as_brush(&make_brush(dc, tok.status_err)?)?;
    let (status_lbl, status_brush) = if notes.last_error.is_some() {
        ("Error", &err_b)
    } else if copied_toast {
        ("Copied!", &fg)
    } else if notes.dirty {
        ("Saving…", &muted)
    } else {
        ("Saved", &muted)
    };
    let n_count = notes.notes.len();
    let w_count = notes.active_note().map(|n| n.word_count()).unwrap_or(0);
    text.draw_text(
        dc,
        &format!(
            "{status_lbl} · {n_count} {}",
            if n_count == 1 { "note" } else { "notes" }
        ),
        D2D_RECT_F {
            left: pad + 2.0,
            top: lh - 22.0,
            right: pad + 180.0,
            bottom: lh - 6.0,
        },
        status_brush,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.5,
            semibold: copied_toast,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &format!("{w_count} words"),
        D2D_RECT_F {
            left: pad + left_w - 86.0,
            top: lh - 22.0,
            right: pad + left_w - 2.0,
            bottom: lh - 6.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.5,
            semibold: false,
            centered: false,
        },
    )?;

    // ─────────────────── RIGHT SIDE: FILE HOLD / DROP SHELF ───────────────────
    text.draw_text(
        dc,
        "File Shelf",
        D2D_RECT_F {
            left: right_x,
            top: 12.0,
            right: right_x + 110.0,
            bottom: 34.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 1.0,
            semibold: true,
            centered: false,
        },
    )?;

    // Header actions: [+] Add File, [Clear/Clear?]
    let clr_w = if shelf.confirm_clear { 46.0 } else { 24.0 };
    let clr_r = Rect::new(right_x + right_w - clr_w, 11.0, clr_w, 24.0);
    let add_r = Rect::new(clr_r.x - 28.0, 11.0, 24.0, 24.0);
    let add_hov = hovered == Some(WidgetAction::ShelfAddFile);
    let ab = make_brush(
        dc,
        if add_hov {
            Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 85)
        } else {
            tok.control_bg
        },
    )?;
    fill_rr(dc, add_r, 8.0, &ab);
    text.draw_text(
        dc,
        "+",
        D2D_RECT_F {
            left: add_r.x,
            top: add_r.y - 1.0,
            right: add_r.right(),
            bottom: add_r.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 14.0,
            semibold: true,
            centered: true,
        },
    )?;
    hits.push(WidgetHit {
        rect: add_r,
        action: WidgetAction::ShelfAddFile,
    });

    if !shelf.items.is_empty() {
        let clr_hov = hovered == Some(WidgetAction::ShelfClear);
        if shelf.confirm_clear || clr_hov {
            let cb = make_brush(
                dc,
                if shelf.confirm_clear {
                    Rgba::new(0xF8, 0x71, 0x71, 228)
                } else {
                    tok.control_hover
                },
            )?;
            fill_rr(dc, clr_r, 8.0, &cb);
        }
        if shelf.confirm_clear {
            let wb = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
            text.draw_text(
                dc,
                "Clear?",
                D2D_RECT_F {
                    left: clr_r.x,
                    top: clr_r.y,
                    right: clr_r.right(),
                    bottom: clr_r.bottom(),
                },
                &wb,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 1.0,
                    semibold: true,
                    centered: true,
                },
            )?;
        } else {
            draw_trash_icon(
                dc,
                clr_r.x + 12.0,
                clr_r.y + 12.0,
                12.5,
                if clr_hov {
                    Rgba::new(0xF8, 0x71, 0x71, 255)
                } else {
                    tok.fg_muted
                },
            )?;
        }
        hits.push(WidgetHit {
            rect: clr_r,
            action: WidgetAction::ShelfClear,
        });
    }

    // Shelf held-file cards + drop zone!
    let shelf_top = 42.0;
    let shelf_bottom = lh - 28.0;
    let mut sy = shelf_top;

    if shelf.items.is_empty() {
        let dz = Rect::new(right_x, shelf_top, right_w, shelf_bottom - shelf_top);
        let dz_bg = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, 10)
            } else {
                Rgba::new(0, 0, 0, 6)
            },
        )?;
        let dz_bd = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 110))?;
        fill_rr(dc, dz, 14.0, &dz_bg);
        stroke_rr(dc, dz, 14.0, &dz_bd, 1.25);
        draw_upload_drop_icon(
            dc,
            factory,
            dz.x + dz.w * 0.5,
            dz.y + dz.h * 0.40,
            34.0,
            tok.accent,
        )?;
        text.draw_text(
            dc,
            "Drop files here to hold",
            D2D_RECT_F {
                left: dz.x + 10.0,
                top: dz.y + dz.h * 0.54,
                right: dz.right() - 10.0,
                bottom: dz.y + dz.h * 0.66,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY - 0.5,
                semibold: true,
                centered: true,
            },
        )?;
        text.draw_text(
            dc,
            "Drag out anytime to\nWhatsApp, Discord, Explorer",
            D2D_RECT_F {
                left: dz.x + 10.0,
                top: dz.y + dz.h * 0.66,
                right: dz.right() - 10.0,
                bottom: dz.y + dz.h * 0.85,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
                semibold: false,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: dz,
            action: WidgetAction::ShelfAddFile,
        });
    } else {
        for item in shelf.items.iter().take(4) {
            if sy + 52.0 > shelf_bottom {
                break;
            }
            let cr = Rect::new(right_x, sy, right_w, 50.0);
            let open_act = WidgetAction::ShelfOpen(item.id);
            let rem_act = WidgetAction::ShelfRemove(item.id);
            let is_hov = hovered == Some(open_act) || hovered == Some(rem_act);
            let exists = item.exists();
            let cbg = make_brush(
                dc,
                if !exists {
                    Rgba::new(0xF8, 0x71, 0x71, 24)
                } else if is_hov {
                    if tok.is_dark {
                        Rgba::new(255, 255, 255, 26)
                    } else {
                        Rgba::new(0, 0, 0, 16)
                    }
                } else if tok.is_dark {
                    Rgba::new(255, 255, 255, 14)
                } else {
                    Rgba::new(0, 0, 0, 9)
                },
            )?;
            let cbd = make_brush(
                dc,
                if is_hov {
                    Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 130)
                } else {
                    tok.border_subtle
                },
            )?;
            fill_rr(dc, cr, 10.0, &cbg);
            stroke_rr(dc, cr, 10.0, &cbd, 0.85);

            // Real image preview thumbnail or crisp colored file-type badge.
            let ic_cx = cr.x + 24.0;
            let ic_cy = cr.y + cr.h * 0.5;
            let mut drew_thumb = false;
            if exists
                && item.is_previewable_image()
                && let Ok(bytes) = std::fs::read(&item.path)
            {
                let arc: std::sync::Arc<[u8]> = std::sync::Arc::from(bytes);
                let key = format!("shelf_{}", item.id);
                if let Some(bmp) = crate::media::art::get_or_decode_bitmap(dc, &key, &arc) {
                    crate::media::art::draw_rounded_bitmap(
                        dc,
                        &bmp,
                        Rect::new(cr.x + 9.0, cr.y + 10.0, 30.0, 30.0),
                        6.0,
                    );
                    drew_thumb = true;
                }
            }
            if !drew_thumb {
                draw_shelf_file_icon(dc, factory, ic_cx, ic_cy, 30.0, item.kind())?;
            }

            let disp_name = crate::ui::layout::elide_text(&item.name, 20);
            text.draw_text(
                dc,
                &disp_name,
                D2D_RECT_F {
                    left: cr.x + 46.0,
                    top: cr.y + 8.0,
                    right: cr.right() - 26.0,
                    bottom: cr.y + 27.0,
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: true,
                    centered: false,
                },
            )?;
            let sub = if !exists {
                "File moved or missing".to_owned()
            } else if is_hov {
                "Drag out to share".to_owned()
            } else if item.is_dir {
                "Folder · Drag out".to_owned()
            } else {
                format!("{} · Drag out", format_file_size(item.size_bytes))
            };
            text.draw_text(
                dc,
                &sub,
                D2D_RECT_F {
                    left: cr.x + 46.0,
                    top: cr.y + 26.0,
                    right: cr.right() - 26.0,
                    bottom: cr.y + 42.0,
                },
                if !exists { &err_b } else { &muted },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: 9.5,
                    semibold: is_hov && exists,
                    centered: false,
                },
            )?;

            // Remove (×) button removes from shelf ONLY — never deletes real file!
            let rem_r = Rect::new(cr.right() - 23.0, cr.y + 15.0, 18.0, 20.0);
            let rb = make_brush(
                dc,
                if hovered == Some(rem_act) {
                    Rgba::new(0xF8, 0x71, 0x71, 240)
                } else {
                    tok.fg_muted
                },
            )?;
            unsafe {
                dc.DrawLine(
                    Vector2 {
                        X: rem_r.x + 5.0,
                        Y: rem_r.y + 6.0,
                    },
                    Vector2 {
                        X: rem_r.x + 13.0,
                        Y: rem_r.y + 14.0,
                    },
                    &rb,
                    1.35,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        X: rem_r.x + 13.0,
                        Y: rem_r.y + 6.0,
                    },
                    Vector2 {
                        X: rem_r.x + 5.0,
                        Y: rem_r.y + 14.0,
                    },
                    &rb,
                    1.35,
                    None,
                );
            }
            hits.push(WidgetHit {
                rect: rem_r,
                action: rem_act,
            });
            hits.push(WidgetHit {
                rect: cr,
                action: open_act,
            });
            sy += 56.0;
        }

        // Compact persistent drop strip below held items so you can keep dropping more!
        if sy + 36.0 <= shelf_bottom {
            let dz = Rect::new(right_x, sy, right_w, (shelf_bottom - sy).max(36.0));
            let dz_bg = make_brush(
                dc,
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 8)
                } else {
                    Rgba::new(0, 0, 0, 5)
                },
            )?;
            let dz_bd = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 85))?;
            fill_rr(dc, dz, 10.0, &dz_bg);
            stroke_rr(dc, dz, 10.0, &dz_bd, 1.0);
            text.draw_text(
                dc,
                "Drop more files here",
                D2D_RECT_F {
                    left: dz.x + 8.0,
                    top: dz.y,
                    right: dz.right() - 8.0,
                    bottom: dz.bottom(),
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 0.5,
                    semibold: false,
                    centered: true,
                },
            )?;
            hits.push(WidgetHit {
                rect: dz,
                action: WidgetAction::ShelfAddFile,
            });
        }
    }

    // Quiet right footer.
    let held_n = shelf.items.len();
    text.draw_text(
        dc,
        &format!("{held_n} held · Saved locally"),
        D2D_RECT_F {
            left: right_x + 2.0,
            top: lh - 22.0,
            right: right_x + right_w,
            bottom: lh - 6.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.5,
            semibold: false,
            centered: false,
        },
    )?;

    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_weather(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    cache: Option<&WeatherCache>,
    unit: WeatherUnit,
    ui: &crate::widgets::weather::WeatherUiState,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    use super::timer_icons::make_round_stroke;
    use super::weather_icons::{
        draw_location_pin, draw_refresh_icon, draw_search_icon, draw_weather_icon,
    };
    use crate::widgets::weather::WmoKind;

    let kind = cache
        .map(WeatherCache::kind)
        .unwrap_or(WmoKind::PartlyCloudy);
    let is_day = cache.map(|c| c.is_day).unwrap_or(true);
    let phase = ui.anim.phase;
    let lightning = if kind == WmoKind::Thunderstorm {
        ui.anim.lightning_flash()
    } else {
        0.0
    };

    // 1. Living atmospheric gradient wash layered over WinBar's frosted glass.
    let (sky_top, sky_bot) = ui.anim.current_sky(kind, is_day);
    let top_a = if tok.is_dark { 0.56 } else { 0.34 };
    let bot_a = if tok.is_dark { 0.42 } else { 0.24 };
    let stops = [
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 0.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: sky_top.r as f32 / 255.0,
                g: sky_top.g as f32 / 255.0,
                b: sky_top.b as f32 / 255.0,
                a: top_a,
            },
        },
        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
            position: 1.0,
            color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                r: sky_bot.r as f32 / 255.0,
                g: sky_bot.g as f32 / 255.0,
                b: sky_bot.b as f32 / 255.0,
                a: bot_a,
            },
        },
    ];
    if let Ok(sc) = unsafe {
        windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateGradientStopCollection(
            dc,
            &stops,
            windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
            windows::Win32::Graphics::Direct2D::D2D1_EXTEND_MODE_CLAMP,
        )
    } {
        let props = windows::Win32::Graphics::Direct2D::D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: 0.0, Y: 0.0 },
            endPoint: Vector2 {
                X: lw * 0.25,
                Y: lh,
            },
        };
        if let Ok(grad) = unsafe { dc.CreateLinearGradientBrush(&props, None, &sc) } {
            unsafe {
                dc.FillRoundedRectangle(
                    &windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 0.0,
                            top: 0.0,
                            right: lw,
                            bottom: lh,
                        },
                        radiusX: 8.0,
                        radiusY: 8.0,
                    },
                    &grad,
                );
            }
        }
    }
    if lightning > 0.08 {
        let flash_b = make_brush(
            dc,
            Rgba::new(220, 232, 255, (lightning * 52.0).round() as u8),
        )?;
        fill_rr(dc, Rect::new(0.0, 0.0, lw, lh), 8.0, &flash_b);
    }

    let fg_col = if tok.is_dark {
        tok.fg
    } else {
        Rgba::new(20, 24, 34, 255)
    };
    let muted_col = if tok.is_dark {
        Rgba::new(226, 232, 244, 178)
    } else {
        Rgba::new(40, 48, 64, 180)
    };
    let fg = as_brush(&make_brush(dc, fg_col)?)?;
    let muted = as_brush(&make_brush(dc, muted_col)?)?;
    let card_bg_col = if tok.is_dark {
        Rgba::new(255, 255, 255, 16)
    } else {
        Rgba::new(255, 255, 255, 118)
    };
    let card_bd_col = if tok.is_dark {
        Rgba::new(255, 255, 255, 26)
    } else {
        Rgba::new(0, 0, 0, 18)
    };
    let pad = 16.0;
    let cw = lw - pad * 2.0;

    let draw_glass_box = |rect: Rect, r: f32| -> Result<()> {
        let b = make_brush(dc, card_bg_col)?;
        let bd = make_brush(dc, card_bd_col)?;
        fill_rr(dc, rect, r, &b);
        stroke_rr(dc, rect, r, &bd, 0.75);
        Ok(())
    };

    // 2. Header: City selector pill + [°C/°F] + [↻] + [🔍]
    let search_btn_r = Rect::new(lw - pad - 26.0, 12.0, 26.0, 26.0);
    let refresh_btn_r = Rect::new(search_btn_r.x - 32.0, 12.0, 26.0, 26.0);
    let unit_btn_r = Rect::new(refresh_btn_r.x - 40.0, 13.0, 34.0, 24.0);
    let city_max_w = (unit_btn_r.x - pad - 8.0).max(80.0);
    let city_name = cache.map(WeatherCache::display_city).unwrap_or("Set City");
    let city_r = Rect::new(pad, 12.0, city_max_w, 26.0);
    if ui.hovered_action == Some(WidgetAction::WeatherToggleSearch) {
        let hb = make_brush(dc, Rgba::new(255, 255, 255, 26))?;
        fill_rr(dc, city_r, 9.0, &hb);
    }
    draw_location_pin(dc, factory, city_r.x + 9.0, city_r.y + 13.0, 13.0, fg_col)?;
    text.draw_text(
        dc,
        city_name,
        D2D_RECT_F {
            left: city_r.x + 21.0,
            top: city_r.y,
            right: city_r.right() - 4.0,
            bottom: city_r.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY + 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    hits.push(WidgetHit {
        rect: city_r,
        action: WidgetAction::WeatherToggleSearch,
    });

    // °C / °F pill
    let unit_hov = ui.hovered_action == Some(WidgetAction::WeatherToggleUnit);
    let ub = make_brush(
        dc,
        if unit_hov {
            Rgba::new(255, 255, 255, 38)
        } else {
            card_bg_col
        },
    )?;
    let ubd = make_brush(dc, card_bd_col)?;
    fill_rr(dc, unit_btn_r, 12.0, &ub);
    stroke_rr(dc, unit_btn_r, 12.0, &ubd, 0.75);
    text.draw_text(
        dc,
        unit.symbol(),
        D2D_RECT_F {
            left: unit_btn_r.x,
            top: unit_btn_r.y,
            right: unit_btn_r.right(),
            bottom: unit_btn_r.bottom(),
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
        rect: unit_btn_r,
        action: WidgetAction::WeatherToggleUnit,
    });

    // Refresh circular button (smooth 360° spin while fetching)
    let ref_hov = ui.hovered_action == Some(WidgetAction::WeatherRefresh);
    let rb = make_brush(
        dc,
        if ref_hov {
            Rgba::new(255, 255, 255, 38)
        } else {
            card_bg_col
        },
    )?;
    fill_rr(dc, refresh_btn_r, 13.0, &rb);
    draw_refresh_icon(
        dc,
        factory,
        refresh_btn_r.x + 13.0,
        refresh_btn_r.y + 13.0,
        13.5,
        ui.anim.refresh_spin_deg,
        if ref_hov || ui.is_refreshing {
            fg_col
        } else {
            muted_col
        },
    )?;
    hits.push(WidgetHit {
        rect: refresh_btn_r,
        action: WidgetAction::WeatherRefresh,
    });

    // Search city toggle circular button
    let sea_hov = ui.hovered_action == Some(WidgetAction::WeatherToggleSearch);
    let sb = make_brush(
        dc,
        if ui.search_open {
            Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 85)
        } else if sea_hov {
            Rgba::new(255, 255, 255, 38)
        } else {
            card_bg_col
        },
    )?;
    fill_rr(dc, search_btn_r, 13.0, &sb);
    draw_search_icon(
        dc,
        factory,
        search_btn_r.x + 13.0,
        search_btn_r.y + 13.0,
        13.0,
        if ui.search_open || sea_hov {
            fg_col
        } else {
            muted_col
        },
    )?;
    hits.push(WidgetHit {
        rect: search_btn_r,
        action: WidgetAction::WeatherToggleSearch,
    });

    // 3. Hero living weather scene + temperature + condition + H/L/Feels
    let hero_y = 48.0;
    draw_weather_icon(
        dc,
        factory,
        pad + 38.0,
        hero_y + 39.0,
        64.0,
        kind,
        is_day,
        phase,
        lightning,
    )?;

    let hero_temp = cache
        .map(|c| format_temp_short(c.temp_c, unit))
        .unwrap_or_else(|| "--°".to_owned());
    text.draw_text(
        dc,
        &hero_temp,
        D2D_RECT_F {
            left: pad + 88.0,
            top: hero_y + 2.0,
            right: pad + 188.0,
            bottom: hero_y + 54.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 44.0,
            semibold: true,
            centered: false,
        },
    )?;
    let cond_str = cache
        .map(|c| c.condition.as_str())
        .unwrap_or("Offline · Tap refresh");
    text.draw_text(
        dc,
        cond_str,
        D2D_RECT_F {
            left: pad + 184.0,
            top: hero_y + 16.0,
            right: lw - pad,
            bottom: hero_y + 38.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY + 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    let meta_str = if let Some(c) = cache {
        let mut parts = Vec::new();
        if let Some((hi, lo)) = c.today_hi_lo() {
            parts.push(format!(
                "H:{}  L:{}",
                format_temp_short(hi, unit),
                format_temp_short(lo, unit)
            ));
        }
        if let Some(fl) = c.feels_like_c {
            parts.push(format!("Feels {}", format_temp_short(fl, unit)));
        }
        if parts.is_empty() {
            "Tap ↻ to update forecast".to_owned()
        } else {
            parts.join("  ·  ")
        }
    } else {
        "Search a city or tap ↻".to_owned()
    };
    text.draw_text(
        dc,
        &meta_str,
        D2D_RECT_F {
            left: pad + 90.0,
            top: hero_y + 54.0,
            right: lw - pad,
            bottom: hero_y + 74.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;

    // 4. Hourly forecast card with animated bezier temperature sparkline
    let hr_card = Rect::new(pad, 132.0, cw, 94.0);
    draw_glass_box(hr_card, 13.0)?;
    text.draw_text(
        dc,
        "HOURLY",
        D2D_RECT_F {
            left: hr_card.x + 12.0,
            top: hr_card.y + 6.0,
            right: hr_card.right() - 12.0,
            bottom: hr_card.y + 20.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.0,
            semibold: true,
            centered: false,
        },
    )?;

    if let Some(c) = cache
        && !c.hourly.is_empty()
    {
        let n = c.hourly.len().min(6);
        let col_w = (hr_card.w - 16.0) / n as f32;
        let mut t_min = f64::INFINITY;
        let mut t_max = f64::NEG_INFINITY;
        for h in c.hourly.iter().take(n) {
            t_min = t_min.min(h.temp_c);
            t_max = t_max.max(h.temp_c);
        }
        let span = (t_max - t_min).max(1.0);
        let spark_top = hr_card.y + 68.0;
        let spark_h = 16.0;
        let mut pts = Vec::with_capacity(n);

        for (i, h) in c.hourly.iter().take(n).enumerate() {
            let col_x = hr_card.x + 8.0 + i as f32 * col_w;
            let cx = col_x + col_w * 0.5;
            text.draw_text(
                dc,
                &h.label,
                D2D_RECT_F {
                    left: col_x,
                    top: hr_card.y + 20.0,
                    right: col_x + col_w,
                    bottom: hr_card.y + 33.0,
                },
                if i == 0 { &fg } else { &muted },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: 9.5,
                    semibold: i == 0,
                    centered: true,
                },
            )?;
            let hk = crate::widgets::weather::WmoKind::from_wmo(h.weather_code);
            draw_weather_icon(
                dc,
                factory,
                cx,
                hr_card.y + 42.0,
                16.0,
                hk,
                h.is_day,
                phase,
                0.0,
            )?;
            let t_lbl = format_temp_short(h.temp_c, unit);
            text.draw_text(
                dc,
                &t_lbl,
                D2D_RECT_F {
                    left: col_x,
                    top: hr_card.y + 52.0,
                    right: col_x + col_w,
                    bottom: hr_card.y + 67.0,
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: 10.5,
                    semibold: i == 0,
                    centered: true,
                },
            )?;
            let norm = ((h.temp_c - t_min) / span) as f32;
            let sy = spark_top + spark_h * (1.0 - norm);
            pts.push(Vector2 { X: cx, Y: sy });
        }

        // Smooth sparkline revealed left-to-right on popup open!
        let rev = 1.0 - (1.0 - ui.anim.spark_reveal.clamp(0.0, 1.0)).powi(3);
        let clip_r = hr_card.x + hr_card.w * rev;
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: hr_card.x + 2.0,
                    top: spark_top - 6.0,
                    right: clip_r,
                    bottom: hr_card.bottom() - 2.0,
                },
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }
        let line_b = make_brush(dc, Rgba::new(0x7D, 0xD3, 0xFC, 210))?;
        let rss = make_round_stroke(factory);
        for w in pts.windows(2) {
            unsafe {
                dc.DrawLine(w[0], w[1], &line_b, 1.75, rss.as_ref());
            }
        }
        let dot_b = make_brush(dc, Rgba::new(255, 255, 255, 240))?;
        for (i, p) in pts.iter().enumerate() {
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: *p,
                        radiusX: if i == 0 { 2.8 } else { 1.9 },
                        radiusY: if i == 0 { 2.8 } else { 1.9 },
                    },
                    if i == 0 { &dot_b } else { &line_b },
                );
            }
        }
        unsafe {
            dc.PopAxisAlignedClip();
        }
    } else {
        text.draw_text(
            dc,
            "Hourly forecast loads automatically when online",
            D2D_RECT_F {
                left: hr_card.x + 12.0,
                top: hr_card.y + 34.0,
                right: hr_card.right() - 12.0,
                bottom: hr_card.bottom() - 12.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: true,
            },
        )?;
    }

    // 5. Four compact bento metric tiles: Humidity · Wind · UV · Pressure
    let my = 236.0;
    let mg = 8.0;
    let mw = (cw - mg * 3.0) / 4.0;
    let hum_val = cache
        .and_then(|c| c.humidity_pct)
        .map(|v| format!("{v}%"))
        .unwrap_or_else(|| "--".to_owned());
    let wind_val = cache
        .and_then(|c| c.wind_kph)
        .map(|v| format!("{:.0}", v.round()))
        .unwrap_or_else(|| "--".to_owned());
    let uv_val = cache
        .and_then(|c| c.uv_index)
        .map(|v| format!("{:.0}", v.round()))
        .unwrap_or_else(|| "--".to_owned());
    let uv_sub = match cache.and_then(|c| c.uv_index) {
        Some(v) if v < 3.0 => "Low",
        Some(v) if v < 6.0 => "Mod",
        Some(v) if v < 8.0 => "High",
        Some(_) => "Very Hi",
        None => "UV",
    };
    let pres_val = cache
        .and_then(|c| c.pressure_hpa)
        .map(|v| format!("{:.0}", v.round()))
        .unwrap_or_else(|| "--".to_owned());
    let metrics = [
        ("HUMID", hum_val, "Moisture"),
        ("WIND", wind_val, "km/h"),
        ("UV IDX", uv_val, uv_sub),
        ("PRESS", pres_val, "hPa"),
    ];
    for (i, (k, val, sub)) in metrics.iter().enumerate() {
        let mr = Rect::new(pad + i as f32 * (mw + mg), my, mw, 56.0);
        draw_glass_box(mr, 11.0)?;
        text.draw_text(
            dc,
            k,
            D2D_RECT_F {
                left: mr.x + 4.0,
                top: mr.y + 6.0,
                right: mr.right() - 4.0,
                bottom: mr.y + 18.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 8.5,
                semibold: true,
                centered: true,
            },
        )?;
        text.draw_text(
            dc,
            val,
            D2D_RECT_F {
                left: mr.x + 4.0,
                top: mr.y + 18.0,
                right: mr.right() - 4.0,
                bottom: mr.y + 39.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 15.0,
                semibold: true,
                centered: true,
            },
        )?;
        text.draw_text(
            dc,
            sub,
            D2D_RECT_F {
                left: mr.x + 4.0,
                top: mr.y + 38.0,
                right: mr.right() - 4.0,
                bottom: mr.bottom() - 4.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 9.0,
                semibold: false,
                centered: true,
            },
        )?;
    }

    // 6. 5-Day forecast card with gradient min→max range bars
    let dy = 302.0;
    let d_card = Rect::new(pad, dy, cw, 126.0);
    draw_glass_box(d_card, 13.0)?;
    text.draw_text(
        dc,
        "5-DAY FORECAST",
        D2D_RECT_F {
            left: d_card.x + 12.0,
            top: d_card.y + 6.0,
            right: d_card.right() - 12.0,
            bottom: d_card.y + 20.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.0,
            semibold: true,
            centered: false,
        },
    )?;

    if let Some(c) = cache
        && !c.daily.is_empty()
    {
        let (wk_lo, wk_hi) = c.week_temp_bounds();
        let trk_b = make_brush(
            dc,
            Rgba::new(255, 255, 255, if tok.is_dark { 26 } else { 32 }),
        )?;
        let dot_b = make_brush(dc, Rgba::new(255, 255, 255, 250))?;
        for (i, d) in c.daily.iter().take(5).enumerate() {
            let ry = d_card.y + 22.0 + i as f32 * 20.0;
            text.draw_text(
                dc,
                &d.day_label,
                D2D_RECT_F {
                    left: d_card.x + 12.0,
                    top: ry,
                    right: d_card.x + 56.0,
                    bottom: ry + 20.0,
                },
                if i == 0 { &fg } else { &muted },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: i == 0,
                    centered: false,
                },
            )?;
            let dk = crate::widgets::weather::WmoKind::from_wmo(d.weather_code);
            draw_weather_icon(
                dc,
                factory,
                d_card.x + 70.0,
                ry + 10.0,
                15.0,
                dk,
                true,
                phase,
                0.0,
            )?;
            let lo_s = format_temp_short(d.min_c, unit);
            let hi_s = format_temp_short(d.max_c, unit);
            text.draw_text(
                dc,
                &lo_s,
                D2D_RECT_F {
                    left: d_card.x + 86.0,
                    top: ry,
                    right: d_card.x + 118.0,
                    bottom: ry + 20.0,
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION,
                    semibold: false,
                    centered: true,
                },
            )?;
            let bar_x = d_card.x + 122.0;
            let bar_w = 114.0;
            let bar_y = ry + 8.0;
            fill_rr(dc, Rect::new(bar_x, bar_y, bar_w, 4.0), 2.0, &trk_b);
            let (s_frac, w_frac) = range_bar_span(d.min_c, d.max_c, wk_lo, wk_hi);
            let rx = bar_x + s_frac * bar_w;
            let rw = (w_frac * bar_w).max(6.0);
            let bar_stops = [
                windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                        r: 0.34,
                        g: 0.72,
                        b: 0.98,
                        a: 1.0,
                    },
                },
                windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                        r: 0.99,
                        g: 0.73,
                        b: 0.24,
                        a: 1.0,
                    },
                },
            ];
            if let Ok(sc) = unsafe {
                windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateGradientStopCollection(
                    dc,
                    &bar_stops,
                    windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
                    windows::Win32::Graphics::Direct2D::D2D1_EXTEND_MODE_CLAMP,
                )
            } {
                let gprops =
                    windows::Win32::Graphics::Direct2D::D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: Vector2 { X: bar_x, Y: bar_y },
                        endPoint: Vector2 {
                            X: bar_x + bar_w,
                            Y: bar_y,
                        },
                    };
                if let Ok(gb) = unsafe { dc.CreateLinearGradientBrush(&gprops, None, &sc) } {
                    unsafe {
                        dc.FillRoundedRectangle(
                            &windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: rx,
                                    top: bar_y,
                                    right: rx + rw,
                                    bottom: bar_y + 4.0,
                                },
                                radiusX: 2.0,
                                radiusY: 2.0,
                            },
                            &gb,
                        );
                    }
                }
            }
            if i == 0 {
                let span = (wk_hi - wk_lo).max(0.5);
                let cur_f = ((c.temp_c - wk_lo) / span).clamp(0.0, 1.0) as f32;
                let dx = bar_x + cur_f * bar_w;
                unsafe {
                    dc.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 {
                                X: dx,
                                Y: bar_y + 2.0,
                            },
                            radiusX: 3.3,
                            radiusY: 3.3,
                        },
                        &dot_b,
                    );
                }
            }
            text.draw_text(
                dc,
                &hi_s,
                D2D_RECT_F {
                    left: d_card.x + 240.0,
                    top: ry,
                    right: d_card.right() - 10.0,
                    bottom: ry + 20.0,
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION,
                    semibold: true,
                    centered: true,
                },
            )?;
        }
    } else {
        text.draw_text(
            dc,
            "5-day outlook will appear once refreshed",
            D2D_RECT_F {
                left: d_card.x + 12.0,
                top: d_card.y + 46.0,
                right: d_card.right() - 12.0,
                bottom: d_card.bottom() - 24.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: true,
            },
        )?;
    }

    // 7. Quiet freshness footer
    let foot_lbl = if ui.is_refreshing {
        "Updating…".to_owned()
    } else if let Some(ref note) = ui.offline_note {
        note.clone()
    } else if let Some(c) = cache {
        if is_weather_stale(c) {
            format!("{} · Stale", format_age_label(c.ts))
        } else {
            format_age_label(c.ts)
        }
    } else {
        "No cached data".to_owned()
    };
    text.draw_text(
        dc,
        "Open-Meteo",
        D2D_RECT_F {
            left: pad + 2.0,
            top: 433.0,
            right: pad + 110.0,
            bottom: 451.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.0,
            semibold: false,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &foot_lbl,
        D2D_RECT_F {
            left: lw - pad - 150.0,
            top: 433.0,
            right: lw - pad - 2.0,
            bottom: 451.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.0,
            semibold: false,
            centered: false,
        },
    )?;

    // 8. Inline City Search Overlay (drawn cleanly on top when active)
    if ui.search_open || ui.anim.search_expand > 0.04 {
        let ex = ui.anim.search_expand.clamp(0.0, 1.0);
        let row_count = ui.search_results.len().min(5);
        let panel_h = (74.0 + row_count as f32 * 28.0) * ex;
        let panel = Rect::new(pad, 44.0, cw, panel_h.max(36.0));
        let pbg = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(20, 24, 34, 242)
            } else {
                Rgba::new(248, 250, 255, 246)
            },
        )?;
        let pbd = make_brush(
            dc,
            Rgba::new(255, 255, 255, if tok.is_dark { 42 } else { 90 }),
        )?;
        fill_rr(dc, panel, 12.0, &pbg);
        stroke_rr(dc, panel, 12.0, &pbd, 0.9);
        if ex > 0.35 {
            hits.clear();
            // Keep header search toggle clickable to close cleanly.
            hits.push(WidgetHit {
                rect: search_btn_r,
                action: WidgetAction::WeatherToggleSearch,
            });
            hits.push(WidgetHit {
                rect: city_r,
                action: WidgetAction::WeatherToggleSearch,
            });

            let inp = Rect::new(panel.x + 10.0, panel.y + 10.0, panel.w - 20.0, 28.0);
            let ib = make_brush(
                dc,
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 22)
                } else {
                    Rgba::new(0, 0, 0, 14)
                },
            )?;
            fill_rr(dc, inp, 8.0, &ib);
            let caret_on = ((phase * 2.0) as u32).is_multiple_of(2);
            let disp = if ui.search_query.is_empty() {
                "Type city name…".to_owned()
            } else if caret_on {
                format!("{}|", ui.search_query)
            } else {
                ui.search_query.clone()
            };
            text.draw_text(
                dc,
                &disp,
                D2D_RECT_F {
                    left: inp.x + 10.0,
                    top: inp.y,
                    right: inp.right() - 10.0,
                    bottom: inp.bottom(),
                },
                if ui.search_query.is_empty() {
                    &muted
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

            let mut ry = inp.bottom() + 4.0;
            for (idx, city) in ui.search_results.iter().take(5).enumerate() {
                let rr = Rect::new(panel.x + 6.0, ry, panel.w - 12.0, 26.0);
                let act = WidgetAction::WeatherSelectCity(idx);
                if ui.hovered_action == Some(act) {
                    let hb =
                        make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 64))?;
                    fill_rr(dc, rr, 7.0, &hb);
                }
                text.draw_text(
                    dc,
                    &city.display_label(),
                    D2D_RECT_F {
                        left: rr.x + 10.0,
                        top: rr.y,
                        right: rr.right() - 8.0,
                        bottom: rr.bottom(),
                    },
                    &fg,
                    TextStyle {
                        family: DEFAULT_FONT_FAMILY,
                        size_dip: FONT_CAPTION + 0.5,
                        semibold: false,
                        centered: false,
                    },
                )?;
                hits.push(WidgetHit {
                    rect: rr,
                    action: act,
                });
                ry += 28.0;
            }

            let auto_r = Rect::new(panel.x + 6.0, panel.bottom() - 30.0, panel.w - 12.0, 24.0);
            if ui.hovered_action == Some(WidgetAction::WeatherUseAutoLocation) {
                let hb = make_brush(dc, Rgba::new(255, 255, 255, 26))?;
                fill_rr(dc, auto_r, 7.0, &hb);
            }
            let auto_lbl = if ui.search_loading {
                "Searching cities…"
            } else {
                "Use Auto-Location"
            };
            text.draw_text(
                dc,
                auto_lbl,
                D2D_RECT_F {
                    left: auto_r.x + 10.0,
                    top: auto_r.y,
                    right: auto_r.right() - 10.0,
                    bottom: auto_r.bottom(),
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION,
                    semibold: true,
                    centered: true,
                },
            )?;
            hits.push(WidgetHit {
                rect: auto_r,
                action: WidgetAction::WeatherUseAutoLocation,
            });
        }
    }

    Ok(())
}
