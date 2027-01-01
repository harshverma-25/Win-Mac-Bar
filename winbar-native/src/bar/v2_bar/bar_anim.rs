//! Lightweight adaptive 60 FPS micro-animation state for top-bar menu icons & dynamic battery.
//!
//! Drives macOS/iOS-style hover highlight pill fades, subtle hover scale (`1.0 -> 1.07`),
//! smooth battery charge-level interpolation, gentle charging shimmer, running-timer pulse,
//! and volume change pop. Automatically stops when idle (`0%` idle CPU).

use std::time::Instant;

use crate::render::anim::MotionMode;

const TRACKED_SLOTS: [&str; 7] = [
    "search",
    "tools",
    "screenshot",
    "clipboard",
    "timer",
    "notes",
    "weather",
];

fn slot_index(wid: &str) -> Option<usize> {
    TRACKED_SLOTS.iter().position(|&k| k == wid)
}

/// Adaptive animation state for all top-bar menu icons and the dynamic Battery capsule.
#[derive(Debug, Clone)]
pub struct BarIconAnimState {
    /// Smoothed hover intensity (`0.0..=1.0`) per icon widget slot.
    pub hover_t: [f32; 7],
    /// Smoothed battery percentage (`0.0..=100.0`) for liquid fill transitions.
    pub battery_fill: f32,
    /// Continuous charging shimmer sweep (`0.0..=1.0`) while plugged in & popup/bar visible.
    pub charge_shimmer: f32,
    /// Subtle volume bounce progress (`0.0..=1.0`, `1.0` = settled).
    pub volume_pop_t: f32,
    /// Screenshot icon catch-pop progress (`0.0..=1.0`, `1.0` = settled).
    pub screenshot_catch_t: f32,
    /// True while a screenshot capture/fly animation is in flight (shows blue scanline viewfinder).
    pub screenshot_capturing: bool,
    /// Continuous phase for the Focus Capture scanline while `screenshot_capturing` is true.
    pub screenshot_scan_phase: f32,
    /// Saved-badge emerald checkmark animation progress (`0.0..=1.0`, `1.0` = settled/hidden).
    pub screenshot_saved_t: f32,
    /// Clipboard icon copy-catch pop progress (`0.0..=1.0`, `1.0` = settled).
    pub clipboard_pop_t: f32,
    /// Subtle breathing phase for running timer indicator dot.
    pub pulse_phase: f32,
    /// Continuous caret pulse phase while Quick Memo (`notes`) is open/editing.
    pub notes_cursor_phase: f32,
    last_tick: Option<Instant>,
}

impl Default for BarIconAnimState {
    fn default() -> Self {
        Self {
            hover_t: [0.0; 7],
            battery_fill: 100.0,
            charge_shimmer: 0.0,
            volume_pop_t: 1.0,
            screenshot_catch_t: 1.0,
            screenshot_capturing: false,
            screenshot_scan_phase: 0.0,
            screenshot_saved_t: 1.0,
            clipboard_pop_t: 1.0,
            pulse_phase: 0.0,
            notes_cursor_phase: 0.0,
            last_tick: None,
        }
    }
}

impl BarIconAnimState {
    pub fn reset_tick(&mut self) {
        self.last_tick = None;
    }

    /// Seeds initial battery fill on startup so it doesn't sweep from 100% down.
    pub fn seed_battery(&mut self, pct: u8) {
        self.battery_fill = pct.min(100) as f32;
    }

    /// Triggers a brief crisp bounce on the top-bar volume icon when volume/mute changes.
    pub fn trigger_volume_pop(&mut self) {
        self.volume_pop_t = 0.0;
        self.last_tick = Some(Instant::now());
    }

    /// Enters the blue Focus Capture scanning state until the capture lands.
    pub fn trigger_screenshot_capturing(&mut self) {
        self.screenshot_capturing = true;
        self.screenshot_scan_phase = 0.0;
        self.screenshot_saved_t = 1.0;
        self.last_tick = Some(Instant::now());
    }

    /// Triggers a juicy catch-pop bounce + halo ring + emerald Saved checkmark badge.
    pub fn trigger_screenshot_catch(&mut self) {
        self.screenshot_capturing = false;
        self.screenshot_catch_t = 0.0;
        self.screenshot_saved_t = 0.0;
        self.last_tick = Some(Instant::now());
    }

    /// Triggers a crisp elastic pop + soft glow ring on the Clipboard bar icon on `Ctrl+C`.
    pub fn trigger_clipboard_pop(&mut self) {
        self.clipboard_pop_t = 0.0;
        self.last_tick = Some(Instant::now());
    }

    /// Returns crisp elastic pop scale (`1.0 -> 1.18 -> 0.96 -> 1.0`) for the Clipboard icon.
    pub fn clipboard_pop_scale(&self) -> f32 {
        let t = self.clipboard_pop_t;
        if t >= 1.0 {
            return 1.0;
        }
        1.0 + (t * std::f32::consts::PI * 1.8).sin() * (1.0 - t).powf(1.2) * 0.22
    }

    /// Returns soft accent glow opacity (`0.0..=1.0`) for the Clipboard copy-catch ring.
    pub fn clipboard_pop_halo(&self) -> f32 {
        let t = self.clipboard_pop_t;
        if t >= 1.0 { 0.0 } else { (1.0 - t).powf(1.4) }
    }

    /// Returns juicy elastic catch-pop scale (`1.0 -> 1.34 -> 0.92 -> 1.0`) for the Screenshot icon.
    pub fn screenshot_catch_scale(&self) -> f32 {
        let t = self.screenshot_catch_t;
        if t >= 1.0 {
            return 1.0;
        }
        let s = (t * std::f32::consts::PI * 2.0).sin() * (1.0 - t).powf(1.3);
        1.0 + s * 0.36
    }

    /// Returns crisp eased `360°` spin angle (degrees) for the Screenshot icon when catching a capture.
    pub fn screenshot_catch_spin_deg(&self) -> f32 {
        let t = self.screenshot_catch_t;
        if t >= 1.0 {
            return 0.0;
        }
        let e = 1.0 - (1.0 - t).powi(3);
        e * 360.0
    }

    /// Returns primary shockwave halo opacity (`0.0..=1.0`).
    pub fn screenshot_catch_halo(&self) -> f32 {
        let t = self.screenshot_catch_t;
        if t >= 1.0 { 0.0 } else { (1.0 - t).powf(1.5) }
    }

    /// Returns staggered secondary shockwave halo opacity (`0.0..=1.0`).
    pub fn screenshot_catch_halo2(&self) -> f32 {
        let t = self.screenshot_catch_t;
        if !(0.18..1.0).contains(&t) {
            return 0.0;
        }
        let u = (t - 0.18) / 0.82;
        (1.0 - u).powf(1.4) * 0.85
    }

    /// Returns smoothed hover factor (`0.0..=1.0`) for a widget ID.
    pub fn hover_for(&self, wid: &str) -> f32 {
        slot_index(wid).map(|i| self.hover_t[i]).unwrap_or(0.0)
    }

    /// Returns subtle macOS-style scale (`1.0..=1.08`) for an icon widget.
    pub fn scale_for(&self, wid: &str) -> f32 {
        1.0 + self.hover_for(wid) * 0.08
    }

    /// Returns brief scale pop (`1.0 -> 1.15 -> 1.0`) for the top-bar volume icon.
    pub fn volume_pop_scale(&self) -> f32 {
        if self.volume_pop_t >= 1.0 {
            return 1.0;
        }
        1.0 + (self.volume_pop_t * std::f32::consts::PI).sin() * 0.15
    }

    /// Breathing pulse factor (`0.0..=1.0`) for running timer dot / critical battery hint.
    pub fn breathe(&self) -> f32 {
        0.5 + 0.5 * self.pulse_phase.sin()
    }

    /// Advances all bar icon animations using wall-clock delta time. Returns `bar_dirty`.
    pub fn step(
        &mut self,
        motion: MotionMode,
        hovered: Option<&str>,
        target_bat_pct: f32,
        charging: bool,
        timer_running: bool,
        notes_editing: bool,
    ) -> bool {
        let now = Instant::now();
        let dt = self
            .last_tick
            .map(|t| now.duration_since(t).as_secs_f32().clamp(0.001, 0.05))
            .unwrap_or(0.016);
        self.last_tick = Some(now);
        self.step_dt(
            dt,
            motion,
            hovered,
            target_bat_pct,
            charging,
            timer_running,
            notes_editing,
        )
    }

    /// Deterministic fixed-`dt` stepper for tests.
    #[allow(clippy::too_many_arguments)]
    pub fn step_dt(
        &mut self,
        dt: f32,
        motion: MotionMode,
        hovered: Option<&str>,
        target_bat_pct: f32,
        charging: bool,
        timer_running: bool,
        notes_editing: bool,
    ) -> bool {
        let mut dirty = false;
        let hov_idx = hovered.and_then(slot_index);

        if matches!(motion, MotionMode::Reduced) {
            for (i, slot) in self.hover_t.iter_mut().enumerate() {
                let tgt = if hov_idx == Some(i) { 1.0 } else { 0.0 };
                if (*slot - tgt).abs() > 0.005 {
                    *slot = tgt;
                    dirty = true;
                }
            }
            if (self.battery_fill - target_bat_pct).abs() > 0.2 {
                self.battery_fill = target_bat_pct;
                dirty = true;
            }
            self.volume_pop_t = 1.0;
            self.screenshot_capturing = false;
            self.screenshot_catch_t = 1.0;
            self.screenshot_saved_t = 1.0;
            self.clipboard_pop_t = 1.0;
            return dirty;
        }

        let lerp = |cur: f32, tgt: f32, speed: f32, eps: f32| -> (f32, bool) {
            let k = 1.0 - (-speed * dt).exp();
            let next = cur + (tgt - cur) * k;
            if (next - tgt).abs() < eps {
                (tgt, (cur - tgt).abs() >= eps)
            } else {
                (next, true)
            }
        };

        for (i, slot) in self.hover_t.iter_mut().enumerate() {
            let tgt = if hov_idx == Some(i) { 1.0 } else { 0.0 };
            let (nv, d) = lerp(*slot, tgt, 18.0, 0.004);
            *slot = nv;
            dirty |= d;
        }

        let (nb, db) = lerp(self.battery_fill, target_bat_pct, 8.0, 0.15);
        self.battery_fill = nb;
        dirty |= db;

        if self.volume_pop_t < 1.0 {
            let dur_scale = (motion.scaled_ms(1000) as f32 / 1000.0).max(0.3);
            self.volume_pop_t = (self.volume_pop_t + dt / (0.20 * dur_scale)).min(1.0);
            dirty = true;
        }
        if self.screenshot_catch_t < 1.0 {
            let dur_scale = (motion.scaled_ms(1000) as f32 / 1000.0).max(0.3);
            self.screenshot_catch_t = (self.screenshot_catch_t + dt / (0.56 * dur_scale)).min(1.0);
            dirty = true;
        }
        if self.screenshot_capturing {
            self.screenshot_scan_phase =
                (self.screenshot_scan_phase + dt * 5.2) % std::f32::consts::TAU;
            dirty = true;
        }
        if self.screenshot_saved_t < 1.0 {
            let dur_scale = (motion.scaled_ms(1000) as f32 / 1000.0).max(0.45);
            self.screenshot_saved_t = (self.screenshot_saved_t + dt / (1.45 * dur_scale)).min(1.0);
            dirty = true;
        }
        if notes_editing {
            self.notes_cursor_phase = (self.notes_cursor_phase
                + dt * (std::f32::consts::TAU / 1.05))
                % std::f32::consts::TAU;
            dirty = true;
        }
        if self.clipboard_pop_t < 1.0 {
            let dur_scale = (motion.scaled_ms(1000) as f32 / 1000.0).max(0.3);
            self.clipboard_pop_t = (self.clipboard_pop_t + dt / (0.34 * dur_scale)).min(1.0);
            dirty = true;
        }

        if matches!(motion, MotionMode::Expressive) {
            let bat_critical = !charging && target_bat_pct <= 12.0;
            if timer_running || bat_critical {
                self.pulse_phase =
                    (self.pulse_phase + dt * (std::f32::consts::TAU / 2.2)) % std::f32::consts::TAU;
                dirty = true;
            }
            if charging && hovered == Some("control_center") {
                self.charge_shimmer = (self.charge_shimmer + dt * 0.42) % 1.0;
                dirty = true;
            }
        }
        dirty
    }

    pub fn is_idle(
        &self,
        motion: MotionMode,
        hovered: Option<&str>,
        target_bat_pct: f32,
        charging: bool,
        timer_running: bool,
        notes_editing: bool,
    ) -> bool {
        let hov_idx = hovered.and_then(slot_index);
        for (i, &val) in self.hover_t.iter().enumerate() {
            let tgt = if hov_idx == Some(i) { 1.0 } else { 0.0 };
            if (val - tgt).abs() > 0.005 {
                return false;
            }
        }
        if (self.battery_fill - target_bat_pct).abs() > 0.2
            || self.volume_pop_t < 1.0
            || self.screenshot_catch_t < 1.0
            || self.screenshot_capturing
            || self.screenshot_saved_t < 1.0
            || notes_editing
            || self.clipboard_pop_t < 1.0
        {
            return false;
        }
        if matches!(motion, MotionMode::Expressive)
            && ((charging && hovered == Some("control_center"))
                || timer_running
                || (!charging && target_bat_pct <= 12.0))
        {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugged_in_bar_idles_until_battery_controls_are_hovered() {
        let mut anim = BarIconAnimState::default();
        anim.seed_battery(80);
        assert!(anim.is_idle(MotionMode::Expressive, None, 80.0, true, false, false));
        assert!(!anim.step_dt(
            0.016,
            MotionMode::Expressive,
            None,
            80.0,
            true,
            false,
            false
        ));
        assert_eq!(anim.charge_shimmer, 0.0);
        assert!(anim.step_dt(
            0.016,
            MotionMode::Expressive,
            Some("control_center"),
            80.0,
            true,
            false,
            false
        ));
        assert!(anim.charge_shimmer > 0.0);
    }

    #[test]
    fn bar_icon_hover_and_volume_pop_settle_to_idle() {
        let mut a = BarIconAnimState::default();
        a.seed_battery(80);
        assert!(a.is_idle(MotionMode::Expressive, None, 80.0, false, false, false));

        a.trigger_volume_pop();
        a.trigger_screenshot_catch();
        a.step_dt(
            0.05,
            MotionMode::Expressive,
            Some("search"),
            80.0,
            false,
            false,
            false,
        );
        assert!(a.hover_for("search") > 0.2);
        assert!(a.scale_for("search") > 1.01);
        assert!(a.volume_pop_scale() > 1.02);
        assert!(a.screenshot_catch_scale() > 1.04);
        assert!(a.screenshot_catch_spin_deg() > 30.0);
        assert!(a.screenshot_catch_halo() > 0.2);
        assert!(a.screenshot_saved_t < 1.0);

        for _ in 0..120 {
            a.step_dt(
                0.016,
                MotionMode::Expressive,
                None,
                80.0,
                false,
                false,
                false,
            );
        }
        assert!(a.is_idle(MotionMode::Expressive, None, 80.0, false, false, false));
    }

    #[test]
    fn reduced_mode_snaps_without_continuous_shimmer() {
        let mut a = BarIconAnimState::default();
        a.seed_battery(50);
        a.step_dt(
            0.016,
            MotionMode::Reduced,
            Some("notes"),
            75.0,
            true,
            true,
            false,
        );
        assert_eq!(a.hover_for("notes"), 1.0);
        assert_eq!(a.battery_fill, 75.0);
        assert!(a.is_idle(MotionMode::Reduced, Some("notes"), 75.0, true, true, false));
    }
}
