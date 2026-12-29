//! Smooth `60 fps` animation state for the centered Spotlight launcher (`0%` CPU when idle).

use std::time::Instant;

use crate::render::anim::MotionMode;

#[derive(Debug, Clone)]
pub struct SpotlightAnimState {
    pub sel_y_cur: f32,
    pub sel_y_tgt: f32,
    pub sel_y_seeded: bool,
    pub preview_pop_t: f32,
    pub shimmer_phase: f32,
    pub caret_phase: f32,
    pub close_active: bool,
    pub close_elapsed: f32,
    pub close_dur: f32,
    last_tick: Option<Instant>,
}

impl Default for SpotlightAnimState {
    fn default() -> Self {
        Self {
            sel_y_cur: 0.0,
            sel_y_tgt: 0.0,
            sel_y_seeded: false,
            preview_pop_t: 1.0,
            shimmer_phase: 0.0,
            caret_phase: 0.0,
            close_active: false,
            close_elapsed: 0.0,
            close_dur: 0.135,
            last_tick: None,
        }
    }
}

impl SpotlightAnimState {
    pub fn reset_on_open(&mut self, mode: MotionMode) {
        self.sel_y_seeded = false;
        self.preview_pop_t = if mode == MotionMode::Reduced {
            1.0
        } else {
            0.0
        };
        self.caret_phase = 0.0;
        self.close_active = false;
        self.close_elapsed = 0.0;
        self.last_tick = None;
    }

    pub fn set_selection_index(&mut self, idx: usize, mode: MotionMode) {
        let tgt = idx as f32;
        if !self.sel_y_seeded {
            self.sel_y_cur = tgt;
            self.sel_y_seeded = true;
        }
        if (tgt - self.sel_y_tgt).abs() > 0.01 && mode != MotionMode::Reduced {
            self.preview_pop_t = 0.0;
        }
        self.sel_y_tgt = tgt;
    }

    pub fn begin_close(&mut self, mode: MotionMode) {
        let dur_ms = mode.scaled_ms(135);
        if dur_ms == 0 {
            self.close_active = false;
            self.close_elapsed = 0.0;
            self.close_dur = 0.0;
            return;
        }
        self.close_active = true;
        self.close_elapsed = 0.0;
        self.close_dur = (dur_ms as f32 / 1000.0).max(0.06);
        self.last_tick = Some(Instant::now());
    }

    pub fn preview_scale(&self) -> f32 {
        let t = self.preview_pop_t.clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        0.965 + 0.035 * ease
    }

    pub fn caret_alpha(&self) -> f32 {
        // Crisp smooth pulse while keeping peak visibility.
        0.35 + 0.65 * (0.5 + 0.5 * (self.caret_phase * 5.6).cos())
    }

    /// Steps animations. Returns `(needs_redraw, close_finished)`.
    pub fn step(&mut self, mode: MotionMode, is_loading: bool) -> (bool, bool) {
        let now = Instant::now();
        let raw_dt = self
            .last_tick
            .map(|p| now.duration_since(p).as_secs_f32().clamp(0.001, 0.05))
            .unwrap_or(0.016);
        self.last_tick = Some(now);
        self.step_dt(raw_dt, mode, is_loading)
    }

    pub fn step_dt(&mut self, raw_dt: f32, mode: MotionMode, is_loading: bool) -> (bool, bool) {
        let mut dirty = false;
        let mut close_done = false;

        if self.close_active {
            self.close_elapsed += raw_dt;
            if self.close_elapsed >= self.close_dur {
                self.close_active = false;
                close_done = true;
            }
            return (false, close_done);
        }

        let dt = match mode {
            MotionMode::Expressive => raw_dt,
            MotionMode::Crisp => raw_dt * 1.5,
            MotionMode::Reduced => raw_dt * 100.0,
        };

        let y_diff = self.sel_y_tgt - self.sel_y_cur;
        if y_diff.abs() > 0.008 {
            self.sel_y_cur += y_diff * (1.0 - (-20.0 * dt).exp());
            dirty = true;
        } else {
            self.sel_y_cur = self.sel_y_tgt;
        }

        if self.preview_pop_t < 1.0 {
            self.preview_pop_t = (self.preview_pop_t + raw_dt / 0.14).min(1.0);
            dirty = true;
        }

        if is_loading && mode != MotionMode::Reduced {
            self.shimmer_phase = (self.shimmer_phase + raw_dt * 1.65) % 1.0;
            dirty = true;
        }

        if mode != MotionMode::Reduced {
            self.caret_phase = (self.caret_phase + raw_dt) % 60.0;
            dirty = true;
        }

        (dirty, false)
    }

    pub fn needs_tick(&self, mode: MotionMode, is_loading: bool, popup_open: bool) -> bool {
        if self.close_active {
            return true;
        }
        if !popup_open {
            return false;
        }
        if mode != MotionMode::Reduced {
            return true;
        }
        is_loading || self.preview_pop_t < 1.0 || (self.sel_y_tgt - self.sel_y_cur).abs() > 0.008
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotlight_anim_glides_and_closes_cleanly() {
        let mut a = SpotlightAnimState::default();
        a.reset_on_open(MotionMode::Expressive);
        a.set_selection_index(0, MotionMode::Expressive);
        a.set_selection_index(3, MotionMode::Expressive);
        for _ in 0..45 {
            a.step_dt(0.016, MotionMode::Expressive, false);
        }
        assert!((a.sel_y_cur - 3.0).abs() < 0.05);
        assert_eq!(a.preview_pop_t, 1.0);

        a.begin_close(MotionMode::Expressive);
        assert!(a.close_active);
        let mut finished = false;
        for _ in 0..12 {
            if a.step_dt(0.016, MotionMode::Expressive, false).1 {
                finished = true;
                break;
            }
        }
        assert!(finished);
        assert!(!a.close_active);
    }

    #[test]
    fn reduced_mode_idles_immediately() {
        let mut a = SpotlightAnimState::default();
        a.reset_on_open(MotionMode::Reduced);
        assert!(!a.needs_tick(MotionMode::Reduced, false, true));
    }
}
