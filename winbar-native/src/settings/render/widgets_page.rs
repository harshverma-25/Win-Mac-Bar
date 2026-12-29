use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_widgets_page(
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

    y = draw_section_label(dc, text, cx, y, cw, "NOW PLAYING", c)?;
    let media_h = ROW_H_COMPACT * 3.0 + ROW_H_SUB * 3.0;
    draw_card_frame(dc, Rect::new(cx, y, cw, media_h), c)?;
    text.draw_text(
        dc,
        "Menu bar preview",
        D2D_RECT_F {
            left: cx + 18.0,
            top: y,
            right: cx + cw - 240.0,
            bottom: y + ROW_H_COMPACT,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;

    // Live Now Playing preview honoring `media_bar_style` & `media_show_art`!
    let mp_w = match state.config.media_bar_style {
        MediaBarStyle::DynamicIcon => 34.0,
        MediaBarStyle::Controls => 96.0,
        MediaBarStyle::Compact => 156.0,
        MediaBarStyle::Full => 204.0,
    };
    let mp = Rect::new(cx + cw - 16.0 - mp_w, y + 10.0, mp_w, 28.0);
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

    let mut ry = y + ROW_H_COMPACT;
    draw_divider(dc, cx, ry, cw, c)?;
    let h1 = draw_segmented_pill_row(
        dc,
        text,
        cx,
        ry,
        cw,
        "Menu bar style",
        &[
            (
                "Icon",
                state.config.media_bar_style == MediaBarStyle::DynamicIcon,
                SettingsAction::SetMediaBarStyle(MediaBarStyle::DynamicIcon),
            ),
            (
                "Ctrls",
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
    ry += h1;
    for (title, sub, on, act) in [
        (
            "Show album art in menu bar",
            "Display a small circular cover art / vinyl disc next to the song title.",
            state.config.media_show_art,
            SettingsAction::ToggleMediaShowArt,
        ),
        (
            "Animate equalizer & spinning icon",
            "Smoothly animate while music plays (pauses at 0% CPU when paused).",
            state.config.show_visualizer,
            SettingsAction::ToggleShowVisualizer,
        ),
        (
            "Scroll long song titles on hover",
            "Gently pan long song names when you hover over the menu bar widget.",
            state.config.media_scroll_title,
            SettingsAction::ToggleMediaScrollTitle,
        ),
    ] {
        draw_divider(dc, cx, ry, cw, c)?;
        let (rh, rr) = draw_v2_toggle_row(dc, text, cx, ry, cw, title, Some(sub), on, c, tok)?;
        hits.push(SettingsHit {
            rect: rr,
            action: act,
        });
        ry += rh;
    }
    draw_divider(dc, cx, ry, cw, c)?;
    let _ = draw_segmented_pill_row(
        dc,
        text,
        cx,
        ry,
        cw,
        "Scroll wheel action",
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
    y += media_h + 22.0;

    y = draw_section_label(dc, text, cx, y, cw, "STATUS MODULES", c)?;
    let sm_h = ROW_H_SUB + ROW_H_COMPACT;
    draw_card_frame(dc, Rect::new(cx, y, cw, sm_h), c)?;
    let (h_bp, r_bp) = draw_v2_toggle_row(
        dc,
        text,
        cx,
        y,
        cw,
        "Show battery percentage",
        Some("Display remaining charge percentage to the left of the battery icon."),
        state.config.show_battery_percent,
        c,
        tok,
    )?;
    hits.push(SettingsHit {
        rect: r_bp,
        action: SettingsAction::ToggleBatteryPercent,
    });
    draw_divider(dc, cx, y + h_bp, cw, c)?;
    let _ = draw_segmented_pill_row(
        dc,
        text,
        cx,
        y + h_bp,
        cw,
        "Weather temperature unit",
        &[
            (
                "°C",
                state.config.weather_unit == WeatherUnit::C,
                SettingsAction::SetWeatherUnit(WeatherUnit::C),
            ),
            (
                "°F",
                state.config.weather_unit == WeatherUnit::F,
                SettingsAction::SetWeatherUnit(WeatherUnit::F),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    y += sm_h + 22.0;

    y = draw_section_label(dc, text, cx, y, cw, "MUSIC LIBRARY", c)?;
    let folder_rows = state.config.music_folders.len().max(1);
    let ml_h = ROW_H_COMPACT + folder_rows as f32 * 36.0;
    draw_card_frame(dc, Rect::new(cx, y, cw, ml_h), c)?;
    text.draw_text(
        dc,
        "Local folders scanned by the built-in player",
        D2D_RECT_F {
            left: cx + 18.0,
            top: y,
            right: cx + cw - 134.0,
            bottom: y + ROW_H_COMPACT,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: false,
            centered: false,
        },
    )?;
    let add_r = Rect::new(cx + cw - 118.0, y + 8.0, 102.0, 32.0);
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
    let mut fy = y + ROW_H_COMPACT;
    if state.config.music_folders.is_empty() {
        draw_divider(dc, cx, fy, cw, c)?;
        text.draw_text(
            dc,
            "Default: %USERPROFILE%\\Music",
            D2D_RECT_F {
                left: cx + 18.0,
                top: fy,
                right: cx + cw - 18.0,
                bottom: fy + 36.0,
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
                    right: cx + cw - 92.0,
                    bottom: fy + 36.0,
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: false,
                    centered: false,
                },
            )?;
            let rm_r = Rect::new(cx + cw - 82.0, fy + 5.0, 66.0, 26.0);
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
            fy += 36.0;
        }
    }
    y += ml_h + 22.0;

    y = draw_section_label(dc, text, cx, y, cw, "CLIPBOARD & SPOTLIGHT", c)?;
    let cs_h = ROW_H_COMPACT + ROW_H_SUB * 5.0;
    draw_card_frame(dc, Rect::new(cx, y, cw, cs_h), c)?;
    let h_hk = draw_segmented_pill_row(
        dc,
        text,
        cx,
        y,
        cw,
        "Spotlight shortcut",
        &[
            (
                "Alt+Space",
                state.config.spotlight_hotkey == SpotlightHotkey::AltSpace,
                SettingsAction::SetSpotlightHotkey(SpotlightHotkey::AltSpace),
            ),
            (
                "Ctrl+Space",
                state.config.spotlight_hotkey == SpotlightHotkey::CtrlSpace,
                SettingsAction::SetSpotlightHotkey(SpotlightHotkey::CtrlSpace),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    let mut sy = y + h_hk;
    for (title, sub, on, act) in [
        (
            "Clipboard history capture",
            "Keep pinned & last 30 items encrypted with Windows DPAPI.",
            state.config.clipboard_capture,
            SettingsAction::ToggleClipboardCapture,
        ),
        (
            "Spotlight file search",
            "Search user files asynchronously inside Spotlight.",
            state.config.spotlight_files,
            SettingsAction::ToggleSpotlightFiles,
        ),
        (
            "Spotlight unit & currency conversions",
            "Evaluate math, units, and cached FX conversions inline.",
            state.config.spotlight_conversions,
            SettingsAction::ToggleSpotlightConversions,
        ),
        (
            "Search clipboard history in Spotlight",
            "Include recent in-memory clipboard snippets in search results.",
            state.config.spotlight_clipboard,
            SettingsAction::ToggleSpotlightClipboard,
        ),
        (
            "Show recent launches in Spotlight",
            "Display recently launched apps and commands when empty.",
            state.config.spotlight_recents,
            SettingsAction::ToggleSpotlightRecents,
        ),
    ] {
        draw_divider(dc, cx, sy, cw, c)?;
        let (rh, rr) = draw_v2_toggle_row(dc, text, cx, sy, cw, title, Some(sub), on, c, tok)?;
        hits.push(SettingsHit {
            rect: rr,
            action: act,
        });
        sy += rh;
    }

    let mut next_y = y + cs_h + 20.0;

    // ── Live Tools & Notifications summary card (synced with real top bar!) ──
    next_y = draw_section_label(dc, text, cx, next_y, cw, "TOOLS & NOTIFICATIONS", c)?;
    draw_card_frame(dc, Rect::new(cx, next_y, cw, ROW_H_SUB * 2.0), c)?;
    let fg = as_brush(&make_brush(dc, c.fg)?)?;
    let muted = as_brush(&make_brush(dc, c.muted)?)?;
    text.draw_text(
        dc,
        "Tools pill",
        D2D_RECT_F {
            left: cx + 18.0,
            top: next_y + 10.0,
            right: cx + cw - 200.0,
            bottom: next_y + 30.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        "Bundles Screenshot, Clipboard, Notes & Pomodoro with a morphing timer ring.",
        D2D_RECT_F {
            left: cx + 18.0,
            top: next_y + 30.0,
            right: cx + cw - 120.0,
            bottom: next_y + 50.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;
    let pill_r = Rect::new(cx + cw - 104.0, next_y + 18.0, 88.0, 24.0);
    let pill_bg = make_brush(dc, Rgba::new(c.accent.r, c.accent.g, c.accent.b, 38))?;
    let acc_b = as_brush(&make_brush(dc, c.accent)?)?;
    fill_rr(dc, pill_r, 12.0, &pill_bg);
    text.draw_text(
        dc,
        "4 Grouped",
        D2D_RECT_F {
            left: pill_r.x,
            top: pill_r.y,
            right: pill_r.right(),
            bottom: pill_r.bottom(),
        },
        &acc_b,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: true,
            centered: true,
        },
    )?;

    let ny2 = next_y + ROW_H_SUB;
    draw_divider(dc, cx, ny2, cw, c)?;
    text.draw_text(
        dc,
        "Notifications",
        D2D_RECT_F {
            left: cx + 18.0,
            top: ny2 + 10.0,
            right: cx + cw - 250.0,
            bottom: ny2 + 30.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        "Mirrors Windows toasts with DND toggle and unread badge on the bell icon.",
        D2D_RECT_F {
            left: cx + 18.0,
            top: ny2 + 30.0,
            right: cx + cw - 250.0,
            bottom: ny2 + 50.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;
    let b_priv = Rect::new(cx + cw - 232.0, ny2 + 16.0, 108.0, 28.0);
    let b_ban = Rect::new(cx + cw - 116.0, ny2 + 16.0, 100.0, 28.0);
    let btn_bg = make_brush(dc, c.control_bg)?;
    let btn_bd = make_brush(dc, c.control_border)?;
    fill_rr(dc, b_priv, 8.0, &btn_bg);
    stroke_rr(dc, b_priv, 8.0, &btn_bd, 0.85);
    fill_rr(dc, b_ban, 8.0, &btn_bg);
    stroke_rr(dc, b_ban, 8.0, &btn_bd, 0.85);
    text.draw_text(
        dc,
        "Privacy ↗",
        D2D_RECT_F {
            left: b_priv.x,
            top: b_priv.y,
            right: b_priv.right(),
            bottom: b_priv.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: true,
            centered: true,
        },
    )?;
    text.draw_text(
        dc,
        "Banners ↗",
        D2D_RECT_F {
            left: b_ban.x,
            top: b_ban.y,
            right: b_ban.right(),
            bottom: b_ban.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: true,
        },
    )?;
    hits.push(SettingsHit {
        rect: b_priv,
        action: SettingsAction::OpenWindowsUrl("ms-settings:privacy-notifications"),
    });
    hits.push(SettingsHit {
        rect: b_ban,
        action: SettingsAction::OpenWindowsUrl("ms-settings:notifications"),
    });

    Ok(ny2 + ROW_H_SUB + 12.0)
}
