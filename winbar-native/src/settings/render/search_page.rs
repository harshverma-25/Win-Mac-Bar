//! **Clipboard & Search** page — DPAPI clipboard capture and Spotlight search behavior.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_search_page(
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

    y = draw_section_label(dc, text, cx, y, cw, "CLIPBOARD CAPTURE", c)?;
    let cap_sub = if state.config.clipboard_capture {
        "Saves pinned & last 30 items encrypted with Windows DPAPI"
    } else {
        "Paused; existing encrypted history stays saved until you clear it"
    };
    let (rh, rr) = draw_toggle_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Clipboard history capture",
        Some(cap_sub),
        state.config.clipboard_capture,
        hovered_action == Some(&SettingsAction::ToggleClipboardCapture),
        c,
        tok,
    )?;
    hits.push(SettingsHit {
        rect: rr,
        action: SettingsAction::ToggleClipboardCapture,
    });
    y += rh + 20.0;

    y = draw_section_label(dc, text, cx, y, cw, "SPOTLIGHT SHORTCUT", c)?;
    let hk_sub = if state.hotkey_conflict {
        "Shortcut unavailable — try switching to the other combination"
    } else {
        "Open centered Spotlight search from anywhere"
    };
    let rh = draw_segmented_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Global shortcut",
        Some(hk_sub),
        &[
            (
                "Alt + Space",
                state.config.spotlight_hotkey == SpotlightHotkey::AltSpace,
                SettingsAction::SetSpotlightHotkey(SpotlightHotkey::AltSpace),
            ),
            (
                "Ctrl + Space",
                state.config.spotlight_hotkey == SpotlightHotkey::CtrlSpace,
                SettingsAction::SetSpotlightHotkey(SpotlightHotkey::CtrlSpace),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    y += rh + 16.0;

    y = draw_section_label(dc, text, cx, y, cw, "SEARCH SOURCES", c)?;
    for (title, sub, on, act) in [
        (
            "File search",
            "Search files inside your user folders from Spotlight",
            state.config.spotlight_files,
            SettingsAction::ToggleSpotlightFiles,
        ),
        (
            "Math, unit & currency conversions",
            "Calculate math, units, and currencies inline as you type",
            state.config.spotlight_conversions,
            SettingsAction::ToggleSpotlightConversions,
        ),
        (
            "Search clipboard history",
            "Include recent clipboard snippets inside Spotlight results",
            state.config.spotlight_clipboard,
            SettingsAction::ToggleSpotlightClipboard,
        ),
        (
            "Show recent launches",
            "Display recently opened apps and commands when query is empty",
            state.config.spotlight_recents,
            SettingsAction::ToggleSpotlightRecents,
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

    Ok(y + 10.0)
}
