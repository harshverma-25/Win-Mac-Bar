use super::*;

impl SettingsHostState {
    pub(super) fn tokens(&self) -> SemanticTokens {
        let preset =
            ThemePresetId::parse(&self.state.config.preset).unwrap_or(ThemePresetId::AdaptiveGlass);
        let mode = match self.state.config.theme_mode {
            ConfigThemeMode::Auto => ThemeMode::Auto,
            ConfigThemeMode::Dark => ThemeMode::Dark,
            ConfigThemeMode::Light => ThemeMode::Light,
        };
        let accent = if self
            .state
            .config
            .accent_color
            .eq_ignore_ascii_case("system")
        {
            Some(read_system_accent(self.dark_mode))
        } else {
            parse_hex_rgb(&self.state.config.accent_color)
        };
        build_tokens(preset, mode, accent, self.dark_mode, system_high_contrast())
    }

    pub(super) fn render(&mut self) -> Result<()> {
        let tok = self.tokens();
        let glass = resolve_glass(
            if tok.high_contrast {
                GlassMaterial::Solid
            } else {
                GlassMaterial::Frosted
            },
            tok.is_dark,
            self.host.backdrop_supported,
            self.transparency_on,
        );
        self.host.apply_glass(&glass)?;
        let dpi = self.dpi;
        let lw = self.lw;
        let lh = self.lh;
        let factory = self.gpu.d2d_factory.clone();
        let text = &mut self.text;
        let state = &self.state;
        let hovered_action = self.hovered_action.as_ref();
        let mut frame = None;
        self.host.draw_content(dpi, |dc, _w, _h| {
            frame = Some(draw_settings_window(
                dc,
                &factory,
                text,
                lw,
                lh,
                state,
                hovered_action,
                &tok,
            )?);
            Ok(())
        })?;
        if let Some(f) = frame {
            self.hits = f.hits;
            self.drop_targets = f.drop_targets;
            self.state.max_scroll_y = f.max_scroll_y;
            if self.state.scroll_y > f.max_scroll_y {
                self.state.scroll_y = f.max_scroll_y;
            }
        }
        Ok(())
    }

    pub(super) fn persist_and_notify(&mut self) {
        let cfg_path = self.data_dir.join("config.json");
        if let Err(err) = self.state.save_to(&cfg_path) {
            tracing::warn!(error = %err, "Settings save failed");
            self.state.save_status = Some(format!("Save error: {err}"));
        }
        if let Some(target) = self.notify_hwnd {
            unsafe {
                let _ = PostMessageW(Some(target), WM_APP_SETTINGS_CHANGED, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub(super) fn apply_slider_ratio(&mut self, id: SliderId, ratio: f32) -> bool {
        let (lo, hi) = id.bounds();
        let val = (lo as f32 + ratio.clamp(0.0, 1.0) * (hi - lo) as f32).round() as i32;
        let changed = match id {
            SliderId::BarHeight => {
                let prev = self.state.config.bar_height;
                self.state.config.bar_height = val;
                prev != val
            }
            SliderId::ItemSpacing => {
                let prev = self.state.config.item_spacing;
                self.state.config.item_spacing = val;
                prev != val
            }
            SliderId::BarOpacity => {
                let prev = (self.state.config.bar_opacity * 100.0).round() as i32;
                self.state.config.bar_opacity = val as f64 / 100.0;
                prev != val
            }
            SliderId::BlurStrength => {
                let prev = self.state.config.blur_strength;
                self.state.config.blur_strength = val;
                prev != val
            }
            SliderId::CornerRadius => {
                let prev = self.state.config.corner_radius;
                self.state.config.corner_radius = val;
                prev != val
            }
            SliderId::TaskbarPillRadius => {
                let prev = self.state.config.taskbar_pill_radius;
                self.state.config.taskbar_pill_radius = val;
                prev != val
            }
            SliderId::TaskbarPillPadding => {
                let prev = self.state.config.taskbar_pill_padding;
                self.state.config.taskbar_pill_padding = val;
                prev != val
            }
        };
        if changed {
            // Debounce disk writes during slider drag to avoid fsync per pixel.
            self.config_dirty = true;
        }
        changed
    }

    pub(super) fn flush_debounced_save(&mut self, hwnd: HWND) {
        if self.config_dirty {
            self.config_dirty = false;
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                    Some(hwnd),
                    TIMER_SAVE_DEBOUNCE,
                );
            }
            self.persist_and_notify();
        }
    }

    pub(super) fn cycle_extra(arr: &[&str], current: &str) -> &'static str {
        let _ = arr;
        let _ = current;
        ""
    }

    pub(super) fn dispatch(
        &mut self,
        action: SettingsAction,
        click_x: f32,
        click_y: f32,
        hwnd: HWND,
    ) {
        let mut dirty = false;
        let _ = Self::cycle_extra;
        match action {
            SettingsAction::SelectPage(p) => {
                self.state.set_page(p);
                if p == SettingsPage::About {
                    self.state.memory_mb = current_process_memory_mb();
                }
            }
            SettingsAction::FocusSearch(focus) => {
                self.state.search_focus = focus;
            }
            SettingsAction::ClearSearch(focus) => {
                match focus {
                    SearchFocus::Sidebar => self.state.nav_search.clear(),
                    SearchFocus::Widgets => self.state.widget_search.clear(),
                    SearchFocus::None => {}
                }
                self.state.search_focus = focus;
            }
            SettingsAction::SetWidgetFilter(flt) => {
                self.state.widget_filter = flt;
                self.state.scroll_y = 0.0;
            }
            SettingsAction::ApplyPreset(name) => {
                dirty = self.state.apply_layout_preset(name);
            }
            SettingsAction::ToggleWidget(id) => {
                self.state.toggle_widget(id);
                dirty = true;
            }
            SettingsAction::SetWidgetSide(id, side) => {
                self.state.set_widget_side(id, side);
                dirty = true;
            }
            SettingsAction::SelectWidget(id) => {
                self.state.selected_widget = Some(id);
            }
            SettingsAction::StartDragWidget(id) => {
                let side = if self.state.config.layout.left.iter().any(|w| w == id) {
                    WidgetSide::Left
                } else {
                    WidgetSide::Right
                };
                self.state.selected_widget = Some(id);
                self.state.drag = Some(DragState {
                    id,
                    curr_y: click_y,
                    target_side: side,
                    target_index: 0,
                });
                unsafe {
                    let _ = SetCapture(hwnd);
                }
            }
            SettingsAction::Undo => {
                dirty = self.state.undo();
            }
            SettingsAction::RestoreDefaults => {
                self.state.restore_defaults();
                dirty = true;
            }
            // Taskbar (config stored; live HKCU/UIA shell integration arrives in R7)
            SettingsAction::ToggleTaskbarRestore => {
                self.state.config.taskbar_restore_on_exit =
                    !self.state.config.taskbar_restore_on_exit;
                dirty = true;
            }
            SettingsAction::CycleTaskbarAlignment => {
                let next = match self.state.extra_str("taskbar_alignment", "Center").as_str() {
                    "Center" => "Left",
                    _ => "Center",
                };
                self.state.set_extra_str("taskbar_alignment", next);
                dirty = true;
            }
            SettingsAction::CycleTaskbarSize => {
                let next = match self.state.extra_str("taskbar_size", "Normal").as_str() {
                    "Small" => "Normal",
                    "Normal" => "Large",
                    _ => "Small",
                };
                self.state.set_extra_str("taskbar_size", next);
                dirty = true;
            }
            SettingsAction::ToggleTaskbarAutoHide => {
                let cur = self.state.extra_bool("taskbar_auto_hide", true);
                self.state.set_extra_bool("taskbar_auto_hide", !cur);
                dirty = true;
            }
            SettingsAction::CycleTaskbarSearch => {
                let next = match self
                    .state
                    .extra_str("taskbar_search_mode", "Full box")
                    .as_str()
                {
                    "Full box" => "Icon & label",
                    "Icon & label" => "Icon only",
                    "Icon only" => "Hide",
                    _ => "Full box",
                };
                self.state.set_extra_str("taskbar_search_mode", next);
                dirty = true;
            }
            SettingsAction::CycleTaskbarCombine => {
                let next = match self.state.extra_str("taskbar_combine", "Always").as_str() {
                    "Always" => "When full",
                    "When full" => "Never",
                    _ => "Always",
                };
                self.state.set_extra_str("taskbar_combine", next);
                dirty = true;
            }
            SettingsAction::CycleTaskbarTrimMode => {
                let next = match self
                    .state
                    .extra_str("taskbar_trim_mode", "Floating pill (Apps only)")
                    .as_str()
                {
                    "Floating pill (Apps only)" => "Docked full width",
                    "Docked full width" => "Off",
                    _ => "Floating pill (Apps only)",
                };
                self.state.set_extra_str("taskbar_trim_mode", next);
                dirty = true;
            }
            // Appearance
            SettingsAction::CycleThemeMode => {
                self.state.config.theme_mode = match self.state.config.theme_mode {
                    ConfigThemeMode::Auto => ConfigThemeMode::Dark,
                    ConfigThemeMode::Dark => ConfigThemeMode::Light,
                    ConfigThemeMode::Light => ConfigThemeMode::Auto,
                };
                dirty = true;
            }
            SettingsAction::SetThemeMode(m) => {
                if self.state.config.theme_mode != m {
                    self.state.config.theme_mode = m;
                    dirty = true;
                }
            }
            SettingsAction::SetAccentColor(key) => {
                self.state.config.accent_color = key.to_owned();
                dirty = true;
            }
            SettingsAction::CycleBarStyle => {
                self.state.config.bar_style = match self.state.config.bar_style {
                    BarStyle::Docked => BarStyle::Floating,
                    BarStyle::Floating => BarStyle::Islands,
                    BarStyle::Islands => BarStyle::Docked,
                };
                dirty = true;
            }
            SettingsAction::SetBarStyle(s) => {
                if self.state.config.bar_style != s {
                    self.state.config.bar_style = s;
                    dirty = true;
                }
            }
            SettingsAction::CycleDisplayMonitor => {
                if !self.state.monitors.is_empty() {
                    let cur_idx = self
                        .state
                        .monitors
                        .iter()
                        .position(|(k, _)| {
                            k.eq_ignore_ascii_case(&self.state.config.display_target)
                        })
                        .unwrap_or(0);
                    let next = &self.state.monitors[(cur_idx + 1) % self.state.monitors.len()];
                    self.state.config.display_target = next.0.clone();
                    dirty = true;
                }
            }
            SettingsAction::TogglePopupBlur => {
                self.state.config.popup_blur = !self.state.config.popup_blur;
                dirty = true;
            }
            SettingsAction::ToggleReduceMotion => {
                self.state.config.motion_mode =
                    if self.state.config.motion_mode == MotionPref::Reduced {
                        MotionPref::Expressive
                    } else {
                        MotionPref::Reduced
                    };
                dirty = true;
            }
            SettingsAction::ToggleAdvancedAppearance => {
                self.state.show_advanced_appearance = !self.state.show_advanced_appearance;
            }
            SettingsAction::ToggleAdaptiveContrast => {
                self.state.config.adaptive_contrast = !self.state.config.adaptive_contrast;
                dirty = true;
            }
            SettingsAction::ToggleReactiveMediaTint => {
                self.state.config.reactive_media_tint = !self.state.config.reactive_media_tint;
                dirty = true;
            }
            SettingsAction::SetThemePreset(id) => {
                self.state.config.preset = id.to_owned();
                dirty = true;
            }
            // Date & Time
            SettingsAction::ToggleClock24h => {
                self.state.config.clock_24h = !self.state.config.clock_24h;
                dirty = true;
            }
            SettingsAction::ToggleClockWeekday => {
                self.state.config.clock_show_weekday = !self.state.config.clock_show_weekday;
                dirty = true;
            }
            SettingsAction::ToggleClockDate => {
                self.state.config.clock_show_date = !self.state.config.clock_show_date;
                dirty = true;
            }
            SettingsAction::ToggleClockSeconds => {
                self.state.config.clock_show_seconds = !self.state.config.clock_show_seconds;
                dirty = true;
            }
            // Widgets (all previously unwired toggles are now wired!)
            SettingsAction::CycleMediaBarStyle => {
                self.state.config.media_bar_style = match self.state.config.media_bar_style {
                    MediaBarStyle::Full => MediaBarStyle::Compact,
                    MediaBarStyle::Compact => MediaBarStyle::Controls,
                    MediaBarStyle::Controls => MediaBarStyle::DynamicIcon,
                    MediaBarStyle::DynamicIcon => MediaBarStyle::Full,
                };
                dirty = true;
            }
            SettingsAction::ToggleMediaShowArt => {
                self.state.config.media_show_art = !self.state.config.media_show_art;
                dirty = true;
            }
            SettingsAction::ToggleShowVisualizer => {
                self.state.config.show_visualizer = !self.state.config.show_visualizer;
                dirty = true;
            }
            SettingsAction::ToggleMediaScrollTitle => {
                self.state.config.media_scroll_title = !self.state.config.media_scroll_title;
                dirty = true;
            }
            SettingsAction::CycleMediaWheelAction => {
                self.state.config.media_wheel_action = match self.state.config.media_wheel_action {
                    MediaWheelAction::Volume => MediaWheelAction::Skip,
                    MediaWheelAction::Skip => MediaWheelAction::Volume,
                };
                dirty = true;
            }
            SettingsAction::ToggleBatteryPercent => {
                self.state.config.show_battery_percent = !self.state.config.show_battery_percent;
                dirty = true;
            }
            SettingsAction::CycleWeatherUnit => {
                self.state.config.weather_unit = match self.state.config.weather_unit {
                    WeatherUnit::C => WeatherUnit::F,
                    WeatherUnit::F => WeatherUnit::C,
                };
                dirty = true;
            }
            SettingsAction::SetWeatherUnit(u) => {
                if self.state.config.weather_unit != u {
                    self.state.config.weather_unit = u;
                    dirty = true;
                }
            }
            SettingsAction::OpenWindowsUrl(url) => {
                let verb = HSTRING::from("open");
                let target = HSTRING::from(url);
                unsafe {
                    let _ = ShellExecuteW(
                        None,
                        &verb,
                        &target,
                        None,
                        None,
                        windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
                    );
                }
            }
            SettingsAction::AddMusicFolder => {
                let default_music = std::env::var("USERPROFILE")
                    .map(|p| format!("{p}\\Music"))
                    .unwrap_or_else(|_| "C:\\Music".to_owned());
                if !self
                    .state
                    .config
                    .music_folders
                    .iter()
                    .any(|f| f.eq_ignore_ascii_case(&default_music))
                {
                    self.state.config.music_folders.push(default_music);
                    self.state.save_status = Some("Added Music folder".to_owned());
                    dirty = true;
                } else {
                    self.state.save_status = Some("Default Music folder already listed".to_owned());
                }
            }
            SettingsAction::RemoveMusicFolder(idx) => {
                if idx < self.state.config.music_folders.len() {
                    self.state.config.music_folders.remove(idx);
                    dirty = true;
                }
            }
            SettingsAction::ToggleClipboardCapture => {
                self.state.config.clipboard_capture = !self.state.config.clipboard_capture;
                dirty = true;
            }
            SettingsAction::CycleSpotlightHotkey => {
                self.state.config.spotlight_hotkey = match self.state.config.spotlight_hotkey {
                    SpotlightHotkey::AltSpace => SpotlightHotkey::CtrlSpace,
                    SpotlightHotkey::CtrlSpace => SpotlightHotkey::AltSpace,
                };
                dirty = true;
            }
            SettingsAction::ToggleSpotlightFiles => {
                self.state.config.spotlight_files = !self.state.config.spotlight_files;
                dirty = true;
            }
            SettingsAction::ToggleSpotlightConversions => {
                self.state.config.spotlight_conversions = !self.state.config.spotlight_conversions;
                dirty = true;
            }
            SettingsAction::ToggleSpotlightClipboard => {
                self.state.config.spotlight_clipboard = !self.state.config.spotlight_clipboard;
                dirty = true;
            }
            SettingsAction::ToggleSpotlightRecents => {
                self.state.config.spotlight_recents = !self.state.config.spotlight_recents;
                dirty = true;
            }
            // General
            SettingsAction::ToggleReserveSpace => {
                self.state.config.reserve_screen_space = !self.state.config.reserve_screen_space;
                dirty = true;
            }
            SettingsAction::ToggleAutoHideFullscreen => {
                self.state.config.auto_hide_fullscreen = !self.state.config.auto_hide_fullscreen;
                dirty = true;
            }
            SettingsAction::ToggleLaunchAtLogin => {
                let cur = self.state.extra_bool("launch_at_login", false);
                self.state.set_extra_bool("launch_at_login", !cur);
                dirty = true;
            }
            SettingsAction::OpenConfigFolder => {
                open_path_shell(&self.data_dir);
            }
            SettingsAction::OpenCrashLog => {
                let logs = self.data_dir.join("logs");
                open_path_shell(if logs.exists() { &logs } else { &self.data_dir });
            }
            SettingsAction::ExportConfig => {
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let dst = self
                    .data_dir
                    .join("backups")
                    .join(format!("config-export-{ts}.json"));
                match serde_json::to_string_pretty(&self.state.config)
                    .map_err(|e| e.to_string())
                    .and_then(|j| atomic_write_text(&dst, &j, false).map_err(|e| e.to_string()))
                {
                    Ok(()) => {
                        self.state.save_status = Some(format!("Exported config-export-{ts}.json"));
                    }
                    Err(e) => {
                        self.state.save_status = Some(format!("Export failed: {e}"));
                    }
                }
            }
            SettingsAction::ImportConfig => {
                let bak = self.data_dir.join("config.json.bak");
                if let Ok(raw) = std::fs::read_to_string(&bak)
                    && let Ok(parsed) = serde_json::from_str::<WinBarConfig>(&raw)
                {
                    self.state.config = parsed;
                    self.state.save_status = Some("Restored from config.json.bak".to_owned());
                    dirty = true;
                } else {
                    self.state.save_status = Some("No config.json.bak found".to_owned());
                }
            }
            // Updates
            SettingsAction::CheckUpdates => {
                self.state.update_status = Some("Checking signed update feed…".to_owned());
                let tx = self.update_tx.clone();
                let hwnd_raw = hwnd.0 as isize;
                let _ = std::thread::Builder::new()
                    .name("winbar-v3-updater-check".to_owned())
                    .spawn(move || {
                        let out = crate::updater::http::check_latest_release_https(env!(
                            "CARGO_PKG_VERSION"
                        ));
                        let _ = tx.send(out);
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(hwnd_raw as *mut _)),
                                WM_APP_UPDATE_CHECK_DONE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    });
            }
            SettingsAction::SkipUpdateVersion => {
                if let Some(tag) = self.state.update_available_tag.take() {
                    let state_path = self.data_dir.join("update_state.json");
                    let mut u_state = crate::updater::UpdateCheckState::load(&state_path);
                    u_state.skipped_version = tag.clone();
                    let _ = u_state.save(&state_path);
                    self.state.update_available_url = None;
                    self.state.update_status = Some(format!("Skipped {tag}."));
                }
            }
            SettingsAction::InstallUpdate => {
                if self.state.update_downloading {
                    return;
                }
                let (Some(url), Some(tag)) = (
                    self.state.update_available_url.clone(),
                    self.state.update_available_tag.clone(),
                ) else {
                    self.state.update_status = Some("No downloadable update URL.".to_owned());
                    return;
                };
                let expected_size = self.state.update_available_size;
                let expected_sha = self.state.update_available_sha256.clone();
                self.state.update_downloading = true;
                self.state.update_progress = Some(0.0);
                self.state.update_status = Some(format!("Downloading {tag}…"));
                let hwnd_raw = hwnd.0 as isize;
                let tx = self.update_tx.clone();
                let _ = std::thread::Builder::new()
                    .name("winbar-v3-updater-download".to_owned())
                    .spawn(move || {
                        let cancel = std::sync::atomic::AtomicBool::new(false);
                        let res = crate::updater::apply::download_and_verify_update(
                            &url,
                            &tag,
                            expected_size,
                            expected_sha.as_deref(),
                            &cancel,
                            |_dl, _tot| {},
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
                                    let _ =
                                        tx.send(crate::updater::http::UpdateCheckOutcome::Error(
                                            "Verified (Dev build — won't overwrite target/)"
                                                .to_owned(),
                                        ));
                                }
                                Err(e) => {
                                    let _ =
                                        tx.send(crate::updater::http::UpdateCheckOutcome::Error(e));
                                }
                            },
                            Err(e) => {
                                let _ = tx.send(crate::updater::http::UpdateCheckOutcome::Error(e));
                            }
                        }
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(hwnd_raw as *mut _)),
                                WM_APP_UPDATE_CHECK_DONE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    });
            }
            SettingsAction::ToggleAutoCheckUpdates => {
                self.state.config.auto_check_updates = !self.state.config.auto_check_updates;
                dirty = true;
            }
            SettingsAction::Slider(id) => {
                if let Some(hit) = self
                    .hits
                    .iter()
                    .find(|h| h.action == SettingsAction::Slider(id))
                    .cloned()
                {
                    let ratio = ((click_x - (hit.rect.x + 8.0)) / (hit.rect.w - 16.0).max(1.0))
                        .clamp(0.0, 1.0);
                    self.dragging_slider = Some((id, hit.rect));
                    unsafe {
                        let _ = SetCapture(hwnd);
                    }
                    if self.apply_slider_ratio(id, ratio) {
                        unsafe {
                            let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(
                                Some(hwnd),
                                TIMER_SAVE_DEBOUNCE,
                                180,
                                None,
                            );
                        }
                    }
                }
            }
        }
        if dirty {
            self.persist_and_notify();
        }
        let _ = self.render();
    }
}
