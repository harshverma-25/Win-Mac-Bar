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
    let tint = tint_color(state, tok);
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let tint_b = as_brush(&make_brush(dc, tint)?)?;
    let snap = &state.snapshot;

    // ── Empty state (v4 spacious glass card + tinted CTA) ──
    if !snap.has_session && !snap.is_loading {
        let card = Rect::new(pad, top_y, content_w, 156.0);
        draw_v4_wash(dc, card, 18.0, tint, 0.05, tok)?;

        let cx = card.x + card.w * 0.5;
        let cy = card.y + 42.0;
        let halo_b = make_brush(dc, with_alpha(tint, if tok.is_dark { 0.16 } else { 0.12 }))?;
        let badge_b = make_brush(dc, with_alpha(tint, if tok.is_dark { 0.28 } else { 0.20 }))?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: 28.0,
                    radiusY: 28.0,
                },
                &halo_b,
            );
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: 21.0,
                    radiusY: 21.0,
                },
                &badge_b,
            );
        }
        draw_catalog_icon(dc, factory, "music_note", cx - 9.5, cy - 9.5, 19.0, &tint_b);

        text.draw_text(
            dc,
            "Nothing playing",
            D2D_RECT_F {
                left: card.x + 16.0,
                top: cy + 29.0,
                right: card.right() - 16.0,
                bottom: cy + 50.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD + 1.0,
                semibold: true,
                centered: true,
            },
        )?;
        use crate::media::ytdlp::YtdlpStatus;
        let setup = crate::media::ytdlp::ytdlp_status();
        let ytdlp_dl = setup == YtdlpStatus::Downloading;
        let setup_failed = setup == YtdlpStatus::Failed;
        let subtitle = match setup {
            YtdlpStatus::Downloading => "Preparing Music…",
            YtdlpStatus::Failed => "Music setup failed. Check your connection and retry.",
            _ => "Play from a browser, or search YouTube Music",
        };
        text.draw_text(
            dc,
            subtitle,
            D2D_RECT_F {
                left: card.x + 16.0,
                top: cy + 51.0,
                right: card.right() - 16.0,
                bottom: cy + 70.0,
            },
            if ytdlp_dl { &tint_b } else { &muted },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.5,
                semibold: ytdlp_dl,
                centered: true,
            },
        )?;

        // Primary v4 CTA button inside hero card (`Search YouTube Music`).
        let cta_w = 204.0;
        let cta_r = Rect::new(cx - cta_w * 0.5, card.bottom() - 44.0, cta_w, 34.0);
        let cta_action = if setup_failed {
            MediaAction::RetryYtdlp
        } else {
            MediaAction::FocusSearch
        };
        let cta_hov = hovered == Some(cta_action);
        let cta_col = if cta_hov {
            mix_rgba(tint, Rgba::new(255, 255, 255, 255), 0.14)
        } else {
            tint
        };
        let cta_bg = make_brush(dc, cta_col)?;
        fill_rr(dc, cta_r, 12.0, &cta_bg);
        let cta_ink = as_brush(&make_brush(dc, on_tint_ink(cta_col))?)?;
        draw_catalog_icon(
            dc,
            factory,
            if setup_failed { "music_note" } else { "search" },
            cta_r.x + 18.0,
            cta_r.y + 10.0,
            14.0,
            &cta_ink,
        );
        text.draw_text(
            dc,
            if setup_failed {
                "Retry music setup"
            } else {
                "Search YouTube Music"
            },
            D2D_RECT_F {
                left: cta_r.x + 34.0,
                top: cta_r.y,
                right: cta_r.right() - 12.0,
                bottom: cta_r.bottom(),
            },
            &cta_ink,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: true,
                centered: true,
            },
        )?;
        hits.push(MediaHit {
            rect: cta_r,
            action: cta_action,
            cursor: CursorKind::Hand,
        });

        // Secondary quick-launch glass pills.
        let by = card.bottom() + 10.0;
        let gap = 8.0;
        let bw = (content_w - gap) * 0.5;
        let sp_r = Rect::new(pad, by, bw, 34.0);
        let fd_r = Rect::new(pad + bw + gap, by, bw, 34.0);
        draw_bento_card(
            dc,
            sp_r,
            11.0,
            hovered == Some(MediaAction::OpenSpotify),
            tok,
        )?;
        draw_bento_card(
            dc,
            fd_r,
            11.0,
            hovered == Some(MediaAction::OpenMusicFolder),
            tok,
        )?;
        draw_catalog_icon(
            dc,
            factory,
            "spotify",
            sp_r.x + 26.0,
            sp_r.y + 9.5,
            15.0,
            &fg,
        );
        text.draw_text(
            dc,
            "Open Spotify",
            D2D_RECT_F {
                left: sp_r.x + 44.0,
                top: sp_r.y,
                right: sp_r.right() - 10.0,
                bottom: sp_r.bottom(),
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: true,
                centered: true,
            },
        )?;
        draw_catalog_icon(
            dc,
            factory,
            "folder",
            fd_r.x + 26.0,
            fd_r.y + 9.5,
            15.0,
            &fg,
        );
        text.draw_text(
            dc,
            "Music Folder",
            D2D_RECT_F {
                left: fd_r.x + 44.0,
                top: fd_r.y,
                right: fd_r.right() - 10.0,
                bottom: fd_r.bottom(),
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
            rect: sp_r,
            action: MediaAction::OpenSpotify,
            cursor: CursorKind::Hand,
        });
        hits.push(MediaHit {
            rect: fd_r,
            action: MediaAction::OpenMusicFolder,
            cursor: CursorKind::Hand,
        });

        // Persistent RECENTLY PLAYED quick-resume list (v4 individual rounded row cards).
        if !state.history.is_empty() {
            let mut ry = fd_r.bottom() + 14.0;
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
                if ry + ROW_H > lh - 10.0 {
                    break;
                }
                let rr = Rect::new(pad, ry, content_w, ROW_H);
                draw_recent_row(
                    dc, factory, text, rr, tr, idx, state, hovered, tok, tint, &fg, &muted, hits,
                )?;
                ry += ROW_H + ROW_GAP;
            }
        }
        return Ok(());
    }

    let mut cur_y = top_y;

    // Multi-app SMTC session switcher pills (`>= 2` sessions).
    if !state.local_active && snap.sessions.len() >= 2 {
        let mut sx = pad;
        for (idx, sess) in snap.sessions.iter().take(4).enumerate() {
            let label = truncate_chars(&sess.app_name, 14);
            let pw = (label.chars().count() as f32 * 6.4 + 20.0).clamp(56.0, 108.0);
            if sx + pw > pad + content_w {
                break;
            }
            let pr = Rect::new(sx, cur_y, pw, 24.0);
            let is_cur = state
                .selected_session_id
                .as_deref()
                .map(|id| id.eq_ignore_ascii_case(&sess.app_id))
                .unwrap_or(sess.app_id.eq_ignore_ascii_case(&snap.app_id));
            let act = MediaAction::SwitchSession(idx);
            let pbg = make_brush(
                dc,
                if is_cur {
                    with_alpha(tint, 0.24)
                } else if hovered == Some(act) {
                    tok.control_hover
                } else {
                    tok.control_bg
                },
            )?;
            fill_rr(dc, pr, 12.0, &pbg);
            text.draw_text(
                dc,
                &label,
                D2D_RECT_F {
                    left: pr.x + 6.0,
                    top: pr.y,
                    right: pr.right() - 6.0,
                    bottom: pr.bottom(),
                },
                if is_cur { &fg } else { &muted },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION,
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
        cur_y += 30.0;
    }

    // ── Hero glass card (v4: 110 DIP tall, 18 DIP radius, gradient wash, 86×86 art) ──
    let card = Rect::new(pad, cur_y, content_w, 110.0);
    draw_v4_wash(dc, card, 18.0, tint, 0.08, tok)?;

    // Ambient radial glow halo behind cover art.
    let art_base = Rect::new(card.x + 12.0, card.y + 12.0, 86.0, 86.0);
    let art_cx = art_base.x + art_base.w * 0.5;
    let art_cy = art_base.y + art_base.h * 0.5;
    let glow_b = make_brush(dc, with_alpha(tint, if tok.is_dark { 0.22 } else { 0.14 }))?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: art_cx,
                    Y: art_cy,
                },
                radiusX: 52.0,
                radiusY: 52.0,
            },
            &glow_b,
        );
    }

    // Scale-in bloom on track change (`0.94 -> 1.0`).
    let a_scale = state.anim.art_scale();
    let aw = art_base.w * a_scale;
    let ah = art_base.h * a_scale;
    let art_r = Rect::new(art_cx - aw * 0.5, art_cy - ah * 0.5, aw, ah);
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
        13.0,
        28.0,
        art_key,
        art_bytes,
        state.anim.art_fade_t,
    )?;
    let rim_b = make_brush(
        dc,
        Rgba::new(255, 255, 255, if tok.is_dark { 48 } else { 100 }),
    )?;
    stroke_rr(dc, art_r, 13.0, &rim_b, 0.9);

    // Top-right action buttons: Dismiss (×) + Overflow menu (⋯).
    let dismiss_r = Rect::new(card.right() - 32.0, card.y + 11.0, 22.0, 22.0);
    if hovered == Some(MediaAction::DismissSession) {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, dismiss_r, 11.0, &hb);
    }
    draw_catalog_icon(
        dc,
        factory,
        "close_x",
        dismiss_r.x + 6.0,
        dismiss_r.y + 6.0,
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

    let more_r = Rect::new(card.right() - 32.0, card.y + 39.0, 22.0, 22.0);
    if hovered == Some(MediaAction::ToggleMoreMenu) || state.more_menu_open {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, more_r, 11.0, &hb);
    }
    let dot_b = make_brush(
        dc,
        if state.more_menu_open || hovered == Some(MediaAction::ToggleMoreMenu) {
            tok.fg
        } else {
            tok.fg_muted
        },
    )?;
    for dx in [-4.5f32, 0.0, 4.5] {
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: more_r.x + more_r.w * 0.5 + dx,
                        Y: more_r.y + more_r.h * 0.5,
                    },
                    radiusX: 1.3,
                    radiusY: 1.3,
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

    // Hero title with live smooth marquee scrolling when wider than its slot.
    let info_x = art_base.right() + 14.0;
    let info_right = dismiss_r.x - 6.0;
    let title_str = if !snap.title.is_empty() {
        snap.title.as_str()
    } else if snap.is_loading {
        "Loading track…"
    } else {
        "Playing"
    };
    let title_style = TextStyle {
        family: DEFAULT_FONT_FAMILY,
        size_dip: FONT_SUBHEAD + 1.0,
        semibold: true,
        centered: false,
    };
    let title_box = Rect::new(info_x, card.y + 13.0, (info_right - info_x).max(20.0), 22.0);
    let full_title_w = text.measure_width(title_str, title_style);
    let overflow = (full_title_w - title_box.w).max(0.0);
    if overflow > 2.0 && state.anim.marquee_hero_elapsed > 0.0 {
        let shift = crate::media::anim::MediaAnimState::marquee_offset(
            state.anim.marquee_hero_elapsed,
            overflow + 12.0,
            28.0,
        );
        with_axis_clip(dc, title_box, |dc| {
            text.draw_text(
                dc,
                title_str,
                D2D_RECT_F {
                    left: title_box.x - shift,
                    top: title_box.y,
                    right: title_box.x - shift + full_title_w + 16.0,
                    bottom: title_box.bottom(),
                },
                &fg,
                title_style,
            )
        })?;
    } else {
        text.draw_text(
            dc,
            &truncate_chars(title_str, 34),
            D2D_RECT_F {
                left: title_box.x,
                top: title_box.y,
                right: title_box.right(),
                bottom: title_box.bottom(),
            },
            &fg,
            title_style,
        )?;
    }

    // Artist line.
    let artist_str = if !snap.artist.is_empty() {
        truncate_chars(&snap.artist, 30)
    } else if !snap.app_name.is_empty() {
        snap.app_name.clone()
    } else {
        "Unknown artist".to_owned()
    };
    text.draw_text(
        dc,
        &artist_str,
        D2D_RECT_F {
            left: info_x,
            top: card.y + 37.0,
            right: more_r.x - 6.0,
            bottom: card.y + 56.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: false,
            centered: false,
        },
    )?;

    // Bottom hero meta row: v4 tinted source badge + rounded pill equalizer + open external + buffering.
    let mut row_x = info_x;
    let row_y = card.y + 68.0;
    let badge_text = snap.source_badge();
    if !badge_text.is_empty() {
        let badge_w = text
            .measure_width(
                &badge_text,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 0.5,
                    semibold: true,
                    centered: false,
                },
            )
            .clamp(38.0, 92.0)
            + 14.0;
        let badge_r = Rect::new(row_x, row_y, badge_w, 20.0);
        let badge_bg = make_brush(dc, with_alpha(tint, if tok.is_dark { 0.22 } else { 0.16 }))?;
        fill_rr(dc, badge_r, 10.0, &badge_bg);
        let badge_ink = as_brush(&make_brush(dc, mix_rgba(tint, tok.fg, 0.35))?)?;
        text.draw_text(
            dc,
            &badge_text,
            D2D_RECT_F {
                left: badge_r.x + 2.0,
                top: badge_r.y,
                right: badge_r.right() - 2.0,
                bottom: badge_r.bottom(),
            },
            &badge_ink,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
                semibold: true,
                centered: true,
            },
        )?;
        row_x = badge_r.right() + 10.0;
    }

    draw_equalizer_bars(
        dc,
        row_x,
        row_y + 3.0,
        14.0,
        &state.anim.eq_bars,
        if snap.is_playing { tint } else { tok.fg_muted },
    )?;
    row_x += 26.0;

    let has_external = state
        .current_track_ref
        .as_deref()
        .is_some_and(crate::media::ytdlp::is_valid_http_url);
    if has_external {
        let ext_r = Rect::new(row_x, row_y - 1.0, 22.0, 22.0);
        if hovered == Some(MediaAction::OpenExternal) {
            let hb = make_brush(dc, tok.control_hover)?;
            fill_rr(dc, ext_r, 11.0, &hb);
        }
        draw_catalog_icon(
            dc,
            factory,
            "open_external",
            ext_r.x + 5.0,
            ext_r.y + 5.0,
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
        row_x += 26.0;
    }
    if snap.is_loading || state.is_buffering {
        text.draw_text(
            dc,
            "Loading…",
            D2D_RECT_F {
                left: row_x,
                top: row_y,
                right: card.right() - 12.0,
                bottom: row_y + 20.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: false,
            },
        )?;
    }

    cur_y = card.bottom() + 10.0;

    // Amber reconnecting/retrying pill OR red terminal error card with Retry & Skip.
    let setup_failed =
        crate::media::ytdlp::ytdlp_status() == crate::media::ytdlp::YtdlpStatus::Failed;
    let banner = if setup_failed {
        Some("Music setup failed")
    } else {
        state.status_banner.as_deref()
    };
    let is_error = setup_failed || state.status_is_error;
    if let Some(banner) = banner {
        let bh = if is_error { 34.0 } else { 26.0 };
        let br = Rect::new(pad, cur_y, content_w, bh);
        let col = if is_error {
            Rgba::new(0xFF, 0x45, 0x3A, 255)
        } else {
            Rgba::new(0xFF, 0x9F, 0x0A, 255)
        };
        let bg = make_brush(dc, Rgba::new(col.r, col.g, col.b, 36))?;
        let bd = make_brush(dc, Rgba::new(col.r, col.g, col.b, 110))?;
        fill_rr(dc, br, 10.0, &bg);
        stroke_rr(dc, br, 10.0, &bd, 0.9);
        let right_reserve = if is_error { 108.0 } else { 12.0 };
        let txt_left = if !is_error {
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
            br.x + 12.0
        };
        let txt_b = as_brush(&make_brush(dc, col)?)?;
        text.draw_text(
            dc,
            &truncate_chars(banner, 42),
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
        if is_error {
            let skip_r = Rect::new(br.right() - 48.0, br.y + 6.0, 42.0, 22.0);
            let retry_r = Rect::new(skip_r.x - 50.0, br.y + 6.0, 46.0, 22.0);
            for (r, label, act) in [
                (
                    retry_r,
                    "Retry",
                    if setup_failed {
                        MediaAction::RetryYtdlp
                    } else {
                        MediaAction::RetryStream
                    },
                ),
                (skip_r, "Skip", MediaAction::SkipStream),
            ] {
                let bb = make_brush(
                    dc,
                    if hovered == Some(act) {
                        Rgba::new(255, 255, 255, 52)
                    } else {
                        Rgba::new(255, 255, 255, 26)
                    },
                )?;
                fill_rr(dc, r, 7.0, &bb);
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
        cur_y = br.bottom() + 8.0;
    }

    // ── Inline v4 seek bar: `0:00  ────●────  3:42` with tinted active fill & hover tooltip ──
    let time_w = 40.0;
    let seek_row = Rect::new(pad, cur_y, content_w, 22.0);
    let pos_str = format_duration(snap.position_sec);
    let dur_str = if snap.duration_sec > 0.0 {
        format_duration(snap.duration_sec)
    } else {
        "—:—".to_owned()
    };
    text.draw_text(
        dc,
        &pos_str,
        D2D_RECT_F {
            left: seek_row.x,
            top: seek_row.y,
            right: seek_row.x + time_w,
            bottom: seek_row.bottom(),
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &dur_str,
        D2D_RECT_F {
            left: seek_row.right() - time_w,
            top: seek_row.y,
            right: seek_row.right(),
            bottom: seek_row.bottom(),
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: true,
        },
    )?;

    let seek_hit = Rect::new(
        seek_row.x + time_w + 4.0,
        seek_row.y,
        (seek_row.w - time_w * 2.0 - 8.0).max(20.0),
        seek_row.h,
    );
    let ht = state.anim.seek_hover_t.clamp(0.0, 1.0);
    let track_h = 4.0 + 2.0 * ht;
    let track_y = seek_hit.y + (seek_hit.h - track_h) * 0.5;
    let track_r = Rect::new(seek_hit.x, track_y, seek_hit.w, track_h);
    let track_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 34)
        } else {
            Rgba::new(0, 0, 0, 22)
        },
    )?;
    fill_rr(dc, track_r, track_h * 0.5, &track_bg);

    // Layer 2: Real buffered/cached byte range from local WinHTTP loopback proxy.
    if state.buffered_ratio > 0.01 && !snap.is_loading {
        let buf_w = (seek_hit.w * state.buffered_ratio.clamp(0.0, 1.0)).min(seek_hit.w);
        let buf_b = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, 68)
            } else {
                Rgba::new(0, 0, 0, 46)
            },
        )?;
        fill_rr(
            dc,
            Rect::new(seek_hit.x, track_y, buf_w, track_h),
            track_h * 0.5,
            &buf_b,
        );
    } else if snap.is_loading {
        let seg_w = seek_hit.w * 0.34;
        let phase = state.anim.shimmer_phase.rem_euclid(1.0);
        let sx = seek_hit.x + (seek_hit.w - seg_w) * phase;
        let sb = make_brush(dc, with_alpha(tint, 0.58))?;
        fill_rr(
            dc,
            Rect::new(sx, track_y, seg_w, track_h),
            track_h * 0.5,
            &sb,
        );
    }

    let fw = (seek_hit.w * snap.progress_ratio()).clamp(0.0, seek_hit.w);
    if let Some(hr) = state.seek_hover_ratio
        && ht > 0.05
    {
        let hx = seek_hit.w * hr.clamp(0.0, 1.0);
        let (x0, x1) = (fw.min(hx), fw.max(hx));
        let prev_b = make_brush(dc, with_alpha(tint, 0.36))?;
        fill_rr(
            dc,
            Rect::new(seek_hit.x + x0, track_y, (x1 - x0).max(0.0), track_h),
            track_h * 0.5,
            &prev_b,
        );
    }
    let fill_b = make_brush(dc, tint)?;
    if fw > 0.0 {
        fill_rr(
            dc,
            Rect::new(seek_hit.x, track_y, fw.max(track_h), track_h),
            track_h * 0.5,
            &fill_b,
        );
    }
    // Always-visible subtle v4 knob dot that grows on hover.
    if snap.duration_sec > 0.0 {
        let kx = seek_hit.x + fw.clamp(4.0, (seek_hit.w - 4.0).max(4.0));
        let kr = 4.5 + 2.0 * ht;
        let knob_b = make_brush(dc, mix_rgba(tint, tok.fg, 0.30))?;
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
                &knob_b,
            );
        }
    }
    // Floating glass timestamp tooltip pill directly above the hovered cursor.
    if let Some(hr) = state.seek_hover_ratio
        && ht > 0.15
        && snap.duration_sec > 0.0
    {
        let tip_txt = format_duration(snap.duration_sec * hr.clamp(0.0, 1.0) as f64);
        let tw = (tip_txt.len() as f32 * 6.5 + 14.0).clamp(40.0, 68.0);
        let cx_tip = seek_hit.x + seek_hit.w * hr.clamp(0.0, 1.0);
        let tx = (cx_tip - tw * 0.5).clamp(pad, pad + content_w - tw);
        let tip_r = Rect::new(tx, track_y - 24.0, tw, 18.0);
        let tip_bg = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(24, 26, 36, 240)
            } else {
                Rgba::new(252, 252, 255, 246)
            },
        )?;
        let tip_bd = make_brush(dc, with_alpha(tint, 0.45))?;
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

    // ── Transport controls row (v4: Shuffle · Prev · Tinted Play/Pause · Next · Repeat) ──
    let cx = pad + content_w * 0.5;
    let ty = seek_row.bottom() + 34.0;
    let play_r = Rect::new(cx - 22.0, ty - 22.0, 44.0, 44.0);
    let pr = 22.0
        * state.anim.play_press_scale
        * if hovered == Some(MediaAction::TogglePlay) {
            1.06
        } else {
            1.0
        };
    // Gentle breathing ambient halo while playing.
    if snap.is_playing {
        let pulse = 0.5 + 0.5 * state.anim.play_glow_phase.sin();
        let glow_r = pr + 4.0 + pulse * 3.5;
        let glow_a = 0.14 + pulse * 0.10;
        let play_glow = make_brush(dc, with_alpha(tint, glow_a))?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: ty },
                    radiusX: glow_r,
                    radiusY: glow_r,
                },
                &play_glow,
            );
        }
    }
    let play_col = if hovered == Some(MediaAction::TogglePlay) {
        mix_rgba(tint, Rgba::new(255, 255, 255, 255), 0.12)
    } else {
        tint
    };
    let play_fill = make_brush(dc, play_col)?;
    let play_ink = as_brush(&make_brush(dc, on_tint_ink(play_col))?)?;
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
        let orb_r = pr + 4.0;
        let orb_b = make_brush(dc, mix_rgba(tint, tok.fg, 0.35))?;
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
        cx - 9.5,
        ty - 9.5,
        19.0,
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
    let mut buttons: Vec<(f32, f32, &str, bool, MediaAction)> = vec![
        (cx - 52.0, 34.0, "media_prev", false, MediaAction::PrevTrack),
        (cx + 52.0, 34.0, "media_next", false, MediaAction::NextTrack),
    ];
    if state.local_active {
        buttons.push((
            cx - 94.0,
            30.0,
            "shuffle",
            state.queue.shuffle,
            MediaAction::ToggleShuffle,
        ));
        buttons.push((
            cx + 94.0,
            30.0,
            repeat_icon,
            state.queue.repeat != RepeatMode::Off,
            MediaAction::CycleRepeat,
        ));
    }
    for (bx, sz, icon, active, act) in buttons {
        let br = Rect::new(bx - sz * 0.5, ty - sz * 0.5, sz, sz);
        if active {
            let ab = make_brush(dc, with_alpha(tint, 0.22))?;
            fill_rr(dc, br, sz * 0.5, &ab);
        } else if hovered == Some(act) {
            let hb = make_brush(dc, tok.control_hover)?;
            fill_rr(dc, br, sz * 0.5, &hb);
        }
        draw_catalog_icon(
            dc,
            factory,
            icon,
            bx - 8.5,
            ty - 8.5,
            17.0,
            if active { &tint_b } else { &fg },
        );
        hits.push(MediaHit {
            rect: br,
            action: act,
            cursor: CursorKind::Hand,
        });
    }

    // ── Bottom section: v4 thick tinted Volume pill OR external SMTC SWITCH TO RECENT ──
    let mut bot_y = ty + 34.0;
    if !state.local_active && !state.history.is_empty() {
        let hdr_r = Rect::new(pad, bot_y, content_w - 92.0, 18.0);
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
        let pause_app_label = format!("Pause {}", truncate_chars(&snap.app_name, 9));
        let pw = (pause_app_label.chars().count() as f32 * 5.8 + 16.0).clamp(62.0, 102.0);
        let pause_r = Rect::new(pad + content_w - pw, bot_y - 2.0, pw, 22.0);
        let pbg = make_brush(
            dc,
            if hovered == Some(MediaAction::PauseExternalSession) {
                tok.control_hover
            } else {
                tok.control_bg
            },
        )?;
        fill_rr(dc, pause_r, 8.0, &pbg);
        text.draw_text(
            dc,
            &pause_app_label,
            D2D_RECT_F {
                left: pause_r.x + 4.0,
                top: pause_r.y,
                right: pause_r.right() - 4.0,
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
        bot_y += 24.0;
        for (idx, tr) in state.history.iter().take(3).enumerate() {
            if bot_y + ROW_H > lh - 6.0 {
                break;
            }
            let rr = Rect::new(pad, bot_y, content_w, ROW_H);
            draw_recent_row(
                dc, factory, text, rr, tr, idx, state, hovered, tok, tint, &fg, &muted, hits,
            )?;
            bot_y += ROW_H + ROW_GAP;
        }
    } else {
        let vy = (lh - 42.0).max(bot_y);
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

        let sl_r = Rect::new(pad + 36.0, vy + 2.0, content_w - 84.0, 24.0);
        let track_b = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, 26)
            } else {
                Rgba::new(0, 0, 0, 20)
            },
        )?;
        fill_rr(dc, sl_r, 12.0, &track_b);
        let ratio = shown_v as f32 / 100.0;
        let v_fw = (sl_r.h + (sl_r.w - sl_r.h) * ratio).max(sl_r.h).min(sl_r.w);
        let v_fill_b = make_brush(dc, tint)?;
        fill_rr(dc, Rect::new(sl_r.x, sl_r.y, v_fw, sl_r.h), 12.0, &v_fill_b);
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

    // ── Overflow `⋯` menu rendered LAST with smooth drop-in offset (`menu_open_t`) ──
    if state.more_menu_open {
        let mt = state.anim.menu_open_t.clamp(0.0, 1.0);
        let mw = 252.0;
        let mh = 120.0;
        let drop_y = (1.0 - mt) * -8.0;
        let mr = Rect::new(
            card.right() - mw - 8.0,
            more_r.bottom() + 6.0 + drop_y,
            mw,
            mh,
        );
        let m_alpha = (252.0 * mt.max(0.2)).round().clamp(0.0, 255.0) as u8;
        let mbg = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(22, 24, 34, m_alpha)
            } else {
                Rgba::new(250, 251, 254, m_alpha)
            },
        )?;
        let mbd = make_brush(dc, tok.border_strong)?;
        fill_rr(dc, mr, 14.0, &mbg);
        stroke_rr(dc, mr, 14.0, &mbd, 1.0);

        let mut menu_hits = Vec::new();
        text.draw_text(
            dc,
            &format!("Output: {}", truncate_chars(&state.output_device_name, 30)),
            D2D_RECT_F {
                left: mr.x + 12.0,
                top: mr.y + 9.0,
                right: mr.right() - 12.0,
                bottom: mr.y + 25.0,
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
                left: mr.x + 12.0,
                top: mr.y + 31.0,
                right: mr.right() - 12.0,
                bottom: mr.y + 45.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 1.0,
                semibold: true,
                centered: false,
            },
        )?;
        let sw = (mr.w - 24.0 - 4.0 * 4.0) / 5.0;
        for (i, &spd) in PLAYBACK_SPEEDS.iter().enumerate() {
            let sr = Rect::new(mr.x + 12.0 + i as f32 * (sw + 4.0), mr.y + 47.0, sw, 24.0);
            let act = MediaAction::SetSpeed(i as u8);
            let sel = (state.playback_rate - spd).abs() < 0.05;
            let sb = make_brush(
                dc,
                if sel {
                    with_alpha(tint, 0.30)
                } else if hovered == Some(act) {
                    tok.control_hover
                } else {
                    tok.control_bg
                },
            )?;
            fill_rr(dc, sr, 7.0, &sb);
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
                left: mr.x + 12.0,
                top: mr.y + 75.0,
                right: mr.right() - 12.0,
                bottom: mr.y + 88.0,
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
            let sr = Rect::new(mr.x + 12.0 + i as f32 * (sw + 4.0), mr.y + 89.0, sw, 24.0);
            let act = MediaAction::SetSleep(i as u8);
            let sel = (lbl == "End" && cur_sleep == "End of track") || cur_sleep == lbl;
            let sb = make_brush(
                dc,
                if sel {
                    with_alpha(tint, 0.30)
                } else if hovered == Some(act) {
                    tok.control_hover
                } else {
                    tok.control_bg
                },
            )?;
            fill_rr(dc, sr, 7.0, &sb);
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
    tint: Rgba,
    fg: &windows::Win32::Graphics::Direct2D::ID2D1Brush,
    muted: &windows::Win32::Graphics::Direct2D::ID2D1Brush,
    hits: &mut Vec<MediaHit>,
) -> Result<()> {
    let act = MediaAction::PlayHistoryIndex(idx);
    let rem_act = MediaAction::RemoveHistoryIndex(idx);
    let row_hov = hovered == Some(act) || hovered == Some(rem_act);
    draw_bento_card(dc, rr, 11.0, row_hov, tok)?;

    let art_r = Rect::new(rr.x + 7.0, rr.y + (rr.h - 34.0) * 0.5, 34.0, 34.0);
    let thumb = state.result_thumbs.get(&tr.thumb_url).map(|a| a.as_ref());
    let alpha = state.anim.thumb_alpha(&tr.thumb_url);
    draw_track_art_alpha(dc, factory, art_r, 8.0, 13.0, &tr.reference, thumb, alpha)?;

    let text_right = if row_hov {
        rr.right() - 36.0
    } else {
        rr.right() - 30.0
    };
    text.draw_text(
        dc,
        &truncate_chars(&tr.title, 34),
        D2D_RECT_F {
            left: art_r.right() + 10.0,
            top: rr.y + 7.0,
            right: text_right,
            bottom: rr.y + 25.0,
        },
        fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: true,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &truncate_chars(&tr.artist, 32),
        D2D_RECT_F {
            left: art_r.right() + 10.0,
            top: rr.y + 25.0,
            right: text_right,
            bottom: rr.y + 41.0,
        },
        muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;
    if row_hov {
        let rem_r = Rect::new(rr.right() - 30.0, rr.y + (rr.h - 22.0) * 0.5, 22.0, 22.0);
        let rem_hov = hovered == Some(rem_act);
        let rem_bg = make_brush(
            dc,
            if rem_hov {
                Rgba::new(0xFF, 0x45, 0x3A, 120)
            } else if tok.is_dark {
                Rgba::new(255, 255, 255, 24)
            } else {
                Rgba::new(0, 0, 0, 16)
            },
        )?;
        fill_rr(dc, rem_r, 11.0, &rem_bg);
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
            rem_r.x + 6.5,
            rem_r.y + 6.5,
            9.0,
            &rem_ink,
        );
        hits.push(MediaHit {
            rect: rem_r,
            action: rem_act,
            cursor: CursorKind::Hand,
        });
    } else {
        let play_ink = as_brush(&make_brush(dc, with_alpha(tint, 0.80))?)?;
        draw_catalog_icon(
            dc,
            factory,
            "transport_play",
            rr.right() - 22.0,
            rr.y + (rr.h - 12.0) * 0.5,
            12.0,
            &play_ink,
        );
    }
    hits.push(MediaHit {
        rect: rr,
        action: act,
        cursor: CursorKind::Hand,
    });
    Ok(())
}
