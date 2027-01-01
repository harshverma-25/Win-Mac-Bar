//! `screenshot` widget: native full-screen capture, recent gallery, and allowlisted capture actions.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

pub const RECENT_GALLERY_LIMIT: usize = 2;
const MAX_THUMB_FILE_BYTES: u64 = 12 * 1024 * 1024; // 12 MB safety cap

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    RegionSnip,
    SnippingTool,
    ScreenRecorder,
}

impl CaptureMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::RegionSnip => "Region Snip",
            Self::SnippingTool => "Open Snipping Tool",
            Self::ScreenRecorder => "Screen Recorder",
        }
    }

    pub fn shortcut_hint(self) -> &'static str {
        match self {
            Self::RegionSnip => "Win+Shift+S",
            Self::SnippingTool => "ms-screenclip:",
            Self::ScreenRecorder => "Win+Alt+R",
        }
    }
}

pub const CAPTURE_MODES: &[CaptureMode] = &[
    CaptureMode::RegionSnip,
    CaptureMode::SnippingTool,
    CaptureMode::ScreenRecorder,
];

/// A single recent screenshot loaded for the popup's 2-column thumbnail gallery.
#[derive(Debug, Clone)]
pub struct RecentScreenshot {
    pub path: PathBuf,
    pub cache_key: String,
    pub bytes: Option<Arc<[u8]>>,
}

/// UI state held by WinBar V3 for the Screenshot widget popup.
#[derive(Debug, Clone, Default)]
pub struct ScreenshotUiState {
    pub recent: Vec<RecentScreenshot>,
    pub hovered_action: Option<crate::widgets::render::WidgetAction>,
    pub confirm_delete_idx: Option<usize>,
    pub status_hint: Option<String>,
}

/// In-memory cropped capture in top-down 32-bit BGRA physical pixels.
#[derive(Debug, Clone)]
pub struct CapturedRegion {
    /// Physical screen-space top-left X coordinate.
    pub x: i32,
    /// Physical screen-space top-left Y coordinate.
    pub y: i32,
    pub w: u32,
    pub h: u32,
    /// Tightly packed top-down BGRA bytes (`w * h * 4`).
    pub bgra: Vec<u8>,
}

/// Interpolated state for the spinning shrink-and-fly animation at progress `t` in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlySample {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub angle_deg: f32,
    pub corner_radius: f32,
    pub opacity: f32,
    pub shutter_alpha: f32,
    pub shadow_alpha: f32,
}

/// Smooth ease-in-out cubic curve (`0 -> 1` with silky start & landing).
pub fn fly_ease_in_out(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    if u < 0.5 {
        4.0 * u * u * u
    } else {
        1.0 - (-2.0 * u + 2.0).powi(3) / 2.0
    }
}

/// Computes position, aspect-preserving size, smooth `360°` spin, radius morph, shadow, and
/// opacity for the screenshot spinning shrink-and-fly animation into `(dst_cx, dst_cy)`.
pub fn fly_anim_sample(
    t: f32,
    src_rect: [f32; 4], // [x, y, w, h]
    dst_cx: f32,
    dst_cy: f32,
    dst_size: f32,
) -> FlySample {
    let raw = t.clamp(0.0, 1.0);
    let (sx, sy, sw, sh) = (
        src_rect[0],
        src_rect[1],
        src_rect[2].max(1.0),
        src_rect[3].max(1.0),
    );
    let src_cx = sx + sw * 0.5;
    let src_cy = sy + sh * 0.5;

    // Phase 1 (0.00..0.14): crisp shutter gleam & gentle lift pop before spinning flight.
    // Phase 2 (0.14..1.00): smooth curved bezier flight + 360° spin + shrink into icon.
    let flight_t = if raw <= 0.14 {
        0.0
    } else {
        ((raw - 0.14) / 0.86).clamp(0.0, 1.0)
    };
    let e = fly_ease_in_out(flight_t);

    // Graceful arched quadratic bezier path lifted above the straight chord.
    let ctrl_x = (src_cx + dst_cx) * 0.5 + (dst_cx - src_cx) * 0.12;
    let ctrl_y = (src_cy + dst_cy) * 0.5 - ((sw + sh) * 0.065).clamp(28.0, 76.0);
    let inv = 1.0 - e;
    let cx = inv * inv * src_cx + 2.0 * inv * e * ctrl_x + e * e * dst_cx;
    let cy = inv * inv * src_cy + 2.0 * inv * e * ctrl_y + e * e * dst_cy;

    // Subtle lift pop during phase 1, then shrink smoothly preserving aspect ratio.
    let lift_scale = if raw <= 0.14 {
        let p = raw / 0.14;
        1.0 + (p * std::f32::consts::FRAC_PI_2).sin() * 0.045
    } else {
        1.0 + (1.0 - flight_t).powi(2) * 0.045
    };
    let max_dim = sw.max(sh);
    let end_scale = (dst_size.max(10.0) / max_dim).min(1.0);
    let scale = (1.0 + (end_scale - 1.0) * e) * lift_scale;
    let w = (sw * scale).max(8.0);
    let h = (sh * scale).max(8.0);

    // Silky full 360° spin synchronized with the curved flight!
    let angle_deg = 360.0 * e;

    // Corner radius morphs smoothly from sharp capture (`3 px`) to rounded badge (`16 px`).
    let corner_radius = 3.0 + 13.0 * e;

    // Crisp shutter flash fades smoothly across the lift beat.
    let shutter_alpha = if raw < 0.24 {
        (1.0 - raw / 0.24).powf(1.2) * 0.90
    } else {
        0.0
    };

    // Keep spinning thumbnail crisp until final 22%, then melt cleanly into the icon.
    let opacity = if raw < 0.78 {
        1.0
    } else {
        (1.0 - (raw - 0.78) / 0.22).clamp(0.0, 1.0)
    };
    let shadow_alpha = (1.0 - e * 0.85) * 0.50 * opacity;

    FlySample {
        x: cx - w * 0.5,
        y: cy - h * 0.5,
        w,
        h,
        angle_deg,
        corner_radius,
        opacity,
        shutter_alpha,
        shadow_alpha,
    }
}

/// Crops a tightly packed top-down BGRA buffer with strict bounds clamping.
#[allow(clippy::too_many_arguments)]
pub fn crop_bgra(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    origin_x: i32,
    origin_y: i32,
    rx: i32,
    ry: i32,
    rw: u32,
    rh: u32,
) -> Option<CapturedRegion> {
    let expected = (src_w as usize)
        .checked_mul(src_h as usize)?
        .checked_mul(4)?;
    if src.len() < expected || src_w == 0 || src_h == 0 || rw == 0 || rh == 0 {
        return None;
    }
    let x0 = rx.clamp(0, src_w as i32) as u32;
    let y0 = ry.clamp(0, src_h as i32) as u32;
    let x1 = rx.saturating_add(rw as i32).clamp(0, src_w as i32) as u32;
    let y1 = ry.saturating_add(rh as i32).clamp(0, src_h as i32) as u32;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let cw = x1 - x0;
    let ch = y1 - y0;
    let src_stride = src_w as usize * 4;
    let dst_stride = cw as usize * 4;
    let mut out = vec![0u8; dst_stride * ch as usize];
    for row in 0..ch as usize {
        let s_off = (y0 as usize + row) * src_stride + x0 as usize * 4;
        let d_off = row * dst_stride;
        out[d_off..d_off + dst_stride].copy_from_slice(&src[s_off..s_off + dst_stride]);
    }
    Some(CapturedRegion {
        x: origin_x + x0 as i32,
        y: origin_y + y0 as i32,
        w: cw,
        h: ch,
        bgra: out,
    })
}

/// Captures a monitor rectangle (`left, top, right, bottom` in physical px) into top-down BGRA
/// with alpha forced opaque (`0xFF`) so Direct2D and PNG encoding are always clean.
pub fn capture_monitor_bgra(
    left: i32,
    top: i32,
    width: i32,
    height: i32,
) -> Result<CapturedRegion, String> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
    };

    if width <= 0 || height <= 0 {
        return Err("Invalid capture dimensions".to_owned());
    }
    let screen_dc = unsafe { GetDC(None) };
    if screen_dc.is_invalid() {
        return Err("GetDC(NULL) failed".to_owned());
    }
    let mem_dc = unsafe { CreateCompatibleDC(Some(screen_dc)) };
    let bmp = unsafe { CreateCompatibleBitmap(screen_dc, width, height) };
    if mem_dc.is_invalid() || bmp.is_invalid() {
        unsafe {
            if !bmp.is_invalid() {
                let _ = DeleteObject(bmp.into());
            }
            if !mem_dc.is_invalid() {
                let _ = DeleteDC(mem_dc);
            }
            ReleaseDC(None, screen_dc);
        }
        return Err("Failed to allocate screen capture bitmap".to_owned());
    }

    let old = unsafe { SelectObject(mem_dc, bmp.into()) };
    let blt_ok = unsafe {
        BitBlt(
            mem_dc,
            0,
            0,
            width,
            height,
            Some(screen_dc),
            left,
            top,
            SRCCOPY,
        )
    }
    .is_ok();
    let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // negative = top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let rows = if blt_ok {
        unsafe {
            GetDIBits(
                mem_dc,
                bmp,
                0,
                height as u32,
                Some(bgra.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        }
    } else {
        0
    };
    unsafe {
        SelectObject(mem_dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
    }
    if !blt_ok || rows == 0 {
        return Err("BitBlt / GetDIBits screen capture failed".to_owned());
    }
    // Force opaque alpha channel across all captured pixels.
    for px in bgra.as_chunks_mut::<4>().0 {
        px[3] = 0xFF;
    }
    Ok(CapturedRegion {
        x: left,
        y: top,
        w: width as u32,
        h: height as u32,
        bgra,
    })
}

/// Saves a top-down BGRA `CapturedRegion` to a timestamped PNG in `dir` via Windows WIC
/// AND copies it to the Windows clipboard (`CF_BITMAP`). Safe to run on a background thread.
pub fn save_bgra_png_and_clipboard(
    region: &CapturedRegion,
    dir: &Path,
    owner_hwnd: isize,
    capture_id: u64,
) -> Result<PathBuf, String> {
    use windows::Win32::Foundation::{GENERIC_WRITE, HANDLE, HWND};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
    };
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
        IWICImagingFactory, WICBitmapEncoderNoCache,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::SystemInformation::GetLocalTime;
    use windows::core::HSTRING;

    let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let need_uninit = com_hr.is_ok();
    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }
    let _com = ComGuard(need_uninit);

    fs::create_dir_all(dir).map_err(|e| format!("Could not create Screenshots folder: {e}"))?;
    let st = unsafe { GetLocalTime() };
    let filename = format!(
        "WinBar_{:04}{:02}{:02}_{:02}{:02}{:02}.png",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    );
    let mut out_path = dir.join(&filename);
    if out_path.exists() {
        out_path = dir.join(format!(
            "WinBar_{:04}{:02}{:02}_{:02}{:02}{:02}_{:03}.png",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
        ));
    }

    // 1. Copy to clipboard (`CF_BITMAP = 2`) using a top-down DIBSection.
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: region.w as i32,
            biHeight: -(region.h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    if let Ok(dib) = unsafe { CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }
        && !dib.is_invalid()
    {
        if !bits.is_null() {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    region.bgra.as_ptr(),
                    bits.cast::<u8>(),
                    region.bgra.len(),
                );
            }
        }
        let mut copied = false;
        if unsafe { OpenClipboard(Some(HWND(owner_hwnd as *mut _))) }.is_ok() {
            let _ = unsafe { EmptyClipboard() };
            if unsafe { SetClipboardData(2, Some(HANDLE(dib.0))) }.is_ok() {
                crate::widgets::clipboard::write_capture_clipboard_tag(capture_id);
                copied = true;
            }
            let _ = unsafe { CloseClipboard() };
        }
        if !copied {
            unsafe {
                let _ = DeleteObject(dib.into());
            }
        }
    }

    // 2. Encode BGRA bytes straight to PNG via WIC.
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| format!("WIC factory failed: {e}"))?;
    let stride = region.w * 4;
    let wic_bmp = unsafe {
        factory.CreateBitmapFromMemory(
            region.w,
            region.h,
            &GUID_WICPixelFormat32bppBGRA,
            stride,
            &region.bgra,
        )
    }
    .map_err(|e| format!("WIC CreateBitmapFromMemory failed: {e}"))?;
    let stream =
        unsafe { factory.CreateStream() }.map_err(|e| format!("WIC CreateStream failed: {e}"))?;
    let path_h = HSTRING::from(out_path.to_string_lossy().as_ref());
    unsafe { stream.InitializeFromFilename(&path_h, GENERIC_WRITE.0) }
        .map_err(|e| format!("WIC InitializeFromFilename failed: {e}"))?;
    let encoder = unsafe { factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()) }
        .map_err(|e| format!("WIC CreateEncoder failed: {e}"))?;
    unsafe { encoder.Initialize(&stream, WICBitmapEncoderNoCache) }
        .map_err(|e| format!("WIC encoder.Initialize failed: {e}"))?;
    let mut frame = None;
    unsafe { encoder.CreateNewFrame(&mut frame, std::ptr::null_mut()) }
        .map_err(|e| format!("WIC CreateNewFrame failed: {e}"))?;
    let frame = frame.ok_or_else(|| "WIC returned empty frame".to_owned())?;
    unsafe { frame.Initialize(None) }.map_err(|e| format!("WIC frame.Initialize failed: {e}"))?;
    unsafe { frame.SetSize(region.w, region.h) }
        .map_err(|e| format!("WIC frame.SetSize failed: {e}"))?;
    unsafe { frame.WriteSource(&wic_bmp, std::ptr::null()) }
        .map_err(|e| format!("WIC frame.WriteSource failed: {e}"))?;
    unsafe { frame.Commit() }.map_err(|e| format!("WIC frame.Commit failed: {e}"))?;
    unsafe { encoder.Commit() }.map_err(|e| format!("WIC encoder.Commit failed: {e}"))?;
    Ok(out_path)
}

/// Returns `%USERPROFILE%\Pictures\Screenshots`.
pub fn screenshots_dir() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Pictures").join("Screenshots")
}

/// Scans `dir` for the newest `.png`/`.jpg`/`.jpeg` files (capped at `limit`).
pub fn scan_recent_screenshots(dir: &Path, limit: usize) -> Vec<RecentScreenshot> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<(u64, u64, PathBuf)> = Vec::new();
    for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
            continue;
        }
        let Ok(meta) = ent.metadata() else {
            continue;
        };
        if meta.len() == 0 || meta.len() > MAX_THUMB_FILE_BYTES {
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        entries.push((mtime, meta.len(), p));
    }
    entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.2.cmp(&a.2)));
    entries
        .into_iter()
        .take(limit)
        .map(|(mtime, len, path)| {
            let bytes = fs::read(&path).ok().map(Arc::from);
            let cache_key = format!("ss:{}:{mtime}:{len}", path.display());
            RecentScreenshot {
                path,
                cache_key,
                bytes,
            }
        })
        .collect()
}

/// Safely deletes a screenshot ONLY if it resolves strictly inside `allowed_dir`.
pub fn delete_screenshot_safe(allowed_dir: &Path, target: &Path) -> Result<(), String> {
    let dir_canon = fs::canonicalize(allowed_dir)
        .map_err(|e| format!("Screenshots folder unavailable: {e}"))?;
    let tgt_canon =
        fs::canonicalize(target).map_err(|e| format!("Screenshot file not found: {e}"))?;
    if tgt_canon.parent() != Some(dir_canon.as_path()) {
        return Err("Refusing to delete file outside Screenshots folder".to_owned());
    }
    fs::remove_file(&tgt_canon).map_err(|e| format!("Failed to delete screenshot: {e}"))
}

/// Starts a real Windows Shell OLE drag-and-drop (`CF_HDROP` + Shell IDList + preview ghost)
/// for `file_path` so users can drag any gallery screenshot straight into WhatsApp, Discord,
/// Telegram, Gmail, or File Explorer!
pub fn start_file_drag_drop(owner_hwnd: isize, file_path: &Path) -> Result<(), String> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::Ole::{DROPEFFECT_COPY, OleInitialize, OleUninitialize};
    use windows::Win32::UI::Shell::{
        BHID_DataObject, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop,
    };
    use windows::core::HSTRING;

    if !file_path.exists() {
        return Err("Screenshot file no longer exists".to_owned());
    }
    struct OleGuard(bool);
    impl Drop for OleGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { OleUninitialize() };
            }
        }
    }
    // `SHDoDragDrop` requires OLE initialized on the calling STA thread.
    let ole_ok = unsafe { OleInitialize(None) }.is_ok();
    let _ole = OleGuard(ole_ok);
    let path_h = HSTRING::from(file_path.to_string_lossy().as_ref());
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(&path_h, None) }
        .map_err(|e| format!("SHCreateItemFromParsingName failed: {e}"))?;
    let data_obj: IDataObject = unsafe { item.BindToHandler(None, &BHID_DataObject) }
        .map_err(|e| format!("BindToHandler(BHID_DataObject) failed: {e}"))?;
    let hwnd = if owner_hwnd != 0 {
        Some(HWND(owner_hwnd as *mut _))
    } else {
        None
    };
    let _ = unsafe { SHDoDragDrop(hwnd, &data_obj, None, DROPEFFECT_COPY) };
    Ok(())
}

/// Captures the full primary monitor via Win32 `BitBlt`, copies it to the clipboard,
/// and encodes a crisp PNG via Windows built-in WIC (`IWICImagingFactory`).
pub fn capture_fullscreen_png(dir: &Path) -> Result<PathBuf, String> {
    use windows::Win32::Foundation::{GENERIC_WRITE, HWND};
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        ReleaseDC, SRCCOPY, SelectObject,
    };
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_ContainerFormatPng, IWICImagingFactory, WICBitmapIgnoreAlpha,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::SystemInformation::GetLocalTime;
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    use windows::core::HSTRING;

    fs::create_dir_all(dir).map_err(|e| format!("Could not create Screenshots folder: {e}"))?;
    let st = unsafe { GetLocalTime() };
    let filename = format!(
        "WinBar_{:04}{:02}{:02}_{:02}{:02}{:02}.png",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    );
    let out_path = dir.join(filename);

    let w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    if w <= 0 || h <= 0 {
        return Err("Invalid screen dimensions".to_owned());
    }

    let screen_dc = unsafe { GetDC(None) };
    if screen_dc.is_invalid() {
        return Err("GetDC(NULL) failed".to_owned());
    }
    let mem_dc = unsafe { CreateCompatibleDC(Some(screen_dc)) };
    let bmp = unsafe { CreateCompatibleBitmap(screen_dc, w, h) };
    if mem_dc.is_invalid() || bmp.is_invalid() {
        unsafe {
            if !bmp.is_invalid() {
                let _ = DeleteObject(bmp.into());
            }
            if !mem_dc.is_invalid() {
                let _ = DeleteDC(mem_dc);
            }
            ReleaseDC(None, screen_dc);
        }
        return Err("Failed to allocate capture bitmap".to_owned());
    }

    let old = unsafe { SelectObject(mem_dc, bmp.into()) };
    let blt_ok = unsafe { BitBlt(mem_dc, 0, 0, w, h, Some(screen_dc), 0, 0, SRCCOPY) }.is_ok();
    unsafe {
        SelectObject(mem_dc, old);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
    }
    if !blt_ok {
        unsafe {
            let _ = DeleteObject(bmp.into());
        }
        return Err("BitBlt screen capture failed".to_owned());
    }

    // Encode HBITMAP -> PNG using Windows built-in WIC.
    let encode_res: Result<(), String> = (|| {
        let factory: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| format!("WIC factory failed: {e}"))?;
        let wic_bmp = unsafe {
            factory.CreateBitmapFromHBITMAP(
                bmp,
                windows::Win32::Graphics::Gdi::HPALETTE::default(),
                WICBitmapIgnoreAlpha,
            )
        }
        .map_err(|e| format!("WIC CreateBitmapFromHBITMAP failed: {e}"))?;
        let stream = unsafe { factory.CreateStream() }
            .map_err(|e| format!("WIC CreateStream failed: {e}"))?;
        let path_h = HSTRING::from(out_path.to_string_lossy().as_ref());
        unsafe { stream.InitializeFromFilename(&path_h, GENERIC_WRITE.0) }
            .map_err(|e| format!("WIC InitializeFromFilename failed: {e}"))?;
        let encoder = unsafe { factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()) }
            .map_err(|e| format!("WIC CreateEncoder failed: {e}"))?;
        unsafe {
            encoder.Initialize(
                &stream,
                windows::Win32::Graphics::Imaging::WICBitmapEncoderNoCache,
            )
        }
        .map_err(|e| format!("WIC encoder.Initialize failed: {e}"))?;
        let mut frame = None;
        unsafe { encoder.CreateNewFrame(&mut frame, std::ptr::null_mut()) }
            .map_err(|e| format!("WIC CreateNewFrame failed: {e}"))?;
        let frame = frame.ok_or_else(|| "WIC returned empty frame".to_owned())?;
        unsafe { frame.Initialize(None) }
            .map_err(|e| format!("WIC frame.Initialize failed: {e}"))?;
        unsafe { frame.SetSize(w as u32, h as u32) }
            .map_err(|e| format!("WIC frame.SetSize failed: {e}"))?;
        unsafe { frame.WriteSource(&wic_bmp, std::ptr::null()) }
            .map_err(|e| format!("WIC frame.WriteSource failed: {e}"))?;
        unsafe { frame.Commit() }.map_err(|e| format!("WIC frame.Commit failed: {e}"))?;
        unsafe { encoder.Commit() }.map_err(|e| format!("WIC encoder.Commit failed: {e}"))?;
        Ok(())
    })();

    // Best-effort clipboard copy (`CF_BITMAP = 2`) transfers ownership of `bmp` on success.
    let mut copied = false;
    if unsafe { OpenClipboard(Some(HWND::default())) }.is_ok() {
        let _ = unsafe { EmptyClipboard() };
        if unsafe { SetClipboardData(2, Some(windows::Win32::Foundation::HANDLE(bmp.0))) }.is_ok() {
            copied = true;
        }
        let _ = unsafe { CloseClipboard() };
    }
    if !copied {
        unsafe {
            let _ = DeleteObject(bmp.into());
        }
    }

    encode_res?;
    Ok(out_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_all_capture_modes() {
        assert_eq!(CAPTURE_MODES.len(), 3);
        assert_eq!(CaptureMode::RegionSnip.shortcut_hint(), "Win+Shift+S");
    }

    #[test]
    fn scans_recent_screenshots_sorted_and_capped() {
        let dir = std::env::temp_dir().join(format!("winbar_v3_ss_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("ignore.txt"), b"hello").unwrap();
        fs::write(dir.join("a.png"), b"pngA").unwrap();
        fs::write(dir.join("b.jpg"), b"jpgB").unwrap();
        fs::write(dir.join("c.png"), b"pngC").unwrap();

        let got = scan_recent_screenshots(&dir, 2);
        assert_eq!(got.len(), 2);
        assert!(got.iter().all(|s| {
            let ext = s.path.extension().unwrap().to_string_lossy();
            ext == "png" || ext == "jpg"
        }));

        // Delete safety: refuse parent directory traversal / outside file.
        let outside =
            std::env::temp_dir().join(format!("winbar_outside_{}.png", std::process::id()));
        fs::write(&outside, b"x").unwrap();
        assert!(delete_screenshot_safe(&dir, &outside).is_err());
        let _ = fs::remove_file(&outside);

        // Delete inside allowed dir succeeds.
        let target = got[0].path.clone();
        assert!(delete_screenshot_safe(&dir, &target).is_ok());
        assert!(!target.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn crops_bgra_with_clamping_and_row_stride() {
        // 4×3 image filled with sequential pixel IDs in B channel.
        let mut src = vec![0u8; 4 * 3 * 4];
        for y in 0..3 {
            for x in 0..4 {
                let off = (y * 4 + x) * 4;
                src[off] = (y * 10 + x) as u8;
                src[off + 3] = 255;
            }
        }
        let c = crop_bgra(&src, 4, 3, 100, 200, 1, 1, 10, 2).unwrap();
        assert_eq!(c.x, 101);
        assert_eq!(c.y, 201);
        assert_eq!(c.w, 3);
        assert_eq!(c.h, 2);
        assert_eq!(c.bgra[0], 11);
        assert_eq!(c.bgra[4], 12);
        assert_eq!(c.bgra[c.w as usize * 4], 21);
        assert!(crop_bgra(&src, 4, 3, 0, 0, 10, 10, 2, 2).is_none());
    }

    #[test]
    fn fly_anim_sample_shrinks_rounds_and_lands_at_icon() {
        let src = [100.0, 200.0, 800.0, 400.0];
        let start = fly_anim_sample(0.0, src, 1500.0, 18.0, 20.0);
        let mid = fly_anim_sample(0.55, src, 1500.0, 18.0, 20.0);
        let end = fly_anim_sample(1.0, src, 1500.0, 18.0, 20.0);

        assert!((start.w - 800.0).abs() < 0.5);
        assert_eq!(start.angle_deg, 0.0);
        assert!(start.shutter_alpha > 0.8);
        assert_eq!(start.opacity, 1.0);
        assert!(mid.w < start.w && mid.w > end.w);
        assert!(mid.angle_deg > 60.0 && mid.angle_deg < 300.0);
        assert!(mid.corner_radius > start.corner_radius && mid.corner_radius < end.corner_radius);
        assert!((end.angle_deg - 360.0).abs() < 0.1);
        assert!((end.x + end.w * 0.5 - 1500.0).abs() < 0.5);
        assert!((end.y + end.h * 0.5 - 18.0).abs() < 0.5);
        assert!(end.opacity < 0.01);
        assert_eq!(end.shutter_alpha, 0.0);
    }
}
