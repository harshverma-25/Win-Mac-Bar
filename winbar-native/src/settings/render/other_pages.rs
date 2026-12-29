use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_taskbar_page(
    dc: &ID2D1DeviceContext,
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
    draw_card_frame(dc, Rect::new(cx, y, cw, ROW_H_SUB), c)?;
    let (_, rr) = draw_v2_toggle_row(
        dc,
        text,
        cx,
        y,
        cw,
        "Restore previous Windows settings on exit",
        Some("On normal exit, restore the taskbar preferences captured when WinBar started."),
        state.config.taskbar_restore_on_exit,
        c,
        tok,
    )?;
    hits.push(SettingsHit {
        rect: rr,
        action: SettingsAction::ToggleTaskbarRestore,
    });
    y += ROW_H_SUB + 22.0;

    y = draw_section_label(dc, text, cx, y, cw, "LAYOUT & BEHAVIOR", c)?;
    let align_val = state.extra_str("taskbar_alignment", "Center");
    let size_val = state.extra_str("taskbar_size", "Normal");
    let auto_hide = state.extra_bool("taskbar_auto_hide", true);
    let search_val = state.extra_str("taskbar_search_mode", "Full box");
    let combine_val = state.extra_str("taskbar_combine", "Always");

    let c1_h = ROW_H_COMPACT * 4.0 + ROW_H_SUB;
    draw_card_frame(dc, Rect::new(cx, y, cw, c1_h), c)?;
    let h1 = draw_segmented_pill_row(
        dc,
        text,
        cx,
        y,
        cw,
        "Alignment",
        &[
            (
                "Left",
                align_val == "Left",
                SettingsAction::SetTaskbarAlignment("Left"),
            ),
            (
                "Center",
                align_val != "Left",
                SettingsAction::SetTaskbarAlignment("Center"),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    let mut ry = y + h1;
    draw_divider(dc, cx, ry, cw, c)?;
    let (h2, hr2) = draw_v2_combo_row(
        dc,
        text,
        cx,
        ry,
        cw,
        "Taskbar size",
        &size_val,
        COMBO_W,
        hovered_action == Some(&SettingsAction::CycleTaskbarSize),
        c,
    )?;
    hits.push(SettingsHit {
        rect: hr2,
        action: SettingsAction::CycleTaskbarSize,
    });
    ry += h2;
    draw_divider(dc, cx, ry, cw, c)?;
    let (h3, hr3) = draw_v2_toggle_row(
        dc,
        text,
        cx,
        ry,
        cw,
        "Auto-hide taskbar",
        Some("Saved in config — applies when live Windows taskbar mode is enabled."),
        auto_hide,
        c,
        tok,
    )?;
    hits.push(SettingsHit {
        rect: hr3,
        action: SettingsAction::ToggleTaskbarAutoHide,
    });
    ry += h3;
    draw_divider(dc, cx, ry, cw, c)?;
    let (h4, hr4) = draw_v2_combo_row(
        dc,
        text,
        cx,
        ry,
        cw,
        "Search bar",
        &search_val,
        COMBO_W,
        hovered_action == Some(&SettingsAction::CycleTaskbarSearch),
        c,
    )?;
    hits.push(SettingsHit {
        rect: hr4,
        action: SettingsAction::CycleTaskbarSearch,
    });
    ry += h4;
    draw_divider(dc, cx, ry, cw, c)?;
    let (_, hr5) = draw_v2_combo_row(
        dc,
        text,
        cx,
        ry,
        cw,
        "Combine taskbar buttons",
        &combine_val,
        COMBO_W,
        hovered_action == Some(&SettingsAction::CycleTaskbarCombine),
        c,
    )?;
    hits.push(SettingsHit {
        rect: hr5,
        action: SettingsAction::CycleTaskbarCombine,
    });
    y += c1_h + 22.0;

    y = draw_section_label(dc, text, cx, y, cw, "TASKBAR TRIM (TEMPORARY)", c)?;
    let trim_val = state.extra_str("taskbar_trim_mode", "Floating pill (Apps only)");
    let c2_h = ROW_H_COMPACT * 3.0;
    draw_card_frame(dc, Rect::new(cx, y, cw, c2_h), c)?;
    let (t1, tr1) = draw_v2_combo_row(
        dc,
        text,
        cx,
        y,
        cw,
        "Trim mode",
        &trim_val,
        COMBO_W,
        hovered_action == Some(&SettingsAction::CycleTaskbarTrimMode),
        c,
    )?;
    hits.push(SettingsHit {
        rect: tr1,
        action: SettingsAction::CycleTaskbarTrimMode,
    });
    let mut ty = y + t1;
    draw_divider(dc, cx, ty, cw, c)?;
    let rad = state.config.taskbar_pill_radius.clamp(0, 16);
    let (t2, tr2) = draw_v2_slider_row(
        dc,
        text,
        cx,
        ty,
        cw,
        "Pill corner radius",
        "0px",
        &format!("{rad}px"),
        rad as f32 / 16.0,
        c,
    )?;
    hits.push(SettingsHit {
        rect: tr2,
        action: SettingsAction::Slider(SliderId::TaskbarPillRadius),
    });
    ty += t2;
    draw_divider(dc, cx, ty, cw, c)?;
    let pad = state.config.taskbar_pill_padding.clamp(0, 24);
    let (_, tr3) = draw_v2_slider_row(
        dc,
        text,
        cx,
        ty,
        cw,
        "Pill side padding",
        "0px",
        &format!("{pad}px"),
        pad as f32 / 24.0,
        c,
    )?;
    hits.push(SettingsHit {
        rect: tr3,
        action: SettingsAction::Slider(SliderId::TaskbarPillPadding),
    });

    Ok(y + c2_h + 12.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_datetime_page(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    cx: f32,
    mut y: f32,
    cw: f32,
    state: &SettingsState,
    c: &SettingsColors,
    tok: &SemanticTokens,
    hits: &mut Vec<SettingsHit>,
) -> Result<f32> {
    let fg = as_brush(&make_brush(dc, c.fg)?)?;
    y = draw_section_label(dc, text, cx, y, cw, "CLOCK FORMAT", c)?;
    let card_h = ROW_H_COMPACT + ROW_H_SUB * 4.0;
    draw_card_frame(dc, Rect::new(cx, y, cw, card_h), c)?;

    text.draw_text(
        dc,
        "Menu bar preview",
        D2D_RECT_F {
            left: cx + 18.0,
            top: y,
            right: cx + cw - 246.0,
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
    let sample = format_live_style_clock(state);
    let pr = Rect::new(cx + cw - 224.0, y + 9.0, 208.0, 30.0);
    let pb = make_brush(dc, c.control_bg)?;
    let pbd = make_brush(dc, c.control_border)?;
    fill_rr(dc, pr, CTRL_RADIUS, &pb);
    stroke_rr(dc, pr, CTRL_RADIUS, &pbd, 1.0);
    text.draw_text(
        dc,
        &sample,
        D2D_RECT_F {
            left: pr.x + 8.0,
            top: pr.y,
            right: pr.right() - 8.0,
            bottom: pr.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: true,
            centered: true,
        },
    )?;

    let mut ry = y + ROW_H_COMPACT;
    for (title, sub, on, act) in [
        (
            "24-hour time",
            "Display time as 14:30 instead of 2:30 PM.",
            state.config.clock_24h,
            SettingsAction::ToggleClock24h,
        ),
        (
            "Show the day of the week",
            "Include weekday abbreviation before the date (e.g. Mon).",
            state.config.clock_show_weekday,
            SettingsAction::ToggleClockWeekday,
        ),
        (
            "Show date",
            "Include month and day (e.g. 28 Dec).",
            state.config.clock_show_date,
            SettingsAction::ToggleClockDate,
        ),
        (
            "Display the time with seconds",
            "Update the menu bar clock every second.",
            state.config.clock_show_seconds,
            SettingsAction::ToggleClockSeconds,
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

    Ok(y + card_h + 12.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_general_page(
    dc: &ID2D1DeviceContext,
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
    y = draw_section_label(dc, text, cx, y, cw, "SYSTEM", c)?;
    let sys_h = ROW_H_SUB * 3.0;
    draw_card_frame(dc, Rect::new(cx, y, cw, sys_h), c)?;
    let launch_login = state.extra_bool("launch_at_login", false);
    let mut ry = y;
    for (i, (title, sub, on, act)) in [
        (
            "Reserve top screen space",
            "Prevent maximized windows from sliding underneath WinBar.",
            state.config.reserve_screen_space,
            SettingsAction::ToggleReserveSpace,
        ),
        (
            "Auto-hide in full screen",
            "Slides WinBar away automatically during fullscreen apps and games.",
            state.config.auto_hide_fullscreen,
            SettingsAction::ToggleAutoHideFullscreen,
        ),
        (
            "Launch at login",
            "Saved in config — applies when startup registration is enabled.",
            launch_login,
            SettingsAction::ToggleLaunchAtLogin,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        if i > 0 {
            draw_divider(dc, cx, ry, cw, c)?;
        }
        let (rh, rr) = draw_v2_toggle_row(dc, text, cx, ry, cw, title, Some(sub), on, c, tok)?;
        hits.push(SettingsHit {
            rect: rr,
            action: act,
        });
        ry += rh;
    }
    y += sys_h + 22.0;

    y = draw_section_label(dc, text, cx, y, cw, "CONFIGURATION", c)?;
    draw_card_frame(dc, Rect::new(cx, y, cw, 62.0), c)?;
    let mut bx = cx + 16.0;
    for (lbl, bw, act) in [
        ("Config Folder", 112.0, SettingsAction::OpenConfigFolder),
        ("Crash Log", 96.0, SettingsAction::OpenCrashLog),
        ("Export…", 90.0, SettingsAction::ExportConfig),
        ("Import…", 90.0, SettingsAction::ImportConfig),
    ] {
        let br = Rect::new(bx, y + 15.0, bw, 32.0);
        draw_pill_btn(
            dc,
            text,
            br,
            lbl,
            false,
            false,
            hovered_action == Some(&act),
            c,
        )?;
        hits.push(SettingsHit {
            rect: br,
            action: act,
        });
        bx += bw + 10.0;
    }
    y += 84.0;
    y = draw_section_label(dc, text, cx, y, cw, "KEYBOARD SHORTCUTS", c)?;
    let shortcuts = [
        ("Spotlight Search", "Alt + Space"),
        ("Area Screenshot", "Ctrl + PrintScreen"),
        ("Close Active Popup", "Esc"),
    ];
    let sc_h = ROW_H_COMPACT * shortcuts.len() as f32;
    draw_card_frame(dc, Rect::new(cx, y, cw, sc_h), c)?;
    let fg_s = as_brush(&make_brush(dc, c.fg)?)?;
    let mut sy = y;
    for (i, (label, keys)) in shortcuts.into_iter().enumerate() {
        if i > 0 {
            draw_divider(dc, cx, sy, cw, c)?;
        }
        text.draw_text(
            dc,
            label,
            D2D_RECT_F {
                left: cx + 18.0,
                top: sy,
                right: cx + cw - 190.0,
                bottom: sy + ROW_H_COMPACT,
            },
            &fg_s,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD,
                semibold: true,
                centered: false,
            },
        )?;
        let kw = (keys.len() as f32 * 7.6 + 22.0).max(60.0);
        let kr = Rect::new(cx + cw - 18.0 - kw, sy + 12.0, kw, 26.0);
        let kbg = make_brush(dc, c.control_bg)?;
        let kbd = make_brush(dc, c.control_border)?;
        fill_rr(dc, kr, 7.0, &kbg);
        stroke_rr(dc, kr, 7.0, &kbd, 0.85);
        text.draw_text(
            dc,
            keys,
            D2D_RECT_F {
                left: kr.x,
                top: kr.y,
                right: kr.right(),
                bottom: kr.bottom(),
            },
            &fg_s,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: true,
                centered: true,
            },
        )?;
        sy += ROW_H_COMPACT;
    }
    Ok(y + sc_h + 16.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_updates_page(
    dc: &ID2D1DeviceContext,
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

    y = draw_section_label(dc, text, cx, y, cw, "SOFTWARE UPDATE", c)?;
    let h = 64.0 + ROW_H_SUB;
    draw_card_frame(dc, Rect::new(cx, y, cw, h), c)?;
    text.draw_text(
        dc,
        concat!("WinBar v", env!("CARGO_PKG_VERSION")),
        D2D_RECT_F {
            left: cx + 18.0,
            top: y + 12.0,
            right: cx + cw - 172.0,
            bottom: y + 32.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;
    let sub = state
        .update_status
        .as_deref()
        .unwrap_or("Check GitHub Releases for new WinBar builds.");
    text.draw_text(
        dc,
        sub,
        D2D_RECT_F {
            left: cx + 18.0,
            top: y + 32.0,
            right: cx + cw - 172.0,
            bottom: y + 54.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION + 0.5,
            semibold: false,
            centered: false,
        },
    )?;
    let chk_r = Rect::new(cx + cw - 156.0, y + 16.0, 140.0, 32.0);
    draw_pill_btn(
        dc,
        text,
        chk_r,
        "Check for Updates",
        false,
        false,
        hovered_action == Some(&SettingsAction::CheckUpdates),
        c,
    )?;
    hits.push(SettingsHit {
        rect: chk_r,
        action: SettingsAction::CheckUpdates,
    });
    draw_divider(dc, cx, y + 64.0, cw, c)?;
    let (_, tr) = draw_v2_toggle_row(
        dc,
        text,
        cx,
        y + 64.0,
        cw,
        "Automatically check for updates",
        Some("Checks signed update.json on GitHub Releases (no API rate limits)."),
        state.config.auto_check_updates,
        c,
        tok,
    )?;
    hits.push(SettingsHit {
        rect: tr,
        action: SettingsAction::ToggleAutoCheckUpdates,
    });
    let mut cur_y = y + h + 12.0;

    // Show rich "Update Available" card with release notes, progress bar, Install & Skip actions.
    if let Some(tag) = state.update_available_tag.as_deref() {
        let notes_h = if state.update_available_notes.is_empty() {
            0.0
        } else {
            52.0
        };
        let prog_h = if state.update_downloading { 18.0 } else { 0.0 };
        let card_h = 62.0 + notes_h + prog_h;
        let card_r = Rect::new(cx, cur_y, cw, card_h);
        draw_card_frame(dc, card_r, c)?;
        let badge = if state.update_available_verified {
            "Signed & verified (ECDSA P-256)"
        } else {
            "Unsigned / dev feed"
        };
        text.draw_text(
            dc,
            &format!("Update available: {tag}  ·  {badge}"),
            D2D_RECT_F {
                left: cx + 18.0,
                top: cur_y + 12.0,
                right: cx + cw - 18.0,
                bottom: cur_y + 30.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD - 0.5,
                semibold: true,
                centered: false,
            },
        )?;
        let mut by = cur_y + 32.0;
        if !state.update_available_notes.is_empty() {
            text.draw_text(
                dc,
                &state.update_available_notes,
                D2D_RECT_F {
                    left: cx + 18.0,
                    top: by,
                    right: cx + cw - 18.0,
                    bottom: by + 46.0,
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: false,
                    centered: false,
                },
            )?;
            by += notes_h;
        }
        if state.update_downloading {
            let pct = state.update_progress.unwrap_or(0.0).clamp(0.0, 1.0);
            let bar_r = Rect::new(cx + 18.0, by, cw - 36.0, 6.0);
            let track_b = make_brush(dc, Rgba::new(255, 255, 255, 28))?;
            let fill_b = make_brush(dc, tok.accent)?;
            fill_rr(dc, bar_r, 3.0, &track_b);
            fill_rr(
                dc,
                Rect::new(bar_r.x, bar_r.y, (bar_r.w * pct).max(4.0), bar_r.h),
                3.0,
                &fill_b,
            );
            by += prog_h;
        }
        let inst_r = Rect::new(cx + 18.0, by + 2.0, 134.0, 26.0);
        draw_pill_btn(
            dc,
            text,
            inst_r,
            if state.update_downloading {
                "Downloading…"
            } else {
                "Install Update"
            },
            true,
            state.update_downloading,
            hovered_action == Some(&SettingsAction::InstallUpdate),
            c,
        )?;
        hits.push(SettingsHit {
            rect: inst_r,
            action: SettingsAction::InstallUpdate,
        });
        let skip_r = Rect::new(inst_r.right() + 10.0, by + 2.0, 128.0, 26.0);
        draw_pill_btn(
            dc,
            text,
            skip_r,
            "Skip This Version",
            false,
            false,
            hovered_action == Some(&SettingsAction::SkipUpdateVersion),
            c,
        )?;
        hits.push(SettingsHit {
            rect: skip_r,
            action: SettingsAction::SkipUpdateVersion,
        });
        cur_y += card_h + 12.0;
    }

    Ok(cur_y)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_about_page(
    dc: &ID2D1DeviceContext,
    text: &mut TextRenderer,
    cx: f32,
    mut y: f32,
    cw: f32,
    state: &SettingsState,
    hovered_action: Option<&SettingsAction>,
    c: &SettingsColors,
    hits: &mut Vec<SettingsHit>,
) -> Result<f32> {
    let fg = as_brush(&make_brush(dc, c.fg)?)?;
    let muted = as_brush(&make_brush(dc, c.muted)?)?;

    // Hero card.
    draw_card_frame(dc, Rect::new(cx, y, cw, 92.0), c)?;
    draw_brand_badge(dc, Rect::new(cx + 22.0, y + 24.0, 44.0, 44.0), 11.0, c)?;
    text.draw_text(
        dc,
        "WinBar",
        D2D_RECT_F {
            left: cx + 82.0,
            top: y + 18.0,
            right: cx + cw - 20.0,
            bottom: y + 40.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_TITLE + 1.0,
            semibold: true,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        concat!(
            "Version ",
            env!("CARGO_PKG_VERSION"),
            "\nmacOS-inspired menu bar crafted for Windows 11."
        ),
        D2D_RECT_F {
            left: cx + 82.0,
            top: y + 40.0,
            right: cx + cw - 20.0,
            bottom: y + 80.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY + 0.5,
            semibold: false,
            centered: false,
        },
    )?;
    y += 116.0;

    y = draw_section_label(dc, text, cx, y, cw, "DIAGNOSTICS", c)?;
    draw_card_frame(dc, Rect::new(cx, y, cw, 108.0), c)?;
    text.draw_text(
        dc,
        "Runtime memory",
        D2D_RECT_F {
            left: cx + 18.0,
            top: y + 16.0,
            right: cx + 220.0,
            bottom: y + 38.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;
    let mem_txt = format!(
        "{:.0} MB · Rust native · Direct2D",
        state.memory_mb.max(1.0)
    );
    let mem_w = (mem_txt.chars().count() as f32 * 6.5).max(160.0);
    text.draw_text(
        dc,
        &mem_txt,
        D2D_RECT_F {
            left: cx + cw - 18.0 - mem_w,
            top: y + 16.0,
            right: cx + cw - 18.0,
            bottom: y + 38.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: false,
            centered: false,
        },
    )?;
    let mut bx = cx + 18.0;
    for (lbl, bw, act) in [
        (
            "Open Config Folder",
            148.0,
            SettingsAction::OpenConfigFolder,
        ),
        ("View Crash Log", 122.0, SettingsAction::OpenCrashLog),
        ("Restore Defaults", 132.0, SettingsAction::RestoreDefaults),
    ] {
        let br = Rect::new(bx, y + 58.0, bw, 32.0);
        draw_pill_btn(
            dc,
            text,
            br,
            lbl,
            false,
            false,
            hovered_action == Some(&act),
            c,
        )?;
        hits.push(SettingsHit {
            rect: br,
            action: act,
        });
        bx += bw + 10.0;
    }

    Ok(y + 122.0)
}
