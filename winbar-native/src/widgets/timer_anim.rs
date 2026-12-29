//! Smooth animation state for the Pomodoro Timer widget (`0%` CPU when idle).

use std::time::Instant;

use crate::render::anim::MotionMode;
use crate::render::glass::Rgba;

#[derive(Debug, Clone)]
pub struct TimerAnimState {
    pub display_progress: f32,
    pub tab_pos: f32,
    pub tab_target: f32,
    pub breath_phase: f32,
    pub press_scale: f32,
    pub ripple_t: f32,
    pub ripple_active: bool,
    pub start_pulse_t: f32,
    pub bar_width_cur: f32,
    pub bar_width_tgt: f32,
    pub bar_width_seeded: bool,
    pub accent_cur: [f32; 3],
    pub accent_seeded: bool,
    last_tick: Option<Instant>,
}

impl Default for TimerAnimState {
    fn default() -> Self {
        Self {
            display_progress: 1.0,
            tab_pos: 0.0,
            tab_target: 0.0,
            breath_phase: 0.0,
            press_scale: 1.0,
            ripple_t: 0.0,
            ripple_active: false,
            start_pulse_t: 1.0,
            bar_width_cur: 30.0,
            bar_width_tgt: 30.0,
            bar_width_seeded: false,
            accent_cur: [0xFF as f32, 0x6B as f32, 0x4A as f32],
            accent_seeded: false,
            last_tick: None,
        }
    }
}

impl TimerAnimState {
    pub fn reset_tick(&mut self) {
        self.last_tick = None;
    }

    pub fn set_bar_width_target(&mut self, w: f32) {
        if !self.bar_width_seeded {
            self.bar_width_cur = w;
            self.bar_width_seeded = true;
        }
        self.bar_width_tgt = w;
    }

    pub fn trigger_press(&mut self, mode: MotionMode) {
        if mode != MotionMode::Reduced {
            self.press_scale = 0.89;
        }
    }

    pub fn trigger_start_pulse(&mut self, mode: MotionMode) {
        if mode != MotionMode::Reduced {
            self.start_pulse_t = 0.0;
        }
    }

    pub fn trigger_ripple(&mut self, mode: MotionMode) {
        if mode != MotionMode::Reduced {
            self.ripple_active = true;
            self.ripple_t = 0.0;
        }
    }

    pub fn current_color(&self, fallback: Rgba) -> Rgba {
        if !self.accent_seeded {
            return fallback;
        }
        Rgba::new(
            self.accent_cur[0].round().clamp(0.0, 255.0) as u8,
            self.accent_cur[1].round().clamp(0.0, 255.0) as u8,
            self.accent_cur[2].round().clamp(0.0, 255.0) as u8,
            255,
        )
    }

    pub fn step(
        &mut self,
        mode: MotionMode,
        target_progress: f32,
        target_color: Rgba,
        is_running: bool,
        is_expired: bool,
    ) -> bool {
        let now = Instant::now();
        let raw_dt = self
            .last_tick
            .map(|p| now.duration_since(p).as_secs_f32().clamp(0.001, 0.05))
            .unwrap_or(0.016);
        self.last_tick = Some(now);
        self.step_dt(
            raw_dt,
            mode,
            target_progress,
            target_color,
            is_running,
            is_expired,
        )
    }

    pub fn step_dt(
        &mut self,
        raw_dt: f32,
        mode: MotionMode,
        target_progress: f32,
        target_color: Rgba,
        is_running: bool,
        is_expired: bool,
    ) -> bool {
        let dt = match mode {
            MotionMode::Expressive => raw_dt,
            MotionMode::Crisp => raw_dt * 1.65,
            MotionMode::Reduced => raw_dt * 100.0,
        };
        let mut dirty = false;

        let p_diff = target_progress - self.display_progress;
        if p_diff.abs() > 0.0008 {
            self.display_progress += p_diff * (1.0 - (-12.0 * dt).exp());
            dirty = true;
        } else {
            self.display_progress = target_progress;
        }

        let t_diff = self.tab_target - self.tab_pos;
        if t_diff.abs() > 0.004 {
            self.tab_pos += t_diff * (1.0 - (-18.0 * dt).exp());
            dirty = true;
        } else {
            self.tab_pos = self.tab_target;
        }

        let w_diff = self.bar_width_tgt - self.bar_width_cur;
        if w_diff.abs() > 0.25 {
            self.bar_width_cur += w_diff * (1.0 - (-14.0 * dt).exp());
            dirty = true;
        } else {
            self.bar_width_cur = self.bar_width_tgt;
        }

        if (self.press_scale - 1.0).abs() > 0.004 {
            self.press_scale += (1.0 - self.press_scale) * (1.0 - (-18.0 * dt).exp());
            dirty = true;
        } else {
            self.press_scale = 1.0;
        }

        if self.start_pulse_t < 1.0 {
            self.start_pulse_t = (self.start_pulse_t + raw_dt / 0.52).min(1.0);
            dirty = true;
        }

        let tgt = [
            target_color.r as f32,
            target_color.g as f32,
            target_color.b as f32,
        ];
        if !self.accent_seeded {
            self.accent_cur = tgt;
            self.accent_seeded = true;
        } else {
            let k = 1.0 - (-9.0 * dt).exp();
            for i in 0..3 {
                let d = tgt[i] - self.accent_cur[i];
                if d.abs() > 0.6 {
                    self.accent_cur[i] += d * k;
                    dirty = true;
                } else {
                    self.accent_cur[i] = tgt[i];
                }
            }
        }

        if (is_running || is_expired) && mode != MotionMode::Reduced {
            // Calm 3.5 s breathing cycle for ambient glow behind dial.
            self.breath_phase = (self.breath_phase + raw_dt * (std::f32::consts::TAU / 3.5))
                % std::f32::consts::TAU;
            dirty = true;
        }

        if self.ripple_active {
            self.ripple_t += raw_dt * 0.72;
            dirty = true;
            if self.ripple_t >= 1.0 {
                self.ripple_active = false;
                self.ripple_t = 0.0;
            }
        }

        dirty
    }

    pub fn needs_tick(
        &self,
        mode: MotionMode,
        target_progress: f32,
        target_color: Rgba,
        is_running: bool,
        is_expired: bool,
    ) -> bool {
        if (is_running || is_expired) && mode != MotionMode::Reduced {
            return true;
        }
        if self.ripple_active
            || self.start_pulse_t < 1.0
            || (target_progress - self.display_progress).abs() > 0.0008
            || (self.tab_target - self.tab_pos).abs() > 0.004
            || (self.bar_width_tgt - self.bar_width_cur).abs() > 0.25
            || (self.press_scale - 1.0).abs() > 0.004
        {
            return true;
        }
        if self.accent_seeded
            && ((target_color.r as f32 - self.accent_cur[0]).abs() > 0.6
                || (target_color.g as f32 - self.accent_cur[1]).abs() > 0.6
                || (target_color.b as f32 - self.accent_cur[2]).abs() > 0.6)
        {
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_anim_settles_when_idle() {
        let mut a = TimerAnimState::default();
        let col = Rgba::new(0x34, 0xD3, 0x99, 255);
        a.set_bar_width_target(30.0);
        a.set_bar_width_target(78.0);
        a.tab_target = 1.0;
        a.trigger_press(MotionMode::Expressive);
        a.trigger_start_pulse(MotionMode::Expressive);
        for _ in 0..95 {
            a.step_dt(0.016, MotionMode::Expressive, 0.5, col, false, false);
        }
        assert!(!a.needs_tick(MotionMode::Expressive, 0.5, col, false, false));
        assert!((a.display_progress - 0.5).abs() < 0.01);
        assert!((a.tab_pos - 1.0).abs() < 0.01);
        assert!((a.bar_width_cur - 78.0).abs() < 0.3);
        assert_eq!(a.start_pulse_t, 1.0);
    }
}
