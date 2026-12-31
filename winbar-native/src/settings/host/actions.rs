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
        let cfg = &self.state.config;
        let glass = crate::render::glass::resolve_glass_for_config(
            if tok.high_contrast {
                crate::config::schema::GlassBackground::Solid
            } else {
                cfg.glass_background
            },
            cfg.glass_tint,
            &tok,
            cfg.bar_opacity as f32,
            cfg.blur_strength,
            crate::render::glass::GlassSurface::Popup,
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
        let focused_action = self.focused_action.as_ref();
        let use_wall = glass.use_wallpaper_backdrop;
        let hwnd = self.window_hwnd;
        let mut frame = None;
        self.host.draw_content(dpi, |dc, _w, _h| {
            if use_wall {
                let mut wr = windows::Win32::Foundation::RECT::default();
                if unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut wr) }
                    .is_ok()
                {
                    let mon = crate::window::monitors::enumerate_monitors()
                        .into_iter()
                        .find(|m| {
                            let cx = (wr.left + wr.right) / 2;
                            let cy = (wr.top + wr.bottom) / 2;
                            cx >= m.bounds.left
                                && cx < m.bounds.right
                                && cy >= m.bounds.top
                                && cy < m.bounds.bottom
                        })
                        .map(|m| m.bounds)
                        .unwrap_or(wr);
                    crate::render::wallpaper_backdrop::draw_wallpaper_slice(
                        dc,
                        &factory,
                        Rect::new(0.0, 0.0, lw, lh),
                        12.0,
                        wr,
                        mon,
                    );
                    let to_c = |c: crate::render::glass::Rgba| {
                        windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                            r: c.r as f32 / 255.0,
                            g: c.g as f32 / 255.0,
                            b: c.b as f32 / 255.0,
                            a: c.a as f32 / 255.0,
                        }
                    };
                    let stops = [
                        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                            position: 0.0,
                            color: to_c(glass.tint_top),
                        },
                        windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP {
                            position: 1.0,
                            color: to_c(glass.tint_bot),
                        },
                    ];
                    if let Ok(coll) = unsafe {
                        windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateGradientStopCollection(
                            dc,
                            &stops,
                            windows::Win32::Graphics::Direct2D::D2D1_GAMMA_2_2,
                            windows::Win32::Graphics::Direct2D::D2D1_EXTEND_MODE_CLAMP,
                        )
                    } && let Ok(br) = unsafe {
                        dc.CreateLinearGradientBrush(
                            &windows::Win32::Graphics::Direct2D::D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                                startPoint: windows_numerics::Vector2 { X: 0.0, Y: 0.0 },
                                endPoint: windows_numerics::Vector2 { X: 0.0, Y: lh },
                            },
                            None,
                            &coll,
                        )
                    } {
                        unsafe {
                            dc.FillRectangle(
                                &windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                                    left: 0.0,
                                    top: 0.0,
                                    right: lw,
                                    bottom: lh,
                                },
                                &br,
                            );
                        }
                    }
                }
            }
            frame = Some(draw_settings_window(
                dc,
                &factory,
                text,
                lw,
                lh,
                state,
                hovered_action,
                focused_action,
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
                // Re-render once with clamped scroll_y so collapsed sections don't leave blank space.
                let tok2 = self.tokens();
                let state2 = &self.state;
                let hov2 = self.hovered_action.as_ref();
                let foc2 = self.focused_action.as_ref();
                let mut frame2 = None;
                let _ = self.host.draw_content(dpi, |dc, _w, _h| {
                    frame2 = Some(draw_settings_window(
                        dc,
                        &factory,
                        &mut self.text,
                        lw,
                        lh,
                        state2,
                        hov2,
                        foc2,
                        &tok2,
                    )?);
                    Ok(())
                });
                if let Some(f2) = frame2 {
                    self.hits = f2.hits;
                    self.drop_targets = f2.drop_targets;
                    self.state.max_scroll_y = f2.max_scroll_y;
                }
            }
        }
        Ok(())
    }

    pub(super) fn apply_taskbar_now(&self) {
        let cfg = &self.state.config;
        let jpath = self.data_dir.join("taskbar_journal.json");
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

    pub(super) fn persist_and_notify(&mut self) {
        let cfg_path = self.data_dir.join("config.json");
        match self.state.save_to(&cfg_path) {
            Ok(()) => {
                self.state.save_failed = false;
                self.state.backup_exists = self.data_dir.join("config.json.bak").exists();
                if let Some(target) = self.notify_hwnd {
                    unsafe {
                        let _ = PostMessageW(
                            Some(target),
                            WM_APP_SETTINGS_CHANGED,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "Settings save failed");
                self.state.save_failed = true;
                self.state.save_status = Some(format!("Save failed: {err}"));
            }
        }
    }

    pub(super) fn current_slider_ratio(&self, id: SliderId) -> f32 {
        match id {
            SliderId::BarHeight => (self.state.config.bar_height.clamp(24, 40) - 24) as f32 / 16.0,
            SliderId::ItemSpacing => self.state.config.item_spacing.clamp(0, 12) as f32 / 12.0,
            SliderId::BarOpacity => {
                ((self.state.config.bar_opacity * 100.0).clamp(15.0, 100.0) as f32 - 15.0) / 85.0
            }
            SliderId::BlurStrength => self.state.config.blur_strength.clamp(0, 100) as f32 / 100.0,
            SliderId::CornerRadius => self.state.config.corner_radius.clamp(0, 16) as f32 / 16.0,
            SliderId::GlassTint => self.state.config.glass_tint.clamp(0, 100) as f32 / 100.0,
            SliderId::TaskbarPillRadius => {
                self.state.config.taskbar_pill_radius.clamp(0, 24) as f32 / 24.0
            }
            SliderId::TaskbarPillPadding => {
                self.state.config.taskbar_pill_padding.clamp(0, 48) as f32 / 48.0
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
                let prev_style = self.state.config.corner_style;
                self.state.config.corner_radius = val;
                self.state.config.corner_style = crate::config::schema::CornerStyle::Rounded;
                prev != val || prev_style != crate::config::schema::CornerStyle::Rounded
            }
            SliderId::GlassTint => {
                let prev = self.state.config.glass_tint;
                self.state.config.glass_tint = val;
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
                if p == SettingsPage::Taskbar {
                    return;
                }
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
                    SearchFocus::ProfileName => {
                        self.state.config.user_display_name.clear();
                        dirty = true;
                    }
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
                let (side, cur_idx) = if let Some(i) =
                    self.state.config.layout.left.iter().position(|w| w == id)
                {
                    (WidgetSide::Left, i)
                } else if let Some(i) = self.state.config.layout.right.iter().position(|w| w == id)
                {
                    (WidgetSide::Right, i)
                } else {
                    (WidgetSide::Right, 0)
                };
                self.state.selected_widget = Some(id);
                self.state.drag = Some(DragState {
                    id,
                    curr_y: click_y,
                    target_side: side,
                    target_index: cur_idx,
                });
                unsafe {
                    let _ = SetCapture(hwnd);
                }
            }
            SettingsAction::Undo => {
                dirty = self.state.undo();
            }
            SettingsAction::UndoFullReset => {
                dirty = self.state.undo_full_reset();
            }
            SettingsAction::RetrySave => {
                self.persist_and_notify();
                let _ = self.render();
                return;
            }
            SettingsAction::ResetLayout => {
                self.state.reset_layout_defaults();
                dirty = true;
            }
            SettingsAction::RestoreDefaults => {
                let body = HSTRING::from(
                    "This resets all Infinity Bar preferences — layout, appearance, music, calendar, clipboard, search, and update settings — to defaults.\n\nYour 'Start with Windows' setting and saved backups will not be changed.\n\nRestore defaults now?",
                );
                let title = HSTRING::from("Restore Default Settings");
                let answer = unsafe {
                    windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
                        Some(hwnd),
                        &body,
                        &title,
                        windows::Win32::UI::WindowsAndMessaging::MB_YESNO
                            | windows::Win32::UI::WindowsAndMessaging::MB_ICONWARNING
                            | windows::Win32::UI::WindowsAndMessaging::MB_DEFBUTTON2,
                    )
                };
                if answer == windows::Win32::UI::WindowsAndMessaging::IDYES {
                    self.state.restore_defaults();
                    dirty = true;
                }
            }
            // Appearance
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
            SettingsAction::SetBarStyle(s) => {
                if self.state.config.bar_style != s {
                    self.state.config.bar_style = s;
                    dirty = true;
                }
            }
            SettingsAction::SetGlassBackground(bg) => {
                if self.state.config.glass_background != bg {
                    self.state.config.glass_background = bg;
                    dirty = true;
                }
            }
            SettingsAction::SetDisplayMonitor(key) => {
                if !self.state.config.display_target.eq_ignore_ascii_case(&key) {
                    self.state.config.display_target = key;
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
            SettingsAction::SetMotionPref(mp) => {
                if self.state.config.motion_mode != mp {
                    self.state.config.motion_mode = mp;
                    dirty = true;
                }
            }
            SettingsAction::ToggleAdvancedAppearance => {
                self.state.show_advanced_appearance = !self.state.show_advanced_appearance;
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
            SettingsAction::SetMediaBarStyle(s) => {
                if self.state.config.media_bar_style != s {
                    self.state.config.media_bar_style = s;
                    dirty = true;
                }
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
            SettingsAction::SetMediaWheelAction(a) => {
                if self.state.config.media_wheel_action != a {
                    self.state.config.media_wheel_action = a;
                    dirty = true;
                }
            }
            SettingsAction::ToggleBatteryPercent => {
                self.state.config.show_battery_percent = !self.state.config.show_battery_percent;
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
                if let Some(folder) = pick_folder_dialog(hwnd, "Choose a Music Folder") {
                    if !self
                        .state
                        .config
                        .music_folders
                        .iter()
                        .any(|f| f.eq_ignore_ascii_case(&folder))
                    {
                        self.state.config.music_folders.push(folder);
                        self.state.save_status = Some("Added Music folder".to_owned());
                        dirty = true;
                    } else {
                        self.state.save_status = Some("Folder already listed".to_owned());
                    }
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
            SettingsAction::SetSpotlightHotkey(hk) => {
                if self.state.config.spotlight_hotkey != hk {
                    self.state.config.spotlight_hotkey = hk;
                    dirty = true;
                }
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
            // Taskbar customization (live journaled Windows taskbar)
            SettingsAction::ToggleTaskbarHideTray => {
                self.state.config.taskbar_hide_tray = !self.state.config.taskbar_hide_tray;
                dirty = true;
            }
            SettingsAction::ToggleTaskbarHideClock => {
                self.state.config.taskbar_hide_clock = !self.state.config.taskbar_hide_clock;
                dirty = true;
            }
            SettingsAction::SetTaskbarSearchMode(m) => {
                if self.state.config.taskbar_search_mode != m {
                    self.state.config.taskbar_search_mode = m;
                    self.apply_taskbar_now();
                    dirty = true;
                }
            }
            SettingsAction::ToggleTaskbarHideTaskView => {
                self.state.config.taskbar_hide_task_view =
                    !self.state.config.taskbar_hide_task_view;
                self.apply_taskbar_now();
                dirty = true;
            }
            SettingsAction::ToggleTaskbarHideWidgets => {
                self.state.config.taskbar_hide_widgets = !self.state.config.taskbar_hide_widgets;
                self.apply_taskbar_now();
                dirty = true;
            }
            SettingsAction::SetTaskbarAlignment(a) => {
                if self.state.config.taskbar_alignment != a {
                    self.state.config.taskbar_alignment = a;
                    self.apply_taskbar_now();
                    dirty = true;
                }
            }
            SettingsAction::SetTaskbarSize(s) => {
                if self.state.config.taskbar_size != s {
                    self.state.config.taskbar_size = s;
                    self.apply_taskbar_now();
                    dirty = true;
                }
            }
            SettingsAction::SetTaskbarCombine(c) => {
                if self.state.config.taskbar_combine != c {
                    self.state.config.taskbar_combine = c;
                    self.apply_taskbar_now();
                    dirty = true;
                }
            }
            SettingsAction::ToggleTaskbarPillMode => {
                self.state.config.taskbar_pill_mode = !self.state.config.taskbar_pill_mode;
                dirty = true;
            }
            SettingsAction::ToggleTaskbarAutofitPill => {
                self.state.config.taskbar_autofit_pill = !self.state.config.taskbar_autofit_pill;
                dirty = true;
            }
            SettingsAction::ToggleTaskbarAutoHide => {
                self.state.config.taskbar_auto_hide = !self.state.config.taskbar_auto_hide;
                self.apply_taskbar_now();
                dirty = true;
            }
            SettingsAction::ToggleTaskbarRestoreOnExit => {
                self.state.config.taskbar_restore_on_exit =
                    !self.state.config.taskbar_restore_on_exit;
                dirty = true;
            }
            SettingsAction::ResetTaskbarNow => {
                let jpath = self.data_dir.join("taskbar_journal.json");
                let msg = crate::taskbar::live::restore_taskbar_from_journal(&jpath)
                    .unwrap_or_else(|e| format!("Reset failed: {e}"));
                self.state.config.taskbar_hide_tray = false;
                self.state.config.taskbar_hide_clock = false;
                self.state.config.taskbar_pill_mode = false;
                self.state.config.taskbar_hide_task_view = false;
                self.state.config.taskbar_hide_widgets = false;
                self.state.config.taskbar_search_mode = 3;
                self.state.config.taskbar_alignment = 1;
                self.state.config.taskbar_size = 1;
                self.state.config.taskbar_combine = 0;
                self.state.config.taskbar_auto_hide = false;
                self.state.save_status = Some(msg);
                dirty = true;
            }
            // General
            SettingsAction::FocusProfileName => {
                self.state.search_focus = SearchFocus::ProfileName;
                let _ = self.render();
            }
            SettingsAction::ClearProfileName => {
                self.state.config.user_display_name.clear();
                self.state.search_focus = SearchFocus::None;
                dirty = true;
            }
            SettingsAction::ToggleReserveSpace => {
                self.state.config.reserve_screen_space = !self.state.config.reserve_screen_space;
                dirty = true;
            }
            SettingsAction::ToggleAutoHideFullscreen => {
                self.state.config.auto_hide_fullscreen = !self.state.config.auto_hide_fullscreen;
                dirty = true;
            }
            SettingsAction::ToggleLaunchAtLogin => {
                let target = !is_launch_at_login_enabled();
                match set_launch_at_login(target) {
                    Ok(()) => {
                        self.state.launch_at_login = target;
                        self.state.set_extra_bool("launch_at_login", target);
                        self.state.save_status = Some(if target {
                            "Starts with Windows".to_owned()
                        } else {
                            "Removed from startup".to_owned()
                        });
                        dirty = true;
                    }
                    Err(e) => {
                        self.state.save_status = Some(format!("Startup update failed: {e}"));
                    }
                }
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
                    .join(format!("config-backup-{ts}.json"));
                match serde_json::to_string_pretty(&self.state.config)
                    .map_err(|e| e.to_string())
                    .and_then(|j| atomic_write_text(&dst, &j, false).map_err(|e| e.to_string()))
                {
                    Ok(()) => {
                        self.state.last_backup_path = Some(dst.display().to_string());
                        self.state.save_status = Some(format!("Backup: config-backup-{ts}.json"));
                    }
                    Err(e) => {
                        self.state.save_status = Some(format!("Backup failed: {e}"));
                    }
                }
            }
            SettingsAction::RestoreBackup => {
                let bak = self.data_dir.join("config.json.bak");
                if !bak.exists() {
                    self.state.backup_exists = false;
                    self.state.save_status = Some("No backup file found".to_owned());
                    let _ = self.render();
                    return;
                }
                match std::fs::read_to_string(&bak) {
                    Ok(raw) => {
                        let parsed = crate::config::migrate::parse_and_migrate(&raw)
                            .map(|(cfg, _)| cfg)
                            .or_else(|_| {
                                serde_json::from_str::<WinBarConfig>(&raw)
                                    .map_err(|e| e.to_string())
                            });
                        match parsed {
                            Ok(cfg) => {
                                self.state.push_full_undo();
                                self.state.config = cfg;
                                self.state.save_status =
                                    Some("Restored config.json.bak".to_owned());
                                dirty = true;
                            }
                            Err(e) => {
                                self.state.save_status = Some(format!("Invalid backup: {e}"));
                            }
                        }
                    }
                    Err(e) => {
                        self.state.save_status = Some(format!("Could not read backup: {e}"));
                    }
                }
            }
            SettingsAction::ImportConfig => {
                let Some(path) = pick_json_file_dialog(hwnd, "Import Infinity Bar Configuration")
                else {
                    self.state.save_status = Some("Import cancelled".to_owned());
                    let _ = self.render();
                    return;
                };
                match std::fs::read_to_string(&path) {
                    Ok(raw) => {
                        let parsed = crate::config::migrate::parse_and_migrate(&raw)
                            .map(|(cfg, _)| cfg)
                            .or_else(|_| {
                                serde_json::from_str::<WinBarConfig>(&raw)
                                    .map_err(|e| e.to_string())
                            });
                        match parsed {
                            Ok(cfg) => {
                                self.state.push_full_undo();
                                self.state.config = cfg;
                                let fname = path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| "config.json".to_owned());
                                self.state.save_status = Some(format!("Imported {fname}"));
                                dirty = true;
                            }
                            Err(e) => {
                                self.state.save_status = Some(format!("Invalid config: {e}"));
                            }
                        }
                    }
                    Err(e) => {
                        self.state.save_status = Some(format!("Could not read file: {e}"));
                    }
                }
            }
            // Updates
            SettingsAction::CheckUpdates => {
                if self.update_checking || self.state.update_downloading {
                    return;
                }
                self.update_checking = true;
                self.state.update_status = Some("Checking GitHub Releases…".to_owned());
                let tx = self.update_tx.clone();
                let hwnd_raw = hwnd.0 as isize;
                let _ = std::thread::Builder::new()
                    .name("winbar-v3-updater-check".to_owned())
                    .spawn(move || {
                        let out = crate::updater::http::check_latest_release_https(env!(
                            "CARGO_PKG_VERSION"
                        ));
                        let _ = tx.send(SettingsUpdateEvent::Check(out));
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
                    if let Some(target) = self.notify_hwnd {
                        unsafe {
                            let _ = PostMessageW(
                                Some(target),
                                WM_APP_SETTINGS_CHANGED,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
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
                self.update_cancel
                    .store(false, std::sync::atomic::Ordering::Release);
                let cancel = std::sync::Arc::clone(&self.update_cancel);
                let hwnd_raw = hwnd.0 as isize;
                let bar_raw = self.notify_hwnd.map(|h| h.0 as isize).unwrap_or(0);
                let tx = self.update_tx.clone();
                let _ = std::thread::Builder::new()
                    .name("winbar-v3-updater-download".to_owned())
                    .spawn(move || {
                        let mut last_pct: i32 = -1;
                        let tx_prog = tx.clone();
                        let res = crate::updater::apply::download_and_verify_update(
                            &url,
                            &tag,
                            expected_size,
                            expected_sha.as_deref(),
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
                                    let _ = tx_prog.send(SettingsUpdateEvent::Progress(ratio));
                                    unsafe {
                                        let _ = PostMessageW(
                                            Some(HWND(hwnd_raw as *mut _)),
                                            WM_APP_UPDATE_CHECK_DONE,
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
                                    if bar_raw != 0 {
                                        let _ = PostMessageW(
                                            Some(HWND(bar_raw as *mut _)),
                                            WM_CLOSE,
                                            WPARAM(0),
                                            LPARAM(0),
                                        );
                                    }
                                    let _ = PostMessageW(
                                        Some(HWND(hwnd_raw as *mut _)),
                                        WM_CLOSE,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                },
                                Ok(false) => {
                                    let _ = tx.send(SettingsUpdateEvent::InstallDone(
                                        "Verified (Dev build — won't overwrite target/)".to_owned(),
                                    ));
                                }
                                Err(e) => {
                                    let _ = tx.send(SettingsUpdateEvent::InstallError(e));
                                }
                            },
                            Err(e) => {
                                let _ = tx.send(SettingsUpdateEvent::InstallError(e));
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

fn open_file_dialog(hwnd: HWND, title: &str, folders_only: bool) -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
        SIGDN_FILESYSPATH,
    };

    unsafe {
        let init_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = init_hr.is_ok();
        let out = (|| -> Option<std::path::PathBuf> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let mut opts = FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
            if folders_only {
                opts |= FOS_PICKFOLDERS;
            }
            let _ = dialog.SetOptions(opts);
            let title_w = HSTRING::from(title);
            let _ = dialog.SetTitle(&title_w);
            dialog.Show(Some(hwnd)).ok()?;
            let item = dialog.GetResult().ok()?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path_str = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0.cast()));
            path_str.map(std::path::PathBuf::from)
        })();
        if should_uninit {
            CoUninitialize();
        }
        out
    }
}

fn pick_folder_dialog(hwnd: HWND, title: &str) -> Option<String> {
    open_file_dialog(hwnd, title, true).map(|p| p.to_string_lossy().into_owned())
}

fn pick_json_file_dialog(hwnd: HWND, title: &str) -> Option<std::path::PathBuf> {
    open_file_dialog(hwnd, title, false)
}

const RUN_KEY_PATH: &str = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "WinBar";

/// Queries the real Windows HKCU Run key and verifies it points to this executable.
pub fn is_launch_at_login_enabled() -> bool {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegGetValueW, RegOpenKeyExW,
    };
    let subkey = HSTRING::from(RUN_KEY_PATH);
    let name = HSTRING::from(RUN_VALUE_NAME);
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut size = 0u32;
        if RegGetValueW(
            hkey,
            PCWSTR::null(),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
        .is_err()
            || size <= 4
        {
            let _ = RegCloseKey(hkey);
            return false;
        }
        let mut wbuf = vec![0u16; (size as usize).div_ceil(2)];
        let ok = RegGetValueW(
            hkey,
            PCWSTR::null(),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(wbuf.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if !ok {
            return false;
        }
        let end = wbuf.iter().position(|&c| c == 0).unwrap_or(wbuf.len());
        let val = String::from_utf16_lossy(&wbuf[..end])
            .trim()
            .trim_matches('"')
            .to_ascii_lowercase();
        let cur = std::env::current_exe()
            .map(|p| {
                p.to_string_lossy()
                    .trim_start_matches(r"\\?\")
                    .to_ascii_lowercase()
            })
            .unwrap_or_default();
        !val.is_empty() && !cur.is_empty() && val.trim_start_matches(r"\\?\") == cur
    }
}

/// Registers or removes the current executable in `HKCU\...\Run` (zero admin rights needed).
fn set_launch_at_login(enabled: bool) -> std::result::Result<(), String> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegDeleteValueW, RegSetValueExW,
    };
    let subkey = HSTRING::from(RUN_KEY_PATH);
    let name = HSTRING::from(RUN_VALUE_NAME);
    let mut hkey = HKEY::default();
    unsafe {
        let res = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        );
        if res.is_err() {
            return Err(format!("Registry open error {}", res.0));
        }
        let op_res = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let quoted = format!("\"{}\"", exe.display());
            let mut wide: Vec<u16> = quoted.encode_utf16().collect();
            wide.push(0);
            let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
            let rc = RegSetValueExW(hkey, PCWSTR(name.as_ptr()), Some(0), REG_SZ, Some(bytes));
            if rc.is_ok() {
                Ok(())
            } else {
                Err(format!("Registry write error {}", rc.0))
            }
        } else {
            let rc = RegDeleteValueW(hkey, PCWSTR(name.as_ptr()));
            // Ignore ERROR_FILE_NOT_FOUND (2) when already removed.
            if rc.is_ok() || rc.0 == 2 {
                Ok(())
            } else {
                Err(format!("Registry delete error {}", rc.0))
            }
        };
        let _ = RegCloseKey(hkey);
        op_res
    }
}
