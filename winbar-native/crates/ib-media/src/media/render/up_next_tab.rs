use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_up_next_tab(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    pad: f32,
    top_y: f32,
    content_w: f32,
    lh: f32,
    state: &SharedMediaState,
    hovered: Option<MediaAction>,
    tok: &SemanticTokens,
    hits: &mut Vec<MediaHit>,
) -> Result<()> {
    let tint = tint_color(state, tok);
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let tint_b = as_brush(&make_brush(dc, tint)?)?;
    let red_b = as_brush(&make_brush(dc, Rgba::new(0xFF, 0x45, 0x3A, 255))?)?;
    let items = state.queue.items();

    // Header row: title + `Refresh` pill + `Clear` pill.
    let hdr_y = top_y;
    let hdr_title = if state.snapshot.source == TrackSource::YouTube && state.local_active {
        if state.radio_fetching {
            "Finding related songs…"
        } else {
            "Up Next"
        }
    } else {
        "Up Next"
    };
    text.draw_text(
        dc,
        hdr_title,
        D2D_RECT_F {
            left: pad + 2.0,
            top: hdr_y,
            right: pad + content_w - 130.0,
            bottom: hdr_y + 26.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;
    if state.snapshot.source == TrackSource::YouTube && state.local_active {
        let ref_r = Rect::new(pad + content_w - 122.0, hdr_y, 60.0, 26.0);
        let rbg = make_brush(
            dc,
            if hovered == Some(MediaAction::RefreshRadio) {
                tok.control_hover
            } else {
                tok.control_bg
            },
        )?;
        fill_rr(dc, ref_r, 9.0, &rbg);
        text.draw_text(
            dc,
            "Refresh",
            D2D_RECT_F {
                left: ref_r.x,
                top: ref_r.y,
                right: ref_r.right(),
                bottom: ref_r.bottom(),
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: true,
                centered: true,
            },
        )?;
        hits.push(MediaHit {
            rect: ref_r,
            action: MediaAction::RefreshRadio,
            cursor: CursorKind::Hand,
        });
    }
    if !items.is_empty() {
        let clr = Rect::new(pad + content_w - 56.0, hdr_y, 56.0, 26.0);
        if hovered == Some(MediaAction::ClearQueue) {
            let hb = make_brush(dc, Rgba::new(0xFF, 0x45, 0x3A, 38))?;
            fill_rr(dc, clr, 9.0, &hb);
        }
        text.draw_text(
            dc,
            "Clear",
            D2D_RECT_F {
                left: clr.x,
                top: clr.y,
                right: clr.right(),
                bottom: clr.bottom(),
            },
            &red_b,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: true,
                centered: true,
            },
        )?;
        hits.push(MediaHit {
            rect: clr,
            action: MediaAction::ClearQueue,
            cursor: CursorKind::Hand,
        });
    }

    let list_top = hdr_y + 34.0;
    let avail_h = (lh - list_top - 14.0).max(96.0);

    if items.is_empty() {
        let empty_card = Rect::new(pad, list_top, content_w, avail_h);
        draw_bento_card(dc, empty_card, 16.0, false, tok)?;
        let cx = empty_card.x + empty_card.w * 0.5;
        let cy = empty_card.y + empty_card.h * 0.5 - 16.0;
        draw_catalog_icon(
            dc,
            factory,
            "music_note",
            cx - 12.0,
            cy - 12.0,
            24.0,
            &muted,
        );
        text.draw_text(
            dc,
            "Queue is empty",
            D2D_RECT_F {
                left: empty_card.x + 16.0,
                top: cy + 16.0,
                right: empty_card.right() - 16.0,
                bottom: cy + 36.0,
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
            "Play a song or press + to add tracks",
            D2D_RECT_F {
                left: empty_card.x + 16.0,
                top: cy + 38.0,
                right: empty_card.right() - 16.0,
                bottom: cy + 56.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.5,
                semibold: false,
                centered: true,
            },
        )?;
        return Ok(());
    }

    let cur = state.queue.current_index();
    let stride = ROW_H + ROW_GAP;
    let max_rows = (avail_h / stride).floor().max(1.0) as usize;
    for (idx, tr) in items.iter().take(max_rows).enumerate() {
        let rr = Rect::new(pad, list_top + idx as f32 * stride, content_w, ROW_H);
        let is_cur = Some(idx) == cur;
        let act = MediaAction::SelectQueueIndex(idx);
        let rm_act = MediaAction::RemoveQueueIndex(idx);
        let row_hov = hovered == Some(act) || hovered == Some(rm_act);
        if is_cur {
            draw_v4_wash(dc, rr, 11.0, tint, 0.10, tok)?;
        } else {
            draw_bento_card(dc, rr, 11.0, row_hov, tok)?;
        }

        let art_r = Rect::new(rr.x + 7.0, rr.y + (rr.h - 34.0) * 0.5, 34.0, 34.0);
        let thumb = state.result_thumbs.get(&tr.thumb_url).map(|a| a.as_ref());
        let alpha = state.anim.thumb_alpha(&tr.thumb_url);
        if thumb.is_some() {
            draw_track_art_alpha(dc, factory, art_r, 8.0, 13.0, &tr.reference, thumb, alpha)?;
            if is_cur && state.snapshot.is_playing {
                let dim = make_brush(dc, Rgba::new(0, 0, 0, 125))?;
                fill_rr(dc, art_r, 8.0, &dim);
                draw_equalizer_bars(
                    dc,
                    art_r.x + 10.0,
                    art_r.y + 10.0,
                    14.0,
                    &state.anim.eq_bars[..3],
                    Rgba::new(255, 255, 255, 245),
                )?;
            }
        } else if is_cur && state.snapshot.is_playing {
            let plate = make_brush(dc, with_alpha(tint, 0.22))?;
            fill_rr(dc, art_r, 8.0, &plate);
            draw_equalizer_bars(
                dc,
                art_r.x + 10.0,
                art_r.y + 10.0,
                14.0,
                &state.anim.eq_bars[..3],
                tint,
            )?;
        } else {
            draw_icon_plate(
                dc,
                factory,
                art_r,
                8.0,
                if tr.source == TrackSource::Local {
                    "folder"
                } else {
                    "music_note"
                },
                15.0,
                if is_cur { tint } else { tok.fg_muted },
                tok,
            )?;
        }

        let dur_txt = if tr.duration_sec > 0.0 {
            format_duration(tr.duration_sec)
        } else {
            String::new()
        };
        let right_reserve = if dur_txt.is_empty() { 38.0 } else { 78.0 };
        text.draw_text(
            dc,
            &truncate_chars(&tr.title, 34),
            D2D_RECT_F {
                left: art_r.right() + 10.0,
                top: rr.y + 7.0,
                right: rr.right() - right_reserve,
                bottom: rr.y + 25.0,
            },
            if is_cur { &tint_b } else { &fg },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: is_cur,
                centered: false,
            },
        )?;
        text.draw_text(
            dc,
            &truncate_chars(&tr.artist, 32),
            D2D_RECT_F {
                left: art_r.right() + 10.0,
                top: rr.y + 25.0,
                right: rr.right() - right_reserve,
                bottom: rr.y + 41.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: false,
            },
        )?;
        if !dur_txt.is_empty() {
            text.draw_text(
                dc,
                &dur_txt,
                D2D_RECT_F {
                    left: rr.right() - 74.0,
                    top: rr.y,
                    right: rr.right() - 36.0,
                    bottom: rr.bottom(),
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
        // Subtle emerald `Ready` dot when `Up Next[0]` audio head is preloaded in RAM.
        let is_up_next_first = cur.is_some_and(|c| idx == c + 1);
        if is_up_next_first && state.next_ready_cached {
            let ok_b = make_brush(dc, Rgba::new(0x30, 0xD1, 0x58, 235))?;
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            X: rr.right() - 78.0,
                            Y: rr.y + rr.h * 0.5,
                        },
                        radiusX: 3.0,
                        radiusY: 3.0,
                    },
                    &ok_b,
                );
            }
        }
        // Protect active playing track from removal.
        if !is_cur {
            let rm_r = Rect::new(rr.right() - 31.0, rr.y + (rr.h - 24.0) * 0.5, 24.0, 24.0);
            if hovered == Some(rm_act) {
                let hb = make_brush(dc, Rgba::new(0xFF, 0x45, 0x3A, 42))?;
                fill_rr(dc, rm_r, 12.0, &hb);
            }
            draw_catalog_icon(
                dc,
                factory,
                "close_x",
                rm_r.x + 7.0,
                rm_r.y + 7.0,
                10.0,
                if hovered == Some(rm_act) {
                    &red_b
                } else {
                    &muted
                },
            );
            hits.push(MediaHit {
                rect: rm_r,
                action: rm_act,
                cursor: CursorKind::Hand,
            });
        }
        hits.push(MediaHit {
            rect: rr,
            action: act,
            cursor: CursorKind::Hand,
        });
    }
    Ok(())
}
