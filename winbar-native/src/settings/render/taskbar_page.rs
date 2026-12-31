//! **Taskbar** page — reliable Windows-native registry customization for the original taskbar.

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
    let gap = 10.0_f32;
    let cfg = &state.config;

    // 1. Cleanup & Layout (100% native Windows 11 registry options)
    y = draw_section_label(dc, text, cx, y, cw, "CLEANUP & LAYOUT", c)?;
    let rh = draw_segmented_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Search bar",
        Some("Choose how Windows Search appears on the taskbar"),
        &[
            (
                "Hide",
                cfg.taskbar_search_mode == 0,
                SettingsAction::SetTaskbarSearchMode(0),
            ),
            (
                "Icon",
                cfg.taskbar_search_mode == 1,
                SettingsAction::SetTaskbarSearchMode(1),
            ),
            (
                "Box",
                cfg.taskbar_search_mode == 2,
                SettingsAction::SetTaskbarSearchMode(2),
            ),
            (
                "Label",
                cfg.taskbar_search_mode == 3,
                SettingsAction::SetTaskbarSearchMode(3),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    y += rh + gap;

    for (title, sub, on, act) in [
        (
            "Hide Task View button",
            "Removes the multiple-desktops button from the taskbar",
            cfg.taskbar_hide_task_view,
            SettingsAction::ToggleTaskbarHideTaskView,
        ),
        (
            "Hide Widgets button",
            "Removes the Windows news/weather Widgets icon",
            cfg.taskbar_hide_widgets,
            SettingsAction::ToggleTaskbarHideWidgets,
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

    let rh = draw_segmented_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Alignment",
        Some("Position taskbar icons centered or flush left"),
        &[
            (
                "Center",
                cfg.taskbar_alignment == 1,
                SettingsAction::SetTaskbarAlignment(1),
            ),
            (
                "Left",
                cfg.taskbar_alignment == 0,
                SettingsAction::SetTaskbarAlignment(0),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    y += rh + gap;

    let rh = draw_segmented_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Label combining",
        Some("Combine taskbar buttons and hide window labels"),
        &[
            (
                "Always",
                cfg.taskbar_combine == 0,
                SettingsAction::SetTaskbarCombine(0),
            ),
            (
                "Full",
                cfg.taskbar_combine == 1,
                SettingsAction::SetTaskbarCombine(1),
            ),
            (
                "Never",
                cfg.taskbar_combine == 2,
                SettingsAction::SetTaskbarCombine(2),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    y += rh + gap;

    let rh = draw_segmented_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Taskbar size",
        Some("Compact reduces the height and button size on supported Windows builds"),
        &[
            (
                "Compact",
                cfg.taskbar_size == 0,
                SettingsAction::SetTaskbarSize(0),
            ),
            (
                "Normal",
                cfg.taskbar_size == 1,
                SettingsAction::SetTaskbarSize(1),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    y += rh + gap;

    let auto_hov = hovered_action == Some(&SettingsAction::ToggleTaskbarAutoHide);
    let (rh, rr) = draw_toggle_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Auto-hide taskbar",
        Some("Automatically hides the Windows taskbar until you hover the bottom edge"),
        cfg.taskbar_auto_hide,
        auto_hov,
        c,
        tok,
    )?;
    hits.push(SettingsHit {
        rect: rr,
        action: SettingsAction::ToggleTaskbarAutoHide,
    });
    y += rh + gap;

    y = draw_section_label(dc, text, cx, y, cw, "COMPACT TASKBAR", c)?;
    {
        for (title, sub, on, act) in [
            (
                "Hide system tray",
                "Hide Wi-Fi, sound, battery, tray icons, and clock",
                cfg.taskbar_hide_tray,
                SettingsAction::ToggleTaskbarHideTray,
            ),
            (
                "Hide date and time",
                "Hide the clock independently",
                cfg.taskbar_hide_clock,
                SettingsAction::ToggleTaskbarHideClock,
            ),
            (
                "Rounded taskbar",
                "Enable the rounded taskbar region",
                cfg.taskbar_pill_mode,
                SettingsAction::ToggleTaskbarPillMode,
            ),
            (
                "Trim to visible buttons",
                "Fit the rounded taskbar around visible controls",
                cfg.taskbar_autofit_pill,
                SettingsAction::ToggleTaskbarAutofitPill,
            ),
        ] {
            let (rh, rr) = draw_toggle_card(
                dc,
                text,
                cx,
                y,
                cw,
                title,
                Some(sub),
                on,
                hovered_action == Some(&act),
                c,
                tok,
            )?;
            hits.push(SettingsHit {
                rect: rr,
                action: act,
            });
            y += rh + gap;
        }
        if cfg.taskbar_pill_mode {
            for (title, value, max, id) in [
                (
                    "Corner radius",
                    cfg.taskbar_pill_radius,
                    24,
                    SliderId::TaskbarPillRadius,
                ),
                (
                    "Side padding",
                    cfg.taskbar_pill_padding,
                    48,
                    SliderId::TaskbarPillPadding,
                ),
            ] {
                let (rh, rr) = draw_slider_card(
                    dc,
                    text,
                    cx,
                    y,
                    cw,
                    title,
                    "0 px",
                    &format!("{value} px"),
                    value.clamp(0, max) as f32 / max as f32,
                    c,
                )?;
                hits.push(SettingsHit {
                    rect: rr,
                    action: SettingsAction::Slider(id),
                });
                y += rh + gap;
            }
        }
    }

    // 3. Safety & Rollback
    y += 8.0;
    y = draw_section_label(dc, text, cx, y, cw, "SAFETY & ROLLBACK", c)?;
    let hov = hovered_action == Some(&SettingsAction::ToggleTaskbarRestoreOnExit);
    let (rh, rr) = draw_toggle_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Restore taskbar on exit",
        Some("Automatically reverts taskbar registry changes when quitting Infinity Bar"),
        cfg.taskbar_restore_on_exit,
        hov,
        c,
        tok,
    )?;
    hits.push(SettingsHit {
        rect: rr,
        action: SettingsAction::ToggleTaskbarRestoreOnExit,
    });
    y += rh + gap;

    let reset_r = Rect::new(cx, y, cw, 38.0);
    let reset_act = SettingsAction::ResetTaskbarNow;
    draw_pill_btn(
        dc,
        text,
        reset_r,
        "Reset Taskbar Now (Restore Windows Defaults)",
        false,
        true,
        hovered_action == Some(&reset_act),
        c,
    )?;
    hits.push(SettingsHit {
        rect: reset_r,
        action: reset_act,
    });
    Ok(reset_r.bottom() + 14.0)
}
