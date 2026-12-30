//! Smooth micro-animation state for the Notifications bell icon, unread badge pop,
//! and auto-dismissing floating toast banner (`0%` idle CPU when settled).

use std::time::Instant;

use crate::render::anim::MotionMode;

pub const TOAST_DURATION_SEC: f32 = 5.0;

#[derive(Debug, Clone)]
pub struct NotificationsAnimState {
    /// Damped bell swing progress (`0.0..=1.0`, `1.0` = settled).
    pub bell_swing_t: f32,
    /// Badge pop progress (`0.0..=1.0`, `1.0` = settled).
    pub badge_pop_t: f32,
    /// Toast entrance progress (`0.0..=1.0`, `0.0` = hidden, `1.0` = fully visible).
    pub toast_t: f32,
    /// Remaining toast auto-dismiss fraction (`1.0 → 0.0`).
    pub toast_progress: f32,
    last_tick: Option<Instant>,
}

impl Default for NotificationsAnimState {
    fn default() -> Self {
        Self {
            bell_swing_t: 1.0,
            badge_pop_t: 1.0,
            toast_t: 0.0,
            toast_progress: 0.0,
            last_tick: None,
        }
    }
}

impl NotificationsAnimState {
    pub fn reset_tick(&mut self) {
        self.last_tick = None;
    }

    pub fn trigger_arrival(&mut self) {
        self.bell_swing_t = 0.0;
        self.badge_pop_t = 0.0;
        self.toast_progress = 1.0;
        self.last_tick = Some(Instant::now());
    }

    /// Damped sinusoidal bell swing angle in degrees (`±16° → 0°`).
    pub fn bell_swing_deg(&self) -> f32 {
        let t = self.bell_swing_t;
        if t >= 1.0 {
            return 0.0;
        }
        (t * std::f32::consts::TAU * 2.5).sin() * (1.0 - t).powf(1.5) * 16.0
    }

    /// Crisp elastic scale pop for the unread badge pill (`0.6 → 1.15 → 1.0`).
    pub fn badge_pop_scale(&self) -> f32 {
        let t = self.badge_pop_t;
        if t >= 1.0 {
            return 1.0;
        }
        1.0 + (t * std::f32::consts::PI * 1.6).sin() * (1.0 - t).powf(1.2) * 0.24
    }

    /// Steps all notification animations. Returns `(bar_dirty, toast_expired)`.
    pub fn step(
        &mut self,
        motion: MotionMode,
        toast_active: bool,
        toast_hovered: bool,
    ) -> (bool, bool) {
        let now = Instant::now();
        let dt = self
            .last_tick
            .map(|t| now.duration_since(t).as_secs_f32().max(0.0))
            .unwrap_or(0.016);
        self.last_tick = Some(now);
        self.step_dt(dt, motion, toast_active, toast_hovered)
    }

    pub fn step_dt(
        &mut self,
        dt: f32,
        motion: MotionMode,
        toast_active: bool,
        toast_hovered: bool,
    ) -> (bool, bool) {
        let mut dirty = false;
        let mut expired = false;

        if matches!(motion, MotionMode::Reduced) {
            if self.bell_swing_t < 1.0 || self.badge_pop_t < 1.0 {
                self.bell_swing_t = 1.0;
                self.badge_pop_t = 1.0;
                dirty = true;
            }
            let tgt_t = if toast_active { 1.0 } else { 0.0 };
            if (self.toast_t - tgt_t).abs() > 0.01 {
                self.toast_t = tgt_t;
                dirty = true;
            }
        } else {
            if self.bell_swing_t < 1.0 {
                self.bell_swing_t = (self.bell_swing_t + dt / 0.65).min(1.0);
                dirty = true;
            }
            if self.badge_pop_t < 1.0 {
                self.badge_pop_t = (self.badge_pop_t + dt / 0.35).min(1.0);
                dirty = true;
            }
            let tgt_t = if toast_active { 1.0 } else { 0.0 };
            let base_ms = if toast_active { 300 } else { 180 };
            let dur = motion.scaled_ms(base_ms) as f32 / 1000.0;
            let step = dt / dur;
            if (self.toast_t - tgt_t).abs() > 0.005 {
                if self.toast_t < tgt_t {
                    self.toast_t = (self.toast_t + step).min(tgt_t);
                } else {
                    self.toast_t = (self.toast_t - step).max(tgt_t);
                }
                dirty = true;
            } else {
                self.toast_t = tgt_t;
            }
        }

        if toast_active && !toast_hovered && self.toast_progress > 0.0 {
            self.toast_progress = (self.toast_progress - dt / TOAST_DURATION_SEC).max(0.0);
            if self.toast_progress <= 0.001 {
                expired = true;
            }
        }
        (dirty, expired)
    }

    pub fn is_idle(&self, toast_active: bool) -> bool {
        self.bell_swing_t >= 1.0
            && self.badge_pop_t >= 1.0
            && !toast_active
            && self.toast_t <= 0.005
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settled_countdown_does_not_dirty_visuals_and_respects_elapsed_time() {
        let mut a = NotificationsAnimState::default();
        a.trigger_arrival();
        a.step_dt(1.0, MotionMode::Expressive, true, false);
        let before = a.toast_progress;
        let (dirty, expired) = a.step_dt(0.25, MotionMode::Expressive, true, false);
        assert!(!dirty);
        assert!(!expired);
        assert!((before - a.toast_progress - 0.05).abs() < 0.0001);
        let paused = a.toast_progress;
        a.step_dt(0.25, MotionMode::Expressive, true, true);
        assert_eq!(a.toast_progress, paused);
    }

    #[test]
    fn bell_swing_and_toast_timer_settle_to_idle() {
        let mut a = NotificationsAnimState::default();
        assert!(a.is_idle(false));
        a.trigger_arrival();
        assert!(!a.is_idle(true));
        let (d, _) = a.step_dt(0.05, MotionMode::Expressive, true, false);
        assert!(d);
        assert!(a.bell_swing_deg().abs() > 0.5);

        // Hover pauses auto-dismiss countdown.
        let p_before = a.toast_progress;
        a.step_dt(0.5, MotionMode::Expressive, true, true);
        assert_eq!(a.toast_progress, p_before);

        // Advance until toast expires.
        let mut expired = false;
        for _ in 0..140 {
            let (_, e) = a.step_dt(0.05, MotionMode::Expressive, true, false);
            expired |= e;
        }
        assert!(expired);
        for _ in 0..40 {
            a.step_dt(0.05, MotionMode::Expressive, false, false);
        }
        assert!(a.is_idle(false));
    }
}
