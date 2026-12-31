//! **Appearance** page — standalone PixelPerch cards for theme, accent, geometry, glass & motion.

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
    let gap = 10.0_f32;

    // Glass section (matches v4 Glass card: Background Live/Wallpaper/Solid + thick Tint capsule slider).
    y = draw_section_label(dc, text, cx, y, cw, "GLASS", c)?;
    let rh = draw_segmented_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Background",
        Some("Live blurs what is behind; wallpaper costs less"),
        &[
            (
                "Live",
                state.config.glass_background == GlassBackground::Live,
                SettingsAction::SetGlassBackground(GlassBackground::Live),
            ),
            (
                "Wallpaper",
                state.config.glass_background == GlassBackground::Wallpaper,
                SettingsAction::SetGlassBackground(GlassBackground::Wallpaper),
            ),
            (
                "Solid",
                state.config.glass_background == GlassBackground::Solid,
                SettingsAction::SetGlassBackground(GlassBackground::Solid),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    y += rh + gap;

    // Thick rounded Tint capsule slider card.
    {
        let card_r = Rect::new(cx, y, cw, 64.0);
        draw_card_frame(dc, card_r, c)?;
        let muted_b = as_brush(&make_brush(dc, c.muted)?)?;
        text.draw_text(
            dc,
            "Tint",
            D2D_RECT_F {
                left: cx + 18.0,
                top: y + 12.0,
                right: cx + cw - 260.0,
                bottom: y + 34.0,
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
            "How strongly the glass is coloured",
            D2D_RECT_F {
                left: cx + 18.0,
                top: y + 33.0,
                right: cx + cw - 260.0,
                bottom: y + 53.0,
            },
            &muted_b,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.5,
                semibold: false,
                centered: false,
            },
        )?;

        let track_w = 224.0_f32;
        let track_h = 28.0_f32;
        let track_r = Rect::new(
            cx + cw - 18.0 - track_w,
            y + (card_r.h - track_h) * 0.5,
            track_w,
            track_h,
        );
        let ratio = (state.config.glass_tint.clamp(0, 100) as f32) / 100.0;
        let tr_bg = make_brush(
            dc,
            if c.is_dark {
                Rgba::new(255, 255, 255, 36)
            } else {
                Rgba::new(15, 23, 42, 26)
            },
        )?;
        fill_rr(dc, track_r, track_h * 0.5, &tr_bg);
        let fill_w = (track_r.w * ratio).max(track_h * 0.9);
        let fill_r = Rect::new(track_r.x, track_r.y, fill_w.min(track_r.w), track_h);
        let acc_b = make_brush(dc, tok.accent)?;
        fill_rr(dc, fill_r, track_h * 0.5, &acc_b);
        hits.push(SettingsHit {
            rect: track_r,
            action: SettingsAction::Slider(SliderId::GlassTint),
        });
        y += card_r.h + gap;
    }

    // Color mode card (underline segmented pill).
    let rh = draw_segmented_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Color mode",
        Some("Follow Windows or lock Infinity Bar to Dark or Light"),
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
    y += rh + gap;

    // Accent color swatches card.
    let acc_r = Rect::new(cx, y, cw, 54.0);
    draw_card_frame(dc, acc_r, c)?;
    text.draw_text(
        dc,
        "Accent color",
        D2D_RECT_F {
            left: cx + 18.0,
            top: y,
            right: cx + cw - 290.0,
            bottom: y + acc_r.h,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD,
            semibold: true,
            centered: false,
        },
    )?;
    let sys_acc = read_system_accent(c.is_dark);
    let step = 30.0;
    let last_cx = cx + cw - 18.0 - 11.5;
    let sx0 = last_cx - (ACCENT_SWATCHES.len() - 1) as f32 * step;
    for (i, (key, hex_c, _lbl)) in ACCENT_SWATCHES.iter().enumerate() {
        let color = if *key == "system" {
            sys_acc
        } else {
            parse_hex_rgb(hex_c).unwrap_or(sys_acc)
        };
        let scx = sx0 + i as f32 * step;
        let scy = y + acc_r.h * 0.5;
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
    y += acc_r.h + gap;

    // Bar style card.
    let rh = draw_segmented_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Bar style",
        Some("Switch between full-width docked, floating pill, or split islands"),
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
    y += rh + gap;

    // Motion 3-way underline pill card.
    let rh = draw_segmented_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Motion",
        Some("Tune spring and slide animation speed across Infinity Bar"),
        &[
            (
                "Expressive",
                state.config.motion_mode == MotionPref::Expressive,
                SettingsAction::SetMotionPref(MotionPref::Expressive),
            ),
            (
                "Crisp",
                state.config.motion_mode == MotionPref::Crisp,
                SettingsAction::SetMotionPref(MotionPref::Crisp),
            ),
            (
                "Reduced",
                state.config.motion_mode == MotionPref::Reduced,
                SettingsAction::SetMotionPref(MotionPref::Reduced),
            ),
        ],
        hovered_action,
        c,
        hits,
    )?;
    y += rh + gap;

    // Standalone toggles.
    let blur_sub = if state.config.blur_strength <= 0 {
        "Raise Blur strength above 0% to enable Acrylic blur"
    } else {
        "Native Windows 11 Acrylic blur behind Control Center and popups"
    };
    for (title, sub, on, act) in [
        (
            "Popup backdrop blur",
            blur_sub,
            state.config.popup_blur,
            SettingsAction::TogglePopupBlur,
        ),
        (
            "Reactive media tint",
            "Subtly tint the bar surface from active album artwork",
            state.config.reactive_media_tint,
            SettingsAction::ToggleReactiveMediaTint,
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
    let adv_lbl = if state.show_advanced_appearance {
        "▾  Dimensions & Glass (Advanced)"
    } else {
        "▸  Dimensions & Glass (Advanced)"
    };
    let adv_r = Rect::new(cx, y, cw, 34.0);
    let adv_act = SettingsAction::ToggleAdvancedAppearance;
    draw_pill_btn(
        dc,
        text,
        adv_r,
        adv_lbl,
        state.show_advanced_appearance,
        false,
        hovered_action == Some(&adv_act),
        c,
    )?;
    hits.push(SettingsHit {
        rect: adv_r,
        action: adv_act,
    });
    y += 44.0;

    if state.show_advanced_appearance {
        let bh = state.config.bar_height.clamp(24, 40);
        let sp = state.config.item_spacing.clamp(0, 12);
        let op = (state.config.bar_opacity * 100.0)
            .round()
            .clamp(15.0, 100.0) as i32;
        let bl = state.config.blur_strength.clamp(0, 100);
        let cr = state.config.corner_radius.clamp(0, 16);

        for (title, min_l, val_l, ratio, id) in [
            (
                "Bar height",
                "24px",
                format!("{bh}px"),
                (bh - 24) as f32 / 16.0,
                SliderId::BarHeight,
            ),
            (
                "Item spacing",
                "0px",
                format!("{sp}px"),
                sp as f32 / 12.0,
                SliderId::ItemSpacing,
            ),
            (
                "Surface opacity",
                "15%",
                format!("{op}%"),
                (op - 15) as f32 / 85.0,
                SliderId::BarOpacity,
            ),
            (
                "Blur strength",
                "0%",
                format!("{bl}%"),
                bl as f32 / 100.0,
                SliderId::BlurStrength,
            ),
        ] {
            let (rh, hr) = draw_slider_card(dc, text, cx, y, cw, title, min_l, &val_l, ratio, c)?;
            hits.push(SettingsHit {
                rect: hr,
                action: SettingsAction::Slider(id),
            });
            y += rh + 8.0;
        }

        // Corner radius only applies to Floating & Islands bars — explain honestly when Docked!
        if state.config.bar_style == BarStyle::Docked {
            let r = Rect::new(cx, y, cw, 54.0);
            draw_card_frame(dc, r, c)?;
            let dim = as_brush(&make_brush(dc, c.dim)?)?;
            let muted = as_brush(&make_brush(dc, c.muted)?)?;
            text.draw_text(
                dc,
                "Corner radius",
                D2D_RECT_F {
                    left: cx + 18.0,
                    top: y + 8.0,
                    right: cx + cw - 180.0,
                    bottom: y + 28.0,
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
                "Applies to Floating & Islands bar styles",
                D2D_RECT_F {
                    left: cx + 18.0,
                    top: y + 28.0,
                    right: cx + cw - 180.0,
                    bottom: y + 48.0,
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: false,
                    centered: false,
                },
            )?;
            text.draw_text(
                dc,
                &format!("{cr}px"),
                D2D_RECT_F {
                    left: cx + cw - 72.0,
                    top: y,
                    right: cx + cw - 18.0,
                    bottom: y + r.h,
                },
                &dim,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: true,
                    centered: true,
                },
            )?;
            y += r.h + 8.0;
        } else {
            let (rh, hr) = draw_slider_card(
                dc,
                text,
                cx,
                y,
                cw,
                "Corner radius",
                "0px",
                &format!("{cr}px"),
                cr as f32 / 16.0,
                c,
            )?;
            hits.push(SettingsHit {
                rect: hr,
                action: SettingsAction::Slider(SliderId::CornerRadius),
            });
            y += rh + 8.0;
        }
    }

    y += 12.0;
    y = draw_section_label(dc, text, cx, y, cw, "COLOR & GLASS PRESETS", c)?;
    let p_card = Rect::new(cx, y, cw, 92.0);
    draw_card_frame(dc, p_card, c)?;
    let cols = 4usize;
    let pgap = 8.0;
    let bw = (cw - 36.0 - (cols - 1) as f32 * pgap) / cols as f32;
    for (i, p) in ThemePresetId::ALL.iter().enumerate() {
        let row = i / cols;
        let col = i % cols;
        let br = Rect::new(
            cx + 18.0 + col as f32 * (bw + pgap),
            y + 12.0 + row as f32 * 36.0,
            bw,
            30.0,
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

    Ok(p_card.bottom() + 14.0)
}
