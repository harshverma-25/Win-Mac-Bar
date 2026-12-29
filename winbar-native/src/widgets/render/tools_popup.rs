//! Vertical **Tools Hub** popup renderer (Screenshot, Clipboard, Notes, Pomodoro).

use super::*;

/// Renders the vertical **Tools Hub list** (`300 × 288 DIP`) matching the clean macOS/Raycast
/// aesthetic: rounded-square tinted icon badges, indented hairline dividers, crisp chevrons,
/// live sub-labels, and smooth hover highlight with chevron nudge.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_tools_hub(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    bundle: &mut WidgetPreviewBundle,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    use crate::widgets::timer::{TimerPhase, TimerStatus};

    let side = 10.0_f32;
    let hdr_h = 44.0_f32;
    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let dim = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let rss = timer_icons::make_round_stroke(factory);

    text.draw_text(
        dc,
        "Tools",
        D2D_RECT_F {
            left: 16.0,
            top: 12.0,
            right: lw - 16.0,
            bottom: 36.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 0.5,
            semibold: true,
            centered: false,
        },
    )?;

    let clip_count = bundle.clipboard.entries().len();
    let clip_sub = if clip_count == 0 {
        "Empty history".to_owned()
    } else if clip_count == 1 {
        "1 saved item".to_owned()
    } else {
        format!("{clip_count} saved items")
    };

    let shot_count = bundle.screenshot.recent.len();
    let shot_sub = if shot_count == 0 {
        "Area & Screen".to_owned()
    } else if shot_count == 1 {
        "1 recent capture".to_owned()
    } else {
        format!("{shot_count} recent captures")
    };

    let has_notes = bundle.notes.has_content();
    let notes_sub = if has_notes {
        bundle
            .notes
            .notes
            .iter()
            .find(|n| !n.body.trim().is_empty())
            .map(|n| n.tab_title())
            .unwrap_or_else(|| "Saved notes".to_owned())
    } else {
        "Empty scratchpad".to_owned()
    };

    let now_ms = monotonic_now_ms();
    let st = bundle.timer.status;
    let timer_col = utility::timer_target_color(st, bundle.timer.phase, tok);
    let timer_sub = match st {
        TimerStatus::Idle => "Ready · 25 min focus".to_owned(),
        TimerStatus::Running => {
            let phase_lbl = match bundle.timer.phase {
                TimerPhase::Focus => "Focus",
                TimerPhase::ShortBreak => "Break",
                TimerPhase::LongBreak => "Long break",
            };
            format!(
                "{} · {}",
                bundle.timer.formatted_remaining(now_ms),
                phase_lbl
            )
        }
        TimerStatus::Paused => format!("{} · Paused", bundle.timer.formatted_remaining(now_ms)),
        TimerStatus::Expired => "Done! Click to reset".to_owned(),
    };

    let rows: [(&'static str, &str, String, Rgba); 4] = [
        (
            "screenshot",
            "Screenshot",
            shot_sub,
            Rgba::new(0x60, 0xA5, 0xFA, 255),
        ),
        (
            "clipboard",
            "Clipboard",
            clip_sub,
            Rgba::new(0x7D, 0xC4, 0xE4, 255),
        ),
        (
            "notes",
            "Notes",
            notes_sub,
            Rgba::new(0xE6, 0xC1, 0x70, 255),
        ),
        ("timer", "Pomodoro", timer_sub, timer_col),
    ];

    let avail_h = (lh - hdr_h - 10.0).max(160.0);
    let row_h = avail_h / 4.0;
    let div_b = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 18)
        } else {
            Rgba::new(0, 0, 0, 14)
        },
    )?;

    for (idx, (wid, title, sub, accent)) in rows.into_iter().enumerate() {
        let ry = hdr_h + idx as f32 * row_h;
        let row_rect = Rect::new(side - 2.0, ry + 2.0, lw - (side - 2.0) * 2.0, row_h - 4.0);
        let is_hov = bundle.tools_hovered == Some(wid);

        if is_hov {
            let hb = make_brush(
                dc,
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 22)
                } else {
                    Rgba::new(0, 0, 0, 14)
                },
            )?;
            let hr = make_brush(
                dc,
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 26)
                } else {
                    Rgba::new(0, 0, 0, 18)
                },
            )?;
            fill_rr(dc, row_rect, 12.0, &hb);
            stroke_rr(dc, row_rect, 12.0, &hr, 0.75);
        }

        // Indented subtle hairline separator between rows (skip when adjacent row is hovered).
        if idx + 1 < 4 {
            let next_hov = bundle.tools_hovered
                == Some(match idx + 1 {
                    1 => "clipboard",
                    2 => "notes",
                    _ => "timer",
                });
            if !is_hov && !next_hov {
                let dy = ry + row_h;
                unsafe {
                    dc.DrawLine(
                        Vector2 { X: 62.0, Y: dy },
                        Vector2 {
                            X: lw - 18.0,
                            Y: dy,
                        },
                        &div_b,
                        0.85,
                        None,
                    );
                }
            }
        }

        // Soft rounded-square tinted icon badge (`34 × 34 DIP`, `r = 10`).
        let badge_sz = 34.0_f32;
        let bx = 18.0_f32;
        let by = ry + (row_h - badge_sz) * 0.5;
        let badge_rect = Rect::new(bx, by, badge_sz, badge_sz);
        let badge_alpha = if is_hov { 46 } else { 30 };
        let badge_fill = make_brush(dc, Rgba::new(accent.r, accent.g, accent.b, badge_alpha))?;
        let badge_rim = make_brush(
            dc,
            Rgba::new(accent.r, accent.g, accent.b, if is_hov { 76 } else { 40 }),
        )?;
        fill_rr(dc, badge_rect, 10.0, &badge_fill);
        stroke_rr(dc, badge_rect, 10.0, &badge_rim, 0.75);

        let ic_x = bx + badge_sz * 0.5;
        let ic_y = by + badge_sz * 0.5;
        match wid {
            "screenshot" => {
                bar_icons::draw_focus_capture_icon(
                    dc,
                    factory,
                    ic_x,
                    ic_y,
                    17.5,
                    accent,
                    if is_hov { 1.0 } else { 0.0 },
                    false,
                    0.0,
                    1.0,
                )?;
            }
            "clipboard" => {
                clipboard_icons::draw_clipboard_bar_icon(
                    dc,
                    factory,
                    ic_x,
                    ic_y,
                    18.0,
                    accent,
                    accent,
                    bundle.clipboard.pinned_count() > 0,
                    is_hov,
                )?;
            }
            "notes" => {
                bar_icons::draw_quick_memo_icon(
                    dc,
                    factory,
                    ic_x,
                    ic_y,
                    17.5,
                    accent,
                    if is_hov { 1.0 } else { 0.0 },
                    true,
                    false,
                    0.0,
                )?;
            }
            "timer" => {
                if st == TimerStatus::Idle {
                    timer_icons::draw_stopwatch_icon(dc, factory, ic_x, ic_y, 18.0, accent)?;
                } else {
                    let frac = bundle.timer.progress_ratio(now_ms).clamp(0.0, 1.0);
                    let trk_b = make_brush(dc, Rgba::new(255, 255, 255, 42))?;
                    unsafe {
                        dc.DrawEllipse(
                            &D2D1_ELLIPSE {
                                point: Vector2 { X: ic_x, Y: ic_y },
                                radiusX: 8.5,
                                radiusY: 8.5,
                            },
                            &trk_b,
                            2.1,
                            None,
                        );
                    }
                    if frac > 0.015 {
                        timer_icons::draw_true_arc(
                            dc,
                            factory,
                            ic_x,
                            ic_y,
                            8.5,
                            -std::f32::consts::FRAC_PI_2,
                            frac * std::f32::consts::TAU,
                            2.1,
                            accent,
                        )?;
                    }
                    if st == TimerStatus::Running && bundle.timer.phase != TimerPhase::Focus {
                        bar_icons::draw_coffee_cup_mini(dc, factory, ic_x, ic_y, 8.2, accent)?;
                    }
                }
            }
            _ => {}
        }

        // Row title + live subtitle
        let tx = 64.0_f32;
        text.draw_text(
            dc,
            title,
            D2D_RECT_F {
                left: tx,
                top: ry + row_h * 0.5 - 16.0,
                right: lw - 34.0,
                bottom: ry + row_h * 0.5 + 2.0,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY + 1.0,
                semibold: true,
                centered: false,
            },
        )?;
        text.draw_text(
            dc,
            &sub,
            D2D_RECT_F {
                left: tx,
                top: ry + row_h * 0.5 + 1.5,
                right: lw - 34.0,
                bottom: ry + row_h * 0.5 + 17.5,
            },
            &dim,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION + 0.25,
                semibold: false,
                centered: false,
            },
        )?;

        // Crisp right chevron `›` that nudges +2.5 DIP on hover
        let chev_x = lw - 21.0 + if is_hov { 2.5 } else { 0.0 };
        let chev_y = ry + row_h * 0.5;
        let chev_b = make_brush(
            dc,
            if is_hov {
                tok.fg
            } else {
                Rgba::new(tok.fg_muted.r, tok.fg_muted.g, tok.fg_muted.b, 175)
            },
        )?;
        unsafe {
            dc.DrawLine(
                Vector2 {
                    X: chev_x - 3.0,
                    Y: chev_y - 4.5,
                },
                Vector2 {
                    X: chev_x + 1.5,
                    Y: chev_y,
                },
                &chev_b,
                1.35,
                rss.as_ref(),
            );
            dc.DrawLine(
                Vector2 {
                    X: chev_x + 1.5,
                    Y: chev_y,
                },
                Vector2 {
                    X: chev_x - 3.0,
                    Y: chev_y + 4.5,
                },
                &chev_b,
                1.35,
                rss.as_ref(),
            );
        }

        hits.push(WidgetHit {
            rect: row_rect,
            action: WidgetAction::OpenTool(wid),
        });
    }
    Ok(())
}
