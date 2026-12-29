//! Purposeful, auto-idling animation state for the Clipboard widget (`0%` CPU at rest).
//!
//! Covers only meaningful transitions:
//! - Sliding frosted pill across `All · Text · Links · Images · Files`
//! - Exponential smooth horizontal scroll glide
//! - Subtle hovered card lift (`0..=2 DIP`) & footer icon opacity fade
//! - Tactile Pushpin pop bounce (`0.85 -> 1.18 -> 1.0`)
//! - Brief toast fade-in/out & subtle search caret blink

use std::time::Instant;

use crate::render::anim::MotionMode;

#[derive(Debug, Clone)]
pub struct ClipboardAnimState {
    pub tab_x: f32,
    pub tab_w: f32,
    pub tab_x_target: f32,
    pub tab_w_target: f32,
    pub tab_seeded: bool,

    pub scroll_x: f32,
    pub scroll_x_target: f32,

    pub hover_card_id: Option<u64>,
    pub hover_lift_t: f32,

    pub pin_pop_id: Option<u64>,
    pub pin_pop_t: f32,

    pub toast_remaining_s: f32,
    pub caret_phase: f32,
    last_tick: Option<Instant>,
}

impl Default for ClipboardAnimState {
    fn default() -> Self {
        Self {
            tab_x: 0.0,
            tab_w: 44.0,
            tab_x_target: 0.0,
            tab_w_target: 44.0,
            tab_seeded: false,
            scroll_x: 0.0,
            scroll_x_target: 0.0,
            hover_card_id: None,
            hover_lift_t: 0.0,
            pin_pop_id: None,
            pin_pop_t: 1.0,
            toast_remaining_s: 0.0,
            caret_phase: 0.0,
            last_tick: None,
        }
    }
}

impl ClipboardAnimState {
    pub fn reset_tick(&mut self) {
        self.last_tick = None;
    }

    pub fn set_tab_target(&mut self, x: f32, w: f32) {
        if !self.tab_seeded {
            self.tab_x = x;
            self.tab_w = w;
            self.tab_seeded = true;
        }
        self.tab_x_target = x;
        self.tab_w_target = w;
    }

    pub fn trigger_pin_pop(&mut self, id: u64, mode: MotionMode) {
        if mode != MotionMode::Reduced {
            self.pin_pop_id = Some(id);
            self.pin_pop_t = 0.0;
        }
    }

    pub fn show_toast(&mut self) {
        self.toast_remaining_s = 1.6;
    }

    /// Returns tactile pushpin scale bounce (`1.0 -> 1.24 -> 0.96 -> 1.0`).
    pub fn pin_scale_for(&self, id: u64) -> f32 {
        if self.pin_pop_id != Some(id) || self.pin_pop_t >= 1.0 {
            return 1.0;
        }
        let s = (self.pin_pop_t * std::f32::consts::PI * 1.5).sin() * (1.0 - self.pin_pop_t * 0.55);
        1.0 + s * 0.28
    }

    pub fn hover_lift_for(&self, id: u64) -> f32 {
        if self.hover_card_id == Some(id) {
            self.hover_lift_t
        } else {
            0.0
        }
    }

    pub fn toast_alpha(&self) -> f32 {
        if self.toast_remaining_s <= 0.0 {
            0.0
        } else if self.toast_remaining_s < 0.35 {
            (self.toast_remaining_s / 0.35).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    pub fn step(
        &mut self,
        mode: MotionMode,
        hovered_card: Option<u64>,
        search_focused: bool,
    ) -> bool {
        let now = Instant::now();
        let dt = self
            .last_tick
            .map(|p| now.duration_since(p).as_secs_f32().clamp(0.001, 0.05))
            .unwrap_or(0.016);
        self.last_tick = Some(now);
        self.step_dt(dt, mode, hovered_card, search_focused)
    }

    pub fn step_dt(
        &mut self,
        raw_dt: f32,
        mode: MotionMode,
        hovered_card: Option<u64>,
        search_focused: bool,
    ) -> bool {
        let dt = match mode {
            MotionMode::Expressive => raw_dt,
            MotionMode::Crisp => raw_dt * 1.6,
            MotionMode::Reduced => raw_dt * 100.0,
        };
        let mut dirty = false;

        if self.hover_card_id != hovered_card {
            self.hover_card_id = hovered_card;
            self.hover_lift_t = if hovered_card.is_some() { 0.1 } else { 0.0 };
            dirty = true;
        }
        let lift_tgt = if self.hover_card_id.is_some() {
            1.0
        } else {
            0.0
        };
        if (self.hover_lift_t - lift_tgt).abs() > 0.008 {
            self.hover_lift_t += (lift_tgt - self.hover_lift_t) * (1.0 - (-16.0 * dt).exp());
            dirty = true;
        } else {
            self.hover_lift_t = lift_tgt;
        }

        let k_tab = 1.0 - (-18.0 * dt).exp();
        if (self.tab_x_target - self.tab_x).abs() > 0.25 {
            self.tab_x += (self.tab_x_target - self.tab_x) * k_tab;
            dirty = true;
        } else {
            self.tab_x = self.tab_x_target;
        }
        if (self.tab_w_target - self.tab_w).abs() > 0.25 {
            self.tab_w += (self.tab_w_target - self.tab_w) * k_tab;
            dirty = true;
        } else {
            self.tab_w = self.tab_w_target;
        }

        if (self.scroll_x_target - self.scroll_x).abs() > 0.35 {
            self.scroll_x += (self.scroll_x_target - self.scroll_x) * (1.0 - (-14.0 * dt).exp());
            dirty = true;
        } else {
            self.scroll_x = self.scroll_x_target;
        }

        if self.pin_pop_t < 1.0 {
            self.pin_pop_t = (self.pin_pop_t + raw_dt / 0.28).min(1.0);
            if self.pin_pop_t >= 1.0 {
                self.pin_pop_id = None;
            }
            dirty = true;
        }

        if self.toast_remaining_s > 0.0 {
            self.toast_remaining_s = (self.toast_remaining_s - raw_dt).max(0.0);
            dirty = true;
        }

        if search_focused && mode != MotionMode::Reduced {
            self.caret_phase = (self.caret_phase + raw_dt * 3.1) % std::f32::consts::TAU;
            dirty = true;
        }

        dirty
    }

    pub fn needs_tick(&self, mode: MotionMode, search_focused: bool) -> bool {
        if search_focused && mode != MotionMode::Reduced {
            return true;
        }
        let lift_tgt = if self.hover_card_id.is_some() {
            1.0
        } else {
            0.0
        };
        (self.tab_x_target - self.tab_x).abs() > 0.25
            || (self.tab_w_target - self.tab_w).abs() > 0.25
            || (self.scroll_x_target - self.scroll_x).abs() > 0.35
            || (self.hover_lift_t - lift_tgt).abs() > 0.008
            || self.pin_pop_t < 1.0
            || self.toast_remaining_s > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_anim_slides_glides_and_settles_to_idle() {
        let mut a = ClipboardAnimState::default();
        a.set_tab_target(14.0, 40.0);
        a.set_tab_target(62.0, 48.0);
        a.scroll_x_target = 180.0;
        a.trigger_pin_pop(7, MotionMode::Expressive);
        assert!(a.needs_tick(MotionMode::Expressive, false));

        for _ in 0..90 {
            a.step_dt(0.016, MotionMode::Expressive, None, false);
        }
        assert!(!a.needs_tick(MotionMode::Expressive, false));
        assert!((a.tab_x - 62.0).abs() < 0.3);
        assert!((a.scroll_x - 180.0).abs() < 0.4);
        assert_eq!(a.pin_scale_for(7), 1.0);
    }
}
