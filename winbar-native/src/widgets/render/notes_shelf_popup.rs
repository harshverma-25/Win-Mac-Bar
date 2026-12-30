//! **Quick Notes & File Hold Shelf** split-hub popup renderer.

use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_notes(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    text: &mut TextRenderer,
    lw: f32,
    lh: f32,
    notes: &NotesState,
    shelf: &ShelfState,
    hovered: Option<WidgetAction>,
    copied_toast: bool,
    tok: &SemanticTokens,
    hits: &mut Vec<WidgetHit>,
) -> Result<()> {
    use super::clipboard_icons::{
        draw_copy_mini_icon, draw_shelf_file_icon, draw_trash_icon, draw_upload_drop_icon,
    };
    use crate::widgets::shelf::format_file_size;

    let fg = as_brush(&make_brush(dc, tok.fg)?)?;
    let muted = as_brush(&make_brush(dc, tok.fg_muted)?)?;
    let pad = 14.0;
    let split_x = 344.0; // Left: 344 DIP Notes | Right: 256 DIP File Hold Shelf (total 600 DIP)
    let left_w = split_x - pad - 10.0;
    let right_x = split_x + 12.0;
    let right_w = lw - right_x - pad;

    // Vertical hairline divider between Notes & File Shelf.
    let div_b = make_brush(dc, tok.divider)?;
    unsafe {
        dc.DrawLine(
            Vector2 {
                X: split_x,
                Y: 14.0,
            },
            Vector2 {
                X: split_x,
                Y: lh - 14.0,
            },
            &div_b,
            1.0,
            None,
        );
    }

    // ─────────────────── LEFT SIDE: SAVED MULTI-NOTES ───────────────────
    text.draw_text(
        dc,
        "Notes",
        D2D_RECT_F {
            left: pad,
            top: 12.0,
            right: pad + 72.0,
            bottom: 34.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 1.0,
            semibold: true,
            centered: false,
        },
    )?;

    // Header actions: [+ New] [Copy] [Del/Del?]
    let del_confirming = notes.confirm_delete_id == Some(notes.active_id);
    let del_w = if del_confirming { 40.0 } else { 24.0 };
    let del_r = Rect::new(pad + left_w - del_w, 11.0, del_w, 24.0);
    let copy_r = Rect::new(del_r.x - 28.0, 11.0, 24.0, 24.0);
    let new_r = Rect::new(copy_r.x - 52.0, 11.0, 48.0, 24.0);

    let new_hov = hovered == Some(WidgetAction::NoteNew);
    let nb = make_brush(
        dc,
        if new_hov {
            Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 85)
        } else {
            tok.control_bg
        },
    )?;
    fill_rr(dc, new_r, 8.0, &nb);
    text.draw_text(
        dc,
        "+ New",
        D2D_RECT_F {
            left: new_r.x,
            top: new_r.y,
            right: new_r.right(),
            bottom: new_r.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_CAPTION - 0.5,
            semibold: true,
            centered: true,
        },
    )?;
    hits.push(WidgetHit {
        rect: new_r,
        action: WidgetAction::NoteNew,
    });

    let copy_hov = hovered == Some(WidgetAction::NoteCopy);
    if copy_hov {
        let cb = make_brush(dc, tok.control_hover)?;
        fill_rr(dc, copy_r, 8.0, &cb);
    }
    draw_copy_mini_icon(
        dc,
        copy_r.x + 12.0,
        copy_r.y + 12.0,
        13.5,
        if copied_toast || copy_hov {
            tok.accent
        } else {
            tok.fg_muted
        },
    )?;
    hits.push(WidgetHit {
        rect: copy_r,
        action: WidgetAction::NoteCopy,
    });

    let del_act = WidgetAction::NoteDelete(notes.active_id);
    let del_hov = hovered == Some(del_act);
    if del_confirming || del_hov {
        let db = make_brush(
            dc,
            if del_confirming {
                Rgba::new(0xF8, 0x71, 0x71, 228)
            } else {
                tok.control_hover
            },
        )?;
        fill_rr(dc, del_r, 8.0, &db);
    }
    if del_confirming {
        let wb = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
        text.draw_text(
            dc,
            "Del?",
            D2D_RECT_F {
                left: del_r.x,
                top: del_r.y,
                right: del_r.right(),
                bottom: del_r.bottom(),
            },
            &wb,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 1.0,
                semibold: true,
                centered: true,
            },
        )?;
    } else {
        draw_trash_icon(
            dc,
            del_r.x + 12.0,
            del_r.y + 12.0,
            12.5,
            if del_hov {
                Rgba::new(0xF8, 0x71, 0x71, 255)
            } else {
                tok.fg_muted
            },
        )?;
    }
    hits.push(WidgetHit {
        rect: del_r,
        action: del_act,
    });

    // Horizontal saved-note pill tabs strip (windowed around active_id so all notes remain reachable).
    let tab_y = 42.0;
    let mut tx = pad;
    let tab_max_x = pad + left_w;
    let active_idx = notes
        .notes
        .iter()
        .position(|n| n.id == notes.active_id)
        .unwrap_or(0);
    let tab_start = active_idx.saturating_sub(2);
    for note in notes.notes.iter().skip(tab_start).take(5) {
        let title = note.tab_title();
        let tw = (title.chars().count() as f32 * 6.0 + 18.0).clamp(48.0, 96.0);
        if tx + tw > tab_max_x {
            break;
        }
        let tr = Rect::new(tx, tab_y, tw, 24.0);
        let act = WidgetAction::NoteSelect(note.id);
        let selected = note.id == notes.active_id;
        let hov = hovered == Some(act);
        let tb = make_brush(
            dc,
            if selected {
                Rgba::new(
                    tok.accent.r,
                    tok.accent.g,
                    tok.accent.b,
                    if tok.is_dark { 62 } else { 42 },
                )
            } else if hov {
                tok.control_hover
            } else {
                tok.control_bg
            },
        )?;
        fill_rr(dc, tr, 12.0, &tb);
        if selected {
            let tbd = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 130))?;
            stroke_rr(dc, tr, 12.0, &tbd, 0.85);
        }
        text.draw_text(
            dc,
            &title,
            D2D_RECT_F {
                left: tr.x + 6.0,
                top: tr.y,
                right: tr.right() - 6.0,
                bottom: tr.bottom(),
            },
            if selected || hov { &fg } else { &muted },
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
                semibold: selected,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: tr,
            action: act,
        });
        tx += tw + 6.0;
    }

    // Main scratchpad frosted glass card rendered directly in Direct2D
    // (crisp high-contrast wrapped text, placeholder, and subtle caret — no GDI child box!).
    let card = Rect::new(pad, 74.0, left_w, lh - 102.0);
    let card_bg = make_brush(
        dc,
        if tok.is_dark {
            Rgba::new(255, 255, 255, 16)
        } else {
            Rgba::new(255, 255, 255, 210)
        },
    )?;
    let card_rim = make_brush(
        dc,
        Rgba::new(
            tok.accent.r,
            tok.accent.g,
            tok.accent.b,
            if tok.is_dark { 110 } else { 95 },
        ),
    )?;
    fill_rr(dc, card, 14.0, &card_bg);
    stroke_rr(dc, card, 14.0, &card_rim, 1.0);

    let inner = D2D_RECT_F {
        left: card.x + 14.0,
        top: card.y + 12.0,
        right: card.right() - 14.0,
        bottom: card.bottom() - 12.0,
    };
    let note_style = TextStyle {
        family: DEFAULT_FONT_FAMILY,
        size_dip: 13.0,
        semibold: false,
        centered: false,
    };
    if notes.text.is_empty() {
        let ph_rect = D2D_RECT_F {
            left: inner.left,
            top: inner.top,
            right: inner.right,
            bottom: inner.top + 20.0,
        };
        text.draw_text(
            dc,
            "Start typing your note… (auto-saved)",
            ph_rect,
            &muted,
            note_style,
        )?;
        let caret_b = make_brush(dc, tok.accent)?;
        fill_rr(
            dc,
            Rect::new(inner.left, inner.top + 2.0, 1.8, 16.0),
            0.9,
            &caret_b,
        );
    } else {
        unsafe {
            dc.PushAxisAlignedClip(
                &inner,
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }
        let max_w = (inner.right - inner.left).max(40.0);
        let line_h = 19.0_f32;
        let max_lines = (((inner.bottom - inner.top) / line_h).floor() as usize).max(1);
        let mut lines: Vec<String> = Vec::new();
        for para in notes.text.split('\n') {
            if para.is_empty() {
                lines.push(String::new());
                continue;
            }
            let mut cur = String::new();
            for word in para.split_whitespace() {
                let candidate = if cur.is_empty() {
                    word.to_owned()
                } else {
                    format!("{cur} {word}")
                };
                if text.measure_width(&candidate, note_style) <= max_w || cur.is_empty() {
                    cur = candidate;
                } else {
                    lines.push(cur);
                    cur = word.to_owned();
                }
            }
            if !cur.is_empty() {
                lines.push(cur);
            }
        }
        // Keep the latest lines visible when typing a long note!
        let start_idx = lines.len().saturating_sub(max_lines);
        let visible = &lines[start_idx..];
        for (li, line) in visible.iter().enumerate() {
            let ly = inner.top + li as f32 * line_h;
            text.draw_text(
                dc,
                line,
                D2D_RECT_F {
                    left: inner.left,
                    top: ly,
                    right: inner.right,
                    bottom: ly + line_h,
                },
                &fg,
                note_style,
            )?;
        }
        // Subtle accent caret at the end of the last visible line.
        let (caret_x, caret_y) = if notes.text.ends_with('\n') {
            (
                inner.left,
                inner.top + (visible.len().min(max_lines.saturating_sub(1))) as f32 * line_h,
            )
        } else {
            let last_i = visible.len().saturating_sub(1);
            let last_line = visible.last().map(String::as_str).unwrap_or("");
            let tw = text.measure_width(last_line, note_style);
            (
                (inner.left + tw + 1.5).min(inner.right - 2.0),
                inner.top + last_i as f32 * line_h,
            )
        };
        let caret_b = make_brush(dc, tok.accent)?;
        fill_rr(
            dc,
            Rect::new(caret_x, caret_y + 2.0, 1.8, 16.0),
            0.9,
            &caret_b,
        );
        unsafe {
            dc.PopAxisAlignedClip();
        }
    }

    // Quiet left footer: status + note count + word count.
    let err_b = as_brush(&make_brush(dc, tok.status_err)?)?;
    let (status_lbl, status_brush) = if notes.last_error.is_some() {
        ("Error", &err_b)
    } else if copied_toast {
        ("Copied!", &fg)
    } else if notes.dirty {
        ("Saving…", &muted)
    } else {
        ("Saved", &muted)
    };
    let n_count = notes.notes.len();
    let w_count = notes.active_note().map(|n| n.word_count()).unwrap_or(0);
    text.draw_text(
        dc,
        &format!(
            "{status_lbl} · {n_count} {}",
            if n_count == 1 { "note" } else { "notes" }
        ),
        D2D_RECT_F {
            left: pad + 2.0,
            top: lh - 22.0,
            right: pad + 180.0,
            bottom: lh - 6.0,
        },
        status_brush,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.5,
            semibold: copied_toast,
            centered: false,
        },
    )?;
    text.draw_text(
        dc,
        &format!("{w_count} words"),
        D2D_RECT_F {
            left: pad + left_w - 86.0,
            top: lh - 22.0,
            right: pad + left_w - 2.0,
            bottom: lh - 6.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.5,
            semibold: false,
            centered: false,
        },
    )?;

    // ─────────────────── RIGHT SIDE: FILE HOLD / DROP SHELF ───────────────────
    text.draw_text(
        dc,
        "File Shelf",
        D2D_RECT_F {
            left: right_x,
            top: 12.0,
            right: right_x + 110.0,
            bottom: 34.0,
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: FONT_SUBHEAD + 1.0,
            semibold: true,
            centered: false,
        },
    )?;

    // Header actions: [+] Add File, [Clear/Clear?]
    let clr_w = if shelf.confirm_clear { 46.0 } else { 24.0 };
    let clr_r = Rect::new(right_x + right_w - clr_w, 11.0, clr_w, 24.0);
    let add_r = Rect::new(clr_r.x - 28.0, 11.0, 24.0, 24.0);
    let add_hov = hovered == Some(WidgetAction::ShelfAddFile);
    let ab = make_brush(
        dc,
        if add_hov {
            Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 85)
        } else {
            tok.control_bg
        },
    )?;
    fill_rr(dc, add_r, 8.0, &ab);
    text.draw_text(
        dc,
        "+",
        D2D_RECT_F {
            left: add_r.x,
            top: add_r.y - 1.0,
            right: add_r.right(),
            bottom: add_r.bottom(),
        },
        &fg,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 14.0,
            semibold: true,
            centered: true,
        },
    )?;
    hits.push(WidgetHit {
        rect: add_r,
        action: WidgetAction::ShelfAddFile,
    });

    if !shelf.items.is_empty() {
        let clr_hov = hovered == Some(WidgetAction::ShelfClear);
        if shelf.confirm_clear || clr_hov {
            let cb = make_brush(
                dc,
                if shelf.confirm_clear {
                    Rgba::new(0xF8, 0x71, 0x71, 228)
                } else {
                    tok.control_hover
                },
            )?;
            fill_rr(dc, clr_r, 8.0, &cb);
        }
        if shelf.confirm_clear {
            let wb = as_brush(&make_brush(dc, Rgba::new(255, 255, 255, 255))?)?;
            text.draw_text(
                dc,
                "Clear?",
                D2D_RECT_F {
                    left: clr_r.x,
                    top: clr_r.y,
                    right: clr_r.right(),
                    bottom: clr_r.bottom(),
                },
                &wb,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 1.0,
                    semibold: true,
                    centered: true,
                },
            )?;
        } else {
            draw_trash_icon(
                dc,
                clr_r.x + 12.0,
                clr_r.y + 12.0,
                12.5,
                if clr_hov {
                    Rgba::new(0xF8, 0x71, 0x71, 255)
                } else {
                    tok.fg_muted
                },
            )?;
        }
        hits.push(WidgetHit {
            rect: clr_r,
            action: WidgetAction::ShelfClear,
        });
    }

    // Shelf held-file cards + drop zone!
    let shelf_top = 42.0;
    let shelf_bottom = lh - 28.0;
    let mut sy = shelf_top;

    if shelf.items.is_empty() {
        let dz = Rect::new(right_x, shelf_top, right_w, shelf_bottom - shelf_top);
        let dz_bg = make_brush(
            dc,
            if tok.is_dark {
                Rgba::new(255, 255, 255, 10)
            } else {
                Rgba::new(0, 0, 0, 6)
            },
        )?;
        let dz_bd = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 110))?;
        fill_rr(dc, dz, 14.0, &dz_bg);
        stroke_rr(dc, dz, 14.0, &dz_bd, 1.25);
        draw_upload_drop_icon(
            dc,
            factory,
            dz.x + dz.w * 0.5,
            dz.y + dz.h * 0.40,
            34.0,
            tok.accent,
        )?;
        text.draw_text(
            dc,
            "Drop files here to hold",
            D2D_RECT_F {
                left: dz.x + 10.0,
                top: dz.y + dz.h * 0.54,
                right: dz.right() - 10.0,
                bottom: dz.y + dz.h * 0.66,
            },
            &fg,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_BODY - 0.5,
                semibold: true,
                centered: true,
            },
        )?;
        text.draw_text(
            dc,
            "Drag out anytime to\nWhatsApp, Discord, Explorer",
            D2D_RECT_F {
                left: dz.x + 10.0,
                top: dz.y + dz.h * 0.66,
                right: dz.right() - 10.0,
                bottom: dz.y + dz.h * 0.85,
            },
            &muted,
            TextStyle {
                family: DEFAULT_FONT_FAMILY,
                size_dip: FONT_CAPTION - 0.5,
                semibold: false,
                centered: true,
            },
        )?;
        hits.push(WidgetHit {
            rect: dz,
            action: WidgetAction::ShelfAddFile,
        });
    } else {
        let max_slots = ((shelf_bottom - shelf_top) / 56.0).floor().max(1.0) as usize;
        let skip_n = ((shelf.scroll_y / 56.0).floor().max(0.0) as usize)
            .min(shelf.items.len().saturating_sub(1));
        for item in shelf.items.iter().skip(skip_n).take(max_slots) {
            if sy + 52.0 > shelf_bottom {
                break;
            }
            let cr = Rect::new(right_x, sy, right_w, 50.0);
            let open_act = WidgetAction::ShelfOpen(item.id);
            let rem_act = WidgetAction::ShelfRemove(item.id);
            let is_hov = hovered == Some(open_act) || hovered == Some(rem_act);
            let exists = item.exists();
            let cbg = make_brush(
                dc,
                if !exists {
                    Rgba::new(0xF8, 0x71, 0x71, 24)
                } else if is_hov {
                    if tok.is_dark {
                        Rgba::new(255, 255, 255, 26)
                    } else {
                        Rgba::new(0, 0, 0, 16)
                    }
                } else if tok.is_dark {
                    Rgba::new(255, 255, 255, 14)
                } else {
                    Rgba::new(0, 0, 0, 9)
                },
            )?;
            let cbd = make_brush(
                dc,
                if is_hov {
                    Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 130)
                } else {
                    tok.border_subtle
                },
            )?;
            fill_rr(dc, cr, 10.0, &cbg);
            stroke_rr(dc, cr, 10.0, &cbd, 0.85);

            // Real image preview thumbnail or crisp colored file-type badge.
            let ic_cx = cr.x + 24.0;
            let ic_cy = cr.y + cr.h * 0.5;
            let mut drew_thumb = false;
            if exists
                && item.is_previewable_image()
                && let Ok(bytes) = std::fs::read(&item.path)
            {
                let arc: std::sync::Arc<[u8]> = std::sync::Arc::from(bytes);
                let key = format!("shelf_{}", item.id);
                if let Some(bmp) = crate::media::art::get_or_decode_bitmap(dc, &key, &arc) {
                    crate::media::art::draw_rounded_bitmap(
                        dc,
                        &bmp,
                        Rect::new(cr.x + 9.0, cr.y + 10.0, 30.0, 30.0),
                        6.0,
                    );
                    drew_thumb = true;
                }
            }
            if !drew_thumb {
                draw_shelf_file_icon(dc, factory, ic_cx, ic_cy, 30.0, item.kind())?;
            }

            let disp_name = crate::ui::layout::elide_text(&item.name, 20);
            text.draw_text(
                dc,
                &disp_name,
                D2D_RECT_F {
                    left: cr.x + 46.0,
                    top: cr.y + 8.0,
                    right: cr.right() - 26.0,
                    bottom: cr.y + 27.0,
                },
                &fg,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION + 0.5,
                    semibold: true,
                    centered: false,
                },
            )?;
            let sub = if !exists {
                "File moved or missing".to_owned()
            } else if is_hov {
                "Drag out to share".to_owned()
            } else if item.is_dir {
                "Folder · Drag out".to_owned()
            } else {
                format!("{} · Drag out", format_file_size(item.size_bytes))
            };
            text.draw_text(
                dc,
                &sub,
                D2D_RECT_F {
                    left: cr.x + 46.0,
                    top: cr.y + 26.0,
                    right: cr.right() - 26.0,
                    bottom: cr.y + 42.0,
                },
                if !exists { &err_b } else { &muted },
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: 9.5,
                    semibold: is_hov && exists,
                    centered: false,
                },
            )?;

            // Remove (×) button removes from shelf ONLY — never deletes real file!
            let rem_r = Rect::new(cr.right() - 23.0, cr.y + 15.0, 18.0, 20.0);
            let rb = make_brush(
                dc,
                if hovered == Some(rem_act) {
                    Rgba::new(0xF8, 0x71, 0x71, 240)
                } else {
                    tok.fg_muted
                },
            )?;
            unsafe {
                dc.DrawLine(
                    Vector2 {
                        X: rem_r.x + 5.0,
                        Y: rem_r.y + 6.0,
                    },
                    Vector2 {
                        X: rem_r.x + 13.0,
                        Y: rem_r.y + 14.0,
                    },
                    &rb,
                    1.35,
                    None,
                );
                dc.DrawLine(
                    Vector2 {
                        X: rem_r.x + 13.0,
                        Y: rem_r.y + 6.0,
                    },
                    Vector2 {
                        X: rem_r.x + 5.0,
                        Y: rem_r.y + 14.0,
                    },
                    &rb,
                    1.35,
                    None,
                );
            }
            hits.push(WidgetHit {
                rect: rem_r,
                action: rem_act,
            });
            hits.push(WidgetHit {
                rect: cr,
                action: open_act,
            });
            sy += 56.0;
        }

        // Compact persistent drop strip below held items so you can keep dropping more!
        if sy + 36.0 <= shelf_bottom {
            let dz = Rect::new(right_x, sy, right_w, (shelf_bottom - sy).max(36.0));
            let dz_bg = make_brush(
                dc,
                if tok.is_dark {
                    Rgba::new(255, 255, 255, 8)
                } else {
                    Rgba::new(0, 0, 0, 5)
                },
            )?;
            let dz_bd = make_brush(dc, Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 85))?;
            fill_rr(dc, dz, 10.0, &dz_bg);
            stroke_rr(dc, dz, 10.0, &dz_bd, 1.0);
            text.draw_text(
                dc,
                "Drop more files here",
                D2D_RECT_F {
                    left: dz.x + 8.0,
                    top: dz.y,
                    right: dz.right() - 8.0,
                    bottom: dz.bottom(),
                },
                &muted,
                TextStyle {
                    family: DEFAULT_FONT_FAMILY,
                    size_dip: FONT_CAPTION - 0.5,
                    semibold: false,
                    centered: true,
                },
            )?;
            hits.push(WidgetHit {
                rect: dz,
                action: WidgetAction::ShelfAddFile,
            });
        }
    }

    // Quiet right footer.
    let held_n = shelf.items.len();
    text.draw_text(
        dc,
        &format!("{held_n} held · Saved locally"),
        D2D_RECT_F {
            left: right_x + 2.0,
            top: lh - 22.0,
            right: right_x + right_w,
            bottom: lh - 6.0,
        },
        &muted,
        TextStyle {
            family: DEFAULT_FONT_FAMILY,
            size_dip: 9.5,
            semibold: false,
            centered: false,
        },
    )?;

    Ok(())
}
