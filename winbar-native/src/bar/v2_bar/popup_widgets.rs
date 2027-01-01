use super::*;

impl UnifiedBarState {
    pub(super) fn spawn_widget_drives_refresh(&mut self) {
        if self.widget_drives_loading
            || self
                .widget_drives_last_refresh
                .is_some_and(|last| last.elapsed() < std::time::Duration::from_secs(5))
        {
            return;
        }
        self.widget_drives_last_refresh = Some(Instant::now());
        self.widget_drives_loading = true;
        let tx = self.widget_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        if let Err(err) = thread::Builder::new()
            .name("winbar-v3-drives".to_owned())
            .spawn(move || {
                let drives = crate::services::stats::query_drives();
                let _ = tx.send(WidgetAsyncEvent::Drives(drives));
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_WIDGET_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            })
        {
            tracing::warn!(error = %err, "Failed to spawn drives refresh");
            self.widget_drives_loading = false;
        }
    }

    pub(super) fn recover_gpu_if_lost(&mut self, err: &WinBarError) -> bool {
        let hr = match err {
            WinBarError::ComInit { hresult, .. } => *hresult,
            _ => return false,
        };
        if !crate::render::device::is_device_lost(hr) {
            return false;
        }
        tracing::warn!(
            hresult = format_args!("0x{hr:08X}"),
            "DXGI device lost; recreating GPU stack"
        );
        self.close_popup();
        crate::render::cache::clear_brush_cache();
        crate::theme::icons::clear_icon_caches();
        self.text.clear();
        if let Ok(new_gpu) = GpuDevice::recreate() {
            self.text = TextRenderer::new(new_gpu.dwrite_factory.clone());
            self.gpu = new_gpu;
            let scale = self.dpi.max(96) as f32 / 96.0;
            let w_px = (self.screen_w * scale).round().max(1.0) as u32;
            let h_px = (self.window_height * scale).round().max(1.0) as u32;
            if let Ok(new_host) =
                CompositionHost::new_with_options(self.bar_hwnd, &self.gpu, w_px, h_px, 0.0, true)
            {
                self.host = new_host;
                self.backdrop_key = None;
                return true;
            }
        }
        false
    }

    pub(super) fn spawn_notes_load(&mut self) {
        let json_path = self.runtime.data_dir.join("notes.json");
        let md_path = self.runtime.data_dir.join("notes.md");
        let path = if json_path.exists() {
            json_path
        } else {
            md_path
        };
        let tx = self.widget_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let _ = self.bg_pool.spawn(move || {
            let notes = NotesState::load_from(&path);
            let _ = tx.try_send(WidgetAsyncEvent::Notes(notes));
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_APP_WIDGET_UPDATE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    pub(super) fn save_clipboard_encrypted_async(&self) {
        let snap = self.widget_clipboard.clone();
        let dir = self.runtime.data_dir.clone();
        let _ = self.bg_pool.spawn(move || {
            if let Err(err) = snap.save_encrypted_history(&dir) {
                tracing::warn!(error = %err, "Failed saving encrypted clipboard history");
            }
        });
    }

    pub(super) fn save_shelf_async(&mut self) {
        // Reject an older disk snapshot if the user edits before loading completes.
        self.widget_load_generation = self.widget_load_generation.wrapping_add(1);
        let snap = self.widget_shelf.clone();
        let path = self.runtime.data_dir.join("shelf.json");
        let _ = self.bg_pool.spawn(move || {
            if let Err(err) = snap.save_atomic(&path) {
                tracing::warn!(error = %err, "Failed saving File Shelf");
            }
        });
    }

    pub(super) fn spawn_weather_cache_load(&mut self) {
        let path = self.runtime.data_dir.join("weather_cache.json");
        let tx = self.widget_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let _ = self.bg_pool.spawn(move || {
            let cache = load_weather_cache(&path);
            let _ = tx.try_send(WidgetAsyncEvent::Weather(cache));
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_APP_WIDGET_UPDATE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    pub(super) fn spawn_weather_fetch(&mut self, override_loc: Option<(f64, f64, String)>) {
        if self.weather_fetching {
            return;
        }
        self.weather_fetching = true;
        self.weather_ui.is_refreshing = true;
        self.weather_ui.offline_note = None;
        let saved_loc = override_loc.or_else(|| {
            self.widget_weather_cache.as_ref().and_then(|c| {
                if let (Some(lat), Some(lon)) = (c.lat, c.lon) {
                    Some((lat, lon, c.location.clone()))
                } else {
                    None
                }
            })
        });
        let path = self.runtime.data_dir.join("weather_cache.json");
        let tx = self.widget_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let _ = std::thread::Builder::new()
            .name("winbar-v3-weather".to_owned())
            .spawn(move || {
                let loc = saved_loc.or_else(crate::widgets::weather_api::fetch_auto_location);
                let result = loc.and_then(|(lat, lon, city)| {
                    crate::widgets::weather_api::fetch_forecast(lat, lon, &city)
                });
                let offline = result.is_none();
                if let Some(ref fresh) = result {
                    let _ = crate::widgets::weather::save_weather_cache(&path, fresh);
                }
                let _ = tx.try_send(WidgetAsyncEvent::WeatherFetched { result, offline });
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_WEATHER_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
        self.sync_weather_anim_timer();
    }

    pub(super) fn spawn_weather_city_search(&mut self, query: String) {
        let trimmed = query.trim().to_owned();
        if trimmed.chars().count() < 2 {
            self.weather_ui.search_results.clear();
            self.weather_ui.search_loading = false;
            return;
        }
        self.weather_city_seq = self.weather_city_seq.wrapping_add(1);
        self.weather_ui.search_loading = true;
        let tx = self.widget_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let _ = std::thread::Builder::new()
            .name("winbar-v3-weather-geo".to_owned())
            .spawn(move || {
                let results = crate::widgets::weather_api::search_cities(&trimmed);
                let _ = tx.try_send(WidgetAsyncEvent::WeatherCities {
                    query: trimmed,
                    results,
                });
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_WEATHER_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
    }

    pub(super) fn has_weather_widget(&self) -> bool {
        let cfg = self.runtime.config();
        cfg.layout
            .left
            .iter()
            .chain(&cfg.layout.center)
            .chain(&cfg.layout.right)
            .any(|w| w == "weather")
    }

    /// Single unified animation frame scheduler (Phase 2 of WINBAR_UI_AUDIT.md).
    /// Runs at 16 ms when any fast channel is active, throttles to 80 ms when only ambient
    /// weather is drifting, and stops completely (0 wakeups) when all animations are idle.
    pub(super) fn sync_master_anim_timer(&mut self) {
        let any_fast = self.bar_anim_active
            || self.cc_anim_active
            || (self.media_spin_active && self.media_interactive_animation())
            || self.spot_anim_active
            || self.sys_stats_anim_active
            || self.clip_anim_active
            || self.timer_anim_active
            || self.clock_anim_active
            || self.user_spin_t < 1.0
            || self.home_panel.needs_tick()
            || self.shot_fly.is_some()
            || self.shot_peek.is_some()
            || (self.weather_anim_active && self.weather_anim_fast);
        let desired_ms: u32 = if any_fast {
            16
        } else if self.media_spin_active {
            34
        } else if self.weather_anim_active {
            80
        } else {
            0
        };
        if desired_ms != self.anim_frame_interval_ms {
            self.anim_frame_interval_ms = desired_ms;
            if desired_ms > 0 {
                unsafe {
                    let _ = SetTimer(Some(self.bar_hwnd), TIMER_ANIM_FRAME, desired_ms, None);
                }
            } else {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                        Some(self.bar_hwnd),
                        TIMER_ANIM_FRAME,
                    );
                }
            }
        }
    }

    pub(super) fn sync_weather_anim_timer(&mut self) {
        let mode = self.effective_motion_mode();
        let popup_open = self.popups.active_widget() == Some("weather");
        let has_widget = self.has_weather_widget();
        let hovered = has_widget && self.hovered == Some("weather");
        let anim = &self.weather_ui.anim;
        let layout_moving = has_widget && (anim.bar_width_tgt - anim.bar_width_cur).abs() > 0.25;
        let want = layout_moving
            || ((popup_open || hovered)
                && anim.needs_tick(
                    mode,
                    popup_open && self.weather_ui.is_refreshing,
                    popup_open && self.weather_ui.search_open,
                    true,
                ));
        let want_fast = popup_open;
        if want && (!self.weather_anim_active || self.weather_anim_fast != want_fast) {
            self.weather_anim_active = true;
            self.weather_anim_fast = want_fast;
            self.sync_master_anim_timer();
        } else if !want && self.weather_anim_active {
            self.weather_ui.anim.reset_tick();
            self.weather_anim_active = false;
            self.weather_anim_fast = false;
            self.sync_master_anim_timer();
        }
    }

    pub(super) fn drain_widget_events(&mut self) -> bool {
        let mut dirty = false;
        while let Ok(ev) = self.widget_rx.try_recv() {
            match ev {
                WidgetAsyncEvent::Gallery { generation, items } => {
                    if generation == self.widget_load_generation {
                        self.screenshot_ui.recent = items;
                        dirty |= self.popups.active_widget() == Some("screenshot");
                    }
                }
                WidgetAsyncEvent::Shelf { generation, state } => {
                    if generation == self.widget_load_generation
                        && self.popups.active_widget() == Some("notes")
                    {
                        self.widget_shelf = state;
                        dirty = true;
                    }
                }
                WidgetAsyncEvent::CaptureFinished(region) => {
                    self.capture_loading = false;
                    if !self.fullscreen_hidden {
                        unsafe {
                            let _ = ShowWindow(self.bar_hwnd, SW_SHOWNOACTIVATE);
                        }
                    }
                    if let Some(region) = region {
                        self.launch_capture_fly_and_save(region);
                    }
                }
                WidgetAsyncEvent::Drives(drives) => {
                    self.widget_drives_loading = false;
                    self.widget_drives_cache = drives;
                    if self.popups.active_widget() == Some("sys_stats") {
                        dirty = true;
                    }
                }
                WidgetAsyncEvent::Notes(notes) => {
                    if !self.widget_notes_cache.dirty {
                        self.widget_notes_cache = notes;
                        if let Some(eh) = self.notes_edit_hwnd {
                            let wide = HSTRING::from(self.widget_notes_cache.text.as_str());
                            unsafe {
                                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                                    eh, &wide,
                                );
                            }
                        }
                        if self.popups.active_widget() == Some("notes") {
                            dirty = true;
                        }
                    }
                }
                WidgetAsyncEvent::Weather(cache) => {
                    let should_fetch = cache
                        .as_ref()
                        .map(|c| {
                            crate::widgets::weather::is_weather_stale(c)
                                || c.hourly.is_empty()
                                || c.lat.is_none()
                        })
                        .unwrap_or(true);
                    self.widget_weather_cache = cache;
                    self.weather_ui.anim.set_bar_width_target(
                        if self.widget_weather_cache.is_some() {
                            66.0
                        } else {
                            30.0
                        },
                    );
                    if should_fetch {
                        self.spawn_weather_fetch(None);
                    }
                    let _ = self.render_bar();
                    if self.popups.active_widget() == Some("weather") {
                        dirty = true;
                    }
                }
                WidgetAsyncEvent::WeatherFetched { result, offline } => {
                    self.weather_fetching = false;
                    self.weather_ui.is_refreshing = false;
                    if let Some(fresh) = result {
                        self.widget_weather_cache = Some(fresh);
                        self.weather_ui.offline_note = None;
                        self.weather_ui.anim.set_bar_width_target(66.0);
                    } else if offline {
                        self.weather_ui.offline_note =
                            Some(if self.widget_weather_cache.is_some() {
                                "Offline · Cached".to_owned()
                            } else {
                                "Offline · Tap refresh".to_owned()
                            });
                    }
                    self.sync_weather_anim_timer();
                    let _ = self.render_bar();
                    if self.popups.active_widget() == Some("weather") {
                        dirty = true;
                    }
                }
                WidgetAsyncEvent::WeatherCities { query, results } => {
                    if self
                        .weather_ui
                        .search_query
                        .trim()
                        .eq_ignore_ascii_case(&query)
                    {
                        self.weather_ui.search_results = results;
                        self.weather_ui.search_loading = false;
                        if self.popups.active_widget() == Some("weather") {
                            dirty = true;
                        }
                    }
                }
                WidgetAsyncEvent::SpotRecents(recents) => {
                    self.spot_state.recent_launches = recents;
                    if self.popups.active_widget() == Some("search") {
                        dirty = true;
                    }
                }
            }
        }
        dirty
    }

    /// Starts a smooth compositor `OutCubic` exit transition for user-initiated popup dismissals
    /// (click-outside, Escape, toggle off). Falls back to immediate close under Reduced motion.
    pub(super) fn begin_close_popup(&mut self) {
        if self.popup_hwnd.is_none() {
            return;
        }
        if self.popup_closing {
            return;
        }
        let mode = self.effective_motion_mode();
        let dur_ms = mode.scaled_ms(145);
        if dur_ms == 0 {
            self.close_popup();
            let _ = self.render_bar();
            return;
        }
        let scale = self.dpi.max(96) as f32 / 96.0;
        let pop_r = Self::popup_corner_radius(self.runtime.config().corner_style) * scale;
        let collapsed = if let Some(ref host) = self.popup_host {
            if let Some((ax, aw, ah, ar)) = self.popup_anchor_px
                && self.popups.active_widget() != Some("search")
            {
                host.play_collapse_to_anchor(mode, scale, ax, aw, ah, ar, pop_r)
                    .is_ok()
            } else {
                host.play_exit(mode).is_ok()
            }
        } else {
            false
        };
        if collapsed {
            self.popup_closing = true;
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(
                    Some(self.bar_hwnd),
                    TIMER_POPUP_EXIT,
                    dur_ms,
                    None,
                );
            }
            return;
        }
        self.close_popup();
        let _ = self.render_bar();
    }

    pub(super) fn close_popup(&mut self) {
        self.popup_closing = false;
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                Some(self.bar_hwnd),
                TIMER_POPUP_EXIT,
            );
        }
        if self.cc_dragging.is_some() || self.media_dragging.is_some() {
            unsafe {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
            }
        }
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                Some(self.bar_hwnd),
                TIMER_SPOT_DEBOUNCE,
            );
            let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                Some(self.bar_hwnd),
                TIMER_MEDIA_SEARCH_DEBOUNCE,
            );
        }
        self.spot_pending_query = None;
        self.destroy_pw_edit();
        self.destroy_spot_edit();
        self.destroy_media_edit();
        self.runtime.media.search_focused = false;
        self.runtime.media.more_menu_open = false;
        self.runtime.media.seek_hover_ratio = None;
        self.media_cursor = crate::ui::CursorKind::Arrow;
        self.clipboard_ui.search_focused = false;
        self.destroy_notes_edit();
        self.sync_bar_anim_timer();
        self.spot_state.native_edit_active = false;
        self.spot_state.anim.close_active = false;
        if self.spot_anim_active {
            self.spot_anim_active = false;
            self.sync_master_anim_timer();
        }
        if let Some(c) = self.spot_cancel.take() {
            c.store(true, std::sync::atomic::Ordering::Release);
        }
        self.spot_state.requests.cancel_all();
        self.spot_state.is_loading = false;
        self.spot_hits.clear();
        self.media_hits.clear();
        self.media_hovered = None;
        self.media_dragging = None;
        self.runtime.media.seek_preview_sec = None;
        self.widget_hits.clear();
        self.clock_ui.hovered_action = None;
        self.clock_ui.hovered_cell = None;
        self.clock_cursor = crate::ui::CursorKind::Arrow;
        self.sys_stats_ui.hovered_action = None;
        self.sys_stats_cursor = crate::ui::CursorKind::Arrow;
        self.notes_hovered = None;
        self.tools_hovered = None;
        self.home_hovered = None;
        self.home_cursor = crate::ui::CursorKind::Arrow;
        self.home_panel.todo_focused = false;
        self.home_panel.confirm_clear_stash = false;
        self.home_panel.clear_preview_immediate();
        self.weather_ui.hovered_action = None;
        self.clipboard_ui.hovered_action = None;
        self.timer_ui.hovered_action = None;
        self.screenshot_ui.hovered_action = None;
        self.pending_ss_drag = None;
        self.pending_clip_drag = None;
        self.pending_shelf_drag = None;
        self.cc_state.reset_on_close();
        self.cc_hits.clear();
        self.cc_hovered = None;
        self.cc_dragging = None;
        self.cc_suspend_dismiss = false;
        self.popup_opened_at = None;
        self.popup_anchor_px = None;
        if self.popups.active_widget() == Some("search") {
            self.spot_state.results = Vec::new();
            self.spot_state.preview_meta = None;
        }
        self.popups.close();
        self.popup_host = None;
        if let Some(ph) = self.popup_hwnd.take() {
            crate::render::win32_blur::forget_window_blur_state(ph);
            unsafe {
                let _ = DestroyWindow(ph);
            }
        }
        if let Some(old_f) = self.edit_font.take() {
            unsafe {
                let _ = DeleteObject(old_f);
            }
        }
        if let Some(old_b) = self.edit_bg_brush.take() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(old_b.0));
            }
        }
    }

    pub(super) fn home_clipboard_scroll_limit(&self) -> f32 {
        crate::widgets::render::user_popup::clipboard_scroll_limit(
            self.widget_clipboard.entries().len(),
            self.popup_h_dip,
            self.available_update.is_some()
                || self.bar_update_downloading
                || self.bar_update_status.is_some(),
        )
    }

    pub(super) fn render_widget_for(&mut self, wid: &str) -> Result<()> {
        if wid == "user" {
            self.home_panel
                .clamp_clipboard_scroll(self.home_clipboard_scroll_limit());
        }
        let Some(host) = self.popup_host.as_mut() else {
            return Ok(());
        };
        let tok = self.runtime.tokens();
        let cfg = self.runtime.config();
        let glass = crate::render::glass::resolve_glass_for_config(
            if cfg.popup_blur {
                cfg.glass_background
            } else {
                crate::config::schema::GlassBackground::Solid
            },
            cfg.glass_tint,
            &tok,
            cfg.bar_opacity as f32,
            cfg.blur_strength,
            GlassSurface::Popup,
            true,
            self.transparency_on,
        );
        // Do NOT call `clear_window_blur` — `ACCENT_DISABLED` disables `HostBackdropBrush` on Win11!
        host.apply_glass(&glass)?;
        let factory = self.gpu.d2d_factory.clone();
        let dpi = self.dpi;
        let lw = self.popup_w_dip;
        let lh = self.popup_h_dip;
        let lt = unsafe { GetLocalTime() };
        let mut aa = ActiveAppState::default();
        aa.update(self.runtime.active_app.clone());
        if let Some(ref cur) = aa.current {
            aa.is_pinned = crate::services::active_app::is_window_topmost(cur.hwnd);
        }
        let pop_radius_dip = Self::popup_corner_radius(self.runtime.config().corner_style);
        let eff_name = crate::widgets::user::effective_display_name(
            &self.runtime.config().user_display_name,
            &self.runtime.user_name,
        );
        let mut bundle = WidgetPreviewBundle {
            widget_id: wid.to_owned(),
            user: UserState::with_name(eff_name, self.available_update.is_some())
                .with_greeting(lt.wHour)
                .with_avatar(self.user_avatar_bytes.clone())
                .with_update(
                    self.available_update.as_ref().map(|u| u.latest_tag.clone()),
                    self.bar_update_downloading,
                    self.bar_update_progress,
                    self.bar_update_status.clone(),
                ),
            active_app: aa,
            sys_stats: self.widget_sys_history.clone(),
            sys_stats_ui: self.sys_stats_ui.clone(),
            drives: self.widget_drives_cache.clone(),
            today: SimpleDate {
                year: lt.wYear as i32,
                month: lt.wMonth as u32,
                day: lt.wDay as u32,
            },
            hour: lt.wHour,
            minute: lt.wMinute,
            second: lt.wSecond,
            clock_24h: self.runtime.config().clock_24h,
            cal_view: self.widget_cal_view,
            clock_ui: self.clock_ui.clone(),
            clipboard: self.widget_clipboard.clone(),
            clipboard_ui: self.clipboard_ui.clone(),
            screenshot: self.screenshot_ui.clone(),
            timer: self.widget_timer.clone(),
            timer_ui: self.timer_ui.clone(),
            notes: self.widget_notes_cache.clone(),
            shelf: self.widget_shelf.clone(),
            notes_hovered: self.notes_hovered,
            notes_copied_toast: self.notes_copied_toast,
            tools_hovered: self.tools_hovered,
            weather: self.widget_weather_cache.clone(),
            weather_unit: self.widget_weather_unit,
            weather_ui: self.weather_ui.clone(),
            todos: self.todos.clone(),
            home: self.home_panel.clone(),
            home_hovered: self.home_hovered,
        };
        let popup_hwnd = self.popup_hwnd;
        let mon_bounds = self.monitor_bounds;
        let mut new_hits = Vec::new();
        host.draw_content(dpi, |dc, _, _| {
            Self::draw_popup_wallpaper_layer(
                dc,
                &factory,
                popup_hwnd,
                mon_bounds,
                lw,
                lh,
                pop_radius_dip,
                &glass,
            );
            new_hits = draw_widget_popup(dc, &factory, &mut self.text, lw, lh, &mut bundle, &tok)?;
            Self::draw_popup_rim(dc, lw, lh, pop_radius_dip, &tok)?;
            Ok(())
        })?;
        self.widget_timer = bundle.timer;
        self.widget_hits = new_hits;
        if wid == "notes" {
            self.sync_notes_edit();
        }
        Ok(())
    }

    pub(super) fn dispatch_widget_action(&mut self, action: WidgetAction) {
        use crate::widgets::timer::{TIMER_PRESETS_SEC, monotonic_now_ms};
        match action {
            WidgetAction::OpenSettings => {
                self.open_settings_window(SettingsPage::MenuBar);
            }
            WidgetAction::OpenTool(sub_wid) => {
                let anchor = self
                    .hits
                    .iter()
                    .find(|h| h.wid == "tools")
                    .map(|h| h.rect)
                    .unwrap_or_else(|| {
                        Rect::new(self.screen_w - 140.0, 0.0, 68.0, self.bar_height)
                    });
                self.close_popup();
                if self.toggle_popup_for(sub_wid, anchor).is_ok()
                    && let Some(ref h) = self.popup_host
                {
                    let mode = self.effective_motion_mode();
                    let scale = self.dpi.max(96) as f32 / 96.0;
                    let _ = h.play_tool_transition(mode, scale);
                }
            }
            WidgetAction::OpenDateTimeSettings => {
                self.close_popup();
                let _ = open_windows_settings("datetime");
            }
            WidgetAction::CopyTodayIso => {
                let lt = unsafe { GetLocalTime() };
                let today = SimpleDate {
                    year: lt.wYear as i32,
                    month: lt.wMonth as u32,
                    day: lt.wDay as u32,
                };
                let target = self.clock_ui.selected_date.unwrap_or(today);
                let iso = crate::widgets::clock::format_iso_date(target);
                let _ = copy_text_to_clipboard(self.bar_hwnd, &iso);
                self.clock_ui.anim.trigger_copied();
                self.sync_clock_anim_timer();
                let _ = self.render_widget_for("clock");
            }
            WidgetAction::CalendarPrevMonth => {
                let lt = unsafe { GetLocalTime() };
                let (mut y, mut m) = self
                    .widget_cal_view
                    .unwrap_or((lt.wYear as i32, lt.wMonth as u32));
                if m <= 1 {
                    y -= 1;
                    m = 12;
                } else {
                    m -= 1;
                }
                self.widget_cal_view = Some((y, m));
                self.clock_ui.anim.trigger_month_slide(-1);
                self.sync_clock_anim_timer();
                let _ = self.render_widget_for("clock");
            }
            WidgetAction::CalendarNextMonth => {
                let lt = unsafe { GetLocalTime() };
                let (mut y, mut m) = self
                    .widget_cal_view
                    .unwrap_or((lt.wYear as i32, lt.wMonth as u32));
                if m >= 12 {
                    y += 1;
                    m = 1;
                } else {
                    m += 1;
                }
                self.widget_cal_view = Some((y, m));
                self.clock_ui.anim.trigger_month_slide(1);
                self.sync_clock_anim_timer();
                let _ = self.render_widget_for("clock");
            }
            WidgetAction::CalendarToday => {
                self.widget_cal_view = None;
                self.clock_ui.selected_date = None;
                self.clock_ui.anim.trigger_month_slide(0);
                self.sync_clock_anim_timer();
                let _ = self.render_widget_for("clock");
            }
            WidgetAction::CalendarSelectDay(date) => {
                let lt = unsafe { GetLocalTime() };
                let (cur_y, cur_m) = self
                    .widget_cal_view
                    .unwrap_or((lt.wYear as i32, lt.wMonth as u32));
                self.clock_ui.selected_date = Some(date);
                if (date.year, date.month) != (cur_y, cur_m) {
                    let dir = if (date.year, date.month) > (cur_y, cur_m) {
                        1
                    } else {
                        -1
                    };
                    self.widget_cal_view = Some((date.year, date.month));
                    self.clock_ui.anim.trigger_month_slide(dir);
                    self.sync_clock_anim_timer();
                }
                let _ = self.render_widget_for("clock");
            }
            WidgetAction::OpenTaskManager => {
                self.close_popup();
                let _ = open_shell_target("taskmgr.exe");
            }
            WidgetAction::ToggleDiskMode => {
                self.widget_sys_history.toggle_disk_mode();
                let _ = self.render_widget_for("sys_stats");
            }
            WidgetAction::AppMinimize
            | WidgetAction::AppToggleMaximize
            | WidgetAction::AppToggleTopmost
            | WidgetAction::AppClose => {
                if let Some(app) = self.runtime.active_app.ok_ref()
                    && app.hwnd != 0
                {
                    let target = HWND(app.hwnd as *mut _);
                    unsafe {
                        match action {
                            WidgetAction::AppMinimize => {
                                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
                                    target,
                                    windows::Win32::UI::WindowsAndMessaging::SW_MINIMIZE,
                                );
                            }
                            WidgetAction::AppToggleMaximize => {
                                let is_max =
                                    windows::Win32::UI::WindowsAndMessaging::IsZoomed(target)
                                        .as_bool();
                                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
                                    target,
                                    if is_max {
                                        windows::Win32::UI::WindowsAndMessaging::SW_RESTORE
                                    } else {
                                        windows::Win32::UI::WindowsAndMessaging::SW_MAXIMIZE
                                    },
                                );
                            }
                            WidgetAction::AppToggleTopmost => {
                                let after =
                                    if crate::services::active_app::is_window_topmost(app.hwnd) {
                                        windows::Win32::UI::WindowsAndMessaging::HWND_NOTOPMOST
                                    } else {
                                        HWND_TOPMOST
                                    };
                                let _ = SetWindowPos(
                                    target,
                                    Some(after),
                                    0,
                                    0,
                                    0,
                                    0,
                                    windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
                                        | SWP_NOACTIVATE,
                                );
                            }
                            WidgetAction::AppClose => {
                                let _ = PostMessageW(Some(target), WM_CLOSE, WPARAM(0), LPARAM(0));
                            }
                            _ => {}
                        }
                    }
                }
                self.close_popup();
                let _ = self.render_bar();
            }
            WidgetAction::CaptureRegion | WidgetAction::CaptureFullscreen => {
                if self.capture_loading {
                    return;
                }
                self.close_popup();
                self.capture_loading = true;
                let bar = self.bar_hwnd.0 as isize;
                let mon = self.monitor_bounds;
                let dpi = self.dpi;
                let tok = self.runtime.tokens();
                let accent = (tok.accent.r, tok.accent.g, tok.accent.b);
                let region_mode = matches!(action, WidgetAction::CaptureRegion);
                let tx = self.widget_tx.clone();
                unsafe {
                    let _ = ShowWindow(
                        self.bar_hwnd,
                        windows::Win32::UI::WindowsAndMessaging::SW_HIDE,
                    );
                }
                let result =
                    thread::Builder::new()
                        .name("winbar-capture".into())
                        .spawn(move || {
                            // The capture overlay owns its window/message loop on this worker.
                            // Waiting for desktop composition never blocks the bar message loop.
                            std::thread::sleep(std::time::Duration::from_millis(55));
                            let captured = std::panic::catch_unwind(|| {
                                if region_mode {
                                    crate::widgets::capture_overlay::run_capture_overlay(
                                        mon, dpi, accent,
                                    )
                                } else {
                                    crate::widgets::screenshot::capture_monitor_bgra(
                                        mon.left,
                                        mon.top,
                                        mon.right - mon.left,
                                        mon.bottom - mon.top,
                                    )
                                    .map_err(|e| tracing::warn!(error = %e, "Capture failed"))
                                    .ok()
                                }
                            })
                            .ok()
                            .flatten();
                            if tx.send(WidgetAsyncEvent::CaptureFinished(captured)).is_ok() {
                                unsafe {
                                    let _ = PostMessageW(
                                        Some(HWND(bar as *mut _)),
                                        WM_APP_WIDGET_UPDATE,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                        });
                if let Err(err) = result {
                    self.capture_loading = false;
                    unsafe {
                        let _ = ShowWindow(self.bar_hwnd, SW_SHOWNOACTIVATE);
                    }
                    tracing::warn!(error = %err, "Failed starting capture worker");
                }
            }
            WidgetAction::CaptureOpenFolder => {
                let dir = crate::widgets::screenshot::screenshots_dir();
                let _ = std::fs::create_dir_all(&dir);
                let _ = open_shell_target(&dir.to_string_lossy());
                self.close_popup();
            }
            WidgetAction::CaptureOpenRecent(idx) => {
                if let Some(item) = self.screenshot_ui.recent.get(idx) {
                    let _ = open_shell_target(&item.path.to_string_lossy());
                    self.close_popup();
                }
            }
            WidgetAction::CaptureDeleteRecent(idx) => {
                if self.screenshot_ui.confirm_delete_idx == Some(idx) {
                    self.screenshot_ui.confirm_delete_idx = None;
                    if let Some(item) = self.screenshot_ui.recent.get(idx).cloned() {
                        let dir = crate::widgets::screenshot::screenshots_dir();
                        if crate::widgets::screenshot::delete_screenshot_safe(&dir, &item.path)
                            .is_ok()
                        {
                            self.screenshot_ui.hovered_action = None;
                            self.screenshot_ui.recent =
                                crate::widgets::screenshot::scan_recent_screenshots(
                                    &dir,
                                    crate::widgets::screenshot::RECENT_GALLERY_LIMIT,
                                );
                            let _ = self.render_widget_for("screenshot");
                        }
                    }
                } else {
                    self.screenshot_ui.confirm_delete_idx = Some(idx);
                    let _ = self.render_widget_for("screenshot");
                }
            }
            WidgetAction::CaptureTool => {
                self.close_popup();
                let _ = open_shell_target("SnippingTool.exe");
            }
            WidgetAction::CaptureRecord => {
                self.close_popup();
                let _ = open_shell_target("ms-screenclip:?clippingMode=Video");
            }
            WidgetAction::ClipboardClear => {
                if self.clipboard_ui.confirm_clear {
                    self.clipboard_ui.confirm_clear = false;
                    self.widget_clipboard.clear_unpinned();
                    self.clipboard_ui.scroll_x = 0.0;
                    self.clipboard_ui.anim.scroll_x = 0.0;
                    self.clipboard_ui.anim.scroll_x_target = 0.0;
                    self.clipboard_ui.status_hint = Some("Cleared unpinned".to_owned());
                    self.clipboard_ui.anim.show_toast();
                    self.save_clipboard_encrypted_async();
                } else {
                    self.clipboard_ui.confirm_clear = true;
                    self.clipboard_ui.confirm_delete_id = None;
                }
                self.sync_clip_anim_timer();
                let _ = self.render_widget_for("clipboard");
            }
            WidgetAction::ClipboardToggleCapture => {
                self.widget_clipboard.capture_enabled = !self.widget_clipboard.capture_enabled;
                self.clipboard_ui.status_hint = Some(if self.widget_clipboard.capture_enabled {
                    "Capture resumed".to_owned()
                } else {
                    "Capture paused".to_owned()
                });
                self.clipboard_ui.anim.show_toast();
                self.sync_clip_anim_timer();
                let _ = self.render_widget_for("clipboard");
            }
            WidgetAction::ClipboardTab(flt) => {
                self.clipboard_ui.confirm_clear = false;
                self.clipboard_ui.confirm_delete_id = None;
                self.clipboard_ui.filter = flt;
                self.clipboard_ui.scroll_x = 0.0;
                self.clipboard_ui.anim.scroll_x_target = 0.0;
                let (tx, tw) = crate::widgets::render::utility::clipboard_tab_rect(flt);
                self.clipboard_ui.anim.set_tab_target(tx, tw);
                self.sync_clip_anim_timer();
                let _ = self.render_widget_for("clipboard");
            }
            WidgetAction::ClipboardFocusSearch => {
                self.clipboard_ui.search_focused = true;
                self.clipboard_ui.anim.caret_phase = 0.0;
                self.sync_clip_anim_timer();
                let _ = self.render_widget_for("clipboard");
            }
            WidgetAction::ClipboardClearSearch => {
                self.clipboard_ui.search_query.clear();
                self.clipboard_ui.anim.scroll_x_target = 0.0;
                self.sync_clip_anim_timer();
                let _ = self.render_widget_for("clipboard");
            }
            WidgetAction::ClipboardPin(id) => {
                let mode = self.effective_motion_mode();
                if self.widget_clipboard.toggle_pin(id) {
                    self.clipboard_ui.anim.trigger_pin_pop(id, mode);
                    self.save_clipboard_encrypted_async();
                    self.sync_clip_anim_timer();
                    let _ = self.render_widget_for("clipboard");
                }
            }
            WidgetAction::ClipboardDelete(id) => {
                if self.clipboard_ui.confirm_delete_id == Some(id) {
                    self.clipboard_ui.confirm_delete_id = None;
                    if self.widget_clipboard.delete_entry(id) {
                        self.save_clipboard_encrypted_async();
                        self.clipboard_ui.hovered_action = None;
                        self.clipboard_ui.status_hint = Some("Deleted".to_owned());
                        self.clipboard_ui.anim.show_toast();
                        self.sync_clip_anim_timer();
                    }
                } else {
                    self.clipboard_ui.confirm_delete_id = Some(id);
                    self.clipboard_ui.confirm_clear = false;
                }
                let _ = self.render_widget_for("clipboard");
            }
            WidgetAction::ClipboardOpenLink(id) => {
                if let Some(url) = self
                    .widget_clipboard
                    .entry_by_id(id)
                    .map(|e| e.content.clone())
                {
                    let _ = open_shell_target(&url);
                    self.close_popup();
                }
            }
            WidgetAction::ClipboardCopyId(id) => {
                if let Some(entry) = self.widget_clipboard.entry_by_id(id).cloned() {
                    if entry.kind == crate::widgets::clipboard::ClipboardKind::Image {
                        if let Some(ref bytes) = entry.image_bytes {
                            let _ = crate::widgets::clipboard::write_os_clipboard_image_png(
                                self.bar_hwnd.0 as isize,
                                bytes,
                            );
                        }
                    } else {
                        let _ = copy_text_to_clipboard(self.bar_hwnd, &entry.content);
                    }
                }
                self.close_popup();
            }
            WidgetAction::ClipboardCopyIndex(idx) => {
                if let Some(txt) = self.widget_clipboard.items().get(idx).cloned() {
                    let _ = copy_text_to_clipboard(self.bar_hwnd, &txt);
                }
                self.close_popup();
            }
            WidgetAction::TimerToggle => {
                let now = monotonic_now_ms();
                let mode = self.effective_motion_mode();
                self.timer_ui.anim.trigger_press(mode);
                if self.widget_timer.status == crate::widgets::timer::TimerStatus::Running {
                    self.widget_timer.pause(now);
                } else {
                    self.widget_timer.start(now);
                    self.timer_ui.anim.trigger_start_pulse(mode);
                }
                self.timer_ui
                    .anim
                    .set_bar_width_target(Self::timer_bar_width_for(self.widget_timer.status));
                self.sync_timer_anim_timer();
                let _ = self.render_widget_for("timer");
                let _ = self.render_bar();
            }
            WidgetAction::TimerReset => {
                let mode = self.effective_motion_mode();
                self.timer_ui.anim.trigger_press(mode);
                self.widget_timer.reset();
                if let Some(prev_dnd) = self.focus_prev_dnd.take() {
                    let _ = crate::services::system_actions::set_dnd_state(prev_dnd);
                }
                self.timer_ui
                    .anim
                    .set_bar_width_target(Self::timer_bar_width_for(self.widget_timer.status));
                self.sync_timer_anim_timer();
                if self.popups.active_widget() == Some("user") {
                    let _ = self.render_widget_for("user");
                } else {
                    let _ = self.render_widget_for("timer");
                }
                let _ = self.render_bar();
            }
            WidgetAction::TimerPreset(idx) => {
                if let Some((_, secs)) = TIMER_PRESETS_SEC.get(idx) {
                    self.widget_timer = TimerState::new_seconds(*secs);
                    self.timer_ui.anim.tab_target = 0.0;
                    self.timer_ui
                        .anim
                        .set_bar_width_target(Self::timer_bar_width_for(self.widget_timer.status));
                    self.sync_timer_anim_timer();
                    let _ = self.render_widget_for("timer");
                    let _ = self.render_bar();
                }
            }
            WidgetAction::TimerPhase(phase) => {
                self.widget_timer.set_phase(phase);
                self.timer_ui.anim.tab_target = phase.tab_index();
                self.timer_ui
                    .anim
                    .set_bar_width_target(Self::timer_bar_width_for(self.widget_timer.status));
                self.sync_timer_anim_timer();
                let _ = self.render_widget_for("timer");
                let _ = self.render_bar();
            }
            WidgetAction::TimerAdjust(delta_sec) => {
                self.widget_timer
                    .adjust_seconds(delta_sec, monotonic_now_ms());
                self.sync_timer_anim_timer();
                let _ = self.render_widget_for("timer");
                let _ = self.render_bar();
            }
            WidgetAction::WeatherToggleUnit => {
                let mut next_cfg = self.runtime.config().clone();
                match self.widget_weather_unit {
                    WeatherUnit::Celsius => {
                        self.widget_weather_unit = WeatherUnit::Fahrenheit;
                        next_cfg.weather_unit = crate::config::schema::WeatherUnit::F;
                    }
                    WeatherUnit::Fahrenheit => {
                        self.widget_weather_unit = WeatherUnit::Celsius;
                        next_cfg.weather_unit = crate::config::schema::WeatherUnit::C;
                    }
                }
                let _ = self.runtime.store.apply_change(next_cfg, Instant::now());
                let cfg_clone = self.runtime.config().clone();
                let cfg_path = self.runtime.data_dir.join("config.json");
                let _ = self.bg_pool.spawn(move || {
                    if let Ok(json) = serde_json::to_string_pretty(&cfg_clone) {
                        let _ = crate::config::storage::atomic_write_text(&cfg_path, &json, false);
                    }
                });
                let _ = self.render_bar();
                let _ = self.render_widget_for("weather");
            }
            WidgetAction::WeatherRefresh => {
                self.spawn_weather_fetch(None);
                let _ = self.render_widget_for("weather");
            }
            WidgetAction::WeatherToggleSearch => {
                self.weather_ui.search_open = !self.weather_ui.search_open;
                if !self.weather_ui.search_open {
                    self.weather_ui.search_query.clear();
                    self.weather_ui.search_results.clear();
                    self.weather_ui.search_loading = false;
                }
                self.sync_weather_anim_timer();
                let _ = self.render_widget_for("weather");
            }
            WidgetAction::WeatherSelectCity(idx) => {
                if let Some(city) = self.weather_ui.search_results.get(idx).cloned() {
                    self.weather_ui.search_open = false;
                    self.weather_ui.search_query.clear();
                    self.weather_ui.search_results.clear();
                    self.weather_ui.search_loading = false;
                    self.spawn_weather_fetch(Some((city.lat, city.lon, city.name)));
                    let _ = self.render_widget_for("weather");
                }
            }
            WidgetAction::WeatherUseAutoLocation => {
                self.weather_ui.search_open = false;
                self.weather_ui.search_query.clear();
                self.weather_ui.search_results.clear();
                self.weather_ui.search_loading = false;
                if let Some(ref mut c) = self.widget_weather_cache {
                    c.lat = None;
                    c.lon = None;
                }
                self.spawn_weather_fetch(None);
                let _ = self.render_widget_for("weather");
            }
            WidgetAction::NoteNew => {
                self.flush_notes_save();
                self.widget_notes_cache.add_note();
                self.notes_copied_toast = false;
                self.set_notes_edit_text("");
                let _ = self.render_widget_for("notes");
            }
            WidgetAction::NoteSelect(id) => {
                self.flush_notes_save();
                if self.widget_notes_cache.select_note(id) {
                    self.notes_copied_toast = false;
                    self.set_notes_edit_text(&self.widget_notes_cache.text);
                    let _ = self.render_widget_for("notes");
                }
            }
            WidgetAction::NoteCopy => {
                if let Some(txt) = self.read_notes_edit_text() {
                    self.widget_notes_cache.set_text(txt);
                }
                let _ = copy_text_to_clipboard(self.bar_hwnd, &self.widget_notes_cache.text);
                self.notes_copied_toast = true;
                let _ = self.render_widget_for("notes");
            }
            WidgetAction::NoteDelete(id) => {
                if self.widget_notes_cache.confirm_delete_id == Some(id) {
                    self.widget_notes_cache.delete_note(id);
                    let path = self.runtime.data_dir.join("notes.json");
                    let _ = self.widget_notes_cache.save_atomic(&path);
                    self.set_notes_edit_text(&self.widget_notes_cache.text);
                } else {
                    self.widget_notes_cache.confirm_delete_id = Some(id);
                }
                let _ = self.render_widget_for("notes");
            }
            WidgetAction::ShelfAddFile => {
                self.cc_suspend_dismiss = true;
                let picked = crate::widgets::shelf::pick_files_dialog(self.bar_hwnd.0 as isize);
                self.cc_suspend_dismiss = false;
                if !picked.is_empty() {
                    for p in picked {
                        self.widget_shelf.add_path(&p);
                    }
                    self.save_shelf_async();
                    let _ = self.render_widget_for("notes");
                }
            }
            WidgetAction::ShelfOpen(id) => {
                if let Some(item) = self.widget_shelf.get(id)
                    && item.exists()
                {
                    let _ = open_shell_target(&item.path);
                    self.close_popup();
                }
            }
            WidgetAction::ShelfRemove(id) => {
                if self.widget_shelf.remove(id) {
                    self.save_shelf_async();
                    let _ = self.render_widget_for("notes");
                }
            }
            WidgetAction::ShelfClear => {
                if self.widget_shelf.confirm_clear {
                    self.widget_shelf.clear();
                    self.save_shelf_async();
                } else {
                    self.widget_shelf.confirm_clear = true;
                }
                let _ = self.render_widget_for("notes");
            }
            WidgetAction::UserInstallUpdate => {
                self.trigger_bar_update_install();
            }
            WidgetAction::UserCheckUpdate => {
                self.trigger_bar_update_check();
            }
            WidgetAction::HomeTab(tab) => {
                let mode = self.effective_motion_mode();
                self.home_panel.on_tab_changed(tab, mode);
                self.sync_master_anim_timer();
                let _ = self.render_widget_for("user");
            }
            WidgetAction::HomeStartFocus => {
                if self.focus_prev_dnd.is_none() {
                    self.focus_prev_dnd = Some(crate::services::system_actions::get_dnd_state());
                }
                let _ = crate::services::system_actions::set_dnd_state(true);
                self.widget_timer = crate::widgets::timer::TimerState::new_seconds(25 * 60);
                self.widget_timer.phase = crate::widgets::timer::TimerPhase::Focus;
                self.widget_timer
                    .start(crate::widgets::timer::monotonic_now_ms());
                self.sync_timer_anim_timer();
                let _ = self.render_bar();
                let _ = self.render_widget_for("user");
            }
            WidgetAction::HomeStartTimer(secs) => {
                self.widget_timer = crate::widgets::timer::TimerState::new_seconds(secs);
                self.widget_timer
                    .start(crate::widgets::timer::monotonic_now_ms());
                self.sync_timer_anim_timer();
                let _ = self.render_bar();
                let _ = self.render_widget_for("user");
            }
            WidgetAction::HomeTimerBumpMin => {
                self.widget_timer
                    .adjust_seconds(60, crate::widgets::timer::monotonic_now_ms());
                self.sync_timer_anim_timer();
                let _ = self.render_bar();
                let _ = self.render_widget_for("user");
            }
            WidgetAction::HomeCopyClip(id) => {
                if let Some(entry) = self.widget_clipboard.entry_by_id(id).cloned() {
                    match entry.kind {
                        crate::widgets::clipboard::ClipboardKind::Image => {
                            if let Some(ref png) = entry.image_bytes
                                && crate::widgets::clipboard::write_os_clipboard_image_png(
                                    self.bar_hwnd.0 as isize,
                                    png,
                                )
                                .is_ok()
                            {
                                self.self_copy_clipboard_sequence = Some(unsafe {
                                    windows::Win32::System::DataExchange::GetClipboardSequenceNumber(
                                    )
                                });
                            }
                        }
                        crate::widgets::clipboard::ClipboardKind::Files => {
                            let joined = entry.file_paths.join("\r\n");
                            if !joined.is_empty() {
                                let _ = copy_text_to_clipboard(self.bar_hwnd, &joined);
                            }
                        }
                        _ => {
                            let _ = copy_text_to_clipboard(self.bar_hwnd, &entry.content);
                        }
                    }
                    self.home_panel.trigger_copied(id);
                    self.sync_master_anim_timer();
                    let _ = self.render_widget_for("user");
                }
            }
            WidgetAction::HomePreviewClip(id) => {
                let mode = self.effective_motion_mode();
                self.home_panel.open_preview(id, mode);
                self.sync_master_anim_timer();
                let _ = self.render_widget_for("user");
            }
            WidgetAction::HomeClosePreview => {
                let mode = self.effective_motion_mode();
                self.home_panel.close_preview(mode);
                self.sync_master_anim_timer();
                let _ = self.render_widget_for("user");
            }
            WidgetAction::HomeDragClip(id) => {
                self.start_clipboard_entry_drag(id);
            }
            WidgetAction::HomePinClip(id) => {
                if self.widget_clipboard.toggle_pin(id) {
                    self.save_clipboard_encrypted_async();
                    let _ = self.render_widget_for("user");
                }
            }
            WidgetAction::HomeDeleteClip(id) => {
                if self.widget_clipboard.delete_entry(id) {
                    if self.home_panel.preview_clip_id == Some(id) {
                        self.home_panel.clear_preview_immediate();
                    }
                    self.home_hovered = None;
                    self.save_clipboard_encrypted_async();
                    let _ = self.render_widget_for("user");
                }
            }
            WidgetAction::HomeOpenClip(id) => {
                if let Some(entry) = self.widget_clipboard.entry_by_id(id).cloned() {
                    match entry.kind {
                        crate::widgets::clipboard::ClipboardKind::Link => {
                            let _ = open_shell_target(&entry.content);
                            self.close_popup();
                        }
                        crate::widgets::clipboard::ClipboardKind::Files => {
                            if let Some(p) = entry.file_paths.first() {
                                let _ = open_shell_target(p);
                                self.close_popup();
                            }
                        }
                        crate::widgets::clipboard::ClipboardKind::Image => {
                            if let Some(ref png) = entry.image_bytes {
                                let p = std::env::temp_dir()
                                    .join(format!("InfinityBar-preview-{}.png", entry.id));
                                if std::fs::write(&p, png).is_ok() {
                                    let _ = open_shell_target(&p.to_string_lossy());
                                    self.close_popup();
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            WidgetAction::HomeOpenAllClipboard => {
                let anchor = self
                    .hits
                    .iter()
                    .find(|h| h.wid == "user")
                    .map(|h| h.rect)
                    .unwrap_or_else(|| Rect::new(12.0, 0.0, 120.0, self.window_height));
                let _ = self.toggle_popup_for("clipboard", anchor);
            }
            WidgetAction::HomeClearStash => {
                if self.home_panel.confirm_clear_stash {
                    self.home_panel.confirm_clear_stash = false;
                    self.home_panel.clear_preview_immediate();
                    self.widget_clipboard.clear_unpinned();
                    self.save_clipboard_encrypted_async();
                } else {
                    self.home_panel.confirm_clear_stash = true;
                }
                let _ = self.render_widget_for("user");
            }
            WidgetAction::HomeTodoToggle(id) => {
                if self.todos.toggle(id) {
                    self.todos.save(&self.runtime.data_dir.join("todos.json"));
                    let _ = self.render_widget_for("user");
                }
            }
            WidgetAction::HomeTodoDelete(id) => {
                if self.todos.delete(id) {
                    self.todos.save(&self.runtime.data_dir.join("todos.json"));
                    let _ = self.render_widget_for("user");
                }
            }
            WidgetAction::HomeClearDoneTodos => {
                if self.todos.clear_done() {
                    self.todos.save(&self.runtime.data_dir.join("todos.json"));
                    let _ = self.render_widget_for("user");
                }
            }
            WidgetAction::HomeFocusTodoInput => {
                self.home_panel.todo_focused = true;
                self.home_panel.caret_phase = 0.0;
                self.sync_master_anim_timer();
                if let Some(ph) = self.popup_hwnd {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(ph);
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(ph));
                    }
                }
                let _ = self.render_widget_for("user");
            }
            WidgetAction::HomeAddTodoSubmit => {
                let draft = std::mem::take(&mut self.home_panel.todo_draft);
                if self.todos.add(&draft) {
                    self.todos.save(&self.runtime.data_dir.join("todos.json"));
                    self.home_panel.trigger_todo_added();
                }
                self.home_panel.todo_focused = true;
                self.home_panel.caret_phase = 0.0;
                self.sync_master_anim_timer();
                let _ = self.render_widget_for("user");
            }
            WidgetAction::UserLock
            | WidgetAction::UserSleep
            | WidgetAction::UserRestart
            | WidgetAction::UserShutdown => {}
        }
    }

    /// Native Windows OLE drag-and-drop for any clipboard entry (shared by Clipboard & Home Panel).
    /// Keeps temp share files for 24 hours so async drop targets (Discord, WhatsApp, Chrome,
    /// Antigravity, Slack) can finish reading the dropped path after `DoDragDrop` returns.
    pub(super) fn start_clipboard_entry_drag(&mut self, id: u64) {
        let Some(entry) = self.widget_clipboard.entry_by_id(id).cloned() else {
            return;
        };
        if !matches!(
            entry.kind,
            crate::widgets::clipboard::ClipboardKind::Image
                | crate::widgets::clipboard::ClipboardKind::Files
        ) {
            self.cc_suspend_dismiss = true;
            let owner = self.popup_hwnd.unwrap_or(self.bar_hwnd);
            let result =
                crate::widgets::clipboard::start_text_drag_drop(owner.0 as isize, &entry.content);
            self.cc_suspend_dismiss = false;
            if let Err(error) = result {
                tracing::warn!(%error, "Clipboard text drag failed");
            }
            return;
        }
        let temp_dir = std::env::temp_dir();
        if let Ok(rd) = std::fs::read_dir(&temp_dir) {
            let max_age = std::time::Duration::from_secs(24 * 60 * 60);
            for item in rd.flatten() {
                let name = item.file_name();
                let s = name.to_string_lossy();
                if s.starts_with("WinBar-share-")
                    && let Ok(meta) = item.metadata()
                    && let Ok(modified) = meta.modified()
                    && modified.elapsed().is_ok_and(|age| age > max_age)
                {
                    let _ = std::fs::remove_file(item.path());
                }
            }
        }
        let share_path = match entry.kind {
            crate::widgets::clipboard::ClipboardKind::Files => {
                entry.file_paths.first().map(std::path::PathBuf::from)
            }
            crate::widgets::clipboard::ClipboardKind::Image => {
                entry.image_bytes.as_ref().and_then(|bytes| {
                    let p = temp_dir.join(format!("WinBar-share-{}.png", entry.id));
                    std::fs::write(&p, bytes).ok().map(|_| p)
                })
            }
            _ => None,
        };
        if let Some(p) = share_path {
            self.cc_suspend_dismiss = true;
            if let Err(err) =
                crate::widgets::screenshot::start_file_drag_drop(self.bar_hwnd.0 as isize, &p)
            {
                tracing::warn!(error = %err, "Clipboard drag-to-share failed");
            }
            self.cc_suspend_dismiss = false;
        }
    }

    /// Applies Windows taskbar customization (tray/clock hide, cleanup, rounded pill) safely.
    pub(super) fn apply_live_taskbar_settings(&self) {
        let cfg = self.runtime.config();
        let jpath = self.runtime.data_dir.join("taskbar_journal.json");
        crate::taskbar::live::apply_taskbar_from_config(
            &jpath,
            cfg.taskbar_restore_on_exit,
            cfg.taskbar_hide_tray,
            cfg.taskbar_hide_clock,
            cfg.taskbar_pill_mode,
            cfg.taskbar_autofit_pill,
            cfg.taskbar_pill_radius,
            cfg.taskbar_pill_padding,
            cfg.taskbar_search_mode,
            cfg.taskbar_hide_task_view,
            cfg.taskbar_hide_widgets,
            cfg.taskbar_alignment,
            cfg.taskbar_size,
            cfg.taskbar_combine,
            cfg.taskbar_auto_hide,
        );
    }

    pub(super) fn open_settings_window(&mut self, page: SettingsPage) {
        self.close_popup();
        let dark = self.runtime.tokens().is_dark;
        match open_live_settings_window(
            self.settings_hwnd,
            Some(self.bar_hwnd),
            page,
            &self.runtime.data_dir,
            self.runtime.config().clone(),
            self.dpi,
            dark,
            self.transparency_on,
            false,
            None,
        ) {
            Ok(hwnd) => {
                self.settings_hwnd = Some(hwnd);
            }
            Err(err) => {
                tracing::error!(error = %err, "Failed opening standalone Settings window");
            }
        }
    }

    pub(super) fn reposition_for_display_change(&mut self) {
        let monitors = enumerate_monitors();
        let target_key = self.runtime.config().display_target.clone();
        let Some(target) = select_target_monitor(&monitors, &target_key) else {
            return;
        };
        let new_dpi = target.dpi.max(96);
        let scale = new_dpi as f32 / 96.0;
        let screen_w_px = (target.bounds.right - target.bounds.left).max(1);
        let win_h_px = (self.window_height * scale).round().max(1.0) as i32;
        let new_screen_w = screen_w_px as f32 / scale;
        let changed = self.dpi != new_dpi
            || self.monitor_bounds.left != target.bounds.left
            || self.monitor_bounds.top != target.bounds.top
            || self.monitor_bounds.right != target.bounds.right
            || self.monitor_bounds.bottom != target.bounds.bottom;
        if !changed {
            return;
        }
        self.dpi = new_dpi;
        self.monitor_bounds = target.bounds;
        self.screen_w = new_screen_w;
        self.screen_y = target.bounds.top;
        self.work_area = Rect::new(
            0.0,
            self.window_height,
            new_screen_w,
            (target.work_area.bottom - target.bounds.top).max(1) as f32 / scale
                - self.window_height,
        );
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
                self.bar_hwnd,
                None,
                target.bounds.left,
                target.bounds.top,
                screen_w_px,
                win_h_px,
                windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER
                    | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
            );
        }
        let _ = self.host.resize(screen_w_px as u32, win_h_px as u32, 0.0);
        if let Some(ref ab) = self._appbar {
            ab.update_pos(target.bounds, win_h_px);
        }
        if let Some(active) = self.popups.active_widget().map(str::to_owned)
            && let Some(ph) = self.popup_hwnd
        {
            let (pw, ph_dip) = self.popup_dimensions_for(&active);
            self.popup_w_dip = pw;
            self.popup_h_dip = ph_dip;
            let wp = (pw * scale).round().max(1.0) as i32;
            let hp = (ph_dip * scale).round().max(1.0) as i32;
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
                    ph,
                    None,
                    0,
                    0,
                    wp,
                    hp,
                    windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
                );
            }
            if let Some(ref mut host) = self.popup_host {
                let r_px = Self::popup_corner_radius(self.runtime.config().corner_style) * scale;
                let _ = host.resize(wp as u32, hp as u32, r_px);
            }
        }
    }

    pub(super) fn apply_reloaded_settings(&mut self) {
        let prev_theme = self.runtime.config().theme_mode;
        let prev_hotkey = self.runtime.config().spotlight_hotkey;
        let prev_display = self.runtime.config().display_target.clone();
        self.runtime.store.reload();
        self.runtime.bar_style_override = None;
        let (new_theme, new_h, reserve_want, new_hotkey, new_display, recents_on, weather_u) = {
            let cfg = self.runtime.config();
            (
                cfg.theme_mode,
                cfg.bar_height.clamp(22, 48) as f32,
                !self.disable_appbar && !self.safe_mode && cfg.reserve_screen_space,
                cfg.spotlight_hotkey,
                cfg.display_target.clone(),
                cfg.spotlight_recents,
                cfg.weather_unit,
            )
        };
        if new_theme != prev_theme {
            self.runtime.theme_mode_override = None;
        }
        self.runtime.invalidate_theme_cache();
        let new_pad = match self.runtime.effective_bar_style() {
            BarStyle::Docked => 0.0,
            BarStyle::Floating | BarStyle::Islands => 4.0,
        };
        let new_win_h = new_h + new_pad * 2.0;
        self.widget_weather_unit = match weather_u {
            crate::config::schema::WeatherUnit::C => WeatherUnit::Celsius,
            crate::config::schema::WeatherUnit::F => WeatherUnit::Fahrenheit,
        };
        let scale = self.dpi.max(96) as f32 / 96.0;
        let h_px = (new_win_h * scale).round().max(1.0) as i32;
        let size_changed =
            (new_h - self.bar_height).abs() > 0.1 || (new_pad - self.top_pad).abs() > 0.1;
        if size_changed {
            self.bar_height = new_h;
            self.top_pad = new_pad;
            self.window_height = new_win_h;
            self.work_area = Rect::new(
                self.work_area.x,
                new_win_h,
                self.work_area.w,
                (self.monitor_bounds.bottom - self.monitor_bounds.top).max(1) as f32 / scale
                    - new_win_h,
            );
            let w_px = (self.screen_w * scale).round().max(1.0) as i32;
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
                    self.bar_hwnd,
                    None,
                    self.monitor_bounds.left,
                    self.screen_y,
                    w_px,
                    h_px,
                    windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
                );
            }
            let _ = self.host.resize(w_px as u32, h_px as u32, 0.0);
        }
        if new_display != prev_display {
            self.reposition_for_display_change();
        }
        match (reserve_want, self._appbar.as_mut()) {
            (true, Some(ab)) if size_changed => {
                ab.update_pos(self.monitor_bounds, h_px);
            }
            (true, None) => {
                self._appbar = Some(AppBarReservation::register(
                    self.bar_hwnd,
                    self.monitor_bounds,
                    h_px,
                ));
            }
            (false, Some(_)) => {
                self._appbar = None;
            }
            _ => {}
        }
        if new_hotkey != prev_hotkey && !self.safe_mode && !self.disable_tray {
            let (ok, label, conflict) =
                super::startup::register_spotlight_hotkey(self.bar_hwnd, new_hotkey);
            self.spot_hotkey_registered = ok;
            self.spot_state.hotkey_label = label.to_owned();
            self.spot_state.hotkey_conflict = conflict;
        }
        if !recents_on {
            self.spot_state.recent_launches.clear();
        }
        self.last_clock = self.runtime.clock_parts();
        self.sync_media_spin_timer();
        if !self.safe_mode {
            self.apply_live_taskbar_settings();
        }
        let _ = self.render_bar();
        // Immediately repaint any open popup so Glass Background / Tint / Theme changes show live!
        if let Some(active) = self.popups.active_widget().map(str::to_owned) {
            match active.as_str() {
                "control_center" => {
                    let _ = self.render_cc_popup();
                }
                "media" => {
                    let _ = self.render_media_popup();
                }
                "search" => {
                    let _ = self.render_spotlight_popup();
                }
                other => {
                    let _ = self.render_widget_for(other);
                }
            }
        }
    }

    /// Computes the target bar zone (`left` / `center` / `right`), insertion index, and
    /// drop indicator X coordinate (in DIPs) for direct on-bar widget drag-and-rearrange.
    pub(super) fn compute_bar_drop_target(&self, cursor_x: f32) -> (&'static str, usize, f32) {
        let groups = crate::bar::resolve_bar_groups(&self.runtime.config().layout);
        let third = self.screen_w / 3.0;
        let (zone, list) = if cursor_x < third {
            ("left", &groups.left)
        } else if cursor_x > third * 2.0 {
            ("right", &groups.right)
        } else {
            ("center", &groups.center_items)
        };
        let mut idx = 0usize;
        let mut drop_x = match zone {
            "left" => 12.0,
            "right" => (self.screen_w - 12.0).max(12.0),
            _ => self.screen_w * 0.5,
        };
        for (i, wid) in list.iter().enumerate() {
            if let Some(hit) = self.hits.iter().find(|h| h.wid == *wid) {
                let mid = hit.rect.x + hit.rect.w * 0.5;
                if cursor_x < mid {
                    idx = i;
                    drop_x = hit.rect.x - 3.0;
                    return (zone, idx, drop_x);
                }
                idx = i + 1;
                drop_x = hit.rect.right() + 3.0;
            }
        }
        (zone, idx, drop_x)
    }

    /// Moves a dragged widget (or all 4 grouped `Tools` members atomically) into `zone`
    /// (`"left"` / `"center"` / `"right"`) at `target_idx`, persisting `config.json`.
    pub(super) fn move_bar_widget_to(&mut self, wid: &str, zone: &str, target_idx: usize) {
        let moving_ids: Vec<String> = if wid == "tools" {
            let l = &self.runtime.config().layout;
            l.left
                .iter()
                .chain(l.center.iter())
                .chain(l.right.iter())
                .filter(|id| crate::bar::is_tools_member(id))
                .cloned()
                .collect()
        } else {
            vec![wid.to_owned()]
        };
        if moving_ids.is_empty() {
            return;
        }
        let mut layout = self.runtime.config().layout.clone();
        // Materialize implicit centered clock into `layout.center` on first custom center move
        // so dragging into Center never accidentally pulls clock out of Center.
        if layout.center.is_empty() && zone == "center" {
            let clock_in_left = layout.left.iter().position(|id| id == "clock");
            let clock_in_right = layout.right.iter().position(|id| id == "clock");
            if let Some(p) = clock_in_left {
                let c = layout.left.remove(p);
                layout.center.push(c);
            } else if let Some(p) = clock_in_right {
                let c = layout.right.remove(p);
                layout.center.push(c);
            }
        }
        layout.left.retain(|id| !moving_ids.contains(id));
        layout.center.retain(|id| !moving_ids.contains(id));
        layout.right.retain(|id| !moving_ids.contains(id));
        layout.disabled.retain(|id| !moving_ids.contains(id));

        let dest = match zone {
            "left" => &mut layout.left,
            "center" => &mut layout.center,
            _ => &mut layout.right,
        };
        let insert_at = target_idx.min(dest.len());
        for (offset, id) in moving_ids.into_iter().enumerate() {
            dest.insert(insert_at + offset, id);
        }
        let mut next = self.runtime.config().clone();
        next.layout = layout;
        self.runtime.store.apply_change(next, Instant::now());
        if let Err(err) = self.runtime.store.save_now() {
            tracing::warn!(error = %err, "Failed saving rearranged bar layout");
        }
        let _ = self.render_bar();
    }

    pub(super) fn trigger_bar_update_check(&mut self) {
        let tx = self.bar_update_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let _ = std::thread::Builder::new()
            .name("winbar-v3-bar-update-check".to_owned())
            .spawn(move || {
                let out =
                    crate::updater::http::check_latest_release_https(env!("CARGO_PKG_VERSION"));
                let _ = tx.send(BarUpdateEvent::CheckResult(out));
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_BAR_UPDATE_EVENT,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
    }

    pub(super) fn trigger_bar_update_install(&mut self) {
        if self.bar_update_downloading {
            return;
        }
        let Some(avail) = self.available_update.clone() else {
            self.trigger_bar_update_check();
            return;
        };
        let Some(url) = avail.asset_url else {
            self.bar_update_status = Some("No downloadable asset URL".to_owned());
            let _ = self.render_widget_for("user");
            return;
        };
        self.bar_update_downloading = true;
        self.bar_update_progress = Some(0.0);
        self.bar_update_status = None;
        let _ = self.render_widget_for("user");

        let tx = self.bar_update_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let _ = std::thread::Builder::new()
            .name("winbar-v3-bar-update-dl".to_owned())
            .spawn(move || {
                let cancel = std::sync::atomic::AtomicBool::new(false);
                let mut last_pct: i32 = -1;
                let tx_prog = tx.clone();
                let res = crate::updater::apply::download_and_verify_update(
                    &url,
                    &avail.latest_tag,
                    avail.asset_size,
                    avail.asset_sha256.as_deref(),
                    &cancel,
                    |dl, tot| {
                        let ratio = if tot > 0 {
                            (dl as f32 / tot as f32).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let pct = (ratio * 100.0).round() as i32;
                        if pct >= last_pct + 2 {
                            last_pct = pct;
                            let _ = tx_prog.send(BarUpdateEvent::Progress(ratio));
                            unsafe {
                                let _ = PostMessageW(
                                    Some(HWND(hwnd_raw as *mut _)),
                                    WM_APP_BAR_UPDATE_EVENT,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    },
                );
                match res {
                    Ok(path) => match crate::updater::apply::apply_verified_update(&path) {
                        Ok(true) => unsafe {
                            let _ = PostMessageW(
                                Some(HWND(hwnd_raw as *mut _)),
                                WM_CLOSE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        },
                        Ok(false) => {
                            let _ = tx.send(BarUpdateEvent::InstallDevReady(format!(
                                "Verified {} (Dev build)",
                                avail.latest_tag
                            )));
                        }
                        Err(e) => {
                            let _ = tx.send(BarUpdateEvent::InstallError(e));
                        }
                    },
                    Err(e) => {
                        let _ = tx.send(BarUpdateEvent::InstallError(e));
                    }
                }
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_BAR_UPDATE_EVENT,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
    }

    pub(super) fn drain_bar_update_events(&mut self) {
        let mut redraw_bar = false;
        let mut redraw_user = false;
        while let Ok(ev) = self.bar_update_rx.try_recv() {
            match ev {
                BarUpdateEvent::CheckResult(out) => {
                    if self.bar_update_downloading {
                        continue;
                    }
                    match out {
                        crate::updater::http::UpdateCheckOutcome::Available {
                            latest_tag,
                            asset_url,
                            asset_size,
                            asset_sha256,
                            ..
                        } => {
                            let state_path = self.runtime.data_dir.join("update_state.json");
                            let u_state = crate::updater::UpdateCheckState::load(&state_path);
                            if u_state.should_show_tag(&latest_tag) {
                                self.available_update = Some(BarAvailableUpdate {
                                    latest_tag,
                                    asset_url,
                                    asset_size,
                                    asset_sha256,
                                });
                                self.bar_update_status = None;
                                redraw_bar = true;
                                redraw_user = true;
                            }
                        }
                        crate::updater::http::UpdateCheckOutcome::UpToDate { .. } => {
                            if self.available_update.take().is_some() {
                                redraw_bar = true;
                                redraw_user = true;
                            }
                        }
                        crate::updater::http::UpdateCheckOutcome::Error(_) => {}
                    }
                }
                BarUpdateEvent::Progress(p) => {
                    self.bar_update_progress = Some(p);
                    redraw_bar = true;
                    redraw_user = true;
                }
                BarUpdateEvent::InstallDevReady(msg) => {
                    self.bar_update_downloading = false;
                    self.bar_update_progress = None;
                    self.bar_update_status = Some(msg);
                    redraw_bar = true;
                    redraw_user = true;
                }
                BarUpdateEvent::InstallError(err) => {
                    self.bar_update_downloading = false;
                    self.bar_update_progress = None;
                    self.bar_update_status = Some(err);
                    redraw_bar = true;
                    redraw_user = true;
                }
            }
        }
        if redraw_bar {
            let _ = self.render_bar();
        }
        if redraw_user && self.popups.active_widget() == Some("user") {
            let (w, h) = self.popup_dimensions_for("user");
            self.popup_w_dip = w;
            self.popup_h_dip = h;
            if let Some(ph) = self.popup_hwnd {
                let scale = self.dpi.max(96) as f32 / 96.0;
                let wp = (w * scale).round() as i32;
                let hp = (h * scale).round() as i32;
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
                        ph,
                        None,
                        0,
                        0,
                        wp,
                        hp,
                        windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                            | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER
                            | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
                    );
                }
                if let Some(ref mut host) = self.popup_host {
                    let r_px =
                        Self::popup_corner_radius(self.runtime.config().corner_style) * scale;
                    let _ = host.resize(wp as u32, hp as u32, r_px);
                }
            }
            let _ = self.render_widget_for("user");
        }
    }

    pub(super) fn popup_dimensions_for(&self, wid: &str) -> (f32, f32) {
        let (raw_w, raw_h) = match wid {
            "control_center" => (CC_POPUP_W_DIP, CC_POPUP_H_DIP),
            "media" => (
                MEDIA_POPUP_W_DIP,
                if crate::media::ytdlp::is_ytdlp_ready() {
                    compute_media_popup_height(&self.runtime.media)
                } else {
                    crate::media::render::MUSIC_SETUP_HEIGHT
                },
            ),
            "search" => (SPOTLIGHT_W_DIP, SPOTLIGHT_H_DIP),
            "clock" => (356.0, 512.0),
            "sys_stats" => (356.0, 476.0),
            "user" => (
                crate::widgets::render::user_popup::HOME_POPUP_W_DIP,
                crate::widgets::render::user_popup::clipboard_popup_height(
                    self.widget_clipboard.entries().len(),
                    self.available_update.is_some()
                        || self.bar_update_downloading
                        || self.bar_update_status.is_some(),
                ),
            ),
            "active_app" => (246.0, 271.0),
            "screenshot" => (310.0, 252.0),
            "clipboard" => (660.0, 214.0),
            "timer" => (300.0, 386.0),
            "notes" => (600.0, 380.0),
            "weather" => (320.0, 456.0),
            "tools" => (300.0, 288.0),
            _ => (320.0, 180.0),
        };
        let scale = self.dpi.max(96) as f32 / 96.0;
        let work_w = (self.monitor_bounds.right - self.monitor_bounds.left).max(1) as f32 / scale;
        let work_h = (self.monitor_bounds.bottom - self.monitor_bounds.top).max(1) as f32 / scale;
        crate::bar::geometry::clamp_popup_dimensions(
            raw_w,
            raw_h,
            work_w,
            work_h,
            self.window_height,
        )
    }

    /// Centralized `PopupRouter`: opens the REAL widget popup fed by live `AppRuntime` snapshots.
    pub(super) fn toggle_popup_for(&mut self, wid: &str, anchor: Rect) -> Result<()> {
        if self.popups.toggle(wid).is_none() {
            self.begin_close_popup();
            return Ok(());
        }
        // Cleanly close any previously open popup (flushes notes, destroys edits, kills timers, clears drag state).
        if self.popup_hwnd.is_some() {
            self.close_popup();
            self.popups.toggle(wid);
        }

        self.widget_load_generation = self.widget_load_generation.wrapping_add(1);
        // Display cached content immediately; refresh disk-backed content off-thread.
        if wid == "notes" {
            self.sync_bar_anim_timer();
        }
        if wid == "user" {
            if self.effective_motion_mode() != crate::render::anim::MotionMode::Reduced {
                self.user_spin_t = 0.0;
                self.sync_master_anim_timer();
            } else {
                self.user_spin_t = 1.0;
            }
        }
        if wid == "screenshot" {
            self.screenshot_ui.hovered_action = None;
            self.screenshot_ui.confirm_delete_idx = None;
            self.screenshot_ui.status_hint = None;
            let tx = self.widget_tx.clone();
            let worker_hwnd = self.bar_hwnd.0 as isize;
            let generation = self.widget_load_generation;
            let _ = self.bg_pool.spawn(move || {
                let _apt = ApartmentGuard::init_mta("gallery-decode").ok();
                let items = crate::widgets::screenshot::scan_recent_screenshots(
                    &crate::widgets::screenshot::screenshots_dir(),
                    crate::widgets::screenshot::RECENT_GALLERY_LIMIT,
                );
                for item in &items {
                    if let Some(bytes) = &item.bytes {
                        let _ = crate::media::art::extract_dominant_color(bytes);
                    }
                }
                let _ = tx.try_send(WidgetAsyncEvent::Gallery { generation, items });
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(worker_hwnd as *mut _)),
                        WM_APP_WIDGET_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
        }
        let (pw, ph) = self.popup_dimensions_for(wid);
        let scale = self.dpi.max(96) as f32 / 96.0;
        let placed = if wid == "search" {
            // Always launch Spotlight dead-center horizontally at the 22% golden vertical position!
            let mon_w_dip =
                (self.monitor_bounds.right - self.monitor_bounds.left).max(1) as f32 / scale;
            let mon_h_dip =
                (self.monitor_bounds.bottom - self.monitor_bounds.top).max(1) as f32 / scale;
            let x = ((mon_w_dip - pw) * 0.5).max(8.0);
            let y = (mon_h_dip * 0.22)
                .clamp(self.window_height + 16.0, (mon_h_dip - ph - 24.0).max(16.0));
            Rect::new(x, y, pw, ph)
        } else {
            // Sit snugly flush beneath the bar pill (`3 DIP` seam) so expand-morph feels attached like v4.
            place_popup_below(anchor, pw, ph, self.work_area, 3.0)
        };
        let x_px = self.monitor_bounds.left + (placed.x * scale).round() as i32;
        let y_px = self.screen_y + (placed.y * scale).round() as i32;
        let w_px = (placed.w * scale).round().max(1.0) as u32;
        let h_px = (placed.h * scale).round().max(1.0) as u32;

        let hmod = unsafe { GetModuleHandleW(None) }.map_err(|err| WinBarError::Window {
            operation: "GetModuleHandleW(Popup)",
            win_error: err.code().0 as u32,
        })?;
        let cls = HSTRING::from(POPUP_CLASS);
        let title = HSTRING::from("WinBar");
        let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(popup_wnd_proc),
            hInstance: HINSTANCE(hmod.0),
            hCursor: cursor,
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        REGISTER_POPUP_CLASS.call_once(|| unsafe {
            let _ = RegisterClassExW(&wc);
        });
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                &cls,
                &title,
                WS_POPUP,
                x_px,
                y_px,
                w_px as i32,
                h_px as i32,
                None,
                None,
                Some(HINSTANCE(hmod.0)),
                None,
            )
        }
        .map_err(|err| WinBarError::Window {
            operation: "CreateWindowExW(Popup)",
            win_error: err.code().0 as u32,
        })?;

        let pop_radius_dip = Self::popup_corner_radius(self.runtime.config().corner_style);
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, self.bar_hwnd.0 as isize);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                x_px,
                y_px,
                w_px as i32,
                h_px as i32,
                SWP_NOACTIVATE,
            );
        }
        // Disable DWM's 8px corner override so CompositionHost's crisp anti-aliased rounded clip
        // (`22 DIP` in Rounded mode) owns both the saturated glass backdrop and outer edge cleanly.
        crate::render::win32_blur::apply_window_corner_preference(hwnd, 0.0);

        let host = CompositionHost::new_with_options(
            hwnd,
            &self.gpu,
            w_px,
            h_px,
            pop_radius_dip * scale,
            true,
        )?;
        let lw = placed.w;
        let lh = placed.h;
        self.popup_hwnd = Some(hwnd);
        self.popup_host = Some(host);
        self.popup_w_dip = lw;
        self.popup_h_dip = lh;
        let pill_h_dip = (anchor.h - 6.0).clamp(18.0, 26.0);
        let ax_px = (anchor.x - placed.x) * scale;
        let aw_px = anchor.w.max(28.0) * scale;
        let ah_px = pill_h_dip * scale;
        let ar_px = pill_h_dip * 0.5 * scale;
        self.popup_anchor_px = Some((ax_px, aw_px, ah_px, ar_px));
        self.popup_opened_at = Some(Instant::now());
        if wid == "sys_stats" {
            self.spawn_widget_drives_refresh();
        } else if wid == "notes" {
            self.notes_hovered = None;
            self.notes_copied_toast = false;
            self.tools_hovered = None;
            self.widget_shelf.confirm_clear = false;
            self.widget_notes_cache.confirm_delete_id = None;
            let path = self.runtime.data_dir.join("shelf.json");
            let tx = self.widget_tx.clone();
            let worker_hwnd = self.bar_hwnd.0 as isize;
            let generation = self.widget_load_generation;
            let _ = self.bg_pool.spawn(move || {
                let state = crate::widgets::shelf::ShelfState::load_from(&path);
                let _ = tx.try_send(WidgetAsyncEvent::Shelf { generation, state });
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(worker_hwnd as *mut _)),
                        WM_APP_WIDGET_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
            self.spawn_notes_load();
            unsafe {
                #[link(name = "shell32")]
                unsafe extern "system" {
                    fn DragAcceptFiles(hwnd: *mut core::ffi::c_void, f_accept: i32);
                }
                DragAcceptFiles(hwnd.0, 1);
            }
        } else if wid == "weather" {
            let mode = self.effective_motion_mode();
            self.weather_ui.hovered_action = None;
            self.weather_ui.search_open = false;
            self.weather_ui.anim.trigger_popup_open(mode);
            self.spawn_weather_cache_load();
            self.sync_weather_anim_timer();
        }

        match wid {
            "control_center" => {
                // Non-blocking: display cached telemetry immediately; background workers refresh.
                self.cc_state.wifi = self.runtime.wifi.clone();
                self.cc_state.wifi_radio = self.runtime.wifi_radio.clone();
                self.cc_state.bt_radio = self.runtime.bt_radio.clone();
                self.cc_state.audio = self.runtime.audio.clone();
                self.cc_state.brightness = self.runtime.brightness.clone();
                self.cc_state.battery = self.runtime.battery.clone();
                self.cc_state.media = ServiceOutcome::Success(self.runtime.media.snapshot.clone());
                self.cc_state.dnd_on = get_dnd_state();
                self.cc_state.night_light_on = get_night_light_state();
                match self.cc_state.page {
                    ControlCenterPage::Main => {
                        self.spawn_cc_bt_scan(false);
                        self.spawn_cc_mixer_refresh();
                    }
                    ControlCenterPage::Wifi => {
                        self.spawn_cc_wifi_scan(false);
                    }
                    ControlCenterPage::Bluetooth => {
                        self.spawn_cc_bt_scan(true);
                    }
                    ControlCenterPage::Mixer => {
                        self.spawn_cc_mixer_refresh();
                    }
                }
                let (wifi_on, bt_on, tiles) = self.cc_anim_inputs();
                self.cc_state.anim.seed_controls(wifi_on, bt_on, tiles);
                self.render_cc_popup()?;
                self.sync_cc_anim_timer();
            }
            "media" => {
                if !self.runtime.media.local_active {
                    self.spawn_smtc_refresh();
                }
                self.prepare_media_popup_resources();
                if let Some(audio) = self.runtime.audio.ok_ref()
                    && !self.runtime.media.local_active
                {
                    self.runtime.media.volume_pct = audio.volume_pct;
                    self.runtime.media.muted = audio.muted;
                }
                self.render_media_popup()?;
            }
            "search" => {
                let mode = self.effective_motion_mode();
                self.spot_state.query.clear();
                self.spot_state.results.clear();
                self.spot_state.selected = 0;
                self.spot_state.hovered_row = None;
                self.spot_state.hovered_control = 0;
                self.spot_state.confirm_clear_recents = false;
                self.spot_state.preview_meta = None;
                self.spot_state.anim.reset_on_open(mode);
                self.spawn_spot_recents_load();
                self.spawn_spot_app_index();
                self.render_spotlight_popup()?;
                self.sync_spot_anim_timer();
            }
            "clock" => {
                let lt = unsafe { GetLocalTime() };
                self.clock_ui.utc_offset = crate::widgets::clock::local_utc_offset_label();
                self.clock_ui.selected_date = None;
                self.clock_ui.hovered_action = None;
                self.clock_ui.hovered_cell = None;
                self.clock_ui.anim.trigger_popup_open(lt.wSecond);
                self.render_widget_for("clock")?;
                self.sync_clock_anim_timer();
            }
            "sys_stats" => {
                self.sys_stats_ui.hovered_action = None;
                self.spawn_widget_drives_refresh();
                self.render_widget_for("sys_stats")?;
                self.sync_stats_anim_timer();
            }
            "clipboard" => {
                self.clipboard_ui.hovered_action = None;
                self.clipboard_ui.confirm_clear = false;
                self.clipboard_ui.confirm_delete_id = None;
                let (tx, tw) =
                    crate::widgets::render::utility::clipboard_tab_rect(self.clipboard_ui.filter);
                self.clipboard_ui.anim.set_tab_target(tx, tw);
                self.clipboard_ui.anim.reset_tick();
                self.render_widget_for("clipboard")?;
            }
            "screenshot" => {
                self.render_widget_for("screenshot")?;
            }
            other => {
                self.render_widget_for(other)?;
            }
        }

        if let Some(h) = self.popup_host.as_ref() {
            let mode = resolve_motion_mode(
                self.runtime.config().motion_mode,
                system_animations_enabled(),
            );
            if wid == "search" {
                h.play_spotlight_entrance(mode, scale)?;
            } else if let Some((ax, aw, ah, ar)) = self.popup_anchor_px {
                h.play_expand_from_anchor(mode, scale, ax, aw, ah, ar, pop_radius_dip * scale)?;
            } else {
                h.play_entrance_scaled(mode, scale)?;
            }
        }
        // Reveal ONLY after glass + first frame + entrance animation start (zero blank flash!).
        // Use SW_SHOW + SetForegroundWindow so click-outside dismiss and Esc work reliably,
        // while WS_EX_NOACTIVATE on bar_hwnd prevents toggle-bounce on bar clicks.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(hwnd));
        }
        self.sync_clock_anim_timer();
        self.sync_stats_anim_timer();
        self.sync_cc_anim_timer();
        self.render_bar()?;
        Ok(())
    }

    pub(super) fn stats_targets(&self) -> (f32, f32, f32, f32) {
        match self.runtime.stats.ok_ref() {
            Some(s) => (
                s.cpu_pct as f32,
                s.ram_pct as f32,
                s.gpu_pct.unwrap_or(0) as f32,
                s.disk_active_pct.unwrap_or(0) as f32,
            ),
            None => (0.0, 0.0, 0.0, 0.0),
        }
    }

    pub(super) fn sync_stats_anim_timer(&mut self) {
        let mode = resolve_motion_mode(
            self.runtime.config().motion_mode,
            system_animations_enabled(),
        );
        let (tc, tr, tg, td) = self.stats_targets();
        let bar_hov = self.hovered == Some("sys_stats");
        let popup_open = self.popups.active_widget() == Some("sys_stats");
        let groups = crate::bar::resolve_bar_groups(&self.runtime.config().layout);
        let has_widget = groups.left.contains(&"sys_stats")
            || groups.center_items.contains(&"sys_stats")
            || groups.right.contains(&"sys_stats");
        if !bar_hov && !popup_open {
            self.sys_stats_ui.anim.update_idle_values(tc, tr, tg, td);
        }
        let want = (popup_open || has_widget)
            && !self
                .sys_stats_ui
                .anim
                .is_idle(mode, tc, tr, tg, td, bar_hov, popup_open);
        if want && !self.sys_stats_anim_active {
            self.sys_stats_anim_active = true;
            self.sync_master_anim_timer();
        } else if !want && self.sys_stats_anim_active {
            self.sys_stats_anim_active = false;
            self.sys_stats_ui.anim.reset_tick();
            self.sync_master_anim_timer();
        }
    }

    fn capture_fly_screen_center(&self) -> (f32, f32) {
        let scale = self.dpi.max(96) as f32 / 96.0;
        let bar_left = self.monitor_bounds.left as f32;
        let bar_top = self.screen_y as f32;
        if let Some(hit) = self.hits.iter().find(|h| h.wid == "user").or_else(|| {
            self.hits
                .iter()
                .find(|h| h.wid == "screenshot" || h.wid == "tools")
        }) {
            let cx = bar_left + (hit.rect.x + hit.rect.w * 0.5) * scale;
            let cy = bar_top + (hit.rect.y + hit.rect.h * 0.5) * scale;
            return (cx, cy);
        }
        // Fallback smoothly to top-center of bar if neither Profile nor the screenshot shortcut is visible.
        (
            bar_left + (self.screen_w * 0.5) * scale,
            bar_top + (self.bar_height * 0.5) * scale,
        )
    }

    fn launch_capture_fly_and_save(&mut self, region: crate::widgets::screenshot::CapturedRegion) {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT_CAPTURE_ID: AtomicU32 = AtomicU32::new(1);
        let capture_id = (u64::from(std::process::id()) << 32)
            | u64::from(NEXT_CAPTURE_ID.fetch_add(1, Ordering::Relaxed));
        let scale = self.dpi.max(96) as f32 / 96.0;
        let (dst_cx, dst_cy) = self.capture_fly_screen_center();
        let mode = self.effective_motion_mode();
        let dur_ms = match mode {
            crate::render::anim::MotionMode::Expressive => 680,
            crate::render::anim::MotionMode::Crisp => 460,
            crate::render::anim::MotionMode::Reduced => 0,
        };

        // 0. Enter blue Focus Capture scanning state on the bar icon while screenshot flies in.
        self.bar_anim.trigger_screenshot_capturing();
        self.sync_bar_anim_timer();
        let _ = self.render_bar();

        // 1. Frame 0: spawn click-through shrink-and-fly GPU animation straight to the icon!
        self.native_capture_peek = Some(NativeCapturePeek {
            id: capture_id,
            landed: false,
            pending: None,
        });
        let fly_region = region.clone();
        crate::widgets::capture_anim::spawn_fly_to_icon_animation(
            fly_region,
            self.monitor_bounds,
            dst_cx,
            dst_cy,
            scale,
            dur_ms,
            self.bar_hwnd,
            WM_APP_SCREENSHOT_LANDED,
            capture_id,
        );

        // 2. Parallel background save: WIC PNG + clipboard copy (zero UI-thread blocking!).
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let _ = std::thread::Builder::new()
            .name("winbar-v3-capture-save".to_owned())
            .spawn(move || {
                let dir = crate::widgets::screenshot::screenshots_dir();
                let ok = match crate::widgets::screenshot::save_bgra_png_and_clipboard(&region, &dir, hwnd_raw, capture_id)
                {
                    Ok(p) => {
                        tracing::info!(path = %p.display(), "Saved native capture + copied to clipboard");
                        1usize
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "Failed to save native capture");
                        0usize
                    }
                };
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_SCREENSHOT_SAVED,
                        WPARAM(ok),
                        LPARAM(0),
                    );
                }
            });
    }

    pub(super) fn sync_clip_anim_timer(&mut self) {
        let mode = self.effective_motion_mode();
        let popup_open = self.popups.active_widget() == Some("clipboard");
        let want = popup_open
            && self
                .clipboard_ui
                .anim
                .needs_tick(mode, self.clipboard_ui.search_focused);
        if want && !self.clip_anim_active {
            self.clip_anim_active = true;
            self.sync_master_anim_timer();
        } else if !want && self.clip_anim_active {
            self.clip_anim_active = false;
            self.sync_master_anim_timer();
        }
    }

    pub(super) fn timer_bar_width_for(status: crate::widgets::timer::TimerStatus) -> f32 {
        match status {
            crate::widgets::timer::TimerStatus::Idle => 30.0,
            crate::widgets::timer::TimerStatus::Expired => 70.0,
            crate::widgets::timer::TimerStatus::Running
            | crate::widgets::timer::TimerStatus::Paused => 78.0,
        }
    }

    pub(super) fn sync_timer_anim_timer(&mut self) {
        let mode = self.effective_motion_mode();
        let now_ms = crate::widgets::timer::monotonic_now_ms();
        let prog = self.widget_timer.progress_ratio(now_ms);
        self.timer_ui
            .anim
            .set_bar_width_target(Self::timer_bar_width_for(self.widget_timer.status));
        let tok = self.runtime.tokens();
        let col = crate::widgets::render::utility::timer_target_color(
            self.widget_timer.status,
            self.widget_timer.phase,
            &tok,
        );
        let running = self.widget_timer.status == crate::widgets::timer::TimerStatus::Running;
        let expired = self.widget_timer.status == crate::widgets::timer::TimerStatus::Expired;
        let want = self
            .timer_ui
            .anim
            .needs_tick(mode, prog, col, running, expired);
        if want && !self.timer_anim_active {
            self.timer_anim_active = true;
            self.sync_master_anim_timer();
        } else if !want && self.timer_anim_active {
            self.timer_ui.anim.reset_tick();
            self.timer_anim_active = false;
            self.sync_master_anim_timer();
        }
    }

    pub(super) fn sync_clock_anim_timer(&mut self) {
        let mode = resolve_motion_mode(
            self.runtime.config().motion_mode,
            system_animations_enabled(),
        );
        let bar_hov = self.hovered == Some("clock");
        let popup_open = self.popups.active_widget() == Some("clock");
        let want = !self.clock_ui.anim.is_idle(mode, bar_hov, popup_open);
        if want && !self.clock_anim_active {
            self.clock_anim_active = true;
            self.sync_master_anim_timer();
        } else if !want && self.clock_anim_active {
            self.clock_anim_active = false;
            self.clock_ui.anim.reset_tick();
            self.sync_master_anim_timer();
        }
    }
}
