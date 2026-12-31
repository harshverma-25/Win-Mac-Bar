use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_local_tab(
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
    let filtered = filter_tracks(&state.local_tracks, &state.search_query);
    let shown_cap = state.local_limit.min(filtered.len());

    // Header row: `Music Folder` + count + `Shuffle All` pill.
    let hdr_y = top_y;
    let hdr_txt = if state.local_scanning {
        "Scanning Music folder…".to_owned()
    } else if filtered.is_empty() {
        "Music Folder".to_owned()
    } else {
        format!("Music Folder ({shown_cap}/{})", filtered.len())
    };
    text.draw_text(
        dc,
        &hdr_txt,
        D2D_RECT_F {
            left: pad + 2.0,
            top: hdr_y,
            right: pad + content_w - 102.0,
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
    if !filtered.is_empty() {
        let shuf_r = Rect::new(pad + content_w - 94.0, hdr_y, 94.0, 26.0);
        let sbg = make_brush(
            dc,
            if hovered == Some(MediaAction::ShuffleAllLocal) {
                with_alpha(tint, 0.24)
            } else {
                tok.control_bg
            },
        )?;
        fill_rr(dc, shuf_r, 9.0, &sbg);
        draw_catalog_icon(
            dc,
            factory,
            "shuffle",
            shuf_r.x + 10.0,
            shuf_r.y + 7.0,
            12.0,
            if hovered == Some(MediaAction::ShuffleAllLocal) {
                &tint_b
            } else {
                &fg
            },
        );
        text.draw_text(
            dc,
            "Shuffle All",
            D2D_RECT_F {
                left: shuf_r.x + 24.0,
                top: shuf_r.y,
                right: shuf_r.right() - 8.0,
                bottom: shuf_r.bottom(),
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
            rect: shuf_r,
            action: MediaAction::ShuffleAllLocal,
            cursor: CursorKind::Hand,
        });
    }

    let list_top = hdr_y + 34.0;
    let footer_h = 48.0;
    let avail_h = (lh - list_top - footer_h).max(96.0);

    let has_more = filtered.len() > shown_cap;
    let more_reserve = if has_more { 34.0 } else { 0.0 };
    let stride = ROW_H + ROW_GAP;
    let max_rows = ((avail_h - more_reserve) / stride).floor().max(1.0) as usize;
    let visible = filtered.len().min(shown_cap).min(max_rows);

    if visible == 0 {
        let empty_card = Rect::new(pad, list_top, content_w, avail_h);
        draw_bento_card(dc, empty_card, 16.0, false, tok)?;
        let cx = empty_card.x + empty_card.w * 0.5;
        let cy = empty_card.y + empty_card.h * 0.5 - 16.0;
        draw_catalog_icon(dc, factory, "folder", cx - 12.0, cy - 12.0, 24.0, &muted);
        text.draw_text(
            dc,
            if state.local_tracks.is_empty() {
                "No local audio files"
            } else {
                "No matching tracks"
            },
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
            "Add MP3, FLAC, or M4A files to your Music folder",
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
    } else {
        for (idx, tr) in filtered.iter().take(visible).enumerate() {
            let rr = Rect::new(pad, list_top + idx as f32 * stride, content_w, ROW_H);
            let is_cur = state.current_track_ref.as_deref() == Some(tr.reference.as_str());
            let act = MediaAction::PlayLocalIndex(idx);
            if is_cur {
                draw_v4_wash(dc, rr, 11.0, tint, 0.10, tok)?;
            } else {
                draw_bento_card(dc, rr, 11.0, hovered == Some(act), tok)?;
            }
            let art_r = Rect::new(rr.x + 7.0, rr.y + (rr.h - 34.0) * 0.5, 34.0, 34.0);
            draw_icon_plate(
                dc,
                factory,
                art_r,
                8.0,
                "folder",
                15.0,
                if is_cur { tint } else { tok.fg_muted },
                tok,
            )?;
            text.draw_text(
                dc,
                &truncate_chars(&tr.title, 34),
                D2D_RECT_F {
                    left: art_r.right() + 10.0,
                    top: rr.y + 7.0,
                    right: rr.right() - 36.0,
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
                &truncate_chars(&tr.artist, 34),
                D2D_RECT_F {
                    left: art_r.right() + 10.0,
                    top: rr.y + 25.0,
                    right: rr.right() - 36.0,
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
            draw_catalog_icon(
                dc,
                factory,
                if is_cur && state.snapshot.is_playing {
                    "transport_pause"
                } else {
                    "transport_play"
                },
                rr.right() - 24.0,
                rr.y + (rr.h - 12.0) * 0.5,
                12.0,
                if is_cur {
                    &tint_b
                } else if hovered == Some(act) {
                    &fg
                } else {
                    &muted
                },
            );
            hits.push(MediaHit {
                rect: rr,
                action: act,
                cursor: CursorKind::Hand,
            });
        }
    }

    if has_more {
        let more_r = Rect::new(pad, lh - footer_h - 32.0, content_w, 26.0);
        let mb = make_brush(
            dc,
            if hovered == Some(MediaAction::ShowMoreLocal) {
                tok.control_hover
            } else {
                tok.control_bg
            },
        )?;
        fill_rr(dc, more_r, 9.0, &mb);
        text.draw_text(
            dc,
            &format!(
                "Show {} more",
                (filtered.len() - shown_cap).min(crate::media::LOCAL_PAGE_SIZE)
            ),
            D2D_RECT_F {
                left: more_r.x,
                top: more_r.y,
                right: more_r.right(),
                bottom: more_r.bottom(),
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
            rect: more_r,
            action: MediaAction::ShowMoreLocal,
            cursor: CursorKind::Hand,
        });
    }

    let btn = Rect::new(pad, lh - 46.0, content_w, 34.0);
    draw_bento_card(
        dc,
        btn,
        12.0,
        hovered == Some(MediaAction::RescanLocal),
        tok,
    )?;
    text.draw_text(
        dc,
        &format!("Refresh library ({} indexed)", state.local_tracks.len()),
        D2D_RECT_F {
            left: btn.x + 10.0,
            top: btn.y,
            right: btn.right() - 10.0,
            bottom: btn.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: true,
            centered: true,
        },
    )?;
    hits.push(MediaHit {
        rect: btn,
        action: MediaAction::RescanLocal,
        cursor: CursorKind::Hand,
    });
    Ok(())
}
