use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_menubar_page(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    cx: f32,
    mut y: f32,
    cw: f32,
    state: &SettingsState,
    hovered_action: Option<&SettingsAction>,
    c: &SettingsColors,
    tok: &SemanticTokens,
    hits: &mut Vec<SettingsHit>,
    drop_targets: &mut Vec<WidgetDropTarget>,
) -> Result<f32> {
    let fg = as_brush(&make_brush(dc, c.fg)?)?;
    let muted = as_brush(&make_brush(dc, c.muted)?)?;
    let dim = as_brush(&make_brush(dc, c.dim)?)?;

    // Live Menu Bar preview reflecting `bar_style`, theme mode, clock flags & enabled widgets!
    let prev = Rect::new(cx, y, cw, 92.0);
    draw_card_frame(dc, prev, c)?;
    let desk = Rect::new(prev.x + 14.0, prev.y + 12.0, prev.w - 28.0, prev.h - 24.0);
    let desk_bg = make_brush(dc, c.preview_desk)?;
    let desk_bd = make_brush(dc, c.card_border)?;
    fill_rr(dc, desk, 10.0, &desk_bg);
    stroke_rr(dc, desk, 10.0, &desk_bd, 1.0);

    let bar_bg = make_brush(dc, c.preview_bar)?;
    let bar_bd = make_brush(dc, c.card_border)?;
    let bar_r = match state.config.bar_style {
        BarStyle::Docked => {
            let r = Rect::new(desk.x + 1.0, desk.y + 1.0, desk.w - 2.0, 26.0);
            fill_rr(dc, r, 6.0, &bar_bg);
            r
        }
        BarStyle::Floating => {
            let r = Rect::new(desk.x + 10.0, desk.y + 5.0, desk.w - 20.0, 24.0);
            fill_rr(dc, r, 12.0, &bar_bg);
            stroke_rr(dc, r, 12.0, &bar_bd, 1.0);
            r
        }
        BarStyle::Islands => {
            let r = Rect::new(desk.x + 10.0, desk.y + 5.0, desk.w - 20.0, 24.0);
            let lw_i = (r.w * 0.28).max(80.0);
            let cw_i = (r.w * 0.28).max(120.0);
            let rw_i = (r.w * 0.28).max(80.0);
            let l_is = Rect::new(r.x, r.y, lw_i, r.h);
            let c_is = Rect::new(r.x + (r.w - cw_i) * 0.5, r.y, cw_i, r.h);
            let r_is = Rect::new(r.right() - rw_i, r.y, rw_i, r.h);
            fill_rr(dc, l_is, 12.0, &bar_bg);
            fill_rr(dc, c_is, 12.0, &bar_bg);
            fill_rr(dc, r_is, 12.0, &bar_bg);
            stroke_rr(dc, l_is, 12.0, &bar_bd, 1.0);
            let acc_bd = make_brush(dc, Rgba::new(c.accent.r, c.accent.g, c.accent.b, 140))?;
            stroke_rr(dc, c_is, 12.0, &acc_bd, 1.0);
            stroke_rr(dc, r_is, 12.0, &bar_bd, 1.0);
            r
        }
    };

    let mut lx = bar_r.x + 12.0;
    for wid in &state.config.layout.left {
        match wid.as_str() {
            "user" => {
                let u_b = make_brush(dc, c.accent)?;
                unsafe {
                    dc.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 {
                                X: lx + 6.0,
                                Y: bar_r.y + bar_r.h * 0.5,
                            },
                            radiusX: 6.0,
                            radiusY: 6.0,
                        },
                        &u_b,
                    );
                }
                lx += 20.0;
            }
            "active_app" => {
                text.draw_text(
                    dc,
                    "Brave",
                    D2D_RECT_F {
                        left: lx,
                        top: bar_r.y,
                        right: lx + 44.0,
                        bottom: bar_r.bottom(),
                    },
                    &fg,
                    TextStyle {
                        family: DEFAULT_FONT_FAMILY,
                        size_dip: FONT_CAPTION,
                        semibold: true,
                        centered: false,
                    },
                )?;
                lx += 42.0;
            }
            "media" => {
                let m_b = make_brush(dc, c.accent)?;
                let my = bar_r.y + (bar_r.h - 12.0) * 0.5;
                fill_rr(dc, Rect::new(lx, my + 3.0, 3.0, 9.0), 1.5, &m_b);
                fill_rr(dc, Rect::new(lx + 5.0, my, 3.0, 12.0), 1.5, &m_b);
                fill_rr(dc, Rect::new(lx + 10.0, my + 4.0, 3.0, 8.0), 1.5, &m_b);
                lx += 22.0;
            }
            _ => {
                let p_b = make_brush(dc, c.muted)?;
                unsafe {
                    dc.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: Vector2 {
                                X: lx + 4.0,
                                Y: bar_r.y + bar_r.h * 0.5,
                            },
                            radiusX: 3.5,
                            radiusY: 3.5,
                        },
                        &p_b,
                    );
                }
                lx += 14.0;
            }
        }
    }

    let sample_clk = format_live_style_clock(state);
    text.draw_text(
        dc,
        &sample_clk,
        D2D_RECT_F {
            left: bar_r.x + bar_r.w * 0.28,
            top: bar_r.y,
            right: bar_r.x + bar_r.w * 0.72,
            bottom: bar_r.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION,
            semibold: true,
            centered: true,
        },
    )?;

    let mut rx = bar_r.right() - 12.0;
    for wid in state.config.layout.right.iter().rev() {
        if wid == "clock" {
            continue;
        }
        let icon_k = match wid.as_str() {
            "control_center" => "control_center",
            "search" => "search",
            "sys_stats" => "activity",
            "weather" => "cloud",
            "notes" => "notes",
            "timer" => "timer",
            "clipboard" => "clipboard",
            "screenshot" => "camera",
            _ => "control_center",
        };
        rx -= 16.0;
        draw_catalog_icon(
            dc,
            factory,
            icon_k,
            rx,
            bar_r.y + (bar_r.h - 12.0) * 0.5,
            12.0,
            &fg,
        );
        rx -= 6.0;
    }

    let mock_win = Rect::new(desk.x + 28.0, desk.y + 34.0, desk.w - 56.0, 34.0);
    let mw_bg = make_brush(dc, c.preview_win)?;
    fill_rr(dc, mock_win, 7.0, &mw_bg);
    for (i, rgb) in [(0xFF, 0x5F, 0x56), (0xFF, 0xBD, 0x2E), (0x27, 0xC9, 0x3F)]
        .iter()
        .enumerate()
    {
        let db = make_brush(dc, Rgba::new(rgb.0, rgb.1, rgb.2, 255))?;
        unsafe {
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: mock_win.x + 14.0 + i as f32 * 12.0,
                        Y: mock_win.y + 12.0,
                    },
                    radiusX: 3.5,
                    radiusY: 3.5,
                },
                &db,
            );
        }
    }

    y += prev.h + 22.0;

    // Layout Presets row.
    y = draw_section_label(dc, text, cx, y, cw, "LAYOUT PRESETS", c)?;
    let matched = state.matching_preset_name();
    let pw = (cw - 32.0) / 5.0;
    for (i, p) in LAYOUT_PRESETS.iter().enumerate() {
        let br = Rect::new(cx + i as f32 * (pw + 8.0), y, pw, 34.0);
        let act = SettingsAction::ApplyPreset(p.name);
        draw_pill_btn(
            dc,
            text,
            br,
            p.name,
            matched == Some(p.name),
            false,
            hovered_action == Some(&act),
            c,
        )?;
        hits.push(SettingsHit {
            rect: br,
            action: act,
        });
    }
    y += 54.0;

    // Widgets heading + count pill + hint.
    let cnt_lbl = format!("{} of 12 enabled", state.enabled_count());
    text.draw_text(
        dc,
        "WIDGETS",
        D2D_RECT_F {
            left: cx,
            top: y,
            right: cx + 64.0,
            bottom: y + 20.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 10.5,
            semibold: true,
            centered: false,
        },
    )?;
    let pill_r = Rect::new(cx + 66.0, y + 1.0, 96.0, 18.0);
    let p_bg = make_brush(dc, c.control_bg)?;
    let p_bd = make_brush(dc, c.card_border)?;
    fill_rr(dc, pill_r, 9.0, &p_bg);
    stroke_rr(dc, pill_r, 9.0, &p_bd, 1.0);
    text.draw_text(
        dc,
        &cnt_lbl,
        D2D_RECT_F {
            left: pill_r.x,
            top: pill_r.y,
            right: pill_r.right(),
            bottom: pill_r.bottom(),
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 10.0,
            semibold: true,
            centered: true,
        },
    )?;
    if cw > 460.0 {
        text.draw_text(
            dc,
            "Drag between sections · Alt+↑/↓",
            D2D_RECT_F {
                left: cx + cw - 208.0,
                top: y,
                right: cx + cw,
                bottom: y + 20.0,
            },
            &dim,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION,
                semibold: false,
                centered: false,
            },
        )?;
    }
    y += 28.0;

    // Segmented filter (All | Left | Right | Off) + search widgets box.
    let seg_box = Rect::new(cx, y, 168.0, 32.0);
    let sb_bg = make_brush(dc, c.sidebar_bg)?;
    let sb_bd = make_brush(dc, c.control_border)?;
    fill_rr(dc, seg_box, 8.0, &sb_bg);
    stroke_rr(dc, seg_box, 8.0, &sb_bd, 1.0);
    for (i, (flt, lbl)) in [
        (WidgetFilter::All, "All"),
        (WidgetFilter::Left, "Left"),
        (WidgetFilter::Right, "Right"),
        (WidgetFilter::Off, "Off"),
    ]
    .iter()
    .enumerate()
    {
        let fr = Rect::new(
            seg_box.x + 2.0 + i as f32 * 41.0,
            seg_box.y + 2.0,
            40.0,
            28.0,
        );
        let active = state.widget_filter == *flt;
        if active {
            let ab = make_brush(dc, c.control_bg)?;
            fill_rr(dc, fr, 6.0, &ab);
            let ul = make_brush(dc, c.accent)?;
            fill_rr(
                dc,
                Rect::new(fr.x + 8.0, fr.bottom() - 2.0, fr.w - 16.0, 2.0),
                1.0,
                &ul,
            );
        }
        text.draw_text(
            dc,
            lbl,
            D2D_RECT_F {
                left: fr.x,
                top: fr.y,
                right: fr.right(),
                bottom: fr.bottom(),
            },
            if active { &fg } else { &muted },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.5,
                semibold: active,
                centered: true,
            },
        )?;
        hits.push(SettingsHit {
            rect: fr,
            action: SettingsAction::SetWidgetFilter(*flt),
        });
    }

    let ws_r = Rect::new(cx + 180.0, y, cw - 180.0, 32.0);
    draw_search_box(
        dc,
        factory,
        text,
        ws_r,
        &state.widget_search,
        "Search widgets…",
        state.search_focus == SearchFocus::Widgets,
        SearchFocus::Widgets,
        c,
        hits,
    )?;
    y += 46.0;

    let (left_rows, right_rows, off_rows) = state.grouped_widgets();
    let sections: Vec<(&str, Option<WidgetSide>, Vec<WidgetRowItem>)> = match state.widget_filter {
        WidgetFilter::All => vec![
            ("LEFT SIDE", Some(WidgetSide::Left), left_rows),
            ("RIGHT SIDE", Some(WidgetSide::Right), right_rows),
            ("OFF", None, off_rows),
        ],
        WidgetFilter::Left => vec![("LEFT SIDE", Some(WidgetSide::Left), left_rows)],
        WidgetFilter::Right => vec![("RIGHT SIDE", Some(WidgetSide::Right), right_rows)],
        WidgetFilter::Off => vec![("OFF", None, off_rows)],
    };

    for (title, side_opt, rows) in sections {
        let lbl_w = match title {
            "OFF" => 32.0,
            "LEFT SIDE" => 70.0,
            _ => 76.0,
        };
        text.draw_text(
            dc,
            title,
            D2D_RECT_F {
                left: cx + 2.0,
                top: y,
                right: cx + lbl_w + 4.0,
                bottom: y + 18.0,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 10.5,
                semibold: true,
                centered: false,
            },
        )?;
        let cp = Rect::new(cx + lbl_w + 4.0, y, 26.0, 17.0);
        fill_rr(dc, cp, 8.5, &p_bg);
        stroke_rr(dc, cp, 8.5, &p_bd, 1.0);
        text.draw_text(
            dc,
            &rows.len().to_string(),
            D2D_RECT_F {
                left: cp.x,
                top: cp.y,
                right: cp.right(),
                bottom: cp.bottom(),
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: 10.0,
                semibold: true,
                centered: true,
            },
        )?;
        y += 26.0;

        if rows.is_empty() {
            let er = Rect::new(cx, y, cw, 40.0);
            draw_card_frame(dc, er, c)?;
            let empty_msg = if !state.widget_search.trim().is_empty() {
                "No widgets match your search"
            } else {
                "No widgets in this section"
            };
            text.draw_text(
                dc,
                empty_msg,
                D2D_RECT_F {
                    left: er.x + 14.0,
                    top: er.y,
                    right: er.right() - 14.0,
                    bottom: er.bottom(),
                },
                &dim,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY,
                    semibold: false,
                    centered: true,
                },
            )?;
            if let Some(s) = side_opt {
                drop_targets.push(WidgetDropTarget {
                    side: s,
                    index: 0,
                    line_y: y,
                });
            }
            y += 52.0;
            continue;
        }

        for (idx, item) in rows.iter().enumerate() {
            if let Some(s) = side_opt {
                drop_targets.push(WidgetDropTarget {
                    side: s,
                    index: idx,
                    line_y: y - 3.0,
                });
            }
            let rr = Rect::new(cx, y, cw, 54.0);
            draw_card_frame(dc, rr, c)?;
            if state.selected_widget == Some(item.id) {
                let sel_bd = make_brush(dc, c.accent)?;
                stroke_rr(dc, rr, CARD_RADIUS, &sel_bd, 1.3);
            }

            // Show drag grip ONLY when reordering is active (enabled + not filtered).
            let can_drag = side_opt.is_some() && state.widget_search.trim().is_empty();
            if can_drag {
                let grip_r = Rect::new(rr.x + 6.0, rr.y + 8.0, 22.0, rr.h - 16.0);
                let grip_b = make_brush(dc, c.dim)?;
                for row_i in 0..3 {
                    for col_i in 0..2 {
                        unsafe {
                            dc.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: Vector2 {
                                        X: rr.x + 14.0 + col_i as f32 * 5.0,
                                        Y: rr.y + 20.0 + row_i as f32 * 6.0,
                                    },
                                    radiusX: 1.3,
                                    radiusY: 1.3,
                                },
                                &grip_b,
                            );
                        }
                    }
                }
                hits.push(SettingsHit {
                    rect: grip_r,
                    action: SettingsAction::StartDragWidget(item.id),
                });
            }

            let tile_r = Rect::new(rr.x + 32.0, rr.y + 11.0, 32.0, 32.0);
            let tb = make_brush(dc, c.control_bg)?;
            fill_rr(dc, tile_r, 8.0, &tb);
            draw_catalog_icon(
                dc,
                factory,
                item.icon_key,
                tile_r.x + 8.5,
                tile_r.y + 8.5,
                15.0,
                if item.enabled { &fg } else { &dim },
            );

            text.draw_text(
                dc,
                item.label,
                D2D_RECT_F {
                    left: rr.x + 76.0,
                    top: rr.y + 9.0,
                    right: rr.right() - 224.0,
                    bottom: rr.y + 29.0,
                },
                if item.enabled { &fg } else { &dim },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_SUBHEAD,
                    semibold: item.enabled,
                    centered: false,
                },
            )?;
            text.draw_text(
                dc,
                item.description,
                D2D_RECT_F {
                    left: rr.x + 76.0,
                    top: rr.y + 28.0,
                    right: rr.right() - 224.0,
                    bottom: rr.y + 46.0,
                },
                if item.enabled { &muted } else { &dim },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: false,
                    centered: false,
                },
            )?;

            hits.push(SettingsHit {
                rect: Rect::new(rr.x + 28.0, rr.y, rr.w - 240.0, rr.h),
                action: SettingsAction::SelectWidget(item.id),
            });

            // Left | Right selector: muted & non-interactive when widget is OFF.
            let lr_box = Rect::new(rr.right() - 204.0, rr.y + 13.0, 96.0, 28.0);
            fill_rr(dc, lr_box, CTRL_RADIUS, &sb_bg);
            stroke_rr(dc, lr_box, CTRL_RADIUS, &sb_bd, 1.0);
            let l_btn = Rect::new(lr_box.x + 2.0, lr_box.y + 2.0, 45.0, 24.0);
            let r_btn = Rect::new(lr_box.x + 49.0, lr_box.y + 2.0, 45.0, 24.0);
            for (br, lbl, target_side) in [
                (l_btn, "Left", WidgetSide::Left),
                (r_btn, "Right", WidgetSide::Right),
            ] {
                let is_sel = item.enabled && item.side == target_side;
                if is_sel {
                    let ab = make_brush(dc, c.control_bg)?;
                    fill_rr(dc, br, 5.0, &ab);
                    let ul = make_brush(dc, c.accent)?;
                    fill_rr(
                        dc,
                        Rect::new(br.x + 6.0, br.bottom() - 2.0, br.w - 12.0, 2.0),
                        1.0,
                        &ul,
                    );
                }
                text.draw_text(
                    dc,
                    lbl,
                    D2D_RECT_F {
                        left: br.x,
                        top: br.y,
                        right: br.right(),
                        bottom: br.bottom(),
                    },
                    if !item.enabled {
                        &dim
                    } else if is_sel {
                        &fg
                    } else {
                        &muted
                    },
                    TextStyle {
                        family: DEFAULT_FONT_FAMILY,
                        size_dip: FONT_CAPTION,
                        semibold: is_sel,
                        centered: true,
                    },
                )?;
                if item.enabled {
                    hits.push(SettingsHit {
                        rect: br,
                        action: SettingsAction::SetWidgetSide(item.id, target_side),
                    });
                }
            }

            text.draw_text(
                dc,
                if item.enabled { "On" } else { "Off" },
                D2D_RECT_F {
                    left: rr.right() - 102.0,
                    top: rr.y,
                    right: rr.right() - 62.0,
                    bottom: rr.bottom(),
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_BODY,
                    semibold: false,
                    centered: true,
                },
            )?;
            let tog_r = Rect::new(rr.right() - 56.0, rr.y + 16.0, 40.0, 22.0);
            draw_toggle(dc, tog_r, item.enabled, false, tok)?;
            hits.push(SettingsHit {
                rect: tog_r,
                action: SettingsAction::ToggleWidget(item.id),
            });

            y += 62.0;
        }
        if let Some(s) = side_opt {
            drop_targets.push(WidgetDropTarget {
                side: s,
                index: rows.len(),
                line_y: y - 3.0,
            });
        }
        y += 10.0;
    }

    // Bottom Undo & Restore Defaults row.
    let undo_r = Rect::new(cx, y + 4.0, 96.0, 32.0);
    let def_r = Rect::new(cx + 106.0, y + 4.0, 146.0, 32.0);
    draw_pill_btn(
        dc,
        text,
        undo_r,
        "Undo",
        false,
        !state.can_undo(),
        hovered_action == Some(&SettingsAction::Undo),
        c,
    )?;
    draw_pill_btn(
        dc,
        text,
        def_r,
        "Restore Defaults",
        false,
        false,
        hovered_action == Some(&SettingsAction::RestoreDefaults),
        c,
    )?;
    if state.can_undo() {
        hits.push(SettingsHit {
            rect: undo_r,
            action: SettingsAction::Undo,
        });
    }
    hits.push(SettingsHit {
        rect: def_r,
        action: SettingsAction::RestoreDefaults,
    });

    Ok(y + 44.0)
}
