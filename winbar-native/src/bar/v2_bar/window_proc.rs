pub(super) use super::popup_wndproc::{edit_subclass_proc, popup_wnd_proc};
pub use super::startup::run_winbar;
use super::*;

pub(super) unsafe extern "system" fn bar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut UnifiedBarState;
    if !ptr.is_null() {
        let st = unsafe { &mut *ptr };
        match msg {
            WM_ERASEBKGND => {
                return LRESULT(1);
            }
            WM_APP_RUNTIME_UPDATE => {
                if st.runtime.drain_updates() {
                    if st.runtime.stats_seq != st.last_stats_seq {
                        st.last_stats_seq = st.runtime.stats_seq;
                        if let Some(s) = st.runtime.stats.ok_ref() {
                            st.widget_sys_history.push_sample(s.clone());
                            st.sys_stats_ui.anim.seed_if_zero(
                                s.cpu_pct as f32,
                                s.ram_pct as f32,
                                s.gpu_pct.unwrap_or(0) as f32,
                                s.disk_active_pct.unwrap_or(0) as f32,
                            );
                        }
                        st.sys_stats_ui.anim.on_new_sample();
                    }
                    if st.runtime.bt_connected_count > st.last_bt_connected_count {
                        st.cc_state.anim.trigger_bt_connected_burst();
                    }
                    st.last_bt_connected_count = st.runtime.bt_connected_count;
                    st.cc_state.bt_connected_count = st.runtime.bt_connected_count;
                    st.sync_media_spin_timer();
                    st.sync_stats_anim_timer();
                    st.sync_cc_anim_timer();
                    if let Some(a) = st.runtime.audio.ok_ref() {
                        let cur = (a.volume_pct, a.muted);
                        if st.last_audio_state.is_some() && st.last_audio_state != Some(cur) {
                            st.bar_anim.trigger_volume_pop();
                        }
                        st.last_audio_state = Some(cur);
                    }
                    st.sync_bar_anim_timer();
                    let _ = st.render_bar();
                    if st.popups.active_widget() == Some("control_center") {
                        // Guard active slider drags & connecting transitions against rubber-banding!
                        let slider_locked = st.cc_dragging.is_some()
                            || st
                                .cc_state
                                .slider_settle_until
                                .is_some_and(|t| std::time::Instant::now() < t);
                        if st.cc_state.connecting_wifi_ssid.is_none() {
                            st.cc_state.wifi = st.runtime.wifi.clone();
                        }
                        st.cc_state.wifi_radio = st.runtime.wifi_radio.clone();
                        st.cc_state.bt_radio = st.runtime.bt_radio.clone();
                        if !slider_locked {
                            st.cc_state.audio = st.runtime.audio.clone();
                            st.cc_state.brightness = st.runtime.brightness.clone();
                        }
                        st.cc_state.battery = st.runtime.battery.clone();
                        st.cc_state.media =
                            ServiceOutcome::Success(st.runtime.media.snapshot.clone());
                        let _ = st.render_cc_popup();
                    } else if st.popups.active_widget() == Some("sys_stats") {
                        let _ = st.render_widget_for("sys_stats");
                    }
                }
                return LRESULT(0);
            }
            WM_APP_POPUP_DROPFILES => {
                if wparam.0 != 0 {
                    let paths = unsafe { Box::from_raw(wparam.0 as *mut Vec<String>) };
                    for p in *paths {
                        st.widget_shelf.add_path(std::path::Path::new(&p));
                    }
                    st.save_shelf_async();
                    if st.popups.active_widget() == Some("notes") {
                        let _ = st.render_widget_for("notes");
                    }
                }
                return LRESULT(0);
            }
            WM_APP_WEATHER_UPDATE => {
                if st.drain_widget_events()
                    && st.popups.active_widget() == Some("weather")
                {
                    let _ = st.render_widget_for("weather");
                }
                return LRESULT(0);
            }
            WM_APP_BAR_UPDATE_EVENT => {
                st.drain_bar_update_events();
                return LRESULT(0);
            }
            WM_APP_WIDGET_UPDATE => {
                if st.drain_widget_events()
                    && let Some(active) = st.popups.active_widget().map(str::to_owned)
                {
                    if active == "search" {
                        let _ = st.render_spotlight_popup();
                    } else {
                        let _ = st.render_widget_for(&active);
                    }
                }
                return LRESULT(0);
            }
            WM_APP_CC_UPDATE => {
                if st.drain_cc_events() && st.popups.active_widget() == Some("control_center") {
                    let _ = st.render_cc_popup();
                }
                return LRESULT(0);
            }
            WM_APP_MEDIA_UPDATE => {
                if st.drain_media_events() {
                    let _ = st.render_bar();
                    if st.popups.active_widget() == Some("media") {
                        let _ = st.render_media_popup();
                    } else if st.popups.active_widget() == Some("control_center") {
                        st.cc_state.media =
                            ServiceOutcome::Success(st.runtime.media.snapshot.clone());
                        let _ = st.render_cc_popup();
                    }
                }
                return LRESULT(0);
            }
            WM_APP_SPOTLIGHT_UPDATE => {
                if st.drain_spot_events() && st.popups.active_widget() == Some("search") {
                    let _ = st.render_spotlight_popup();
                }
                return LRESULT(0);
            }
            WM_APP_SPOTLIGHT_QUERY => {
                let from_spot = st.spot_edit_hwnd.is_some_and(|e| e.0 as isize == lparam.0);
                let from_media = st.media_edit_hwnd.is_some_and(|e| e.0 as isize == lparam.0);
                if from_spot && st.popups.active_widget() == Some("search") {
                    let q = st.read_spot_edit_text();
                    st.run_spot_query(q);
                    let _ = st.render_spotlight_popup();
                } else if from_media && st.popups.active_widget() == Some("media") {
                    let q = st.read_media_edit_text();
                    if st.runtime.media.search_query != q {
                        st.runtime.media.search_query = q;
                        st.invalidate_media_search();
                    }
                    if st.runtime.media.active_tab == MediaTab::Local {
                        let _ = st.render_media_popup();
                    }
                }
                return LRESULT(0);
            }
            WM_HOTKEY if wparam.0 as i32 == HOTKEY_SPOTLIGHT_ID => {
                if st.popups.active_widget() == Some("search") {
                    st.begin_spot_close();
                } else {
                    let anchor = Rect::new(0.0, 0.0, 0.0, 0.0);
                    let _ = st.toggle_popup_for("search", anchor);
                }
                return LRESULT(0);
            }
            WM_APP_POPUP_MOVE => {
                let scale = st.dpi.max(96) as f32 / 96.0;
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
                match st.popups.active_widget() {
                    Some("control_center") => {
                        if let Some((act, rect)) = st.cc_dragging {
                            st.apply_cc_slider_drag(act, rect, x);
                        } else {
                            let next = st
                                .cc_hits
                                .iter()
                                .find(|h| h.rect.contains(x, y))
                                .map(|h| h.action);
                            if next != st.cc_hovered {
                                st.cc_hovered = next;
                                let _ = st.render_cc_popup();
                            }
                        }
                    }
                    Some("search") => {
                        let mut next_row = None;
                        let mut next_ctrl = 0u8;
                        for h in &st.spot_hits {
                            if h.rect.contains(x, y) {
                                match h.kind {
                                    SpotlightHitKind::SelectRow(idx) => next_row = Some(idx),
                                    SpotlightHitKind::ClearQuery => next_ctrl = 1,
                                    SpotlightHitKind::ClearRecents => next_ctrl = 2,
                                    SpotlightHitKind::ActivateSelected => next_ctrl = 3,
                                    SpotlightHitKind::RevealSelected => next_ctrl = 4,
                                }
                                break;
                            }
                        }
                        if next_row != st.spot_state.hovered_row
                            || next_ctrl != st.spot_state.hovered_control
                        {
                            st.spot_state.hovered_row = next_row;
                            st.spot_state.hovered_control = next_ctrl;
                            let _ = st.render_spotlight_popup();
                        }
                    }
                    Some("media") => {
                        if let Some((act, rect)) = st.media_dragging {
                            st.media_cursor = crate::ui::CursorKind::Hand;
                            st.apply_media_slider_drag(act, rect, x);
                        } else {
                            let hit = st.media_hits.iter().find(|h| h.rect.contains(x, y)).copied();
                            let next = hit.map(|h| h.action);
                            st.media_cursor = hit
                                .map(|h| h.cursor)
                                .unwrap_or(crate::ui::CursorKind::Arrow);
                            let next_seek_hover = hit.and_then(|h| {
                                if h.action == MediaAction::Seek {
                                    Some(((x - h.rect.x) / h.rect.w.max(1.0)).clamp(0.0, 1.0))
                                } else {
                                    None
                                }
                            });
                            let seek_diff = match (st.runtime.media.seek_hover_ratio, next_seek_hover)
                            {
                                (Some(a), Some(b)) => (a - b).abs() > 0.008,
                                (None, None) => false,
                                _ => true,
                            };
                            if next != st.media_hovered || seek_diff {
                                st.media_hovered = next;
                                st.runtime.media.seek_hover_ratio = next_seek_hover;
                                let _ = st.render_media_popup();
                            }
                        }
                    }
                    Some("clock") => {
                        let hit = st
                            .widget_hits
                            .iter()
                            .find(|h| h.rect.contains(x, y))
                            .copied();
                        let next_act = hit.map(|h| h.action);
                        let next_cell = hit.and_then(|h| match h.action {
                            WidgetAction::CalendarSelectDay(_) => st
                                .widget_hits
                                .iter()
                                .filter(|wh| matches!(wh.action, WidgetAction::CalendarSelectDay(_)))
                                .position(|wh| wh.rect.contains(x, y)),
                            _ => None,
                        });
                        st.clock_cursor = if next_act.is_some() {
                            crate::ui::CursorKind::Hand
                        } else {
                            crate::ui::CursorKind::Arrow
                        };
                        if next_act != st.clock_ui.hovered_action
                            || next_cell != st.clock_ui.hovered_cell
                        {
                            st.clock_ui.hovered_action = next_act;
                            st.clock_ui.hovered_cell = next_cell;
                            st.sync_clock_anim_timer();
                            let _ = st.render_widget_for("clock");
                        }
                    }
                    Some("sys_stats") => {
                        let next_act = st
                            .widget_hits
                            .iter()
                            .find(|h| h.rect.contains(x, y))
                            .map(|h| h.action);
                        st.sys_stats_cursor = if next_act.is_some() {
                            crate::ui::CursorKind::Hand
                        } else {
                            crate::ui::CursorKind::Arrow
                        };
                        if next_act != st.sys_stats_ui.hovered_action {
                            st.sys_stats_ui.hovered_action = next_act;
                            let _ = st.render_widget_for("sys_stats");
                        }
                    }
                    Some("screenshot") => {
                        if let Some((idx, sx, sy)) = st.pending_ss_drag {
                            let dx = x - sx;
                            let dy = y - sy;
                            if dx * dx + dy * dy >= 36.0 {
                                st.pending_ss_drag = None;
                                if let Some(path) =
                                    st.screenshot_ui.recent.get(idx).map(|r| r.path.clone())
                                {
                                    st.cc_suspend_dismiss = true;
                                    if let Err(err) =
                                        crate::widgets::screenshot::start_file_drag_drop(
                                            st.bar_hwnd.0 as isize,
                                            &path,
                                        )
                                    {
                                        tracing::warn!(error = %err, "Screenshot drag-and-drop failed");
                                    }
                                    st.cc_suspend_dismiss = false;
                                }
                                return LRESULT(0);
                            }
                        }
                        let next_act = st
                            .widget_hits
                            .iter()
                            .find(|h| h.rect.contains(x, y))
                            .map(|h| h.action);
                        if next_act != st.screenshot_ui.hovered_action {
                            st.screenshot_ui.hovered_action = next_act;
                            let _ = st.render_widget_for("screenshot");
                        }
                    }
                    Some("timer") => {
                        let next_act = st
                            .widget_hits
                            .iter()
                            .find(|h| h.rect.contains(x, y))
                            .map(|h| h.action);
                        if next_act != st.timer_ui.hovered_action {
                            st.timer_ui.hovered_action = next_act;
                            let _ = st.render_widget_for("timer");
                        }
                    }
                    Some("notes") => {
                        if let Some((id, sx, sy)) = st.pending_shelf_drag {
                            let dx = x - sx;
                            let dy = y - sy;
                            if dx * dx + dy * dy >= 36.0 {
                                st.pending_shelf_drag = None;
                                if let Some(path) = st
                                    .widget_shelf
                                    .get(id)
                                    .filter(|i| i.exists())
                                    .map(|i| std::path::PathBuf::from(&i.path))
                                {
                                    st.cc_suspend_dismiss = true;
                                    if let Err(err) =
                                        crate::widgets::screenshot::start_file_drag_drop(
                                            st.bar_hwnd.0 as isize,
                                            &path,
                                        )
                                    {
                                        tracing::warn!(error = %err, "Shelf drag-out failed");
                                    }
                                    st.cc_suspend_dismiss = false;
                                }
                                return LRESULT(0);
                            }
                        }
                        let next_act = st
                            .widget_hits
                            .iter()
                            .find(|h| h.rect.contains(x, y))
                            .map(|h| h.action);
                        if next_act != st.notes_hovered {
                            st.notes_hovered = next_act;
                            let _ = st.render_widget_for("notes");
                        }
                    }
                    Some("user") => {
                        if let Some((id, sx, sy)) = st.pending_clip_drag {
                            let dx = x - sx;
                            let dy = y - sy;
                            if dx * dx + dy * dy >= 36.0 {
                                st.pending_clip_drag = None;
                                st.start_clipboard_entry_drag(id);
                                return LRESULT(0);
                            }
                        }
                        let next_act = st
                            .widget_hits
                            .iter()
                            .rev()
                            .find(|h| h.rect.contains(x, y))
                            .map(|h| h.action);
                        let next_cur =
                            crate::widgets::render::user_popup::home_cursor_for_action(next_act);
                        st.home_cursor = next_cur;
                        if next_act != st.home_hovered {
                            st.home_hovered = next_act;
                            let _ = st.render_widget_for("user");
                        }
                    }
                    Some("tools") => {
                        let next_hov = st
                            .widget_hits
                            .iter()
                            .rev()
                            .find(|h| h.rect.contains(x, y))
                            .and_then(|h| match h.action {
                                WidgetAction::OpenTool(w) => Some(w),
                                _ => None,
                            });
                        if next_hov != st.tools_hovered {
                            st.tools_hovered = next_hov;
                            let _ = st.render_widget_for("tools");
                        }
                    }
                    Some("weather") => {
                        let next_act = st
                            .widget_hits
                            .iter()
                            .find(|h| h.rect.contains(x, y))
                            .map(|h| h.action);
                        if next_act != st.weather_ui.hovered_action {
                            st.weather_ui.hovered_action = next_act;
                            let _ = st.render_widget_for("weather");
                        }
                    }
                    Some("clipboard") => {
                        if let Some((id, sx, sy)) = st.pending_clip_drag {
                            let dx = x - sx;
                            let dy = y - sy;
                            if dx * dx + dy * dy >= 36.0 {
                                st.pending_clip_drag = None;
                                st.start_clipboard_entry_drag(id);
                                return LRESULT(0);
                            }
                        }
                        let next_act = st
                            .widget_hits
                            .iter()
                            .find(|h| h.rect.contains(x, y))
                            .map(|h| h.action);
                        if next_act != st.clipboard_ui.hovered_action {
                            st.clipboard_ui.hovered_action = next_act;
                            let hovered_card = match next_act {
                                Some(
                                    WidgetAction::ClipboardCopyId(id)
                                    | WidgetAction::ClipboardPin(id)
                                    | WidgetAction::ClipboardDelete(id)
                                    | WidgetAction::ClipboardOpenLink(id),
                                ) => Some(id),
                                _ => None,
                            };
                            let mode = st.effective_motion_mode();
                            st.clipboard_ui.anim.step(
                                mode,
                                hovered_card,
                                st.clipboard_ui.search_focused,
                            );
                            st.sync_clip_anim_timer();
                            let _ = st.render_widget_for("clipboard");
                        }
                    }
                    _ => {}
                }
                return LRESULT(0);
            }
            WM_APP_POPUP_DOWN => {
                let scale = st.dpi.max(96) as f32 / 96.0;
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
                match st.popups.active_widget() {
                    Some("control_center") => {
                        if let Some(hit) =
                            st.cc_hits.iter().find(|h| h.rect.contains(x, y)).copied()
                        {
                            st.dispatch_cc_action(hit.action, hit.rect, x);
                        }
                    }
                    Some("media") => {
                        if let Some(hit) = st
                            .media_hits
                            .iter()
                            .find(|h| h.rect.contains(x, y))
                            .copied()
                        {
                            if st.runtime.media.more_menu_open
                                && !matches!(
                                    hit.action,
                                    MediaAction::ToggleMoreMenu
                                        | MediaAction::SetSpeed(_)
                                        | MediaAction::SetSleep(_)
                                )
                            {
                                st.runtime.media.more_menu_open = false;
                            }
                            st.dispatch_media_action(hit.action, hit.rect, x);
                        } else if st.runtime.media.more_menu_open {
                            st.runtime.media.more_menu_open = false;
                            let _ = st.render_media_popup();
                        }
                    }
                    Some("search") => {
                        if let Some(hit) =
                            st.spot_hits.iter().find(|h| h.rect.contains(x, y)).copied()
                        {
                            match hit.kind {
                                SpotlightHitKind::SelectRow(idx) => {
                                    if st.spot_state.selected == idx {
                                        // Clicking the already-selected row launches immediately!
                                        if let Some(item) = st.spot_state.selected_result().cloned() {
                                            st.execute_spot_item(item, false);
                                        }
                                    } else {
                                        let mode = st.effective_motion_mode();
                                        st.spot_state.selected = idx;
                                        st.spot_state.confirm_clear_recents = false;
                                        st.spot_state.anim.set_selection_index(idx, mode);
                                        st.update_spot_preview_meta();
                                        st.sync_spot_anim_timer();
                                        let _ = st.render_spotlight_popup();
                                    }
                                }
                                SpotlightHitKind::ClearQuery => {
                                    st.run_spot_query(String::new());
                                    let _ = st.render_spotlight_popup();
                                }
                                SpotlightHitKind::ClearRecents => {
                                    if st.spot_state.confirm_clear_recents {
                                        st.spot_state.confirm_clear_recents = false;
                                        crate::spotlight::clear_recent_launches(
                                            &st.runtime.data_dir,
                                        );
                                        st.spot_state.recent_launches.clear();
                                        st.spot_state.selected = 0;
                                        st.spot_state.preview_meta = None;
                                    } else {
                                        st.spot_state.confirm_clear_recents = true;
                                    }
                                    let _ = st.render_spotlight_popup();
                                }
                                SpotlightHitKind::ActivateSelected => {
                                    if let Some(item) = st.spot_state.selected_result().cloned() {
                                        st.execute_spot_item(item, false);
                                    }
                                }
                                SpotlightHitKind::RevealSelected => {
                                    if let Some(item) = st.spot_state.selected_result().cloned() {
                                        st.execute_spot_item(item, true);
                                    }
                                }
                            }
                        }
                    }
                    _ => {
                        if let Some(hit) = st
                            .widget_hits
                            .iter()
                            .rev()
                            .find(|h| h.rect.contains(x, y))
                            .copied()
                        {
                            if let WidgetAction::CaptureOpenRecent(idx) = hit.action {
                                // Wait for drag (>=6 DIP) vs click on mouse-up so gallery
                                // screenshots can be dragged directly into WhatsApp/Discord!
                                st.pending_ss_drag = Some((idx, x, y));
                            } else if let WidgetAction::ClipboardCopyId(id)
                            | WidgetAction::HomeCopyClip(id) = hit.action
                            {
                                // Wait for drag (>=6 DIP) vs click on mouse-up so Clipboard &
                                // Home Panel cards drag straight into WhatsApp/Discord/Explorer!
                                st.pending_clip_drag = Some((id, x, y));
                            } else if let WidgetAction::ShelfOpen(id) = hit.action {
                                // Wait for drag (>=6 DIP) vs click so held files drag cleanly
                                // straight out to WhatsApp, Discord, Slack, or Explorer!
                                st.pending_shelf_drag = Some((id, x, y));
                            } else {
                                st.dispatch_widget_action(hit.action);
                            }
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_APP_POPUP_CAPTURE_LOST => {
                st.cc_dragging = None;
                st.media_dragging = None;
                st.finish_media_scrub(false);
                st.cc_state.pressed_action = None;
                st.cc_state.slider_drag_ratio = None;
                st.pending_ss_drag = None;
                st.pending_clip_drag = None;
                st.pending_shelf_drag = None;
                return LRESULT(0);
            }
            WM_APP_POPUP_UP => {
                let was_cc_drag = st.cc_dragging.is_some();
                let was_dragging = was_cc_drag || st.media_dragging.is_some();
                if let Some((act, _)) = st.cc_dragging.take() {
                    // Flush final exact brightness value on release & hold settle guard for 400ms.
                    if act == CcAction::DragBrightness
                        && let Some(pct) = st.cc_state.brightness.ok_ref().copied()
                        && let Ok(bw) = st.runtime.brightness_worker.lock()
                    {
                        st.last_sent_brightness = Some(pct);
                        bw.queue_set(pct);
                    }
                    st.cc_state.slider_drag_ratio = None;
                    st.cc_state.slider_settle_until =
                        Some(std::time::Instant::now() + std::time::Duration::from_millis(400));
                    let _ = st.render_cc_fast();
                }
                if st.media_dragging.take().is_some_and(|(action, _)| action == MediaAction::Seek) {
                    st.finish_media_scrub(true);
                }
                st.cc_state.pressed_action = None;
                if let Some((idx, _, _)) = st.pending_ss_drag.take() {
                    st.dispatch_widget_action(WidgetAction::CaptureOpenRecent(idx));
                }
                if let Some((id, _, _)) = st.pending_clip_drag.take() {
                    if st.popups.active_widget() == Some("user") {
                        st.dispatch_widget_action(WidgetAction::HomeCopyClip(id));
                    } else {
                        st.dispatch_widget_action(WidgetAction::ClipboardCopyId(id));
                    }
                }
                if let Some((id, _, _)) = st.pending_shelf_drag.take() {
                    st.dispatch_widget_action(WidgetAction::ShelfOpen(id));
                }
                if was_dragging {
                    unsafe {
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                    }
                }
                return LRESULT(0);
            }
            WM_APP_POPUP_KEY => {
                if wparam.0 == VK_ESCAPE {
                    if st.popups.active_widget() == Some("control_center") {
                        if st.cc_state.go_back_or_close() {
                            st.begin_close_popup();
                        } else {
                            let _ = st.render_cc_popup();
                        }
                    } else if st.popups.active_widget() == Some("search")
                        && st.spot_state.confirm_clear_recents
                    {
                        st.spot_state.confirm_clear_recents = false;
                        let _ = st.render_spotlight_popup();
                    } else if st.popups.active_widget() == Some("search")
                        && !st.spot_state.query.is_empty()
                    {
                        st.set_spot_edit_text("");
                        st.run_spot_query(String::new());
                        let _ = st.render_spotlight_popup();
                    } else if st.popups.active_widget() == Some("search") {
                        st.begin_spot_close();
                    } else if st.popups.active_widget() == Some("media")
                        && st.runtime.media.more_menu_open
                    {
                        st.runtime.media.more_menu_open = false;
                        let _ = st.render_media_popup();
                    } else if st.popups.active_widget() == Some("media")
                        && !st.runtime.media.search_query.is_empty()
                    {
                        st.invalidate_media_search();
                        st.runtime.media.search_query.clear();
                        st.runtime.media.search_suggestions.clear();
                        st.runtime.media.suggest_selected = None;
                        st.runtime.media.search_local_hits.clear();
                        st.runtime.media.online_results.clear();
                        st.runtime.media.online_searching = false;
                        st.runtime.media.online_status = None;
                        let _ = st.render_media_popup();
                    } else if st.popups.active_widget() == Some("weather")
                        && st.weather_ui.search_open
                    {
                        st.weather_ui.search_open = false;
                        st.weather_ui.search_query.clear();
                        st.weather_ui.search_results.clear();
                        st.sync_weather_anim_timer();
                        let _ = st.render_widget_for("weather");
                    } else if st.popups.active_widget() == Some("user")
                        && st.home_panel.preview_clip_id.is_some()
                    {
                        let mode = st.effective_motion_mode();
                        st.home_panel.close_preview(mode);
                        st.sync_master_anim_timer();
                        let _ = st.render_widget_for("user");
                    } else if st.popups.active_widget() == Some("clipboard")
                        && (st.clipboard_ui.confirm_clear
                            || st.clipboard_ui.confirm_delete_id.is_some())
                    {
                        st.clipboard_ui.confirm_clear = false;
                        st.clipboard_ui.confirm_delete_id = None;
                        let _ = st.render_widget_for("clipboard");
                    } else if st.popups.active_widget() == Some("screenshot")
                        && st.screenshot_ui.confirm_delete_idx.is_some()
                    {
                        st.screenshot_ui.confirm_delete_idx = None;
                        let _ = st.render_widget_for("screenshot");
                    } else if st.popups.active_widget() == Some("user")
                        && st.home_panel.preview_clip_id.is_some()
                    {
                        let mode = st.effective_motion_mode();
                        st.home_panel.close_preview(mode);
                        st.sync_master_anim_timer();
                        let _ = st.render_widget_for("user");
                    } else if st.popups.active_widget() == Some("clipboard")
                        && !st.clipboard_ui.search_query.is_empty()
                    {
                        st.clipboard_ui.search_query.clear();
                        st.clipboard_ui.anim.scroll_x_target = 0.0;
                        st.sync_clip_anim_timer();
                        let _ = st.render_widget_for("clipboard");
                    } else {
                        st.begin_close_popup();
                    }
                } else if st.popups.active_widget() == Some("search") {
                    match wparam.0 {
                        VK_UP => {
                            let mode = st.effective_motion_mode();
                            st.spot_state.move_selection(-1);
                            st.spot_state
                                .anim
                                .set_selection_index(st.spot_state.selected, mode);
                            st.update_spot_preview_meta();
                            st.sync_spot_anim_timer();
                            let _ = st.render_spotlight_popup();
                        }
                        VK_DOWN => {
                            let mode = st.effective_motion_mode();
                            st.spot_state.move_selection(1);
                            st.spot_state
                                .anim
                                .set_selection_index(st.spot_state.selected, mode);
                            st.update_spot_preview_meta();
                            st.sync_spot_anim_timer();
                            let _ = st.render_spotlight_popup();
                        }
                        VK_TAB => {
                            if let Some(item) = st.spot_state.selected_result() {
                                let t = item.title.clone();
                                st.set_spot_edit_text(&t);
                                st.run_spot_query(t);
                                let _ = st.render_spotlight_popup();
                            }
                        }
                        VK_RETURN => {
                            let ctrl = unsafe {
                                windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11)
                            } < 0;
                            if let Some(item) = st.spot_state.selected_result().cloned() {
                                st.execute_spot_item(item, ctrl);
                            }
                        }
                        _ => {}
                    }
                } else if st.popups.active_widget() == Some("media")
                    && !crate::media::ytdlp::is_ytdlp_ready()
                {
                    if wparam.0 == VK_RETURN {
                        st.dispatch_media_action(MediaAction::RetryYtdlp, Rect::new(0.0, 0.0, 0.0, 0.0), 0.0);
                    }
                } else if st.popups.active_widget() == Some("media")
                    && !st.runtime.media.search_focused
                {
                    let ctrl = unsafe {
                        windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11)
                    } < 0;
                    match wparam.0 {
                        0x20 /* Space */ => {
                            st.dispatch_media_action(
                                MediaAction::TogglePlay,
                                Rect::new(0.0, 0.0, 0.0, 0.0),
                                0.0,
                            );
                        }
                        0x25 /* Left: -5s */ => {
                            if st.runtime.media.local_active {
                                st.seek_relative(-5.0);
                            }
                            let _ = st.render_media_popup();
                        }
                        0x27 /* Right: +5s */ => {
                            if st.runtime.media.local_active {
                                st.seek_relative(5.0);
                            }
                            let _ = st.render_media_popup();
                        }
                        0x4D /* M: Mute */ => {
                            st.dispatch_media_action(
                                MediaAction::ToggleMute,
                                Rect::new(0.0, 0.0, 0.0, 0.0),
                                0.0,
                            );
                        }
                        0x46 if ctrl /* Ctrl+F: Focus Search */ => {
                            st.runtime.media.search_focused = true;
                            let _ = st.render_media_popup();
                        }
                        _ => {}
                    }
                } else if st.popups.active_widget() == Some("media")
                    && st.runtime.media.search_focused
                    && matches!(wparam.0, VK_UP | VK_DOWN)
                    && !st.runtime.media.search_suggestions.is_empty()
                {
                    let len = st.runtime.media.search_suggestions.len();
                    let next = match (wparam.0, st.runtime.media.suggest_selected) {
                        (VK_DOWN, None) => Some(0),
                        (VK_DOWN, Some(i)) => Some((i + 1) % len),
                        (VK_UP, None) => Some(len - 1),
                        (VK_UP, Some(0)) => None,
                        (VK_UP, Some(i)) => Some(i - 1),
                        _ => None,
                    };
                    st.runtime.media.suggest_selected = next;
                    let _ = st.render_media_popup();
                } else if wparam.0 == VK_RETURN && st.popups.active_widget() == Some("media") {
                    let q = if let Some(idx) = st.runtime.media.suggest_selected
                        && let Some(s) = st.runtime.media.search_suggestions.get(idx).cloned()
                    {
                        st.runtime.media.search_query = s.clone();
                        s
                    } else {
                        st.runtime.media.search_query.clone()
                    };
                    st.spawn_online_search(q);
                    let _ = st.render_media_popup();
                } else if wparam.0 == VK_RETURN
                    && st.popups.active_widget() == Some("user")
                    && st.home_panel.todo_focused
                {
                    st.dispatch_widget_action(WidgetAction::HomeAddTodoSubmit);
                } else if wparam.0 == VK_RETURN
                    && st.popups.active_widget() == Some("control_center")
                    && st.cc_state.wifi_password_target.is_some()
                {
                    st.dispatch_cc_action(
                        CcAction::SubmitWifiPassword,
                        Rect::new(0.0, 0.0, 0.0, 0.0),
                        0.0,
                    );
                }
                return LRESULT(0);
            }
            WM_APP_POPUP_CHAR => {
                let code = wparam.0 as u32;
                let active = st.popups.active_widget();
                if matches!(
                    active,
                    Some("media" | "search" | "clipboard" | "weather" | "notes" | "user")
                ) {
                    let ctrl_down = unsafe {
                        windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11)
                    } < 0;
                    let apply_text = |s: &mut String| -> bool {
                        if code == 0x08 /* Backspace */ {
                            s.pop().is_some()
                        } else if code == 0x16 && ctrl_down /* Ctrl+V paste */ {
                            if let Some((txt, _, _)) =
                                crate::widgets::clipboard::read_os_clipboard_if_allowed(
                                    hwnd.0 as isize,
                                )
                            {
                                let clean: String = txt
                                    .chars()
                                    .filter(|c| !c.is_control())
                                    .take(80)
                                    .collect();
                                if !clean.is_empty() {
                                    s.push_str(&clean);
                                    return true;
                                }
                            }
                            false
                        } else if code >= 0x20
                            && let Some(ch) = char::from_u32(code)
                            && s.chars().count() < 120
                        {
                            s.push(ch);
                            true
                        } else {
                            false
                        }
                    };
                    if active == Some("user") && st.home_panel.todo_focused {
                        if apply_text(&mut st.home_panel.todo_draft) {
                            st.home_panel.caret_phase = 0.0;
                            st.sync_master_anim_timer();
                            let _ = st.render_widget_for("user");
                        }
                    } else if active == Some("weather") && st.weather_ui.search_open {
                        if apply_text(&mut st.weather_ui.search_query) {
                            let q = st.weather_ui.search_query.clone();
                            st.spawn_weather_city_search(q);
                            let _ = st.render_widget_for("weather");
                        }
                    } else if active == Some("clipboard") {
                        st.clipboard_ui.search_focused = true;
                        if apply_text(&mut st.clipboard_ui.search_query) {
                            st.clipboard_ui.anim.scroll_x_target = 0.0;
                            st.clipboard_ui.anim.caret_phase = 0.0;
                            st.sync_clip_anim_timer();
                            let _ = st.render_widget_for("clipboard");
                        }
                    } else if active == Some("media") && crate::media::ytdlp::is_ytdlp_ready() {
                        st.runtime.media.search_focused = true;
                        if apply_text(&mut st.runtime.media.search_query) {
                            st.invalidate_media_search();
                            if st.runtime.media.search_query.trim().is_empty() {
                                st.runtime.media.search_suggestions.clear();
                                st.runtime.media.search_local_hits.clear();
                                st.runtime.media.online_searching = false;
                            } else {
                                unsafe {
                                    let _ = SetTimer(
                                        Some(hwnd),
                                        TIMER_MEDIA_SEARCH_DEBOUNCE,
                                        120,
                                        None,
                                    );
                                }
                            }
                            let _ = st.render_media_popup();
                        }
                    } else if active == Some("notes") {
                        let mut next = st.widget_notes_cache.text.clone();
                        let mut changed = false;
                        if code == 0x08 /* Backspace */ {
                            changed = next.pop().is_some();
                        } else if code == 0x0D /* Enter -> newline */ {
                            next.push('\n');
                            changed = true;
                        } else if code == 0x16 && ctrl_down /* Ctrl+V multiline paste */ {
                            if let Some((txt, _, _)) =
                                crate::widgets::clipboard::read_os_clipboard_if_allowed(
                                    hwnd.0 as isize,
                                )
                            {
                                let clean: String = txt
                                    .chars()
                                    .filter(|c| *c == '\n' || !c.is_control())
                                    .take(4000)
                                    .collect();
                                if !clean.is_empty() {
                                    next.push_str(&clean);
                                    changed = true;
                                }
                            }
                        } else if code >= 0x20
                            && let Some(ch) = char::from_u32(code)
                            && next.chars().count() < 16000
                        {
                            next.push(ch);
                            changed = true;
                        }
                        if changed {
                            st.widget_notes_cache.set_text(next);
                            st.notes_copied_toast = false;
                            let path = st.runtime.data_dir.join("notes.json");
                            if let Err(err) = st.widget_notes_cache.save_atomic(&path) {
                                st.widget_notes_cache.last_error = Some(err);
                            }
                            let _ = st.render_widget_for("notes");
                        }
                    } else if active == Some("search") {
                        let mut q = st.spot_state.query.clone();
                        if apply_text(&mut q) {
                            st.run_spot_query(q);
                            let _ = st.render_spotlight_popup();
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_APP_POPUP_DEACTIVATE => {
                let target_raw = lparam.0 as usize;
                let clicked_bar = target_raw != 0 && target_raw == st.bar_hwnd.0 as usize;
                let focused_spot_edit = target_raw != 0
                    && st
                        .spot_edit_hwnd
                        .is_some_and(|e| e.0 as usize == target_raw);
                let focused_pw_edit =
                    target_raw != 0 && st.cc_pw_hwnd.is_some_and(|e| e.0 as usize == target_raw);
                let in_open_grace = st
                    .popup_opened_at
                    .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(180));
                if !st.auto_open_mode
                    && !st.cc_suspend_dismiss
                    && !clicked_bar
                    && !focused_spot_edit
                    && !focused_pw_edit
                    && !in_open_grace
                    && st.popups.active_widget().is_some()
                {
                    if st.popups.active_widget() == Some("search") {
                        st.begin_spot_close();
                    } else {
                        st.begin_close_popup();
                    }
                }
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let mut pt = windows::Win32::Foundation::POINT::default();
                let scale = st.dpi.max(96) as f32 / 96.0;
                let over_media_or_vol = if unsafe {
                    windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt)
                }
                .is_ok()
                {
                    unsafe {
                        let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
                    }
                    let x = pt.x as f32 / scale;
                    let y = pt.y as f32 / scale;
                    st.hits.iter().any(|h| {
                        h.rect.contains(x, y)
                            && matches!(h.wid, "media" | "control_center")
                    })
                } else {
                    false
                };
                if !over_media_or_vol {
                    return LRESULT(0);
                }
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
                let mode = st.effective_motion_mode();
                st.runtime.media.anim.trigger_wheel_pulse(mode);
                st.sync_media_spin_timer();
                match st.runtime.config().media_wheel_action {
                    crate::config::schema::MediaWheelAction::Volume => {
                        let step: i32 = if delta > 0 { 2 } else { -2 };
                        let cur = st
                            .runtime
                            .audio
                            .ok_ref()
                            .map(|a| a.volume_pct as i32)
                            .unwrap_or(50);
                        let next = (cur + step).clamp(0, 100) as u8;
                        let snap = ServiceOutcome::Success(AudioSnapshot {
                            volume_pct: next,
                            muted: next == 0,
                        });
                        st.runtime.audio = snap.clone();
                        st.cc_state.audio = snap;
                        st.audio_worker.set_master_volume(next);
                        let _ = st.render_bar();
                    }
                    crate::config::schema::MediaWheelAction::Skip => {
                        let act = if delta > 0 {
                            MediaAction::NextTrack
                        } else {
                            MediaAction::PrevTrack
                        };
                        st.dispatch_media_action(act, Rect::new(0.0, 0.0, 1.0, 1.0), 0.0);
                    }
                }
                return LRESULT(0);
            }
            WM_SETCURSOR if (lparam.0 & 0xFFFF) == 1 => {
                let idc = match st.bar_cursor {
                    crate::ui::CursorKind::IBeam => IDC_IBEAM,
                    crate::ui::CursorKind::Hand => IDC_HAND,
                    crate::ui::CursorKind::Arrow => IDC_ARROW,
                };
                if let Ok(cur) = unsafe { LoadCursorW(None, idc) } {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::SetCursor(Some(cur));
                    }
                    return LRESULT(1);
                }
            }
            WM_APP_POPUP_SETCURSOR => {
                let kind = match st.popups.active_widget() {
                    Some("media") => st.media_cursor,
                    Some("clock") => st.clock_cursor,
                    Some("sys_stats") => st.sys_stats_cursor,
                    Some("control_center") if st.cc_hovered.is_some() => {
                        crate::ui::CursorKind::Hand
                    }
                    Some("notes") => crate::ui::CursorKind::IBeam,
                    Some("user") => st.home_cursor,
                    Some("search")
                    | Some("tools")
                    | Some("timer")
                    | Some("screenshot")
                    | Some("clipboard")
                    | Some("weather")
                    | Some("active_app") => crate::ui::CursorKind::Hand,
                    _ => crate::ui::CursorKind::Arrow,
                };
                let code = match kind {
                    crate::ui::CursorKind::Arrow => 0,
                    crate::ui::CursorKind::Hand => 1,
                    crate::ui::CursorKind::IBeam => 2,
                };
                return LRESULT(code);
            }
            WM_MOUSEMOVE => {
                unsafe {
                    use windows::Win32::UI::Input::KeyboardAndMouse::{
                        TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
                    };
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
                let scale = st.dpi.max(96) as f32 / 96.0;
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
                if let Some(ref drag) = st.bar_drag {
                    let was_dragging = drag.dragging;
                    let start_x = drag.start_x;
                    let now_dragging = was_dragging || (x - start_x).abs() > 8.0;
                    if now_dragging && !was_dragging {
                        st.close_popup();
                    }
                    let (zone, idx, drop_x) = st.compute_bar_drop_target(x);
                    if let Some(ref mut d) = st.bar_drag {
                        d.cur_x = x;
                        d.dragging = now_dragging;
                        d.target_zone = zone;
                        d.target_idx = idx;
                        d.drop_x = drop_x;
                    }
                    if now_dragging {
                        st.bar_cursor = crate::ui::CursorKind::Hand;
                        let _ = st.render_bar();
                    }
                    return LRESULT(0);
                }
                let next = st
                    .hits
                    .iter()
                    .find(|h| h.rect.contains(x, y))
                    .map(|h| h.wid);
                let next_sub = st
                    .media_bar_sub_hits
                    .iter()
                    .find(|(_, r)| r.contains(x, y))
                    .map(|(a, _)| *a);
                if next != st.hovered || next_sub != st.media_bar_sub_hover {
                    let mode = st.effective_motion_mode();
                    st.hovered = next;
                    st.media_bar_sub_hover = next_sub;
                    st.runtime.media.anim.set_bar_hovered(next == Some("media"), mode);
                    st.runtime.media.anim.bar_sub_hover = match next_sub {
                        Some(MediaAction::PrevTrack) => Some(0),
                        Some(MediaAction::TogglePlay) => Some(1),
                        Some(MediaAction::NextTrack) => Some(2),
                        Some(MediaAction::DismissSession) => Some(3),
                        _ => None,
                    };
                    st.bar_cursor = if next.is_some() || next_sub.is_some() {
                        crate::ui::CursorKind::Hand
                    } else {
                        crate::ui::CursorKind::Arrow
                    };
                    st.sync_media_spin_timer();
                    st.sync_clock_anim_timer();
                    st.sync_stats_anim_timer();
                    st.sync_weather_anim_timer();
                    st.sync_cc_anim_timer();
                    st.sync_bar_anim_timer();
                    let _ = st.render_bar();
                }
                return LRESULT(0);
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                if st.hovered.is_some()
                    || st.media_bar_sub_hover.is_some()
                    || st.bar_cursor != crate::ui::CursorKind::Arrow
                {
                    let mode = st.effective_motion_mode();
                    st.hovered = None;
                    st.media_bar_sub_hover = None;
                    st.runtime.media.anim.set_bar_hovered(false, mode);
                    st.runtime.media.anim.bar_sub_hover = None;
                    st.bar_cursor = crate::ui::CursorKind::Arrow;
                    st.sync_media_spin_timer();
                    st.sync_clock_anim_timer();
                    st.sync_stats_anim_timer();
                    st.sync_weather_anim_timer();
                    st.sync_cc_anim_timer();
                    st.sync_bar_anim_timer();
                    let _ = st.render_bar();
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                // Any real user click exits automated `--open-popup` mode so click-outside dismiss works.
                st.auto_open_mode = false;
                let scale = st.dpi.max(96) as f32 / 96.0;
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
                if let Some((act, rect)) = st
                    .media_bar_sub_hits
                    .iter()
                    .find(|(_, r)| r.contains(x, y))
                    .copied()
                {
                    st.dispatch_media_action(act, rect, x);
                } else if let Some(hit) = st.hits.iter().find(|h| h.rect.contains(x, y)).cloned() {
                    if hit.wid == "update_now" {
                        st.trigger_bar_update_install();
                        return LRESULT(0);
                    }
                    let (zone, idx, drop_x) = st.compute_bar_drop_target(x);
                    st.bar_drag = Some(BarDragState {
                        wid: hit.wid,
                        anchor: hit.rect,
                        start_x: x,
                        cur_x: x,
                        click_x: x,
                        dragging: false,
                        target_zone: zone,
                        target_idx: idx,
                        drop_x,
                    });
                    unsafe {
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
                    }
                } else {
                    st.begin_close_popup();
                }
                return LRESULT(0);
            }
            0x0202 /* WM_LBUTTONUP */ => {
                if let Some(drag) = st.bar_drag.take() {
                    unsafe {
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                    }
                    if drag.dragging {
                        st.move_bar_widget_to(drag.wid, drag.target_zone, drag.target_idx);
                    } else if drag.wid == "tools"
                        && st.widget_timer.status != crate::widgets::timer::TimerStatus::Idle
                        && drag.click_x < drag.anchor.x + drag.anchor.w - 28.0
                    {
                        let _ = st.toggle_popup_for("timer", drag.anchor);
                    } else {
                        let _ = st.toggle_popup_for(drag.wid, drag.anchor);
                    }
                }
                return LRESULT(0);
            }
            0x0215 /* WM_CAPTURECHANGED */ => {
                if st.bar_drag.take().is_some() {
                    let _ = st.render_bar();
                }
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                if let Some(action) = show_tray_context_menu(hwnd) {
                    handle_tray_action(hwnd, st, action);
                }
                return LRESULT(0);
            }
            WM_TRAY_CALLBACK if (lparam.0 as u32) == WM_RBUTTONUP => {
                if let Some(action) = show_tray_context_menu(hwnd) {
                    handle_tray_action(hwnd, st, action);
                }
                return LRESULT(0);
            }
            WM_KEYDOWN if wparam.0 == VK_ESCAPE => {
                if st.popups.active_widget().is_some() {
                    st.begin_close_popup();
                } else if st.bar_drag.is_some() {
                    st.bar_drag = None;
                    let _ = st.render_bar();
                }
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_ANIM_FRAME => {
                let mode = st.effective_motion_mode();
                let mut bar_dirty = false;

                if st.spot_anim_active {
                    let (dirty, close_done) =
                        st.spot_state.anim.step(mode, st.spot_state.is_loading);
                    if close_done {
                        st.close_popup();
                        let _ = st.render_bar();
                        return LRESULT(0);
                    }
                    if dirty && st.popups.active_widget() == Some("search") {
                        let _ = st.render_spotlight_popup();
                    }
                    st.sync_spot_anim_timer();
                }

                if st.media_spin_active {
                    let popup_open = st.popups.active_widget() == Some("media");
                    let ready = crate::media::ytdlp::is_ytdlp_ready();
                    let bar_visible = st.media_bar_visible();
                    let visualizer = st.runtime.config().show_visualizer;
                    let playing = st.runtime.media.snapshot.is_playing;
                    let is_playing = playing && (popup_open || (bar_visible && visualizer && st.media_wave.is_some()));
                    let now = Instant::now();
                    let interval = std::time::Duration::from_millis(34);
                    let playback_dt = match st.media_ambient_last {
                        Some(next) if now < next => 0.0,
                        Some(next) => {
                            st.media_ambient_last = Some(if now >= next + interval { now + interval } else { next + interval });
                            interval.as_secs_f32()
                        }
                        None => {
                            st.media_ambient_last = Some(now + interval);
                            interval.as_secs_f32()
                        }
                    };
                    let has_amber = st.runtime.media.status_banner.is_some()
                        && !st.runtime.media.status_is_error;
                    let seek_hovered = st.runtime.media.seek_hover_ratio.is_some()
                        || st.media_hovered == Some(MediaAction::Seek);
                    let scroll_title = st.runtime.config().media_scroll_title;
                    let marquee_bar = if playing && bar_visible && st.hovered != Some("media") {
                        st.media_bar_marquee
                    } else {
                        None
                    };
                    let marquee_hero_active = playing && popup_open && ready;
                    let (m_bar_dirty, popup_dirty) = st.runtime.media.anim.step(
                        mode,
                        is_playing,
                        st.runtime.media.online_searching
                            || (st.runtime.media.local_active
                                && st.runtime.media.snapshot.is_loading),
                        has_amber,
                        seek_hovered,
                        st.runtime.media.more_menu_open,
                        popup_open,
                        marquee_bar,
                        marquee_hero_active,
                        scroll_title,
                        playback_dt,
                    );
                    st.runtime.media.disc_angle_deg = st.runtime.media.anim.disc_angle_deg;
                    st.runtime.media.search_shimmer_phase = st.runtime.media.anim.shimmer_phase;
                    bar_dirty |= m_bar_dirty && bar_visible;
                    if playback_dt > 0.0 && !bar_dirty && bar_visible && visualizer && st.media_wave.is_some() {
                        let _ = st.host.update_media_wave(st.media_wave, st.runtime.media.anim.pill_wave_bars);
                    }
                    if popup_open && ((ready && popup_dirty) || (!ready && playback_dt > 0.0
                        && matches!(crate::media::ytdlp::setup_status(),
                            crate::media::ytdlp::SetupStatus::Installing(_))))
                    {
                        let _ = st.render_media_popup();
                    }
                    st.sync_media_spin_timer();
                }

                if st.bar_anim_active {
                    let (bat_pct, charging) = st
                        .runtime
                        .battery
                        .ok_ref()
                        .filter(|b| b.has_battery)
                        .map(|b| (b.percent as f32, b.charging || b.plugged_in))
                        .unwrap_or((100.0, false));
                    let timer_running =
                        st.widget_timer.status == crate::widgets::timer::TimerStatus::Running;
                    let notes_editing = st.popups.active_widget() == Some("notes");
                    bar_dirty |= st.bar_anim.step(
                        mode,
                        st.hovered,
                        bat_pct,
                        charging,
                        timer_running,
                        notes_editing,
                    );
                    st.sync_bar_anim_timer();
                }

                if st.cc_anim_active {
                    let bar_hov = st.hovered == Some("control_center");
                    let popup_open = st.popups.active_widget() == Some("control_center");
                    let bt_conn = st.runtime.bt_connected_count > 0
                        || st.cc_state.bt_paired.iter().any(|d| d.connected);
                    let bt_connecting = st.cc_state.connecting_bt_id.is_some();
                    let any_busy = st.cc_state.wifi_scanning
                        || st.cc_state.bt_scanning
                        || st.cc_state.connecting_wifi_ssid.is_some()
                        || st.cc_state.connecting_bt_id.is_some();
                    let (wifi_on, bt_on, tiles) = st.cc_anim_inputs();
                    let (c_bar_dirty, pop_dirty) = st.cc_state.anim.step(
                        mode,
                        bar_hov,
                        popup_open,
                        bt_conn,
                        bt_connecting,
                        any_busy,
                        wifi_on,
                        bt_on,
                        tiles,
                    );
                    bar_dirty |= c_bar_dirty;
                    if pop_dirty && popup_open {
                        let _ = st.render_cc_fast();
                    }
                    st.sync_cc_anim_timer();
                }

                if st.sys_stats_anim_active {
                    let (tc, tr, tg, td) = st.stats_targets();
                    let bar_hov = st.hovered == Some("sys_stats");
                    let popup_open = st.popups.active_widget() == Some("sys_stats");
                    let (s_bar_dirty, pop_dirty) =
                        st.sys_stats_ui
                            .anim
                            .step(mode, tc, tr, tg, td, bar_hov, popup_open);
                    bar_dirty |= s_bar_dirty;
                    if pop_dirty && popup_open {
                        let _ = st.render_widget_for("sys_stats");
                    }
                    st.sync_stats_anim_timer();
                }

                if st.clock_anim_active {
                    let bar_hov = st.hovered == Some("clock");
                    let popup_open = st.popups.active_widget() == Some("clock");
                    let lt = unsafe { GetLocalTime() };
                    let hover_cell_target = if popup_open {
                        st.clock_ui.hovered_cell.and_then(|idx| {
                            st.widget_hits
                                .iter()
                                .filter(|wh| matches!(wh.action, WidgetAction::CalendarSelectDay(_)))
                                .nth(idx)
                                .map(|wh| {
                                    (wh.rect.x + wh.rect.w * 0.5, wh.rect.y + wh.rect.h * 0.5)
                                })
                        })
                    } else {
                        None
                    };
                    let (cl_bar_dirty, popup_dirty) = st.clock_ui.anim.step(
                        mode,
                        bar_hov,
                        popup_open,
                        lt.wSecond,
                        lt.wMilliseconds,
                        hover_cell_target,
                    );
                    bar_dirty |= cl_bar_dirty;
                    if popup_dirty && popup_open {
                        let _ = st.render_widget_for("clock");
                    }
                    st.sync_clock_anim_timer();
                }

                if st.clip_anim_active {
                    let hov = st.clipboard_ui.anim.hover_card_id;
                    let focused = st.clipboard_ui.search_focused;
                    if st.clipboard_ui.anim.step(mode, hov, focused)
                        && st.popups.active_widget() == Some("clipboard")
                    {
                        let _ = st.render_widget_for("clipboard");
                    }
                    st.sync_clip_anim_timer();
                }

                if st.weather_anim_active {
                    let popup_open = st.popups.active_widget() == Some("weather");
                    let kind = st
                        .widget_weather_cache
                        .as_ref()
                        .map(crate::widgets::weather::WeatherCache::kind)
                        .unwrap_or(crate::widgets::weather::WmoKind::PartlyCloudy);
                    let is_day = st
                        .widget_weather_cache
                        .as_ref()
                        .map(|c| c.is_day)
                        .unwrap_or(true);
                    let (w_bar_dirty, pop_dirty) = st.weather_ui.anim.step(
                        mode,
                        kind,
                        is_day,
                        st.weather_ui.is_refreshing,
                        st.weather_ui.search_open,
                        popup_open,
                    );
                    if w_bar_dirty && st.has_weather_widget() {
                        bar_dirty = true;
                    }
                    if pop_dirty && popup_open {
                        let _ = st.render_widget_for("weather");
                    }
                    st.sync_weather_anim_timer();
                }

                if st.timer_anim_active {
                    let now_ms = crate::widgets::timer::monotonic_now_ms();
                    let prev_status = st.widget_timer.status;
                    let prog = st.widget_timer.progress_ratio(now_ms);
                    let cur_status = st.widget_timer.status;
                    if prev_status == crate::widgets::timer::TimerStatus::Running
                        && cur_status == crate::widgets::timer::TimerStatus::Expired
                    {
                        st.timer_ui.anim.trigger_ripple(mode);
                        st.timer_ui.anim.set_bar_width_target(70.0);
                        bar_dirty = true;
                    }
                    let width_morphing = (st.timer_ui.anim.bar_width_cur
                        - st.timer_ui.anim.bar_width_tgt)
                        .abs()
                        > 0.25;
                    let tok = st.runtime.tokens();
                    let col = crate::widgets::render::utility::timer_target_color(
                        cur_status,
                        st.widget_timer.phase,
                        &tok,
                    );
                    let running = cur_status == crate::widgets::timer::TimerStatus::Running;
                    let expired = cur_status == crate::widgets::timer::TimerStatus::Expired;
                    let t_dirty = st.timer_ui.anim.step(mode, prog, col, running, expired);
                    if t_dirty {
                        if st.popups.active_widget() == Some("timer") {
                            let _ = st.render_widget_for("timer");
                        } else if st.popups.active_widget() == Some("user") {
                            st.home_panel.focus_glow_phase =
                                (st.home_panel.focus_glow_phase + 0.016 * 2.4)
                                    .rem_euclid(std::f32::consts::TAU);
                            let _ = st.render_widget_for("user");
                        }
                        if running || expired || width_morphing {
                            bar_dirty = true;
                        }
                    }
                    st.sync_timer_anim_timer();
                }

                if st.home_panel.needs_tick() {
                    let h_dirty = st.home_panel.step_dt(0.016, mode);
                    if h_dirty && st.popups.active_widget() == Some("user") {
                        let _ = st.render_widget_for("user");
                    }
                    st.sync_master_anim_timer();
                }

                // Step flying screenshot thumbnail overlay into `"user"` bar pill.
                if let Some(mut fly) = st.shot_fly.take() {
                    let done = fly.step_and_draw(st.dpi, st.runtime.tokens().accent);
                    if done {
                        fly.destroy();
                        if let Some(ref mut peek) = st.shot_peek {
                            peek.waiting_for_fly = false;
                            peek.arrive_t = 0.0;
                        }
                        bar_dirty = true;
                    } else {
                        st.shot_fly = Some(fly);
                    }
                    st.sync_master_anim_timer();
                }

                // Step 2.8 s Screenshot Peek inside `"user"` pill (pauses while hovered!).
                if let Some(mut peek) = st.shot_peek.take() {
                    if !peek.waiting_for_fly {
                        if peek.arrive_t < 1.0 {
                            peek.arrive_t = (peek.arrive_t + 0.016 / 0.28).min(1.0);
                            bar_dirty = true;
                        }
                        if st.hovered != Some("user") {
                            peek.remaining_sec -= 0.016;
                            bar_dirty = true;
                        }
                    }
                    if peek.remaining_sec > 0.0 {
                        st.shot_peek = Some(peek);
                    } else {
                        bar_dirty = true;
                    }
                    st.sync_master_anim_timer();
                }

                if st.user_spin_t < 1.0 {
                    if st.effective_motion_mode() == crate::render::anim::MotionMode::Reduced {
                        st.user_spin_t = 1.0;
                    } else {
                        st.user_spin_t = (st.user_spin_t + 0.016 / 0.55).min(1.0);
                    }
                    bar_dirty = true;
                    st.sync_master_anim_timer();
                }

                if bar_dirty {
                    let _ = st.render_bar();
                }
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_SPOT_DEBOUNCE => {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                        Some(hwnd),
                        TIMER_SPOT_DEBOUNCE,
                    );
                }
                st.fire_spot_file_search();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_MEDIA_SEARCH_DEBOUNCE => {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                        Some(hwnd),
                        TIMER_MEDIA_SEARCH_DEBOUNCE,
                    );
                }
                st.refresh_local_search_preview();
                let q = st.runtime.media.search_query.clone();
                if q.trim().chars().count() >= 2 && !st.runtime.media.online_searching {
                    st.spawn_search_suggestions(q);
                }
                if st.popups.active_widget() == Some("media") {
                    let _ = st.render_media_popup();
                }
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_MEDIA_VOLUME_SAVE => {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                        Some(hwnd),
                        TIMER_MEDIA_VOLUME_SAVE,
                    );
                }
                if st.media_volume_save_pending {
                    st.persist_media_prefs();
                }
                return LRESULT(0);
            }

            WM_APP_POPUP_WHEEL => {
                let delta = ((wparam.0 >> 16) as u16 as i16) as f32;
                let step = -delta * 0.45;
                match st.popups.active_widget() {
                    Some("clipboard") => {
                        let count = st
                            .widget_clipboard
                            .filtered(st.clipboard_ui.filter, &st.clipboard_ui.search_query)
                            .len();
                        let max_s =
                            crate::widgets::render::utility::clipboard_max_scroll(count, 660.0);
                        st.clipboard_ui.anim.scroll_x_target =
                            (st.clipboard_ui.anim.scroll_x_target + -delta * 0.75)
                                .clamp(0.0, max_s);
                        st.sync_clip_anim_timer();
                        let _ = st.render_widget_for("clipboard");
                    }
                    Some("user") if st.home_panel.tab == crate::widgets::user::HomeTab::Clipboard
                        && st.home_panel.preview_clip_id.is_none() =>
                    {
                        let limit = st.home_clipboard_scroll_limit();
                        let mode = st.effective_motion_mode();
                        st.home_panel.scroll_clipboard(step, limit, mode);
                        st.sync_master_anim_timer();
                        let _ = st.render_widget_for("user");
                    }
                    Some("notes") => {
                        let content_h = st.widget_shelf.items.len() as f32 * 44.0;
                        let max_s = (content_h - 240.0).max(0.0);
                        st.widget_shelf.scroll_y =
                            (st.widget_shelf.scroll_y + step).clamp(0.0, max_s);
                        let _ = st.render_widget_for("notes");
                    }
                    _ => {}
                }
                return LRESULT(0);
            }

            WM_TIMER if wparam.0 == TIMER_CLOCK => {
                crate::media::ytdlp_worker::retire_idle_worker();
                if !st.runtime.media.local_active && !st.runtime.media.resolving_track {
                    crate::media::stream_proxy::release_idle_blocks();
                }
                if st.popups.active_widget() == Some("media") {
                    let setup = crate::media::ytdlp::setup_status();
                    if st.media_setup_presented.as_ref() != Some(&setup) {
                        let _ = st.render_media_popup();
                    }
                }
                let cfg = st.runtime.config();
                if !st.safe_mode && (cfg.taskbar_hide_tray || cfg.taskbar_hide_clock || cfg.taskbar_pill_mode) {
                    crate::taskbar::live::refresh_taskbar_layout(
                        cfg.taskbar_hide_tray, cfg.taskbar_hide_clock, cfg.taskbar_pill_mode,
                        cfg.taskbar_autofit_pill, cfg.taskbar_pill_radius, cfg.taskbar_pill_padding,
                    );
                }
                // Auto-hide smoothly when a fullscreen video/game/app (e.g. YouTube) covers the monitor.
                let should_hide = st.runtime.config().auto_hide_fullscreen
                    && crate::window::appbar::is_fullscreen_active(st.monitor_bounds, st.bar_hwnd);
                if should_hide && !st.fullscreen_hidden {
                    st.close_popup();
                    st.fullscreen_hidden = true;
                    unsafe {
                        let _ = ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_HIDE);
                    }
                    tracing::debug!("Fullscreen app detected — hiding WinBar");
                    return LRESULT(0);
                } else if !should_hide && st.fullscreen_hidden {
                    st.fullscreen_hidden = false;
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                        let _ = SetWindowPos(
                            hwnd,
                            Some(windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST),
                            0,
                            0,
                            0,
                            0,
                            windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                                | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
                                | SWP_NOACTIVATE,
                        );
                    }
                    let _ = st.render_bar();
                    tracing::debug!("Exited fullscreen — restoring WinBar");
                }
                if st.fullscreen_hidden {
                    return LRESULT(0);
                }
                let mut bar_dirty = false;
                if st.popups.active_widget() == Some("sys_stats") {
                    st.spawn_widget_drives_refresh();
                }
                let mut clock_changed = false;
                let next = st.runtime.clock_parts();
                if next != st.last_clock {
                    st.last_clock = next;
                    st.clock_ui.anim.trigger_rollover();
                    st.sync_clock_anim_timer();
                    bar_dirty = true;
                    clock_changed = true;
                }
                let (media_bar_dirty, media_popup_dirty) = st.tick_media_timers();
                if media_popup_dirty && st.popups.active_widget() == Some("media") {
                    let _ = st.render_media_popup();
                }
                bar_dirty |= media_bar_dirty;
                // Dirty-gate bar and popup redraws in a single pass (WB-11):
                // clock only when text changes, timer only while actively running.
                // Advance timer on clock ticks so expiration fires cleanly even in Reduced motion.
                let was_running =
                    st.widget_timer.status == crate::widgets::timer::TimerStatus::Running;
                if was_running {
                    let _ = st
                        .widget_timer
                        .progress_ratio(crate::widgets::timer::monotonic_now_ms());
                }
                let timer_running =
                    st.widget_timer.status == crate::widgets::timer::TimerStatus::Running;
                if was_running {
                    bar_dirty = true;
                }
                if st.user_spin_t < 1.0 {
                    if st.effective_motion_mode() == crate::render::anim::MotionMode::Reduced {
                        st.user_spin_t = 1.0;
                    } else {
                        st.user_spin_t = (st.user_spin_t + 0.016 / 0.55).min(1.0);
                    }
                    bar_dirty = true;
                    st.sync_master_anim_timer();
                }

                if bar_dirty {
                    let _ = st.render_bar();
                }
                match st.popups.active_widget() {
                    Some("clock") if clock_changed => {
                        let _ = st.render_widget_for("clock");
                    }
                    Some("timer") if timer_running => {
                        let _ = st.render_widget_for("timer");
                    }
                    _ => {}
                }
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_POPUP_EXIT => {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                        Some(hwnd),
                        TIMER_POPUP_EXIT,
                    );
                }
                st.close_popup();
                let _ = st.render_bar();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_SMOKE_CLOSE => {
                st.close_popup();
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }
            m if st.taskbar_created_msg != 0 && m == st.taskbar_created_msg => {
                if let Some(ref mut tray) = st._tray {
                    tray.re_add("WinBar 3.0");
                }
                if !st.safe_mode {
                    st.apply_live_taskbar_settings();
                }
                return LRESULT(0);
            }
            m if m == crate::window::appbar::WM_APPBAR_CALLBACK => {
                const ABN_POSCHANGED: usize = 1;
                if wparam.0 == ABN_POSCHANGED
                    && let Some(ref ab) = st._appbar
                {
                    let scale = st.dpi.max(96) as f32 / 96.0;
                    let h_px = (st.window_height * scale).round().max(1.0) as i32;
                    ab.update_pos(st.monitor_bounds, h_px);
                }
                return LRESULT(0);
            }
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED => {
                st.transparency_on = system_transparency_enabled();
                st.runtime.refresh_os_theme_now();
                if msg == WM_DISPLAYCHANGE || msg == WM_DPICHANGED {
                    st.reposition_for_display_change();
                }
                let _ = st.render_bar();
                if let Some(active) = st.popups.active_widget().map(str::to_owned) {
                    match active.as_str() {
                        "control_center" => {
                            let _ = st.render_cc_popup();
                        }
                        "media" => {
                            let _ = st.render_media_popup();
                        }
                        "search" => {
                            let _ = st.render_spotlight_popup();
                        }
                        other => {
                            let _ = st.render_widget_for(other);
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_CLOSE => {
                st.close_popup();
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }
            WM_APP_SETTINGS_CHANGED => {
                st.apply_reloaded_settings();
                return LRESULT(0);
            }
            WM_APP_SETTINGS_CLOSED => {
                st.settings_hwnd = None;
                return LRESULT(0);
            }
            WM_APP_SCREENSHOT_LANDED => {
                let capture_id = u64::from(wparam.0 as u32) | (u64::from(lparam.0 as u32) << 32);
                if let Some(capture) = st.native_capture_peek.as_mut()
                    && capture.id == capture_id
                {
                    capture.landed = true;
                    if let Some(peek) = capture.pending.take() {
                        st.shot_peek = Some(peek);
                        st.sync_master_anim_timer();
                    }
                    st.bar_anim.trigger_screenshot_catch();
                }
                st.sync_bar_anim_timer();
                let _ = st.render_bar();
                return LRESULT(0);
            }
            WM_APP_SCREENSHOT_SAVED => {
                let ok = wparam.0 != 0;
                st.screenshot_ui.status_hint = Some(if ok {
                    "Saved & Copied".to_owned()
                } else {
                    "Capture failed".to_owned()
                });
                let dir = crate::widgets::screenshot::screenshots_dir();
                st.screenshot_ui.recent = crate::widgets::screenshot::scan_recent_screenshots(
                    &dir,
                    crate::widgets::screenshot::RECENT_GALLERY_LIMIT,
                );
                if st.popups.active_widget() == Some("screenshot") {
                    let (new_w, new_h) = st.popup_dimensions_for("screenshot");
                    if (new_h - st.popup_h_dip).abs() > 0.5
                        && let Some(ph) = st.popup_hwnd
                    {
                        let scale = st.dpi.max(96) as f32 / 96.0;
                        let w_px = (new_w * scale).round().max(1.0) as i32;
                        let h_px = (new_h * scale).round().max(1.0) as i32;
                        st.popup_w_dip = new_w;
                        st.popup_h_dip = new_h;
                        unsafe {
                            let _ = SetWindowPos(
                                ph,
                                None,
                                0,
                                0,
                                w_px,
                                h_px,
                                windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                                    | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER
                                    | SWP_NOACTIVATE,
                            );
                        }
                        if let Some(ref mut host) = st.popup_host {
                            let pop_r = UnifiedBarState::popup_corner_radius(
                                st.runtime.config().corner_style,
                            );
                            let _ = host.resize(w_px as u32, h_px as u32, pop_r * scale);
                        }
                    }
                    let _ = st.render_widget_for("screenshot");
                }
                return LRESULT(0);
            }
            0x031D /* WM_CLIPBOARDUPDATE */ => {
                use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
                let sequence = unsafe { GetClipboardSequenceNumber() };
                if st.last_clipboard_sequence == Some(sequence) {
                    return LRESULT(0);
                }
                if st.runtime.config().clipboard_capture && st.widget_clipboard.capture_enabled {
                    let src_app = st.runtime.active_app.ok_ref()
                        .map(|a| a.app_name.clone()).filter(|s| !s.is_empty());
                    let mut recorded = false;
                    let mut recorded_sequence = sequence;
                    let mut shot_image = None;
                    if let Some((txt, fmts, dword)) =
                        crate::widgets::clipboard::read_os_clipboard_if_allowed(hwnd.0 as isize)
                    {
                        if unsafe { GetClipboardSequenceNumber() } != sequence {
                            return LRESULT(0);
                        }
                        let refs: Vec<&str> = fmts.iter().map(String::as_str).collect();
                        recorded = st.widget_clipboard.record_text_with_meta(
                            &txt, &refs, dword.as_ref().map(|b| &b[..]), src_app,
                        );
                    } else if let Some(paths) =
                        crate::widgets::clipboard::read_os_clipboard_files(hwnd.0 as isize)
                    {
                        if unsafe { GetClipboardSequenceNumber() } != sequence {
                            return LRESULT(0);
                        }
                        let summary = crate::widgets::clipboard::files_summary(&paths);
                        if !summary.is_empty() {
                            recorded = st.widget_clipboard.record_media_entry(
                                crate::widgets::clipboard::ClipboardKind::Files,
                                summary, None, paths, src_app,
                            ).is_some();
                        }
                    } else if let Some(image) =
                        crate::widgets::clipboard::read_os_clipboard_image_png(hwnd.0 as isize)
                    {
                        let crate::widgets::clipboard::ClipboardImage { png, capture_id, sequence } = image;
                        if st.last_clipboard_sequence == Some(sequence) {
                            return LRESULT(0);
                        }
                        recorded_sequence = sequence;
                        if let Some(id) = capture_id && st.recorded_capture_ids.contains(&id) {
                            st.last_clipboard_sequence = Some(sequence);
                            return LRESULT(0);
                        }
                        if let Some(clip_id) = st.widget_clipboard.record_media_entry(
                            crate::widgets::clipboard::ClipboardKind::Image,
                            "Image".to_owned(), Some(png.clone()), Vec::new(), src_app,
                        ) {
                            recorded = true;
                            if let Some(id) = capture_id {
                                // The native capture handler already owns this flight.
                                if st.recorded_capture_ids.len() == 32 {
                                    st.recorded_capture_ids.pop_front();
                                }
                                st.recorded_capture_ids.push_back(id);
                                if let Some(capture) = st.native_capture_peek.as_mut()
                                    && capture.id == id
                                {
                                    let mut peek = crate::widgets::user::ScreenshotPeekState::new(clip_id, png, false);
                                    peek.arrive_t = 0.0;
                                    if capture.landed {
                                        st.shot_peek = Some(peek);
                                        st.sync_master_anim_timer();
                                    } else {
                                        capture.pending = Some(peek);
                                    }
                                }
                            } else if st.self_copy_clipboard_sequence != Some(sequence) {
                                shot_image = Some((clip_id, png));
                            }
                        }
                    }
                    if recorded {
                        st.last_clipboard_sequence = Some(recorded_sequence);
                        st.bar_anim.trigger_clipboard_pop();
                        st.sync_bar_anim_timer();
                        st.save_clipboard_encrypted_async();
                        if let Some((cid, bytes)) = shot_image {
                            let scale = st.dpi.max(96) as f32 / 96.0;
                            let dest = st
                                .hits
                                .iter()
                                .find(|h| h.wid == "user")
                                .map(|h| {
                                    (
                                        st.monitor_bounds.left as f32 + h.rect.x * scale,
                                        st.screen_y as f32 + h.rect.y * scale,
                                        h.rect.w * scale,
                                        h.rect.h * scale,
                                    )
                                })
                                .unwrap_or((
                                    st.monitor_bounds.left as f32 + 24.0 * scale,
                                    st.screen_y as f32 + 4.0 * scale,
                                    32.0 * scale,
                                    22.0 * scale,
                                ));
                            let reduce = st.effective_motion_mode()
                                == crate::render::anim::MotionMode::Reduced;
                            if let Some(old_fly) = st.shot_fly.take() {
                                old_fly.destroy();
                            }
                            if !reduce
                                && let Some(fly) = shot_fly::spawn_shot_fly(
                                    &st.gpu,
                                    st.monitor_bounds.left,
                                    st.monitor_bounds.top,
                                    st.monitor_bounds.right - st.monitor_bounds.left,
                                    st.monitor_bounds.bottom - st.monitor_bounds.top,
                                    st.dpi,
                                    cid,
                                    bytes.clone(),
                                    dest,
                                    hwnd,
                                )
                            {
                                st.shot_fly = Some(fly);
                                st.shot_peek = Some(
                                    crate::widgets::user::ScreenshotPeekState::new(cid, bytes, true),
                                );
                            } else {
                                st.shot_peek = Some(
                                    crate::widgets::user::ScreenshotPeekState::new(cid, bytes, false),
                                );
                            }
                            st.sync_master_anim_timer();
                        }
                        let _ = st.render_bar();
                        if st.popups.active_widget() == Some("clipboard") {
                            let _ = st.render_widget_for("clipboard");
                        } else if st.popups.active_widget() == Some("user") {
                            let _ = st.render_widget_for("user");
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_DESTROY => {
                if !st.safe_mode {
                    // Always unclip & restore hidden tray/clock on exit so Explorer stays usable.
                    let _ = crate::taskbar::live::apply_taskbar_pill(false, false, 0, 0);
                    crate::taskbar::live::apply_tray_visibility(false, false);
                    if st.runtime.config().taskbar_restore_on_exit {
                        let jpath = st.runtime.data_dir.join("taskbar_journal.json");
                        let _ = crate::taskbar::live::restore_taskbar_from_journal(&jpath);
                    }
                }
                if let Some(fly) = st.shot_fly.take() {
                    fly.destroy();
                }
                unsafe {
                    let _ =
                        windows::Win32::System::DataExchange::RemoveClipboardFormatListener(hwnd);
                }
                if let Some(sh) = st.settings_hwnd.take() {
                    unsafe {
                        let _ = DestroyWindow(sh);
                    }
                }
                if st.spot_hotkey_registered {
                    unsafe {
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey(
                            Some(hwnd),
                            HOTKEY_SPOTLIGHT_ID,
                        );
                    }
                    st.spot_hotkey_registered = false;
                }
                if st.media_volume_save_pending {
                    st.persist_media_prefs();
                }
                let _ = st
                    .widget_clipboard
                    .save_encrypted_history(&st.runtime.data_dir);
                st.close_popup();
                st.cancel_media_commands();
                st.cancel_internal_recovery();
                st.local_player.set_notify_hwnd(0);
                st.local_player.stop();
                crate::media::ytdlp::cancel_preloads_except("");
                crate::media::ytdlp::cancel_ytdlp_download();
                crate::media::process::shutdown();
                crate::media::ytdlp_worker::shutdown();
                crate::media::stream_proxy::shutdown();
                let _ = set_keep_awake(false);
                st.audio_worker.shutdown();
                st.bg_pool.shutdown();
                st.flush_media_history();
                st.runtime.shutdown();
                crate::media::art::clear_art_cache();
                crate::theme::icons::clear_icon_caches();
                crate::render::cache::clear_brush_cache();
                unsafe {
                    PostQuitMessage(0);
                }
                return LRESULT(0);
            }
            WM_NCDESTROY => {
                // Full shutdown already ran in WM_DESTROY; just release the heap state once.
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(ptr));
                }
                return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            }
            _ => {}
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub(super) fn handle_tray_action(hwnd: HWND, st: &mut UnifiedBarState, action: TrayAction) {
    match action {
        TrayAction::OpenSettings => {
            st.open_settings_window(SettingsPage::MenuBar);
        }
        TrayAction::FocusMenuBar => {
            let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd) };
        }
        TrayAction::CheckUpdates => {
            st.open_settings_window(SettingsPage::About);
        }
        TrayAction::Restart => {
            tracing::info!("Restart requested from tray menu");
            if let Ok(exe) = std::env::current_exe()
                && let Err(err) = std::process::Command::new(exe)
                    .args(["--restart-wait-ms", "700"])
                    .spawn()
            {
                tracing::error!(error = %err, "Failed to spawn relaunch process");
            }
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
        TrayAction::Quit => unsafe {
            let _ = DestroyWindow(hwnd);
        },
    }
}
