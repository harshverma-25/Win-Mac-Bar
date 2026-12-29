//! **Screenshot** popup renderer (Area / Fullscreen capture & 2-column gallery).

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
