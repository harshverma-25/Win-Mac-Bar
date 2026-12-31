//! Safe read-only DXGI GPU adapter probe & Win32 PDH counters for GPU 3D % and Disk I/O.
//!
//! All failures degrade gracefully to `None` (never reports fake numbers). Zero subprocesses.

use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
};
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
    PdhGetFormattedCounterArrayW, PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows::core::HSTRING;

/// Static hardware GPU metadata discovered via DXGI.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuInfo {
    pub name: String,
    pub dedicated_vram_gb: f32,
    pub shared_vram_gb: f32,
}

/// Live PDH performance counter snapshot (strictly read-only).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PerfSample {
    pub gpu_pct: Option<u8>,
    pub disk_active_pct: Option<u8>,
    pub disk_read_bps: Option<u64>,
    pub disk_write_bps: Option<u64>,
}

/// Probes the primary hardware GPU via DXGI, skipping software adapters.
pub fn probe_primary_gpu() -> Option<GpuInfo> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
    let mut best: Option<(u64, GpuInfo)> = None;
    for idx in 0..8u32 {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(idx) }) else {
            break;
        };
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        let end = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        let raw_name = String::from_utf16_lossy(&desc.Description[..end]);
        let name = shorten_gpu_name(&raw_name);
        if name.is_empty() || name.to_ascii_lowercase().contains("basic render") {
            continue;
        }
        let gb = 1024.0 * 1024.0 * 1024.0;
        let ded = desc.DedicatedVideoMemory as f64 / gb;
        let shr = desc.SharedSystemMemory as f64 / gb;
        let score = desc.DedicatedVideoMemory as u64;
        let info = GpuInfo {
            name,
            dedicated_vram_gb: ded as f32,
            shared_vram_gb: shr as f32,
        };
        match &best {
            Some((best_score, _)) if score <= *best_score => {}
            _ => best = Some((score, info)),
        }
    }
    best.map(|(_, info)| info)
}

/// Shortens verbose vendor adapter names cleanly for compact Bento cards.
pub fn shorten_gpu_name(raw: &str) -> String {
    let cleaned = raw
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace("NVIDIA GeForce ", "")
        .replace("AMD Radeon ", "")
        .replace(" Graphics", "")
        .replace("  ", " ");
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= 24 {
        trimmed.to_owned()
    } else {
        let cut: String = trimmed.chars().take(23).collect();
        format!("{}…", cut.trim_end())
    }
}

/// Formats bytes-per-second into compact human-readable throughput (`0 B/s`, `420 KB/s`, `12.4 MB/s`).
pub fn format_throughput(bps: u64) -> String {
    if bps < 1024 {
        format!("{bps} B/s")
    } else if bps < 1024 * 1024 {
        format!("{:.0} KB/s", bps as f64 / 1024.0)
    } else if bps < 1024 * 1024 * 1024 {
        format!("{:.1} MB/s", bps as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB/s", bps as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// RAII wrapper owning a read-only PDH query for GPU 3D % and PhysicalDisk I/O.
pub struct PdhPerfCounters {
    query: PDH_HQUERY,
    disk_time: PDH_HCOUNTER,
    disk_read: PDH_HCOUNTER,
    disk_write: PDH_HCOUNTER,
    gpu_3d: PDH_HCOUNTER,
    primed: bool,
}

impl Default for PdhPerfCounters {
    fn default() -> Self {
        Self::new()
    }
}

impl PdhPerfCounters {
    pub fn new() -> Self {
        let mut query = PDH_HQUERY::default();
        let status = unsafe { PdhOpenQueryW(None, 0, &mut query) };
        if status != 0 || query.is_invalid() {
            return Self {
                query: PDH_HQUERY::default(),
                disk_time: PDH_HCOUNTER::default(),
                disk_read: PDH_HCOUNTER::default(),
                disk_write: PDH_HCOUNTER::default(),
                gpu_3d: PDH_HCOUNTER::default(),
                primed: false,
            };
        }
        let add = |path: &str| -> PDH_HCOUNTER {
            let mut h = PDH_HCOUNTER::default();
            let w = HSTRING::from(path);
            let st = unsafe { PdhAddEnglishCounterW(query, &w, 0, &mut h) };
            if st == 0 { h } else { PDH_HCOUNTER::default() }
        };
        let disk_time = add("\\PhysicalDisk(_Total)\\% Disk Time");
        let disk_read = add("\\PhysicalDisk(_Total)\\Disk Read Bytes/sec");
        let disk_write = add("\\PhysicalDisk(_Total)\\Disk Write Bytes/sec");
        let gpu_3d = add("\\GPU Engine(*engtype_3D)\\Utilization Percentage");
        // Prime first sample so subsequent calls have valid rate deltas.
        let _ = unsafe { PdhCollectQueryData(query) };
        Self {
            query,
            disk_time,
            disk_read,
            disk_write,
            gpu_3d,
            primed: true,
        }
    }

    pub fn sample(&mut self) -> PerfSample {
        if self.query.is_invalid() {
            return PerfSample::default();
        }
        let st = unsafe { PdhCollectQueryData(self.query) };
        if st != 0 || !self.primed {
            self.primed = true;
            return PerfSample::default();
        }
        let disk_active_pct =
            read_scalar_double(self.disk_time).map(|v| v.round().clamp(0.0, 100.0) as u8);
        let disk_read_bps = read_scalar_double(self.disk_read).map(|v| v.max(0.0).round() as u64);
        let disk_write_bps = read_scalar_double(self.disk_write).map(|v| v.max(0.0).round() as u64);
        let gpu_pct = read_array_sum_double(self.gpu_3d).map(|v| v.round().clamp(0.0, 100.0) as u8);
        PerfSample {
            gpu_pct,
            disk_active_pct,
            disk_read_bps,
            disk_write_bps,
        }
    }
}

impl Drop for PdhPerfCounters {
    fn drop(&mut self) {
        if !self.query.is_invalid() {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
            self.query = PDH_HQUERY::default();
        }
    }
}

fn read_scalar_double(counter: PDH_HCOUNTER) -> Option<f64> {
    if counter.is_invalid() {
        return None;
    }
    let mut val = PDH_FMT_COUNTERVALUE::default();
    let st = unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut val) };
    if st != 0 {
        return None;
    }
    let d = unsafe { val.Anonymous.doubleValue };
    if d.is_finite() { Some(d) } else { None }
}

fn read_array_sum_double(counter: PDH_HCOUNTER) -> Option<f64> {
    if counter.is_invalid() {
        return None;
    }
    let mut buf_size: u32 = 0;
    let mut item_count: u32 = 0;
    let st1 = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buf_size,
            &mut item_count,
            None,
        )
    };
    if st1 != PDH_MORE_DATA || buf_size == 0 || buf_size > 4 * 1024 * 1024 {
        return None;
    }
    // Allocate aligned buffer for PDH_FMT_COUNTERVALUE_ITEM_W array.
    let cap = (buf_size as usize).div_ceil(std::mem::size_of::<u64>());
    let mut raw = vec![0u64; cap];
    let ptr = raw.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    let st2 = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buf_size,
            &mut item_count,
            Some(ptr),
        )
    };
    if st2 != 0 || item_count == 0 {
        return None;
    }
    let items = unsafe { std::slice::from_raw_parts(ptr, item_count as usize) };
    let mut sum = 0.0f64;
    let mut any = false;
    for item in items {
        let d = unsafe { item.FmtValue.Anonymous.doubleValue };
        if d.is_finite() && d >= 0.0 {
            sum += d;
            any = true;
        }
    }
    if any { Some(sum) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_gpu_names_and_formats_throughput() {
        assert_eq!(
            shorten_gpu_name("Intel(R) Iris(R) Xe Graphics"),
            "Intel Iris Xe"
        );
        assert_eq!(
            shorten_gpu_name("NVIDIA GeForce RTX 4070 Laptop GPU"),
            "RTX 4070 Laptop GPU"
        );
        assert_eq!(format_throughput(512), "512 B/s");
        assert_eq!(format_throughput(2048), "2 KB/s");
        assert_eq!(format_throughput(5 * 1024 * 1024), "5.0 MB/s");
    }
}
