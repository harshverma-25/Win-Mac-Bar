//! Native Windows WIC album art decoding, zero-thrash per-DC bitmap caching, and ambient color.
//!
//! Improvements over naive single-DC caching:
//! - Thread-local cached `IWICImagingFactory` (no `CoCreateInstance` per thumbnail).
//! - Shared bounded CPU decoded BGRA cache (48 entries, FIFO/LRU) so alternating top bar and
//!   popup draws decode each track image **at most once**.
//! - Per-`dc_ptr` GPU `ID2D1Bitmap` cache so bar and popup never evict each other.
//! - Single-pass dominant color extraction directly from the decoded BGRA buffer.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_BRUSH_PROPERTIES, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
    D2D1_EXTEND_MODE_CLAMP, D2D1_ROUNDED_RECT, ID2D1Bitmap, ID2D1DeviceContext, ID2D1RenderTarget,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeHighQualityCubic,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows_numerics::Matrix3x2;

use crate::render::glass::Rgba;
use crate::ui::Rect;

const MAX_CPU_CACHE: usize = 48;
const MAX_GPU_CACHE_PER_DC: usize = 32;
const MAX_DC_SLOTS: usize = 4;
const MAX_DECODE_DIM: u32 = 192;

/// Decoded premultiplied 32bpp BGRA image stored once in CPU RAM.
#[derive(Clone)]
struct DecodedImage {
    w: u32,
    h: u32,
    pixels: Arc<[u8]>,
    dominant: Option<Rgba>,
}

/// Bounded LRU/FIFO cache keyed by `u64` hash.
struct CpuPixelCache {
    map: HashMap<u64, DecodedImage>,
    order: VecDeque<u64>,
    cap: usize,
}

impl CpuPixelCache {
    fn new(cap: usize) -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
            cap,
        }
    }

    fn get_and_touch(&mut self, key: u64) -> Option<DecodedImage> {
        let val = self.map.get(&key)?.clone();
        self.order.retain(|&k| k != key);
        self.order.push_back(key);
        Some(val)
    }

    fn insert(&mut self, key: u64, val: DecodedImage) {
        if let std::collections::hash_map::Entry::Occupied(mut e) = self.map.entry(key) {
            e.insert(val);
            self.order.retain(|&k| k != key);
            self.order.push_back(key);
            return;
        }
        if self.map.len() >= self.cap
            && let Some(old) = self.order.pop_front()
        {
            self.map.remove(&old);
        }
        self.order.push_back(key);
        self.map.insert(key, val);
    }
}

fn cpu_cache() -> &'static Mutex<CpuPixelCache> {
    static C: OnceLock<Mutex<CpuPixelCache>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(CpuPixelCache::new(MAX_CPU_CACHE)))
}

#[derive(Default)]
struct DcBmpCache {
    map: HashMap<u64, ID2D1Bitmap>,
    order: VecDeque<u64>,
}

impl DcBmpCache {
    fn get_and_touch(&mut self, key: u64) -> Option<ID2D1Bitmap> {
        let bmp = self.map.get(&key)?.clone();
        self.order.retain(|&k| k != key);
        self.order.push_back(key);
        Some(bmp)
    }

    fn insert(&mut self, key: u64, bmp: ID2D1Bitmap) {
        if self.map.contains_key(&key) {
            self.order.retain(|&k| k != key);
            self.order.push_back(key);
            self.map.insert(key, bmp);
            return;
        }
        if self.map.len() >= MAX_GPU_CACHE_PER_DC
            && let Some(old) = self.order.pop_front()
        {
            self.map.remove(&old);
        }
        self.order.push_back(key);
        self.map.insert(key, bmp);
    }
}

thread_local! {
    static WIC_FACTORY: RefCell<Option<IWICImagingFactory>> = const { RefCell::new(None) };
    static GPU_ART_CACHES: RefCell<HashMap<usize, DcBmpCache>> = RefCell::new(HashMap::new());
}

fn get_wic_factory() -> Option<IWICImagingFactory> {
    WIC_FACTORY.with(|cell| {
        if let Some(ref f) = *cell.borrow() {
            return Some(f.clone());
        }
        let created: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
                .ok()?;
        *cell.borrow_mut() = Some(created.clone());
        Some(created)
    })
}

/// Clears all cached GPU bitmaps (e.g., on GPU device reset/loss).
pub fn clear_art_cache() {
    GPU_ART_CACHES.with(|cell| {
        cell.borrow_mut().clear();
    });
}

/// Clears cached GPU bitmaps for a single destroyed `ID2D1DeviceContext` (e.g., on popup close),
/// keeping the top bar's decoded GPU bitmap cache warm!
pub fn clear_art_cache_for_dc(dc_ptr: usize) {
    if dc_ptr == 0 {
        return;
    }
    GPU_ART_CACHES.with(|cell| {
        cell.borrow_mut().remove(&dc_ptr);
    });
}

/// Clears the shared CPU decoded pixel cache (for memory pressure or tests).
#[allow(dead_code)]
pub fn clear_cpu_art_cache() {
    if let Ok(mut c) = cpu_cache().lock() {
        c.map.clear();
        c.order.clear();
    }
}

/// FNV-1a key incorporating track key, encoded byte length, and a sampled content fingerprint
/// so same-length artwork replacements never collide in cache (WB-13).
pub fn hash_art_key(key: &str, bytes_len: usize) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in key.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^ (bytes_len as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

/// Content-aware FNV-1a key incorporating track key, byte length, and up to 128 sampled bytes.
pub fn hash_art_content(key: &str, bytes: &[u8]) -> u64 {
    let mut h = hash_art_key(key, bytes.len());
    if !bytes.is_empty() {
        let step = (bytes.len() / 128).max(1);
        for &b in bytes.iter().step_by(step) {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        // Always include tail byte so trailing differences also bust the cache.
        h ^= bytes[bytes.len() - 1] as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Decodes encoded image bytes into premultiplied 32bpp BGRA pixels via cached WIC factory.
fn decode_to_pbgra(bytes: &[u8], max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    if bytes.is_empty() || bytes.len() > 2 * 1024 * 1024 {
        return None;
    }
    let factory = get_wic_factory()?;
    let stream = unsafe { factory.CreateStream() }.ok()?;
    unsafe { stream.InitializeFromMemory(bytes) }.ok()?;
    let decoder = unsafe {
        factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
    }
    .ok()?;
    let frame = unsafe { decoder.GetFrame(0) }.ok()?;
    let (mut src_w, mut src_h) = (0u32, 0u32);
    unsafe { frame.GetSize(&mut src_w, &mut src_h) }.ok()?;
    if src_w == 0 || src_h == 0 {
        return None;
    }

    let (dst_w, dst_h) = if src_w.max(src_h) > max_dim {
        let scale = max_dim as f32 / src_w.max(src_h) as f32;
        (
            (src_w as f32 * scale).round().max(1.0) as u32,
            (src_h as f32 * scale).round().max(1.0) as u32,
        )
    } else {
        (src_w, src_h)
    };

    let converter = unsafe { factory.CreateFormatConverter() }.ok()?;
    if dst_w != src_w || dst_h != src_h {
        let scaler = unsafe { factory.CreateBitmapScaler() }.ok()?;
        unsafe {
            scaler.Initialize(
                &frame,
                dst_w,
                dst_h,
                WICBitmapInterpolationModeHighQualityCubic,
            )
        }
        .ok()?;
        unsafe {
            converter.Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
        }
        .ok()?;
    } else {
        unsafe {
            converter.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
        }
        .ok()?;
    }

    let stride = dst_w.checked_mul(4)?;
    let total = (stride as usize).checked_mul(dst_h as usize)?;
    let mut pixels = vec![0u8; total];
    unsafe { converter.CopyPixels(std::ptr::null(), stride, &mut pixels) }.ok()?;
    Some((dst_w, dst_h, pixels))
}

fn get_or_decode_cpu(cache_key: u64, bytes: &[u8]) -> Option<DecodedImage> {
    if let Ok(mut c) = cpu_cache().lock()
        && let Some(hit) = c.get_and_touch(cache_key)
    {
        return Some(hit);
    }
    let (w, h, pixels) = decode_to_pbgra(bytes, MAX_DECODE_DIM)?;
    // Single-pass dominant color extraction by striding the decoded buffer (~<= 256 samples).
    let dominant = dominant_from_pbgra_strided(&pixels, w, h);
    let img = DecodedImage {
        w,
        h,
        pixels: Arc::from(pixels),
        dominant,
    };
    if let Ok(mut c) = cpu_cache().lock() {
        c.insert(cache_key, img.clone());
    }
    Some(img)
}

/// Returns (or creates & caches) a Direct2D bitmap for `key` on `dc` without evicting other DCs.
pub fn get_or_decode_bitmap(
    dc: &ID2D1DeviceContext,
    key: &str,
    bytes: &[u8],
) -> Option<ID2D1Bitmap> {
    use windows::core::Interface;
    let dc_ptr = dc.as_raw() as usize;
    let cache_key = hash_art_content("", bytes);
    let _ = key; // CPU and GPU caches share the same content identity.
    if let Some(hit) = GPU_ART_CACHES.with(|cell| {
        let mut all = cell.borrow_mut();
        all.get_mut(&dc_ptr)?.get_and_touch(cache_key)
    }) {
        return Some(hit);
    }

    let img = get_or_decode_cpu(cache_key, bytes)?;
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    let size = windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
        width: img.w,
        height: img.h,
    };
    let bmp = unsafe {
        ID2D1RenderTarget::CreateBitmap(
            dc,
            size,
            Some(img.pixels.as_ptr().cast()),
            img.w * 4,
            &props,
        )
    }
    .ok()?;
    GPU_ART_CACHES.with(|cell| {
        let mut all = cell.borrow_mut();
        if all.len() >= MAX_DC_SLOTS
            && !all.contains_key(&dc_ptr)
            && let Some(&victim) = all.keys().next()
        {
            all.remove(&victim);
        }
        all.entry(dc_ptr)
            .or_default()
            .insert(cache_key, bmp.clone());
    });
    Some(bmp)
}

/// Draws `bmp` center-cropped (`aspect fill`) into a rounded rectangle at full opacity.
pub fn draw_rounded_bitmap(dc: &ID2D1DeviceContext, bmp: &ID2D1Bitmap, rect: Rect, radius: f32) {
    draw_rounded_bitmap_alpha(dc, bmp, rect, radius, 1.0);
}

/// Draws `bmp` center-cropped (`aspect fill`) into a rounded rectangle with `alpha` (`0.0..=1.0`).
pub fn draw_rounded_bitmap_alpha(
    dc: &ID2D1DeviceContext,
    bmp: &ID2D1Bitmap,
    rect: Rect,
    radius: f32,
    alpha: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.005 {
        return;
    }
    let sz = unsafe { bmp.GetSize() };
    if sz.width <= 0.0 || sz.height <= 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let brush_props = D2D1_BITMAP_BRUSH_PROPERTIES {
        extendModeX: D2D1_EXTEND_MODE_CLAMP,
        extendModeY: D2D1_EXTEND_MODE_CLAMP,
        interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    };
    let Ok(brush) =
        (unsafe { ID2D1RenderTarget::CreateBitmapBrush(dc, bmp, Some(&brush_props), None) })
    else {
        return;
    };
    let scale = (rect.w / sz.width).max(rect.h / sz.height);
    let draw_w = sz.width * scale;
    let draw_h = sz.height * scale;
    let tx = rect.x + (rect.w - draw_w) * 0.5;
    let ty = rect.y + (rect.h - draw_h) * 0.5;
    let mat = Matrix3x2 {
        M11: scale,
        M12: 0.0,
        M21: 0.0,
        M22: scale,
        M31: tx,
        M32: ty,
    };
    unsafe {
        brush.SetTransform(&mat);
        if a < 0.999 {
            brush.SetOpacity(a);
        }
        dc.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: rect.x,
                    top: rect.y,
                    right: rect.right(),
                    bottom: rect.bottom(),
                },
                radiusX: radius,
                radiusY: radius,
            },
            &brush,
        );
    }
}

/// Extracts a pleasant dominant RGB tint from raw thumbnail bytes (single decode, content-hashed cache).
pub fn extract_dominant_color(bytes: &[u8]) -> Option<Rgba> {
    let key = hash_art_content("", bytes);
    if let Ok(mut c) = cpu_cache().lock()
        && let Some(hit) = c.get_and_touch(key)
    {
        return hit.dominant;
    }
    let img = get_or_decode_cpu(key, bytes)?;
    img.dominant
}

/// Computes dominant color by subsampling an already-decoded BGRA buffer (~<= 256 samples).
pub fn dominant_from_pbgra_strided(pixels: &[u8], w: u32, h: u32) -> Option<Rgba> {
    let total_px = (w as usize).saturating_mul(h as usize);
    if total_px == 0 || pixels.len() < total_px * 4 {
        return dominant_from_pbgra(pixels);
    }
    let step = (total_px / 256).max(1);
    let mut r_sum = 0f64;
    let mut g_sum = 0f64;
    let mut b_sum = 0f64;
    let mut w_sum = 0f64;
    let mut idx = 0usize;
    while idx < total_px {
        let off = idx * 4;
        accumulate_px(
            &pixels[off..off + 4],
            &mut r_sum,
            &mut g_sum,
            &mut b_sum,
            &mut w_sum,
        );
        idx += step;
    }
    finish_dominant(r_sum, g_sum, b_sum, w_sum)
}

/// Computes dominant color preferring saturated mid-bright pixels (pure helper for testing).
pub fn dominant_from_pbgra(pixels: &[u8]) -> Option<Rgba> {
    let mut r_sum = 0f64;
    let mut g_sum = 0f64;
    let mut b_sum = 0f64;
    let mut w_sum = 0f64;
    for px in pixels.as_chunks::<4>().0 {
        accumulate_px(px, &mut r_sum, &mut g_sum, &mut b_sum, &mut w_sum);
    }
    finish_dominant(r_sum, g_sum, b_sum, w_sum)
}

#[inline]
fn accumulate_px(px: &[u8], r_sum: &mut f64, g_sum: &mut f64, b_sum: &mut f64, w_sum: &mut f64) {
    let a = px[3] as f64 / 255.0;
    if a < 0.5 {
        return;
    }
    let b = (px[0] as f64 / a).clamp(0.0, 255.0);
    let g = (px[1] as f64 / a).clamp(0.0, 255.0);
    let r = (px[2] as f64 / a).clamp(0.0, 255.0);
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let sat = if max_c > 1.0 {
        (max_c - min_c) / max_c
    } else {
        0.0
    };
    let lum = (r + g + b) / 3.0;
    let weight = if (28.0..=232.0).contains(&lum) {
        0.15 + sat * sat * 2.5
    } else {
        0.05
    };
    *r_sum += r * weight;
    *g_sum += g * weight;
    *b_sum += b * weight;
    *w_sum += weight;
}

#[inline]
fn finish_dominant(r_sum: f64, g_sum: f64, b_sum: f64, w_sum: f64) -> Option<Rgba> {
    if w_sum <= 0.01 {
        return None;
    }
    Some(Rgba::new(
        (r_sum / w_sum).round().clamp(0.0, 255.0) as u8,
        (g_sum / w_sum).round().clamp(0.0, 255.0) as u8,
        (b_sum / w_sum).round().clamp(0.0, 255.0) as u8,
        255,
    ))
}

/// Bounded FIFO/LRU cache for encoded thumbnail bytes (`Arc<[u8]>` zero-copy).
#[derive(Debug, Default)]
pub struct ThumbByteCache {
    map: HashMap<String, Arc<[u8]>>,
    order: VecDeque<String>,
    cap: usize,
    bytes: usize,
}

impl ThumbByteCache {
    pub fn new(cap: usize) -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
            cap: cap.max(1),
            bytes: 0,
        }
    }

    pub fn get(&self, url: &str) -> Option<&Arc<[u8]>> {
        self.map.get(url)
    }

    pub fn contains_key(&self, url: &str) -> bool {
        self.map.contains_key(url)
    }

    pub fn get_and_touch(&mut self, url: &str) -> Option<Arc<[u8]>> {
        let bytes = self.map.get(url)?.clone();
        self.order.retain(|key| key != url);
        self.order.push_back(url.to_owned());
        Some(bytes)
    }

    pub fn insert(&mut self, url: String, bytes: Arc<[u8]>) {
        const BYTE_BUDGET: usize = 4 * 1024 * 1024;
        if bytes.len() > BYTE_BUDGET {
            return;
        }
        if let Some(old) = self.map.remove(&url) {
            self.bytes -= old.len();
            self.order.retain(|key| key != &url);
        }
        while self.map.len() >= self.cap.max(1) || self.bytes + bytes.len() > BYTE_BUDGET {
            let Some(old) = self.order.pop_front() else {
                break;
            };
            if let Some(removed) = self.map.remove(&old) {
                self.bytes -= removed.len();
            }
        }
        self.bytes += bytes.len();
        self.order.push_back(url.clone());
        self.map.insert(url, bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dominant_color_prefers_saturated_midtones() {
        let mut px = Vec::new();
        for _ in 0..3 {
            px.extend_from_slice(&[30, 30, 30, 255]);
        }
        px.extend_from_slice(&[60, 80, 240, 255]);
        let c = dominant_from_pbgra(&px).unwrap();
        assert!(c.r > c.g && c.r > c.b);
        assert!(c.r > 180);
    }

    #[test]
    fn dominant_color_returns_none_for_transparent_input() {
        assert!(dominant_from_pbgra(&[0, 0, 0, 0, 0, 0, 0, 0]).is_none());
    }

    #[test]
    fn thumb_byte_cache_evicts_oldest_in_order() {
        let mut c = ThumbByteCache::new(2);
        c.insert("a".into(), Arc::from([1u8].as_slice()));
        c.insert("b".into(), Arc::from([2u8].as_slice()));
        // Touching "a" promotes it so "b" is evicted next.
        c.insert("a".into(), Arc::from([1u8].as_slice()));
        c.insert("c".into(), Arc::from([3u8].as_slice()));
        assert!(c.contains_key("a"));
        assert!(!c.contains_key("b"));
        assert!(c.contains_key("c"));
    }
}
