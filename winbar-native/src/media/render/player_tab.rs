use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_player_tab(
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
    let snap = &state.snapshot;

    if !snap.has_session && !snap.is_loading {
        let card = Rect::new(pad, top_y, content_w, 128.0);
        draw_bento_card(dc, card, 14.0, false, tok)?;

        let cx = card.x + card.w * 0.5;
        let cy = card.y + 42.0;
        let circle_b = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, 38)
            } else {
                Rgba::new(0, 0, 0, 20)
            },
        )?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: 21.0,
                    radiusY: 21.0,
                },
                &circle_b,
            );
        }
        draw_catalog_icon(dc, factory, "music_note", cx - 9.0, cy - 9.0, 18.0, &fg);

        text.draw_text(
            dc,
            "Nothing Playing",
            D2D_RECT_F {
                left: card.x + 12.0,
                top: cy + 28.0,
                right: card.right() - 12.0,
                bottom: cy + 48.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD + 0.5,
                semibold: true,
                centered: true,
            },
        )?;
        text.draw_text(
            dc,
            "Search above or pick a song in Local.",
            D2D_RECT_F {
                left: card.x + 14.0,
                top: cy + 50.0,
                right: card.right() - 14.0,
                bottom: cy + 70.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.5,
                semibold: false,
                centered: true,
            },
        )?;

        let by = card.bottom() + 8.0;
        let gap = 8.0;
        let bw = (content_w - gap) * 0.5;
        let sp_r = Rect::new(pad, by, bw, 32.0);
        let fd_r = Rect::new(pad + bw + gap, by, bw, 32.0);
        draw_bento_card(
            dc,
            sp_r,
            9.0,
            hovered == Some(MediaAction::OpenSpotify),
            tok,
        )?;
        draw_bento_card(
            dc,
            fd_r,
            9.0,
            hovered == Some(MediaAction::OpenMusicFolder),
            tok,
        )?;
        draw_catalog_icon(
            dc,
            factory,
            "spotify",
            sp_r.x + 24.0,
            sp_r.y + 8.5,
            15.0,
            &fg,
        );
        text.draw_text(
            dc,
            "Open Spotify",
            D2D_RECT_F {
                left: sp_r.x + 40.0,
                top: sp_r.y,
                right: sp_r.right() - 8.0,
                bottom: sp_r.bottom(),
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY - 0.5,
                semibold: true,
                centered: true,
            },
        )?;
        draw_catalog_icon(
            dc,
            factory,
            "folder",
            fd_r.x + 24.0,
            fd_r.y + 8.5,
            15.0,
            &fg,
        );
        text.draw_text(
            dc,
            "Music Folder",
            D2D_RECT_F {
                left: fd_r.x + 40.0,
                top: fd_r.y,
                right: fd_r.right() - 8.0,
                bottom: fd_r.bottom(),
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
            rect: sp_r,
            action: MediaAction::OpenSpotify,
            cursor: CursorKind::Hand,
        });
        hits.push(MediaHit {
            rect: fd_r,
            action: MediaAction::OpenMusicFolder,
            cursor: CursorKind::Hand,
        });

        // Persistent RECENTLY PLAYED quick-resume section (up to 4 rows).
        if !state.history.is_empty() {
            let mut ry = fd_r.bottom() + 12.0;
            text.draw_text(
                dc,
                "RECENTLY PLAYED",
                D2D_RECT_F {
                    left: pad + 4.0,
                    top: ry,
                    right: pad + content_w,
                    bottom: ry + 16.0,
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 1.0,
                    semibold: true,
                    centered: false,
                },
            )?;
            ry += 20.0;
            for (idx, tr) in state.history.iter().take(4).enumerate() {
                if ry + 34.0 > lh - 6.0 {
                    break;
                }
                let rr = Rect::new(pad, ry, content_w, 34.0);
                draw_recent_row(
                    dc, factory, text, rr, tr, idx, state, hovered, tok, &fg, &muted, hits,
                )?;
                ry += 37.0;
            }
        }
        return Ok(());
    }

    let mut cur_y = top_y;

    // Multi-app SMTC session switcher pills (`>= 2` sessions).
    if !state.local_active && snap.sessions.len() >= 2 {
        let mut sx = pad;
        for (idx, sess) in snap.sessions.iter().take(4).enumerate() {
            let label = truncate_chars(&sess.app_name, 12);
            let pw = (label.chars().count() as f32 * 6.4 + 18.0).clamp(52.0, 96.0);
            if sx + pw > pad + content_w {
                break;
            }
            let pr = Rect::new(sx, cur_y, pw, 22.0);
            let is_cur = state
                .selected_session_id
                .as_deref()
                .map(|id| id.eq_ignore_ascii_case(&sess.app_id))
                .unwrap_or(sess.app_id.eq_ignore_ascii_case(&snap.app_id));
            let act = MediaAction::SwitchSession(idx);
            let pbg = make_brush(
                dc,
                if is_cur {
                    Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 56)
                } else if hovered == Some(act) {
                    tok.control_hover
                } else {
                    tok.control_bg
                },
            )?;
            fill_rr(dc, pr, 11.0, &pbg);
            text.draw_text(
                dc,
                &label,
                D2D_RECT_F {
                    left: pr.x + 4.0,
                    top: pr.y,
                    right: pr.right() - 4.0,
                    bottom: pr.bottom(),
                },
                if is_cur { &fg } else { &muted },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 0.5,
                    semibold: is_cur,
                    centered: true,
                },
            )?;
            hits.push(MediaHit {
                rect: pr,
                action: act,
                cursor: CursorKind::Hand,
            });
            sx += pw + 6.0;
        }
        cur_y += 28.0;
    }

    // FIXED 84 DIP hero card — ALWAYS identical compact V2 geometry!
    let card = Rect::new(pad, cur_y, content_w, 84.0);
    draw_bento_card(dc, card, 14.0, false, tok)?;
    if let Some(amb) = state.anim.current_ambient_rgba().or(state.ambient_color) {
        let wash = make_brush(
            dc,
            Rgba::new(amb.r, amb.g, amb.b, if tok.is_dark { 34 } else { 22 }),
        )?;
        fill_rr(dc, card, 14.0, &wash);
    }

    let art_r = Rect::new(card.x + 11.0, card.y + 11.0, 62.0, 62.0);
    // Soft ambient radial glow halo tinted by track dominant color behind the cover art.
    if let Some(amb) = state.anim.current_ambient_rgba().or(state.ambient_color) {
        let glow_b = make_brush(
            dc,
            Rgba::new(amb.r, amb.g, amb.b, if tok.is_dark { 46 } else { 28 }),
        )?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: art_r.x + art_r.w * 0.5,
                        Y: art_r.y + art_r.h * 0.5,
                    },
                    radiusX: 40.0,
                    radiusY: 40.0,
                },
                &glow_b,
            );
        }
    }
    let art_key = state
        .current_track_ref
        .as_deref()
        .unwrap_or(snap.title.as_str());
    let art_bytes = snap.thumb_bytes.as_deref().or_else(|| {
        state
            .current_track_ref
            .as_deref()
            .and_then(|r| state.queue.items().iter().find(|t| t.reference == r))
            .and_then(|t| state.result_thumbs.get(&t.thumb_url).map(|a| a.as_ref()))
    });
    draw_track_art_alpha(
        dc,
        factory,
        art_r,
        11.0,
        22.0,
        art_key,
        art_bytes,
        state.anim.art_fade_t,
    )?;
    let rim_b = make_brush(
        dc,
        Rgba::new(255, 255, 255, if tok.is_dark { 42 } else { 90 }),
    )?;
    stroke_rr(dc, art_r, 11.0, &rim_b, 0.85);

    // Right column: Dismiss (×) top-right + Overflow menu (⋯) middle-right.
    let dismiss_r = Rect::new(card.right() - 28.0, card.y + 9.0, 20.0, 20.0);
    if hovered == Some(MediaAction::DismissSession) {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, dismiss_r, 10.0, &hb);
    }
    draw_catalog_icon(
        dc,
        factory,
        "close_x",
        dismiss_r.x + 5.0,
        dismiss_r.y + 5.0,
        10.0,
        if hovered == Some(MediaAction::DismissSession) {
            &fg
        } else {
            &muted
        },
    );
    hits.push(MediaHit {
        rect: dismiss_r,
        action: MediaAction::DismissSession,
        cursor: CursorKind::Hand,
    });

    let more_r = Rect::new(card.right() - 28.0, card.y + 34.0, 20.0, 20.0);
    if hovered == Some(MediaAction::ToggleMoreMenu) || state.more_menu_open {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, more_r, 10.0, &hb);
    }
    let dot_b = make_brush(
        dc,
        if state.more_menu_open || hovered == Some(MediaAction::ToggleMoreMenu) {
            tok.fg
        } else {
            tok.fg_muted
        },
    )?;
    for dx in [-4.0f32, 0.0, 4.0] {
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: more_r.x + more_r.w * 0.5 + dx,
                        Y: more_r.y + more_r.h * 0.5,
                    },
                    radiusX: 1.25,
                    radiusY: 1.25,
                },
                &dot_b,
            );
        }
    }
    hits.push(MediaHit {
        rect: more_r,
        action: MediaAction::ToggleMoreMenu,
        cursor: CursorKind::Hand,
    });

    let title_str = if !snap.title.is_empty() {
        truncate_chars(&snap.title, 26)
    } else if snap.is_loading {
        "Loading track…".to_owned()
    } else {
        "Playing".to_owned()
    };
    let artist_str = if !snap.artist.is_empty() {
        truncate_chars(&snap.artist, 18)
    } else if !snap.app_name.is_empty() {
        snap.app_name.clone()
    } else {
        "Media".to_owned()
    };
    text.draw_text(
        dc,
        &title_str,
        D2D_RECT_F {
            left: art_r.right() + 12.0,
            top: card.y + 12.0,
            right: dismiss_r.x - 4.0,
            bottom: card.y + 32.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;

    // Artist + source badge chip.
    let badge_text = snap.source_badge();
    let show_badge = !badge_text.is_empty() && !artist_str.eq_ignore_ascii_case(&badge_text);
    let artist_w = text
        .measure_width(
            &artist_str,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.5,
                semibold: false,
                centered: false,
            },
        )
        .clamp(22.0, if show_badge { 120.0 } else { content_w - 118.0 });
    text.draw_text(
        dc,
        &artist_str,
        D2D_RECT_F {
            left: art_r.right() + 12.0,
            top: card.y + 33.0,
            right: (art_r.right() + 12.0 + artist_w + 4.0).min(more_r.x - 4.0),
            bottom: card.y + 51.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION + 0.5,
            semibold: false,
            centered: false,
        },
    )?;
    if show_badge {
        let badge_w = text
            .measure_width(
                &badge_text,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 0.5,
                    semibold: false,
                    centered: false,
                },
            )
            .clamp(38.0, 80.0)
            + 12.0;
        let badge_x = (art_r.right() + 18.0 + artist_w).min(more_r.x - 4.0 - badge_w);
        if badge_x > art_r.right() + 24.0 {
            let badge_r = Rect::new(badge_x, card.y + 33.0, badge_w, 18.0);
            let badge_bg = make_brush(
                dc,
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 28)
                } else {
                    Rgba::new(0, 0, 0, 16)
                },
            )?;
            fill_rr(dc, badge_r, 5.0, &badge_bg);
            text.draw_text(
                dc,
                &badge_text,
                D2D_RECT_F {
                    left: badge_r.x + 2.0,
                    top: badge_r.y,
                    right: badge_r.right() - 2.0,
                    bottom: badge_r.bottom(),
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
    }

    // Bottom row inside playing card: 4-bar spring equalizer + Open on YouTube + status.
    draw_equalizer_bars(
        dc,
        art_r.right() + 12.0,
        card.y + 56.0,
        12.0,
        &state.anim.eq_bars,
        if snap.is_playing {
            tok.fg
        } else {
            tok.fg_muted
        },
    )?;
    let mut row_x = art_r.right() + 38.0;
    let has_external = state
        .current_track_ref
        .as_deref()
        .is_some_and(crate::media::ytdlp::is_valid_http_url);
    if has_external {
        let ext_r = Rect::new(row_x - 2.0, card.y + 53.0, 20.0, 18.0);
        if hovered == Some(MediaAction::OpenExternal) {
            let hb = make_brush(dc, tok.control_hover)?;
            fill_rr(dc, ext_r, 5.0, &hb);
        }
        draw_catalog_icon(
            dc,
            factory,
            "open_external",
            ext_r.x + 4.0,
            ext_r.y + 3.0,
            12.0,
            if hovered == Some(MediaAction::OpenExternal) {
                &fg
            } else {
                &muted
            },
        );
        hits.push(MediaHit {
            rect: ext_r,
            action: MediaAction::OpenExternal,
            cursor: CursorKind::Hand,
        });
        row_x += 24.0;
    }
    if snap.is_loading {
        text.draw_text(
            dc,
            "Buffering…",
            D2D_RECT_F {
                left: row_x,
                top: card.y + 54.0,
                right: more_r.x - 4.0,
                bottom: card.y + 70.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
                semibold: false,
                centered: false,
            },
        )?;
    }

    cur_y = card.bottom() + 8.0;

    // Amber reconnecting/retrying pill OR red terminal error card with Retry & Skip.
    if let Some(banner) = state.status_banner.as_deref() {
        let bh = if state.status_is_error { 32.0 } else { 24.0 };
        let br = Rect::new(pad, cur_y, content_w, bh);
        let col = if state.status_is_error {
            Rgba::new(0xFF, 0x45, 0x3A, 255)
        } else {
            Rgba::new(0xFF, 0x9F, 0x0A, 255)
        };
        let bg = make_brush(dc, Rgba::new(col.r, col.g, col.b, 38))?;
        let bd = make_brush(dc, Rgba::new(col.r, col.g, col.b, 110))?;
        fill_rr(dc, br, 8.0, &bg);
        stroke_rr(dc, br, 8.0, &bd, 1.0);
        let right_reserve = if state.status_is_error { 104.0 } else { 10.0 };
        let txt_left = if !state.status_is_error {
            let pulse_a = (130.0 + 120.0 * (0.5 + 0.5 * state.anim.banner_pulse.sin()))
                .round()
                .clamp(90.0, 255.0) as u8;
            let dot_b = make_brush(dc, Rgba::new(col.r, col.g, col.b, pulse_a))?;
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            X: br.x + 12.0,
                            Y: br.y + br.h * 0.5,
                        },
                        radiusX: 3.0,
                        radiusY: 3.0,
                    },
                    &dot_b,
                );
            }
            br.x + 22.0
        } else {
            br.x + 10.0
        };
        let txt_b = as_brush(&make_brush(dc, col)?)?;
        text.draw_text(
            dc,
            &truncate_chars(banner, 34),
            D2D_RECT_F {
                left: txt_left,
                top: br.y,
                right: br.right() - right_reserve,
                bottom: br.bottom(),
            },
            &txt_b,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: true,
                centered: false,
            },
        )?;
        if state.status_is_error {
            let skip_r = Rect::new(br.right() - 46.0, br.y + 5.0, 40.0, 22.0);
            let retry_r = Rect::new(skip_r.x - 48.0, br.y + 5.0, 44.0, 22.0);
            for (r, label, act) in [
                (retry_r, "Retry", MediaAction::RetryStream),
                (skip_r, "Skip", MediaAction::SkipStream),
            ] {
                let bb = make_brush(
                    dc,
                    if hovered == Some(act) {
                        Rgba::new(255, 255, 255, 48)
                    } else {
                        Rgba::new(255, 255, 255, 24)
                    },
                )?;
                fill_rr(dc, r, 6.0, &bb);
                text.draw_text(
                    dc,
                    label,
                    D2D_RECT_F {
                        left: r.x,
                        top: r.y,
                        right: r.right(),
                        bottom: r.bottom(),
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
                    rect: r,
                    action: act,
                    cursor: CursorKind::Hand,
                });
            }
        }
        cur_y = br.bottom() + 6.0;
    }

    // Smoothly morphing seek bar + translucent hover range preview + floating timestamp tooltip.
    let seek_hit = Rect::new(pad, cur_y, content_w, 16.0);
    let ht = state.anim.seek_hover_t.clamp(0.0, 1.0);
    let track_h = 3.5 + 2.0 * ht;
    let track_y = seek_hit.y + (seek_hit.h - track_h) * 0.5;
    let track_r = Rect::new(pad, track_y, content_w, track_h);
    let track_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 38)
        } else {
            Rgba::new(0, 0, 0, 26)
        },
    )?;
    let fill_b = make_brush(dc, tok.fg)?;
    fill_rr(dc, track_r, track_h * 0.5, &track_bg);
    // Layer 2: Real buffered/cached byte range from local WinHTTP loopback proxy!
    if state.buffered_ratio > 0.01 && !snap.is_loading {
        let buf_w = (content_w * state.buffered_ratio.clamp(0.0, 1.0)).min(content_w);
        let buf_b = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, 72)
            } else {
                Rgba::new(0, 0, 0, 52)
            },
        )?;
        fill_rr(
            dc,
            Rect::new(pad, track_y, buf_w, track_h),
            track_h * 0.5,
            &buf_b,
        );
    } else if snap.is_loading {
        // Calm shimmer pulse along seek track while resolving/buffering.
        let seg_w = content_w * 0.32;
        let phase = state.anim.shimmer_phase.rem_euclid(1.0);
        let sx = pad + (content_w - seg_w) * phase;
        let sb = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 145))?;
        fill_rr(
            dc,
            Rect::new(sx, track_y, seg_w, track_h),
            track_h * 0.5,
            &sb,
        );
    }
    let fw = (content_w * snap.progress_ratio()).max(0.0);
    if let Some(hr) = state.seek_hover_ratio
        && ht > 0.05
    {
        let hx = content_w * hr.clamp(0.0, 1.0);
        let (x0, x1) = (fw.min(hx), fw.max(hx));
        let prev_b = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 95))?;
        fill_rr(
            dc,
            Rect::new(pad + x0, track_y, (x1 - x0).max(0.0), track_h),
            track_h * 0.5,
            &prev_b,
        );
    }
    if fw > 0.0 {
        fill_rr(
            dc,
            Rect::new(pad, track_y, fw, track_h),
            track_h * 0.5,
            &fill_b,
        );
    }
    if ht > 0.05 {
        let kx = pad + fw.clamp(4.0, content_w - 4.0);
        let kr = 5.5 * ht;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: kx,
                        Y: track_y + track_h * 0.5,
                    },
                    radiusX: kr,
                    radiusY: kr,
                },
                &fill_b,
            );
        }
    }
    // Floating glass timestamp tooltip pill directly above the hovered cursor!
    if let Some(hr) = state.seek_hover_ratio
        && ht > 0.15
        && snap.duration_sec > 0.0
    {
        let tip_txt = format_duration(snap.duration_sec * hr.clamp(0.0, 1.0) as f64);
        let tw = (tip_txt.len() as f32 * 6.5 + 14.0).clamp(40.0, 68.0);
        let cx_tip = pad + content_w * hr.clamp(0.0, 1.0);
        let tx = (cx_tip - tw * 0.5).clamp(pad, pad + content_w - tw);
        let tip_r = Rect::new(tx, track_y - 24.0, tw, 18.0);
        let tip_bg = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(24, 26, 34, 238)
            } else {
                Rgba::new(252, 252, 255, 244)
            },
        )?;
        let tip_bd = make_brush(dc, tok.border_strong)?;
        fill_rr(dc, tip_r, 6.0, &tip_bg);
        stroke_rr(dc, tip_r, 6.0, &tip_bd, 0.85);
        text.draw_text(
            dc,
            &tip_txt,
            D2D_RECT_F {
                left: tip_r.x,
                top: tip_r.y,
                right: tip_r.right(),
                bottom: tip_r.bottom(),
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
                semibold: true,
                centered: true,
            },
        )?;
    }
    hits.push(MediaHit {
        rect: seek_hit,
        action: MediaAction::Seek,
        cursor: CursorKind::Hand,
    });

    let pos_str = format_duration(snap.position_sec);
    let dur_str = format_duration(snap.duration_sec);
    text.draw_text(
        dc,
        &pos_str,
        D2D_RECT_F {
            left: pad,
            top: seek_hit.bottom() + 1.0,
            right: pad + 64.0,
            bottom: seek_hit.bottom() + 17.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;
    if let Some(hr) = state.seek_hover_ratio
        && snap.duration_sec > 0.0
    {
        let preview = format_duration(snap.duration_sec * hr.clamp(0.0, 1.0) as f64);
        text.draw_text(
            dc,
            &preview,
            D2D_RECT_F {
                left: pad + content_w * 0.3,
                top: seek_hit.bottom() + 1.0,
                right: pad + content_w * 0.7,
                bottom: seek_hit.bottom() + 17.0,
            },
            &accent_b,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: true,
                centered: true,
            },
        )?;
    }
    let dur_w = (dur_str.chars().count() as f32 * 6.4).clamp(26.0, 56.0);
    text.draw_text(
        dc,
        &dur_str,
        D2D_RECT_F {
            left: pad + content_w - dur_w,
            top: seek_hit.bottom() + 1.0,
            right: pad + content_w,
            bottom: seek_hit.bottom() + 17.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;

    // Transport controls row: Shuffle | Prev | (48px White Circle Play/Pause) | Next | Repeat.
    let cx = pad + content_w * 0.5;
    let ty = seek_hit.bottom() + 46.0;
    let play_r = Rect::new(cx - 24.0, ty - 24.0, 48.0, 48.0);
    let play_fill = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(252, 252, 254, 255)
        } else {
            Rgba::new(24, 26, 34, 255)
        },
    )?;
    let play_ink = as_brush(&make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(18, 20, 26, 255)
        } else {
            Rgba::new(255, 255, 255, 255)
        },
    )?)?;
    let pr = 24.0
        * state.anim.play_press_scale
        * if hovered == Some(MediaAction::TogglePlay) {
            1.05
        } else {
            1.0
        };
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 { X: cx, Y: ty },
                radiusX: pr,
                radiusY: pr,
            },
            &play_fill,
        );
    }
    // Sleek buffering orbital ring around Play button while resolving / buffering.
    if snap.is_loading || state.is_buffering {
        let ang = state.anim.buffer_spin_deg.to_radians();
        let orb_r = pr + 3.5;
        let orb_b = make_brush(dc, tok.accent)?;
        let steps = 10usize;
        for s in 0..steps {
            let a0 = ang + (s as f32 / steps as f32) * std::f32::consts::PI * 1.15;
            let a1 = ang + ((s + 1) as f32 / steps as f32) * std::f32::consts::PI * 1.15;
            unsafe {
                dc.DrawLine(
                    Vector2 {
                        X: cx + orb_r * a0.cos(),
                        Y: ty + orb_r * a0.sin(),
                    },
                    Vector2 {
                        X: cx + orb_r * a1.cos(),
                        Y: ty + orb_r * a1.sin(),
                    },
                    &orb_b,
                    2.0,
                    None,
                );
            }
        }
    }
    draw_catalog_icon(
        dc,
        factory,
        if snap.is_playing {
            "transport_pause"
        } else {
            "transport_play"
        },
        cx - 10.0,
        ty - 10.0,
        20.0,
        &play_ink,
    );
    hits.push(MediaHit {
        rect: play_r,
        action: MediaAction::TogglePlay,
        cursor: CursorKind::Hand,
    });

    let repeat_icon = match state.queue.repeat {
        RepeatMode::One => "repeat_one",
        _ => "repeat",
    };
    let mut buttons: Vec<(f32, &str, bool, MediaAction)> = vec![
        (cx - 54.0, "media_prev", false, MediaAction::PrevTrack),
        (cx + 54.0, "media_next", false, MediaAction::NextTrack),
    ];
    if state.local_active {
        buttons.push((
            cx - 96.0,
            "shuffle",
            state.queue.shuffle,
            MediaAction::ToggleShuffle,
        ));
        buttons.push((
            cx + 96.0,
            repeat_icon,
            state.queue.repeat != RepeatMode::Off,
            MediaAction::CycleRepeat,
        ));
    }
    for (bx, icon, active, act) in buttons {
        let br = Rect::new(bx - 16.0, ty - 16.0, 32.0, 32.0);
        if hovered == Some(act) {
            let hb = make_brush(dc, tok.control_hover)?;
            fill_rr(dc, br, 16.0, &hb);
        }
        draw_catalog_icon(
            dc,
            factory,
            icon,
            bx - 8.5,
            ty - 8.5,
            17.0,
            if active { &accent_b } else { &fg },
        );
        hits.push(MediaHit {
            rect: br,
            action: act,
            cursor: CursorKind::Hand,
        });
    }

    // Bottom section: isolated built-in player volume OR external SMTC SWITCH TO RECENT MUSIC.
    let mut bot_y = ty + 34.0;
    if !state.local_active && !state.history.is_empty() {
        let hdr_r = Rect::new(pad, bot_y, content_w - 86.0, 18.0);
        text.draw_text(
            dc,
            "SWITCH TO RECENT MUSIC",
            D2D_RECT_F {
                left: hdr_r.x + 2.0,
                top: hdr_r.y,
                right: hdr_r.right(),
                bottom: hdr_r.bottom(),
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 1.0,
                semibold: true,
                centered: false,
            },
        )?;
        let pause_app_label = format!("Pause {}", truncate_chars(&snap.app_name, 8));
        let pw = (pause_app_label.chars().count() as f32 * 5.8 + 14.0).clamp(58.0, 96.0);
        let pause_r = Rect::new(pad + content_w - pw, bot_y - 2.0, pw, 20.0);
        let pbg = make_brush(
            dc,
            if hovered == Some(MediaAction::PauseExternalSession) {
                tok.control_hover
            } else {
                tok.control_bg
            },
        )?;
        fill_rr(dc, pause_r, 6.0, &pbg);
        text.draw_text(
            dc,
            &pause_app_label,
            D2D_RECT_F {
                left: pause_r.x + 2.0,
                top: pause_r.y,
                right: pause_r.right() - 2.0,
                bottom: pause_r.bottom(),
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
            rect: pause_r,
            action: MediaAction::PauseExternalSession,
            cursor: CursorKind::Hand,
        });
        bot_y += 22.0;
        for (idx, tr) in state.history.iter().take(3).enumerate() {
            if bot_y + 34.0 > lh - 4.0 {
                break;
            }
            let rr = Rect::new(pad, bot_y, content_w, 33.0);
            draw_recent_row(
                dc, factory, text, rr, tr, idx, state, hovered, tok, &fg, &muted, hits,
            )?;
            bot_y += 35.0;
        }
    } else {
        let vy = (lh - 38.0).max(bot_y);
        let (vol_pct, vol_muted) = if state.local_active {
            (state.player_volume_pct, state.player_muted)
        } else {
            (state.volume_pct, state.muted)
        };
        let shown_v = if vol_muted { 0 } else { vol_pct };
        let vol_ic = if vol_muted || vol_pct == 0 {
            "volume_mute"
        } else if vol_pct < 35 {
            "volume_low"
        } else if vol_pct < 70 {
            "volume_mid"
        } else {
            "volume_high"
        };
        let mute_btn = Rect::new(pad, vy, 28.0, 28.0);
        let vb = make_brush(
            dc,
            if hovered == Some(MediaAction::ToggleMute) {
                tok.control_hover
            } else {
                tok.control_bg
            },
        )?;
        fill_rr(dc, mute_btn, 14.0, &vb);
        draw_catalog_icon(dc, factory, vol_ic, pad + 7.0, vy + 7.0, 14.0, &fg);
        hits.push(MediaHit {
            rect: mute_btn,
            action: MediaAction::ToggleMute,
            cursor: CursorKind::Hand,
        });

        let sl_r = Rect::new(pad + 36.0, vy + 1.0, content_w - 82.0, 26.0);
        let track_b = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, 28)
            } else {
                Rgba::new(0, 0, 0, 26)
            },
        )?;
        fill_rr(dc, sl_r, 13.0, &track_b);
        let ratio = shown_v as f32 / 100.0;
        let v_fw = (sl_r.w * ratio).max(sl_r.h).min(sl_r.w);
        let v_fill_b = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(248, 249, 252, 245)
            } else {
                Rgba::new(255, 255, 255, 250)
            },
        )?;
        fill_rr(dc, Rect::new(sl_r.x, sl_r.y, v_fw, sl_r.h), 13.0, &v_fill_b);
        hits.push(MediaHit {
            rect: sl_r,
            action: MediaAction::DragVolume,
            cursor: CursorKind::Hand,
        });

        text.draw_text(
            dc,
            &format!("{shown_v}%"),
            D2D_RECT_F {
                left: pad + content_w - 40.0,
                top: vy,
                right: pad + content_w,
                bottom: vy + 28.0,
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

    // Overflow `⋯` menu rendered LAST with smooth drop-in offset (`menu_open_t`).
    if state.more_menu_open || state.anim.menu_open_t > 0.05 {
        let mt = state.anim.menu_open_t.clamp(0.0, 1.0);
        let mw = 236.0;
        let mh = 114.0;
        let drop_y = (1.0 - mt) * -6.0;
        let mr = Rect::new(
            card.right() - mw - 6.0,
            more_r.bottom() + 4.0 + drop_y,
            mw,
            mh,
        );
        let m_alpha = (252.0 * mt.max(0.2)).round().clamp(0.0, 255.0) as u8;
        let mbg = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(26, 28, 36, m_alpha)
            } else {
                Rgba::new(248, 249, 252, m_alpha)
            },
        )?;
        let mbd = make_brush(dc, tok.border_strong)?;
        fill_rr(dc, mr, 10.0, &mbg);
        stroke_rr(dc, mr, 10.0, &mbd, 1.0);

        let mut menu_hits = Vec::new();
        text.draw_text(
            dc,
            &format!("Output: {}", truncate_chars(&state.output_device_name, 26)),
            D2D_RECT_F {
                left: mr.x + 10.0,
                top: mr.y + 8.0,
                right: mr.right() - 10.0,
                bottom: mr.y + 24.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
                semibold: false,
                centered: false,
            },
        )?;

        text.draw_text(
            dc,
            "Speed",
            D2D_RECT_F {
                left: mr.x + 10.0,
                top: mr.y + 30.0,
                right: mr.right() - 10.0,
                bottom: mr.y + 44.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 1.0,
                semibold: true,
                centered: false,
            },
        )?;
        let sw = (mr.w - 20.0 - 4.0 * 4.0) / 5.0;
        for (i, &spd) in PLAYBACK_SPEEDS.iter().enumerate() {
            let sr = Rect::new(mr.x + 10.0 + i as f32 * (sw + 4.0), mr.y + 46.0, sw, 22.0);
            let act = MediaAction::SetSpeed(i as u8);
            let sel = (state.playback_rate - spd).abs() < 0.05;
            let sb = make_brush(
                dc,
                if sel {
                    Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 80)
                } else if hovered == Some(act) {
                    tok.control_hover
                } else {
                    tok.control_bg
                },
            )?;
            fill_rr(dc, sr, 5.0, &sb);
            text.draw_text(
                dc,
                &format!("{spd}×"),
                D2D_RECT_F {
                    left: sr.x,
                    top: sr.y,
                    right: sr.right(),
                    bottom: sr.bottom(),
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 1.0,
                    semibold: sel,
                    centered: true,
                },
            )?;
            menu_hits.push(MediaHit {
                rect: sr,
                action: act,
                cursor: CursorKind::Hand,
            });
        }

        text.draw_text(
            dc,
            "Sleep Timer",
            D2D_RECT_F {
                left: mr.x + 10.0,
                top: mr.y + 72.0,
                right: mr.right() - 10.0,
                bottom: mr.y + 85.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 1.0,
                semibold: true,
                centered: false,
            },
        )?;
        let cur_sleep = state.sleep_timer_label();
        for (i, &lbl) in SLEEP_LABELS.iter().enumerate() {
            let sr = Rect::new(mr.x + 10.0 + i as f32 * (sw + 4.0), mr.y + 86.0, sw, 22.0);
            let act = MediaAction::SetSleep(i as u8);
            let sel = (lbl == "End" && cur_sleep == "End of track") || cur_sleep == lbl;
            let sb = make_brush(
                dc,
                if sel {
                    Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 80)
                } else if hovered == Some(act) {
                    tok.control_hover
                } else {
                    tok.control_bg
                },
            )?;
            fill_rr(dc, sr, 5.0, &sb);
            text.draw_text(
                dc,
                lbl,
                D2D_RECT_F {
                    left: sr.x,
                    top: sr.y,
                    right: sr.right(),
                    bottom: sr.bottom(),
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 1.0,
                    semibold: sel,
                    centered: true,
                },
            )?;
            menu_hits.push(MediaHit {
                rect: sr,
                action: act,
                cursor: CursorKind::Hand,
            });
        }
        // Prepend menu hits so clicks hit menu items instead of underlying seek/hero controls.
        menu_hits.append(hits);
        *hits = menu_hits;
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_recent_row(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    rr: Rect,
    tr: &TrackInfo,
    idx: usize,
    state: &SharedMediaState,
    hovered: Option<MediaAction>,
    tok: &SemanticTokens,
    fg: &windows::Win32::Graphics::Direct2D::ID2D1Brush,
    muted: &windows::Win32::Graphics::Direct2D::ID2D1Brush,
    hits: &mut Vec<MediaHit>,
) -> Result<()> {
    let act = MediaAction::PlayHistoryIndex(idx);
    let rem_act = MediaAction::RemoveHistoryIndex(idx);
    let row_hov = hovered == Some(act) || hovered == Some(rem_act);
    if row_hov {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, rr, 7.0, &hb);
    }
    let art_r = Rect::new(rr.x + 4.0, rr.y + 4.0, 26.0, 26.0);
    let thumb = state.result_thumbs.get(&tr.thumb_url).map(|a| a.as_ref());
    let alpha = state.anim.thumb_alpha(&tr.thumb_url);
    draw_track_art_alpha(dc, factory, art_r, 6.0, 11.0, &tr.reference, thumb, alpha)?;
    let text_right = if row_hov {
        rr.right() - 32.0
    } else {
        rr.right() - 26.0
    };
    text.draw_text(
        dc,
        &truncate_chars(&tr.title, 28),
        D2D_RECT_F {
            left: art_r.right() + 8.0,
            top: rr.y + 2.0,
            right: text_right,
            bottom: rr.y + 18.0,
        },
        fg,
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
            left: art_r.right() + 8.0,
            top: rr.y + 17.0,
            right: text_right,
            bottom: rr.y + 32.0,
        },
        muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.5,
            semibold: false,
            centered: false,
        },
    )?;
    if row_hov {
        let rem_r = Rect::new(rr.right() - 24.0, rr.y + (rr.h - 20.0) * 0.5, 20.0, 20.0);
        let rem_hov = hovered == Some(rem_act);
        let rem_bg = make_brush(
            dc,
            if rem_hov {
                Rgba::new(0xF8, 0x71, 0x71, 96)
            } else if tok.is_dark {
                Rgba::new(255, 255, 255, 22)
            } else {
                Rgba::new(0, 0, 0, 16)
            },
        )?;
        fill_rr(dc, rem_r, 10.0, &rem_bg);
        let rem_ink = as_brush(&make_brush(
            dc,
            if rem_hov {
                Rgba::new(0xFF, 0xFF, 0xFF, 255)
            } else {
                tok.fg_muted
            },
        )?)?;
        draw_catalog_icon(
            dc,
            factory,
            "close_x",
            rem_r.x + 5.5,
            rem_r.y + 5.5,
            9.0,
            &rem_ink,
        );
        // Push remove button FIRST so hover & clicks target `×` instead of playing the row.
        hits.push(MediaHit {
            rect: rem_r,
            action: rem_act,
            cursor: CursorKind::Hand,
        });
    } else {
        draw_catalog_icon(
            dc,
            factory,
            "transport_play",
            rr.right() - 18.0,
            rr.y + (rr.h - 11.0) * 0.5,
            11.0,
            muted,
        );
    }
    hits.push(MediaHit {
        rect: rr,
        action: act,
        cursor: CursorKind::Hand,
    });
    Ok(())
}
