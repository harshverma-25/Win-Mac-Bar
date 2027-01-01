use super::*;
use crate::media::backend::NativePlaybackFailure;
use crate::media::stream_proxy::StreamFailure;

impl UnifiedBarState {
    /// Loads persistent history, config keys (`media_volume`, `media_shuffle`, `media_repeat`),
    /// and binds the player notification window.
    pub(super) fn init_media_from_config(&mut self) {
        self.local_player.set_notify_hwnd(self.bar_hwnd.0 as isize);
        let hist_path = self.runtime.data_dir.join("music_history.json");
        self.runtime.media.history = crate::media::history::load_history(&hist_path);
        let (vol, shuf, rep) = {
            let cfg = self.runtime.config();
            (
                cfg.media_volume.clamp(0, 100) as u8,
                cfg.media_shuffle,
                match cfg.media_repeat {
                    crate::config::schema::MediaRepeat::Off => RepeatMode::Off,
                    crate::config::schema::MediaRepeat::All => RepeatMode::All,
                    crate::config::schema::MediaRepeat::One => RepeatMode::One,
                },
            )
        };
        self.runtime.media.player_volume_pct = vol;
        self.runtime.media.player_muted = vol == 0;
        self.runtime.media.queue.set_shuffle(shuf);
        self.runtime.media.queue.repeat = rep;
        let _ = self.local_player.set_volume(vol);
        self.local_player.set_muted(vol == 0);
    }

    pub(super) fn prepare_media_popup_resources(&mut self) {
        if !crate::media::ytdlp::is_ytdlp_ready() {
            return;
        }
        let urls: Vec<String> = self
            .runtime
            .media
            .history
            .iter()
            .take(4)
            .map(|t| t.thumb_url.clone())
            .filter(|u| crate::media::ytdlp::is_valid_http_url(u))
            .collect();
        if !urls.is_empty() {
            self.spawn_thumbs_fetch(urls, None);
        }
        self.spawn_output_device_refresh();
    }

    pub(super) fn persist_media_prefs(&mut self) {
        let mut next = self.runtime.config().clone();
        next.media_volume = self.runtime.media.player_volume_pct.min(100) as i32;
        next.media_shuffle = self.runtime.media.queue.shuffle;
        next.media_repeat = match self.runtime.media.queue.repeat {
            RepeatMode::Off => crate::config::schema::MediaRepeat::Off,
            RepeatMode::All => crate::config::schema::MediaRepeat::All,
            RepeatMode::One => crate::config::schema::MediaRepeat::One,
        };
        let _ = self.runtime.store.apply_change(next, Instant::now());
        // Persist atomically off the UI thread so sliders never hitch animations.
        let cfg_clone = self.runtime.config().clone();
        let cfg_path = self.runtime.data_dir.join("config.json");
        let _ = self
            .bg_pool
            .spawn(move || match serde_json::to_string_pretty(&cfg_clone) {
                Ok(json) => {
                    if let Err(err) =
                        crate::config::storage::atomic_write_text(&cfg_path, &json, false)
                    {
                        tracing::warn!(error = %err, "Failed saving media preferences");
                    }
                }
                Err(err) => tracing::warn!(error = %err, "Failed serializing media preferences"),
            });
        self.media_volume_save_pending = false;
    }

    pub(super) fn schedule_media_volume_save(&mut self) {
        self.media_volume_save_pending = true;
        unsafe {
            let _ = SetTimer(Some(self.bar_hwnd), TIMER_MEDIA_VOLUME_SAVE, 150, None);
        }
    }

    pub(super) fn spawn_output_device_refresh(&mut self) {
        let tx = self.media_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let _ = self.bg_pool.spawn(move || {
            let _apt = ApartmentGuard::init_sta("audio-dev-name").ok();
            let name = crate::media::backend::default_output_device_name();
            let _ = tx.try_send(MediaAsyncEvent::OutputDevice(name));
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_APP_MEDIA_UPDATE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    pub(super) fn spawn_thumbs_fetch(&mut self, urls: Vec<String>, for_current_gen: Option<u64>) {
        let missing: Vec<String> = urls
            .into_iter()
            .filter(|u| {
                crate::media::ytdlp::is_valid_http_url(u)
                    && !self.runtime.media.result_thumbs.contains_key(u)
            })
            .collect();
        if missing.is_empty() {
            return;
        }
        let hwnd_raw = self.bar_hwnd.0 as isize;
        for url in missing.into_iter().take(6) {
            let tx = self.media_tx.clone();
            let _ = self.bg_pool.spawn(move || {
                if let Some(bytes) = crate::media::ytdlp::download_thumb_cached(&url) {
                    let ambient = if for_current_gen.is_some() {
                        crate::media::art::extract_dominant_color(&bytes)
                    } else {
                        None
                    };
                    let _ = tx.try_send(MediaAsyncEvent::ThumbBytes {
                        url,
                        bytes,
                        ambient,
                        for_current_gen,
                    });
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(hwnd_raw as *mut _)),
                            WM_APP_MEDIA_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
        }
    }

    pub(super) fn effective_motion_mode(&self) -> crate::render::anim::MotionMode {
        resolve_motion_mode(
            self.runtime.config().motion_mode,
            system_animations_enabled(),
        )
    }

    pub(super) fn media_bar_visible(&self) -> bool {
        let layout = &self.runtime.config().layout;
        layout
            .left
            .iter()
            .chain(&layout.center)
            .chain(&layout.right)
            .any(|id| id == "media")
            && unsafe {
                windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.bar_hwnd).as_bool()
            }
    }

    pub(super) fn media_interactive_animation(&self) -> bool {
        let popup_open = self.popups.active_widget() == Some("media");
        let anim = &self.runtime.media.anim;
        let seek_target = if self.runtime.media.seek_hover_ratio.is_some()
            || self.media_hovered == Some(MediaAction::Seek)
        {
            1.0
        } else {
            0.0
        };
        let menu_target = if self.runtime.media.more_menu_open {
            1.0
        } else {
            0.0
        };
        // Disc inertia and the beat envelope are ambient, even while they settle.
        (self.media_bar_visible() || popup_open)
            && (anim.bar_hover_target && anim.bar_hover_t < 0.996
                || !anim.bar_hover_target && anim.bar_hover_t > 0.004
                || anim.bar_nudge_x.abs() > 0.05
                || (anim.play_press_scale - 1.0).abs() > 0.004
                || anim.dismiss_pop_t > 0.01
                || anim.art_fade_t < 0.999
                || anim.wheel_pulse > 0.01
                || (anim.pill_width_target > 1.0
                    && (anim.pill_width - anim.pill_width_target).abs() > 0.35)
                || (popup_open
                    && ((anim.tab_indicator_target - anim.tab_indicator_pos).abs() > 0.002
                        || anim.tab_indicator_vel.abs() > 0.01
                        || anim.tab_content_t < 0.999
                        || (anim.seek_hover_t - seek_target).abs() > 0.008
                        || (anim.menu_open_t - menu_target).abs() > 0.01)))
    }

    pub(super) fn sync_media_spin_timer(&mut self) {
        let mode = self.effective_motion_mode();
        let popup_open = self.popups.active_widget() == Some("media");
        let bar_visible = self.media_bar_visible();
        let media = &self.runtime.media;
        let bar_motion = bar_visible
            && (self.media_bar_marquee.is_some()
                || (self.runtime.config().show_visualizer && self.media_wave.is_some()));
        let is_playing = media.snapshot.is_playing && (popup_open || bar_motion);
        let loading = media.local_active && media.snapshot.is_loading;
        let should_anim = if popup_open && !crate::media::ytdlp::is_ytdlp_ready() {
            mode != crate::render::anim::MotionMode::Reduced
                && matches!(
                    crate::media::ytdlp::setup_status(),
                    crate::media::ytdlp::SetupStatus::Installing(_)
                )
        } else {
            (bar_visible || popup_open)
                && (media.anim.needs_tick(
                    mode,
                    is_playing,
                    popup_open && media.online_searching,
                    media.status_banner.is_some() && !media.status_is_error,
                    popup_open
                        && (media.seek_hover_ratio.is_some()
                            || self.media_hovered == Some(MediaAction::Seek)),
                    popup_open && media.more_menu_open,
                    popup_open,
                ) || (loading && mode != crate::render::anim::MotionMode::Reduced))
        };
        if should_anim != self.media_spin_active {
            self.media_spin_active = should_anim;
            self.media_ambient_last = None;
        }
        self.sync_master_anim_timer();
    }

    pub(super) fn spawn_smtc_refresh(&mut self) {
        let tx = self.media_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let preferred = self.runtime.media.selected_session_id.clone();
        let prev_thumb_key = self.runtime.media.last_smtc_thumb_key.clone();
        let _ = self.bg_pool.spawn(move || {
            let _apt = ApartmentGuard::init_sta("smtc").ok();
            let sampled_at = Instant::now();
            let snap = query_smtc_snapshot_for(preferred.as_deref());
            let fetch_thumb = match &snap {
                ServiceOutcome::Success(s) if s.has_art && !s.title.is_empty() => {
                    let k = format!("{}:{}", s.app_id, s.title);
                    if prev_thumb_key.as_deref() != Some(k.as_str()) {
                        Some(k)
                    } else {
                        None
                    }
                }
                _ => None,
            };
            let _ = tx.try_send(MediaAsyncEvent::Snapshot(sampled_at, snap));
            if let Some(key) = fetch_thumb
                && let Some(bytes) = read_smtc_thumbnail_bytes(preferred.as_deref())
            {
                let ambient = crate::media::art::extract_dominant_color(&bytes);
                let _ = tx.try_send(MediaAsyncEvent::SmtcThumb {
                    key,
                    bytes: std::sync::Arc::from(bytes),
                    ambient,
                });
            }
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_APP_MEDIA_UPDATE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    pub(super) fn spawn_local_library_scan(&mut self, force: bool) {
        if !crate::media::ytdlp::is_ytdlp_ready() {
            return;
        }
        self.runtime.media.local_scanning = true;
        let tx = self.media_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let configured = self.runtime.config().music_folders.clone();
        let _ = self.bg_pool.spawn(move || {
            let tracks = scan_configured_folders_cached(&configured, force);
            let _ = tx.try_send(MediaAsyncEvent::LocalLibrary(tracks));
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_APP_MEDIA_UPDATE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    /// Fetches live YouTube autocomplete suggestions off-thread via WinHTTP.
    pub(super) fn spawn_search_suggestions(&mut self, query: String) {
        if !crate::media::ytdlp::is_ytdlp_ready() {
            return;
        }
        let q = query.trim().to_owned();
        if q.chars().count() < 2 {
            self.media_suggest_req.cancel_all();
            self.runtime.media.search_suggestions.clear();
            self.runtime.media.suggest_selected = None;
            return;
        }
        let token = self.media_suggest_req.begin();
        let tx = self.media_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let _ = self.bg_pool.spawn(move || {
            let items = crate::media::suggest::fetch_youtube_suggestions(&q, 5);
            let _ = tx.try_send(MediaAsyncEvent::SearchSuggestions { token, items });
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_APP_MEDIA_UPDATE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    /// Updates instant local search preview results (`120 ms` debounced from typing).
    pub(super) fn refresh_local_search_preview(&mut self) {
        let q = self.runtime.media.search_query.trim().to_owned();
        if q.is_empty() {
            self.runtime.media.search_local_hits.clear();
            return;
        }
        if self.runtime.media.local_tracks.is_empty() {
            self.spawn_local_library_scan(false);
            return;
        }
        self.runtime.media.search_local_hits = filter_tracks(&self.runtime.media.local_tracks, &q)
            .into_iter()
            .take(5)
            .cloned()
            .collect();
    }

    fn record_track_history(&mut self, tr: &crate::media::TrackInfo) {
        self.runtime
            .media
            .history
            .retain(|t| t.reference != tr.reference);
        self.runtime.media.history.insert(0, tr.clone());
        self.runtime
            .media
            .history
            .truncate(crate::media::history::MAX_HISTORY);
        let refs = &mut self.runtime.media.played_refs;
        refs.retain(|reference| reference != &tr.reference);
        refs.push_back(tr.reference.clone());
        while refs.len() > 128 {
            refs.pop_front();
        }
        self.persist_media_history();
    }

    fn persist_media_history(&self) {
        self.media_history_writes
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .pending = Some(self.runtime.media.history.clone());
        self.start_media_history_writer();
    }

    fn start_media_history_writer(&self) {
        let mut state = self
            .media_history_writes
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if state.running || state.pending.is_none() {
            return;
        }
        let writes = self.media_history_writes.clone();
        let path = self.runtime.data_dir.join("music_history.json");
        state.running = self.bg_pool.spawn(move || {
            loop {
                let history = {
                    let mut state = writes.lock().unwrap_or_else(|error| error.into_inner());
                    match state.pending.take() {
                        Some(history) => history,
                        None => {
                            state.running = false;
                            break;
                        }
                    }
                };
                if let Err(error) = crate::media::history::save_history(&history, &path) {
                    tracing::warn!(%error, "Could not save music history");
                }
            }
        });
    }

    /// Called only after the executor has drained, including when submission was rejected.
    pub(super) fn flush_media_history(&self) {
        let pending = self
            .media_history_writes
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .pending
            .take();
        if let Some(history) = pending {
            let path = self.runtime.data_dir.join("music_history.json");
            if let Err(error) = crate::media::history::save_history(&history, &path) {
                tracing::warn!(%error, "Could not flush music history");
            }
        }
    }

    fn cancel_radio_request(&mut self) {
        if let Some(request) = self.media_radio_request.take() {
            request
                .cancel
                .store(true, std::sync::atomic::Ordering::Release);
        }
        self.runtime.media.radio_fetching = false;
        self.media_radio_retry_at = None;
        self.media_radio_loaded = false;
        if self.runtime.media.status_banner.as_deref() == Some("Loading Radio Mix…") {
            self.runtime.media.status_banner = None;
        }
    }

    fn spawn_radio_fetch(&mut self, seed_url: String, advance: bool) {
        if let Some(request) = self.media_radio_request.as_mut() {
            request.advance |= advance;
            return;
        }
        if !crate::media::ytdlp::is_ytdlp_ready()
            || !crate::media::ytdlp::is_valid_http_url(&seed_url)
            || (!advance && self.media_radio_loaded)
            || (!advance
                && self
                    .media_radio_retry_at
                    .is_some_and(|at| Instant::now() < at))
        {
            return;
        }
        let request = RadioRequest {
            play_gen: self.runtime.media.play_gen,
            advance,
            cancel: Default::default(),
            result: Default::default(),
        };
        let mut exclude: Vec<String> = self.runtime.media.played_refs.iter().cloned().collect();
        exclude.extend(
            self.runtime
                .media
                .queue
                .items()
                .iter()
                .map(|track| track.reference.clone()),
        );
        exclude.push(seed_url.clone());
        let cancel = request.cancel.clone();
        let result = request.result.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        if self.bg_pool.spawn(move || {
            let outcome =
                crate::media::ytdlp::fetch_related_youtube(&seed_url, &exclude, 16, &cancel);
            *result.lock().unwrap_or_else(|error| error.into_inner()) = Some(outcome);
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_APP_MEDIA_UPDATE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }) {
            self.media_radio_request = Some(request);
            self.runtime.media.radio_fetching = true;
        } else {
            self.media_radio_retry_at = Some(Instant::now() + std::time::Duration::from_secs(10));
            if advance {
                self.runtime.media.status_banner =
                    Some("Radio Mix is busy. Try Next again.".to_owned());
                self.runtime.media.status_is_error = true;
            }
        }
    }

    fn finish_radio_request(&mut self) -> bool {
        let Some(request) = self.media_radio_request.as_ref() else {
            return false;
        };
        let Some(outcome) = request
            .result
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        else {
            return false;
        };
        let (play_gen, advance) = (request.play_gen, request.advance);
        self.media_radio_request = None;
        if play_gen != self.runtime.media.play_gen {
            return false;
        }
        self.runtime.media.radio_fetching = false;

        let seed = self.media_internal_track.as_ref();
        let mut exclude: std::collections::HashSet<_> =
            self.runtime.media.played_refs.iter().cloned().collect();
        exclude.extend(
            self.runtime
                .media
                .queue
                .items()
                .iter()
                .map(|track| track.reference.clone()),
        );
        let (ranked, failure) = match (seed, outcome) {
            (Some(seed), ServiceOutcome::Success(tracks)) => (
                crate::media::radio::rank_related_tracks(seed, tracks, &exclude, 10),
                None,
            ),
            (_, ServiceOutcome::Success(_)) => (Vec::new(), None),
            (_, error) => (Vec::new(), Some(error.user_message())),
        };
        if ranked.is_empty() {
            self.media_radio_retry_at = Some(Instant::now() + std::time::Duration::from_secs(15));
            if advance {
                self.runtime.media.status_banner =
                    Some(failure.unwrap_or_else(|| "No more recommendations found.".to_owned()));
                self.runtime.media.status_is_error = true;
            }
            return true;
        }

        self.media_radio_loaded = true;
        let urls = ranked
            .iter()
            .take(5)
            .map(|track| track.thumb_url.clone())
            .collect();
        for track in ranked {
            self.runtime.media.queue.enqueue(track);
        }
        self.spawn_thumbs_fetch(urls, None);
        if advance && self.runtime.media.local_active && !self.media_user_paused {
            self.runtime.media.status_banner = None;
            if let Some(next) = self.runtime.media.queue.next().cloned() {
                self.play_track(next);
                return true;
            }
        }
        self.maybe_preload_next_and_radio();
        true
    }

    fn maybe_preload_next_and_radio(&mut self) {
        if !crate::media::ytdlp::is_ytdlp_ready() {
            return;
        }
        if !self.runtime.media.local_active
            || self.runtime.media.online_searching
            || self.runtime.media.resolving_track
        {
            return;
        }
        self.media_last_prefetch_check = Some(Instant::now());
        // Delay radio recommendations until the current stream is stable.
        let stable_4s = self
            .runtime
            .media
            .stream_ok_since
            .is_some_and(|t| t.elapsed().as_secs_f64() >= 4.0);
        if let Some(next_tr) = self.runtime.media.queue.peek_next()
            && next_tr.source == TrackSource::YouTube
        {
            let next_url = next_tr.reference.clone();
            crate::media::ytdlp::cancel_preloads_except(&next_url);
            self.runtime.media.next_ready_cached = crate::media::ytdlp::preload_youtube_stream(
                next_url,
                self.runtime.media.preferred_tier,
            );
        } else {
            self.runtime.media.next_ready_cached = false;
            crate::media::ytdlp::cancel_preloads_except("");
        }
        if stable_4s
            && self.runtime.media.snapshot.is_playing
            && !self.runtime.media.snapshot.is_loading
            && self.runtime.media.snapshot.position_sec > 0.0
            && let Some(cur_ref) = self.runtime.media.current_track_ref.clone()
            && self.runtime.media.snapshot.source == TrackSource::YouTube
            && self.runtime.media.queue.remaining_after_current() <= RADIO_PREFETCH_THRESHOLD
            && !self.runtime.media.radio_fetching
        {
            self.spawn_radio_fetch(cur_ref, false);
        }
    }

    pub(super) fn cancel_internal_recovery(&mut self) {
        self.media_recovery_deadline = None;
        self.media_recovery_progress_since = None;
        self.media_seek = None;
        self.runtime.media.seek_preview_sec = None;
        self.media_stream_cancel
            .store(true, std::sync::atomic::Ordering::Release);
        self.media_stream_req.cancel_all();
        self.runtime.media.play_gen = self.runtime.media.play_gen.wrapping_add(1);
        self.runtime.media.pending_retry = None;
        self.runtime.media.resolving_track = false;
        self.cancel_radio_request();
        self.media_playback_started_at = None;
    }

    fn internal_checkpoint(&self) -> f64 {
        if self.media_seek.is_some() {
            return self.runtime.media.last_good_pos_sec;
        }
        let status = self.local_player.status();
        if self.local_player.resume_seek_pending() {
            self.runtime.media.resume_pos_sec
        } else if status.position_valid
            && (status.position_sec > 0.0 || self.runtime.media.last_good_pos_sec == 0.0)
        {
            status.position_sec
        } else {
            self.runtime.media.last_good_pos_sec
        }
    }

    fn suspend_internal_for_external(&mut self) -> bool {
        let position = self.internal_checkpoint();
        let needs_reopen = self.runtime.media.resolving_track
            || self.runtime.media.pending_retry.is_some()
            || self.local_player.resume_seek_pending()
            || self.media_seek.is_some()
            || self.local_player.active_track().is_none();
        if self.local_player.active_track().is_some() && !self.local_player.pause().is_ok() {
            tracing::warn!("Could not pause Infinity Bar for external playback");
            return false;
        }
        self.cancel_internal_recovery();
        self.media_reopen_on_play |= needs_reopen;
        self.media_retained_resume = false;
        let mut snapshot = std::mem::take(&mut self.runtime.media.snapshot);
        snapshot.position_sec = position;
        snapshot.is_playing = false;
        snapshot.is_loading = false;
        self.runtime.media.resume_pos_sec = position;
        self.runtime.media.last_good_pos_sec = position;
        self.runtime.media.local_active = false;
        self.runtime.media.is_buffering = false;
        self.runtime.media.status_banner = None;
        self.runtime.media.status_is_error = false;
        self.runtime.media.last_smtc_thumb_key = None;
        self.media_suspended = Some(SuspendedInternal {
            snapshot,
            ambient: self.runtime.media.ambient_color.take(),
        });
        true
    }

    fn restore_internal_controls(&mut self) -> bool {
        let Some(suspended) = self.media_suspended.take() else {
            return false;
        };
        self.runtime.media.snapshot = suspended.snapshot;
        self.runtime.media.ambient_color = suspended.ambient;
        self.runtime.media.anim.ambient_target = suspended.ambient;
        self.runtime.media.local_active = true;
        self.runtime.media.last_smtc_thumb_key = None;
        self.runtime.media.last_pos_change_at = None;
        self.media_user_paused = true;
        self.sync_media_spin_timer();
        true
    }

    fn stream_url_expired(&self) -> bool {
        self.media_stream_expiry
            .is_some_and(|expiry| expiry <= std::time::SystemTime::now())
    }

    fn stop_failed_recovery(&mut self, reason: String) {
        self.cancel_internal_recovery();
        self.local_player.detach_source();
        self.media_loopback_route = None;
        self.media_reopen_on_play = true;
        self.media_user_paused = true;
        self.runtime.media.snapshot.is_playing = false;
        self.runtime.media.snapshot.is_loading = false;
        self.runtime.media.is_buffering = false;
        self.runtime.media.status_banner = Some(reason);
        self.runtime.media.status_is_error = true;
        self.sync_media_spin_timer();
    }

    fn handle_stream_failure(
        &mut self,
        failure: NativePlaybackFailure,
        proxy_failure: Option<StreamFailure>,
    ) {
        let Some(track) = self.media_internal_track.clone() else {
            return;
        };
        let checkpoint = self.internal_checkpoint();
        self.media_seek = None;
        self.runtime.media.seek_preview_sec = None;
        let reason = match proxy_failure {
            Some(StreamFailure::Http(status)) => {
                format!("YouTube audio request failed (HTTP {status}).")
            }
            Some(StreamFailure::WinHttp(code)) => {
                format!("YouTube audio connection failed (0x{:08X}).", code as u32)
            }
            Some(StreamFailure::InvalidRange) => {
                "YouTube returned an invalid audio range.".to_owned()
            }
            Some(StreamFailure::IncompleteRange) => {
                "YouTube returned an incomplete audio range.".to_owned()
            }
            None => failure.message.clone(),
        };
        tracing::warn!(
            ?failure,
            ?proxy_failure,
            checkpoint,
            "Internal playback interrupted"
        );
        self.runtime.media.snapshot.is_playing = false;
        self.runtime.media.snapshot.is_loading = false;
        self.runtime.media.snapshot.position_sec = checkpoint;
        self.runtime.media.resume_pos_sec = checkpoint;
        self.runtime.media.last_good_pos_sec = checkpoint;
        self.runtime.media.is_buffering = false;
        if track.source != TrackSource::YouTube || self.media_user_paused {
            self.media_reopen_on_play = track.source == TrackSource::YouTube;
            self.runtime.media.status_banner = Some(reason);
            self.runtime.media.status_is_error = true;
            self.sync_media_spin_timer();
            return;
        }

        self.media_recovery_progress_since = None;
        let deadline = *self
            .media_recovery_deadline
            .get_or_insert_with(|| Instant::now() + std::time::Duration::from_secs(30));
        if Instant::now() >= deadline {
            self.stop_failed_recovery(format!("Recovery timed out. {reason}"));
            return;
        }

        let rejected = matches!(proxy_failure, Some(StreamFailure::Http(401 | 403 | 410)))
            || failure
                .code
                .is_some_and(|code| matches!(code as u32, 0x80190191 | 0x80190193 | 0x8019019A));
        let refresh = rejected || self.stream_url_expired() || self.media_retained_resume;
        let format = !refresh && proxy_failure.is_none() && failure.is_format_error();
        let permanent_http = matches!(
            proxy_failure,
            Some(StreamFailure::Http(400 | 404 | 405 | 451))
        );
        self.media_retained_resume = false;
        self.media_reopen_on_play = true;

        if !permanent_http
            && !(refresh && self.media_refresh_attempted)
            && self.runtime.media.retry_count < MAX_AUTO_RETRIES
        {
            self.runtime.media.retry_count += 1;
            let attempt = self.runtime.media.retry_count;
            let tier = if format {
                let alternative =
                    retry_tier_for_preferred(self.runtime.media.preferred_tier, attempt);
                if alternative == self.media_attempt_tier {
                    retry_tier_for_preferred(self.media_attempt_tier, 1)
                } else {
                    alternative
                }
            } else {
                self.media_attempt_tier
            };
            self.media_refresh_attempted |= refresh;
            let banner = if format {
                "Switching stream format…"
            } else if refresh {
                "Refreshing audio stream…"
            } else {
                "Reconnecting…"
            };
            if self.runtime.media.status_banner.as_deref() != Some(banner) {
                self.runtime.media.status_banner = Some(banner.to_owned());
            }
            self.runtime.media.status_is_error = false;
            self.runtime.media.snapshot.is_loading = true;
            self.runtime.media.pending_retry = Some((
                (Instant::now()
                    + std::time::Duration::from_millis(retry_delay_ms_for_attempt(attempt)))
                .min(deadline),
                track,
                tier,
                refresh,
            ));
            self.sync_media_spin_timer();
            return;
        }

        if checkpoint <= 0.0
            && self.runtime.media.consecutive_skips < MAX_CONSECUTIVE_SKIPS
            && (self.runtime.media.queue.remaining_after_current() > 0
                || (self.runtime.media.queue.repeat == RepeatMode::All
                    && self.runtime.media.queue.items().len() > 1))
        {
            self.runtime.media.consecutive_skips += 1;
            self.runtime.media.status_banner = Some("Skipping to next…".to_owned());
            self.runtime.media.status_is_error = false;
            self.advance_next(false);
            return;
        }

        self.stop_failed_recovery(reason);
    }

    pub(super) fn advance_next(&mut self, from_end: bool) {
        if !crate::media::ytdlp::is_ytdlp_ready() {
            return;
        }
        if from_end && self.runtime.media.sleep_end_of_track {
            self.runtime.media.sleep_end_of_track = false;
            crate::media::ytdlp::cancel_preloads_except("");
            self.local_player.stop();
            self.runtime.media.snapshot.is_playing = false;
            self.runtime.media.snapshot.is_loading = false;
            self.runtime.media.status_banner = Some("Sleep timer ended playback".to_owned());
            self.runtime.media.status_is_error = false;
            self.sync_media_spin_timer();
            return;
        }
        if let Some(tr) = self.runtime.media.queue.advance(from_end).cloned() {
            self.play_track(tr);
            self.maybe_preload_next_and_radio();
        } else if self.runtime.media.snapshot.source == TrackSource::YouTube
            && let Some(cur_ref) = self.runtime.media.current_track_ref.clone()
        {
            self.runtime.media.status_banner = Some("Loading Radio Mix…".to_owned());
            self.runtime.media.status_is_error = false;
            self.spawn_radio_fetch(cur_ref, true);
        } else {
            self.runtime.media.snapshot.is_playing = false;
            self.runtime.media.snapshot.is_loading = false;
            self.sync_media_spin_timer();
        }
    }

    pub(super) fn drain_media_events(&mut self) -> bool {
        let mut dirty = false;

        // 1. Drain Media Foundation native player events (`MediaEnded` / `MediaFailed`).
        for bev in self.local_player.drain_events() {
            if self.media_suspended.is_some() {
                if matches!(bev, MediaBackendEvent::Failed(_) | MediaBackendEvent::Ended) {
                    self.media_reopen_on_play = true;
                }
                continue;
            }
            if !self.runtime.media.local_active
                || self.runtime.media.resolving_track
                || self.runtime.media.pending_retry.is_some()
            {
                continue;
            }
            match bev {
                MediaBackendEvent::SeekCompleted => {
                    self.local_player.confirm_resume_seek();
                    if let Some(seek) = self.media_seek.as_mut() {
                        seek.confirmed = true;
                    }
                    let (bar, popup) = self.sync_local_player_snapshot();
                    dirty |= bar || popup;
                }
                MediaBackendEvent::StateChanged => {
                    dirty |= self.sync_local_player_snapshot().0;
                }
                MediaBackendEvent::Ended if !self.media_user_paused => {
                    tracing::info!("MediaFoundation track ended; advancing queue");
                    self.advance_next(true);
                    dirty = true;
                }
                MediaBackendEvent::Ended => {
                    self.media_reopen_on_play = true;
                }
                MediaBackendEvent::Failed(failure) => {
                    let proxy_failure = self
                        .media_loopback_route
                        .as_deref()
                        .and_then(crate::media::stream_proxy::take_playback_failure);
                    self.handle_stream_failure(failure, proxy_failure);
                    dirty = true;
                }
            }
        }

        // 2. Drain background worker events.
        while let Ok(ev) = self.media_rx.try_recv() {
            match ev {
                MediaAsyncEvent::Snapshot(sampled_at, ServiceOutcome::Success(snap)) => {
                    if self
                        .media_last_smtc_sample
                        .is_some_and(|last| sampled_at < last)
                    {
                        continue;
                    }
                    self.media_last_smtc_sample = Some(sampled_at);
                    if self.media_handoff.is_none()
                        && !snap.is_playing
                        && self.restore_internal_controls()
                    {
                        dirty = true;
                        continue;
                    }
                    let smtc_key = format!("{}::{}", snap.app_id, snap.title);
                    if let Some(ref dis) = self.runtime.media.dismissed_smtc_key {
                        if dis == &smtc_key && !snap.is_playing {
                            continue;
                        }
                        if dis != &smtc_key || snap.is_playing {
                            self.runtime.media.dismissed_smtc_key = None;
                        }
                    }
                    if crate::runtime::should_apply_smtc_update_for(
                        self.runtime.media.local_active,
                        snap.is_playing,
                        &snap.app_id,
                    ) {
                        if self.runtime.media.local_active
                            && snap.is_playing
                            && !self.suspend_internal_for_external()
                        {
                            continue;
                        }
                        let prev_thumb = self.runtime.media.snapshot.thumb_bytes.take();
                        let same_track = snap.app_id == self.runtime.media.snapshot.app_id
                            && snap.title == self.runtime.media.snapshot.title;
                        let need_thumb = snap.has_session
                            && snap.has_art
                            && !snap.title.is_empty()
                            && (!same_track || prev_thumb.is_none());
                        let thumb_app = if need_thumb {
                            Some(snap.app_id.clone())
                        } else {
                            None
                        };
                        let thumb_key = if need_thumb {
                            Some(format!("{}:{}", snap.app_id, snap.title))
                        } else {
                            None
                        };
                        if self.runtime.media.snapshot.smtc_session != snap.smtc_session {
                            self.revoke_external_commands();
                        }
                        self.runtime.media.snapshot = snap;
                        if same_track {
                            self.runtime.media.snapshot.thumb_bytes = prev_thumb;
                        } else {
                            self.runtime.media.ambient_color = None;
                            self.runtime.media.last_smtc_thumb_key = None;
                        }
                        if let (Some(app_id), Some(key)) = (thumb_app, thumb_key)
                            && (self.runtime.media.snapshot.thumb_bytes.is_none()
                                || self.runtime.media.last_smtc_thumb_key.as_deref()
                                    != Some(key.as_str()))
                        {
                            // Do NOT set `last_smtc_thumb_key` here — only commit it once bytes
                            // arrive in `MediaAsyncEvent::SmtcThumb`, so late browser thumbnails retry.
                            let tx = self.media_tx.clone();
                            let hwnd_raw = self.bar_hwnd.0 as isize;
                            let _ = self.bg_pool.spawn(move || {
                                let _apt = ApartmentGuard::init_mta("smtc-thumb").ok();
                                let mut fetched = read_smtc_thumbnail_bytes(Some(app_id.as_str()));
                                if fetched.is_none() {
                                    // Browsers often expose track title slightly before artwork stream is ready.
                                    std::thread::sleep(std::time::Duration::from_millis(280));
                                    fetched = read_smtc_thumbnail_bytes(Some(app_id.as_str()));
                                }
                                if let Some(bytes) = fetched {
                                    let ambient = crate::media::art::extract_dominant_color(&bytes);
                                    let _ = tx.try_send(MediaAsyncEvent::SmtcThumb {
                                        key,
                                        bytes: std::sync::Arc::from(bytes),
                                        ambient,
                                    });
                                    unsafe {
                                        let _ = PostMessageW(
                                            Some(HWND(hwnd_raw as *mut _)),
                                            WM_APP_MEDIA_UPDATE,
                                            WPARAM(0),
                                            LPARAM(0),
                                        );
                                    }
                                }
                            });
                        }
                        self.sync_media_spin_timer();
                        dirty = true;
                    }
                }
                MediaAsyncEvent::Snapshot(sampled_at, other) => {
                    if self
                        .media_last_smtc_sample
                        .is_some_and(|last| sampled_at < last)
                    {
                        continue;
                    }
                    self.media_last_smtc_sample = Some(sampled_at);
                    if !self.runtime.media.local_active {
                        self.runtime.media.snapshot.error_message = Some(other.user_message());
                        dirty = true;
                    }
                }
                MediaAsyncEvent::LocalLibrary(tracks) => {
                    self.runtime.media.local_scanning = false;
                    self.runtime.media.local_tracks = tracks;
                    if !self.runtime.media.search_query.trim().is_empty() {
                        self.refresh_local_search_preview();
                    }
                    dirty = true;
                }
                MediaAsyncEvent::SearchSuggestions { token, items } => {
                    if !self.media_suggest_req.is_fresh(token)
                        || self.runtime.media.search_query.trim().chars().count() < 2
                        || self.runtime.media.online_searching
                        || !self.runtime.media.online_results.is_empty()
                    {
                        continue;
                    }
                    self.runtime.media.search_suggestions = items;
                    self.runtime.media.suggest_selected = None;
                    dirty = true;
                }
                MediaAsyncEvent::OnlineSearch {
                    token,
                    query,
                    outcome,
                } => {
                    if !self.media_search_req.is_fresh(token)
                        || query != self.runtime.media.search_query
                    {
                        continue;
                    }
                    self.runtime.media.online_searching = false;
                    match outcome {
                        ServiceOutcome::Success(tracks) => {
                            tracing::info!(count = tracks.len(), "yt-dlp online search finished");
                            let thumb_urls: Vec<String> =
                                tracks.iter().take(5).map(|t| t.thumb_url.clone()).collect();
                            if tracks.is_empty() {
                                self.runtime.media.online_status =
                                    Some("No online YouTube results found.".to_owned());
                            } else {
                                self.runtime.media.online_status = None;
                            }
                            self.runtime.media.online_results = tracks;
                            self.spawn_thumbs_fetch(thumb_urls, None);
                        }
                        ServiceOutcome::Cancelled => {
                            self.runtime.media.online_status = None;
                        }
                        other => {
                            tracing::warn!(error = %other.user_message(), "yt-dlp online search failed");
                            self.runtime.media.online_results.clear();
                            self.runtime.media.online_status = Some(other.user_message());
                        }
                    }
                    self.sync_media_spin_timer();
                    dirty = true;
                }
                MediaAsyncEvent::OnlineStream {
                    token,
                    play_gen,
                    tier,
                    track,
                    resume_pos_sec,
                    proxy_failure,
                    loopback_route,
                    outcome,
                } => {
                    if !self.media_stream_req.is_fresh(token)
                        || play_gen != self.runtime.media.play_gen
                    {
                        continue;
                    }
                    self.runtime.media.resolving_track = false;
                    if self
                        .media_recovery_deadline
                        .is_some_and(|at| Instant::now() >= at)
                    {
                        self.stop_failed_recovery(
                            "Recovery timed out. Press Play to reconnect.".to_owned(),
                        );
                        dirty = true;
                        continue;
                    }
                    match outcome {
                        ServiceOutcome::Success((res, source)) => {
                            match self.local_player.play_opened_source(
                                &track,
                                &source,
                                resume_pos_sec,
                            ) {
                                ServiceOutcome::Success(()) => {
                                    // Sticky preferred tier: remember whichever format opened cleanly!
                                    self.runtime.media.preferred_tier = tier;
                                    self.media_stream_expiry =
                                        crate::media::ytdlp::signed_stream_expiry(&res.stream_url);
                                    self.media_reopen_on_play = false;
                                    self.media_loopback_route = loopback_route;
                                    tracing::info!(title = %track.title, tier, resume_pos_sec, "YouTube stream started");
                                    let mut full_track = track.clone();
                                    if !res.thumb_url.is_empty() && full_track.thumb_url.is_empty()
                                    {
                                        full_track.thumb_url = res.thumb_url.clone();
                                    }
                                    if res.duration_sec > 0.0 && full_track.duration_sec <= 0.0 {
                                        full_track.duration_sec = res.duration_sec;
                                    }
                                    let cached_bytes = self
                                        .runtime
                                        .media
                                        .result_thumbs
                                        .get(&full_track.thumb_url)
                                        .cloned()
                                        .or_else(|| {
                                            (self.runtime.media.snapshot.title == full_track.title)
                                                .then(|| {
                                                    self.runtime.media.snapshot.thumb_bytes.clone()
                                                })
                                                .flatten()
                                        });
                                    if let Some(ref b) = cached_bytes {
                                        let dom = crate::media::art::extract_dominant_color(b);
                                        self.runtime.media.ambient_color = dom;
                                        self.runtime.media.anim.ambient_target = dom;
                                    }
                                    self.media_internal_track = Some(full_track.clone());
                                    self.runtime.media.local_active = true;
                                    self.runtime.media.current_track_ref =
                                        Some(full_track.reference.clone());
                                    self.runtime.media.status_is_error = false;
                                    self.runtime.media.stream_ok_since = Some(Instant::now());
                                    self.runtime.media.last_pos_change_at = Some(Instant::now());
                                    self.runtime.media.last_good_pos_sec = resume_pos_sec;
                                    self.runtime.media.snapshot = MediaSnapshot {
                                        has_session: true,
                                        app_id: "winbar.youtube".to_owned(),
                                        app_name: "YouTube".to_owned(),
                                        source: TrackSource::YouTube,
                                        title: full_track.title.clone(),
                                        artist: full_track.artist.clone(),
                                        is_playing: !self.local_player.resume_seek_pending(),
                                        is_loading: true,
                                        position_sec: resume_pos_sec,
                                        duration_sec: full_track.duration_sec,
                                        has_art: cached_bytes.is_some(),
                                        thumb_bytes: cached_bytes,
                                        ..Default::default()
                                    };
                                    if resume_pos_sec <= 0.0 {
                                        self.record_track_history(&full_track);
                                    }
                                    if !full_track.thumb_url.is_empty()
                                        && self.runtime.media.snapshot.thumb_bytes.is_none()
                                    {
                                        self.spawn_thumbs_fetch(
                                            vec![full_track.thumb_url.clone()],
                                            Some(play_gen),
                                        );
                                    }
                                    self.maybe_preload_next_and_radio();
                                    self.sync_media_spin_timer();
                                }
                                err => {
                                    tracing::warn!(error = %err.user_message(), "MediaPlayer failed to play opened stream");
                                    crate::media::ytdlp::request_compatibility_repair(
                                        &err.user_message(),
                                    );
                                    self.handle_stream_failure(
                                        NativePlaybackFailure::from_outcome(&err),
                                        proxy_failure,
                                    );
                                }
                            }
                        }
                        other => {
                            tracing::warn!(error = %other.user_message(), "YouTube stream open failed");
                            crate::media::ytdlp::request_compatibility_repair(
                                &other.user_message(),
                            );
                            if crate::media::ytdlp::is_ytdlp_ready() {
                                self.handle_stream_failure(
                                    NativePlaybackFailure::from_outcome(&other),
                                    proxy_failure,
                                );
                            }
                        }
                    }
                    dirty = true;
                }
                MediaAsyncEvent::ThumbBytes {
                    url,
                    bytes,
                    ambient,
                    for_current_gen,
                } => {
                    let mode = self.effective_motion_mode();
                    self.runtime.media.anim.start_thumb_fade(url.clone(), mode);
                    self.runtime
                        .media
                        .result_thumbs
                        .insert(url.clone(), bytes.clone());
                    if for_current_gen == Some(self.runtime.media.play_gen)
                        && self.runtime.media.local_active
                    {
                        self.runtime.media.snapshot.thumb_bytes = Some(bytes);
                        self.runtime.media.snapshot.has_art = true;
                        if ambient.is_some() {
                            self.runtime.media.ambient_color = ambient;
                            self.runtime.media.anim.ambient_target = ambient;
                        }
                    }
                    self.sync_media_spin_timer();
                    dirty = true;
                }
                MediaAsyncEvent::SmtcThumb {
                    key,
                    bytes,
                    ambient,
                } => {
                    let expected_key = format!(
                        "{}:{}",
                        self.runtime.media.snapshot.app_id, self.runtime.media.snapshot.title
                    );
                    if !self.runtime.media.local_active && key == expected_key {
                        self.runtime.media.last_smtc_thumb_key = Some(key);
                        self.runtime.media.snapshot.thumb_bytes = Some(bytes);
                        self.runtime.media.snapshot.has_art = true;
                        self.runtime.media.ambient_color = ambient;
                        self.runtime.media.anim.ambient_target = ambient;
                        self.sync_media_spin_timer();
                        dirty = true;
                    }
                }
                MediaAsyncEvent::OutputDevice(name) => {
                    self.runtime.media.output_device_name = name;
                    if self.runtime.media.more_menu_open {
                        dirty = true;
                    }
                }
            }
        }
        dirty |= self.finish_radio_request();
        self.finish_internal_handoff() || dirty
    }

    pub(super) fn invalidate_media_search(&mut self) {
        self.media_search_req.cancel_all();
        self.media_search_cancel
            .store(true, std::sync::atomic::Ordering::Release);
        self.media_suggest_req.cancel_all();
        self.runtime.media.online_searching = false;
        self.runtime.media.online_results.clear();
        self.runtime.media.online_status = None;
        self.runtime.media.search_suggestions.clear();
        self.runtime.media.suggest_selected = None;
        self.sync_media_spin_timer();
    }

    pub(super) fn spawn_online_search(&mut self, query: String) {
        if !crate::media::ytdlp::is_ytdlp_ready() {
            return;
        }
        self.invalidate_media_search();
        if query.trim().is_empty() {
            self.runtime.media.search_local_hits.clear();
            return;
        }
        self.media_search_cancel = Default::default();
        let cancel = self.media_search_cancel.clone();
        self.refresh_local_search_preview();
        let token = self.media_search_req.begin();
        tracing::info!("yt-dlp online search started");
        self.runtime.media.online_searching = true;
        self.runtime.media.online_status = None;
        self.sync_media_spin_timer();
        let tx = self.media_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        if let Err(err) = thread::Builder::new()
            .name("winbar-v3-ytdlp-search".to_owned())
            .spawn(move || {
                let outcome = crate::media::ytdlp::search_youtube_cancellable(&query, 6, &cancel);
                if cancel.load(std::sync::atomic::Ordering::Acquire) {
                    return;
                }
                if tx
                    .send(MediaAsyncEvent::OnlineSearch {
                        token,
                        query,
                        outcome,
                    })
                    .is_err()
                {
                    return;
                }
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_MEDIA_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            })
        {
            tracing::warn!(error = %err, "Failed to spawn yt-dlp search");
            self.runtime.media.online_searching = false;
            self.runtime.media.online_status = Some("Could not start online search.".to_owned());
            self.sync_media_spin_timer();
        }
    }

    fn revoke_external_commands(&mut self) {
        self.media_external_cancel
            .store(true, std::sync::atomic::Ordering::Release);
        self.media_external_cancel = Default::default();
    }

    pub(super) fn cancel_media_commands(&mut self) {
        self.invalidate_media_search();
        self.cancel_radio_request();
        self.revoke_external_commands();
        if let Some(handoff) = self.media_handoff.take() {
            handoff
                .cancel
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }

    fn send_external_command(&mut self, command: ExternalCommand) {
        if self.media_handoff.is_some() {
            return;
        }
        let Some(session) = self.runtime.media.snapshot.smtc_session.clone() else {
            return;
        };
        let cancel = self.media_external_cancel.clone();
        let tx = self.media_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let _ = self.bg_pool.spawn(move || {
            let _apt = ApartmentGuard::init_mta("smtc-command").ok();
            if cancel.load(std::sync::atomic::Ordering::Acquire) {
                return;
            }
            let _ = command_external(&session, command);
            let sampled_at = Instant::now();
            let snap = query_smtc_snapshot_for(None);
            if !cancel.load(std::sync::atomic::Ordering::Acquire)
                && tx
                    .try_send(MediaAsyncEvent::Snapshot(sampled_at, snap))
                    .is_ok()
            {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_MEDIA_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        });
    }

    fn begin_internal_handoff(&mut self, track: crate::media::TrackInfo, session: ExternalSession) {
        self.revoke_external_commands();
        self.cancel_radio_request();
        let handoff = InternalHandoff {
            track,
            cancel: Default::default(),
            result: Default::default(),
        };
        let cancel = handoff.cancel.clone();
        let result = handoff.result.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        if self.bg_pool.spawn(move || {
            let _apt = ApartmentGuard::init_mta("smtc-handoff").ok();
            let paused = crate::media::smtc::pause_for_internal_playback(&session, &cancel);
            *result.lock().unwrap_or_else(|error| error.into_inner()) =
                Some((Instant::now(), paused));
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_APP_MEDIA_UPDATE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }) {
            self.media_handoff = Some(handoff);
            self.runtime.media.status_banner = Some("Pausing external media…".to_owned());
            self.runtime.media.status_is_error = false;
        } else {
            self.runtime.media.status_banner =
                Some("Could not start the playback handoff.".to_owned());
            self.runtime.media.status_is_error = true;
        }
    }

    fn finish_internal_handoff(&mut self) -> bool {
        let Some(handoff) = self.media_handoff.as_ref() else {
            return false;
        };
        let Some((checked_at, result)) = handoff
            .result
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        else {
            return false;
        };
        let Some(handoff) = self.media_handoff.take() else {
            return false;
        };
        let newer_external_playback = self
            .media_last_smtc_sample
            .is_some_and(|at| at > checked_at)
            && self.runtime.media.snapshot.is_playing;
        match result {
            Ok(()) if !newer_external_playback => {
                self.media_last_smtc_sample = Some(
                    self.media_last_smtc_sample
                        .map_or(checked_at, |at| at.max(checked_at)),
                );
                self.play_track_now(handoff.track);
            }
            outcome => {
                let error = outcome.err().unwrap_or_else(|| {
                    "External audio started again. Pause it before starting Music.".to_owned()
                });
                self.runtime.media.status_banner = Some(error);
                self.runtime.media.status_is_error = true;
                self.spawn_smtc_refresh();
            }
        }
        true
    }

    pub(super) fn play_track(&mut self, tr: crate::media::TrackInfo) {
        if !crate::media::ytdlp::is_ytdlp_ready() {
            return;
        }
        if let Some(handoff) = self.media_handoff.as_mut() {
            handoff.track = tr;
            return;
        }
        if !self.runtime.media.local_active && self.runtime.media.snapshot.is_playing {
            if let Some(session) = self.runtime.media.snapshot.smtc_session.clone() {
                self.begin_internal_handoff(tr, session);
            } else {
                self.runtime.media.status_banner =
                    Some("Pause external audio before starting Music.".to_owned());
                self.runtime.media.status_is_error = true;
            }
            return;
        }
        self.media_last_smtc_sample = Some(Instant::now());
        self.play_track_now(tr);
    }

    fn play_track_now(&mut self, tr: crate::media::TrackInfo) {
        self.media_seek = None;
        self.runtime.media.seek_preview_sec = None;
        self.revoke_external_commands();
        self.media_suspended = None;
        self.media_internal_track = Some(tr.clone());
        self.media_user_paused = false;
        self.media_reopen_on_play = false;
        self.media_retained_resume = false;
        self.media_refresh_attempted = false;
        self.media_stream_expiry = None;
        self.media_loopback_route = None;
        self.media_recovery_deadline = None;
        self.media_recovery_progress_since = None;
        crate::media::ytdlp::cancel_preloads_except(&tr.reference);
        self.media_playback_started_at = None;
        let mode = self.effective_motion_mode();
        let prev_key = self.runtime.media.current_track_ref.clone();
        self.runtime.media.play_gen = self.runtime.media.play_gen.wrapping_add(1);
        self.runtime.media.pending_retry = None;
        self.runtime.media.retry_count = 0;
        self.cancel_radio_request();
        self.runtime.media.resume_pos_sec = 0.0;
        // CRITICAL FIX: always clear `stream_ok_since` on new track so startup failures never
        // trigger 2 wasted mid-song retries before falling back to the alternate format tier!
        self.runtime.media.stream_ok_since = None;
        self.runtime.media.last_good_pos_sec = 0.0;
        self.runtime.media.buffered_ratio = 0.0;
        self.runtime.media.next_ready_cached = false;
        self.runtime.media.status_banner = None;
        self.runtime.media.status_is_error = false;
        self.runtime.media.more_menu_open = false;
        self.runtime.media.ambient_color = None;
        self.runtime.media.anim.ambient_target = None;
        self.runtime
            .media
            .anim
            .on_track_changed(&tr.reference, prev_key, mode);
        self.runtime.media.current_track_ref = Some(tr.reference.clone());

        if tr.source == TrackSource::YouTube {
            let play_gen = self.runtime.media.play_gen;
            let pref_tier = self.runtime.media.preferred_tier;
            self.play_online_track_ex(tr, play_gen, pref_tier, false, 0.0);
        } else {
            self.media_stream_cancel
                .store(true, std::sync::atomic::Ordering::Release);
            self.media_stream_req.cancel_all();
            self.runtime.media.resolving_track = false;
            self.play_local_track(tr);
        }
    }

    fn play_online_track_ex(
        &mut self,
        tr: crate::media::TrackInfo,
        play_gen: u64,
        tier: u8,
        force_refresh: bool,
        resume_pos_sec: f64,
    ) {
        if !crate::media::ytdlp::is_ytdlp_ready() {
            return;
        }
        self.media_seek = None;
        self.runtime.media.seek_preview_sec = None;
        self.media_attempt_tier = tier;
        self.media_stream_expiry = None;
        self.media_loopback_route = None;
        self.runtime.media.last_good_pos_sec = resume_pos_sec;
        let recovery_deadline = self.media_recovery_deadline;
        self.runtime.media.resume_pos_sec = resume_pos_sec;
        self.media_stream_cancel
            .store(true, std::sync::atomic::Ordering::Release);
        self.media_stream_cancel = Default::default();
        let cancel = self.media_stream_cancel.clone();
        self.media_playback_started_at = Some(Instant::now());
        let token = self.media_stream_req.begin();
        self.local_player.detach_source();
        self.runtime.media.resolving_track = true;
        self.runtime.media.local_active = true;
        let reconnecting = resume_pos_sec > 0.0 || self.runtime.media.retry_count > 0;
        if reconnecting
            && self.runtime.media.snapshot.source == TrackSource::YouTube
            && self.runtime.media.snapshot.has_session
        {
            self.runtime.media.snapshot.is_playing = false;
            self.runtime.media.snapshot.is_loading = true;
            self.runtime.media.snapshot.position_sec = resume_pos_sec;
        } else {
            let mode = self.effective_motion_mode();
            self.runtime.media.active_tab = MediaTab::Player;
            self.runtime.media.anim.on_tab_changed(0, mode);
            let cached_bytes = self.runtime.media.result_thumbs.get(&tr.thumb_url).cloned();
            self.runtime.media.snapshot = MediaSnapshot {
                has_session: true,
                app_id: "winbar.youtube".to_owned(),
                app_name: "YouTube".to_owned(),
                source: TrackSource::YouTube,
                title: tr.title.clone(),
                artist: tr.artist.clone(),
                is_playing: false,
                is_loading: true,
                position_sec: resume_pos_sec,
                duration_sec: tr.duration_sec,
                has_art: cached_bytes.is_some(),
                thumb_bytes: cached_bytes,
                ..Default::default()
            };
        }
        self.sync_media_spin_timer();
        let tx = self.media_tx.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        let url = tr.reference.clone();
        tracing::info!(title = %tr.title, tier, force_refresh, "yt-dlp stream resolve+open started");
        if let Err(err) = thread::Builder::new()
            .name("winbar-v3-ytdlp-stream".to_owned())
            .spawn(move || {
                let mut proxy_failure = None;
                let mut loopback_route = None;
                let outcome = (|| {
                    if !force_refresh
                        && let Some((res, route, source)) =
                            crate::media::ytdlp::claim_prepared_source(
                                &url,
                                tier,
                                std::time::Duration::from_millis(250),
                            )
                        && crate::media::stream_proxy::claim_prepared_stream(&route, &res)
                    {
                        loopback_route = Some(route);
                        return ServiceOutcome::Success((res, source));
                    }
                    match crate::media::ytdlp::resolve_audio_stream_before(
                        &url,
                        tier,
                        force_refresh,
                        &cancel,
                        recovery_deadline,
                    ) {
                        ServiceOutcome::Success(res) => {
                            if cancel.load(std::sync::atomic::Ordering::Acquire) {
                                return ServiceOutcome::Cancelled;
                            }
                            if let Some((route, source)) =
                                crate::media::ytdlp::take_prepared_source(&url, tier, &res)
                                && crate::media::stream_proxy::claim_prepared_stream(&route, &res)
                            {
                                loopback_route = Some(route);
                                return ServiceOutcome::Success((res, source));
                            }
                            let open_started = Instant::now();
                            let buffered = crate::media::stream_proxy::is_head_cached(&url);
                            // Prefer local WinHTTP range-cache proxy (forwards exact yt_dlp headers,
                            // kills 0x80070005, and makes 5s->20s seeks < 1 ms on cached blocks!).
                            // Open immediately without blocking on a full 256 KB head block; the proxy
                            // serves Range reads on demand and prefetches 768 KB ahead while playing.
                            let target_url =
                                crate::media::stream_proxy::register_stream(&url, &res)
                                    .unwrap_or_else(|| res.stream_url.clone());
                            match MediaFoundationPlayer::open_stream_source_before(
                                &target_url,
                                &cancel,
                                recovery_deadline,
                            ) {
                                ServiceOutcome::Success(source) => {
                                    if target_url != res.stream_url {
                                        loopback_route = Some(target_url);
                                    }
                                    tracing::info!(
                                        buffered,
                                        elapsed_ms = open_started.elapsed().as_millis(),
                                        "YouTube media source opened"
                                    );
                                    ServiceOutcome::Success((res, source))
                                }
                                failure
                                    if target_url != res.stream_url
                                        && !cancel.load(std::sync::atomic::Ordering::Acquire) =>
                                {
                                    proxy_failure =
                                        crate::media::stream_proxy::take_playback_failure(
                                            &target_url,
                                        );
                                    if proxy_failure.is_some()
                                        || NativePlaybackFailure::from_outcome(&failure)
                                            .is_format_error()
                                    {
                                        return match failure {
                                            ServiceOutcome::Failure { code, message } => {
                                                ServiceOutcome::Failure { code, message }
                                            }
                                            ServiceOutcome::Timeout => ServiceOutcome::Timeout,
                                            ServiceOutcome::Cancelled => ServiceOutcome::Cancelled,
                                            other => {
                                                ServiceOutcome::Unavailable(other.user_message())
                                            }
                                        };
                                    }
                                    // Graceful fallback to direct HTTPS if loopback open fails.
                                    match MediaFoundationPlayer::open_stream_source_before(
                                        &res.stream_url,
                                        &cancel,
                                        recovery_deadline,
                                    ) {
                                        ServiceOutcome::Success(source) => {
                                            ServiceOutcome::Success((res, source))
                                        }
                                        ServiceOutcome::Unavailable(m) => {
                                            ServiceOutcome::Unavailable(m)
                                        }
                                        ServiceOutcome::Failure { code, message } => {
                                            ServiceOutcome::Failure { code, message }
                                        }
                                        ServiceOutcome::Timeout => ServiceOutcome::Timeout,
                                        ServiceOutcome::Cancelled => ServiceOutcome::Cancelled,
                                        other => ServiceOutcome::Failure {
                                            code: None,
                                            message: other.user_message(),
                                        },
                                    }
                                }
                                ServiceOutcome::Unavailable(m) => ServiceOutcome::Unavailable(m),
                                ServiceOutcome::Failure { code, message } => {
                                    ServiceOutcome::Failure { code, message }
                                }
                                ServiceOutcome::Timeout => ServiceOutcome::Timeout,
                                ServiceOutcome::Cancelled => ServiceOutcome::Cancelled,
                                other => ServiceOutcome::Failure {
                                    code: None,
                                    message: other.user_message(),
                                },
                            }
                        }
                        ServiceOutcome::Unavailable(m) => ServiceOutcome::Unavailable(m),
                        ServiceOutcome::Failure { code, message } => {
                            ServiceOutcome::Failure { code, message }
                        }
                        ServiceOutcome::Timeout => ServiceOutcome::Timeout,
                        ServiceOutcome::Cancelled => ServiceOutcome::Cancelled,
                        other => ServiceOutcome::Failure {
                            code: None,
                            message: other.user_message(),
                        },
                    }
                })();
                if cancel.load(std::sync::atomic::Ordering::Acquire) {
                    return;
                }
                let _ = tx.send(MediaAsyncEvent::OnlineStream {
                    token,
                    play_gen,
                    tier,
                    track: tr,
                    resume_pos_sec,
                    proxy_failure,
                    loopback_route,
                    outcome,
                });
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_MEDIA_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            })
        {
            tracing::warn!(error = %err, "Failed to spawn yt-dlp stream resolver");
            self.media_reopen_on_play = true;
            self.runtime.media.resolving_track = false;
            self.runtime.media.snapshot.is_loading = false;
            self.runtime.media.status_banner = Some("Could not start stream resolver.".to_owned());
            self.runtime.media.status_is_error = true;
        }
    }

    fn resume_internal_playback(&mut self, manual_retry: bool) {
        let Some(track) = self.media_internal_track.clone() else {
            return;
        };
        self.revoke_external_commands();
        self.media_user_paused = false;
        self.media_last_smtc_sample = Some(Instant::now());
        self.runtime.media.last_pos_change_at = Some(Instant::now());

        let reopen = manual_retry
            || self.media_reopen_on_play
            || self.stream_url_expired()
            || self.local_player.active_track().is_none();
        if !reopen {
            let outcome = self.local_player.resume();
            if outcome.is_ok() {
                self.media_retained_resume = track.source == TrackSource::YouTube;
                self.runtime.media.resume_pos_sec = self.runtime.media.snapshot.position_sec;
                self.runtime.media.snapshot.is_playing = true;
                self.runtime.media.status_banner = None;
                self.runtime.media.status_is_error = false;
                return;
            }
            tracing::warn!(failure = ?NativePlaybackFailure::from_outcome(&outcome), "Retained player could not resume");
            if track.source != TrackSource::YouTube {
                self.handle_stream_failure(NativePlaybackFailure::from_outcome(&outcome), None);
                return;
            }
        }
        if track.source != TrackSource::YouTube {
            return;
        }

        let position = self.runtime.media.snapshot.position_sec;
        self.cancel_internal_recovery();
        self.media_refresh_attempted = true;
        self.media_recovery_deadline = Some(Instant::now() + std::time::Duration::from_secs(30));
        self.media_retained_resume = false;
        self.runtime.media.retry_count = 0;
        self.runtime.media.status_banner = None;
        self.runtime.media.status_is_error = false;
        self.play_online_track_ex(
            track,
            self.runtime.media.play_gen,
            self.runtime.media.preferred_tier,
            true,
            position,
        );
    }

    fn restart_internal_from_beginning(&mut self) {
        let Some(track) = self.media_internal_track.clone() else {
            return;
        };
        self.cancel_internal_recovery();
        self.media_reopen_on_play = true;
        self.media_refresh_attempted = true;
        self.media_retained_resume = false;
        self.media_recovery_deadline = Some(Instant::now() + std::time::Duration::from_secs(30));
        self.runtime.media.retry_count = 0;
        self.runtime.media.resume_pos_sec = 0.0;
        self.runtime.media.last_good_pos_sec = 0.0;
        self.runtime.media.snapshot.position_sec = 0.0;
        self.runtime.media.snapshot.is_loading = true;
        self.runtime.media.snapshot.is_playing = false;
        self.play_online_track_ex(
            track,
            self.runtime.media.play_gen,
            self.runtime.media.preferred_tier,
            true,
            0.0,
        );
    }

    fn pause_internal_playback(&mut self) {
        let position = self.internal_checkpoint();
        let reopening = self.runtime.media.resolving_track
            || self.runtime.media.pending_retry.is_some()
            || self.local_player.resume_seek_pending()
            || self.media_seek.is_some();
        if self.local_player.active_track().is_some() {
            let outcome = self.local_player.pause();
            if !outcome.is_ok() {
                self.runtime.media.status_banner = Some(outcome.user_message());
                self.runtime.media.status_is_error = true;
                return;
            }
        }
        self.cancel_internal_recovery();
        self.media_user_paused = true;
        self.media_reopen_on_play |= reopening;
        self.media_retained_resume = false;
        self.runtime.media.resume_pos_sec = position;
        self.runtime.media.snapshot.position_sec = position;
        self.runtime.media.snapshot.is_playing = false;
        self.runtime.media.snapshot.is_loading = false;
        self.runtime.media.is_buffering = false;
        self.runtime.media.status_banner = None;
        self.runtime.media.status_is_error = false;
    }

    pub(super) fn tick_media_timers(&mut self) -> (bool, bool) {
        self.start_media_history_writer();
        let mut dirty = self.finish_radio_request();
        dirty |= self.finish_internal_handoff();
        if self
            .media_recovery_deadline
            .is_some_and(|at| Instant::now() >= at)
            && (self.runtime.media.resolving_track
                || self.runtime.media.pending_retry.is_some()
                || self.local_player.resume_seek_pending()
                || self.runtime.media.snapshot.is_loading)
        {
            self.stop_failed_recovery("Recovery timed out. Press Play to reconnect.".to_owned());
            dirty = true;
        }
        // Use the existing playback tick for the reconnect deadline.
        if self.runtime.media.local_active
            && !self.media_user_paused
            && let Some((due, tr, tier, force)) = self.runtime.media.pending_retry.clone()
            && Instant::now() >= due
        {
            self.runtime.media.pending_retry = None;
            let play_gen = self.runtime.media.play_gen;
            let resume = self.runtime.media.resume_pos_sec;
            self.play_online_track_ex(tr, play_gen, tier, force, resume);
            dirty = true;
        }

        // 2. Check sleep timer deadline.
        if let Some(dl) = self.runtime.media.sleep_deadline
            && Instant::now() >= dl
        {
            self.runtime.media.sleep_deadline = None;
            if self.runtime.media.local_active {
                self.pause_internal_playback();
            }
            self.runtime.media.status_banner = Some("Sleep timer paused playback".to_owned());
            self.runtime.media.status_is_error = false;
            self.sync_media_spin_timer();
            dirty = true;
        }

        let popup_open = self.popups.active_widget() == Some("media");
        let poll_interval =
            if popup_open || self.local_player.resume_seek_pending() || self.media_seek.is_some() {
                500
            } else {
                1500
            };
        if self.runtime.media.local_active
            && !self.runtime.media.resolving_track
            && self
                .media_last_poll
                .is_none_or(|last| last.elapsed().as_millis() >= poll_interval)
        {
            let (bar_dirty, popup_dirty) = self.sync_local_player_snapshot();
            return (dirty || bar_dirty, dirty || popup_dirty);
        }
        (dirty, dirty)
    }

    fn sync_local_player_snapshot(&mut self) -> (bool, bool) {
        if !self.runtime.media.local_active
            || self.runtime.media.resolving_track
            || self.runtime.media.pending_retry.is_some()
            || (self.media_user_paused && self.media_reopen_on_play)
        {
            return (false, false);
        }
        self.media_last_poll = Some(Instant::now());
        if self.local_player.resume_seek_pending() {
            match self.local_player.finish_resume_seek() {
                None => return (false, false),
                Some(ServiceOutcome::Success(())) => {
                    self.runtime.media.last_pos_change_at = Some(Instant::now());
                }
                Some(failure) => {
                    self.local_player.detach_source();
                    self.media_user_paused = true;
                    self.media_reopen_on_play = true;
                    self.handle_stream_failure(NativePlaybackFailure::from_outcome(&failure), None);
                    return (true, true);
                }
            }
        }
        let popup_open = self.popups.active_widget() == Some("media");
        let st = self.local_player.status();
        let is_playing = st.is_playing && !self.media_user_paused;
        let is_buffering = st.is_buffering && !self.media_user_paused;
        let previous = &self.runtime.media.snapshot;
        let previous_position = previous.position_sec;
        let mut bar_dirty =
            previous.is_playing != is_playing || previous.is_loading != is_buffering;
        let mut popup_dirty = popup_open
            && ((st.position_valid && (previous_position - st.position_sec).abs() >= 0.1)
                || (st.duration_sec > 0.0 && previous.duration_sec != st.duration_sec));
        if is_playing
            && st.position_sec > self.runtime.media.resume_pos_sec
            && let Some(started) = self.media_playback_started_at.take()
        {
            if self.runtime.media.status_banner.take().is_some() {
                bar_dirty = true;
            }
            tracing::info!(
                elapsed_ms = started.elapsed().as_millis(),
                position_sec = st.position_sec,
                "YouTube playback advancing"
            );
        }
        self.runtime.media.snapshot.is_playing = is_playing;
        self.runtime.media.snapshot.is_loading = is_buffering;
        self.runtime.media.is_buffering = is_buffering;
        if let Some(seek) = self.media_seek.as_ref() {
            let tolerance = 1.0 + self.local_player.playback_rate() * 0.5;
            if seek.confirmed
                && st.position_valid
                && (st.position_sec - seek.target).abs() <= tolerance
            {
                let next = self.media_seek.take().and_then(|seek| seek.next);
                self.runtime.media.snapshot.position_sec = st.position_sec;
                self.runtime.media.last_good_pos_sec = st.position_sec;
                self.runtime.media.resume_pos_sec = st.position_sec;
                self.runtime.media.last_pos_change_at = Some(Instant::now());
                if let Some(next) = next {
                    self.request_media_seek(next);
                }
                popup_dirty = true;
            } else if Instant::now() >= seek.deadline {
                self.media_seek = None;
                self.runtime.media.status_banner =
                    Some("The player could not confirm the seek.".to_owned());
                self.runtime.media.status_is_error = true;
                return (true, true);
            }
        } else if st.position_valid && (st.position_sec > 0.0 || previous_position == 0.0) {
            self.runtime.media.snapshot.position_sec = st.position_sec;
        }
        if st.duration_sec > 0.0 {
            self.runtime.media.snapshot.duration_sec = st.duration_sec;
        }
        if popup_open
            && let Some(ref cur_ref) = self.runtime.media.current_track_ref
            && self.runtime.media.snapshot.source == TrackSource::YouTube
        {
            let buffered = crate::media::stream_proxy::buffered_ratio(cur_ref);
            popup_dirty |= (self.runtime.media.buffered_ratio - buffered).abs() > 0.005;
            self.runtime.media.buffered_ratio = buffered;
        }

        // Track forward progress to reset consecutive skips & drive byte-aware stall watchdog.
        let advanced = st.position_sec - self.runtime.media.last_good_pos_sec > 0.25;
        if self.media_seek.is_none()
            && st.position_valid
            && st.position_sec > 0.0
            && (st.position_sec - self.runtime.media.last_good_pos_sec).abs() > 0.25
        {
            self.runtime.media.last_good_pos_sec = st.position_sec;
            self.runtime.media.last_pos_change_at = Some(Instant::now());
            if is_playing && advanced {
                self.media_retained_resume = false;
                if st.position_sec > 1.5 {
                    self.runtime.media.consecutive_skips = 0;
                }
                let stable = self
                    .media_recovery_progress_since
                    .get_or_insert_with(Instant::now);
                if stable.elapsed().as_secs() >= 8 {
                    self.runtime.media.retry_count = 0;
                    self.media_refresh_attempted = false;
                    self.media_recovery_deadline = None;
                }
            }
        } else if !is_playing
            || self
                .runtime
                .media
                .last_pos_change_at
                .is_some_and(|at| at.elapsed().as_secs() >= 3)
        {
            self.media_recovery_progress_since = None;
        }
        // Explicit track/queue changes can prefetch immediately. This tick only retries
        // failures and allows radio to start once playback has stabilized.
        let prefetch_interval = if self.runtime.media.next_ready_cached
            && (self.runtime.media.radio_fetching
                || self.runtime.media.queue.remaining_after_current() > RADIO_PREFETCH_THRESHOLD)
        {
            15
        } else {
            3
        };
        if self
            .media_last_prefetch_check
            .is_none_or(|last| last.elapsed().as_secs() >= prefetch_interval)
        {
            let ready = self.runtime.media.next_ready_cached;
            self.maybe_preload_next_and_radio();
            popup_dirty |= popup_open && ready != self.runtime.media.next_ready_cached;
        }

        let should_check_wd = self
            .media_last_watchdog_check
            .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(2));
        if should_check_wd {
            self.media_last_watchdog_check = Some(Instant::now());
            if self.media_seek.is_none()
                && (is_playing || is_buffering)
                && self.runtime.media.snapshot.source == TrackSource::YouTube
                && let Some(last_change) = self.runtime.media.last_pos_change_at
            {
                let stalled_for = last_change.elapsed().as_secs_f64();
                let recent_active_bytes = self
                    .media_loopback_route
                    .as_deref()
                    .and_then(crate::media::stream_proxy::playback_byte_activity)
                    .is_some_and(|at| at > last_change && at.elapsed().as_secs_f64() < 4.0);
                let limit = if recent_active_bytes {
                    STALL_TIMEOUT_SEC + 10.0
                } else if self.media_loopback_route.is_none() && is_buffering {
                    STALL_TIMEOUT_SEC + 6.0
                } else {
                    STALL_TIMEOUT_SEC
                };
                if stalled_for >= limit {
                    let proxy_failure = self
                        .media_loopback_route
                        .as_deref()
                        .and_then(crate::media::stream_proxy::take_playback_failure);
                    self.handle_stream_failure(
                        NativePlaybackFailure {
                            category: None,
                            code: None,
                            message: if is_buffering {
                                "Audio buffering timed out."
                            } else {
                                "Audio playback stalled."
                            }
                            .to_owned(),
                        },
                        proxy_failure,
                    );
                    bar_dirty = true;
                }
            }
        }
        self.sync_media_spin_timer();
        (bar_dirty, popup_dirty || bar_dirty)
    }

    pub(super) fn render_media_popup(&mut self) -> Result<()> {
        use crate::media::ytdlp::{SetupStatus, setup_status};
        let setup = setup_status();
        let ready = matches!(&setup, SetupStatus::Ready(_));
        let animate = self.effective_motion_mode() != crate::render::anim::MotionMode::Reduced;
        let animate = animate && !matches!(&setup, SetupStatus::Failed(_));
        if ready
            && self
                .media_setup_presented
                .as_ref()
                .is_some_and(|last| !matches!(last, SetupStatus::Ready(_)))
        {
            self.runtime.media.anim.tab_content_t = if animate { 0.0 } else { 1.0 };
            self.media_hovered = None;
            self.prepare_media_popup_resources();
        }
        if !ready {
            self.runtime.media.search_focused = false;
        }
        let (_, target_h) = self.popup_dimensions_for("media");
        let pop_radius_dip = Self::popup_corner_radius(self.runtime.config().corner_style);
        let scale = self.dpi.max(96) as f32 / 96.0;
        let Some(host) = self.popup_host.as_mut() else {
            return Ok(());
        };
        if (target_h - self.popup_h_dip).abs() > 0.5 {
            self.popup_h_dip = target_h;
            let w_px = (self.popup_w_dip * scale).round().max(1.0) as i32;
            let h_px = (self.popup_h_dip * scale).round().max(1.0) as i32;
            if let Some(ph) = self.popup_hwnd {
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
                            | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
                    );
                }
            }
            host.resize(w_px as u32, h_px as u32, pop_radius_dip * scale)?;
        }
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
        let hovered = self.media_hovered;
        let reactive_tint = cfg.reactive_media_tint;
        let saved_amb = self.runtime.media.ambient_color;
        if !reactive_tint {
            self.runtime.media.ambient_color = None;
        }
        let state = &self.runtime.media;
        let text = &mut self.text;
        let popup_hwnd = self.popup_hwnd;
        let mon_bounds = self.monitor_bounds;
        let mut new_hits = Vec::new();
        let res = host.draw_content(dpi, |dc, _, _| {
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
            new_hits = if ready {
                draw_media_popup(dc, &factory, text, lw, lh, state, hovered, &tok)?
            } else {
                crate::media::render::draw_music_setup(
                    dc, &factory, text, lw, &setup, hovered, &tok, animate,
                )?
            };
            Self::draw_popup_rim(dc, lw, lh, pop_radius_dip, &tok)?;
            Ok(())
        });
        self.runtime.media.ambient_color = saved_amb;
        res?;
        self.media_hits = new_hits;
        self.media_setup_presented = Some(setup);
        self.sync_media_edit();
        self.sync_media_spin_timer();
        Ok(())
    }

    pub(super) fn play_local_track(&mut self, tr: crate::media::TrackInfo) {
        if !crate::media::ytdlp::is_ytdlp_ready() {
            return;
        }
        match self.local_player.load_and_play(&tr) {
            ServiceOutcome::Success(()) => {
                self.runtime.media.local_active = true;
                self.runtime.media.current_track_ref = Some(tr.reference.clone());
                self.runtime.media.status_banner = None;
                self.runtime.media.status_is_error = false;
                self.runtime.media.snapshot = MediaSnapshot {
                    has_session: true,
                    app_id: "winbar.local".to_owned(),
                    app_name: "Local".to_owned(),
                    source: TrackSource::Local,
                    title: tr.title.clone(),
                    artist: tr.artist.clone(),
                    is_playing: true,
                    is_loading: true,
                    position_sec: 0.0,
                    duration_sec: tr.duration_sec,
                    ..Default::default()
                };
                self.record_track_history(&tr);
                let mode = self.effective_motion_mode();
                self.runtime.media.active_tab = MediaTab::Player;
                self.runtime.media.anim.on_tab_changed(0, mode);
                self.sync_media_spin_timer();
            }
            other => {
                self.runtime.media.status_banner = Some(other.user_message());
                self.runtime.media.status_is_error = true;
            }
        }
    }

    fn can_scrub_media(&self) -> bool {
        self.runtime.media.snapshot.duration_sec.is_finite()
            && self.runtime.media.snapshot.duration_sec > 0.0
            && !self.runtime.media.resolving_track
            && self.runtime.media.pending_retry.is_none()
            && !self.local_player.resume_seek_pending()
            && if self.runtime.media.local_active {
                self.local_player.can_seek()
            } else {
                self.runtime.media.snapshot.smtc_session.is_some()
            }
    }

    pub(super) fn seek_relative(&mut self, offset: f64) {
        let base = self
            .media_seek
            .as_ref()
            .map_or(self.runtime.media.snapshot.position_sec, |seek| {
                seek.next.unwrap_or(seek.target)
            });
        self.request_media_seek(base + offset);
    }

    pub(super) fn request_media_seek(&mut self, target: f64) {
        if !target.is_finite() || !self.can_scrub_media() {
            return;
        }
        let target = target.clamp(0.0, self.runtime.media.snapshot.duration_sec);
        if !self.runtime.media.local_active {
            self.send_external_command(ExternalCommand::Seek(target));
            return;
        }
        if let Some(seek) = self.media_seek.as_mut() {
            seek.next = Some(target);
            return;
        }
        match self.local_player.seek(target) {
            ServiceOutcome::Success(()) => {
                self.media_seek = Some(PendingMediaSeek {
                    target,
                    next: None,
                    confirmed: false,
                    deadline: Instant::now() + std::time::Duration::from_secs(4),
                });
            }
            error => {
                self.runtime.media.status_banner = Some(error.user_message());
                self.runtime.media.status_is_error = true;
            }
        }
    }

    pub(super) fn finish_media_scrub(&mut self, commit: bool) {
        if let Some(target) = self.runtime.media.seek_preview_sec.take() {
            if commit {
                self.request_media_seek(target);
            }
            if self.popups.active_widget() == Some("media") {
                let _ = self.render_media_popup();
            }
        }
    }

    pub(super) fn apply_media_slider_drag(&mut self, action: MediaAction, rect: Rect, x_dip: f32) {
        if !crate::media::ytdlp::is_ytdlp_ready() {
            return;
        }
        let ratio = ((x_dip - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
        match action {
            MediaAction::Seek => {
                if self.runtime.media.seek_preview_sec.is_some() || self.can_scrub_media() {
                    self.runtime.media.seek_preview_sec =
                        Some(ratio as f64 * self.runtime.media.snapshot.duration_sec);
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::DragVolume => {
                let pct = (ratio * 100.0).round().clamp(0.0, 100.0) as u8;
                if self.runtime.media.local_active {
                    if self.runtime.media.player_volume_pct == pct {
                        return;
                    }
                    self.runtime.media.player_volume_pct = pct;
                    self.runtime.media.player_muted = pct == 0;
                    let _ = self.local_player.set_volume(pct);
                    self.local_player.set_muted(pct == 0);
                    self.schedule_media_volume_save();
                } else {
                    if self.runtime.media.volume_pct == pct {
                        return;
                    }
                    self.runtime.media.volume_pct = pct;
                    self.runtime.media.muted = pct == 0;
                    self.audio_worker.set_master_volume(pct);
                }
                let _ = self.render_media_popup();
            }
            _ => {}
        }
    }

    pub(super) fn dispatch_media_action(
        &mut self,
        action: MediaAction,
        hit_rect: Rect,
        click_x: f32,
    ) {
        if action == MediaAction::RetryYtdlp {
            if matches!(
                crate::media::ytdlp::setup_status(),
                crate::media::ytdlp::SetupStatus::Failed(_)
            ) {
                crate::media::ytdlp::retry_ytdlp_init();
                let _ = self.render_media_popup();
            }
            return;
        }
        if !crate::media::ytdlp::is_ytdlp_ready() {
            return;
        }
        match action {
            MediaAction::TabPlayer => {
                let mode = self.effective_motion_mode();
                self.runtime.media.active_tab = MediaTab::Player;
                self.runtime.media.anim.on_tab_changed(0, mode);
                self.runtime.media.search_focused = false;
                self.runtime.media.more_menu_open = false;
                self.sync_media_spin_timer();
                let _ = self.render_media_popup();
            }
            MediaAction::TabUpNext => {
                let mode = self.effective_motion_mode();
                self.runtime.media.active_tab = MediaTab::UpNext;
                self.runtime.media.anim.on_tab_changed(1, mode);
                self.runtime.media.search_focused = false;
                self.runtime.media.more_menu_open = false;
                self.sync_media_spin_timer();
                let _ = self.render_media_popup();
            }
            MediaAction::TabLocal => {
                let mode = self.effective_motion_mode();
                self.runtime.media.active_tab = MediaTab::Local;
                self.runtime.media.anim.on_tab_changed(2, mode);
                self.runtime.media.more_menu_open = false;
                if self.runtime.media.local_tracks.is_empty() {
                    self.spawn_local_library_scan(false);
                }
                self.sync_media_spin_timer();
                let _ = self.render_media_popup();
            }
            MediaAction::FocusSearch => {
                self.runtime.media.search_focused = true;
                if let Some(ph) = self.popup_hwnd {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(ph);
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(ph));
                    }
                }
                if self.runtime.media.local_tracks.is_empty() {
                    self.spawn_local_library_scan(false);
                }
                let _ = self.render_media_popup();
            }
            MediaAction::ClearSearch => {
                self.invalidate_media_search();
                self.runtime.media.search_query.clear();
                self.runtime.media.search_suggestions.clear();
                self.runtime.media.suggest_selected = None;
                self.runtime.media.search_local_hits.clear();
                self.runtime.media.online_results.clear();
                self.runtime.media.online_searching = false;
                self.runtime.media.online_status = None;
                self.sync_media_spin_timer();
                let _ = self.render_media_popup();
            }
            MediaAction::PickSuggestion(idx) => {
                if let Some(s) = self.runtime.media.search_suggestions.get(idx).cloned() {
                    self.runtime.media.search_query = s.clone();
                    self.media_suggest_req.cancel_all();
                    self.runtime.media.search_suggestions.clear();
                    self.runtime.media.suggest_selected = None;
                    self.spawn_online_search(s);
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::SubmitSearch => {
                let q = self.runtime.media.search_query.clone();
                if !q.trim().is_empty() {
                    self.spawn_online_search(q);
                    let _ = self.render_media_popup();
                } else {
                    self.runtime.media.search_focused = true;
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::RescanLocal => self.spawn_local_library_scan(true),
            MediaAction::ShuffleAllLocal => {
                if !self.runtime.media.local_tracks.is_empty() {
                    let seed = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos() as u64)
                        .unwrap_or(42);
                    let shuffled = crate::media::PlaybackQueue::shuffle_all(
                        &self.runtime.media.local_tracks,
                        seed,
                    );
                    if let Some(first) = shuffled.first().cloned() {
                        self.runtime.media.queue.set_items(shuffled, Some(0));
                        self.play_track(first);
                        let _ = self.render_bar();
                        let _ = self.render_media_popup();
                    }
                }
            }
            MediaAction::ShowMoreLocal => {
                self.runtime.media.local_limit = self
                    .runtime
                    .media
                    .local_limit
                    .saturating_add(LOCAL_PAGE_SIZE);
                let _ = self.render_media_popup();
            }
            MediaAction::OpenSpotify => {
                let _ = open_spotify_app();
                self.close_popup();
                let _ = self.render_bar();
            }
            MediaAction::OpenMusicFolder => {
                let _ = open_music_folder();
                self.close_popup();
                let _ = self.render_bar();
            }
            MediaAction::OpenExternal => {
                if let Some(url) = self.runtime.media.current_track_ref.as_deref()
                    && crate::media::ytdlp::is_valid_http_url(url)
                {
                    let _ = open_shell_target(url);
                }
            }
            MediaAction::ToggleMoreMenu => {
                self.runtime.media.more_menu_open = !self.runtime.media.more_menu_open;
                if self.runtime.media.more_menu_open {
                    self.spawn_output_device_refresh();
                }
                self.sync_media_spin_timer();
                let _ = self.render_media_popup();
            }
            MediaAction::SetSpeed(idx) => {
                if let Some(&spd) = crate::media::render::PLAYBACK_SPEEDS.get(idx as usize) {
                    self.runtime.media.playback_rate = spd;
                    self.local_player.set_playback_rate(spd);
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::SetSleep(idx) => {
                self.runtime.media.sleep_end_of_track = false;
                self.runtime.media.sleep_deadline = match idx {
                    1 => Some(Instant::now() + std::time::Duration::from_secs(15 * 60)),
                    2 => Some(Instant::now() + std::time::Duration::from_secs(30 * 60)),
                    3 => Some(Instant::now() + std::time::Duration::from_secs(60 * 60)),
                    4 => {
                        self.runtime.media.sleep_end_of_track = true;
                        None
                    }
                    _ => None,
                };
                let _ = self.render_media_popup();
            }
            MediaAction::RetryYtdlp => {}
            MediaAction::RetryStream => {
                if self.runtime.media.local_active {
                    self.resume_internal_playback(true);
                    let _ = self.render_bar();
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::RestartStream => {
                if self.runtime.media.local_active {
                    self.restart_internal_from_beginning();
                    let _ = self.render_bar();
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::SkipStream => {
                self.runtime.media.status_banner = None;
                self.runtime.media.status_is_error = false;
                self.advance_next(false);
                let _ = self.render_bar();
                let _ = self.render_media_popup();
            }
            MediaAction::PauseExternalSession => {
                if !self.runtime.media.local_active && self.runtime.media.snapshot.is_playing {
                    self.dispatch_media_action(
                        MediaAction::TogglePlay,
                        Rect::new(0.0, 0.0, 0.0, 0.0),
                        0.0,
                    );
                }
            }
            MediaAction::TogglePlay => {
                let mode = self.effective_motion_mode();
                self.runtime.media.anim.trigger_play_press(mode);
                if self.runtime.media.local_active {
                    if self.runtime.media.snapshot.is_playing
                        || self.runtime.media.resolving_track
                        || self.runtime.media.pending_retry.is_some()
                        || self.local_player.resume_seek_pending()
                    {
                        self.pause_internal_playback();
                    } else {
                        self.resume_internal_playback(false);
                    }
                    self.sync_media_spin_timer();
                    let _ = self.render_bar();
                    if self.popups.active_widget() == Some("media") {
                        let _ = self.render_media_popup();
                    }
                } else {
                    self.send_external_command(if self.runtime.media.snapshot.is_playing {
                        ExternalCommand::Pause
                    } else {
                        ExternalCommand::Play
                    });
                    self.sync_media_spin_timer();
                }
            }
            MediaAction::PrevTrack => {
                let mode = self.effective_motion_mode();
                self.runtime.media.anim.trigger_skip_nudge(-1.0, mode);
                if self.runtime.media.local_active {
                    if self.runtime.media.snapshot.position_sec > PREV_RESTART_SEC {
                        self.request_media_seek(0.0);
                    } else if let Some(tr) = self.runtime.media.queue.prev().cloned() {
                        self.play_track(tr);
                    }
                    self.sync_media_spin_timer();
                    let _ = self.render_bar();
                    if self.popups.active_widget() == Some("media") {
                        let _ = self.render_media_popup();
                    }
                } else {
                    self.send_external_command(ExternalCommand::Previous);
                    self.sync_media_spin_timer();
                }
            }
            MediaAction::NextTrack => {
                let mode = self.effective_motion_mode();
                self.runtime.media.anim.trigger_skip_nudge(1.0, mode);
                if self.runtime.media.local_active {
                    self.advance_next(false);
                    self.sync_media_spin_timer();
                    let _ = self.render_bar();
                    if self.popups.active_widget() == Some("media") {
                        let _ = self.render_media_popup();
                    }
                } else {
                    self.send_external_command(ExternalCommand::Next);
                    self.sync_media_spin_timer();
                }
            }
            MediaAction::ToggleShuffle => {
                let enabled = !self.runtime.media.queue.shuffle;
                self.runtime.media.queue.set_shuffle(enabled);
                self.maybe_preload_next_and_radio();
                self.persist_media_prefs();
                let _ = self.render_media_popup();
            }
            MediaAction::CycleRepeat => {
                self.runtime.media.queue.repeat = self.runtime.media.queue.repeat.cycle();
                self.maybe_preload_next_and_radio();
                self.persist_media_prefs();
                let _ = self.render_media_popup();
            }
            MediaAction::ToggleMute => {
                if self.runtime.media.local_active {
                    self.runtime.media.player_muted = !self.runtime.media.player_muted;
                    self.local_player.set_muted(self.runtime.media.player_muted);
                } else {
                    self.runtime.media.muted = !self.runtime.media.muted;
                    self.dispatch_cc_action(
                        CcAction::ToggleMute,
                        Rect::new(0.0, 0.0, 0.0, 0.0),
                        0.0,
                    );
                }
                let _ = self.render_media_popup();
            }
            MediaAction::Seek | MediaAction::DragVolume => {
                self.media_dragging = Some((action, hit_rect));
                if let Some(ph) = self.popup_hwnd {
                    unsafe {
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(ph);
                    }
                }
                self.apply_media_slider_drag(action, hit_rect, click_x);
            }
            MediaAction::DismissSession => {
                if let Some(handoff) = self.media_handoff.take() {
                    handoff
                        .cancel
                        .store(true, std::sync::atomic::Ordering::Release);
                }
                self.revoke_external_commands();
                if self.media_suspended.is_some() {
                    return;
                }
                self.cancel_radio_request();
                self.media_internal_track = None;
                self.media_seek = None;
                self.media_loopback_route = None;
                self.media_recovery_deadline = None;
                self.media_recovery_progress_since = None;
                let mode = self.effective_motion_mode();
                self.runtime.media.anim.trigger_dismiss_pop(mode);
                if !self.runtime.media.local_active && self.runtime.media.snapshot.has_session {
                    self.runtime.media.dismissed_smtc_key = Some(format!(
                        "{}::{}",
                        self.runtime.media.snapshot.app_id, self.runtime.media.snapshot.title
                    ));
                }
                self.media_stream_cancel
                    .store(true, std::sync::atomic::Ordering::Release);
                self.media_stream_req.cancel_all();
                self.runtime.media.pending_retry = None;
                self.runtime.media.resolving_track = false;
                self.runtime.media.is_buffering = false;
                self.runtime.media.buffered_ratio = 0.0;
                self.runtime.media.more_menu_open = false;
                self.runtime.media.status_banner = None;
                self.runtime.media.status_is_error = false;
                self.runtime.media.current_track_ref = None;
                self.runtime.media.last_smtc_thumb_key = None;
                self.runtime.media.ambient_color = None;
                self.media_bar_sub_hover = None;
                self.runtime.media.anim.bar_sub_hover = None;
                crate::media::ytdlp::cancel_preloads_except("");
                if self.runtime.media.local_active {
                    self.local_player.stop();
                    self.runtime.media.local_active = false;
                }
                self.runtime.media.snapshot = MediaSnapshot::default();
                self.sync_media_spin_timer();
                let _ = self.render_bar();
                let _ = self.render_media_popup();
            }
            MediaAction::RemoveHistoryIndex(idx) => {
                if let Some(track) = self.runtime.media.history.get(idx) {
                    let reference = track.reference.clone();
                    self.runtime
                        .media
                        .history
                        .retain(|track| track.reference != reference);
                    self.persist_media_history();
                    self.media_hovered = None;
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::ClearQueue => {
                if self.runtime.media.local_active || self.media_suspended.is_some() {
                    if let Some(track) = self.media_internal_track.clone() {
                        self.runtime.media.queue.set_items(vec![track], Some(0));
                    } else {
                        self.runtime.media.queue.clear_except_current();
                    }
                } else {
                    self.runtime.media.queue.clear();
                }
                self.cancel_radio_request();
                if let Some(next) = self.runtime.media.queue.peek_next() {
                    crate::media::ytdlp::cancel_preloads_except(&next.reference);
                } else {
                    crate::media::ytdlp::cancel_preloads_except("");
                }
                let _ = self.render_media_popup();
            }
            MediaAction::RemoveQueueIndex(idx) => {
                if Some(idx) != self.runtime.media.queue.current_index() {
                    self.runtime.media.queue.remove(idx);
                    self.maybe_preload_next_and_radio();
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::SelectQueueIndex(idx) => {
                if let Some(tr) = self.runtime.media.queue.items().get(idx).cloned() {
                    self.runtime.media.queue.set_current_index(idx);
                    self.play_track(tr);
                    let _ = self.render_bar();
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::RefreshRadio => {
                if let Some(cur_ref) = self.runtime.media.current_track_ref.clone()
                    && self.runtime.media.snapshot.source == TrackSource::YouTube
                {
                    let keep_pinned = self.runtime.media.pinned_refs.clone();
                    let cur_opt = self.runtime.media.queue.current().cloned();
                    let mut next_q = Vec::new();
                    if let Some(cur) = cur_opt {
                        next_q.push(cur);
                    }
                    for item in self.runtime.media.queue.items() {
                        if keep_pinned.contains(&item.reference)
                            && !next_q.iter().any(|x| x.reference == item.reference)
                        {
                            next_q.push(item.clone());
                        }
                    }
                    self.runtime.media.queue.set_items(next_q, Some(0));
                    self.cancel_radio_request();
                    self.spawn_radio_fetch(cur_ref, false);
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::QueueLocalIndex(idx) => {
                if let Some(tr) = self.runtime.media.search_local_hits.get(idx).cloned() {
                    let tref = tr.reference.clone();
                    self.runtime.media.pinned_refs.insert(tref.clone());
                    self.runtime.media.queue.insert_next(tr);
                    self.runtime.media.anim.mark_queued_flash(tref);
                    self.sync_media_spin_timer();
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::QueueOnlineIndex(idx) => {
                if let Some(tr) = self.runtime.media.online_results.get(idx).cloned() {
                    let tref = tr.reference.clone();
                    self.runtime.media.pinned_refs.insert(tref.clone());
                    self.runtime.media.queue.insert_next(tr);
                    self.maybe_preload_next_and_radio();
                    self.runtime.media.anim.mark_queued_flash(tref);
                    self.sync_media_spin_timer();
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::PlaySearchLocalIndex(idx) => {
                if let Some(tr) = self.runtime.media.search_local_hits.get(idx).cloned() {
                    let all = self.runtime.media.local_tracks.clone();
                    let pos = all.iter().position(|t| t.reference == tr.reference);
                    self.runtime.media.queue.set_items(all, pos);
                    self.runtime.media.search_query.clear();
                    self.invalidate_media_search();
                    self.runtime.media.search_local_hits.clear();
                    self.runtime.media.online_results.clear();
                    self.runtime.media.online_status = None;
                    self.play_track(tr);
                    let _ = self.render_bar();
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::PlayHistoryIndex(idx) => {
                if let Some(tr) = self.runtime.media.history.get(idx).cloned() {
                    self.runtime.media.pinned_refs.clear();
                    self.runtime
                        .media
                        .queue
                        .set_items(vec![tr.clone()], Some(0));
                    self.play_track(tr);
                    let _ = self.render_bar();
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::PlayLocalIndex(idx) => {
                let picked = filter_tracks(
                    &self.runtime.media.local_tracks,
                    &self.runtime.media.search_query,
                )
                .get(idx)
                .copied()
                .cloned();
                if let Some(tr) = picked {
                    let all = self.runtime.media.local_tracks.clone();
                    let pos = all.iter().position(|t| t.reference == tr.reference);
                    self.runtime.media.queue.set_items(all, pos);
                    self.play_track(tr);
                    let _ = self.render_bar();
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::PlayOnlineIndex(idx) => {
                if let Some(tr) = self.runtime.media.online_results.get(idx).cloned() {
                    self.runtime.media.pinned_refs.clear();
                    // Set queue to ONLY the selected song.
                    self.runtime
                        .media
                        .queue
                        .set_items(vec![tr.clone()], Some(0));
                    self.runtime.media.search_query.clear();
                    self.invalidate_media_search();
                    self.runtime.media.search_local_hits.clear();
                    self.runtime.media.online_results.clear();
                    self.runtime.media.online_status = None;
                    self.play_track(tr);
                    let _ = self.render_bar();
                    let _ = self.render_media_popup();
                }
            }
            MediaAction::SwitchSession(idx) => {
                if let Some(s) = self.runtime.media.snapshot.sessions.get(idx) {
                    self.runtime.media.selected_session_id = Some(s.app_id.clone());
                    self.runtime.media.last_smtc_thumb_key = None;
                    self.spawn_smtc_refresh();
                }
            }
        }
    }
}
