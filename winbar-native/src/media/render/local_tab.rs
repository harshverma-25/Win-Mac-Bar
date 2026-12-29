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
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let accent_b = as_brush(&make_brush(dc, tok.accent)?)?;
    let filtered = filter_tracks(&state.local_tracks, &state.search_query);
    let shown_cap = state.local_limit.min(filtered.len());

    // Header row: `LIBRARY (X of N)` + `Shuffle All` pill.
    let hdr_y = top_y;
    let hdr_txt = if state.local_scanning {
        "Scanning Music folder…".to_owned()
    } else {
        format!("LIBRARY ({shown_cap} of {})", filtered.len())
    };
    text.draw_text(
        dc,
        &hdr_txt,
        D2D_RECT_F {
            left: pad + 4.0,
            top: hdr_y,
            right: pad + content_w - 94.0,
            bottom: hdr_y + 24.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    if !filtered.is_empty() {
        let shuf_r = Rect::new(pad + content_w - 86.0, hdr_y, 86.0, 24.0);
        let sbg = make_brush(
            dc,
            if hovered == Some(MediaAction::ShuffleAllLocal) {
                tok.control_hover
            } else {
                tok.control_bg
            },
        )?;
        fill_rr(dc, shuf_r, 7.0, &sbg);
        draw_catalog_icon(
            dc,
            factory,
            "shuffle",
            shuf_r.x + 8.0,
            shuf_r.y + 6.0,
            12.0,
            &fg,
        );
        text.draw_text(
            dc,
            "Shuffle All",
            D2D_RECT_F {
                left: shuf_r.x + 22.0,
                top: shuf_r.y,
                right: shuf_r.right() - 6.0,
                bottom: shuf_r.bottom(),
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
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

    let card = Rect::new(pad, hdr_y + 28.0, content_w, (lh - hdr_y - 80.0).max(96.0));
    draw_bento_card(dc, card, 14.0, false, tok)?;

    let has_more = filtered.len() > shown_cap;
    let more_reserve = if has_more { 32.0 } else { 0.0 };
    let max_rows = ((card.h - 12.0 - more_reserve) / 40.0).floor().max(1.0) as usize;
    let visible = filtered.len().min(shown_cap).min(max_rows);

    if visible == 0 {
        text.draw_text(
            dc,
            if state.local_tracks.is_empty() {
                "No audio files found in Music folder."
            } else {
                "No local matches for your search."
            },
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
    } else {
        for (idx, tr) in filtered.iter().take(visible).enumerate() {
            let rr = Rect::new(
                card.x + 6.0,
                card.y + 6.0 + idx as f32 * 40.0,
                card.w - 12.0,
                38.0,
            );
            let is_cur = state.current_track_ref.as_deref() == Some(tr.reference.as_str());
            let act = MediaAction::PlayLocalIndex(idx);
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
            } else if hovered == Some(act) {
                let hb = make_brush(dc, tok.control_hover)?;
                fill_rr(dc, rr, 8.0, &hb);
            }
            draw_catalog_icon(
                dc,
                factory,
                "music_note",
                rr.x + 8.0,
                rr.y + 12.0,
                14.0,
                if is_cur { &accent_b } else { &muted },
            );
            text.draw_text(
                dc,
                &truncate_chars(&tr.title, 26),
                D2D_RECT_F {
                    left: rr.x + 28.0,
                    top: rr.y + 4.0,
                    right: rr.right() - 28.0,
                    bottom: rr.y + 20.0,
                },
                if is_cur { &accent_b } else { &fg },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY - 0.5,
                    semibold: true,
                    centered: false,
                },
            )?;
            text.draw_text(
                dc,
                &truncate_chars(&tr.artist, 28),
                D2D_RECT_F {
                    left: rr.x + 28.0,
                    top: rr.y + 20.0,
                    right: rr.right() - 28.0,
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
            draw_catalog_icon(
                dc,
                factory,
                if is_cur && state.snapshot.is_playing {
                    "transport_pause"
                } else {
                    "transport_play"
                },
                rr.right() - 20.0,
                rr.y + 13.0,
                11.0,
                if is_cur {
                    &accent_b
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
        let more_r = Rect::new(card.x + 8.0, card.bottom() - 30.0, card.w - 16.0, 24.0);
        let mb = make_brush(
            dc,
            if hovered == Some(MediaAction::ShowMoreLocal) {
                tok.control_hover
            } else {
                tok.control_bg
            },
        )?;
        fill_rr(dc, more_r, 6.0, &mb);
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

    let btn = Rect::new(pad, lh - 44.0, content_w, 32.0);
    draw_bento_card(dc, btn, 9.0, hovered == Some(MediaAction::RescanLocal), tok)?;
    text.draw_text(
        dc,
        &format!("Refresh library ({} indexed)", state.local_tracks.len()),
        D2D_RECT_F {
            left: btn.x + 8.0,
            top: btn.y,
            right: btn.right() - 8.0,
            bottom: btn.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY - 0.5,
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
