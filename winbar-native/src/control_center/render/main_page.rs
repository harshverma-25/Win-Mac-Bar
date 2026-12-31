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
    let pad = 16.0;
    let gap = 10.0;
    let content_w = lw - pad * 2.0;

    // ── 1. Top 2×2 Wide v4 Glass Pill Tiles (Wi-Fi · Bluetooth · Sound · Focus) ──
    let wide_w = (content_w - gap) * 0.5;
    let wide_h = 62.0;

    let wifi_connected = state.wifi.ok_ref().map(|w| w.connected).unwrap_or(false);
    let wifi_on = wifi_connected || matches!(state.wifi_radio.ok_ref(), Some(RadioStateKind::On));
    let wifi_sub = if state.wifi_busy {
        "Updating…".to_owned()
    } else if let Some(w) = state.wifi.ok_ref() {
        if w.connected && !w.ssid.is_empty() {
            truncate_chars(&w.ssid, 14)
        } else if w.connected {
            "Connected".to_owned()
        } else if matches!(state.wifi_radio.ok_ref(), Some(RadioStateKind::Off)) {
            "Off".to_owned()
        } else {
            "Not connected".to_owned()
        }
    } else {
        state.wifi.status_label().to_owned()
    };
    let wifi_icon = if wifi_connected {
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
    };
    let wifi_rect = Rect::new(pad, pad, wide_w, wide_h);
    let (w_tog, w_more) = draw_v4_wide_tile(
        dc,
        factory,
        text,
        wifi_rect,
        wifi_icon,
        "Wi-Fi",
        &wifi_sub,
        wifi_on,
        tok.accent,
        hovered == Some(CcAction::ToggleWifi),
        hovered == Some(CcAction::OpenWifiPage),
        true,
        tok,
    )?;
    hits.push(CcHit {
        rect: w_tog,
        action: CcAction::ToggleWifi,
    });
    if let Some(mr) = w_more {
        hits.push(CcHit {
            rect: mr,
            action: CcAction::OpenWifiPage,
        });
    }

    let bt_on = matches!(state.bt_radio.ok_ref(), Some(RadioStateKind::On));
    let bt_connected_name = state
        .bt_paired
        .iter()
        .find(|d| d.connected)
        .map(|d| truncate_chars(&d.name, 14));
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
    let bt_rect = Rect::new(pad + wide_w + gap, pad, wide_w, wide_h);
    let (b_tog, b_more) = draw_v4_wide_tile(
        dc,
        factory,
        text,
        bt_rect,
        "bluetooth",
        "Bluetooth",
        &bt_sub,
        bt_on,
        tok.accent,
        hovered == Some(CcAction::ToggleBt),
        hovered == Some(CcAction::OpenBluetoothPage),
        true,
        tok,
    )?;
    hits.push(CcHit {
        rect: b_tog,
        action: CcAction::ToggleBt,
    });
    if let Some(mr) = b_more {
        hits.push(CcHit {
            rect: mr,
            action: CcAction::OpenBluetoothPage,
        });
    }

    let row2_y = pad + wide_h + gap;
    let active_out = state.audio_outputs.iter().find(|d| d.active);
    let muted_flag = state.audio.ok_ref().map(|a| a.muted).unwrap_or(false);
    let sound_icon = if muted_flag {
        "volume_mute"
    } else if active_out.is_some_and(|d| d.headphones) {
        "headphones"
    } else {
        "volume_high"
    };
    let sound_sub = if muted_flag {
        "Muted".to_owned()
    } else if let Some(d) = active_out {
        truncate_chars(&d.name, 14)
    } else {
        "No output".to_owned()
    };
    let sound_rect = Rect::new(pad, row2_y, wide_w, wide_h);
    let (s_tog, s_more) = draw_v4_wide_tile(
        dc,
        factory,
        text,
        sound_rect,
        sound_icon,
        "Sound",
        &sound_sub,
        !muted_flag && state.audio.is_ok(),
        tok.accent,
        hovered == Some(CcAction::ToggleMute),
        hovered == Some(CcAction::OpenMixerPage),
        true,
        tok,
    )?;
    hits.push(CcHit {
        rect: s_tog,
        action: CcAction::ToggleMute,
    });
    if let Some(mr) = s_more {
        hits.push(CcHit {
            rect: mr,
            action: CcAction::OpenMixerPage,
        });
    }

    let focus_rect = Rect::new(pad + wide_w + gap, row2_y, wide_w, wide_h);
    let (f_tog, _) = draw_v4_wide_tile(
        dc,
        factory,
        text,
        focus_rect,
        if state.dnd_on { "dnd" } else { "dnd_outline" },
        "Focus",
        if state.dnd_on {
            "Do not disturb"
        } else {
            "Off"
        },
        state.dnd_on,
        Rgba::new(0xBF, 0x5A, 0xF2, 255),
        hovered == Some(CcAction::ToggleDnd),
        false,
        false,
        tok,
    )?;
    hits.push(CcHit {
        rect: f_tog,
        action: CcAction::ToggleDnd,
    });

    // ── 2. Thick v4 Accent Capsule Sliders (38 DIP tall, split-clipped % readout) ──
    let mut y = row2_y + wide_h + 14.0;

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
    let br_slider = Rect::new(pad, y, content_w - 42.0, 38.0);
    let _ = draw_v4_slider(
        dc,
        factory,
        text,
        br_slider,
        br_ratio,
        "brightness",
        &br_label,
        state.brightness.is_ok(),
        tok,
    )?;
    if state.brightness.is_ok() {
        hits.push(CcHit {
            rect: br_slider,
            action: CcAction::DragBrightness,
        });
    }
    let disp_btn = Rect::new(pad + content_w - 36.0, y + 1.0, 36.0, 36.0);
    draw_bento_card(
        dc,
        disp_btn,
        18.0,
        false,
        hovered == Some(CcAction::OpenDisplaySettings),
        tok,
    )?;
    draw_catalog_icon(
        dc,
        factory,
        "chevron_right",
        disp_btn.x + 12.0,
        disp_btn.y + 12.0,
        12.0,
        if hovered == Some(CcAction::OpenDisplaySettings) {
            &fg
        } else {
            &muted
        },
    );
    hits.push(CcHit {
        rect: disp_btn,
        action: CcAction::OpenDisplaySettings,
    });

    y += 48.0;
    let vol_pct = state.audio.ok_ref().map(|a| a.volume_pct).unwrap_or(0);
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
    let vol_lbl = if muted_flag {
        "Muted".to_owned()
    } else {
        format!("{shown_vol}%")
    };
    let vol_ic = if muted_flag || vol_pct == 0 {
        "volume_mute"
    } else if vol_pct < 35 {
        "volume_low"
    } else if vol_pct < 70 {
        "volume_mid"
    } else {
        "volume_high"
    };
    let vol_slider = Rect::new(pad, y, content_w - 42.0, 38.0);
    let mute_icon_r = draw_v4_slider(
        dc,
        factory,
        text,
        vol_slider,
        vol_ratio,
        vol_ic,
        &vol_lbl,
        state.audio.is_ok(),
        tok,
    )?;
    hits.push(CcHit {
        rect: mute_icon_r,
        action: CcAction::ToggleMute,
    });
    hits.push(CcHit {
        rect: vol_slider,
        action: CcAction::DragVolume,
    });
    let mix_btn = Rect::new(pad + content_w - 36.0, y + 1.0, 36.0, 36.0);
    draw_bento_card(
        dc,
        mix_btn,
        18.0,
        false,
        hovered == Some(CcAction::OpenMixerPage),
        tok,
    )?;
    draw_catalog_icon(
        dc,
        factory,
        "chevron_right",
        mix_btn.x + 12.0,
        mix_btn.y + 12.0,
        12.0,
        if hovered == Some(CcAction::OpenMixerPage) {
            &fg
        } else {
            &muted
        },
    );
    hits.push(CcHit {
        rect: mix_btn,
        action: CcAction::OpenMixerPage,
    });

    // ── 3. 4-Column Compact Quick Toggle Tiles (Awake · Night · Project · Display) ──
    y += 50.0;
    let small_gap = 8.0;
    let small_w = (content_w - small_gap * 3.0) / 4.0;
    let small_h = 64.0;
    let night_on = state.night_light_on.unwrap_or(false);
    let small_defs = [
        (
            "coffee",
            "Awake",
            state.keep_awake_on,
            tok.accent,
            CcAction::ToggleAwake,
        ),
        (
            "sun",
            "Night",
            night_on,
            Rgba::new(0xF5, 0x9E, 0x0B, 255),
            CcAction::ToggleNightLight,
        ),
        (
            "screen_mirror",
            "Project",
            false,
            tok.accent,
            CcAction::OpenProject,
        ),
        (
            "settings",
            "Display",
            false,
            tok.accent,
            CcAction::OpenDisplaySettings,
        ),
    ];
    for (i, (icon, lbl, active, accent, act)) in small_defs.into_iter().enumerate() {
        let tr = Rect::new(pad + i as f32 * (small_w + small_gap), y, small_w, small_h);
        draw_v4_small_tile(
            dc,
            factory,
            text,
            tr,
            icon,
            lbl,
            active,
            accent,
            hovered == Some(act),
            tok,
        )?;
        hits.push(CcHit {
            rect: tr,
            action: act,
        });
    }

    // ── 4. Now Playing Glass Card (real rounded album art + accent tint progress bar!) ──
    y += small_h + 12.0;
    let mc = Rect::new(pad, y, content_w, 74.0);
    draw_bento_card(dc, mc, 16.0, false, false, tok)?;
    let art_r = Rect::new(mc.x + 12.0, mc.y + 11.0, 44.0, 44.0);
    let mut drawn_real_art = false;
    if let Some(m) = state.media.ok_ref()
        && let Some(bytes) = m.thumb_bytes.as_deref()
        && let Some(bmp) = crate::media::art::get_or_decode_bitmap(dc, &m.title, bytes)
    {
        crate::media::art::draw_rounded_bitmap(dc, &bmp, art_r, 10.0);
        drawn_real_art = true;
    }
    if !drawn_real_art {
        draw_media_gradient_badge(dc, factory, art_r, 10.0)?;
    }

    let (m_title, m_sub, m_playing, m_ratio) = match state.media.ok_ref() {
        Some(m) if m.has_session => {
            let t = if m.title.is_empty() {
                "Playing".to_owned()
            } else {
                truncate_chars(&m.title, 22)
            };
            let sub = if m.artist.is_empty() {
                m.source_badge()
            } else {
                truncate_chars(&m.artist, 24)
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
            left: art_r.right() + 12.0,
            top: mc.y + 13.0,
            right: mc.right() - 104.0,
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
            left: art_r.right() + 12.0,
            top: mc.y + 32.0,
            right: mc.right() - 104.0,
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

    let cy_m = mc.y + 33.0;
    let prev_r = Rect::new(mc.right() - 98.0, cy_m - 12.0, 24.0, 24.0);
    let play_r = Rect::new(mc.right() - 69.0, cy_m - 16.0, 32.0, 32.0);
    let next_r = Rect::new(mc.right() - 33.0, cy_m - 12.0, 24.0, 24.0);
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
    let play_col = if hovered == Some(CcAction::MediaPlayPause) {
        Rgba::new(
            tok.accent.r.saturating_add(16),
            tok.accent.g.saturating_add(16),
            tok.accent.b.saturating_add(16),
            255,
        )
    } else {
        tok.accent
    };
    let play_bg = make_brush(dc, play_col)?;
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
    let play_ink = as_brush(&make_brush(dc, on_accent_ink(play_col))?)?;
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
        &play_ink,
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

    // Sleek accent-tinted bottom progress bar.
    let prog_track = Rect::new(mc.x + 12.0, mc.bottom() - 11.0, mc.w - 24.0, 3.0);
    let pt_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 28)
        } else {
            Rgba::new(0, 0, 0, 20)
        },
    )?;
    fill_rr(dc, prog_track, 1.5, &pt_b);
    if m_ratio > 0.0 {
        let fw = (prog_track.w * m_ratio as f32).max(6.0);
        let pf_b = make_brush(dc, tok.accent)?;
        fill_rr(
            dc,
            Rect::new(prog_track.x, prog_track.y, fw, 3.0),
            1.5,
            &pf_b,
        );
    }

    // ── 5. Clean v4 Footer: Battery status + Lock + Settings ──
    let fy = lh - 42.0;
    if let Some(b) = state.battery.ok_ref()
        && b.has_battery
    {
        draw_battery_pill(
            dc,
            pad + 2.0,
            fy + 9.0,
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
                bottom: fy + 30.0,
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
                right: lw - 96.0,
                bottom: fy + 30.0,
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
    let gear_r = Rect::new(lw - pad - 30.0, fy, 30.0, 30.0);
    if hovered == Some(CcAction::OpenSettings) {
        let hg = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, gear_r, 15.0, &hg);
    }
    draw_catalog_icon(
        dc,
        factory,
        "settings",
        gear_r.x + 7.5,
        gear_r.y + 7.5,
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

    let lock_r = Rect::new(gear_r.x - 36.0, fy, 30.0, 30.0);
    if hovered == Some(CcAction::LockSession) {
        let hl = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, lock_r, 15.0, &hl);
    }
    draw_catalog_icon(
        dc,
        factory,
        "lock",
        lock_r.x + 7.5,
        lock_r.y + 7.5,
        15.0,
        if hovered == Some(CcAction::LockSession) {
            &fg
        } else {
            &muted
        },
    );
    hits.push(CcHit {
        rect: lock_r,
        action: CcAction::LockSession,
    });
    Ok(hits)
}
