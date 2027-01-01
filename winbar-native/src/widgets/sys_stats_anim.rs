//! Adaptive 60 FPS animation state for the System Monitor (`sys_stats`) widget.
//!
//! Smoothly interpolates top-bar ring gauges, popup KPI numbers, progress bars, hover/open sheen,
//! the live breathing indicator, and a continuous Windows Task Manager–style horizontal scroll
//! phase between 1.0 s telemetry samples. Automatically settles to idle (`0%` idle CPU) when
//! converged and popup closed, and honors `MotionMode` (`Expressive`, `Crisp`, `Reduced`).

use std::time::Instant;

use crate::render::anim::MotionMode;

/// Smoothed animation state for both top-bar gauges and the System Monitor popup.
#[derive(Debug, Clone)]
pub struct SysStatsAnimState {
    pub disp_cpu: f32,
    pub disp_ram: f32,
    pub disp_gpu: f32,
    pub disp_disk: f32,
    pub bar_hover: f32,
    pub bar_open: f32,
    pub pulse_phase: f32,
    /// Continuous `0.0..=1.0` horizontal scroll progress between 1.0 s telemetry samples.
    pub scroll_phase: f32,
    /// Monotonic cumulative sample tick for smoothly scrolling vertical grid lines.
    pub grid_tick: u32,
    /// Continuous phase driving the gentle moving waves inside the top-bar Liquid Orbs.
    pub wave_phase: f32,
    last_sample_at: Option<Instant>,
    last_tick: Option<Instant>,
}

impl Default for SysStatsAnimState {
    fn default() -> Self {
        Self {
            disp_cpu: 0.0,
            disp_ram: 0.0,
            disp_gpu: 0.0,
            disp_disk: 0.0,
            bar_hover: 0.0,
            bar_open: 0.0,
            pulse_phase: 0.0,
            scroll_phase: 0.0,
            grid_tick: 0,
            wave_phase: 0.0,
            last_sample_at: None,
            last_tick: None,
        }
    }
}

impl SysStatsAnimState {
    pub fn reset_tick(&mut self) {
        self.last_tick = None;
    }

    /// Notifies the animation engine that a fresh 1.0 s telemetry sample arrived.
    pub fn on_new_sample(&mut self) {
        self.last_sample_at = Some(Instant::now());
        self.scroll_phase = 0.0;
        self.grid_tick = self.grid_tick.wrapping_add(1);
    }

    /// Seeds displayed values cleanly on first sample so rings don't sweep from 0 on startup.
    pub fn seed_if_zero(&mut self, cpu: f32, ram: f32, gpu: f32, disk: f32) {
        if self.disp_cpu == 0.0 && self.disp_ram == 0.0 && (cpu > 0.0 || ram > 0.0) {
            self.disp_cpu = cpu;
            self.disp_ram = ram;
            self.disp_gpu = gpu;
            self.disp_disk = disk;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        motion: MotionMode,
        target_cpu: f32,
        target_ram: f32,
        target_gpu: f32,
        target_disk: f32,
        bar_hovered: bool,
        popup_open: bool,
    ) -> (bool, bool) {
        let now = Instant::now();
        let dt = self
            .last_tick
            .map(|t| now.duration_since(t).as_secs_f32().clamp(0.001, 0.05))
            .unwrap_or(0.016);
        self.last_tick = Some(now);
        if popup_open && matches!(motion, MotionMode::Expressive) {
            if let Some(t0) = self.last_sample_at {
                self.scroll_phase = (now.duration_since(t0).as_secs_f32() / 1.0).clamp(0.0, 1.0);
            } else {
                self.scroll_phase = (self.scroll_phase + dt).clamp(0.0, 1.0);
            }
        } else {
            self.scroll_phase = 1.0;
        }
        self.step_dt(
            dt,
            motion,
            target_cpu,
            target_ram,
            target_gpu,
            target_disk,
            bar_hovered,
            popup_open,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step_dt(
        &mut self,
        dt: f32,
        motion: MotionMode,
        target_cpu: f32,
        target_ram: f32,
        target_gpu: f32,
        target_disk: f32,
        bar_hovered: bool,
        popup_open: bool,
    ) -> (bool, bool) {
        let tgt_hov = if bar_hovered { 1.0 } else { 0.0 };
        let tgt_open = if popup_open { 1.0 } else { 0.0 };

        if matches!(motion, MotionMode::Reduced) {
            let mut bar_dirty = false;
            let mut pop_dirty = false;
            if (self.disp_cpu - target_cpu).abs() > 0.2 {
                self.disp_cpu = target_cpu;
                bar_dirty = true;
                pop_dirty = true;
            }
            if (self.disp_ram - target_ram).abs() > 0.2 {
                self.disp_ram = target_ram;
                bar_dirty = true;
                pop_dirty = true;
            }
            if (self.disp_gpu - target_gpu).abs() > 0.2 {
                self.disp_gpu = target_gpu;
                pop_dirty = true;
            }
            if (self.disp_disk - target_disk).abs() > 0.2 {
                self.disp_disk = target_disk;
                pop_dirty = true;
            }
            if (self.bar_hover - tgt_hov).abs() > 0.005 {
                self.bar_hover = tgt_hov;
                bar_dirty = true;
            }
            if (self.bar_open - tgt_open).abs() > 0.005 {
                self.bar_open = tgt_open;
                bar_dirty = true;
            }
            self.scroll_phase = 1.0;
            return (bar_dirty, pop_dirty);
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

        // Calm, silky-smooth convergence matched to a 1.0 s Task Manager cadence.
        let (nc, dc) = lerp(self.disp_cpu, target_cpu, 6.5, 0.15);
        let (nr, dr) = lerp(self.disp_ram, target_ram, 6.5, 0.15);
        let (ng, dg) = lerp(self.disp_gpu, target_gpu, 6.5, 0.15);
        let (nd, dd) = lerp(self.disp_disk, target_disk, 7.5, 0.15);
        let (nh, dh) = lerp(self.bar_hover, tgt_hov, 16.0, 0.004);
        let (no, do_) = lerp(self.bar_open, tgt_open, 14.0, 0.004);
        self.disp_cpu = nc;
        self.disp_ram = nr;
        self.disp_gpu = ng;
        self.disp_disk = nd;
        self.bar_hover = nh;
        self.bar_open = no;

        // Top bar displays CPU & RAM Liquid Orbs with gentle moving waves in Expressive mode.
        let mut bar_dirty = dc || dr || dh || do_;
        let mut pop_dirty = dc || dr || dg || dd;

        if matches!(motion, MotionMode::Expressive) && (bar_hovered || popup_open) {
            self.wave_phase = (self.wave_phase + dt * 2.15) % std::f32::consts::TAU;
            bar_dirty = true;
            if popup_open {
                self.pulse_phase =
                    (self.pulse_phase + dt * (std::f32::consts::TAU / 2.8)) % std::f32::consts::TAU;
                pop_dirty = true;
            }
        }
        (bar_dirty, pop_dirty)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn is_idle(
        &self,
        motion: MotionMode,
        target_cpu: f32,
        target_ram: f32,
        target_gpu: f32,
        target_disk: f32,
        bar_hovered: bool,
        popup_open: bool,
    ) -> bool {
        let tgt_hov = if bar_hovered { 1.0 } else { 0.0 };
        let tgt_open = if popup_open { 1.0 } else { 0.0 };
        let converged = (self.disp_cpu - target_cpu).abs() < 0.2
            && (self.disp_ram - target_ram).abs() < 0.2
            && (self.disp_gpu - target_gpu).abs() < 0.2
            && (self.disp_disk - target_disk).abs() < 0.2
            && (self.bar_hover - tgt_hov).abs() < 0.005
            && (self.bar_open - tgt_open).abs() < 0.005;
        if !converged {
            return false;
        }
        !matches!(motion, MotionMode::Expressive) || !(bar_hovered || popup_open)
    }

    /// Update the static bar at the telemetry cadence while keeping the hover transition independent.
    pub fn update_idle_values(&mut self, cpu: f32, ram: f32, gpu: f32, disk: f32) {
        self.disp_cpu = cpu;
        self.disp_ram = ram;
        self.disp_gpu = gpu;
        self.disp_disk = disk;
        self.scroll_phase = 1.0;
    }

    /// Breathing pulse factor (`0.0..=1.0`) for the live emerald dot & sparkline endpoint.
    pub fn breathe(&self) -> f32 {
        0.5 + 0.5 * self.pulse_phase.sin()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sys_stats_anim_converges_and_idles_when_closed() {
        let mut a = SysStatsAnimState::default();
        assert!(!a.is_idle(MotionMode::Expressive, 42.0, 60.0, 15.0, 8.0, false, false));
        for _ in 0..120 {
            a.step_dt(
                0.016,
                MotionMode::Expressive,
                42.0,
                60.0,
                15.0,
                8.0,
                false,
                false,
            );
        }
        assert!(a.is_idle(MotionMode::Expressive, 42.0, 60.0, 15.0, 8.0, false, false));
        assert_eq!(a.wave_phase, 0.0);
        assert!(a.is_idle(MotionMode::Crisp, 42.0, 60.0, 15.0, 8.0, false, false));
        assert!((a.disp_cpu - 42.0).abs() < 0.2);
    }

    #[test]
    fn reduced_mode_snaps_immediately() {
        let mut a = SysStatsAnimState::default();
        let (bd, pd) = a.step_dt(
            0.016,
            MotionMode::Reduced,
            55.0,
            70.0,
            20.0,
            10.0,
            true,
            true,
        );
        assert!(bd && pd);
        assert_eq!(a.disp_cpu, 55.0);
        assert!(a.is_idle(MotionMode::Reduced, 55.0, 70.0, 20.0, 10.0, true, true));
    }

    #[test]
    fn on_new_sample_resets_scroll_phase_and_advances_grid_tick() {
        let mut a = SysStatsAnimState {
            scroll_phase: 0.85,
            ..Default::default()
        };
        a.on_new_sample();
        assert_eq!(a.scroll_phase, 0.0);
        assert_eq!(a.grid_tick, 1);
    }
}
