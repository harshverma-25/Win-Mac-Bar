use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_appearance_page(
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

    y = draw_section_label(dc, text, cx, y, cw, "THEME", c)?;
    draw_card_frame(dc, Rect::new(cx, y, cw, ROW_H_COMPACT * 2.0), c)?;
    let h1 = draw_segmented_pill_row(
        dc,
        text,
        cx,
        y,
        cw,
        "Color mode",
        &[
            (
                "Auto",
                state.config.theme_mode == ConfigThemeMode::Auto,
                SettingsAction::SetThemeMode(ConfigThemeMode::Auto),
            ),
            (
                "Dark",
                state.config.theme_mode == ConfigThemeMode::Dark,
                SettingsAction::SetThemeMode(ConfigThemeMode::Dark),
            ),
            (
                "Light",
                state.config.theme_mode == ConfigThemeMode::Light,
                SettingsAction::SetThemeMode(ConfigThemeMode::Light),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    let ay = y + h1;
    draw_divider(dc, cx, ay, cw, c)?;
    text.draw_text(
        dc,
        "Accent color",
        D2D_RECT_F {
            left: cx + 18.0,
            top: ay,
            right: cx + cw - 290.0,
            bottom: ay + ROW_H_COMPACT,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;
    // Right-align last swatch's outer ring flush with combo/toggle right edge (`cx + cw - 16.0`).
    let sys_acc = read_system_accent(c.is_dark);
    let step = 30.0;
    let last_cx = cx + cw - 16.0 - 11.5;
    let sx0 = last_cx - (ACCENT_SWATCHES.len() - 1) as f32 * step;
    for (i, (key, hex_c, _lbl)) in ACCENT_SWATCHES.iter().enumerate() {
        let color = if *key == "system" {
            sys_acc
        } else {
            parse_hex_rgb(hex_c).unwrap_or(sys_acc)
        };
        let scx = sx0 + i as f32 * step;
        let scy = ay + ROW_H_COMPACT * 0.5;
        let selected = state.config.accent_color.eq_ignore_ascii_case(key);
        let fill_b = make_brush(dc, color)?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: scx, Y: scy },
                    radiusX: 8.5,
                    radiusY: 8.5,
                },
                &fill_b,
            );
            if selected {
                let ring_b = make_brush(dc, c.fg)?;
                dc.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: scx, Y: scy },
                        radiusX: 11.5,
                        radiusY: 11.5,
                    },
                    &ring_b,
                    1.6,
                    None,
                );
            }
        }
        hits.push(SettingsHit {
            rect: Rect::new(scx - 13.0, scy - 13.0, 26.0, 26.0),
            action: SettingsAction::SetAccentColor(key),
        });
    }
    y += ROW_H_COMPACT * 2.0 + 22.0;

    y = draw_section_label(dc, text, cx, y, cw, "BAR LAYOUT", c)?;
    draw_card_frame(dc, Rect::new(cx, y, cw, ROW_H_COMPACT * 3.0), c)?;
    let bh = state.config.bar_height.clamp(24, 40);
    let (_, hr_bh) = draw_v2_slider_row(
        dc,
        text,
        cx,
        y,
        cw,
        "Size",
        "24px",
        &format!("{bh}px"),
        (bh - 24) as f32 / 16.0,
        c,
    )?;
    hits.push(SettingsHit {
        rect: hr_bh,
        action: SettingsAction::Slider(SliderId::BarHeight),
    });
    draw_divider(dc, cx, y + ROW_H_COMPACT, cw, c)?;
    let _ = draw_segmented_pill_row(
        dc,
        text,
        cx,
        y + ROW_H_COMPACT,
        cw,
        "Bar style",
        &[
            (
                "Docked",
                state.config.bar_style == BarStyle::Docked,
                SettingsAction::SetBarStyle(BarStyle::Docked),
            ),
            (
                "Floating",
                state.config.bar_style == BarStyle::Floating,
                SettingsAction::SetBarStyle(BarStyle::Floating),
            ),
            (
                "Islands",
                state.config.bar_style == BarStyle::Islands,
                SettingsAction::SetBarStyle(BarStyle::Islands),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    draw_divider(dc, cx, y + ROW_H_COMPACT * 2.0, cw, c)?;
    let mon_lbl = state
        .monitors
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(&state.config.display_target))
        .map(|(_, l)| l.as_str())
        .unwrap_or("Primary Monitor");
    let (_, hr_mon) = draw_v2_combo_row(
        dc,
        text,
        cx,
        y + ROW_H_COMPACT * 2.0,
        cw,
        "Display monitor",
        mon_lbl,
        COMBO_W,
        hovered_action == Some(&SettingsAction::CycleDisplayMonitor),
        c,
    )?;
    hits.push(SettingsHit {
        rect: hr_mon,
        action: SettingsAction::CycleDisplayMonitor,
    });
    y += ROW_H_COMPACT * 3.0 + 22.0;

    y = draw_section_label(dc, text, cx, y, cw, "TRANSLUCENCY & MOTION", c)?;
    draw_card_frame(dc, Rect::new(cx, y, cw, ROW_H_SUB * 2.0), c)?;
    let (h_blur, hr_blur) = draw_v2_toggle_row(
        dc,
        text,
        cx,
        y,
        cw,
        "Popup backdrop blur",
        Some("Apply native Windows 11 Acrylic blur behind Control Center and popups."),
        state.config.popup_blur,
        c,
        tok,
    )?;
    hits.push(SettingsHit {
        rect: hr_blur,
        action: SettingsAction::TogglePopupBlur,
    });
    draw_divider(dc, cx, y + h_blur, cw, c)?;
    let (_, hr_mot) = draw_v2_toggle_row(
        dc,
        text,
        cx,
        y + h_blur,
        cw,
        "Reduce motion",
        Some("Skip slide and fade window animations across WinBar."),
        state.config.motion_mode == MotionPref::Reduced,
        c,
        tok,
    )?;
    hits.push(SettingsHit {
        rect: hr_mot,
        action: SettingsAction::ToggleReduceMotion,
    });
    y += ROW_H_SUB * 2.0 + 16.0;

    let adv_btn = Rect::new(cx, y, 236.0, 32.0);
    draw_pill_btn(
        dc,
        text,
        adv_btn,
        if state.show_advanced_appearance {
            "Hide advanced appearance settings"
        } else {
            "Show advanced appearance settings"
        },
        state.show_advanced_appearance,
        false,
        hovered_action == Some(&SettingsAction::ToggleAdvancedAppearance),
        c,
    )?;
    hits.push(SettingsHit {
        rect: adv_btn,
        action: SettingsAction::ToggleAdvancedAppearance,
    });
    y += 44.0;

    if state.show_advanced_appearance {
        let adv_h = ROW_H_COMPACT * 4.0 + ROW_H_SUB * 2.0 + ROW_H_COMPACT + 36.0;
        draw_card_frame(dc, Rect::new(cx, y, cw, adv_h), c)?;
        let sp = state.config.item_spacing.clamp(0, 12);
        let (_, r_sp) = draw_v2_slider_row(
            dc,
            text,
            cx,
            y,
            cw,
            "Item spacing",
            "0px",
            &format!("{sp}px"),
            sp as f32 / 12.0,
            c,
        )?;
        hits.push(SettingsHit {
            rect: r_sp,
            action: SettingsAction::Slider(SliderId::ItemSpacing),
        });
        let mut ay = y + ROW_H_COMPACT;
        draw_divider(dc, cx, ay, cw, c)?;
        let op = (state.config.bar_opacity * 100.0)
            .round()
            .clamp(15.0, 100.0) as i32;
        let (_, r_op) = draw_v2_slider_row(
            dc,
            text,
            cx,
            ay,
            cw,
            "Opacity",
            "15%",
            &format!("{op}%"),
            (op - 15) as f32 / 85.0,
            c,
        )?;
        hits.push(SettingsHit {
            rect: r_op,
            action: SettingsAction::Slider(SliderId::BarOpacity),
        });
        ay += ROW_H_COMPACT;
        draw_divider(dc, cx, ay, cw, c)?;
        let bl = state.config.blur_strength.clamp(0, 100);
        let (_, r_bl) = draw_v2_slider_row(
            dc,
            text,
            cx,
            ay,
            cw,
            "Blur strength",
            "0%",
            &format!("{bl}%"),
            bl as f32 / 100.0,
            c,
        )?;
        hits.push(SettingsHit {
            rect: r_bl,
            action: SettingsAction::Slider(SliderId::BlurStrength),
        });
        ay += ROW_H_COMPACT;
        draw_divider(dc, cx, ay, cw, c)?;
        let cr = state.config.corner_radius.clamp(0, 20);
        let (_, r_cr) = draw_v2_slider_row(
            dc,
            text,
            cx,
            ay,
            cw,
            "Corner radius",
            "0px",
            &format!("{cr}px"),
            cr as f32 / 20.0,
            c,
        )?;
        hits.push(SettingsHit {
            rect: r_cr,
            action: SettingsAction::Slider(SliderId::CornerRadius),
        });
        ay += ROW_H_COMPACT;
        draw_divider(dc, cx, ay, cw, c)?;
        let (h_ac, r_ac) = draw_v2_toggle_row(
            dc,
            text,
            cx,
            ay,
            cw,
            "Adaptive text contrast",
            Some("Automatically balance icon and label contrast against wallpaper."),
            state.config.adaptive_contrast,
            c,
            tok,
        )?;
        hits.push(SettingsHit {
            rect: r_ac,
            action: SettingsAction::ToggleAdaptiveContrast,
        });
        ay += h_ac;
        draw_divider(dc, cx, ay, cw, c)?;
        let (h_rm, r_rm) = draw_v2_toggle_row(
            dc,
            text,
            cx,
            ay,
            cw,
            "Reactive media tint",
            Some("Subtly tint the bar surface from active album artwork."),
            state.config.reactive_media_tint,
            c,
            tok,
        )?;
        hits.push(SettingsHit {
            rect: r_rm,
            action: SettingsAction::ToggleReactiveMediaTint,
        });
        ay += h_rm;
        draw_divider(dc, cx, ay, cw, c)?;
        // Wrap 7 Theme Preset pills cleanly across 2 rows (4 + 3) so labels never clip.
        let cols = 4usize;
        let gap = 6.0;
        let bw = (cw - 36.0 - (cols - 1) as f32 * gap) / cols as f32;
        for (i, p) in ThemePresetId::ALL.iter().enumerate() {
            let row = i / cols;
            let col = i % cols;
            let br = Rect::new(
                cx + 18.0 + col as f32 * (bw + gap),
                ay + 10.0 + row as f32 * 34.0,
                bw,
                28.0,
            );
            let act = SettingsAction::SetThemePreset(p.id());
            draw_pill_btn(
                dc,
                text,
                br,
                p.label(),
                state.config.preset == p.id(),
                false,
                hovered_action == Some(&act),
                c,
            )?;
            hits.push(SettingsHit {
                rect: br,
                action: act,
            });
        }
        y += adv_h + 12.0;
    }

    Ok(y)
}
