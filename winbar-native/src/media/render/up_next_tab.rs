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
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let accent_b = as_brush(&make_brush(dc, tok.accent)?)?;
    let red_b = as_brush(&make_brush(dc, Rgba::new(0xFF, 0x45, 0x3A, 255))?)?;
    let items = state.queue.items();

    // Header row: `RELATED MIX (N)` / `UP NEXT (N)` + `Refresh` pill + red `Clear` button.
    let hdr_y = top_y;
    let hdr_title = if state.snapshot.source == TrackSource::YouTube && state.local_active {
        if state.radio_fetching {
            "FINDING RELATED SONGS…".to_owned()
        } else {
            format!("RELATED MIX ({})", items.len())
        }
    } else {
        format!("UP NEXT ({})", items.len())
    };
    text.draw_text(
        dc,
        &hdr_title,
        D2D_RECT_F {
            left: pad + 4.0,
            top: hdr_y,
            right: pad + content_w - 118.0,
            bottom: hdr_y + 22.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    if state.snapshot.source == TrackSource::YouTube && state.local_active {
        let ref_r = Rect::new(pad + content_w - 112.0, hdr_y, 54.0, 22.0);
        let rbg = make_brush(
            dc,
            if hovered == Some(MediaAction::RefreshRadio) {
                tok.control_hover
            } else {
                tok.control_bg
            },
        )?;
        fill_rr(dc, ref_r, 6.0, &rbg);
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
                size_dip: FONT_CAPTION - 1.0,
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
        let clr = Rect::new(pad + content_w - 56.0, hdr_y, 56.0, 22.0);
        if hovered == Some(MediaAction::ClearQueue) {
            let hb = make_brush(dc, Rgba::new(0xFF, 0x45, 0x3A, 34))?;
            fill_rr(dc, clr, 6.0, &hb);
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

    let card = Rect::new(pad, hdr_y + 26.0, content_w, (lh - hdr_y - 38.0).max(96.0));
    draw_bento_card(dc, card, 14.0, false, tok)?;

    if items.is_empty() {
        text.draw_text(
            dc,
            "Queue is empty — search above or pick songs in Local.",
            D2D_RECT_F {
                left: card.x + 12.0,
                top: card.y,
                right: card.right() - 12.0,
                bottom: card.bottom(),
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: false,
                centered: true,
            },
        )?;
        return Ok(());
    }

    let cur = state.queue.current_index();
    let max_rows = ((card.h - 12.0) / 40.0).floor().max(1.0) as usize;
    for (idx, tr) in items.iter().take(max_rows).enumerate() {
        let rr = Rect::new(
            card.x + 6.0,
            card.y + 6.0 + idx as f32 * 40.0,
            card.w - 12.0,
            38.0,
        );
        let is_cur = Some(idx) == cur;
        let act = MediaAction::SelectQueueIndex(idx);
        let rm_act = MediaAction::RemoveQueueIndex(idx);
        if is_cur {
            let ab = make_brush(
                dc,
                Rgba::new(
                    tok.accent.r,
                    tok.accent.g,
                    tok.accent.b,
                    if tok.is_dark { 42 } else { 30 },
                ),
            )?;
            fill_rr(dc, rr, 8.0, &ab);
        } else if hovered == Some(act) || hovered == Some(rm_act) {
            let hb = make_brush(dc, tok.control_hover)?;
            fill_rr(dc, rr, 8.0, &hb);
        }
        if is_cur && state.snapshot.is_playing {
            draw_equalizer_bars(
                dc,
                rr.x + 6.0,
                rr.y + 13.5,
                11.0,
                &state.anim.eq_bars[..3],
                tok.accent,
            )?;
        } else {
            draw_catalog_icon(
                dc,
                factory,
                if is_cur {
                    "transport_play"
                } else {
                    "music_note"
                },
                rr.x + 9.0,
                rr.y + 13.0,
                12.0,
                if is_cur { &accent_b } else { &muted },
            );
        }
        let dur_txt = if tr.duration_sec > 0.0 {
            format_duration(tr.duration_sec)
        } else {
            String::new()
        };
        let right_reserve = if dur_txt.is_empty() { 28.0 } else { 64.0 };
        text.draw_text(
            dc,
            &truncate_chars(&tr.title, 26),
            D2D_RECT_F {
                left: rr.x + 28.0,
                top: rr.y + 4.0,
                right: rr.right() - right_reserve,
                bottom: rr.y + 20.0,
            },
            if is_cur { &accent_b } else { &fg },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY - 0.5,
                semibold: is_cur,
                centered: false,
            },
        )?;
        text.draw_text(
            dc,
            &truncate_chars(&tr.artist, 26),
            D2D_RECT_F {
                left: rr.x + 28.0,
                top: rr.y + 20.0,
                right: rr.right() - right_reserve,
                bottom: rr.y + 34.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
                semibold: false,
                centered: false,
            },
        )?;
        if !dur_txt.is_empty() {
            text.draw_text(
                dc,
                &dur_txt,
                D2D_RECT_F {
                    left: rr.right() - 62.0,
                    top: rr.y,
                    right: rr.right() - 26.0,
                    bottom: rr.bottom(),
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 0.5,
                    semibold: false,
                    centered: true,
                },
            )?;
        }
        // Subtle emerald `Ready` dot when `Up Next[0]` audio head (768 KB) is preloaded in RAM!
        let is_up_next_first = cur.is_some_and(|c| idx == c + 1);
        if is_up_next_first && state.next_ready_cached {
            let ok_b = make_brush(dc, Rgba::new(0x30, 0xD1, 0x58, 235))?;
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            X: rr.right() - 66.0,
                            Y: rr.y + rr.h * 0.5,
                        },
                        radiusX: 3.0,
                        radiusY: 3.0,
                    },
                    &ok_b,
                );
            }
        }
        // Protect active playing track from removal (`×` disabled on active row matching V2).
        if !is_cur {
            let rm_r = Rect::new(rr.right() - 24.0, rr.y + 10.0, 18.0, 18.0);
            if hovered == Some(rm_act) {
                let hb = make_brush(dc, tok.control_hover)?;
                fill_rr(dc, rm_r, 9.0, &hb);
            }
            draw_catalog_icon(
                dc,
                factory,
                "close_x",
                rm_r.x + 4.0,
                rm_r.y + 4.0,
                10.0,
                if hovered == Some(rm_act) { &fg } else { &muted },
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
