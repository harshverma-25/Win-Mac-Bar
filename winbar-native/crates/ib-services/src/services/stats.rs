//! Native Win32 CPU, RAM, and disk telemetry (`GetSystemTimes`, `GlobalMemoryStatusEx`, `GetDiskFreeSpaceExW`).

use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::HSTRING;

use crate::services::ServiceOutcome;
use crate::services::perf_counters::{GpuInfo, PdhPerfCounters, probe_primary_gpu};

#[derive(Debug, Clone, PartialEq)]
pub struct SystemStatsSnapshot {
    pub cpu_pct: u8,
    pub ram_pct: u8,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub disk_free_gb: f32,
    pub disk_total_gb: f32,
    pub gpu_name: Option<String>,
    pub gpu_pct: Option<u8>,
    pub gpu_vram_gb: f32,
    pub disk_active_pct: Option<u8>,
    pub disk_read_bps: Option<u64>,
    pub disk_write_bps: Option<u64>,
}

#[derive(Default)]
pub struct CpuSampler {
    prev_idle: u64,
    prev_total: u64,
    gpu_probed: bool,
    gpu_info: Option<GpuInfo>,
    pdh: Option<PdhPerfCounters>,
}

impl CpuSampler {
    pub fn sample_pct(&mut self) -> u8 {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err() {
            return 0;
        }
        let idle_u = ft_u64(idle);
        let total_u = ft_u64(kernel).saturating_add(ft_u64(user));
        let pct = compute_cpu_delta(self.prev_idle, self.prev_total, idle_u, total_u);
        self.prev_idle = idle_u;
        self.prev_total = total_u;
        pct
    }

    pub fn ensure_gpu_and_pdh(&mut self) -> (&Option<GpuInfo>, &mut PdhPerfCounters) {
        if !self.gpu_probed {
            self.gpu_probed = true;
            self.gpu_info = probe_primary_gpu();
        }
        let pdh = self.pdh.get_or_insert_with(PdhPerfCounters::new);
        (&self.gpu_info, pdh)
    }
}

fn ft_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

pub fn compute_cpu_delta(prev_idle: u64, prev_total: u64, idle: u64, total: u64) -> u8 {
    if prev_total == 0 || total <= prev_total {
        return 0;
    }
    let dt = (total - prev_total) as f64;
    let di = idle.saturating_sub(prev_idle) as f64;
    (((dt - di) / dt) * 100.0).round().clamp(0.0, 100.0) as u8
}

/// Queries CPU/RAM/disk telemetry (strictly read-only).
pub fn query_system_stats(
    sampler: &mut CpuSampler,
    drive: &str,
) -> ServiceOutcome<SystemStatsSnapshot> {
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if let Err(err) = unsafe { GlobalMemoryStatusEx(&mut mem) } {
        return ServiceOutcome::Failure {
            code: Some(err.code().0),
            message: "GlobalMemoryStatusEx failed".to_owned(),
        };
    }
    let gb = 1024.0 * 1024.0 * 1024.0;
    let total_gb = mem.ullTotalPhys as f64 / gb;
    let avail_gb = mem.ullAvailPhys as f64 / gb;
    let used_gb = (total_gb - avail_gb).max(0.0);

    let mut free_avail = 0u64;
    let mut total_bytes = 0u64;
    let mut total_free = 0u64;
    let drive_w = HSTRING::from(drive);
    let _ = unsafe {
        GetDiskFreeSpaceExW(
            &drive_w,
            Some(&mut free_avail),
            Some(&mut total_bytes),
            Some(&mut total_free),
        )
    };

    let cpu_pct = sampler.sample_pct();
    let (gpu_info, pdh) = sampler.ensure_gpu_and_pdh();
    let perf = pdh.sample();
    let (gpu_name, gpu_vram_gb) = match gpu_info {
        Some(g) => {
            let vram = if g.dedicated_vram_gb >= 0.25 {
                g.dedicated_vram_gb
            } else {
                g.shared_vram_gb
            };
            (Some(g.name.clone()), vram)
        }
        None => (None, 0.0),
    };

    ServiceOutcome::Success(SystemStatsSnapshot {
        cpu_pct,
        ram_pct: mem.dwMemoryLoad.min(100) as u8,
        ram_used_gb: used_gb as f32,
        ram_total_gb: total_gb as f32,
        disk_free_gb: (free_avail as f64 / gb) as f32,
        disk_total_gb: (total_bytes as f64 / gb) as f32,
        gpu_name,
        gpu_pct: perf.gpu_pct,
        gpu_vram_gb,
        disk_active_pct: perf.disk_active_pct,
        disk_read_bps: perf.disk_read_bps,
        disk_write_bps: perf.disk_write_bps,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct DriveInfo {
    pub letter: String,
    pub free_gb: f32,
    pub total_gb: f32,
    pub used_pct: u8,
}

/// Enumerates accessible local drives (`C:\`..`Z:\`) read-only via `GetDiskFreeSpaceExW`.
pub fn query_drives() -> Vec<DriveInfo> {
    let mut out = Vec::new();
    let gb = 1024.0 * 1024.0 * 1024.0;
    for ch in b'C'..=b'Z' {
        let letter = (ch as char).to_string();
        let path = HSTRING::from(format!("{letter}:\\"));
        let mut free_avail = 0u64;
        let mut total_bytes = 0u64;
        let mut total_free = 0u64;
        if unsafe {
            GetDiskFreeSpaceExW(
                &path,
                Some(&mut free_avail),
                Some(&mut total_bytes),
                Some(&mut total_free),
            )
        }
        .is_ok()
            && total_bytes > 0
        {
            let free_gb = (free_avail as f64 / gb) as f32;
            let total_gb = (total_bytes as f64 / gb) as f32;
            let used_pct = (((total_bytes.saturating_sub(free_avail)) as f64 / total_bytes as f64)
                * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
            out.push(DriveInfo {
                letter,
                free_gb,
                total_gb,
                used_pct,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_delta_calculates_percentage_safely() {
        assert_eq!(compute_cpu_delta(0, 0, 100, 200), 0);
        assert_eq!(compute_cpu_delta(100, 200, 175, 300), 25);
        assert_eq!(compute_cpu_delta(100, 200, 100, 200), 0);
    }
}
