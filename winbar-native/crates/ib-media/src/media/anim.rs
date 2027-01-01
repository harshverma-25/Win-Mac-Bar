//! Smooth spring, lerp, marquee, crossfade, and equalizer animation state for WinBar V3 Media.
//!
//! Strictly honors `MotionMode` (`Expressive`, `Crisp`, `Reduced`). When `is_active()` returns
//! `false`, callers stop the animation timer completely so idle CPU stays at **0%**.

use std::collections::HashMap;
use std::time::Instant;

use crate::render::anim::MotionMode;
use crate::render::glass::Rgba;

/// Per-frame animated visual state shared by the top bar media pill and Media Player popup.
#[derive(Debug, Clone)]
pub struct MediaAnimState {
    // Disc spin with smooth inertia / coast-to-stop on pause.
    pub disc_angle_deg: f32,
    pub disc_velocity_dps: f32,

    // 4-bar smoothed equalizer with spring attack/decay & collapse-on-pause.
    pub eq_bars: [f32; 4],
    pub eq_phase: f32,

    // 5-bar v4-style capsule waveform on the top-bar music tray pill.
    pub pill_wave_bars: [f32; 5],

    // Smooth bar pill hover transition (`0.0` at rest -> `1.0` hovered controls & glow).
    pub bar_hover_t: f32,
    pub bar_hover_target: bool,

    // Rhythmic ambient glow pulse behind mini album art while playing (`0.0..=1.0`).
    pub beat_pulse: f32,

    // Search shimmer sweep (`0.0..1.0`).
    pub shimmer_phase: f32,

    // Smooth marquee scrolling for long track titles (bar pill & hero card).
    pub marquee_bar_elapsed: f32,
    pub marquee_hero_elapsed: f32,
    pub marquee_key: String,
    playback_frame_dt: Option<f32>,
    marquee_bar_overflow: Option<f32>,

    // Sliding segmented tab indicator (`0.0 = Player`, `1.0 = Up Next`, `2.0 = Local`) with damped spring.
    pub tab_indicator_pos: f32,
    pub tab_indicator_target: f32,
    pub tab_indicator_vel: f32,

    // Directional tab content transition (`0.0 -> 1.0`, slide from left `-1.0` or right `+1.0`).
    pub tab_content_t: f32,
    pub tab_slide_dir: f32,

    // Gentle breathing ambient glow phase around active Play button while playing.
    pub play_glow_phase: f32,

    // Smooth top bar pill width morph (DIP).
    pub pill_width: f32,
    pub pill_width_target: f32,

    // Inline bar transport hover & click nudge.
    pub bar_sub_hover: Option<u8>,
    pub bar_nudge_x: f32,
    pub play_press_scale: f32,
    pub wheel_pulse: f32,

    // Seek bar hover morph (`0.0` normal -> `1.0` hovered thick bar + knob).
    pub seek_hover_t: f32,

    // Reactive ambient color smooth crossfade.
    pub ambient_current: Option<[f32; 3]>,
    pub ambient_target: Option<Rgba>,

    // Album art crossfade (`0.0 -> 1.0`).
    pub art_fade_t: f32,
    pub prev_art_key: Option<String>,

    // Overflow `⋯` menu fade/drop-in (`0.0 -> 1.0`).
    pub menu_open_t: f32,

    // Subtle status dot pulse (reconnecting/retrying).
    pub banner_pulse: f32,

    // Idle pill gentle breathing wave phase (0..TAU).
    pub idle_breath_phase: f32,

    // Smooth buffering orbital spinner angle (degrees).
    pub buffer_spin_deg: f32,

    // Dismiss collapse pulse (1.0 -> 0.0) when clicking `×` on the bar pill.
    pub dismiss_pop_t: f32,

    // Per-URL thumbnail fade-in progress (`0.0 -> 1.0`).
    pub thumb_fades: HashMap<String, f32>,

    // `+ -> ✓` confirmation flash for added queue items (`track_ref -> remaining_sec`).
    pub queued_flash: HashMap<String, f32>,

    // Last tick timestamp for frame-rate-independent `dt`.
    last_tick: Option<Instant>,
}

impl Default for MediaAnimState {
    fn default() -> Self {
        Self {
            disc_angle_deg: 0.0,
            disc_velocity_dps: 0.0,
            eq_bars: [0.18, 0.24, 0.18, 0.16],
            eq_phase: 0.0,
            pill_wave_bars: [0.22, 0.30, 0.24, 0.28, 0.20],
            bar_hover_t: 0.0,
            bar_hover_target: false,
            beat_pulse: 0.0,
            shimmer_phase: 0.0,
            marquee_bar_elapsed: 0.0,
            marquee_hero_elapsed: 0.0,
            marquee_key: String::new(),
            playback_frame_dt: None,
            marquee_bar_overflow: None,
            tab_indicator_pos: 0.0,
            tab_indicator_target: 0.0,
            tab_indicator_vel: 0.0,
            tab_content_t: 1.0,
            tab_slide_dir: 1.0,
            play_glow_phase: 0.0,
            pill_width: 0.0,
            pill_width_target: 0.0,
            bar_sub_hover: None,
            bar_nudge_x: 0.0,
            play_press_scale: 1.0,
            wheel_pulse: 0.0,
            seek_hover_t: 0.0,
            ambient_current: None,
            ambient_target: None,
            art_fade_t: 1.0,
            prev_art_key: None,
            menu_open_t: 0.0,
            banner_pulse: 0.0,
            idle_breath_phase: 0.0,
            buffer_spin_deg: 0.0,
            dismiss_pop_t: 0.0,
            thumb_fades: HashMap::new(),
            queued_flash: HashMap::new(),
            last_tick: None,
        }
    }
}

impl MediaAnimState {
    /// Resets marquee offset when the active track changes.
    pub fn on_track_changed(&mut self, new_key: &str, prev_key: Option<String>, mode: MotionMode) {
        if self.marquee_key != new_key {
            self.marquee_key = new_key.to_owned();
            self.marquee_bar_elapsed = 0.0;
            self.marquee_hero_elapsed = 0.0;
            if prev_key.as_deref() != Some(new_key) {
                self.prev_art_key = prev_key;
                self.art_fade_t = if mode == MotionMode::Reduced {
                    1.0
                } else {
                    0.0
                };
            }
        }
    }

    /// Triggers a springy tab indicator transition and directional content slide (`0=Player, 1=UpNext, 2=Local`).
    pub fn on_tab_changed(&mut self, new_idx: u8, mode: MotionMode) {
        let target = (new_idx as f32).clamp(0.0, 2.0);
        if (target - self.tab_indicator_target).abs() < 0.01 {
            return;
        }
        self.tab_slide_dir = if target > self.tab_indicator_target {
            1.0
        } else {
            -1.0
        };
        self.tab_indicator_target = target;
        if mode == MotionMode::Reduced {
            self.tab_indicator_pos = target;
            self.tab_indicator_vel = 0.0;
            self.tab_content_t = 1.0;
        } else {
            self.tab_content_t = 0.0;
        }
    }

    /// Returns smooth eased-out cover art scale (`0.94..=1.0`) for track-change bloom.
    pub fn art_scale(&self) -> f32 {
        let t = self.art_fade_t.clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        0.94 + 0.06 * eased
    }

    /// Returns horizontal content slide offset (DIP) during tab transitions.
    pub fn tab_slide_offset_x(&self) -> f32 {
        let t = self.tab_content_t.clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        (1.0 - eased) * 14.0 * self.tab_slide_dir
    }

    /// Sets whether the pointer is currently hovering the top-bar music pill.
    pub fn set_bar_hovered(&mut self, hovered: bool, mode: MotionMode) {
        self.bar_hover_target = hovered;
        if mode == MotionMode::Reduced {
            self.bar_hover_t = if hovered { 1.0 } else { 0.0 };
        }
    }

    /// Triggers a brief press-down spring on Play/Pause.
    pub fn trigger_play_press(&mut self, mode: MotionMode) {
        if mode != MotionMode::Reduced {
            self.play_press_scale = 0.88;
        }
    }

    /// Triggers a crisp horizontal nudge on Prev/Next (`-1.0` prev, `1.0` next).
    pub fn trigger_skip_nudge(&mut self, dir: f32, mode: MotionMode) {
        if mode != MotionMode::Reduced {
            self.bar_nudge_x = dir.clamp(-1.0, 1.0) * 3.5;
        }
    }

    /// Triggers a soft ring pulse on scroll-wheel volume change.
    pub fn trigger_wheel_pulse(&mut self, mode: MotionMode) {
        if mode != MotionMode::Reduced {
            self.wheel_pulse = 1.0;
        }
    }

    /// Triggers a brief crisp shrink/collapse flash when dismissing the active song from the bar.
    pub fn trigger_dismiss_pop(&mut self, mode: MotionMode) {
        if mode != MotionMode::Reduced {
            self.dismiss_pop_t = 1.0;
        }
    }

    /// Marks a thumbnail URL to smoothly fade in from 0 -> 1.
    pub fn start_thumb_fade(&mut self, url: String, mode: MotionMode) {
        if mode != MotionMode::Reduced {
            if self.thumb_fades.len() >= 64 {
                self.thumb_fades.retain(|_, progress| *progress < 0.999);
            }
            if self.thumb_fades.len() < 64 {
                self.thumb_fades.entry(url).or_insert(0.0);
            }
        }
    }

    /// Returns current fade alpha (`0.0..=1.0`) for a thumbnail URL.
    pub fn thumb_alpha(&self, url: &str) -> f32 {
        self.thumb_fades.get(url).copied().unwrap_or(1.0)
    }

    /// Flashes a `+ -> ✓` confirmation on a queued track for `1.1 s`.
    pub fn mark_queued_flash(&mut self, track_ref: String) {
        self.queued_flash.insert(track_ref, 1.1);
    }

    /// Returns `true` if the track is currently showing its `✓` queued confirmation.
    pub fn is_queued_flash_active(&self, track_ref: &str) -> bool {
        self.queued_flash.get(track_ref).is_some_and(|&r| r > 0.0)
    }

    /// Returns the smoothed ambient color (if any).
    pub fn current_ambient_rgba(&self) -> Option<Rgba> {
        let [r, g, b] = self.ambient_current?;
        Some(Rgba::new(
            r.round().clamp(0.0, 255.0) as u8,
            g.round().clamp(0.0, 255.0) as u8,
            b.round().clamp(0.0, 255.0) as u8,
            255,
        ))
    }

    /// Advances all active animations using real elapsed wall-clock `dt`; returns `(bar_dirty, popup_dirty)`.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        mode: MotionMode,
        is_playing: bool,
        online_searching: bool,
        has_amber_banner: bool,
        seek_hovered: bool,
        menu_open: bool,
        popup_open: bool,
        marquee_bar: Option<f32>,
        marquee_hero_active: bool,
        scroll_title: bool,
        playback_frame_dt: f32,
    ) -> (bool, bool) {
        let now = Instant::now();
        let raw_dt = self
            .last_tick
            .map(|p| now.duration_since(p).as_secs_f32().clamp(0.001, 0.05))
            .unwrap_or(0.016);
        self.last_tick = Some(now);
        self.playback_frame_dt = Some(playback_frame_dt);
        self.marquee_bar_overflow = marquee_bar;
        let dirty = self.step_dt(
            raw_dt,
            mode,
            is_playing,
            online_searching,
            has_amber_banner,
            seek_hovered,
            menu_open,
            popup_open,
            marquee_bar.is_some(),
            marquee_hero_active,
            scroll_title,
        );
        self.playback_frame_dt = None;
        self.marquee_bar_overflow = None;
        dirty
    }

    /// Deterministic step using an explicit `raw_dt` in seconds (shared by runtime & tests).
    #[allow(clippy::too_many_arguments)]
    pub fn step_dt(
        &mut self,
        raw_dt: f32,
        mode: MotionMode,
        is_playing: bool,
        online_searching: bool,
        has_amber_banner: bool,
        seek_hovered: bool,
        menu_open: bool,
        popup_open: bool,
        marquee_bar_active: bool,
        marquee_hero_active: bool,
        scroll_title: bool,
    ) -> (bool, bool) {
        let speed_mul = match mode {
            MotionMode::Expressive => 1.0,
            MotionMode::Crisp => 1.65,
            MotionMode::Reduced => 100.0,
        };
        let dt = raw_dt * speed_mul;

        let mut bar_dirty = false;
        let mut popup_dirty = false;

        let playback_dt = self.playback_frame_dt.unwrap_or(raw_dt);
        if playback_dt > 0.0 {
            let raw_dt = playback_dt;
            let dt = raw_dt * speed_mul;
            // 1. Disc rotation with smooth spin-up and coast-to-stop inertia.
            let target_vel = if is_playing { 52.0 } else { 0.0 };
            if mode == MotionMode::Reduced {
                self.disc_velocity_dps = 0.0;
            } else {
                let dv = (target_vel - self.disc_velocity_dps) * (1.0 - (-7.5 * dt).exp());
                self.disc_velocity_dps += dv;
                if self.disc_velocity_dps.abs() < 0.6 && !is_playing {
                    self.disc_velocity_dps = 0.0;
                }
                if self.disc_velocity_dps > 0.1 {
                    self.disc_angle_deg =
                        (self.disc_angle_deg + self.disc_velocity_dps * raw_dt) % 360.0;
                    popup_dirty |= popup_open;
                }
            }

            // 2. 4-bar equalizer with smooth spring attack/decay & collapse-on-pause.
            if is_playing && mode != MotionMode::Reduced {
                self.eq_phase += raw_dt * if mode == MotionMode::Crisp { 6.2 } else { 5.0 };
                let targets = [
                    0.50 + 0.42 * (self.eq_phase * 1.45).sin().abs(),
                    0.58 + 0.40 * (self.eq_phase * 1.95 + 1.1).sin().abs(),
                    0.44 + 0.46 * (self.eq_phase * 1.25 + 2.3).sin().abs(),
                    0.38 + 0.42 * (self.eq_phase * 2.15 + 3.4).sin().abs(),
                ];
                let k = 1.0 - (-12.0 * dt).exp();
                for i in 0..4 {
                    self.eq_bars[i] += (targets[i].clamp(0.18, 0.98) - self.eq_bars[i]) * k;
                }
                popup_dirty |= popup_open;
            } else {
                let rest = [0.18, 0.24, 0.18, 0.16];
                let k = 1.0 - (-10.0 * dt).exp();
                let mut moved = false;
                for i in 0..4 {
                    let diff = rest[i] - self.eq_bars[i];
                    if diff.abs() > 0.008 {
                        self.eq_bars[i] += diff * k;
                        moved = true;
                    } else {
                        self.eq_bars[i] = rest[i];
                    }
                }
                if moved {
                    popup_dirty |= popup_open;
                }
            }

            // 2b. 5-bar v4-style top-bar waveform capsule bars & gentle beat glow.
            if is_playing && mode != MotionMode::Reduced {
                let p = self.eq_phase;
                let targets = [
                    0.28 + 0.62 * (p * 1.55 + 0.2).sin().abs(),
                    0.38 + 0.58 * (p * 2.15 + 1.0).sin().abs(),
                    0.46 + 0.52 * (p * 1.85 + 2.1).sin().abs(),
                    0.34 + 0.60 * (p * 2.35 + 3.0).sin().abs(),
                    0.26 + 0.56 * (p * 1.65 + 4.1).sin().abs(),
                ];
                let k = 1.0 - (-14.0 * dt).exp();
                for i in 0..5 {
                    self.pill_wave_bars[i] +=
                        (targets[i].clamp(0.20, 1.0) - self.pill_wave_bars[i]) * k;
                }
                self.beat_pulse = 0.5 + 0.5 * (p * 1.35).sin();
                popup_dirty |= popup_open;
            } else {
                let rest = [0.22, 0.26, 0.22, 0.26, 0.22];
                let k = 1.0 - (-10.0 * dt).exp();
                let mut moved = false;
                for i in 0..5 {
                    let d = rest[i] - self.pill_wave_bars[i];
                    if d.abs() > 0.008 {
                        self.pill_wave_bars[i] += d * k;
                        moved = true;
                    } else {
                        self.pill_wave_bars[i] = rest[i];
                    }
                }
                if self.beat_pulse > 0.01 {
                    self.beat_pulse = (self.beat_pulse - raw_dt * 3.0).max(0.0);
                    moved = true;
                } else {
                    self.beat_pulse = 0.0;
                }
                if moved {
                    popup_dirty |= popup_open;
                }
            }
        }

        // 2c. Smooth bar music pill hover morph (`0.0` waveform <-> `1.0` transport controls).
        let bh_target = if self.bar_hover_target { 1.0 } else { 0.0 };
        if mode == MotionMode::Reduced {
            self.bar_hover_t = bh_target;
        } else {
            let diff = bh_target - self.bar_hover_t;
            if diff.abs() > 0.004 {
                self.bar_hover_t += diff * (1.0 - (-18.0 * dt).exp());
                bar_dirty = true;
            } else {
                self.bar_hover_t = bh_target;
            }
        }

        // 3. Search shimmer sweep.
        if online_searching && popup_open {
            self.shimmer_phase = (self.shimmer_phase + raw_dt * 1.15) % 1.0;
            popup_dirty = true;
        }

        // 4. Sliding tab indicator (`0 -> 1 -> 2`) with v4-style damped spring.
        let tab_diff = self.tab_indicator_target - self.tab_indicator_pos;
        if mode == MotionMode::Reduced {
            self.tab_indicator_pos = self.tab_indicator_target;
            self.tab_indicator_vel = 0.0;
            self.tab_content_t = 1.0;
        } else if tab_diff.abs() > 0.002 || self.tab_indicator_vel.abs() > 0.01 {
            let stiffness = if mode == MotionMode::Crisp {
                320.0
            } else {
                240.0
            };
            let damping = if mode == MotionMode::Crisp {
                31.0
            } else {
                25.0
            };
            let step_dt = raw_dt.min(0.033);
            let accel = stiffness * tab_diff - damping * self.tab_indicator_vel;
            self.tab_indicator_vel += accel * step_dt;
            self.tab_indicator_pos += self.tab_indicator_vel * step_dt;
            if (self.tab_indicator_target - self.tab_indicator_pos).abs() < 0.002
                && self.tab_indicator_vel.abs() < 0.01
            {
                self.tab_indicator_pos = self.tab_indicator_target;
                self.tab_indicator_vel = 0.0;
            }
            popup_dirty = true;
        } else {
            self.tab_indicator_pos = self.tab_indicator_target;
            self.tab_indicator_vel = 0.0;
        }

        // 4b. Directional tab content fade/slide (`0.0 -> 1.0` in ~220 ms).
        if self.tab_content_t < 0.999 {
            self.tab_content_t = (self.tab_content_t + dt * 4.5).min(1.0);
            popup_dirty = true;
        }

        // 4c. Gentle breathing ambient glow on active Play/Pause button.
        if playback_dt > 0.0 && is_playing && popup_open && mode != MotionMode::Reduced {
            self.play_glow_phase =
                (self.play_glow_phase + playback_dt * 2.4) % std::f32::consts::TAU;
            popup_dirty = true;
        }

        // 5. Top bar pill width morph.
        if self.pill_width <= 1.0 && self.pill_width_target > 1.0 {
            self.pill_width = self.pill_width_target;
        } else {
            let wdiff = self.pill_width_target - self.pill_width;
            if wdiff.abs() > 0.35 {
                let k = 1.0 - (-13.0 * dt).exp();
                self.pill_width += wdiff * k;
                bar_dirty = true;
            } else {
                self.pill_width = self.pill_width_target;
            }
        }

        // 6. Inline nudge, play press spring & wheel pulse.
        if self.bar_nudge_x.abs() > 0.05 {
            self.bar_nudge_x *= (-14.0 * dt).exp();
            bar_dirty = true;
        } else {
            self.bar_nudge_x = 0.0;
        }
        if (self.play_press_scale - 1.0).abs() > 0.004 {
            self.play_press_scale += (1.0 - self.play_press_scale) * (1.0 - (-18.0 * dt).exp());
            bar_dirty = true;
            if popup_open {
                popup_dirty = true;
            }
        } else {
            self.play_press_scale = 1.0;
        }
        if self.wheel_pulse > 0.01 {
            self.wheel_pulse = (self.wheel_pulse - raw_dt * 3.2).max(0.0);
            bar_dirty = true;
        } else {
            self.wheel_pulse = 0.0;
        }

        // 7. Seek bar hover thickness/knob morph.
        let seek_target = if seek_hovered { 1.0 } else { 0.0 };
        let sdiff = seek_target - self.seek_hover_t;
        if sdiff.abs() > 0.008 {
            self.seek_hover_t += sdiff * (1.0 - (-18.0 * dt).exp());
            if popup_open {
                popup_dirty = true;
            }
        } else {
            self.seek_hover_t = seek_target;
        }

        // 8. Ambient reactive color smooth RGB lerp (~500 ms).
        match (self.ambient_current, self.ambient_target) {
            (Some(mut cur), Some(tgt)) => {
                let target = [tgt.r as f32, tgt.g as f32, tgt.b as f32];
                let k = 1.0 - (-6.0 * dt).exp();
                let mut changed = false;
                for i in 0..3 {
                    let d = target[i] - cur[i];
                    if d.abs() > 0.6 {
                        cur[i] += d * k;
                        changed = true;
                    } else {
                        cur[i] = target[i];
                    }
                }
                self.ambient_current = Some(cur);
                if changed {
                    bar_dirty = true;
                    if popup_open {
                        popup_dirty = true;
                    }
                }
            }
            (None, Some(tgt)) => {
                self.ambient_current = Some([tgt.r as f32, tgt.g as f32, tgt.b as f32]);
                bar_dirty = true;
                if popup_open {
                    popup_dirty = true;
                }
            }
            (Some(_), None) => {
                self.ambient_current = None;
                bar_dirty = true;
                if popup_open {
                    popup_dirty = true;
                }
            }
            (None, None) => {}
        }

        // 9. Album art crossfade (`0.0 -> 1.0` in ~280 ms).
        if self.art_fade_t < 0.999 {
            self.art_fade_t = (self.art_fade_t + dt * 3.6).min(1.0);
            if self.art_fade_t >= 0.999 {
                self.prev_art_key = None;
            }
            bar_dirty = true;
            if popup_open {
                popup_dirty = true;
            }
        }

        // 10. Overflow `⋯` menu fade/drop-in.
        let menu_target = if menu_open { 1.0 } else { 0.0 };
        let mdiff = menu_target - self.menu_open_t;
        if mdiff.abs() > 0.01 {
            self.menu_open_t += mdiff * (1.0 - (-18.0 * dt).exp());
            if popup_open {
                popup_dirty = true;
            }
        } else {
            self.menu_open_t = menu_target;
        }

        // 11. Amber reconnect dot pulse.
        if has_amber_banner && popup_open && mode != MotionMode::Reduced {
            self.banner_pulse = (self.banner_pulse + raw_dt * 3.8) % std::f32::consts::TAU;
            popup_dirty = true;
        }

        // 11b. Buffering orbital ring spin & dismiss pop decay.
        if self.dismiss_pop_t > 0.01 {
            self.dismiss_pop_t = (self.dismiss_pop_t - raw_dt * 4.5).max(0.0);
            bar_dirty = true;
        } else {
            self.dismiss_pop_t = 0.0;
        }
        if has_amber_banner || online_searching {
            self.buffer_spin_deg = (self.buffer_spin_deg + raw_dt * 300.0) % 360.0;
            bar_dirty = true;
            if popup_open {
                popup_dirty = true;
            }
        }
        if !is_playing && mode != MotionMode::Reduced {
            self.idle_breath_phase =
                (self.idle_breath_phase + raw_dt * 1.9) % std::f32::consts::TAU;
        }

        // 12. Thumbnail fade-in.
        let mut any_fade = false;
        for v in self.thumb_fades.values_mut() {
            if *v < 0.999 {
                *v = (*v + dt * 4.8).min(1.0);
                any_fade = true;
            }
        }
        self.thumb_fades.retain(|_, value| *value < 0.999);
        if any_fade && popup_open {
            popup_dirty = true;
        }

        // 13. Queued `+ -> ✓` confirmation flash countdown.
        let had_flash = !self.queued_flash.is_empty();
        self.queued_flash.retain(|_, rem| {
            *rem -= raw_dt;
            *rem > 0.0
        });
        if had_flash && popup_open {
            popup_dirty = true;
        }

        // 14. Marquee title scrolling (only when `config.media_scroll_title` & not reduced motion).
        if scroll_title
            && mode != MotionMode::Reduced
            && (is_playing || marquee_bar_active || marquee_hero_active)
        {
            if marquee_bar_active {
                let previous = self.marquee_bar_elapsed;
                self.marquee_bar_elapsed += playback_dt;
                bar_dirty |= self
                    .marquee_bar_overflow
                    .map_or(playback_dt > 0.0, |overflow| {
                        Self::marquee_offset(previous, overflow, 22.0)
                            != Self::marquee_offset(self.marquee_bar_elapsed, overflow, 22.0)
                    });
            } else {
                self.marquee_bar_elapsed = 0.0;
            }
            if marquee_hero_active && popup_open {
                self.marquee_hero_elapsed += playback_dt;
                popup_dirty |= playback_dt > 0.0 && self.marquee_hero_elapsed > 1.8;
            } else {
                self.marquee_hero_elapsed = 0.0;
            }
        } else {
            self.marquee_bar_elapsed = 0.0;
            self.marquee_hero_elapsed = 0.0;
        }

        (bar_dirty, popup_dirty)
    }

    /// Returns `true` when any continuous or in-flight animation still requires timer ticks.
    #[allow(clippy::too_many_arguments)]
    pub fn needs_tick(
        &self,
        mode: MotionMode,
        is_playing: bool,
        online_searching: bool,
        has_amber_banner: bool,
        seek_hovered: bool,
        menu_open: bool,
        popup_open: bool,
    ) -> bool {
        if online_searching && popup_open {
            return true;
        }
        if has_amber_banner && popup_open && mode != MotionMode::Reduced {
            return true;
        }
        if is_playing && mode != MotionMode::Reduced {
            return true;
        }
        if self.disc_velocity_dps > 0.1
            || self.bar_nudge_x.abs() > 0.05
            || (self.play_press_scale - 1.0).abs() > 0.004
            || self.wheel_pulse > 0.01
            || self.dismiss_pop_t > 0.01
            || self.art_fade_t < 0.999
            || (popup_open
                && ((self.tab_indicator_target - self.tab_indicator_pos).abs() > 0.002
                    || self.tab_indicator_vel.abs() > 0.01
                    || self.tab_content_t < 0.999))
            || ((if self.bar_hover_target { 1.0 } else { 0.0 }) - self.bar_hover_t).abs() > 0.004
            || self.beat_pulse > 0.01
            || (self.pill_width_target > 1.0
                && (self.pill_width_target - self.pill_width).abs() > 0.35)
            || (popup_open
                && (((if seek_hovered { 1.0 } else { 0.0 }) - self.seek_hover_t).abs() > 0.008
                    || ((if menu_open { 1.0 } else { 0.0 }) - self.menu_open_t).abs() > 0.01
                    || !self.queued_flash.is_empty()
                    || self.thumb_fades.values().any(|&v| v < 0.999)))
        {
            return true;
        }
        if let (Some(cur), Some(tgt)) = (self.ambient_current, self.ambient_target)
            && ((cur[0] - tgt.r as f32).abs() > 0.6
                || (cur[1] - tgt.g as f32).abs() > 0.6
                || (cur[2] - tgt.b as f32).abs() > 0.6)
        {
            return true;
        }
        false
    }

    /// Computes horizontal marquee scroll offset (DIP) with `1.8 s` pause at start and seamless wrap.
    pub fn marquee_offset(elapsed_sec: f32, overflow_dip: f32, speed_dip_per_sec: f32) -> f32 {
        if overflow_dip <= 1.0 {
            return 0.0;
        }
        let pause_start = 1.8;
        let pause_end = 1.0;
        let travel_dur = (overflow_dip / speed_dip_per_sec.max(12.0)).max(0.5);
        let cycle = pause_start + travel_dur + pause_end;
        let t = elapsed_sec.rem_euclid(cycle);
        if t <= pause_start {
            0.0
        } else if t <= pause_start + travel_dur {
            ((t - pause_start) / travel_dur) * overflow_dip
        } else {
            overflow_dip
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anim_state_settles_to_idle_when_paused() {
        let mut a = MediaAnimState::default();
        a.trigger_play_press(MotionMode::Expressive);
        a.trigger_skip_nudge(1.0, MotionMode::Expressive);
        assert!(a.needs_tick(
            MotionMode::Expressive,
            false,
            false,
            false,
            false,
            false,
            true
        ));
        for _ in 0..80 {
            a.step_dt(
                0.016,
                MotionMode::Expressive,
                false,
                false,
                false,
                false,
                false,
                true,
                false,
                false,
                true,
            );
        }
        assert!(!a.needs_tick(
            MotionMode::Expressive,
            false,
            false,
            false,
            false,
            false,
            true
        ));
    }

    #[test]
    fn reduced_mode_skips_continuous_motion() {
        let mut a = MediaAnimState::default();
        a.on_track_changed("track_1", None, MotionMode::Reduced);
        assert_eq!(a.art_fade_t, 1.0);
        assert!(!a.needs_tick(MotionMode::Reduced, true, false, false, false, false, true));
    }

    #[test]
    fn bar_hover_and_wave_bars_settle_to_idle() {
        let mut a = MediaAnimState::default();
        a.set_bar_hovered(true, MotionMode::Expressive);
        assert!(a.needs_tick(
            MotionMode::Expressive,
            false,
            false,
            false,
            false,
            false,
            false
        ));
        for _ in 0..40 {
            a.step_dt(
                0.016,
                MotionMode::Expressive,
                true,
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                false,
            );
        }
        assert!(a.bar_hover_t > 0.98);
        assert!(a.pill_wave_bars.iter().any(|&v| v > 0.25));
        a.set_bar_hovered(false, MotionMode::Expressive);
        for _ in 0..80 {
            a.step_dt(
                0.016,
                MotionMode::Expressive,
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                false,
            );
        }
        assert_eq!(a.bar_hover_t, 0.0);
        assert!(!a.needs_tick(
            MotionMode::Expressive,
            false,
            false,
            false,
            false,
            false,
            false
        ));
    }

    #[test]
    fn tab_change_spring_and_slide_settle_cleanly() {
        let mut a = MediaAnimState::default();
        a.on_tab_changed(2, MotionMode::Expressive);
        assert_eq!(a.tab_slide_dir, 1.0);
        assert_eq!(a.tab_content_t, 0.0);
        assert!(a.tab_slide_offset_x() > 10.0);
        for _ in 0..90 {
            a.step_dt(
                0.016,
                MotionMode::Expressive,
                false,
                false,
                false,
                false,
                false,
                true,
                false,
                false,
                true,
            );
        }
        assert!((a.tab_indicator_pos - 2.0).abs() < 0.005);
        assert_eq!(a.tab_content_t, 1.0);
        assert_eq!(a.tab_slide_offset_x(), 0.0);
    }

    #[test]
    fn marquee_offset_pauses_then_scrolls_smoothly() {
        assert_eq!(MediaAnimState::marquee_offset(0.5, 40.0, 28.0), 0.0);
        let mid = MediaAnimState::marquee_offset(2.5, 40.0, 28.0);
        assert!(mid > 0.0 && mid < 40.0);
        assert_eq!(MediaAnimState::marquee_offset(1.0, 0.0, 28.0), 0.0);
    }
}
