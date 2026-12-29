//! Adaptive 60 FPS animation state for the Date & Time widget (top-bar pill + calendar popup).
//!
//! Automatically settles to idle (`is_idle() == true`) whenever no continuous or transient
//! animation is active, ensuring 0% idle CPU usage. Honors `MotionMode` (`Full`, `Reduced`, `Off`).

use std::time::Instant;

use crate::render::anim::{MotionMode, ease_out_cubic};

/// Continuous & transient animation state for the clock pill and calendar popup.
#[derive(Debug, Clone)]
pub struct ClockAnimState {
    /// Smoothed hover intensity on the top-bar clock pill (`0.0..=1.0`).
    pub bar_hover: f32,
    /// Smoothed open-indicator progress on the top-bar clock pill (`0.0..=1.0`).
    pub bar_open: f32,
    /// Micro-shift progress when the top-bar minute text rolls over (`0.0..=1.0`, `1.0` = settled).
    pub rollover_t: f32,
    /// Popup entrance settle progress (`0.0..=1.0`, `1.0` = settled).
    pub popup_enter: f32,
    /// Month transition progress (`0.0..=1.0`, `1.0` = settled).
    pub month_slide_t: f32,
    /// Direction of the active month transition (`-1` = prev, `+1` = next, `0` = today/zoom).
    pub month_slide_dir: f32,
    /// Continuous breathing phase in radians (used for today halo + subtle separator dot).
    pub pulse_phase: f32,
    /// Continuous fractional second (`0.0..60.0`) for smooth analog second-hand sweep.
    pub smooth_second: f32,
    /// Copy ISO confirmation timer (`0.0..=1.8` sec remaining; `0.0` = inactive).
    pub copied_remaining_sec: f32,
    /// Last displayed day cell hover index (`0..42`) for smooth gliding ring.
    pub hover_cell_x: f32,
    pub hover_cell_y: f32,
    pub hover_cell_alpha: f32,
    /// Last tick timestamp for frame-rate independent stepping.
    last_tick: Option<Instant>,
}

impl Default for ClockAnimState {
    fn default() -> Self {
        Self {
            bar_hover: 0.0,
            bar_open: 0.0,
            rollover_t: 1.0,
            popup_enter: 1.0,
            month_slide_t: 1.0,
            month_slide_dir: 0.0,
            pulse_phase: 0.0,
            smooth_second: 0.0,
            copied_remaining_sec: 0.0,
            hover_cell_x: 0.0,
            hover_cell_y: 0.0,
            hover_cell_alpha: 0.0,
            last_tick: None,
        }
    }
}

impl ClockAnimState {
    /// Triggers the subtle top-bar rollover transition when the formatted clock changes.
    pub fn trigger_rollover(&mut self) {
        self.rollover_t = 0.0;
    }

    /// Triggers popup entrance fade/settle and syncs initial second hand position.
    pub fn trigger_popup_open(&mut self, second: u16) {
        self.popup_enter = 0.0;
        self.smooth_second = second as f32;
        self.month_slide_t = 1.0;
        self.hover_cell_alpha = 0.0;
        self.last_tick = Some(Instant::now());
    }

    /// Triggers a directional month-change slide animation (`-1` prev, `+1` next, `0` today).
    pub fn trigger_month_slide(&mut self, dir: i8) {
        self.month_slide_t = 0.0;
        self.month_slide_dir = dir as f32;
    }

    /// Triggers the Copy ISO checkmark confirmation badge (`1.8 s` total).
    pub fn trigger_copied(&mut self) {
        self.copied_remaining_sec = 1.8;
    }

    /// Resets tick clock when pausing/closing popup so the next frame has a clean `dt`.
    pub fn reset_tick(&mut self) {
        self.last_tick = None;
    }

    /// Advances all animations using wall-clock delta time. Returns `(bar_dirty, popup_dirty)`.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        motion: MotionMode,
        bar_hovered: bool,
        popup_open: bool,
        wall_second: u16,
        wall_millis: u16,
        hover_cell_target: Option<(f32, f32)>,
    ) -> (bool, bool) {
        let now = Instant::now();
        let dt = self
            .last_tick
            .map(|t| now.duration_since(t).as_secs_f32().clamp(0.001, 0.05))
            .unwrap_or(0.016);
        self.last_tick = Some(now);
        self.step_dt(
            dt,
            motion,
            bar_hovered,
            popup_open,
            wall_second,
            wall_millis,
            hover_cell_target,
        )
    }

    /// Deterministic fixed-`dt` stepper for unit tests and frame stepping.
    #[allow(clippy::too_many_arguments)]
    pub fn step_dt(
        &mut self,
        dt: f32,
        motion: MotionMode,
        bar_hovered: bool,
        popup_open: bool,
        wall_second: u16,
        wall_millis: u16,
        hover_cell_target: Option<(f32, f32)>,
    ) -> (bool, bool) {
        let mut bar_dirty = false;
        let mut popup_dirty = false;

        let target_hover = if bar_hovered { 1.0 } else { 0.0 };
        let target_open = if popup_open { 1.0 } else { 0.0 };

        if matches!(motion, MotionMode::Reduced) {
            if (self.bar_hover - target_hover).abs() > 0.001 {
                self.bar_hover = target_hover;
                bar_dirty = true;
            }
            if (self.bar_open - target_open).abs() > 0.001 {
                self.bar_open = target_open;
                bar_dirty = true;
            }
            if self.rollover_t < 1.0 {
                self.rollover_t = 1.0;
                bar_dirty = true;
            }
            if self.popup_enter < 1.0 {
                self.popup_enter = 1.0;
                popup_dirty = true;
            }
            if self.month_slide_t < 1.0 {
                self.month_slide_t = 1.0;
                popup_dirty = true;
            }
            if self.copied_remaining_sec > 0.0 {
                self.copied_remaining_sec = (self.copied_remaining_sec - dt).max(0.0);
                popup_dirty = true;
            }
            let target_sec = wall_second as f32;
            if (self.smooth_second - target_sec).abs() > 0.01 {
                self.smooth_second = target_sec;
                if popup_open {
                    popup_dirty = true;
                }
            }
            if let Some((tx, ty)) = hover_cell_target {
                if (self.hover_cell_x - tx).abs() > 0.1
                    || (self.hover_cell_y - ty).abs() > 0.1
                    || self.hover_cell_alpha < 0.99
                {
                    self.hover_cell_x = tx;
                    self.hover_cell_y = ty;
                    self.hover_cell_alpha = 1.0;
                    popup_dirty = true;
                }
            } else if self.hover_cell_alpha > 0.001 {
                self.hover_cell_alpha = 0.0;
                popup_dirty = true;
            }
            return (bar_dirty, popup_dirty);
        }

        let lerp = |cur: f32, tgt: f32, speed: f32| -> f32 {
            let k = 1.0 - (-speed * dt).exp();
            let next = cur + (tgt - cur) * k;
            if (next - tgt).abs() < 0.004 {
                tgt
            } else {
                next
            }
        };

        let next_hover = lerp(self.bar_hover, target_hover, 16.0);
        if (next_hover - self.bar_hover).abs() > 0.0005 {
            self.bar_hover = next_hover;
            bar_dirty = true;
        }

        let next_open = lerp(self.bar_open, target_open, 14.0);
        if (next_open - self.bar_open).abs() > 0.0005 {
            self.bar_open = next_open;
            bar_dirty = true;
        }

        let dur_scale = (motion.scaled_ms(1000) as f32 / 1000.0).max(0.25);
        if self.rollover_t < 1.0 {
            self.rollover_t = (self.rollover_t + dt / (0.22 * dur_scale)).min(1.0);
            bar_dirty = true;
        }

        if popup_open {
            if self.popup_enter < 1.0 {
                self.popup_enter = (self.popup_enter + dt / (0.18 * dur_scale)).min(1.0);
                popup_dirty = true;
            }
            if self.month_slide_t < 1.0 {
                self.month_slide_t = (self.month_slide_t + dt / (0.24 * dur_scale)).min(1.0);
                popup_dirty = true;
            }

            // Smooth analog second hand + gentle today halo breathing in Expressive motion mode.
            if matches!(motion, MotionMode::Expressive) {
                let target_sec = wall_second as f32 + (wall_millis as f32 / 1000.0);
                if (self.smooth_second - target_sec).abs() > 0.002 {
                    self.smooth_second = target_sec;
                }
                self.pulse_phase =
                    (self.pulse_phase + dt * (std::f32::consts::TAU / 3.2)) % std::f32::consts::TAU;
                popup_dirty = true;
            } else {
                let target_sec = wall_second as f32;
                if (self.smooth_second - target_sec).abs() > 0.01 {
                    self.smooth_second = target_sec;
                    popup_dirty = true;
                }
            }

            if let Some((tx, ty)) = hover_cell_target {
                if self.hover_cell_alpha < 0.02 {
                    self.hover_cell_x = tx;
                    self.hover_cell_y = ty;
                } else {
                    self.hover_cell_x = lerp(self.hover_cell_x, tx, 22.0);
                    self.hover_cell_y = lerp(self.hover_cell_y, ty, 22.0);
                }
                let next_a = lerp(self.hover_cell_alpha, 1.0, 18.0);
                if (next_a - self.hover_cell_alpha).abs() > 0.001
                    || (self.hover_cell_x - tx).abs() > 0.1
                    || (self.hover_cell_y - ty).abs() > 0.1
                {
                    self.hover_cell_alpha = next_a;
                    popup_dirty = true;
                }
            } else if self.hover_cell_alpha > 0.001 {
                self.hover_cell_alpha = lerp(self.hover_cell_alpha, 0.0, 16.0);
                popup_dirty = true;
            }
        } else {
            self.popup_enter = 1.0;
            self.month_slide_t = 1.0;
            self.hover_cell_alpha = 0.0;
        }

        if self.copied_remaining_sec > 0.0 {
            self.copied_remaining_sec = (self.copied_remaining_sec - dt).max(0.0);
            if popup_open {
                popup_dirty = true;
            }
        }

        (bar_dirty, popup_dirty)
    }

    /// Returns true when no timer wakeups are needed (0% idle CPU).
    pub fn is_idle(&self, motion: MotionMode, bar_hovered: bool, popup_open: bool) -> bool {
        let target_hover = if bar_hovered { 1.0 } else { 0.0 };
        let target_open = if popup_open { 1.0 } else { 0.0 };
        let bar_settled = (self.bar_hover - target_hover).abs() < 0.005
            && (self.bar_open - target_open).abs() < 0.005
            && self.rollover_t >= 1.0;
        if !bar_settled {
            return false;
        }
        if !popup_open {
            return self.copied_remaining_sec <= 0.0;
        }
        // While the clock popup is open in Expressive mode, keep smooth second sweep + breathing halo alive.
        if matches!(motion, MotionMode::Expressive) {
            return false;
        }
        self.popup_enter >= 1.0
            && self.month_slide_t >= 1.0
            && self.copied_remaining_sec <= 0.0
            && self.hover_cell_alpha <= 0.005
    }

    /// Eased `0.0..=1.0` progress for the active month slide transition.
    pub fn month_slide_eased(&self) -> f32 {
        ease_out_cubic(self.month_slide_t.clamp(0.0, 1.0))
    }

    /// Opacity (`0.0..=1.0`) for the Copy ISO emerald checkmark feedback pill.
    pub fn copied_badge_alpha(&self) -> f32 {
        let rem = self.copied_remaining_sec;
        if rem <= 0.0 {
            0.0
        } else if rem < 0.3 {
            (rem / 0.3).clamp(0.0, 1.0)
        } else if rem > 1.6 {
            ((1.8 - rem) / 0.2).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    /// Gentle breathing factor (`0.0..=1.0`) for the today halo and subtle visual accents.
    pub fn breathe(&self) -> f32 {
        0.5 + 0.5 * self.pulse_phase.sin()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_anim_settles_to_idle_when_closed() {
        let mut a = ClockAnimState::default();
        assert!(a.is_idle(MotionMode::Expressive, false, false));

        a.trigger_rollover();
        assert!(!a.is_idle(MotionMode::Expressive, false, false));
        for _ in 0..30 {
            a.step_dt(0.016, MotionMode::Expressive, false, false, 10, 0, None);
        }
        assert!(a.is_idle(MotionMode::Expressive, false, false));
    }

    #[test]
    fn clock_anim_copied_badge_fades_in_holds_and_clears() {
        let mut a = ClockAnimState::default();
        a.trigger_copied();
        assert!(a.copied_badge_alpha() < 0.1);
        for _ in 0..20 {
            a.step_dt(0.016, MotionMode::Expressive, false, true, 12, 0, None);
        }
        assert!(a.copied_badge_alpha() > 0.9);
        for _ in 0..120 {
            a.step_dt(0.016, MotionMode::Expressive, false, true, 12, 0, None);
        }
        assert_eq!(a.copied_badge_alpha(), 0.0);
    }

    #[test]
    fn reduced_mode_settles_while_popup_open() {
        let mut a = ClockAnimState::default();
        a.trigger_popup_open(30);
        for _ in 0..30 {
            a.step_dt(0.016, MotionMode::Reduced, false, true, 30, 500, None);
        }
        assert!(a.is_idle(MotionMode::Reduced, false, true));
    }
}
