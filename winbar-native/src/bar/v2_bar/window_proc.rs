use super::*;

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
        false,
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
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey,
        };
        let (mod_key, hk_label) = match runtime.config().spotlight_hotkey {
            crate::config::schema::SpotlightHotkey::AltSpace => (MOD_ALT, "Alt+Space"),
            crate::config::schema::SpotlightHotkey::CtrlSpace => (MOD_CONTROL, "Ctrl+Space"),
        };
        spot_state.hotkey_label = hk_label.to_owned();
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
            spot_hotkey_registered = true;
        } else {
            spot_state.hotkey_conflict = Some(format!("{hk_label} already in use"));
            tracing::info!(
                hotkey = hk_label,
                "Spotlight hotkey already registered; continuing cleanly"
            );
        }
    }
    let mut initial_cc = ControlCenterState::default();
    if let Some(ref p) = opts.cc_page {
        initial_cc.page = match p.trim().to_ascii_lowercase().as_str() {
            "wifi" => ControlCenterPage::Wifi,
            "bluetooth" | "bt" => ControlCenterPage::Bluetooth,
            "mixer" | "sound" => ControlCenterPage::Mixer,
            _ => ControlCenterPage::Main,
        };
    }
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
        popups: PopupManager::default(),
        popup_hwnd: None,
        popup_host: None,
        popup_w_dip: CC_POPUP_W_DIP,
        popup_h_dip: CC_POPUP_H_DIP,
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
        media_cursor: crate::ui::CursorKind::Arrow,
        media_dragging: None,
        media_bar_sub_hits: Vec::new(),
        media_bar_sub_hover: None,
        media_spin_active: false,
        media_spin_last: None,
        media_tx,
        media_rx,
        media_edit_hwnd: None,
        media_search_req: crate::services::RequestTracker::default(),
        media_suggest_req: crate::services::RequestTracker::default(),
        media_stream_req: crate::services::RequestTracker::default(),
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
        widget_drives_tick: 0,
        widget_notes_cache: NotesState::default(),
        widget_shelf: crate::widgets::shelf::ShelfState::default(),
        notes_hovered: None,
        notes_copied_toast: false,
        tools_hovered: None,
        notif_state: crate::widgets::notifications::NotificationsState::default(),
        notif_anim: crate::widgets::notifications_anim::NotificationsAnimState::default(),
        notif_anim_active: false,
        pending_shelf_drag: None,
        notes_edit_hwnd: None,
        widget_weather_cache: None,
        popup_opened_at: None,
        edit_bg_brush: None,
        edit_font: None,
        settings_hwnd: None,
        last_clock,
    });
    st.init_media_from_config();
    st.spawn_spot_app_index();
    st.spawn_notif_listener();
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
                    if sig != last_sig {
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
                        last_sig = sig;
                        let _ =
                            tx.try_send(MediaAsyncEvent::Snapshot(ServiceOutcome::Success(snap)));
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
        let _ = SetTimer(Some(hwnd), TIMER_YTDLP_PREWARM, 2500, None);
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

pub(super) unsafe extern "system" fn edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id_subclass: usize,
    ref_data: usize,
) -> LRESULT {
    match msg {
        WM_KEYDOWN if matches!(wparam.0, VK_ESCAPE | VK_RETURN | VK_UP | VK_DOWN | VK_TAB) => {
            if ref_data != 0 {
                let bar_hwnd = HWND(ref_data as *mut _);
                unsafe {
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_KEY, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
        }
        WM_NCDESTROY => unsafe {
            let _ = RemoveWindowSubclass(hwnd, Some(edit_subclass_proc), id_subclass);
        },
        windows::Win32::UI::WindowsAndMessaging::WM_PAINT => {
            let res = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
            let len = unsafe { GetWindowTextLengthW(hwnd) };
            if len == 0 {
                let cid = unsafe {
                    GetWindowLongPtrW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWLP_ID)
                };
                let placeholder = match cid {
                    1 => Some("Spotlight Search"),
                    2 => Some("Search YouTube or Music folder…"),
                    3 => Some("Enter Wi-Fi password"),
                    _ => None,
                };
                if let Some(txt) = placeholder {
                    unsafe {
                        let hdc = windows::Win32::Graphics::Gdi::GetDC(Some(hwnd));
                        if !hdc.0.is_null() {
                            let hfont = SendMessageW(
                                hwnd,
                                windows::Win32::UI::WindowsAndMessaging::WM_GETFONT,
                                None,
                                None,
                            );
                            let old_font = if hfont.0 != 0 {
                                windows::Win32::Graphics::Gdi::SelectObject(
                                    hdc,
                                    HGDIOBJ(hfont.0 as *mut _),
                                )
                            } else {
                                HGDIOBJ::default()
                            };
                            let mut rc = windows::Win32::Foundation::RECT::default();
                            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(
                                hwnd, &mut rc,
                            );
                            let parent_hwnd =
                                windows::Win32::UI::WindowsAndMessaging::GetParent(hwnd)
                                    .unwrap_or_default();
                            let prop_d = HSTRING::from(PROP_POPUP_DARK);
                            let packed = windows::Win32::UI::WindowsAndMessaging::GetPropW(
                                parent_hwnd,
                                PCWSTR(prop_d.as_ptr()),
                            )
                            .0 as usize;
                            let is_dark = (packed & 1) != 0;
                            SetTextColor(
                                hdc,
                                windows::Win32::Foundation::COLORREF(if is_dark {
                                    0x00A8_9E98
                                } else {
                                    0x0078_7068
                                }),
                            );
                            windows::Win32::Graphics::Gdi::SetBkMode(
                                hdc,
                                windows::Win32::Graphics::Gdi::TRANSPARENT,
                            );
                            let mut wide: Vec<u16> = txt.encode_utf16().collect();
                            let _ = windows::Win32::Graphics::Gdi::DrawTextW(
                                hdc,
                                &mut wide,
                                &mut rc,
                                windows::Win32::Graphics::Gdi::DT_VCENTER
                                    | windows::Win32::Graphics::Gdi::DT_SINGLELINE
                                    | windows::Win32::Graphics::Gdi::DT_NOPREFIX,
                            );
                            if hfont.0 != 0 {
                                let _ = windows::Win32::Graphics::Gdi::SelectObject(hdc, old_font);
                            }
                            let _ = windows::Win32::Graphics::Gdi::ReleaseDC(Some(hwnd), hdc);
                        }
                    }
                }
            }
            return res;
        }
        _ => {}
    }
    // Preserve all native editing, selection, clipboard, and IME (`WM_IME_*`) handling untouched.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

pub(super) unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let bar_raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if bar_raw != 0 {
        let bar_hwnd = HWND(bar_raw as *mut _);
        match msg {
            WM_ERASEBKGND => {
                return LRESULT(1);
            }
            WM_CTLCOLOREDIT => {
                let hdc = HDC(wparam.0 as *mut _);
                let prop_d = HSTRING::from(PROP_POPUP_DARK);
                let prop_b = HSTRING::from(PROP_POPUP_BRUSH);
                let packed = unsafe {
                    windows::Win32::UI::WindowsAndMessaging::GetPropW(hwnd, PCWSTR(prop_d.as_ptr()))
                }
                .0 as usize;
                let is_dark = (packed & 1) != 0;
                let fg_raw = (packed >> 1) as u32;
                let brush = unsafe {
                    windows::Win32::UI::WindowsAndMessaging::GetPropW(hwnd, PCWSTR(prop_b.as_ptr()))
                };
                unsafe {
                    if fg_raw != 0 {
                        SetTextColor(hdc, windows::Win32::Foundation::COLORREF(fg_raw));
                    } else if is_dark {
                        SetTextColor(hdc, windows::Win32::Foundation::COLORREF(0x00F7_F5F5));
                    } else {
                        SetTextColor(hdc, windows::Win32::Foundation::COLORREF(0x001F_1A18));
                    }
                    windows::Win32::Graphics::Gdi::SetBkMode(
                        hdc,
                        windows::Win32::Graphics::Gdi::TRANSPARENT,
                    );
                    if !brush.0.is_null() {
                        return LRESULT(brush.0 as isize);
                    }
                }
                return LRESULT(0);
            }
            WM_SETCURSOR if (lparam.0 & 0xFFFF) == 1 => {
                let kind = unsafe {
                    SendMessageW(bar_hwnd, WM_APP_POPUP_SETCURSOR, None, None).0
                };
                let idc = match kind {
                    2 => IDC_IBEAM,
                    1 => IDC_HAND,
                    _ => IDC_ARROW,
                };
                if let Ok(cur) = unsafe { LoadCursorW(None, idc) } {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::SetCursor(Some(cur));
                    }
                    return LRESULT(1);
                }
            }
            WM_MOUSEMOVE => {
                unsafe {
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_MOVE, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                unsafe {
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(hwnd));
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_DOWN, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                unsafe {
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_UP, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                unsafe {
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_KEY, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
            0x0102 /* WM_CHAR */ => {
                unsafe {
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_CHAR, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
            0x020A /* WM_MOUSEWHEEL */ => {
                unsafe {
                    let _ = SendMessageW(bar_hwnd, WM_APP_POPUP_WHEEL, Some(wparam), Some(lparam));
                }
                return LRESULT(0);
            }
            WM_COMMAND if ((wparam.0 >> 16) & 0xFFFF) as u32 == EN_CHANGE => {
                unsafe {
                    let _ = PostMessageW(Some(bar_hwnd), WM_APP_SPOTLIGHT_QUERY, WPARAM(0), lparam);
                }
                return LRESULT(0);
            }
            0x0233 /* WM_DROPFILES */ => {
                unsafe {
                    #[link(name = "shell32")]
                    unsafe extern "system" {
                        fn DragQueryFileW(
                            h_drop: *mut core::ffi::c_void,
                            i_file: u32,
                            lpsz_file: *mut u16,
                            cch: u32,
                        ) -> u32;
                        fn DragFinish(h_drop: *mut core::ffi::c_void);
                    }
                    let hdrop = wparam.0 as *mut core::ffi::c_void;
                    let count = DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0).min(32);
                    let mut paths = Vec::with_capacity(count as usize);
                    for i in 0..count {
                        let len = DragQueryFileW(hdrop, i, std::ptr::null_mut(), 0);
                        if len > 0 {
                            let mut buf = vec![0u16; (len as usize) + 1];
                            let got = DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32);
                            if got > 0 {
                                paths.push(String::from_utf16_lossy(&buf[..got as usize]));
                            }
                        }
                    }
                    DragFinish(hdrop);
                    if !paths.is_empty() {
                        let boxed = Box::into_raw(Box::new(paths));
                        let _ = PostMessageW(
                            Some(bar_hwnd),
                            WM_APP_POPUP_DROPFILES,
                            WPARAM(boxed as usize),
                            LPARAM(0),
                        );
                    }
                }
                return LRESULT(0);
            }
            WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
                unsafe {
                    let _ =
                        PostMessageW(Some(bar_hwnd), WM_APP_POPUP_DEACTIVATE, WPARAM(0), lparam);
                }
                return LRESULT(0);
            }
            _ => {}
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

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
            WM_APP_NOTIF_UPDATE => {
                let _ = st.drain_widget_events();
                if st.popups.active_widget() == Some("notifications") {
                    let _ = st.render_widget_for("notifications");
                }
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
                    st.runtime.media.search_query = q;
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
                    Some("notifications") => {
                        let mut next_card: Option<u32> = None;
                        let mut next_x: Option<u32> = None;
                        let mut next_hdr: Option<&'static str> = None;
                        for h in st.widget_hits.iter().rev() {
                            if h.rect.contains(x, y) {
                                match h.action {
                                    WidgetAction::NotifDismiss(id) => {
                                        next_x = Some(id);
                                        next_card = Some(id);
                                        break;
                                    }
                                    WidgetAction::NotifOpen(id) => {
                                        next_card = Some(id);
                                        break;
                                    }
                                    WidgetAction::NotifToggleDnd => {
                                        next_hdr = Some("dnd");
                                        break;
                                    }
                                    WidgetAction::NotifClearAll => {
                                        next_hdr = Some("clear");
                                        break;
                                    }
                                    _ => {}
                                }
                            }
                        }
                        if next_card != st.notif_state.hovered_id
                            || next_x != st.notif_state.hovered_dismiss_id
                            || next_hdr != st.notif_state.hovered_header
                        {
                            st.notif_state.hovered_id = next_card;
                            st.notif_state.hovered_dismiss_id = next_x;
                            st.notif_state.hovered_header = next_hdr;
                            let _ = st.render_widget_for("notifications");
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
                                if let Some(entry) = st.widget_clipboard.entry_by_id(id).cloned() {
                                    let share_path = match entry.kind {
                                        crate::widgets::clipboard::ClipboardKind::Files => {
                                            entry.file_paths.first().map(std::path::PathBuf::from)
                                        }
                                        crate::widgets::clipboard::ClipboardKind::Image => {
                                            entry.image_bytes.as_ref().and_then(|bytes| {
                                                let p = std::env::temp_dir()
                                                    .join(format!("WinBar-share-{}.png", entry.id));
                                                std::fs::write(&p, bytes).ok().map(|_| p)
                                            })
                                        }
                                        _ => {
                                            let p = std::env::temp_dir()
                                                .join(format!("WinBar-share-{}.txt", entry.id));
                                            std::fs::write(&p, entry.content.as_bytes())
                                                .ok()
                                                .map(|_| p)
                                        }
                                    };
                                    if let Some(p) = share_path {
                                        st.cc_suspend_dismiss = true;
                                        if let Err(err) =
                                            crate::widgets::screenshot::start_file_drag_drop(
                                                st.bar_hwnd.0 as isize,
                                                &p,
                                            )
                                        {
                                            tracing::warn!(error = %err, "Clipboard drag-to-share failed");
                                        }
                                        st.cc_suspend_dismiss = false;
                                    }
                                }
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
                            .find(|h| h.rect.contains(x, y))
                            .copied()
                        {
                            if let WidgetAction::CaptureOpenRecent(idx) = hit.action {
                                // Wait for drag (>=6 DIP) vs click on mouse-up so gallery
                                // screenshots can be dragged directly into WhatsApp/Discord!
                                st.pending_ss_drag = Some((idx, x, y));
                            } else if let WidgetAction::ClipboardCopyId(id) = hit.action {
                                // Wait for drag (>=6 DIP) vs click on mouse-up so Clipboard
                                // cards can be dragged straight into WhatsApp/Discord/Explorer!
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
                st.media_dragging = None;
                st.cc_state.pressed_action = None;
                if let Some((idx, _, _)) = st.pending_ss_drag.take() {
                    st.dispatch_widget_action(WidgetAction::CaptureOpenRecent(idx));
                }
                if let Some((id, _, _)) = st.pending_clip_drag.take() {
                    st.dispatch_widget_action(WidgetAction::ClipboardCopyId(id));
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
                            st.close_popup();
                            let _ = st.render_bar();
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
                        st.media_search_req.cancel_all();
                        st.media_suggest_req.cancel_all();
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
                    } else if st.popups.active_widget() == Some("clipboard")
                        && !st.clipboard_ui.search_query.is_empty()
                    {
                        st.clipboard_ui.search_query.clear();
                        st.clipboard_ui.anim.scroll_x_target = 0.0;
                        st.sync_clip_anim_timer();
                        let _ = st.render_widget_for("clipboard");
                    } else {
                        st.close_popup();
                        let _ = st.render_bar();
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
                            let next = (st.runtime.media.snapshot.position_sec - 5.0).max(0.0);
                            if st.runtime.media.local_active {
                                let _ = st.local_player.seek(next);
                                st.runtime.media.snapshot.position_sec = next;
                            }
                            let _ = st.render_media_popup();
                        }
                        0x27 /* Right: +5s */ => {
                            let dur = st.runtime.media.snapshot.duration_sec;
                            if dur > 0.0 {
                                let next = (st.runtime.media.snapshot.position_sec + 5.0).min(dur);
                                if st.runtime.media.local_active {
                                    let _ = st.local_player.seek(next);
                                    st.runtime.media.snapshot.position_sec = next;
                                }
                                let _ = st.render_media_popup();
                            }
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
                if matches!(active, Some("media" | "search" | "clipboard" | "weather")) {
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
                    if active == Some("weather") && st.weather_ui.search_open {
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
                    } else if active == Some("media") {
                        st.runtime.media.search_focused = true;
                        if apply_text(&mut st.runtime.media.search_query) {
                            st.runtime.media.online_results.clear();
                            st.runtime.media.online_status = None;
                            st.runtime.media.suggest_selected = None;
                            if st.runtime.media.search_query.trim().is_empty() {
                                st.media_search_req.cancel_all();
                                st.media_suggest_req.cancel_all();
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
                        st.close_popup();
                        let _ = st.render_bar();
                    }
                }
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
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
                    Some("search") => crate::ui::CursorKind::Hand,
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
                let scale = st.dpi.max(96) as f32 / 96.0;
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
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
                    st.hovered = next;
                    st.media_bar_sub_hover = next_sub;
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
                    st.sync_clock_anim_timer();
                    st.sync_stats_anim_timer();
                    st.sync_cc_anim_timer();
                    st.sync_bar_anim_timer();
                    let _ = st.render_bar();
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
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
                    if hit.wid == "tools"
                        && st.widget_timer.status != crate::widgets::timer::TimerStatus::Idle
                        && x < hit.rect.x + hit.rect.w - 28.0
                    {
                        let _ = st.toggle_popup_for("timer", hit.rect);
                    } else {
                        let _ = st.toggle_popup_for(hit.wid, hit.rect);
                    }
                } else {
                    st.close_popup();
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
                    st.close_popup();
                    let _ = st.render_bar();
                } else {
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                }
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_SPOT_ANIM => {
                let mode = st.effective_motion_mode();
                let (dirty, close_done) = st
                    .spot_state
                    .anim
                    .step(mode, st.spot_state.is_loading);
                if close_done {
                    st.close_popup();
                    let _ = st.render_bar();
                    return LRESULT(0);
                }
                if dirty && st.popups.active_widget() == Some("search") {
                    let _ = st.render_spotlight_popup();
                }
                st.sync_spot_anim_timer();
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
            WM_TIMER if wparam.0 == TIMER_YTDLP_PREWARM => {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(
                        Some(hwnd),
                        TIMER_YTDLP_PREWARM,
                    );
                }
                let cfg = st.runtime.config();
                let media_on = cfg.layout.left.iter().any(|w| w == "media")
                    || cfg.layout.right.iter().any(|w| w == "media");
                if media_on {
                    crate::media::ytdlp_worker::prewarm();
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
            WM_TIMER if wparam.0 == TIMER_MEDIA_SPIN => {
                let mode = st.effective_motion_mode();
                let popup_open = st.popups.active_widget() == Some("media");
                let is_playing = st.runtime.media.snapshot.is_playing;
                let has_amber = st.runtime.media.status_banner.is_some()
                    && !st.runtime.media.status_is_error;
                let seek_hovered = st.runtime.media.seek_hover_ratio.is_some()
                    || st.media_hovered == Some(MediaAction::Seek);
                let scroll_title = st.runtime.config().media_scroll_title;
                let marquee_bar_active = st.hovered != Some("media")
                    && st.runtime.media.snapshot.title.chars().count() > 16;
                let marquee_hero_active = st.runtime.media.snapshot.title.chars().count() > 26;
                let (bar_dirty, popup_dirty) = st.runtime.media.anim.step(
                    mode,
                    is_playing,
                    st.runtime.media.online_searching
                        || (st.runtime.media.local_active && st.runtime.media.snapshot.is_loading),
                    has_amber,
                    seek_hovered,
                    st.runtime.media.more_menu_open,
                    popup_open,
                    marquee_bar_active,
                    marquee_hero_active,
                    scroll_title,
                );
                st.runtime.media.disc_angle_deg = st.runtime.media.anim.disc_angle_deg;
                st.runtime.media.search_shimmer_phase = st.runtime.media.anim.shimmer_phase;
                if bar_dirty {
                    let _ = st.render_bar();
                }
                if popup_dirty && popup_open {
                    let _ = st.render_media_popup();
                }
                // Automatically stop the 60 fps timer the moment all animations settle!
                st.sync_media_spin_timer();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_BAR_ANIM => {
                let mode = resolve_motion_mode(
                    st.runtime.config().motion_mode,
                    system_animations_enabled(),
                );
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
                if st.bar_anim.step(
                    mode,
                    st.hovered,
                    bat_pct,
                    charging,
                    timer_running,
                    notes_editing,
                ) {
                    let _ = st.render_bar();
                }
                st.sync_bar_anim_timer();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_CC_ANIM => {
                let mode = resolve_motion_mode(
                    st.runtime.config().motion_mode,
                    system_animations_enabled(),
                );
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
                let (bar_dirty, pop_dirty) = st.cc_state.anim.step(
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
                if bar_dirty {
                    let _ = st.render_bar();
                }
                if pop_dirty && popup_open {
                    let _ = st.render_cc_fast();
                }
                st.sync_cc_anim_timer();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_STATS_ANIM => {
                let mode = resolve_motion_mode(
                    st.runtime.config().motion_mode,
                    system_animations_enabled(),
                );
                let (tc, tr, tg, td) = st.stats_targets();
                let bar_hov = st.hovered == Some("sys_stats");
                let popup_open = st.popups.active_widget() == Some("sys_stats");
                let (bar_dirty, pop_dirty) =
                    st.sys_stats_ui.anim.step(mode, tc, tr, tg, td, bar_hov, popup_open);
                if bar_dirty {
                    let _ = st.render_bar();
                }
                if pop_dirty && popup_open {
                    let _ = st.render_widget_for("sys_stats");
                }
                st.sync_stats_anim_timer();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_CLOCK_ANIM => {
                let mode = resolve_motion_mode(
                    st.runtime.config().motion_mode,
                    system_animations_enabled(),
                );
                let bar_hov = st.hovered == Some("clock");
                let popup_open = st.popups.active_widget() == Some("clock");
                let lt = unsafe { GetLocalTime() };
                let hover_cell_target = if popup_open {
                    st.clock_ui.hovered_cell.and_then(|idx| {
                        st.widget_hits
                            .iter()
                            .filter(|wh| matches!(wh.action, WidgetAction::CalendarSelectDay(_)))
                            .nth(idx)
                            .map(|wh| (wh.rect.x + wh.rect.w * 0.5, wh.rect.y + wh.rect.h * 0.5))
                    })
                } else {
                    None
                };
                let (bar_dirty, popup_dirty) = st.clock_ui.anim.step(
                    mode,
                    bar_hov,
                    popup_open,
                    lt.wSecond,
                    lt.wMilliseconds,
                    hover_cell_target,
                );
                if bar_dirty {
                    let _ = st.render_bar();
                }
                if popup_dirty && popup_open {
                    let _ = st.render_widget_for("clock");
                }
                st.sync_clock_anim_timer();
                return LRESULT(0);
            }
            WM_APP_POPUP_WHEEL => {
                if st.popups.active_widget() == Some("clipboard") {
                    let delta = ((wparam.0 >> 16) as u16 as i16) as f32;
                    let step = -delta * 0.75;
                    let count = st
                        .widget_clipboard
                        .filtered(st.clipboard_ui.filter, &st.clipboard_ui.search_query)
                        .len();
                    let max_s =
                        crate::widgets::render::utility::clipboard_max_scroll(count, 660.0);
                    st.clipboard_ui.anim.scroll_x_target =
                        (st.clipboard_ui.anim.scroll_x_target + step).clamp(0.0, max_s);
                    st.sync_clip_anim_timer();
                    let _ = st.render_widget_for("clipboard");
                }
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_CLIP_ANIM => {
                let mode = st.effective_motion_mode();
                let hov = st.clipboard_ui.anim.hover_card_id;
                let focused = st.clipboard_ui.search_focused;
                if st.clipboard_ui.anim.step(mode, hov, focused)
                    && st.popups.active_widget() == Some("clipboard")
                {
                    let _ = st.render_widget_for("clipboard");
                }
                st.sync_clip_anim_timer();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_NOTIF_ANIM => {
                let mode = st.effective_motion_mode();
                let toast_active = st.notif_state.active_toast.is_some();
                let (dirty, expired) = st.notif_anim.step(mode, toast_active, false);
                if expired {
                    st.notif_state.dismiss_toast();
                }
                if dirty {
                    let _ = st.render_bar();
                }
                st.sync_notif_anim_timer();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_WEATHER_ANIM => {
                let mode = st.effective_motion_mode();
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
                let (bar_dirty, pop_dirty) = st.weather_ui.anim.step(
                    mode,
                    kind,
                    is_day,
                    st.weather_ui.is_refreshing,
                    st.weather_ui.search_open,
                    popup_open,
                );
                if bar_dirty && st.has_weather_widget() {
                    let _ = st.render_bar();
                }
                if pop_dirty && popup_open {
                    let _ = st.render_widget_for("weather");
                }
                st.sync_weather_anim_timer();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_TIMER_ANIM => {
                let mode = st.effective_motion_mode();
                let now_ms = crate::widgets::timer::monotonic_now_ms();
                let prev_status = st.widget_timer.status;
                let prog = st.widget_timer.progress_ratio(now_ms);
                let cur_status = st.widget_timer.status;
                if prev_status == crate::widgets::timer::TimerStatus::Running
                    && cur_status == crate::widgets::timer::TimerStatus::Expired
                {
                    st.timer_ui.anim.trigger_ripple(mode);
                    st.timer_ui.anim.set_bar_width_target(70.0);
                    let _ = st.render_bar();
                }
                let width_morphing =
                    (st.timer_ui.anim.bar_width_cur - st.timer_ui.anim.bar_width_tgt).abs() > 0.25;
                let tok = st.runtime.tokens();
                let col = crate::widgets::render::utility::timer_target_color(
                    cur_status,
                    st.widget_timer.phase,
                    &tok,
                );
                let running = cur_status == crate::widgets::timer::TimerStatus::Running;
                let expired = cur_status == crate::widgets::timer::TimerStatus::Expired;
                let dirty = st.timer_ui.anim.step(mode, prog, col, running, expired);
                if dirty {
                    if st.popups.active_widget() == Some("timer") {
                        let _ = st.render_widget_for("timer");
                    }
                    if running || expired || width_morphing {
                        let _ = st.render_bar();
                    }
                }
                st.sync_timer_anim_timer();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_CLOCK => {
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
                let next = st.runtime.clock_parts();
                if next != st.last_clock {
                    st.last_clock = next;
                    st.clock_ui.anim.trigger_rollover();
                    st.sync_clock_anim_timer();
                    bar_dirty = true;
                }
                if st.tick_media_timers() {
                    if st.popups.active_widget() == Some("media") {
                        let _ = st.render_media_popup();
                    }
                    bar_dirty = true;
                }
                if bar_dirty {
                    let _ = st.render_bar();
                }
                // Dirty-gate popup redraws: clock only when text changes, timer only while running;
                // sys_stats updates via WM_APP_RUNTIME_UPDATE / WM_APP_WIDGET_UPDATE.
                match st.popups.active_widget() {
                    Some("clock") if bar_dirty => {
                        let _ = st.render_widget_for("clock");
                    }
                    Some("timer")
                        if st.widget_timer.status
                            == crate::widgets::timer::TimerStatus::Running =>
                    {
                        let _ = st.render_widget_for("timer");
                    }
                    _ => {}
                }
                if st.widget_timer.status == crate::widgets::timer::TimerStatus::Running
                    || st.widget_timer.status == crate::widgets::timer::TimerStatus::Expired
                {
                    let _ = st.render_bar();
                }
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_SMOKE_CLOSE => {
                st.close_popup();
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED => {
                st.transparency_on = system_transparency_enabled();
                st.runtime.refresh_os_theme_now();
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
                st.bar_anim.trigger_screenshot_catch();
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
                    let _ = st.render_widget_for("screenshot");
                }
                return LRESULT(0);
            }
            0x031D /* WM_CLIPBOARDUPDATE */ => {
                if st.runtime.config().clipboard_capture && st.widget_clipboard.capture_enabled {
                    let src_app = st
                        .runtime
                        .active_app
                        .ok_ref()
                        .map(|a| a.app_name.clone())
                        .filter(|s| !s.is_empty());
                    let mut recorded = false;
                    if let Some((txt, fmts, dword)) =
                        crate::widgets::clipboard::read_os_clipboard_if_allowed(hwnd.0 as isize)
                    {
                        let refs: Vec<&str> = fmts.iter().map(String::as_str).collect();
                        recorded = st.widget_clipboard.record_text_with_meta(
                            &txt,
                            &refs,
                            dword.as_ref().map(|b| &b[..]),
                            src_app,
                        );
                    } else if let Some(paths) =
                        crate::widgets::clipboard::read_os_clipboard_files(hwnd.0 as isize)
                    {
                        let summary = crate::widgets::clipboard::files_summary(&paths);
                        if !summary.is_empty() {
                            recorded = st.widget_clipboard.record_media_entry(
                                crate::widgets::clipboard::ClipboardKind::Files,
                                summary,
                                None,
                                paths,
                                src_app,
                            );
                        }
                    } else if let Some(png) =
                        crate::widgets::clipboard::read_os_clipboard_image_png(hwnd.0 as isize)
                    {
                        recorded = st.widget_clipboard.record_media_entry(
                            crate::widgets::clipboard::ClipboardKind::Image,
                            "Image".to_owned(),
                            Some(png),
                            Vec::new(),
                            src_app,
                        );
                    }
                    if recorded {
                        st.bar_anim.trigger_clipboard_pop();
                        st.sync_bar_anim_timer();
                        st.save_clipboard_encrypted_async();
                        let _ = st.render_bar();
                        if st.popups.active_widget() == Some("clipboard") {
                            let _ = st.render_widget_for("clipboard");
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_DESTROY => {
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
                crate::media::ytdlp_worker::shutdown();
                crate::media::stream_proxy::shutdown();
                let _ = set_keep_awake(false);
                st.audio_worker.shutdown();
                st.bg_pool.shutdown();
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
                if st.media_volume_save_pending {
                    st.persist_media_prefs();
                }
                let _ = st
                    .widget_clipboard
                    .save_encrypted_history(&st.runtime.data_dir);
                st.close_popup();
                crate::media::ytdlp_worker::shutdown();
                crate::media::stream_proxy::shutdown();
                let _ = set_keep_awake(false);
                st.audio_worker.shutdown();
                st.bg_pool.shutdown();
                st.runtime.shutdown();
                crate::media::art::clear_art_cache();
                crate::theme::icons::clear_icon_caches();
                crate::render::cache::clear_brush_cache();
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
            st.open_settings_window(SettingsPage::Updates);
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
