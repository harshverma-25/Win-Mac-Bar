//! **Calendar & Status** page — clock format preview, battery %, and weather unit.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_calendar_page(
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
    let gap = 10.0_f32;

    // Live clock preview card.
    let prev = Rect::new(cx, y, cw, 56.0);
    draw_card_frame(dc, prev, c)?;
    text.draw_text(
        dc,
        "Menu bar clock preview",
        D2D_RECT_F {
            left: cx + 18.0,
            top: y,
            right: cx + cw - 246.0,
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
    let sample = format_live_style_clock(state);
    let sample_w = (sample.chars().count() as f32 * 7.8 + 28.0).clamp(160.0, 268.0);
    let pr = Rect::new(cx + cw - 18.0 - sample_w, y + 12.0, sample_w, 32.0);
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
    y += prev.h + gap;

    for (title, sub, on, act) in [
        (
            "24-hour time",
            "Display time as 14:30 instead of 2:30 PM",
            state.config.clock_24h,
            SettingsAction::ToggleClock24h,
        ),
        (
            "Show day of the week",
            "Include weekday abbreviation before the date (e.g. Mon)",
            state.config.clock_show_weekday,
            SettingsAction::ToggleClockWeekday,
        ),
        (
            "Show date",
            "Include month and day (e.g. 28 Dec)",
            state.config.clock_show_date,
            SettingsAction::ToggleClockDate,
        ),
        (
            "Show seconds",
            "Update the menu bar clock every second",
            state.config.clock_show_seconds,
            SettingsAction::ToggleClockSeconds,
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

    y += 10.0;
    y = draw_section_label(dc, text, cx, y, cw, "STATUS INDICATORS", c)?;
    let (rh, rr) = draw_toggle_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Show battery percentage",
        Some("Display remaining charge percentage next to the battery icon"),
        state.config.show_battery_percent,
        hovered_action == Some(&SettingsAction::ToggleBatteryPercent),
        c,
        tok,
    )?;
    hits.push(SettingsHit {
        rect: rr,
        action: SettingsAction::ToggleBatteryPercent,
    });
    y += rh + gap;

    let rh = draw_segmented_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Weather unit",
        Some("Temperature scale for the weather pill and popup"),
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

    Ok(y + rh + 14.0)
}
