//! Adaptive 60 FPS animation state for the Control Center widget & top-bar connectivity icons.
//!
//! Drives:
//! - Signature **Bluetooth connect spin burst** (`0° -> 360°`, scale pop, white -> electric cyan)
//! - Smooth **header toggle switch** knob slide & track color cross-fade (`Wi-Fi`, `Bluetooth`)
//! - Tactile **tile press bounce** (`1.0 -> 0.94 -> 1.0`) & active tint cross-fade (`Focus/Awake/Night/Project`)
//! - Clipped directional **subpage slide + fade** (`Main <-> Wi-Fi / BT / Mixer`)
//! - Rotating **refresh icon** & connecting row **shimmer + spinner**
//!
//! Automatically settles to idle (`is_idle() == true`) ensuring 0% idle CPU usage.

use std::time::Instant;

use crate::render::anim::{MotionMode, ease_out_cubic};

/// Continuous & transient animation state for Control Center & top-bar connectivity icons.
#[derive(Debug, Clone)]
pub struct CcAnimState {
    pub bar_hover: f32,
    pub bar_open: f32,
    pub bt_burst_t: f32,
    pub bt_color_t: f32,
    pub spinner_rad: f32,
    pub shimmer_t: f32,
    pub page_slide_t: f32,
    pub page_slide_dir: f32,
    /// Animated header toggle knob position (`0.0` = Off, `1.0` = On).
    pub wifi_toggle_t: f32,
    pub bt_toggle_t: f32,
    /// Smooth active color cross-fade for 2×2 utility tiles (`Focus`, `Awake`, `Night`, `Project`).
    pub tile_active_t: [f32; 4],
    /// Brief tactile press bounce progress (`0.0` = pressed, `1.0` = settled).
    pub press_t: f32,
    last_tick: Option<Instant>,
}

impl Default for CcAnimState {
    fn default() -> Self {
        Self {
            bar_hover: 0.0,
            bar_open: 0.0,
            bt_burst_t: 1.0,
            bt_color_t: 0.0,
            spinner_rad: 0.0,
            shimmer_t: 0.0,
            page_slide_t: 1.0,
            page_slide_dir: 1.0,
            wifi_toggle_t: 0.0,
            bt_toggle_t: 0.0,
            tile_active_t: [0.0; 4],
            press_t: 1.0,
            last_tick: None,
        }
    }
}

impl CcAnimState {
    pub fn reset_tick(&mut self) {
        self.last_tick = None;
    }

    /// Triggers the signature fast Bluetooth spin + scale pop + cyan-blue color morph!
    pub fn trigger_bt_connected_burst(&mut self) {
        self.bt_burst_t = 0.0;
        self.last_tick = Some(Instant::now());
    }

    /// Triggers a smooth directional subpage slide transition (`+1` forward, `-1` back).
    pub fn trigger_page_slide(&mut self, dir: i8) {
        self.page_slide_t = 0.0;
        self.page_slide_dir = dir as f32;
        self.last_tick = Some(Instant::now());
    }

    /// Triggers a brief tactile press/bounce feedback animation.
    pub fn trigger_press(&mut self) {
        self.press_t = 0.0;
        self.last_tick = Some(Instant::now());
    }

    /// Seeds toggle/tile states on popup open so they don't sweep from 0 on initial open.
    pub fn seed_controls(&mut self, wifi_on: bool, bt_on: bool, tiles: [bool; 4]) {
        self.wifi_toggle_t = if wifi_on { 1.0 } else { 0.0 };
        self.bt_toggle_t = if bt_on { 1.0 } else { 0.0 };
        for i in 0..4 {
            self.tile_active_t[i] = if tiles[i] { 1.0 } else { 0.0 };
        }
    }

    /// Advances all active animations using wall-clock delta time. Returns `(bar_dirty, popup_dirty)`.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        motion: MotionMode,
        bar_hovered: bool,
        popup_open: bool,
        bt_connected: bool,
        bt_connecting: bool,
        any_busy_or_scanning: bool,
        wifi_on: bool,
        bt_on: bool,
        tiles: [bool; 4],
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
            bt_connected,
            bt_connecting,
            any_busy_or_scanning,
            wifi_on,
            bt_on,
            tiles,
        )
    }

    /// Deterministic fixed-`dt` stepper for tests and frame stepping.
    #[allow(clippy::too_many_arguments)]
    pub fn step_dt(
        &mut self,
        dt: f32,
        motion: MotionMode,
        bar_hovered: bool,
        popup_open: bool,
        bt_connected: bool,
        bt_connecting: bool,
        any_busy_or_scanning: bool,
        wifi_on: bool,
        bt_on: bool,
        tiles: [bool; 4],
    ) -> (bool, bool) {
        let mut bar_dirty = false;
        let mut popup_dirty = false;

        let tgt_hov = if bar_hovered { 1.0 } else { 0.0 };
        let tgt_open = if popup_open { 1.0 } else { 0.0 };
        let tgt_bt_col = if bt_connected { 1.0 } else { 0.0 };
        let tgt_wt = if wifi_on { 1.0 } else { 0.0 };
        let tgt_bt = if bt_on { 1.0 } else { 0.0 };

        if matches!(motion, MotionMode::Reduced) {
            if (self.bar_hover - tgt_hov).abs() > 0.005 {
                self.bar_hover = tgt_hov;
                bar_dirty = true;
            }
            if (self.bar_open - tgt_open).abs() > 0.005 {
                self.bar_open = tgt_open;
                bar_dirty = true;
            }
            if (self.bt_color_t - tgt_bt_col).abs() > 0.005 {
                self.bt_color_t = tgt_bt_col;
                bar_dirty = true;
            }
            self.wifi_toggle_t = tgt_wt;
            self.bt_toggle_t = tgt_bt;
            for i in 0..4 {
                self.tile_active_t[i] = if tiles[i] { 1.0 } else { 0.0 };
            }
            self.bt_burst_t = 1.0;
            self.page_slide_t = 1.0;
            self.press_t = 1.0;
            return (bar_dirty, popup_dirty);
        }

        let lerp = |cur: f32, tgt: f32, speed: f32| -> (f32, bool) {
            let k = 1.0 - (-speed * dt).exp();
            let next = cur + (tgt - cur) * k;
            if (next - tgt).abs() < 0.004 {
                (tgt, (cur - tgt).abs() >= 0.004)
            } else {
                (next, true)
            }
        };

        let (nh, dh) = lerp(self.bar_hover, tgt_hov, 16.0);
        let (no, do_) = lerp(self.bar_open, tgt_open, 14.0);
        let (nb, db) = lerp(
            self.bt_color_t,
            tgt_bt_col,
            if bt_connected { 8.5 } else { 6.0 },
        );
        self.bar_hover = nh;
        self.bar_open = no;
        self.bt_color_t = nb;
        if dh || do_ || db {
            bar_dirty = true;
        }

        if popup_open {
            let (nwt, dwt) = lerp(self.wifi_toggle_t, tgt_wt, 18.0);
            let (nbt, dbt) = lerp(self.bt_toggle_t, tgt_bt, 18.0);
            self.wifi_toggle_t = nwt;
            self.bt_toggle_t = nbt;
            if dwt || dbt {
                popup_dirty = true;
            }
            for (i, &is_on) in tiles.iter().enumerate() {
                let tgt = if is_on { 1.0 } else { 0.0 };
                let (nt, d_t) = lerp(self.tile_active_t[i], tgt, 15.0);
                self.tile_active_t[i] = nt;
                if d_t {
                    popup_dirty = true;
                }
            }
        }

        let dur_scale = (motion.scaled_ms(1000) as f32 / 1000.0).max(0.3);
        if self.bt_burst_t < 1.0 {
            self.bt_burst_t = (self.bt_burst_t + dt / (0.48 * dur_scale)).min(1.0);
            bar_dirty = true;
            if popup_open {
                popup_dirty = true;
            }
        }

        if popup_open && self.page_slide_t < 1.0 {
            self.page_slide_t = (self.page_slide_t + dt / (0.22 * dur_scale)).min(1.0);
            popup_dirty = true;
        }

        if popup_open && self.press_t < 1.0 {
            self.press_t = (self.press_t + dt / (0.16 * dur_scale)).min(1.0);
            popup_dirty = true;
        }

        if bt_connecting || any_busy_or_scanning {
            self.spinner_rad = (self.spinner_rad + dt * 5.6) % std::f32::consts::TAU;
            self.shimmer_t = (self.shimmer_t + dt * 1.15) % 1.0;
            if bt_connecting {
                bar_dirty = true;
            }
            if popup_open {
                popup_dirty = true;
            }
        }

        (bar_dirty, popup_dirty)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn is_idle(
        &self,
        motion: MotionMode,
        bar_hovered: bool,
        popup_open: bool,
        bt_connected: bool,
        bt_connecting: bool,
        any_busy_or_scanning: bool,
        wifi_on: bool,
        bt_on: bool,
        tiles: [bool; 4],
    ) -> bool {
        let tgt_hov = if bar_hovered { 1.0 } else { 0.0 };
        let tgt_open = if popup_open { 1.0 } else { 0.0 };
        let tgt_bt_col = if bt_connected { 1.0 } else { 0.0 };
        let bar_settled = (self.bar_hover - tgt_hov).abs() < 0.005
            && (self.bar_open - tgt_open).abs() < 0.005
            && (self.bt_color_t - tgt_bt_col).abs() < 0.005
            && self.bt_burst_t >= 1.0;
        if !bar_settled {
            return false;
        }
        if matches!(motion, MotionMode::Reduced) {
            return true;
        }
        if bt_connecting {
            return false;
        }
        if !popup_open {
            return true;
        }
        let tgt_wt = if wifi_on { 1.0 } else { 0.0 };
        let tgt_bt = if bt_on { 1.0 } else { 0.0 };
        let tiles_ok = tiles
            .iter()
            .enumerate()
            .all(|(i, &on)| (self.tile_active_t[i] - if on { 1.0 } else { 0.0 }).abs() < 0.005);
        self.page_slide_t >= 1.0
            && self.press_t >= 1.0
            && (self.wifi_toggle_t - tgt_wt).abs() < 0.005
            && (self.bt_toggle_t - tgt_bt).abs() < 0.005
            && tiles_ok
            && !any_busy_or_scanning
    }

    /// Returns `(rotation_deg, scale)` for the top-bar Bluetooth connect fast-spin celebration.
    pub fn bt_spin_transform(&self) -> (f32, f32) {
        if self.bt_burst_t >= 1.0 {
            return (0.0, 1.0);
        }
        let e = ease_out_cubic(self.bt_burst_t.clamp(0.0, 1.0));
        let deg = e * 360.0;
        let pop = 1.0 + (self.bt_burst_t * std::f32::consts::PI).sin() * 0.22;
        (deg, pop)
    }

    /// Returns `(dx_dip, alpha)` for the directional subpage slide + fade transition.
    pub fn page_slide_transform(&self) -> (f32, f32) {
        let e = ease_out_cubic(self.page_slide_t.clamp(0.0, 1.0));
        let dx = self.page_slide_dir * (1.0 - e) * 26.0;
        let alpha = 0.20 + 0.80 * e;
        (dx, alpha)
    }

    /// Returns tactile press scale (`1.0 -> 0.94 -> 1.0`) for clicked tiles/buttons.
    pub fn press_scale(&self) -> f32 {
        if self.press_t >= 1.0 {
            return 1.0;
        }
        1.0 - (self.press_t * std::f32::consts::PI).sin() * 0.06
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bt_connect_burst_spins_360_pops_and_settles_to_idle() {
        let mut a = CcAnimState::default();
        assert!(a.is_idle(
            MotionMode::Expressive,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            [false; 4]
        ));

        a.trigger_bt_connected_burst();
        let (deg0, sc0) = a.bt_spin_transform();
        assert_eq!(deg0, 0.0);
        assert!((sc0 - 1.0).abs() < 0.01);

        for _ in 0..10 {
            a.step_dt(
                0.016,
                MotionMode::Expressive,
                false,
                false,
                true,
                false,
                false,
                false,
                true,
                [false; 4],
            );
        }
        let (deg_mid, sc_mid) = a.bt_spin_transform();
        assert!(deg_mid > 120.0 && deg_mid < 360.0);
        assert!(sc_mid > 1.05);

        for _ in 0..60 {
            a.step_dt(
                0.016,
                MotionMode::Expressive,
                false,
                false,
                true,
                false,
                false,
                false,
                true,
                [false; 4],
            );
        }
        assert_eq!(a.bt_spin_transform(), (0.0, 1.0));
        assert!((a.bt_color_t - 1.0).abs() < 0.01);
        assert!(a.is_idle(
            MotionMode::Expressive,
            false,
            false,
            true,
            false,
            false,
            false,
            true,
            [false; 4]
        ));
    }

    #[test]
    fn toggle_knob_and_press_bounce_animate_smoothly() {
        let mut a = CcAnimState::default();
        a.trigger_press();
        a.step_dt(
            0.05,
            MotionMode::Expressive,
            false,
            true,
            false,
            false,
            false,
            true,
            false,
            [true, false, false, false],
        );
        assert!(a.wifi_toggle_t > 0.2 && a.wifi_toggle_t < 0.99);
        assert!(a.tile_active_t[0] > 0.2 && a.tile_active_t[0] < 0.99);
        assert!(a.press_scale() < 0.99);
    }

    #[test]
    fn reduced_mode_skips_burst_and_snaps_color() {
        let mut a = CcAnimState::default();
        a.trigger_bt_connected_burst();
        let (bd, _) = a.step_dt(
            0.016,
            MotionMode::Reduced,
            false,
            false,
            true,
            false,
            false,
            true,
            true,
            [false; 4],
        );
        assert!(bd);
        assert_eq!(a.bt_color_t, 1.0);
        assert_eq!(a.bt_burst_t, 1.0);
        assert!(a.is_idle(
            MotionMode::Reduced,
            false,
            false,
            true,
            false,
            false,
            true,
            true,
            [false; 4]
        ));
    }
}
