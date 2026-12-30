use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_main_page(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    state: &ControlCenterState,
    hovered: Option<CcAction>,
    tok: &SemanticTokens,
) -> Result<Vec<CcHit>> {
    let mut hits = Vec::new();
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let white = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
    let pad = 12.0;
    let gap = 10.0;

    // Top row: Left Connectivity Card (168×150) + Right 2×2 Utility Cluster (74×70 × 4).
    let top_h = 150.0;
    let right_cluster_w = 74.0 * 2.0 + gap;
    let left_w = (lw - pad * 2.0 - gap - right_cluster_w).max(150.0);
    let right_x = pad + left_w + gap;

    let conn_card = Rect::new(pad, pad, left_w, top_h);
    draw_bento_card(dc, conn_card, 14.0, false, false, tok)?;

    let wifi_connected = state.wifi.ok_ref().map(|w| w.connected).unwrap_or(false);
    let wifi_on = wifi_connected || matches!(state.wifi_radio.ok_ref(), Some(RadioStateKind::On));
    let wifi_sub = if state.wifi_busy {
        "Updating…".to_owned()
    } else if let Some(w) = state.wifi.ok_ref() {
        if w.connected && !w.ssid.is_empty() {
            truncate_chars(&w.ssid, 12)
        } else if w.connected {
            "Connected".to_owned()
        } else if matches!(state.wifi_radio.ok_ref(), Some(RadioStateKind::Off)) {
            "Off".to_owned()
        } else {
            "Disconnected".to_owned()
        }
    } else {
        state.wifi.status_label().to_owned()
    };

    let wifi_row = Rect::new(
        conn_card.x + 6.0,
        conn_card.y + 4.0,
        conn_card.w - 12.0,
        68.0,
    );
    let (w_toggle, w_arrow) = draw_split_conn_row(
        dc,
        factory,
        text,
        wifi_row,
        if wifi_connected {
            let sig = state.wifi.ok_ref().map(|w| w.signal).unwrap_or(100);
            if sig >= 65 {
                "wifi_3"
            } else if sig >= 35 {
                "wifi_2"
            } else {
                "wifi_1"
            }
        } else {
            "wifi_off"
        },
        "Wi-Fi",
        &wifi_sub,
        wifi_on,
        hovered == Some(CcAction::ToggleWifi),
        hovered == Some(CcAction::OpenWifiPage),
        tok,
    )?;
    hits.push(CcHit {
        rect: w_toggle,
        action: CcAction::ToggleWifi,
    });
    hits.push(CcHit {
        rect: w_arrow,
        action: CcAction::OpenWifiPage,
    });

    // Inset 1px hairline divider between Wi-Fi and Bluetooth.
    let div_b = make_brush(dc, tok.divider)?;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: conn_card.x + 14.0,
                Y: conn_card.y + 75.0,
            },
            Vector2 {
                X: conn_card.right() - 14.0,
                Y: conn_card.y + 75.0,
            },
            &div_b,
            1.0,
            None,
        );
    }

    let bt_on = matches!(state.bt_radio.ok_ref(), Some(RadioStateKind::On));
    let bt_connected_name = state
        .bt_paired
        .iter()
        .find(|d| d.connected)
        .map(|d| truncate_chars(&d.name, 12));
    let bt_sub = if state.bt_busy {
        "Updating…".to_owned()
    } else {
        match state.bt_radio.ok_ref() {
            Some(RadioStateKind::On) => bt_connected_name.unwrap_or_else(|| "On".to_owned()),
            Some(RadioStateKind::Off) => "Off".to_owned(),
            Some(RadioStateKind::Disabled) => "Blocked".to_owned(),
            _ => "Unavailable".to_owned(),
        }
    };
    let bt_row = Rect::new(
        conn_card.x + 6.0,
        conn_card.y + 78.0,
        conn_card.w - 12.0,
        68.0,
    );
    let (b_toggle, b_arrow) = draw_split_conn_row(
        dc,
        factory,
        text,
        bt_row,
        "bluetooth",
        "Bluetooth",
        &bt_sub,
        bt_on,
        hovered == Some(CcAction::ToggleBt),
        hovered == Some(CcAction::OpenBluetoothPage),
        tok,
    )?;
    hits.push(CcHit {
        rect: b_toggle,
        action: CcAction::ToggleBt,
    });
    hits.push(CcHit {
        rect: b_arrow,
        action: CcAction::OpenBluetoothPage,
    });

    // Right 2×2 Utility Cluster (exact V2 74×70 tiles & active accent colors).
    let night_on = state.night_light_on.unwrap_or(false);
    let tiles = [
        (
            0,
            0,
            if state.dnd_on { "dnd" } else { "dnd_outline" },
            "Focus",
            state.dnd_on,
            Rgba::new(0xBF, 0x5A, 0xF2, 255),
            Rgba::new(255, 255, 255, 255),
            CcAction::ToggleDnd,
        ),
        (
            1,
            0,
            "coffee",
            "Awake",
            state.keep_awake_on,
            tok.accent,
            Rgba::new(255, 255, 255, 255),
            CcAction::ToggleAwake,
        ),
        (
            0,
            1,
            "sun",
            "Night",
            night_on,
            Rgba::new(0xF5, 0x9E, 0x0B, 255),
            Rgba::new(0x1A, 0x10, 0x00, 255),
            CcAction::ToggleNightLight,
        ),
        (
            1,
            1,
            "screen_mirror",
            "Project",
            false,
            tok.accent,
            Rgba::new(255, 255, 255, 255),
            CcAction::OpenProject,
        ),
    ];
    for (col, row, icon, lbl, active, act_bg, act_fg, act) in tiles {
        let tr = Rect::new(
            right_x + col as f32 * (74.0 + gap),
            pad + row as f32 * (70.0 + gap),
            74.0,
            70.0,
        );
        let is_hov = hovered == Some(act);
        if active {
            let tint_bg = make_brush(
                dc,
                Rgba::new(
                    act_bg.r,
                    act_bg.g,
                    act_bg.b,
                    if tok.is_dark {
                        if is_hov { 36 } else { 24 }
                    } else if is_hov {
                        34
                    } else {
                        22
                    },
                ),
            )?;
            let tint_bd = make_brush(
                dc,
                Rgba::new(act_bg.r, act_bg.g, act_bg.b, if is_hov { 92 } else { 68 }),
            )?;
            fill_rr(dc, tr, 14.0, &tint_bg);
            stroke_rr(dc, tr, 14.0, &tint_bd, 1.0);
        } else {
            draw_bento_card(dc, tr, 14.0, false, is_hov, tok)?;
        }
        let cx = tr.x + tr.w * 0.5;
        let cy = tr.y + 25.0;
        let badge_col = if active {
            act_bg
        } else if tok.is_dark {
            Rgba::new(255, 255, 255, 26)
        } else {
            Rgba::new(0, 0, 0, 18)
        };
        let badge_b = make_brush(dc, badge_col)?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 { X: cx, Y: cy },
                    radiusX: 17.0,
                    radiusY: 17.0,
                },
                &badge_b,
            );
        }
        let ic_b = as_brush(&make_brush(dc, if active { act_fg } else { tok.fg_muted })?)?;
        draw_catalog_icon(dc, factory, icon, cx - 8.0, cy - 8.0, 16.0, &ic_b);
        text.draw_text(
            dc,
            lbl,
            D2D_RECT_F {
                left: tr.x + 2.0,
                top: tr.y + 45.0,
                right: tr.right() - 2.0,
                bottom: tr.bottom() - 6.0,
            },
            if active || hovered == Some(act) {
                &fg
            } else {
                &muted
            },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: active,
                centered: true,
            },
        )?;
        hits.push(CcHit {
            rect: tr,
            action: act,
        });
    }

    // Middle Card: Display & Sound thick white capsule sliders (136 px tall).
    let sl_card = Rect::new(pad, pad + top_h + gap, lw - pad * 2.0, 136.0);
    draw_bento_card(dc, sl_card, 14.0, false, false, tok)?;

    let br_pct = state.brightness.ok_ref().copied();
    let br_ratio = match state.slider_drag_ratio {
        Some((CcAction::DragBrightness, r)) => r,
        _ => br_pct
            .map(|v| ((v as f32 - 5.0) / 95.0).clamp(0.0, 1.0))
            .unwrap_or(0.0),
    };
    let br_label = match state.slider_drag_ratio {
        Some((CcAction::DragBrightness, r)) => format!("{}%", (5.0 + r * 95.0).round() as u8),
        _ => br_pct
            .map(|v| format!("{v}%"))
            .unwrap_or_else(|| "N/A".to_owned()),
    };
    text.draw_text(
        dc,
        "Display",
        D2D_RECT_F {
            left: sl_card.x + 16.0,
            top: sl_card.y + 11.0,
            right: sl_card.x + 140.0,
            bottom: sl_card.y + 28.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: true,
            centered: false,
        },
    )?;
    let br_w = text.measure_width(
        &br_label,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    );
    text.draw_text(
        dc,
        &br_label,
        D2D_RECT_F {
            left: sl_card.right() - 16.0 - br_w.max(24.0),
            top: sl_card.y + 11.0,
            right: sl_card.right() - 16.0,
            bottom: sl_card.y + 28.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;
    let br_slider = Rect::new(sl_card.x + 14.0, sl_card.y + 33.0, sl_card.w - 50.0, 28.0);
    let _ = draw_v2_capsule_slider_enabled(
        dc,
        factory,
        br_slider,
        br_ratio,
        "brightness",
        state.brightness.is_ok(),
        tok,
    )?;
    // Only register drag hit when WMI brightness is actually supported/readable.
    if state.brightness.is_ok() {
        hits.push(CcHit {
            rect: br_slider,
            action: CcAction::DragBrightness,
        });
    }
    let disp_arr = Rect::new(sl_card.right() - 32.0, sl_card.y + 35.0, 24.0, 24.0);
    if hovered == Some(CcAction::OpenDisplaySettings) {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, disp_arr, 12.0, &hb);
    }
    draw_catalog_icon(
        dc,
        factory,
        "chevron_right",
        disp_arr.x + 5.0,
        disp_arr.y + 5.0,
        14.0,
        if hovered == Some(CcAction::OpenDisplaySettings) {
            &fg
        } else {
            &muted
        },
    );
    hits.push(CcHit {
        rect: disp_arr,
        action: CcAction::OpenDisplaySettings,
    });

    let vol_pct = state.audio.ok_ref().map(|a| a.volume_pct).unwrap_or(0);
    let muted_flag = state.audio.ok_ref().map(|a| a.muted).unwrap_or(false);
    let vol_ratio = match state.slider_drag_ratio {
        Some((CcAction::DragVolume, r)) => r,
        _ => {
            if muted_flag {
                0.0
            } else {
                vol_pct as f32 / 100.0
            }
        }
    };
    let shown_vol = match state.slider_drag_ratio {
        Some((CcAction::DragVolume, r)) => (r * 100.0).round() as u8,
        _ => {
            if muted_flag {
                0
            } else {
                vol_pct
            }
        }
    };
    text.draw_text(
        dc,
        "Sound",
        D2D_RECT_F {
            left: sl_card.x + 16.0,
            top: sl_card.y + 72.0,
            right: sl_card.x + 140.0,
            bottom: sl_card.y + 89.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: true,
            centered: false,
        },
    )?;
    let vol_lbl = if muted_flag {
        "Muted".to_owned()
    } else {
        format!("{shown_vol}%")
    };
    let vol_w = text.measure_width(
        &vol_lbl,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    );
    text.draw_text(
        dc,
        &vol_lbl,
        D2D_RECT_F {
            left: sl_card.right() - 16.0 - vol_w.max(24.0),
            top: sl_card.y + 72.0,
            right: sl_card.right() - 16.0,
            bottom: sl_card.y + 89.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;
    let vol_ic = if muted_flag || vol_pct == 0 {
        "volume_mute"
    } else if vol_pct < 35 {
        "volume_low"
    } else if vol_pct < 70 {
        "volume_mid"
    } else {
        "volume_high"
    };
    let vol_slider = Rect::new(sl_card.x + 14.0, sl_card.y + 94.0, sl_card.w - 50.0, 28.0);
    let mute_icon_r = draw_v2_capsule_slider(dc, factory, vol_slider, vol_ratio, vol_ic, tok)?;
    // Mute hit placed BEFORE DragVolume so clicking the speaker icon toggles mute.
    hits.push(CcHit {
        rect: mute_icon_r,
        action: CcAction::ToggleMute,
    });
    hits.push(CcHit {
        rect: vol_slider,
        action: CcAction::DragVolume,
    });
    let mix_arr = Rect::new(sl_card.right() - 32.0, sl_card.y + 96.0, 24.0, 24.0);
    if hovered == Some(CcAction::OpenMixerPage) {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, mix_arr, 12.0, &hb);
    }
    draw_catalog_icon(
        dc,
        factory,
        "chevron_right",
        mix_arr.x + 5.0,
        mix_arr.y + 5.0,
        14.0,
        if hovered == Some(CcAction::OpenMixerPage) {
            &fg
        } else {
            &muted
        },
    );
    hits.push(CcHit {
        rect: mix_arr,
        action: CcAction::OpenMixerPage,
    });

    // Bottom Now Playing card (75 px tall) with gradient badge, inline transport & thin progress bar.
    let mc = Rect::new(pad, sl_card.bottom() + gap, lw - pad * 2.0, 75.0);
    draw_bento_card(dc, mc, 14.0, false, false, tok)?;
    draw_media_gradient_badge(
        dc,
        factory,
        Rect::new(mc.x + 12.0, mc.y + 10.0, 42.0, 42.0),
        10.0,
    )?;

    let (m_title, m_sub, m_playing, m_ratio) = match state.media.ok_ref() {
        Some(m) if m.has_session => {
            let t = if m.title.is_empty() {
                "Playing".to_owned()
            } else {
                truncate_chars(&m.title, 20)
            };
            let sub = if m.artist.is_empty() {
                m.source_badge()
            } else {
                truncate_chars(&m.artist, 22)
            };
            let ratio = if m.duration_sec > 0.0 {
                (m.position_sec / m.duration_sec).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (t, sub, m.is_playing, ratio)
        }
        _ => (
            "Not Playing".to_owned(),
            "No media active".to_owned(),
            false,
            0.0,
        ),
    };

    text.draw_text(
        dc,
        &m_title,
        D2D_RECT_F {
            left: mc.x + 64.0,
            top: mc.y + 13.0,
            right: mc.right() - 102.0,
            bottom: mc.y + 32.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD - 0.5,
            semibold: true,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &m_sub,
        D2D_RECT_F {
            left: mc.x + 64.0,
            top: mc.y + 32.0,
            right: mc.right() - 102.0,
            bottom: mc.y + 49.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: false,
            centered: false,
        },
    )?;

    let cy_m = mc.y + 31.0;
    let prev_r = Rect::new(mc.right() - 96.0, cy_m - 12.0, 24.0, 24.0);
    let play_r = Rect::new(mc.right() - 68.0, cy_m - 16.0, 32.0, 32.0);
    let next_r = Rect::new(mc.right() - 32.0, cy_m - 12.0, 24.0, 24.0);
    if hovered == Some(CcAction::MediaPrev) {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, prev_r, 12.0, &hb);
    }
    draw_catalog_icon(
        dc,
        factory,
        "media_prev",
        prev_r.x + 5.5,
        prev_r.y + 5.5,
        13.0,
        if hovered == Some(CcAction::MediaPrev) {
            &fg
        } else {
            &muted
        },
    );
    let play_bg = make_brush(
        dc,
        if hovered == Some(CcAction::MediaPlayPause) {
            if tok.is_dark {
                Rgba::new(255, 255, 255, 48)
            } else {
                Rgba::new(0, 0, 0, 34)
            }
        } else if tok.is_dark {
            Rgba::new(255, 255, 255, 30)
        } else {
            Rgba::new(0, 0, 0, 20)
        },
    )?;
    unsafe {
        dc.FillEllipse(
            &D2D1_ELLIPSE {
                point: Vector2 {
                    X: play_r.x + 16.0,
                    Y: play_r.y + 16.0,
                },
                radiusX: 16.0,
                radiusY: 16.0,
            },
            &play_bg,
        );
    }
    draw_catalog_icon(
        dc,
        factory,
        if m_playing {
            "transport_pause"
        } else {
            "transport_play"
        },
        play_r.x + 9.0,
        play_r.y + 9.0,
        14.0,
        &fg,
    );
    if hovered == Some(CcAction::MediaNext) {
        let hb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, next_r, 12.0, &hb);
    }
    draw_catalog_icon(
        dc,
        factory,
        "media_next",
        next_r.x + 5.5,
        next_r.y + 5.5,
        13.0,
        if hovered == Some(CcAction::MediaNext) {
            &fg
        } else {
            &muted
        },
    );
    hits.push(CcHit {
        rect: prev_r,
        action: CcAction::MediaPrev,
    });
    hits.push(CcHit {
        rect: play_r,
        action: CcAction::MediaPlayPause,
    });
    hits.push(CcHit {
        rect: next_r,
        action: CcAction::MediaNext,
    });

    // Thin horizontal progress bar along bottom of media card.
    let prog_track = Rect::new(mc.x + 12.0, mc.bottom() - 13.0, mc.w - 24.0, 3.0);
    let pt_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 34)
        } else {
            Rgba::new(0, 0, 0, 26)
        },
    )?;
    fill_rr(dc, prog_track, 1.5, &pt_b);
    if m_ratio > 0.0 {
        let fw = (prog_track.w * m_ratio as f32).max(6.0);
        let pf_b = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(0xF2, 0xF3, 0xF7, 255)
            } else {
                Rgba::new(0x1D, 0x1D, 0x1F, 255)
            },
        )?;
        fill_rr(
            dc,
            Rect::new(prog_track.x, prog_track.y, fw, 3.0),
            1.5,
            &pf_b,
        );
    }

    // Footer divider + Battery status + Settings gear.
    let div_y = mc.bottom() + 10.0;
    unsafe {
        dc.DrawLine(
            Vector2 { X: pad, Y: div_y },
            Vector2 {
                X: lw - pad,
                Y: div_y,
            },
            &div_b,
            1.0,
            None,
        );
    }
    let fy = lh - 38.0;
    if let Some(b) = state.battery.ok_ref()
        && b.has_battery
    {
        draw_battery_pill(
            dc,
            pad + 2.0,
            fy + 8.0,
            b.percent,
            b.charging || b.plugged_in,
            tok,
        )?;
        let pct_str = format!("{}%", b.percent);
        let pct_w = text.measure_width(
            &pct_str,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: true,
                centered: false,
            },
        );
        text.draw_text(
            dc,
            &pct_str,
            D2D_RECT_F {
                left: pad + 35.0,
                top: fy,
                right: pad + 35.0 + pct_w + 4.0,
                bottom: fy + 28.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY,
                semibold: true,
                centered: false,
            },
        )?;
        let state_txt = if b.charging {
            "·  Charging"
        } else if b.plugged_in {
            "·  Plugged in"
        } else {
            "·  Battery"
        };
        text.draw_text(
            dc,
            state_txt,
            D2D_RECT_F {
                left: pad + 35.0 + pct_w + 8.0,
                top: fy,
                right: lw - 60.0,
                bottom: fy + 28.0,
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
    let gear_r = Rect::new(lw - pad - 28.0, fy, 28.0, 28.0);
    if hovered == Some(CcAction::OpenSettings) {
        let hg = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, gear_r, 14.0, &hg);
    }
    draw_catalog_icon(
        dc,
        factory,
        "settings",
        gear_r.x + 6.5,
        gear_r.y + 6.5,
        15.0,
        if hovered == Some(CcAction::OpenSettings) {
            &fg
        } else {
            &muted
        },
    );
    hits.push(CcHit {
        rect: gear_r,
        action: CcAction::OpenSettings,
    });
    let _ = white;
    Ok(hits)
}
