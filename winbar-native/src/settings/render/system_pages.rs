//! Combined **Updates & About** page — hero badge, memory chip, signed updater, backup & reset.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_updates_about_page(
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
    let gap = 10.0_f32;

    // Hero card with compact runtime memory pill.
    draw_card_frame(dc, Rect::new(cx, y, cw, 88.0), c)?;
    draw_brand_badge(dc, Rect::new(cx + 20.0, y + 22.0, 44.0, 44.0), 11.0, c)?;
    text.draw_text(
        dc,
        "Infinity Bar",
        D2D_RECT_F {
            left: cx + 80.0,
            top: y + 17.0,
            right: cx + cw - 150.0,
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
            "  ·  Native Rust & Direct2D\nmacOS-inspired menu bar crafted for Windows 11"
        ),
        D2D_RECT_F {
            left: cx + 80.0,
            top: y + 40.0,
            right: cx + cw - 150.0,
            bottom: y + 78.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_BODY,
            semibold: false,
            centered: false,
        },
    )?;
    let mem_txt = format!("{:.0} MB RAM", state.memory_mb.max(1.0));
    let mem_r = Rect::new(cx + cw - 114.0, y + 32.0, 96.0, 24.0);
    let mbg = make_brush(dc, c.control_bg)?;
    let mbd = make_brush(dc, c.card_border)?;
    fill_rr(dc, mem_r, 12.0, &mbg);
    stroke_rr(dc, mem_r, 12.0, &mbd, 0.9);
    text.draw_text(
        dc,
        &mem_txt,
        D2D_RECT_F {
            left: mem_r.x,
            top: mem_r.y,
            right: mem_r.right(),
            bottom: mem_r.bottom(),
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: true,
            centered: true,
        },
    )?;
    y += 88.0 + 20.0;

    y = draw_section_label(dc, text, cx, y, cw, "SOFTWARE UPDATES", c)?;
    let upd_card = Rect::new(cx, y, cw, 64.0);
    draw_card_frame(dc, upd_card, c)?;
    let sub = state
        .update_status
        .as_deref()
        .unwrap_or("Signed GitHub Releases for new Infinity Bar builds");
    text.draw_text(
        dc,
        "Release channel",
        D2D_RECT_F {
            left: cx + 18.0,
            top: y + 11.0,
            right: cx + cw - 174.0,
            bottom: y + 31.0,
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
        sub,
        D2D_RECT_F {
            left: cx + 18.0,
            top: y + 32.0,
            right: cx + cw - 174.0,
            bottom: y + 52.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION + 0.5,
            semibold: false,
            centered: false,
        },
    )?;
    let chk_r = Rect::new(cx + cw - 158.0, y + 16.0, 140.0, 32.0);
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
    y += upd_card.h + gap;

    // Single app-wide auto-check toggle (now genuinely wired on startup!).
    let (rh, rr) = draw_toggle_card(
        dc,
        text,
        cx,
        y,
        cw,
        "Auto-check on startup",
        Some("Quietly checks signed update.json after launch (zero API rate limits)"),
        state.config.auto_check_updates,
        hovered_action == Some(&SettingsAction::ToggleAutoCheckUpdates),
        c,
        tok,
    )?;
    hits.push(SettingsHit {
        rect: rr,
        action: SettingsAction::ToggleAutoCheckUpdates,
    });
    y += rh + gap;

    if let Some(tag) = state.update_available_tag.as_deref() {
        let notes_h = if state.update_available_notes.is_empty() {
            0.0
        } else {
            52.0
        };
        let prog_h = if state.update_downloading { 18.0 } else { 0.0 };
        let card_h = 68.0 + notes_h + prog_h;
        let card_r = Rect::new(cx, y, cw, card_h);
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
                top: y + 12.0,
                right: cx + cw - 18.0,
                bottom: y + 32.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_SUBHEAD - 0.5,
                semibold: true,
                centered: false,
            },
        )?;
        let mut by = y + 34.0;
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
            let track_b = make_brush(dc, c.slider_track)?;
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
        let inst_r = Rect::new(cx + 18.0, by + 2.0, 134.0, 28.0);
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
        if !state.update_downloading {
            hits.push(SettingsHit {
                rect: inst_r,
                action: SettingsAction::InstallUpdate,
            });
        }
        let skip_r = Rect::new(inst_r.right() + 10.0, by + 2.0, 128.0, 28.0);
        draw_pill_btn(
            dc,
            text,
            skip_r,
            "Skip This Version",
            false,
            state.update_downloading,
            hovered_action == Some(&SettingsAction::SkipUpdateVersion),
            c,
        )?;
        if !state.update_downloading {
            hits.push(SettingsHit {
                rect: skip_r,
                action: SettingsAction::SkipUpdateVersion,
            });
        }
        y += card_h + gap;
    }

    y += 10.0;
    y = draw_section_label(dc, text, cx, y, cw, "MAINTENANCE", c)?;
    let buttons: &[(&str, f32, SettingsAction)] = if state.backup_exists {
        &[
            ("Config Folder", 112.0, SettingsAction::OpenConfigFolder),
            ("Open Logs Folder", 128.0, SettingsAction::OpenCrashLog),
            ("Create Backup", 112.0, SettingsAction::ExportConfig),
            ("Import…", 82.0, SettingsAction::ImportConfig),
            ("Restore Backup", 116.0, SettingsAction::RestoreBackup),
        ]
    } else {
        &[
            ("Config Folder", 112.0, SettingsAction::OpenConfigFolder),
            ("Open Logs Folder", 128.0, SettingsAction::OpenCrashLog),
            ("Create Backup", 112.0, SettingsAction::ExportConfig),
            ("Import…", 82.0, SettingsAction::ImportConfig),
        ]
    };
    let right_edge = cx + cw - 18.0;
    let mut bx = cx + 18.0;
    let mut row_idx = 0usize;
    let mut btn_rects = Vec::with_capacity(buttons.len());
    for (lbl, bw, act) in buttons {
        if bx > cx + 18.0 && bx + *bw > right_edge {
            row_idx += 1;
            bx = cx + 18.0;
        }
        let by = y + 15.0 + row_idx as f32 * 40.0;
        btn_rects.push((Rect::new(bx, by, *bw, 32.0), *lbl, act));
        bx += *bw + 8.0;
    }
    let btn_rows_h = 62.0 + row_idx as f32 * 40.0;
    let maint_h = btn_rows_h
        + if state.last_backup_path.is_some() {
            20.0
        } else {
            0.0
        };
    draw_card_frame(dc, Rect::new(cx, y, cw, maint_h), c)?;
    for (br, lbl, act) in btn_rects {
        draw_pill_btn(
            dc,
            text,
            br,
            lbl,
            false,
            false,
            hovered_action == Some(act),
            c,
        )?;
        hits.push(SettingsHit {
            rect: br,
            action: act.clone(),
        });
    }
    if let Some(bp) = &state.last_backup_path {
        text.draw_text(
            dc,
            &format!("Last backup: {bp}"),
            D2D_RECT_F {
                left: cx + 18.0,
                top: y + btn_rows_h - 4.0,
                right: cx + cw - 18.0,
                bottom: y + btn_rows_h + 14.0,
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
    y += maint_h + gap;

    let rst = Rect::new(cx, y, cw, 62.0);
    draw_card_frame(dc, rst, c)?;
    let right_reserved = if state.can_undo_full_reset() {
        268.0
    } else {
        170.0
    };
    text.draw_text(
        dc,
        "Restore defaults",
        D2D_RECT_F {
            left: cx + 18.0,
            top: y + 10.0,
            right: cx + cw - right_reserved,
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
        "Resets all Infinity Bar preferences (startup setting & backups unchanged)",
        D2D_RECT_F {
            left: cx + 18.0,
            top: y + 31.0,
            right: cx + cw - right_reserved,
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
    if state.can_undo_full_reset() {
        let ubtn = Rect::new(cx + cw - 252.0, y + 15.0, 94.0, 32.0);
        draw_pill_btn(
            dc,
            text,
            ubtn,
            "Undo Reset",
            false,
            false,
            hovered_action == Some(&SettingsAction::UndoFullReset),
            c,
        )?;
        hits.push(SettingsHit {
            rect: ubtn,
            action: SettingsAction::UndoFullReset,
        });
    }
    let rbtn = Rect::new(cx + cw - 150.0, y + 15.0, 132.0, 32.0);
    draw_pill_btn(
        dc,
        text,
        rbtn,
        "Restore Defaults",
        false,
        false,
        hovered_action == Some(&SettingsAction::RestoreDefaults),
        c,
    )?;
    hits.push(SettingsHit {
        rect: rbtn,
        action: SettingsAction::RestoreDefaults,
    });

    Ok(rst.bottom() + 14.0)
}
