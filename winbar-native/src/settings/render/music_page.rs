//! **Music** page — Now Playing preview, bar style, live visualizer toggle, wheel action, folders.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_music_page(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    cx: f32,
    mut y: f32,
    cw: f32,
    state: &SettingsState,
    hovered_action: Option<&SettingsAction>,
    c: &SettingsColors,
    tok: &SemanticTokens,
    hits: &mut Vec<SettingsHit>,
) -> Result<f32> {
    let fg = as_brush(&make_brush(dc, c.fg)?)?;
    let muted = as_brush(&make_brush(dc, c.muted)?)?;
    let gap = 10.0_f32;

    // Live Now Playing capsule preview card.
    let prev = Rect::new(cx, y, cw, 64.0);
    draw_card_frame(dc, prev, c)?;
    text.draw_text(
        dc,
        "Style preview",
        D2D_RECT_F {
            left: cx + 18.0,
            top: y,
            right: cx + cw - 240.0,
            bottom: y + prev.h,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;
    let mp_w = match state.config.media_bar_style {
        MediaBarStyle::DynamicIcon => 34.0,
        MediaBarStyle::Controls => 96.0,
        MediaBarStyle::Compact => 156.0,
        MediaBarStyle::Full => 204.0,
    };
    let mp = Rect::new(cx + cw - 18.0 - mp_w, y + 18.0, mp_w, 28.0);
    let mbg = make_brush(dc, c.sidebar_bg)?;
    let mbd = make_brush(dc, c.control_border)?;
    fill_rr(dc, mp, 14.0, &mbg);
    stroke_rr(dc, mp, 14.0, &mbd, 1.0);
    if state.config.media_bar_style == MediaBarStyle::DynamicIcon {
        let acc_s = make_brush(dc, c.accent)?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: mp.x + mp.w * 0.5,
                        Y: mp.y + 14.0,
                    },
                    radiusX: 7.0,
                    radiusY: 7.0,
                },
                &acc_s,
            );
        }
    } else {
        if state.config.media_show_art {
            let acc_s = make_brush(dc, c.accent)?;
            unsafe {
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            X: mp.x + 14.0,
                            Y: mp.y + 14.0,
                        },
                        radiusX: 7.0,
                        radiusY: 7.0,
                    },
                    &acc_s,
                );
            }
        }
        if matches!(
            state.config.media_bar_style,
            MediaBarStyle::Full | MediaBarStyle::Compact
        ) {
            let tx0 = if state.config.media_show_art {
                mp.x + 28.0
            } else {
                mp.x + 12.0
            };
            text.draw_text(
                dc,
                "Tose Naina",
                D2D_RECT_F {
                    left: tx0,
                    top: mp.y,
                    right: mp.right() - 56.0,
                    bottom: mp.bottom(),
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: true,
                    centered: false,
                },
            )?;
        }
        draw_catalog_icon(
            dc,
            factory,
            "media_prev",
            mp.right() - 52.0,
            mp.y + 8.0,
            11.0,
            &fg,
        );
        let play_c = make_brush(dc, c.fg)?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: mp.right() - 28.0,
                        Y: mp.y + 14.0,
                    },
                    radiusX: 9.0,
                    radiusY: 9.0,
                },
                &play_c,
            );
        }
        let bar_fill = make_brush(dc, c.sidebar_bg)?;
        fill_rr(
            dc,
            Rect::new(mp.right() - 31.2, mp.y + 10.0, 2.4, 8.0),
            1.0,
            &bar_fill,
        );
        fill_rr(
            dc,
            Rect::new(mp.right() - 27.2, mp.y + 10.0, 2.4, 8.0),
            1.0,
            &bar_fill,
        );
        draw_catalog_icon(
            dc,
            factory,
            "media_next",
            mp.right() - 16.0,
            mp.y + 8.0,
            11.0,
            &fg,
        );
    }
    y += prev.h + gap;

    let rh = draw_segmented_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Menu bar style",
        Some("Compact icon or full track pill"),
        &[
            (
                "Icon",
                state.config.media_bar_style == MediaBarStyle::DynamicIcon,
                SettingsAction::SetMediaBarStyle(MediaBarStyle::DynamicIcon),
            ),
            (
                "Controls",
                state.config.media_bar_style == MediaBarStyle::Controls,
                SettingsAction::SetMediaBarStyle(MediaBarStyle::Controls),
            ),
            (
                "Compact",
                state.config.media_bar_style == MediaBarStyle::Compact,
                SettingsAction::SetMediaBarStyle(MediaBarStyle::Compact),
            ),
            (
                "Full",
                state.config.media_bar_style == MediaBarStyle::Full,
                SettingsAction::SetMediaBarStyle(MediaBarStyle::Full),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    y += rh + gap;

    for (title, sub, on, act) in [
        (
            "Show album art",
            "Display circular cover art / vinyl disc next to the song title",
            state.config.media_show_art,
            SettingsAction::ToggleMediaShowArt,
        ),
        (
            "Animate equalizer & spinning icon",
            "Live animation while playing (pauses when paused or off)",
            state.config.show_visualizer,
            SettingsAction::ToggleShowVisualizer,
        ),
    ] {
        let hov = hovered_action == Some(&act);
        let (rh, rr) = draw_toggle_card(dc, text, cx, y, cw, title, Some(sub), on, hov, c, tok)?;
        hits.push(SettingsHit {
            rect: rr,
            action: act,
        });
        y += rh + gap;
    }

    // Scroll long song titles only applies to Compact & Full styles.
    let has_title_mode = matches!(
        state.config.media_bar_style,
        MediaBarStyle::Compact | MediaBarStyle::Full
    );
    if has_title_mode {
        let act = SettingsAction::ToggleMediaScrollTitle;
        let hov = hovered_action == Some(&act);
        let (rh, rr) = draw_toggle_card(
            dc,
            text,
            cx,
            y,
            cw,
            "Scroll long song titles",
            Some("Smoothly marquee long track names in the menu bar pill"),
            state.config.media_scroll_title,
            hov,
            c,
            tok,
        )?;
        hits.push(SettingsHit {
            rect: rr,
            action: act,
        });
        y += rh + gap;
    } else {
        let r = Rect::new(cx, y, cw, 62.0);
        draw_card_frame(dc, r, c)?;
        let dim = as_brush(&make_brush(dc, c.dim)?)?;
        text.draw_text(
            dc,
            "Scroll long song titles",
            D2D_RECT_F {
                left: cx + 18.0,
                top: y + 11.0,
                right: cx + cw - 120.0,
                bottom: y + 31.0,
            },
            &dim,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD,
                semibold: true,
                centered: false,
            },
        )?;
        text.draw_text(
            dc,
            "Applies to Compact & Full menu bar styles",
            D2D_RECT_F {
                left: cx + 18.0,
                top: y + 31.0,
                right: cx + cw - 120.0,
                bottom: y + 52.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.5,
                semibold: false,
                centered: false,
            },
        )?;
        y += r.h + gap;
    }

    let rh = draw_segmented_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Scroll wheel action",
        Some("What scrolling over the Now Playing capsule does"),
        &[
            (
                "Volume",
                state.config.media_wheel_action == MediaWheelAction::Volume,
                SettingsAction::SetMediaWheelAction(MediaWheelAction::Volume),
            ),
            (
                "Skip",
                state.config.media_wheel_action == MediaWheelAction::Skip,
                SettingsAction::SetMediaWheelAction(MediaWheelAction::Skip),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    y += rh + 20.0;

    y = draw_section_label(dc, text, cx, y, cw, "LOCAL MUSIC LIBRARY", c)?;
    let folder_rows = state.config.music_folders.len().max(1);
    let ml_h = 54.0 + folder_rows as f32 * 40.0;
    draw_card_frame(dc, Rect::new(cx, y, cw, ml_h), c)?;
    text.draw_text(
        dc,
        "Folders scanned by the built-in music player",
        D2D_RECT_F {
            left: cx + 18.0,
            top: y,
            right: cx + cw - 134.0,
            bottom: y + 54.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: false,
            centered: false,
        },
    )?;
    let add_r = Rect::new(cx + cw - 120.0, y + 11.0, 102.0, 32.0);
    draw_pill_btn(
        dc,
        text,
        add_r,
        "Add Folder",
        false,
        false,
        hovered_action == Some(&SettingsAction::AddMusicFolder),
        c,
    )?;
    hits.push(SettingsHit {
        rect: add_r,
        action: SettingsAction::AddMusicFolder,
    });
    let mut fy = y + 54.0;
    if state.config.music_folders.is_empty() {
        draw_divider(dc, cx, fy, cw, c)?;
        text.draw_text(
            dc,
            "Default: %USERPROFILE%\\Music",
            D2D_RECT_F {
                left: cx + 18.0,
                top: fy,
                right: cx + cw - 18.0,
                bottom: fy + 40.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: false,
                centered: false,
            },
        )?;
    } else {
        for (i, folder) in state.config.music_folders.iter().enumerate() {
            draw_divider(dc, cx, fy, cw, c)?;
            text.draw_text(
                dc,
                folder,
                D2D_RECT_F {
                    left: cx + 18.0,
                    top: fy,
                    right: cx + cw - 96.0,
                    bottom: fy + 40.0,
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: false,
                    centered: false,
                },
            )?;
            let rm_r = Rect::new(cx + cw - 84.0, fy + 7.0, 66.0, 26.0);
            let act = SettingsAction::RemoveMusicFolder(i);
            draw_pill_btn(
                dc,
                text,
                rm_r,
                "Remove",
                false,
                false,
                hovered_action == Some(&act),
                c,
            )?;
            hits.push(SettingsHit {
                rect: rm_r,
                action: act,
            });
            fy += 40.0;
        }
    }

    Ok(y + ml_h + 14.0)
}
