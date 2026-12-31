//! **General** page — startup, space reservation, fullscreen, multi-monitor*, Notifications, and live shortcuts.

use super::*;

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
    let gap = 10.0_f32;
    let fg = as_brush(&make_brush(dc, c.fg)?)?;
    let muted = as_brush(&make_brush(dc, c.muted)?)?;

    for (title, sub, on, act) in [
        (
            "Start with Windows",
            "Launch Infinity Bar automatically when you sign in",
            state.launch_at_login,
            SettingsAction::ToggleLaunchAtLogin,
        ),
        (
            "Reserve top screen space",
            "Prevent maximized windows from sliding underneath Infinity Bar",
            state.config.reserve_screen_space,
            SettingsAction::ToggleReserveSpace,
        ),
        (
            "Hide in fullscreen",
            "Videos and games get the whole screen automatically",
            state.config.auto_hide_fullscreen,
            SettingsAction::ToggleAutoHideFullscreen,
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

    // Only show Screen picker when 2+ distinct monitors exist (never duplicate DISPLAY1 on 1-monitor PCs!).
    if state.monitors.len() > 1 {
        if state.monitors.len() <= 3 {
            let opts: Vec<(&str, bool, SettingsAction)> = state
                .monitors
                .iter()
                .map(|(k, lbl)| {
                    let active = state.config.display_target.eq_ignore_ascii_case(k);
                    (
                        lbl.as_str(),
                        active,
                        SettingsAction::SetDisplayMonitor(k.clone()),
                    )
                })
                .collect();
            let rh = draw_segmented_card(
                dc,
                text,
                cx,
                y,
                cw,
                "Screen",
                Some("Choose which monitor displays the menu bar"),
                &opts,
                hovered_action,
                c,
                hits,
            )?;
            y += rh + gap;
        } else {
            let mon_lbl = state
                .monitors
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&state.config.display_target))
                .map(|(_, l)| l.as_str())
                .unwrap_or("Main screen");
            draw_card_frame(dc, Rect::new(cx, y, cw, ROW_H_COMPACT), c)?;
            let (rh, hr) = draw_v2_combo_row(
                dc,
                text,
                cx,
                y,
                cw,
                "Screen",
                mon_lbl,
                COMBO_W,
                hovered_action == Some(&SettingsAction::CycleDisplayMonitor),
                c,
            )?;
            hits.push(SettingsHit {
                rect: hr,
                action: SettingsAction::CycleDisplayMonitor,
            });
            y += rh + gap;
        }
    }

    y += 12.0;
    y = draw_section_label(dc, text, cx, y, cw, "PROFILE GREETING", c)?;
    let pr = Rect::new(cx, y, cw, 62.0);
    draw_card_frame(dc, pr, c)?;
    text.draw_text(
        dc,
        "Greeting name",
        D2D_RECT_F {
            left: cx + 18.0,
            top: y + 10.0,
            right: cx + cw - 260.0,
            bottom: y + 30.0,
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
        "Leave empty to use your Windows account name",
        D2D_RECT_F {
            left: cx + 18.0,
            top: y + 31.0,
            right: cx + cw - 260.0,
            bottom: y + 51.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION + 0.5,
            semibold: false,
            centered: false,
        },
    )?;
    let has_custom = !state.config.user_display_name.is_empty();
    let clear_w = if has_custom { 64.0 } else { 0.0 };
    let input_w = 172.0_f32;
    let input_r = Rect::new(
        cx + cw - 18.0 - input_w - if has_custom { clear_w + 8.0 } else { 0.0 },
        y + 15.0,
        input_w,
        32.0,
    );
    let focused = state.search_focus == SearchFocus::ProfileName;
    let ibg = make_brush(
        dc,
        if focused {
            c.control_hover
        } else {
            c.control_bg
        },
    )?;
    let ibd = make_brush(dc, if focused { c.accent } else { c.control_border })?;
    fill_rr(dc, input_r, 9.0, &ibg);
    stroke_rr(dc, input_r, 9.0, &ibd, if focused { 1.3 } else { 0.9 });
    let env_name = std::env::var("USERNAME").unwrap_or_else(|_| "User".to_owned());
    let shown = if has_custom {
        state.config.user_display_name.as_str()
    } else {
        env_name.as_str()
    };
    text.draw_text(
        dc,
        shown,
        D2D_RECT_F {
            left: input_r.x + 11.0,
            top: input_r.y,
            right: input_r.right() - 10.0,
            bottom: input_r.bottom(),
        },
        if has_custom || focused { &fg } else { &muted },
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: has_custom,
            centered: false,
        },
    )?;
    hits.push(SettingsHit {
        rect: input_r,
        action: SettingsAction::FocusProfileName,
    });
    if has_custom {
        let clr_r = Rect::new(cx + cw - 18.0 - clear_w, y + 15.0, clear_w, 32.0);
        let act = SettingsAction::ClearProfileName;
        draw_pill_btn(
            dc,
            text,
            clr_r,
            "Reset",
            false,
            false,
            hovered_action == Some(&act),
            c,
        )?;
        hits.push(SettingsHit {
            rect: clr_r,
            action: act,
        });
    }
    y += pr.h + gap;

    y += 12.0;
    y = draw_section_label(dc, text, cx, y, cw, "KEYBOARD SHORTCUTS", c)?;
    let spot_hk = match state.config.spotlight_hotkey {
        SpotlightHotkey::AltSpace => "Alt + Space",
        SpotlightHotkey::CtrlSpace => "Ctrl + Space",
    };
    for (label, keys) in [
        ("Spotlight Search (change in Clipboard & Search)", spot_hk),
        ("Close Active Popup", "Esc"),
    ] {
        let r = Rect::new(cx, y, cw, 48.0);
        draw_card_frame(dc, r, c)?;
        text.draw_text(
            dc,
            label,
            D2D_RECT_F {
                left: cx + 18.0,
                top: y,
                right: cx + cw - 190.0,
                bottom: y + r.h,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD,
                semibold: true,
                centered: false,
            },
        )?;
        let kw = (keys.len() as f32 * 7.6 + 24.0).max(60.0);
        let kr = Rect::new(cx + cw - 18.0 - kw, y + 11.0, kw, 26.0);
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
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: true,
                centered: true,
            },
        )?;
        y += r.h + 8.0;
    }

    Ok(y + 10.0)
}
