//! `sys_stats` widget: Bento CPU/RAM/disk metrics, sparkline history, and Free/Used toggle.

use std::collections::VecDeque;

use crate::services::stats::SystemStatsSnapshot;

const MAX_SAMPLES: usize = 30;

#[derive(Debug, Clone)]
pub struct SysStatsState {
    pub latest: Option<SystemStatsSnapshot>,
    pub cpu_history: VecDeque<f32>,
    pub ram_history: VecDeque<f32>,
    pub gpu_history: VecDeque<f32>,
    pub disk_history: VecDeque<f32>,
    pub show_disk_free: bool,
}

impl Default for SysStatsState {
    fn default() -> Self {
        Self {
            latest: None,
            cpu_history: VecDeque::with_capacity(MAX_SAMPLES),
            ram_history: VecDeque::with_capacity(MAX_SAMPLES),
            gpu_history: VecDeque::with_capacity(MAX_SAMPLES),
            disk_history: VecDeque::with_capacity(MAX_SAMPLES),
            show_disk_free: true,
        }
    }
}

impl SysStatsState {
    pub fn push_sample(&mut self, snap: SystemStatsSnapshot) {
        if self.cpu_history.len() >= MAX_SAMPLES {
            self.cpu_history.pop_front();
        }
        if self.ram_history.len() >= MAX_SAMPLES {
            self.ram_history.pop_front();
        }
        if self.gpu_history.len() >= MAX_SAMPLES {
            self.gpu_history.pop_front();
        }
        if self.disk_history.len() >= MAX_SAMPLES {
            self.disk_history.pop_front();
        }
        self.cpu_history
            .push_back((snap.cpu_pct as f32 / 100.0).clamp(0.0, 1.0));
        self.ram_history
            .push_back((snap.ram_pct as f32 / 100.0).clamp(0.0, 1.0));
        self.gpu_history
            .push_back((snap.gpu_pct.unwrap_or(0) as f32 / 100.0).clamp(0.0, 1.0));
        self.disk_history
            .push_back((snap.disk_active_pct.unwrap_or(0) as f32 / 100.0).clamp(0.0, 1.0));
        self.latest = Some(snap);
    }

    pub fn has_gpu(&self) -> bool {
        self.latest.as_ref().is_some_and(|s| s.gpu_name.is_some())
    }

    pub fn cpu_avg_peak(&self) -> (u8, u8) {
        if self.cpu_history.is_empty() {
            let cur = self.latest.as_ref().map(|s| s.cpu_pct).unwrap_or(0);
            return (cur, cur);
        }
        let mut sum = 0.0f32;
        let mut peak = 0.0f32;
        for &v in &self.cpu_history {
            sum += v;
            if v > peak {
                peak = v;
            }
        }
        let avg = ((sum / self.cpu_history.len() as f32) * 100.0).round() as u8;
        let pk = (peak * 100.0).round() as u8;
        (avg, pk)
    }

    pub fn toggle_disk_mode(&mut self) {
        self.show_disk_free = !self.show_disk_free;
    }

    pub fn bar_summary(&self) -> String {
        match &self.latest {
            Some(s) => format!("CPU {}% · RAM {}%", s.cpu_pct, s.ram_pct),
            None => "CPU — · RAM —".to_owned(),
        }
    }

    pub fn disk_label(&self) -> String {
        match &self.latest {
            Some(s) if self.show_disk_free => {
                format!("{:.1} GB free of {:.0} GB", s.disk_free_gb, s.disk_total_gb)
            }
            Some(s) => {
                let used = (s.disk_total_gb - s.disk_free_gb).max(0.0);
                format!("{used:.1} GB used of {:.0} GB", s.disk_total_gb)
            }
            None => "Disk unavailable".to_owned(),
        }
    }

    pub fn disk_used_ratio(&self) -> f32 {
        match &self.latest {
            Some(s) if s.disk_total_gb > 0.0 => {
                ((s.disk_total_gb - s.disk_free_gb) / s.disk_total_gb).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_history_and_toggles_disk_free_used() {
        let mut st = SysStatsState::default();
        for i in 0..40u8 {
            st.push_sample(SystemStatsSnapshot {
                cpu_pct: i,
                ram_pct: 50,
                ram_used_gb: 8.0,
                ram_total_gb: 16.0,
                disk_free_gb: 60.0,
                disk_total_gb: 260.0,
                gpu_name: Some("Intel Iris Xe".to_owned()),
                gpu_pct: Some(12),
                gpu_vram_gb: 4.0,
                disk_active_pct: Some(5),
                disk_read_bps: Some(1024),
                disk_write_bps: Some(512),
            });
        }
        assert_eq!(st.cpu_history.len(), MAX_SAMPLES);
        assert!(st.disk_label().contains("60.0 GB free"));
        st.toggle_disk_mode();
        assert!(st.disk_label().contains("200.0 GB used"));
    }
}
