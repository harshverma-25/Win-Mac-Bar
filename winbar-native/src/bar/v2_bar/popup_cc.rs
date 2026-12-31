use super::*;

impl UnifiedBarState {
    pub(super) fn render_cc_popup(&mut self) -> Result<()> {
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
        let hovered = self.cc_hovered;
        let state = &self.cc_state;
        let text = &mut self.text;
        let pop_radius_dip = Self::popup_corner_radius(self.runtime.config().corner_style);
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
            new_hits = draw_control_center(dc, &factory, text, lw, lh, state, hovered, &tok)?;
            Self::draw_popup_rim(dc, lw, lh, pop_radius_dip, &tok)?;
            Ok(())
        })?;
        self.cc_hits = new_hits;
        self.sync_pw_edit();
        Ok(())
    }

    pub(super) fn spawn_cc_wifi_scan(&mut self, trigger_scan: bool) {
        let token = self.cc_state.wifi_req.begin();
        self.cc_state.wifi_scanning = true;
        self.cc_state.status_message = Some("Scanning nearby networks…".to_owned());
        let tx = self.cc_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        if let Err(err) = thread::Builder::new()
            .name("winbar-v3-cc-wifi".to_owned())
            .spawn(move || {
                let _apt = ApartmentGuard::init_sta("cc-wifi").ok();
                if trigger_scan {
                    let _ = request_wifi_scan();
                }
                let nets = list_wifi_networks();
                let _ = tx.try_send(CcAsyncEvent::WifiList { token, nets });
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_CC_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            })
        {
            tracing::warn!(error = %err, "Failed to spawn Wi-Fi scan worker");
            self.cc_state.wifi_scanning = false;
            self.cc_state.status_message = Some("Could not start Wi-Fi scan.".to_owned());
        }
    }

    pub(super) fn spawn_cc_bt_scan(&mut self, include_discovery: bool) {
        let token = self.cc_state.bt_req.begin();
        if include_discovery {
            self.cc_state.bt_scanning = true;
            self.cc_state.status_message =
                Some("Searching for nearby pairable devices…".to_owned());
        }
        let tx = self.cc_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        if let Err(err) = thread::Builder::new()
            .name("winbar-v3-cc-bt".to_owned())
            .spawn(move || {
                let _apt = ApartmentGuard::init_sta("cc-bt").ok();
                let radio = query_bluetooth_radio_state();
                let paired = list_paired_bluetooth_devices();
                let _ = tx.try_send(CcAsyncEvent::BtStatus {
                    token,
                    radio,
                    paired,
                });
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_CC_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
                if include_discovery {
                    let nearby = discover_bluetooth_devices();
                    let _ = tx.try_send(CcAsyncEvent::BtNearby { token, nearby });
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(hwnd_raw as *mut _)),
                            WM_APP_CC_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            })
        {
            tracing::warn!(error = %err, "Failed to spawn Bluetooth scan worker");
            self.cc_state.bt_scanning = false;
            self.cc_state.status_message = Some("Could not start Bluetooth scan.".to_owned());
        }
    }

    pub(super) fn spawn_cc_mixer_refresh(&mut self) {
        let token = self.cc_state.mixer_req.begin();
        let tx = self.cc_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        if let Err(err) = thread::Builder::new()
            .name("winbar-v3-cc-mixer".to_owned())
            .spawn(move || {
                let _apt = ApartmentGuard::init_sta("cc-mixer").ok();
                let sessions = list_audio_sessions();
                let outputs = crate::services::audio::list_audio_outputs();
                let _ = tx.try_send(CcAsyncEvent::AudioSessions {
                    token,
                    sessions,
                    outputs,
                });
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_CC_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            })
        {
            tracing::warn!(error = %err, "Failed to spawn audio mixer refresh");
            self.cc_state.status_message = Some("Could not refresh Volume Mixer.".to_owned());
        }
    }

    pub(super) fn drain_cc_events(&mut self) -> bool {
        let mut dirty = false;
        while let Ok(ev) = self.cc_rx.try_recv() {
            match ev {
                CcAsyncEvent::WifiList { token, nets } => {
                    if !self.cc_state.wifi_req.is_fresh(token) {
                        continue;
                    }
                    self.cc_state.wifi_scanning = false;
                    match nets {
                        ServiceOutcome::Success(list) => {
                            let empty = list.is_empty();
                            self.cc_state.wifi_networks = list;
                            self.cc_state.status_message = if empty {
                                Some("No networks found.".to_owned())
                            } else {
                                None
                            };
                        }
                        other => {
                            self.cc_state.status_message = Some(other.user_message());
                        }
                    }
                    dirty = true;
                }
                CcAsyncEvent::WifiConnect {
                    token,
                    result,
                    wifi_snap,
                } => {
                    if !self.cc_state.wifi_req.is_fresh(token) {
                        continue;
                    }
                    self.cc_state.wifi_busy = false;
                    self.cc_state.connecting_wifi_ssid = None;
                    if result.status == WifiConnectStatus::NeedsPassword {
                        self.cc_state.wifi_failed_ssid = None;
                        self.cc_state.wifi_password_target = Some(result.ssid);
                        self.cc_state.wifi_password_text.clear();
                        self.cc_state.status_message = None;
                    } else {
                        self.cc_state.wifi_password_target = None;
                        self.cc_state.wifi_password_text.clear();
                        self.cc_state.status_message = Some(result.message.clone());
                        if result.status == WifiConnectStatus::Connected {
                            self.cc_state.wifi_failed_ssid = None;
                            self.runtime.wifi = wifi_snap;
                            self.cc_state.wifi = self.runtime.wifi.clone();
                            for n in &mut self.cc_state.wifi_networks {
                                n.connected = n.ssid == result.ssid;
                            }
                            let _ = self.render_bar();
                        } else {
                            // Honest failure recovery: re-sync real Windows Wi-Fi state immediately.
                            self.cc_state.wifi_failed_ssid = Some(result.ssid);
                            self.spawn_cc_wifi_scan(false);
                        }
                    }
                    self.sync_cc_anim_timer();
                    dirty = true;
                }
                CcAsyncEvent::WifiToggle {
                    token,
                    result,
                    wifi_snap,
                } => {
                    if !self.cc_state.wifi_req.is_fresh(token) {
                        continue;
                    }
                    self.cc_state.wifi_busy = false;
                    self.cc_state.wifi_radio = ServiceOutcome::Success(result.state);
                    self.runtime.wifi_radio = ServiceOutcome::Success(result.state);
                    self.runtime.wifi = wifi_snap;
                    self.cc_state.wifi = self.runtime.wifi.clone();
                    if !result.ok && !result.message.is_empty() {
                        self.cc_state.status_message = Some(result.message);
                    }
                    let _ = self.render_bar();
                    dirty = true;
                }
                CcAsyncEvent::BtStatus {
                    token,
                    radio,
                    paired,
                } => {
                    if !self.cc_state.bt_req.is_fresh(token) {
                        continue;
                    }
                    self.cc_state.bt_radio = radio.clone();
                    self.runtime.bt_radio = radio;
                    match paired {
                        ServiceOutcome::Success(list) => {
                            let new_conn = list.iter().filter(|d| d.connected).count() as u32;
                            if new_conn > self.last_bt_connected_count {
                                self.cc_state.anim.trigger_bt_connected_burst();
                            }
                            self.last_bt_connected_count = new_conn;
                            self.runtime.bt_connected_count = new_conn;
                            self.cc_state.bt_connected_count = new_conn;
                            self.cc_state.bt_paired = list;
                        }
                        other => {
                            self.cc_state.bt_paired.clear();
                            self.cc_state.status_message = Some(other.user_message());
                        }
                    }
                    self.sync_cc_anim_timer();
                    let _ = self.render_bar();
                    dirty = true;
                }
                CcAsyncEvent::BtNearby { token, nearby } => {
                    if !self.cc_state.bt_req.is_fresh(token) {
                        continue;
                    }
                    self.cc_state.bt_scanning = false;
                    match nearby {
                        ServiceOutcome::Success(list) => {
                            let empty = list.is_empty();
                            self.cc_state.bt_nearby = list;
                            if empty && self.cc_state.bt_paired.is_empty() {
                                self.cc_state.status_message =
                                    Some("No new pairable devices found nearby.".to_owned());
                            } else {
                                self.cc_state.status_message = None;
                            }
                        }
                        other => {
                            self.cc_state.status_message = Some(other.user_message());
                        }
                    }
                    dirty = true;
                }
                CcAsyncEvent::BtToggle {
                    token,
                    result,
                    paired,
                } => {
                    if !self.cc_state.bt_req.is_fresh(token) {
                        continue;
                    }
                    self.cc_state.bt_busy = false;
                    self.cc_state.bt_radio = ServiceOutcome::Success(result.state);
                    self.runtime.bt_radio = ServiceOutcome::Success(result.state);
                    if let ServiceOutcome::Success(list) = paired {
                        self.cc_state.bt_paired = list;
                    }
                    if !result.ok && !result.message.is_empty() {
                        self.cc_state.status_message = Some(result.message);
                    }
                    let _ = self.render_bar();
                    dirty = true;
                }
                CcAsyncEvent::BtPair {
                    token,
                    name,
                    result,
                    paired,
                } => {
                    if !self.cc_state.bt_req.is_fresh(token) {
                        continue;
                    }
                    self.cc_suspend_dismiss = false;
                    self.cc_state.bt_busy = false;
                    self.cc_state.connecting_bt_id = None;
                    if result.ok {
                        match paired {
                            ServiceOutcome::Success(list) => {
                                let new_conn = list.iter().filter(|d| d.connected).count() as u32;
                                if new_conn > self.last_bt_connected_count {
                                    self.cc_state.anim.trigger_bt_connected_burst();
                                }
                                self.last_bt_connected_count = new_conn;
                                self.runtime.bt_connected_count = new_conn;
                                self.cc_state.bt_connected_count = new_conn;
                                self.cc_state.bt_paired = list;
                                self.cc_state.status_message = Some(format!("Paired with {name}."));
                            }
                            other => {
                                self.cc_state.status_message = Some(format!(
                                    "Paired with {name}, but refresh failed: {}",
                                    other.user_message()
                                ));
                            }
                        }
                    } else {
                        self.cc_state.status_message = Some(result.message);
                    }
                    self.sync_cc_anim_timer();
                    dirty = true;
                }
                CcAsyncEvent::BtConnect {
                    token,
                    id,
                    result,
                    paired,
                } => {
                    if !self.cc_state.bt_req.is_fresh(token) {
                        continue;
                    }
                    self.cc_state.bt_busy = false;
                    self.cc_state.connecting_bt_id = None;
                    if let ServiceOutcome::Success(list) = paired {
                        let new_conn = list.iter().filter(|d| d.connected).count() as u32;
                        if new_conn > self.last_bt_connected_count {
                            self.cc_state.anim.trigger_bt_connected_burst();
                        }
                        self.last_bt_connected_count = new_conn;
                        self.runtime.bt_connected_count = new_conn;
                        self.cc_state.bt_connected_count = new_conn;
                        self.cc_state.bt_paired = list;
                    }
                    if result.ok {
                        self.cc_state.bt_failed_id = None;
                        if result.connected {
                            self.cc_state.anim.trigger_bt_connected_burst();
                        }
                    } else {
                        self.cc_state.bt_failed_id = Some(id);
                    }
                    self.cc_state.status_message = Some(result.message);
                    self.sync_cc_anim_timer();
                    let _ = self.render_bar();
                    dirty = true;
                }
                CcAsyncEvent::AudioSessions {
                    token,
                    sessions,
                    outputs,
                } => {
                    if !self.cc_state.mixer_req.is_fresh(token) {
                        continue;
                    }
                    if let ServiceOutcome::Success(list) = outputs {
                        self.cc_state.audio_outputs = list;
                    }
                    match sessions {
                        ServiceOutcome::Success(list) => {
                            self.cc_state.audio_sessions = list;
                            if self.cc_state.page == ControlCenterPage::Mixer {
                                self.cc_state.status_message = None;
                            }
                        }
                        other => {
                            self.cc_state.audio_sessions.clear();
                            self.cc_state.status_message = Some(other.user_message());
                        }
                    }
                    dirty = true;
                }
                CcAsyncEvent::MasterAudio { snap } => {
                    if snap.is_ok() {
                        self.runtime.audio = snap.clone();
                        self.cc_state.audio = snap;
                        let _ = self.render_bar();
                    } else {
                        self.cc_state.status_message = Some(snap.user_message());
                    }
                    dirty = true;
                }
                CcAsyncEvent::AppAudioError { message } => {
                    self.cc_state.status_message = Some(message);
                    dirty = true;
                }
            }
        }
        dirty
    }

    /// Fast pure-GPU Control Center redraw (skips DWM acrylic/glass & child EDIT sync for 60 fps drags/anims).
    pub(super) fn render_cc_fast(&mut self) -> Result<()> {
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
        let factory = self.gpu.d2d_factory.clone();
        let dpi = self.dpi;
        let lw = self.popup_w_dip;
        let lh = self.popup_h_dip;
        let hovered = self.cc_hovered;
        let state = &self.cc_state;
        let text = &mut self.text;
        let pop_radius_dip = Self::popup_corner_radius(self.runtime.config().corner_style);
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
            new_hits = draw_control_center(dc, &factory, text, lw, lh, state, hovered, &tok)?;
            Self::draw_popup_rim(dc, lw, lh, pop_radius_dip, &tok)?;
            Ok(())
        })?;
        self.cc_hits = new_hits;
        Ok(())
    }

    pub(super) fn apply_cc_slider_drag(&mut self, action: CcAction, rect: Rect, x_dip: f32) {
        let ratio = ((x_dip - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
        self.cc_state.slider_drag_ratio = Some((action, ratio));
        match action {
            CcAction::DragBrightness => {
                if !self.cc_state.brightness.is_ok() {
                    return;
                }
                let pct = (5.0 + ratio * 95.0).round().clamp(5.0, 100.0) as u8;
                self.runtime.brightness = ServiceOutcome::Success(pct);
                self.cc_state.brightness = ServiceOutcome::Success(pct);
                let should_send = match self.last_sent_brightness {
                    Some(last) => pct.abs_diff(last) >= 2,
                    None => true,
                };
                if should_send && let Ok(bw) = self.runtime.brightness_worker.lock() {
                    self.last_sent_brightness = Some(pct);
                    bw.queue_set(pct);
                }
                let _ = self.render_cc_fast();
            }
            CcAction::DragVolume => {
                let pct = (ratio * 100.0).round().clamp(0.0, 100.0) as u8;
                let prev = self.runtime.audio.ok_ref().map(|a| a.volume_pct);
                let snap = ServiceOutcome::Success(AudioSnapshot {
                    volume_pct: pct,
                    muted: pct == 0,
                });
                self.runtime.audio = snap.clone();
                self.cc_state.audio = snap;
                if prev != Some(pct) {
                    self.audio_worker.set_master_volume(pct);
                }
                let _ = self.render_cc_fast();
            }
            CcAction::DragAppVolume(pid) => {
                let pct = (ratio * 100.0).round().clamp(0.0, 100.0) as u8;
                let mut changed = false;
                if let Some(s) = self
                    .cc_state
                    .audio_sessions
                    .iter_mut()
                    .find(|e| e.pid == pid)
                    && s.volume_pct != pct
                {
                    s.volume_pct = pct;
                    s.muted = pct == 0;
                    changed = true;
                }
                if changed {
                    self.audio_worker.set_app_volume(pid, pct);
                }
                let _ = self.render_cc_fast();
            }
            _ => {}
        }
    }

    pub(super) fn dispatch_cc_action(&mut self, action: CcAction, hit_rect: Rect, click_x: f32) {
        match action {
            CcAction::OpenWifiPage => {
                self.cc_state.open_subpage(ControlCenterPage::Wifi);
                self.cc_hovered = None;
                self.spawn_cc_wifi_scan(true);
                self.sync_cc_anim_timer();
                let _ = self.render_cc_popup();
            }
            CcAction::OpenBluetoothPage => {
                self.cc_state.open_subpage(ControlCenterPage::Bluetooth);
                self.cc_hovered = None;
                self.spawn_cc_bt_scan(true);
                self.sync_cc_anim_timer();
                let _ = self.render_cc_popup();
            }
            CcAction::OpenMixerPage => {
                self.cc_state.open_subpage(ControlCenterPage::Mixer);
                self.cc_hovered = None;
                self.spawn_cc_mixer_refresh();
                self.sync_cc_anim_timer();
                let _ = self.render_cc_popup();
            }
            CcAction::Back => {
                if self.cc_state.go_back_or_close() {
                    self.close_popup();
                    let _ = self.render_bar();
                } else {
                    self.cc_hovered = None;
                    self.sync_cc_anim_timer();
                    let _ = self.render_cc_popup();
                }
            }
            CcAction::CancelWifiPassword => {
                self.cc_state.wifi_password_target = None;
                self.cc_state.wifi_password_text.clear();
                self.cc_state.status_message = None;
                let _ = self.render_cc_popup();
            }
            CcAction::SubmitWifiPassword => {
                if self.cc_state.wifi_busy {
                    return;
                }
                let pw = self.read_pw_edit_text();
                if let Some(ssid) = self.cc_state.wifi_password_target.clone() {
                    if pw.is_empty() {
                        self.cc_state.status_message = Some("Please enter a password.".to_owned());
                        let _ = self.render_cc_popup();
                        return;
                    }
                    self.destroy_pw_edit();
                    self.cc_state.wifi_busy = true;
                    self.cc_state.status_message = Some(format!("Connecting to {ssid}…"));
                    let token = self.cc_state.wifi_req.begin();
                    let tx = self.cc_tx.clone();
                    let hwnd_raw = self.bar_hwnd.0 as isize;
                    if let Err(err) = thread::Builder::new()
                        .name("winbar-v3-wifi-conn".to_owned())
                        .spawn(move || {
                            let result = connect_wifi_native(&ssid, Some(&pw));
                            let wifi_snap = if result.status == WifiConnectStatus::Connected {
                                crate::services::wifi::query_wifi_snapshot()
                            } else {
                                ServiceOutcome::Pending
                            };
                            let _ = tx.try_send(CcAsyncEvent::WifiConnect {
                                token,
                                result,
                                wifi_snap,
                            });
                            unsafe {
                                let _ = PostMessageW(
                                    Some(HWND(hwnd_raw as *mut _)),
                                    WM_APP_CC_UPDATE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        })
                    {
                        tracing::warn!(error = %err, "Failed to spawn Wi-Fi connect worker");
                        self.cc_state.wifi_busy = false;
                        self.cc_state.status_message =
                            Some("Could not start connection request.".to_owned());
                    }
                    let _ = self.render_cc_popup();
                }
            }
            CcAction::ConnectWifiIndex(idx) => {
                if self.cc_state.wifi_busy {
                    return;
                }
                if let Some(net) = self.cc_state.wifi_networks.get(idx).cloned() {
                    self.cc_state.wifi_busy = true;
                    self.cc_state.wifi_failed_ssid = None;
                    self.cc_state.connecting_wifi_ssid = Some(net.ssid.clone());
                    self.cc_state.status_message = Some(format!("Connecting to {}…", net.ssid));
                    self.sync_cc_anim_timer();
                    let token = self.cc_state.wifi_req.begin();
                    let tx = self.cc_tx.clone();
                    let hwnd_raw = self.bar_hwnd.0 as isize;
                    if let Err(err) = thread::Builder::new()
                        .name("winbar-v3-wifi-conn".to_owned())
                        .spawn(move || {
                            let result = if !net.secured && !net.saved {
                                crate::services::wifi::connect_wifi_open_native(&net.ssid)
                            } else {
                                connect_wifi_native(&net.ssid, None)
                            };
                            let wifi_snap = if result.status == WifiConnectStatus::Connected {
                                crate::services::wifi::query_wifi_snapshot()
                            } else {
                                ServiceOutcome::Pending
                            };
                            let _ = tx.try_send(CcAsyncEvent::WifiConnect {
                                token,
                                result,
                                wifi_snap,
                            });
                            unsafe {
                                let _ = PostMessageW(
                                    Some(HWND(hwnd_raw as *mut _)),
                                    WM_APP_CC_UPDATE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        })
                    {
                        tracing::warn!(error = %err, "Failed to spawn Wi-Fi connect worker");
                        self.cc_state.wifi_busy = false;
                        self.cc_state.status_message =
                            Some("Could not start connection request.".to_owned());
                    }
                    let _ = self.render_cc_popup();
                }
            }
            CcAction::ToggleWifi => {
                if self.cc_state.wifi_busy {
                    return;
                }
                let currently_on = self.cc_state.wifi.ok_ref().is_some_and(|w| w.connected)
                    || matches!(self.cc_state.wifi_radio.ok_ref(), Some(RadioStateKind::On));
                let target = !currently_on;
                self.cc_state.wifi_busy = true;
                let token = self.cc_state.wifi_req.begin();
                let tx = self.cc_tx.clone();
                let hwnd_raw = self.bar_hwnd.0 as isize;
                if let Err(err) = thread::Builder::new()
                    .name("winbar-v3-wifi-toggle".to_owned())
                    .spawn(move || {
                        let _apt = ApartmentGuard::init_sta("wifi-toggle").ok();
                        let result = set_radio_state(RadioKind::WiFi, target);
                        let wifi_snap = crate::services::wifi::query_wifi_snapshot();
                        let _ = tx.try_send(CcAsyncEvent::WifiToggle {
                            token,
                            result,
                            wifi_snap,
                        });
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(hwnd_raw as *mut _)),
                                WM_APP_CC_UPDATE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    })
                {
                    tracing::warn!(error = %err, "Failed to spawn Wi-Fi toggle worker");
                    self.cc_state.wifi_busy = false;
                    self.cc_state.status_message = Some("Could not toggle Wi-Fi.".to_owned());
                }
                let _ = self.render_cc_popup();
            }
            CcAction::ToggleBt => {
                if self.cc_state.bt_busy {
                    return;
                }
                let currently_on =
                    matches!(self.cc_state.bt_radio.ok_ref(), Some(RadioStateKind::On));
                let target = !currently_on;
                self.cc_state.bt_busy = true;
                let token = self.cc_state.bt_req.begin();
                let tx = self.cc_tx.clone();
                let hwnd_raw = self.bar_hwnd.0 as isize;
                if let Err(err) = thread::Builder::new()
                    .name("winbar-v3-bt-toggle".to_owned())
                    .spawn(move || {
                        let _apt = ApartmentGuard::init_sta("bt-toggle").ok();
                        let result = set_radio_state(RadioKind::Bluetooth, target);
                        let paired = list_paired_bluetooth_devices();
                        let _ = tx.try_send(CcAsyncEvent::BtToggle {
                            token,
                            result,
                            paired,
                        });
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(hwnd_raw as *mut _)),
                                WM_APP_CC_UPDATE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    })
                {
                    tracing::warn!(error = %err, "Failed to spawn Bluetooth toggle worker");
                    self.cc_state.bt_busy = false;
                    self.cc_state.status_message = Some("Could not toggle Bluetooth.".to_owned());
                }
                let _ = self.render_cc_popup();
            }
            CcAction::PairBtIndex(idx) => {
                if self.cc_state.bt_busy {
                    return;
                }
                if let Some(dev) = self.cc_state.bt_nearby.get(idx).cloned() {
                    self.cc_suspend_dismiss = true;
                    self.cc_state.bt_busy = true;
                    self.cc_state.connecting_bt_id = Some(dev.id.clone());
                    self.cc_state.status_message = Some(format!(
                        "Pairing with {}… Confirm any Windows prompt.",
                        dev.name
                    ));
                    self.sync_cc_anim_timer();
                    let token = self.cc_state.bt_req.begin();
                    let tx = self.cc_tx.clone();
                    let hwnd_raw = self.bar_hwnd.0 as isize;
                    if let Err(err) = thread::Builder::new()
                        .name("winbar-v3-bt-pair".to_owned())
                        .spawn(move || {
                            let _apt = ApartmentGuard::init_sta("bt-pair").ok();
                            let result = pair_bluetooth_device(&dev.id);
                            let paired = if result.ok {
                                list_paired_bluetooth_devices()
                            } else {
                                ServiceOutcome::Pending
                            };
                            let _ = tx.try_send(CcAsyncEvent::BtPair {
                                token,
                                name: dev.name,
                                result,
                                paired,
                            });
                            unsafe {
                                let _ = PostMessageW(
                                    Some(HWND(hwnd_raw as *mut _)),
                                    WM_APP_CC_UPDATE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        })
                    {
                        tracing::warn!(error = %err, "Failed to spawn Bluetooth pairing worker");
                        self.cc_suspend_dismiss = false;
                        self.cc_state.bt_busy = false;
                        self.cc_state.status_message =
                            Some("Could not start Bluetooth pairing.".to_owned());
                    }
                    let _ = self.render_cc_popup();
                }
            }
            CcAction::ToggleDnd => {
                let next = !self.cc_state.dnd_on;
                self.cc_state.anim.trigger_press();
                match set_dnd_state(next) {
                    ServiceOutcome::Success(actual) => {
                        self.cc_state.dnd_on = actual;
                        self.cc_state.status_message = None;
                        self.sync_cc_anim_timer();
                        let _ = self.render_cc_fast();
                    }
                    other => {
                        self.cc_state.status_message = Some(other.user_message());
                        self.close_popup();
                        let _ = open_windows_settings("dnd");
                    }
                }
            }
            CcAction::ToggleAwake => {
                let next = !self.cc_state.keep_awake_on;
                self.cc_state.anim.trigger_press();
                match set_keep_awake(next) {
                    ServiceOutcome::Success(_) => {
                        self.cc_state.keep_awake_on = next;
                    }
                    other => {
                        self.cc_state.status_message = Some(other.user_message());
                    }
                }
                self.sync_cc_anim_timer();
                let _ = self.render_cc_fast();
            }
            CcAction::ToggleNightLight => {
                self.cc_state.anim.trigger_press();
                match toggle_night_light() {
                    Some(new_state) => {
                        self.cc_state.night_light_on = Some(new_state);
                        self.sync_cc_anim_timer();
                        let _ = self.render_cc_fast();
                    }
                    None => {
                        self.close_popup();
                        let _ = open_windows_settings("nightlight");
                    }
                }
            }
            CcAction::OpenDisplaySettings => {
                self.close_popup();
                let _ = open_windows_settings("display");
            }
            CcAction::OpenProject => {
                self.close_popup();
                let _ = launch_display_switch();
            }
            CcAction::OpenWifiSettings => {
                self.close_popup();
                let _ = open_windows_settings("wifi");
            }
            CcAction::OpenBtSettings => {
                self.close_popup();
                let _ = open_windows_settings("bluetooth");
            }
            CcAction::OpenBtDevice(idx) => {
                if self.cc_state.bt_busy {
                    return;
                }
                if let Some(dev) = self.cc_state.bt_paired.get(idx).cloned() {
                    // If a previous in-app attempt needed Windows Settings, open it cleanly on retry tap.
                    if self.cc_state.bt_failed_id.as_deref() == Some(dev.id.as_str()) {
                        self.close_popup();
                        let _ = open_windows_settings("bluetooth");
                        return;
                    }
                    let target_connect = !dev.connected;
                    self.cc_state.bt_busy = true;
                    self.cc_state.bt_failed_id = None;
                    self.cc_state.connecting_bt_id = Some(dev.id.clone());
                    self.cc_state.status_message = Some(if target_connect {
                        format!("Connecting to {}…", dev.name)
                    } else {
                        format!("Disconnecting {}…", dev.name)
                    });
                    let token = self.cc_state.bt_req.begin();
                    let tx = self.cc_tx.clone();
                    let hwnd_raw = self.bar_hwnd.0 as isize;
                    if let Err(err) = thread::Builder::new()
                        .name("winbar-v3-bt-conn".to_owned())
                        .spawn(move || {
                            let _apt = ApartmentGuard::init_sta("bt-conn").ok();
                            let result = crate::services::radio::toggle_bluetooth_device_connection(
                                &dev,
                                target_connect,
                            );
                            let paired = list_paired_bluetooth_devices();
                            let _ = tx.try_send(CcAsyncEvent::BtConnect {
                                token,
                                id: dev.id,
                                result,
                                paired,
                            });
                            unsafe {
                                let _ = PostMessageW(
                                    Some(HWND(hwnd_raw as *mut _)),
                                    WM_APP_CC_UPDATE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        })
                    {
                        tracing::warn!(error = %err, "Failed to spawn Bluetooth connect worker");
                        self.cc_state.bt_busy = false;
                        self.cc_state.connecting_bt_id = None;
                        self.cc_state.status_message =
                            Some("Could not start Bluetooth connection.".to_owned());
                    }
                    self.sync_cc_anim_timer();
                    let _ = self.render_bar();
                    let _ = self.render_cc_popup();
                }
            }
            CcAction::OpenSoundSettings => {
                self.close_popup();
                let _ = open_windows_settings("sound");
            }
            CcAction::OpenSettings => {
                self.open_settings_window(SettingsPage::MenuBar);
            }
            CcAction::LockSession => {
                self.close_popup();
                let _ = crate::services::system_actions::execute_power_action(
                    crate::services::system_actions::PowerAction::Lock,
                );
            }
            CcAction::SelectAudioOutput(idx) => {
                if let Some(dev) = self.cc_state.audio_outputs.get(idx).cloned() {
                    for d in &mut self.cc_state.audio_outputs {
                        d.active = d.id == dev.id;
                    }
                    let token = self.cc_state.mixer_req.begin();
                    let tx = self.cc_tx.clone();
                    let hwnd_raw = self.bar_hwnd.0 as isize;
                    let target_id = dev.id;
                    let _ = self.bg_pool.spawn(move || {
                        let _apt = ApartmentGuard::init_sta("cc-out-switch").ok();
                        let _ = crate::services::audio::set_default_audio_output(&target_id);
                        let snap = crate::services::audio::query_master_audio();
                        let outputs = crate::services::audio::list_audio_outputs();
                        let sessions = list_audio_sessions();
                        let _ = tx.try_send(CcAsyncEvent::MasterAudio { snap });
                        let _ = tx.try_send(CcAsyncEvent::AudioSessions {
                            token,
                            sessions,
                            outputs,
                        });
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(hwnd_raw as *mut _)),
                                WM_APP_CC_UPDATE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    });
                    let _ = self.render_cc_popup();
                }
            }
            CcAction::ToggleMute => {
                self.audio_worker.toggle_master_mute();
            }
            CcAction::ToggleAppMute(pid) => {
                if let Some(s) = self
                    .cc_state
                    .audio_sessions
                    .iter_mut()
                    .find(|e| e.pid == pid)
                {
                    s.muted = !s.muted;
                }
                self.audio_worker.toggle_app_mute(pid);
                let _ = self.render_cc_popup();
            }
            CcAction::DragBrightness | CcAction::DragVolume | CcAction::DragAppVolume(_) => {
                self.cc_dragging = Some((action, hit_rect));
                if let Some(ph) = self.popup_hwnd {
                    unsafe {
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(ph);
                    }
                }
                self.apply_cc_slider_drag(action, hit_rect, click_x);
            }
            CcAction::Rescan => match self.cc_state.page {
                ControlCenterPage::Wifi => {
                    self.spawn_cc_wifi_scan(true);
                    self.sync_cc_anim_timer();
                    let _ = self.render_cc_popup();
                }
                ControlCenterPage::Bluetooth => {
                    self.spawn_cc_bt_scan(true);
                    self.sync_cc_anim_timer();
                    let _ = self.render_cc_popup();
                }
                ControlCenterPage::Mixer => {
                    self.spawn_cc_mixer_refresh();
                    let _ = self.render_cc_popup();
                }
                ControlCenterPage::Main => {}
            },
            CcAction::MediaPrev => self.dispatch_media_action(
                MediaAction::PrevTrack,
                Rect::new(0.0, 0.0, 0.0, 0.0),
                0.0,
            ),
            CcAction::MediaPlayPause => self.dispatch_media_action(
                MediaAction::TogglePlay,
                Rect::new(0.0, 0.0, 0.0, 0.0),
                0.0,
            ),
            CcAction::MediaNext => self.dispatch_media_action(
                MediaAction::NextTrack,
                Rect::new(0.0, 0.0, 0.0, 0.0),
                0.0,
            ),
            CcAction::Close => {
                self.close_popup();
                let _ = self.render_bar();
            }
        }
    }

    pub(super) fn cc_anim_inputs(&self) -> (bool, bool, [bool; 4]) {
        let wifi_on = self.cc_state.wifi.ok_ref().is_some_and(|w| w.connected)
            || matches!(self.cc_state.wifi_radio.ok_ref(), Some(RadioStateKind::On));
        let bt_on = matches!(self.cc_state.bt_radio.ok_ref(), Some(RadioStateKind::On));
        let tiles = [
            self.cc_state.dnd_on,
            self.cc_state.keep_awake_on,
            self.cc_state.night_light_on.unwrap_or(false),
            false,
        ];
        (wifi_on, bt_on, tiles)
    }

    pub(super) fn sync_bar_anim_timer(&mut self) {
        let mode = resolve_motion_mode(
            self.runtime.config().motion_mode,
            system_animations_enabled(),
        );
        let (bat_pct, charging) = self
            .runtime
            .battery
            .ok_ref()
            .filter(|b| b.has_battery)
            .map(|b| (b.percent as f32, b.charging || b.plugged_in))
            .unwrap_or((100.0, false));
        let timer_running = self.widget_timer.status == crate::widgets::timer::TimerStatus::Running;
        let notes_editing = self.popups.active_widget() == Some("notes");
        let want = !self.bar_anim.is_idle(
            mode,
            self.hovered,
            bat_pct,
            charging,
            timer_running,
            notes_editing,
        );
        if want && !self.bar_anim_active {
            self.bar_anim_active = true;
            self.sync_master_anim_timer();
        } else if !want && self.bar_anim_active {
            self.bar_anim_active = false;
            self.bar_anim.reset_tick();
            self.sync_master_anim_timer();
        }
    }

    pub(super) fn sync_cc_anim_timer(&mut self) {
        let mode = resolve_motion_mode(
            self.runtime.config().motion_mode,
            system_animations_enabled(),
        );
        let bar_hov = self.hovered == Some("control_center");
        let popup_open = self.popups.active_widget() == Some("control_center");
        let bt_conn = self.runtime.bt_connected_count > 0
            || self.cc_state.bt_paired.iter().any(|d| d.connected);
        let bt_connecting = self.cc_state.connecting_bt_id.is_some();
        let any_busy = self.cc_state.wifi_scanning
            || self.cc_state.bt_scanning
            || self.cc_state.connecting_wifi_ssid.is_some()
            || self.cc_state.connecting_bt_id.is_some();
        let (wifi_on, bt_on, tiles) = self.cc_anim_inputs();
        let want = !self.cc_state.anim.is_idle(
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
        if want && !self.cc_anim_active {
            self.cc_anim_active = true;
            self.sync_master_anim_timer();
        } else if !want && self.cc_anim_active {
            self.cc_anim_active = false;
            self.cc_state.anim.reset_tick();
            self.sync_master_anim_timer();
        }
    }
}
