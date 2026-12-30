use super::*;

impl UnifiedBarState {
    pub(super) fn spawn_spot_app_index(&mut self) {
        if !self.spot_apps.is_empty() || self.spot_apps_loading {
            return;
        }
        self.spot_apps_loading = true;
        let tx = self.spot_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let _ = thread::Builder::new()
            .name("winbar-v3-spot-apps".to_owned())
            .spawn(move || {
                let apps = index_start_menu_apps();
                let _ = tx.try_send(SpotlightAsyncEvent::Apps(apps));
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_SPOTLIGHT_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
    }

    pub(super) fn sync_spot_anim_timer(&mut self) {
        let mode = self.effective_motion_mode();
        let open = self.popups.active_widget() == Some("search");
        let want = self
            .spot_state
            .anim
            .needs_tick(mode, self.spot_state.is_loading, open);
        if want && !self.spot_anim_active {
            self.spot_anim_active = true;
            self.sync_master_anim_timer();
        } else if !want && self.spot_anim_active {
            self.spot_anim_active = false;
            self.sync_master_anim_timer();
        }
    }

    pub(super) fn begin_spot_close(&mut self) {
        if self.popups.active_widget() != Some("search") {
            self.close_popup();
            let _ = self.render_bar();
            return;
        }
        if self.spot_state.anim.close_active {
            return;
        }
        let mode = self.effective_motion_mode();
        if mode == crate::render::anim::MotionMode::Reduced {
            self.close_popup();
            let _ = self.render_bar();
            return;
        }
        let scale = self.dpi.max(96) as f32 / 96.0;
        if let Some(ref h) = self.popup_host {
            let _ = h.play_spotlight_exit(mode, scale);
        }
        self.spot_state.anim.begin_close(mode);
        self.sync_spot_anim_timer();
    }

    pub(super) fn update_spot_preview_meta(&mut self) {
        self.spot_state.preview_meta = self.spot_state.selected_result().and_then(|item| {
            if matches!(
                item.kind,
                SpotlightKind::File | SpotlightKind::Folder | SpotlightKind::Shelf
            ) {
                crate::spotlight::sources::describe_file_meta(&item.target)
            } else {
                None
            }
        });
    }

    fn merge_cross_widget_results(&self, q: &str, out: &mut Vec<SpotlightResult>) {
        out.extend(crate::spotlight::sources::search_shelf_entries(
            q,
            &self.widget_shelf,
            3,
        ));
        out.extend(crate::spotlight::sources::search_notes_entries(
            q,
            &self.widget_notes_cache,
            3,
        ));
        if self.runtime.config().spotlight_clipboard {
            out.extend(crate::spotlight::sources::search_clipboard_history(
                q,
                &self.widget_clipboard,
                3,
            ));
        }
        out.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    a.title
                        .to_ascii_lowercase()
                        .cmp(&b.title.to_ascii_lowercase())
                })
        });
        out.truncate(10);
    }

    pub(super) fn run_spot_query(&mut self, query: String) {
        if let Some(prev_cancel) = self.spot_cancel.take() {
            prev_cancel.store(true, std::sync::atomic::Ordering::Release);
        }
        // Invalidate any in-flight older file search token immediately.
        let _ = self.spot_state.requests.begin();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                Some(self.bar_hwnd),
                TIMER_SPOT_DEBOUNCE,
            );
        }
        self.spot_pending_query = None;
        self.spot_state.query = query.clone();
        self.spot_state.selected = 0;
        self.spot_state.confirm_clear_recents = false;
        let mode = self.effective_motion_mode();
        self.spot_state.anim.set_selection_index(0, mode);
        let q_trim = query.trim().to_owned();
        if q_trim.is_empty() {
            self.spot_state.results.clear();
            self.spot_state.is_loading = false;
            self.update_spot_preview_meta();
            self.sync_spot_anim_timer();
            return;
        }
        let conv = self.runtime.config().spotlight_conversions;
        let mut combined = search_sync(&q_trim, &self.spot_apps, conv, None);
        self.merge_cross_widget_results(&q_trim, &mut combined);
        self.spot_state.results = combined;
        self.update_spot_preview_meta();
        if self.runtime.config().spotlight_files && q_trim.chars().count() >= 2 {
            // Debounce filesystem walk by 110 ms so rapid typing never spawns thread storms.
            self.spot_pending_query = Some(q_trim);
            self.spot_state.is_loading = true;
            unsafe {
                let _ = SetTimer(Some(self.bar_hwnd), TIMER_SPOT_DEBOUNCE, 110, None);
            }
        } else {
            self.spot_state.is_loading = false;
        }
        self.sync_spot_anim_timer();
    }

    pub(super) fn fire_spot_file_search(&mut self) {
        let Some(q_trim) = self.spot_pending_query.take() else {
            return;
        };
        if self.popups.active_widget() != Some("search") {
            return;
        }
        let token = self.spot_state.requests.begin();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.spot_cancel = Some(std::sync::Arc::clone(&cancel));
        let tx = self.spot_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        if let Err(err) = thread::Builder::new()
            .name("winbar-v3-spot-files".to_owned())
            .spawn(move || {
                let roots = default_file_search_roots();
                let files = search_user_files(&q_trim, &roots, 6, Some(&cancel));
                let _ = tx.try_send(SpotlightAsyncEvent::Files { token, files });
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_SPOTLIGHT_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            })
        {
            tracing::warn!(error = %err, "Failed to spawn Spotlight file search");
            self.spot_state.is_loading = false;
        }
    }

    pub(super) fn drain_spot_events(&mut self) -> bool {
        let mut dirty = false;
        while let Ok(ev) = self.spot_rx.try_recv() {
            match ev {
                SpotlightAsyncEvent::Apps(apps) => {
                    self.spot_apps_loading = false;
                    self.spot_apps = apps;
                    if !self.spot_state.query.trim().is_empty() {
                        let q = self.spot_state.query.clone();
                        let existing_files: Vec<SpotlightResult> = self
                            .spot_state
                            .results
                            .iter()
                            .filter(|r| {
                                matches!(r.kind, SpotlightKind::File | SpotlightKind::Folder)
                            })
                            .cloned()
                            .collect();
                        let conv = self.runtime.config().spotlight_conversions;
                        let mut combined = search_sync(&q, &self.spot_apps, conv, None);
                        combined.extend(existing_files);
                        self.merge_cross_widget_results(&q, &mut combined);
                        self.spot_state.results = combined;
                        if !self.spot_state.results.is_empty() {
                            self.spot_state.selected = self
                                .spot_state
                                .selected
                                .min(self.spot_state.results.len() - 1);
                        } else {
                            self.spot_state.selected = 0;
                        }
                        self.update_spot_preview_meta();
                        dirty = true;
                    }
                }
                SpotlightAsyncEvent::Files { token, files } => {
                    if !self.spot_state.requests.is_fresh(token) {
                        continue;
                    }
                    self.spot_state.is_loading = false;
                    self.spot_state
                        .results
                        .retain(|r| !matches!(r.kind, SpotlightKind::File | SpotlightKind::Folder));
                    self.spot_state.results.extend(files);
                    self.spot_state.results.sort_by(|a, b| {
                        b.score
                            .partial_cmp(&a.score)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                    self.spot_state.results.truncate(10);
                    let mode = self.effective_motion_mode();
                    if self.spot_state.results.is_empty() {
                        self.spot_state.selected = 0;
                    } else {
                        self.spot_state.selected = self
                            .spot_state
                            .selected
                            .min(self.spot_state.results.len() - 1);
                    }
                    self.spot_state
                        .anim
                        .set_selection_index(self.spot_state.selected, mode);
                    self.update_spot_preview_meta();
                    self.sync_spot_anim_timer();
                    dirty = true;
                }
            }
        }
        dirty
    }

    pub(super) fn spawn_spot_recents_load(&mut self) {
        if !self.runtime.config().spotlight_recents {
            self.spot_state.recent_launches.clear();
            return;
        }
        let dir = self.runtime.data_dir.clone();
        let tx = self.widget_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let _ = self.bg_pool.spawn(move || {
            let recents = load_recent_launches(&dir);
            let _ = tx.try_send(WidgetAsyncEvent::SpotRecents(recents));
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

    pub(super) fn render_spotlight_popup(&mut self) -> Result<()> {
        let Some(host) = self.popup_host.as_mut() else {
            return Ok(());
        };
        let tok = self.runtime.tokens();
        let cfg = self.runtime.config();
        let blur_rgb = crate::render::glass::acrylic_tint_rgb(tok.popup_bg_rgb, tok.is_dark);
        let blur_on =
            !tok.high_contrast && self.transparency_on && cfg.popup_blur && cfg.blur_strength > 0;
        let glass = resolve_glass_for_tokens(
            if blur_on {
                GlassMaterial::Frosted
            } else {
                GlassMaterial::Solid
            },
            &tok,
            cfg.bar_opacity as f32,
            cfg.blur_strength,
            GlassSurface::Popup,
            true,
            self.transparency_on,
        );
        if let Some(ph) = self.popup_hwnd {
            if blur_on {
                let eff_a = crate::render::glass::acrylic_tint_alpha(
                    cfg.bar_opacity as f32,
                    cfg.blur_strength,
                    tok.is_dark,
                );
                crate::render::win32_blur::apply_window_acrylic(
                    ph,
                    blur_rgb,
                    eff_a,
                    cfg.blur_strength,
                );
            } else {
                crate::render::win32_blur::clear_window_blur(ph);
            }
        }
        host.apply_glass(&glass)?;
        let factory = self.gpu.d2d_factory.clone();
        let dpi = self.dpi;
        let lw = self.popup_w_dip;
        let lh = self.popup_h_dip;
        self.spot_state.native_edit_active = false;
        let state = &self.spot_state;
        let text = &mut self.text;
        let pop_radius_dip = Self::popup_corner_radius(self.runtime.config().corner_style);
        let mut new_hits = Vec::new();
        host.draw_content(dpi, |dc, _, _| {
            new_hits = draw_spotlight(dc, &factory, text, lw, lh, state, &tok)?;
            Self::draw_popup_rim(dc, lw, lh, pop_radius_dip, &tok)?;
            Ok(())
        })?;
        self.spot_hits = new_hits;
        self.sync_spot_edit();
        Ok(())
    }

    pub(super) fn execute_spot_item(&mut self, item: SpotlightResult, reveal: bool) {
        if reveal {
            if matches!(
                item.kind,
                SpotlightKind::App
                    | SpotlightKind::File
                    | SpotlightKind::Folder
                    | SpotlightKind::Shelf
            ) {
                let _ = reveal_in_explorer(&item.target);
                self.begin_spot_close();
            }
            return;
        }
        match item.kind {
            SpotlightKind::Math
            | SpotlightKind::Unit
            | SpotlightKind::Currency
            | SpotlightKind::Clipboard => {
                let _ = copy_text_to_clipboard(self.bar_hwnd, &item.target);
            }
            SpotlightKind::App
            | SpotlightKind::File
            | SpotlightKind::Folder
            | SpotlightKind::Shelf => {
                if self.runtime.config().spotlight_recents {
                    record_recent_launch(&self.runtime.data_dir, &item);
                    self.spot_state.recent_launches = load_recent_launches(&self.runtime.data_dir);
                }
                let _ = open_shell_target(&item.target);
            }
            SpotlightKind::Web => {
                if self.runtime.config().spotlight_recents {
                    record_recent_launch(&self.runtime.data_dir, &item);
                    self.spot_state.recent_launches = load_recent_launches(&self.runtime.data_dir);
                }
                let _ = open_shell_target(&item.target);
            }
            SpotlightKind::Note => {
                if let Ok(nid) = item.target.parse::<u64>() {
                    self.widget_notes_cache.select_note(nid);
                }
                self.close_popup();
                let anchor = Rect::new(self.screen_w - 300.0, 0.0, 30.0, self.window_height);
                let _ = self.toggle_popup_for("notes", anchor);
                return;
            }
            SpotlightKind::Music => {
                self.runtime.media.active_tab = MediaTab::Local;
                self.runtime.media.anim.tab_indicator_target = 2.0;
                self.runtime.media.search_query = item.target;
                self.close_popup();
                let anchor = Rect::new(100.0, 0.0, 100.0, self.window_height);
                let _ = self.toggle_popup_for("media", anchor);
                return;
            }
            SpotlightKind::Command => match item.command {
                Some(SpotlightCommand::OpenSettings) => {
                    self.open_settings_window(SettingsPage::MenuBar);
                    return;
                }
                Some(SpotlightCommand::OpenMusicFolder) => {
                    let _ = open_music_folder();
                }
                Some(SpotlightCommand::PlayMusic) => {
                    self.close_popup();
                    let anchor = Rect::new(100.0, 0.0, 100.0, self.window_height);
                    let _ = self.toggle_popup_for("media", anchor);
                    return;
                }
                Some(SpotlightCommand::TakeScreenshot) => {
                    self.close_popup();
                    self.dispatch_widget_action(WidgetAction::CaptureRegion);
                    return;
                }
                Some(SpotlightCommand::ToggleTheme) => {
                    let next_mode = if self.runtime.tokens().is_dark {
                        ThemeMode::Light
                    } else {
                        ThemeMode::Dark
                    };
                    self.runtime.theme_mode_override = Some(next_mode);
                    self.runtime.invalidate_theme_cache();
                    let _ = self.render_bar();
                }
                Some(SpotlightCommand::OpenDownloads) => {
                    if let Some(h) = std::env::var_os("USERPROFILE") {
                        let p = std::path::PathBuf::from(h).join("Downloads");
                        let _ = open_shell_target(&p.to_string_lossy());
                    }
                }
                Some(SpotlightCommand::OpenDesktop) => {
                    if let Some(h) = std::env::var_os("USERPROFILE") {
                        let p = std::path::PathBuf::from(h).join("Desktop");
                        let _ = open_shell_target(&p.to_string_lossy());
                    }
                }
                Some(SpotlightCommand::OpenTaskManager) => {
                    let _ = open_shell_target("taskmgr.exe");
                }
                Some(SpotlightCommand::WifiSettings) => {
                    let _ = open_windows_settings("network-wifi");
                }
                Some(SpotlightCommand::BluetoothSettings) => {
                    let _ = open_windows_settings("bluetooth");
                }
                Some(SpotlightCommand::ClearClipboard) => {
                    self.widget_clipboard.clear_unpinned();
                    self.save_clipboard_encrypted_async();
                }
                Some(SpotlightCommand::RestartWinBar) => {
                    window_proc::handle_tray_action(self.bar_hwnd, self, TrayAction::Restart);
                    return;
                }
                Some(SpotlightCommand::LockScreen) => {
                    self.close_popup();
                    let _ = execute_power_action(PowerAction::Lock);
                    let _ = self.render_bar();
                    return;
                }
                Some(SpotlightCommand::SleepDevice) => {
                    self.close_popup();
                    let _ = execute_power_action(PowerAction::Sleep);
                    let _ = self.render_bar();
                    return;
                }
                None => {}
            },
        }
        self.begin_spot_close();
    }
}
