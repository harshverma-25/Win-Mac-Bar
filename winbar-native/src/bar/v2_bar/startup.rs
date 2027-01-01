//! Bar window creation, runtime boot, and message loop (split from window_proc.rs).

use super::window_proc::bar_wnd_proc;
use super::*;

pub(super) fn register_spotlight_hotkey(
    hwnd: HWND,
    pref: crate::config::schema::SpotlightHotkey,
) -> (bool, &'static str, Option<String>) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
    };
    let (mod_key, hk_label) = match pref {
        crate::config::schema::SpotlightHotkey::AltSpace => (MOD_ALT, "Alt+Space"),
        crate::config::schema::SpotlightHotkey::CtrlSpace => (MOD_CONTROL, "Ctrl+Space"),
    };
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_SPOTLIGHT_ID);
    }
    if unsafe {
        RegisterHotKey(
            Some(hwnd),
            HOTKEY_SPOTLIGHT_ID,
            HOT_KEY_MODIFIERS(mod_key.0 | MOD_NOREPEAT.0),
            VK_SPACE,
        )
    }
    .is_ok()
    {
        (true, hk_label, None)
    } else {
        (false, hk_label, Some(format!("{hk_label} already in use")))
    }
}

/// Runs the real unified WinBar V3 Top Menu Bar (default production entry point).
pub fn run_winbar(data_dir: std::path::PathBuf, opts: WinBarOptions) -> Result<i32> {
    let startup_t0 = Instant::now();
    let monitors = enumerate_monitors();
    let mut runtime = AppRuntime::new(data_dir, opts.bar_style_override);
    if let Some(ref tm) = opts.theme_mode_override {
        runtime.theme_mode_override = match tm.trim().to_ascii_lowercase().as_str() {
            "light" | "daylight" => Some(ThemeMode::Light),
            "dark" => Some(ThemeMode::Dark),
            "auto" => Some(ThemeMode::Auto),
            _ => None,
        };
    }
    let target = select_target_monitor(&monitors, &runtime.config().display_target).ok_or(
        WinBarError::Window {
            operation: "select_target_monitor",
            win_error: 0,
        },
    )?;

    let dpi = target.dpi.max(96);
    let scale = dpi as f32 / 96.0;
    let bar_h_dip = (runtime.config().bar_height.clamp(22, 48)) as f32;
    let eff_style = runtime.effective_bar_style();
    let top_pad = match eff_style {
        BarStyle::Docked => 0.0,
        BarStyle::Floating | BarStyle::Islands => 4.0,
    };
    let win_h_dip = bar_h_dip + top_pad * 2.0;
    let screen_w_px = (target.bounds.right - target.bounds.left).max(1);
    let win_h_px = (win_h_dip * scale).round().max(1.0) as i32;
    let reserve_appbar =
        !opts.disable_appbar && !opts.safe_mode && runtime.config().reserve_screen_space;
    let bar_y_px = target.bounds.top;

    let hmod = unsafe { GetModuleHandleW(None) }.map_err(|err| WinBarError::Window {
        operation: "GetModuleHandleW(WinBar)",
        win_error: err.code().0 as u32,
    })?;
    let cls = HSTRING::from(BAR_CLASS);
    let title = HSTRING::from("WinBar");
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(bar_wnd_proc),
        hInstance: HINSTANCE(hmod.0),
        hCursor: cursor,
        lpszClassName: PCWSTR(cls.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassExW(&wc);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            &cls,
            &title,
            WS_POPUP,
            target.bounds.left,
            bar_y_px,
            screen_w_px,
            win_h_px,
            None,
            None,
            Some(HINSTANCE(hmod.0)),
            None,
        )
    }
    .map_err(|err| WinBarError::Window {
        operation: "CreateWindowExW(WinBar)",
        win_error: err.code().0 as u32,
    })?;

    let appbar = if reserve_appbar {
        Some(AppBarReservation::register(hwnd, target.bounds, win_h_px))
    } else {
        None
    };
    let tray = if !opts.disable_tray {
        Some(TrayIconGuard::add(hwnd, 1, "WinBar 3.0"))
    } else {
        None
    };

    let gpu = GpuDevice::create()?;
    let text = TextRenderer::new(gpu.dwrite_factory.clone());
    let host = CompositionHost::new_with_options(
        hwnd,
        &gpu,
        screen_w_px as u32,
        win_h_px as u32,
        0.0,
        true,
    )?;
    let last_clock = runtime.clock_parts();
    runtime.start_scheduler(hwnd);

    let work_area = Rect::new(
        0.0,
        win_h_dip,
        screen_w_px as f32 / scale,
        (target.work_area.bottom - bar_y_px).max(100) as f32 / scale,
    );

    let (cc_tx, cc_rx) = mpsc::sync_channel(32);
    let (media_tx, media_rx) = mpsc::sync_channel(16);
    let (spot_tx, spot_rx) = mpsc::sync_channel(16);
    let (widget_tx, widget_rx) = mpsc::sync_channel(16);
    let audio_tx = cc_tx.clone();
    let audio_hwnd_raw = hwnd.0 as isize;
    let audio_worker = AudioWorker::new(Box::new(move |res| {
        let ev = match res {
            AudioWorkerResult::Master(snap) => CcAsyncEvent::MasterAudio { snap },
            AudioWorkerResult::AppVolume { outcome, .. } => match outcome {
                ServiceOutcome::Success(()) => return,
                other => CcAsyncEvent::AppAudioError {
                    message: other.user_message(),
                },
            },
            AudioWorkerResult::AppMute { outcome, .. } => match outcome {
                ServiceOutcome::Success(_) => return,
                other => CcAsyncEvent::AppAudioError {
                    message: other.user_message(),
                },
            },
        };
        let _ = audio_tx.try_send(ev);
        unsafe {
            let _ = PostMessageW(
                Some(HWND(audio_hwnd_raw as *mut _)),
                WM_APP_CC_UPDATE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }));
    let mut spot_hotkey_registered = false;
    let mut spot_state = SpotlightState::default();
    if !opts.safe_mode && !opts.disable_tray {
        let (ok, hk_label, conflict) =
            register_spotlight_hotkey(hwnd, runtime.config().spotlight_hotkey);
        spot_state.hotkey_label = hk_label.to_owned();
        spot_hotkey_registered = ok;
        if conflict.is_some() {
            spot_state.hotkey_conflict = conflict;
            tracing::info!(
                hotkey = hk_label,
                "Spotlight hotkey already registered; continuing cleanly"
            );
        }
    }
    let taskbar_created_msg = crate::window::tray::taskbar_created_msg();
    let mut initial_cc = ControlCenterState::default();
    if let Some(ref p) = opts.cc_page {
        initial_cc.page = match p.trim().to_ascii_lowercase().as_str() {
            "wifi" => ControlCenterPage::Wifi,
            "bluetooth" | "bt" => ControlCenterPage::Bluetooth,
            "mixer" | "sound" => ControlCenterPage::Mixer,
            _ => ControlCenterPage::Main,
        };
    }
    let user_avatar_bytes = crate::widgets::user::load_windows_avatar_bytes();
    let (bar_update_tx, bar_update_rx) = mpsc::channel();
    let auto_open_mode = opts.open_popup.is_some() || opts.smoke_close_ms.is_some();

    let mut initial_clip = ClipboardHistory::default();
    initial_clip.load_encrypted_history(&runtime.data_dir);
    let mut st = Box::new(UnifiedBarState {
        runtime,
        gpu,
        text,
        host,
        _appbar: appbar,
        _tray: tray,
        disable_appbar: opts.disable_appbar,
        disable_tray: opts.disable_tray,
        safe_mode: opts.safe_mode,
        taskbar_created_msg,
        bar_hwnd: hwnd,
        bar_height: bar_h_dip,
        window_height: win_h_dip,
        top_pad,
        screen_w: screen_w_px as f32 / scale,
        screen_y: bar_y_px,
        monitor_bounds: target.bounds,
        fullscreen_hidden: false,
        work_area,
        dpi,
        transparency_on: system_transparency_enabled(),
        hovered: None,
        bar_cursor: crate::ui::CursorKind::Arrow,
        hits: Vec::new(),
        bar_drag: None,
        user_avatar_bytes,
        user_spin_t: 1.0,
        available_update: None,
        bar_update_downloading: false,
        bar_update_progress: None,
        bar_update_status: None,
        bar_update_tx,
        bar_update_rx,
        popups: PopupManager::default(),
        popup_hwnd: None,
        popup_host: None,
        popup_closing: false,
        anim_frame_interval_ms: 0,
        popup_w_dip: CC_POPUP_W_DIP,
        popup_h_dip: CC_POPUP_H_DIP,
        popup_anchor_px: None,
        cc_state: initial_cc,
        cc_hits: Vec::new(),
        cc_hovered: None,
        cc_dragging: None,
        cc_pw_hwnd: None,
        cc_suspend_dismiss: false,
        auto_open_mode,
        cc_tx,
        cc_rx,
        audio_worker,
        bg_pool: crate::services::executor::BoundedExecutor::new("winbar-v3-bg", 3, 32),
        media_hits: Vec::new(),
        media_hovered: None,
        media_setup_presented: None,
        media_cursor: crate::ui::CursorKind::Arrow,
        media_dragging: None,
        media_bar_sub_hits: Vec::new(),
        media_bar_sub_hover: None,
        media_spin_active: false,
        media_ambient_last: None,
        media_wave: None,
        media_bar_marquee: None,
        media_last_poll: None,
        media_seek: None,
        media_history_writes: Default::default(),
        media_last_smtc_sample: None,
        media_handoff: None,
        media_external_cancel: Default::default(),
        media_internal_track: None,
        media_suspended: None,
        media_user_paused: false,
        media_reopen_on_play: false,
        media_retained_resume: false,
        media_attempt_tier: 1,
        media_stream_expiry: None,
        media_loopback_route: None,
        media_recovery_deadline: None,
        media_recovery_progress_since: None,
        media_refresh_attempted: false,
        media_last_prefetch_check: None,
        backdrop_key: None,
        media_tx,
        media_rx,
        media_edit_hwnd: None,
        media_search_req: crate::services::RequestTracker::default(),
        media_search_cancel: Default::default(),
        media_radio_request: None,
        media_radio_retry_at: None,
        media_radio_loaded: false,
        media_suggest_req: crate::services::RequestTracker::default(),
        media_stream_req: crate::services::RequestTracker::default(),
        media_playback_started_at: None,
        media_stream_cancel: Default::default(),
        media_volume_save_pending: false,
        media_last_watchdog_check: None,
        local_player: MediaFoundationPlayer::new(),
        spot_state,
        spot_hits: Vec::new(),
        spot_apps: Vec::new(),
        spot_apps_loading: false,
        spot_pending_query: None,
        spot_edit_hwnd: None,
        spot_cancel: None,
        spot_tx,
        spot_rx,
        spot_hotkey_registered,
        spot_anim_active: false,
        widget_tx,
        widget_rx,
        widget_drives_loading: false,
        widget_hits: Vec::new(),
        widget_timer: TimerState::default(),
        timer_ui: crate::widgets::render::TimerUiState::default(),
        timer_anim_active: false,
        widget_clipboard: initial_clip,
        clipboard_ui: crate::widgets::clipboard::ClipboardUiState::default(),
        clip_anim_active: false,
        screenshot_ui: crate::widgets::screenshot::ScreenshotUiState::default(),
        pending_ss_drag: None,
        pending_clip_drag: None,
        widget_weather_unit: WeatherUnit::Celsius,
        weather_ui: crate::widgets::weather::WeatherUiState::default(),
        weather_anim_active: false,
        weather_anim_fast: false,
        weather_fetching: false,
        weather_city_seq: 0,
        widget_sys_history: SysStatsState::default(),
        widget_cal_view: None,
        clock_ui: crate::widgets::render::ClockUiState {
            utc_offset: crate::widgets::clock::local_utc_offset_label(),
            ..Default::default()
        },
        clock_anim_active: false,
        clock_cursor: crate::ui::CursorKind::Arrow,
        sys_stats_ui: crate::widgets::render::SysStatsUiState::default(),
        sys_stats_anim_active: false,
        sys_stats_cursor: crate::ui::CursorKind::Arrow,
        last_stats_seq: 0,
        cc_anim_active: false,
        last_bt_connected_count: 0,
        last_sent_brightness: None,
        bar_anim: bar_anim::BarIconAnimState::default(),
        bar_anim_active: false,
        last_audio_state: None,
        widget_drives_cache: Vec::new(),
        geometry_cache: None,
        widget_load_generation: 0,
        capture_loading: false,
        widget_drives_last_refresh: None,
        widget_notes_cache: NotesState::default(),
        widget_shelf: crate::widgets::shelf::ShelfState::default(),
        notes_hovered: None,
        notes_copied_toast: false,
        tools_hovered: None,
        home_panel: crate::widgets::user::HomePanelState::default(),
        todos: crate::widgets::todos::TodosState::default(),
        home_hovered: None,
        home_cursor: crate::ui::CursorKind::Arrow,
        shot_peek: None,
        shot_fly: None,
        focus_prev_dnd: None,
        last_clipboard_sequence: None,
        self_copy_clipboard_sequence: None,
        recorded_capture_ids: Default::default(),
        native_capture_peek: None,
        pending_shelf_drag: None,
        notes_edit_hwnd: None,
        widget_weather_cache: None,
        popup_opened_at: None,
        edit_bg_brush: None,
        edit_font: None,
        settings_hwnd: None,
        last_clock,
    });
    st.todos = crate::widgets::todos::TodosState::load(&st.runtime.data_dir.join("todos.json"));
    st.init_media_from_config();
    // Dedicated fast MTA SMTC poller (caches session manager once, detects Brave/YouTube Shorts in <=1.5s!).
    {
        let tx = st.media_tx.clone();
        let hwnd_raw = hwnd.0 as isize;
        let _ = std::thread::Builder::new()
            .name("winbar-v3-smtc-mta".to_owned())
            .spawn(move || {
                let _apt = ApartmentGuard::init_mta("smtc-mta").ok();
                let mut mgr: Option<
                    windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager,
                > = None;
                let mut next_smtc_retry = std::time::Instant::now();
                let mut backoff_secs: u64 = 3;
                let mut last_sig = String::new();
                let mut last_session = None;
                loop {
                    if !unsafe {
                        windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(HWND(
                            hwnd_raw as *mut _,
                        )))
                        .as_bool()
                    } {
                        break;
                    }
                    if mgr.is_none() && std::time::Instant::now() >= next_smtc_retry {
                        if let Some(m) = crate::media::smtc::request_smtc_manager() {
                            mgr = Some(m);
                            backoff_secs = 3;
                            tracing::info!("SMTC session manager connected");
                        } else {
                            next_smtc_retry = std::time::Instant::now()
                                + std::time::Duration::from_secs(backoff_secs);
                            backoff_secs = (backoff_secs * 2).min(30);
                        }
                    }

                    let sampled_at = Instant::now();
                    let mut chosen: Option<crate::media::MediaSnapshot> = None;
                    if let Some(ref m) = mgr {
                        let out = crate::media::smtc::query_smtc_snapshot_with_manager(m, None);
                        if let ServiceOutcome::Success(snap) = out {
                            if snap.has_session {
                                chosen = Some(snap);
                            }
                        } else {
                            // Reset manager so transient service restarts self-heal automatically.
                            mgr = None;
                            next_smtc_retry = std::time::Instant::now()
                                + std::time::Duration::from_secs(backoff_secs);
                            backoff_secs = (backoff_secs * 2).min(30);
                        }
                    }

                    // Zero-NPSMSvc CoreAudio + Window-Title fallback when SMTC is hung or empty.
                    if chosen.is_none() {
                        chosen = crate::media::audio_fallback::query_active_audio_media_snapshot();
                    }

                    let snap = chosen.unwrap_or_default();
                    let sig = format!(
                        "{}|{}|{}|{}|{}",
                        snap.has_session,
                        snap.is_playing,
                        snap.app_id,
                        snap.title,
                        (snap.position_sec as u64)
                    );
                    if sig != last_sig || snap.smtc_session != last_session {
                        let session = snap.smtc_session.clone();
                        let track_changed =
                            !last_sig.contains(&snap.title) || !last_sig.contains(&snap.app_id);
                        if track_changed && snap.has_session {
                            tracing::info!(
                                app = %snap.app_name,
                                app_id = %snap.app_id,
                                playing = snap.is_playing,
                                title = %snap.title,
                                "External media session updated"
                            );
                        }
                        if tx
                            .try_send(MediaAsyncEvent::Snapshot(
                                sampled_at,
                                ServiceOutcome::Success(snap),
                            ))
                            .is_ok()
                        {
                            last_sig = sig;
                            last_session = session;
                        }
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(hwnd_raw as *mut _)),
                                WM_APP_MEDIA_UPDATE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(1200));
                }
            });
    }
    st.widget_weather_unit = match st.runtime.config().weather_unit {
        crate::config::schema::WeatherUnit::C => WeatherUnit::Celsius,
        crate::config::schema::WeatherUnit::F => WeatherUnit::Fahrenheit,
    };
    if st.has_weather_widget() {
        st.spawn_weather_cache_load();
        st.sync_weather_anim_timer();
    }
    if let Some(b) = st.runtime.battery.ok_ref()
        && b.has_battery
    {
        st.bar_anim.seed_battery(b.percent);
    }
    st.render_bar()?;
    if !opts.safe_mode && !opts.disable_tray {
        let config = st.runtime.config();
        if config.taskbar_pill_mode
            || config.taskbar_hide_tray
            || config.taskbar_hide_clock
            || config.taskbar_hide_task_view
            || config.taskbar_hide_widgets
            || config.taskbar_auto_hide
            || config.taskbar_search_mode != 3
            || config.taskbar_alignment != 1
            || config.taskbar_size != 1
            || config.taskbar_combine != 0
        {
            st.apply_live_taskbar_settings();
        } else {
            let _ = crate::taskbar::live::apply_taskbar_pill(false, false, 0, 0);
            crate::taskbar::live::apply_tray_visibility(false, false);
        }
    }

    if let Some(ref popup_id) = opts.open_popup {
        let anchor = st
            .hits
            .iter()
            .find(|h| h.wid == popup_id.as_str())
            .map(|h| h.rect)
            .unwrap_or_else(|| Rect::new(st.screen_w - 120.0, 0.0, 110.0, st.window_height));
        let _ = st.toggle_popup_for(popup_id, anchor);
    }
    if let Some(ref page_raw) = opts.open_settings {
        st.open_settings_window(SettingsPage::parse(page_raw));
    }

    static AUTO_UPDATE_STARTED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    if !opts.safe_mode
        && opts.smoke_close_ms.is_none()
        && !AUTO_UPDATE_STARTED.swap(true, std::sync::atomic::Ordering::AcqRel)
    {
        let state_path = st.runtime.data_dir.join("update_state.json");
        let cfg_path = st.runtime.data_dir.join("config.json");
        let u_tx = st.bar_update_tx.clone();
        let u_hwnd = hwnd.0 as isize;
        let _ = thread::Builder::new()
            .name("winbar-v3-auto-update".to_owned())
            .spawn(move || {
                // Short startup settle before the first check.
                thread::sleep(std::time::Duration::from_secs(3));
                let interval =
                    std::time::Duration::from_secs_f64(crate::updater::AUTO_CHECK_INTERVAL_SEC);
                let slice = std::time::Duration::from_secs(10);
                let mut last_attempt: Option<std::time::Instant> = None;
                loop {
                    if !unsafe {
                        windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(HWND(
                            u_hwnd as *mut _,
                        )))
                    }
                    .as_bool()
                    {
                        break;
                    }
                    // Honor live Settings toggle immediately without restarting.
                    let enabled = std::fs::read_to_string(&cfg_path)
                        .ok()
                        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
                        .and_then(|v| v.get("auto_check_updates").and_then(|b| b.as_bool()))
                        .unwrap_or(true);
                    let due = last_attempt.is_none_or(|t| t.elapsed() >= interval);
                    if !enabled || !due {
                        thread::sleep(slice);
                        continue;
                    }
                    last_attempt = Some(std::time::Instant::now());

                    let mut u_state = crate::updater::UpdateCheckState::load(&state_path);
                    let out =
                        crate::updater::http::check_latest_release_https(env!("CARGO_PKG_VERSION"));
                    match &out {
                        crate::updater::http::UpdateCheckOutcome::Available {
                            latest_tag, ..
                        } => {
                            if u_state.should_show_tag(latest_tag) {
                                tracing::info!(
                                    latest = %latest_tag,
                                    current = env!("CARGO_PKG_VERSION"),
                                    "Infinity Bar update available"
                                );
                            }
                            u_state.last_check = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs_f64())
                                .unwrap_or(0.0);
                            let _ = u_state.save(&state_path);
                        }
                        crate::updater::http::UpdateCheckOutcome::UpToDate {
                            latest_tag, ..
                        } => {
                            tracing::debug!(latest = %latest_tag, "Infinity Bar is up to date");
                            u_state.last_check = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs_f64())
                                .unwrap_or(0.0);
                            let _ = u_state.save(&state_path);
                        }
                        crate::updater::http::UpdateCheckOutcome::Error(err) => {
                            tracing::debug!(error = %err, "Background auto-update check skipped");
                        }
                    }
                    if u_tx.send(BarUpdateEvent::CheckResult(out)).is_err() {
                        break;
                    }
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(u_hwnd as *mut _)),
                            WM_APP_BAR_UPDATE_EVENT,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }

                    // Sleep 1 hour in short slices so shutdown exits promptly.
                    let mut waited = std::time::Duration::ZERO;
                    while waited < interval {
                        if !unsafe {
                            windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(HWND(
                                u_hwnd as *mut _,
                            )))
                        }
                        .as_bool()
                        {
                            return;
                        }
                        let step = slice.min(interval - waited);
                        thread::sleep(step);
                        waited += step;
                    }
                }
            });
    }

    tracing::info!(
        monitor = %target.name,
        dpi,
        style = ?eff_style,
        bar_h_dip,
        win_h_dip,
        appbar = reserve_appbar,
        tray = !opts.disable_tray,
        backdrop_supported = st.host.backdrop_supported,
        startup_ms = format!("{:.2}", startup_t0.elapsed().as_secs_f64() * 1000.0),
        "WinBar 3.0 unified bar initialized"
    );

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        // Signal explicit UI health to `--update-handover` and only then clean up `.bak`.
        crate::updater::apply::acknowledge_update_health();
        crate::updater::apply::cleanup_handover_backup();
        // Kick off yt-dlp background initialization only after the bar window is visible.
        crate::media::ytdlp::start_ytdlp_init();
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            target.bounds.left,
            bar_y_px,
            screen_w_px,
            win_h_px,
            SWP_NOACTIVATE,
        );
        let _ = SetTimer(Some(hwnd), TIMER_CLOCK, 500, None);
        let _ = windows::Win32::System::DataExchange::AddClipboardFormatListener(hwnd);
        if let Some(ms) = opts.smoke_close_ms {
            let _ = SetTimer(Some(hwnd), TIMER_SMOKE_CLOSE, ms.max(10), None);
        }
    }

    let mut msg = MSG::default();
    loop {
        let status = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if status.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    tracing::info!(
        exit_code = msg.wParam.0 as i32,
        "WinBar 3.0 unified bar exited cleanly"
    );
    Ok(msg.wParam.0 as i32)
}
