//! Smooth animation state for the dynamic Weather top-bar icon and atmospheric popup.
//! Supports gentle ambient bar cadence (`~12 fps`), full `60 fps` popup scenes, and `0%` CPU in `Reduced` mode.

use std::time::Instant;

use crate::render::anim::MotionMode;
use crate::render::glass::Rgba;
use crate::widgets::weather::WmoKind;

#[derive(Debug, Clone)]
pub struct WeatherAnimState {
    pub phase: f32,
    pub refresh_spin_deg: f32,
    pub spark_reveal: f32,
    pub search_expand: f32,
    pub bar_width_cur: f32,
    pub bar_width_tgt: f32,
    pub bar_width_seeded: bool,
    pub sky_top_cur: [f32; 3],
    pub sky_bot_cur: [f32; 3],
    pub sky_seeded: bool,
    last_tick: Option<Instant>,
}

impl Default for WeatherAnimState {
    fn default() -> Self {
        Self {
            phase: 0.0,
            refresh_spin_deg: 0.0,
            spark_reveal: 1.0,
            search_expand: 0.0,
            bar_width_cur: 30.0,
            bar_width_tgt: 30.0,
            bar_width_seeded: false,
            sky_top_cur: [0x1E as f32, 0x2A as f32, 0x42 as f32],
            sky_bot_cur: [0x12 as f32, 0x16 as f32, 0x24 as f32],
            sky_seeded: false,
            last_tick: None,
        }
    }
}

/// Target atmospheric gradient pair `(top_rgb, bottom_rgb)` for condition & day/night.
pub fn sky_palette(kind: WmoKind, is_day: bool) -> (Rgba, Rgba) {
    match (kind, is_day) {
        (WmoKind::Clear, true) => (
            Rgba::new(0x1D, 0x5E, 0x9C, 255),
            Rgba::new(0x3D, 0x35, 0x24, 255),
        ),
        (WmoKind::Clear, false) => (
            Rgba::new(0x0D, 0x15, 0x32, 255),
            Rgba::new(0x1E, 0x18, 0x38, 255),
        ),
        (WmoKind::PartlyCloudy, true) => (
            Rgba::new(0x28, 0x4B, 0x6E, 255),
            Rgba::new(0x25, 0x2C, 0x38, 255),
        ),
        (WmoKind::PartlyCloudy, false) => (
            Rgba::new(0x17, 0x22, 0x3A, 255),
            Rgba::new(0x18, 0x1C, 0x2A, 255),
        ),
        (WmoKind::Cloudy, _) => (
            Rgba::new(0x2A, 0x33, 0x42, 255),
            Rgba::new(0x1E, 0x23, 0x2C, 255),
        ),
        (WmoKind::Fog, _) => (
            Rgba::new(0x36, 0x3E, 0x4A, 255),
            Rgba::new(0x22, 0x27, 0x30, 255),
        ),
        (WmoKind::Drizzle, _) => (
            Rgba::new(0x1D, 0x39, 0x4E, 255),
            Rgba::new(0x16, 0x22, 0x30, 255),
        ),
        (WmoKind::Rain, _) => (
            Rgba::new(0x16, 0x31, 0x4A, 255),
            Rgba::new(0x12, 0x1D, 0x2D, 255),
        ),
        (WmoKind::Snow, _) => (
            Rgba::new(0x2B, 0x43, 0x5C, 255),
            Rgba::new(0x23, 0x2E, 0x3E, 255),
        ),
        (WmoKind::Thunderstorm, _) => (
            Rgba::new(0x19, 0x1D, 0x3A, 255),
            Rgba::new(0x14, 0x15, 0x28, 255),
        ),
    }
}

impl WeatherAnimState {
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

    pub fn trigger_popup_open(&mut self, mode: MotionMode) {
        self.spark_reveal = if mode == MotionMode::Reduced {
            1.0
        } else {
            0.0
        };
        self.last_tick = None;
    }

    pub fn current_sky(&self, kind: WmoKind, is_day: bool) -> (Rgba, Rgba) {
        if !self.sky_seeded {
            return sky_palette(kind, is_day);
        }
        let mk = |arr: [f32; 3]| {
            Rgba::new(
                arr[0].round().clamp(0.0, 255.0) as u8,
                arr[1].round().clamp(0.0, 255.0) as u8,
                arr[2].round().clamp(0.0, 255.0) as u8,
                255,
            )
        };
        (mk(self.sky_top_cur), mk(self.sky_bot_cur))
    }

    /// Brief tasteful double lightning flash intensity in `[0.0, 1.0]` for thunderstorms.
    pub fn lightning_flash(&self) -> f32 {
        let cyc = self.phase % 6.4;
        if (5.6..5.74).contains(&cyc) {
            1.0 - ((cyc - 5.67).abs() / 0.07).min(1.0)
        } else if (5.84..5.96).contains(&cyc) {
            0.72 * (1.0 - ((cyc - 5.90).abs() / 0.06).min(1.0))
        } else {
            0.0
        }
    }

    pub fn step(
        &mut self,
        mode: MotionMode,
        kind: WmoKind,
        is_day: bool,
        is_refreshing: bool,
        search_open: bool,
        popup_open: bool,
    ) -> (bool, bool) {
        let now = Instant::now();
        let raw_dt = self
            .last_tick
            .map(|p| now.duration_since(p).as_secs_f32().clamp(0.005, 0.12))
            .unwrap_or(if popup_open { 0.016 } else { 0.08 });
        self.last_tick = Some(now);
        self.step_dt(
            raw_dt,
            mode,
            kind,
            is_day,
            is_refreshing,
            search_open,
            popup_open,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step_dt(
        &mut self,
        raw_dt: f32,
        mode: MotionMode,
        kind: WmoKind,
        is_day: bool,
        is_refreshing: bool,
        search_open: bool,
        popup_open: bool,
    ) -> (bool, bool) {
        let mut bar_dirty = false;
        let mut pop_dirty = false;

        let dt = match mode {
            MotionMode::Expressive => raw_dt,
            MotionMode::Crisp => raw_dt * 1.4,
            MotionMode::Reduced => raw_dt * 100.0,
        };

        if mode != MotionMode::Reduced {
            self.phase = (self.phase + raw_dt) % 3600.0;
            bar_dirty = true;
            if popup_open {
                pop_dirty = true;
            }
        }

        if is_refreshing {
            self.refresh_spin_deg = (self.refresh_spin_deg + raw_dt * 420.0) % 360.0;
            pop_dirty = popup_open;
        } else if self.refresh_spin_deg > 0.5 {
            self.refresh_spin_deg *= (1.0 - 12.0 * dt).max(0.0);
            if self.refresh_spin_deg < 1.0 {
                self.refresh_spin_deg = 0.0;
            }
            pop_dirty = popup_open;
        }

        if self.spark_reveal < 1.0 {
            self.spark_reveal = (self.spark_reveal + raw_dt / 0.38).min(1.0);
            pop_dirty = popup_open;
        }

        let s_tgt = if search_open { 1.0 } else { 0.0 };
        if (s_tgt - self.search_expand).abs() > 0.01 {
            self.search_expand += (s_tgt - self.search_expand) * (1.0 - (-15.0 * dt).exp());
            pop_dirty = popup_open;
        } else {
            self.search_expand = s_tgt;
        }

        let w_diff = self.bar_width_tgt - self.bar_width_cur;
        if w_diff.abs() > 0.25 {
            self.bar_width_cur += w_diff * (1.0 - (-14.0 * dt).exp());
            bar_dirty = true;
        } else {
            self.bar_width_cur = self.bar_width_tgt;
        }

        let (top_c, bot_c) = sky_palette(kind, is_day);
        let t_tgt = [top_c.r as f32, top_c.g as f32, top_c.b as f32];
        let b_tgt = [bot_c.r as f32, bot_c.g as f32, bot_c.b as f32];
        if !self.sky_seeded {
            self.sky_top_cur = t_tgt;
            self.sky_bot_cur = b_tgt;
            self.sky_seeded = true;
        } else {
            let k = 1.0 - (-6.0 * dt).exp();
            for i in 0..3 {
                if (t_tgt[i] - self.sky_top_cur[i]).abs() > 0.6 {
                    self.sky_top_cur[i] += (t_tgt[i] - self.sky_top_cur[i]) * k;
                    pop_dirty = popup_open;
                } else {
                    self.sky_top_cur[i] = t_tgt[i];
                }
                if (b_tgt[i] - self.sky_bot_cur[i]).abs() > 0.6 {
                    self.sky_bot_cur[i] += (b_tgt[i] - self.sky_bot_cur[i]) * k;
                    pop_dirty = popup_open;
                } else {
                    self.sky_bot_cur[i] = b_tgt[i];
                }
            }
        }

        (bar_dirty, pop_dirty)
    }

    pub fn needs_tick(
        &self,
        mode: MotionMode,
        is_refreshing: bool,
        search_open: bool,
        has_weather_widget: bool,
    ) -> bool {
        if !has_weather_widget {
            return false;
        }
        if mode != MotionMode::Reduced {
            return true;
        }
        let s_tgt = if search_open { 1.0 } else { 0.0 };
        is_refreshing
            || self.spark_reveal < 1.0
            || (s_tgt - self.search_expand).abs() > 0.01
            || (self.bar_width_tgt - self.bar_width_cur).abs() > 0.25
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_mode_settles_and_idles() {
        let mut a = WeatherAnimState::default();
        a.set_bar_width_target(30.0);
        a.set_bar_width_target(68.0);
        a.trigger_popup_open(MotionMode::Reduced);
        a.step_dt(
            0.016,
            MotionMode::Reduced,
            WmoKind::Clear,
            true,
            false,
            false,
            true,
        );
        assert!(!a.needs_tick(MotionMode::Reduced, false, false, true));
        assert!((a.bar_width_cur - 68.0).abs() < 0.5);
        assert_eq!(a.spark_reveal, 1.0);
    }

    #[test]
    fn lightning_flash_stays_bounded() {
        let mut a = WeatherAnimState {
            phase: 5.67,
            ..Default::default()
        };
        assert!(a.lightning_flash() > 0.5);
        a.phase = 1.0;
        assert_eq!(a.lightning_flash(), 0.0);
    }
}
