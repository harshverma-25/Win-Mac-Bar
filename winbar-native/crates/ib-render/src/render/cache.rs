//! Bounded thread-local Direct2D solid brush cache eliminating per-frame COM allocations.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, ID2D1SolidColorBrush};

use crate::error::{Result, WinBarError};
use crate::render::glass::Rgba;

const MAX_BRUSHES: usize = 192;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct BrushKey {
    dc_ptr: usize,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
}

#[derive(Default)]
struct BrushCache {
    entries: HashMap<BrushKey, ID2D1SolidColorBrush>,
    order: VecDeque<BrushKey>,
}

thread_local! {
    static BRUSH_CACHE: RefCell<BrushCache> = RefCell::new(BrushCache::default());
}

/// Returns a cached `ID2D1SolidColorBrush` for `(dc, c)` or creates and caches one.
pub fn get_or_create_brush(dc: &ID2D1DeviceContext, c: Rgba) -> Result<ID2D1SolidColorBrush> {
    use windows::core::Interface;
    let key = BrushKey {
        dc_ptr: dc.as_raw() as usize,
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    };
    if let Some(hit) = BRUSH_CACHE.with(|cell| cell.borrow().entries.get(&key).cloned()) {
        return Ok(hit);
    }
    let (r, g, b, a) = c.to_d2d();
    let brush =
        unsafe { dc.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a }, None) }.map_err(|err| {
            WinBarError::ComInit {
                hresult: err.code().0,
                context: "CreateSolidColorBrush",
            }
        })?;
    BRUSH_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.entries.len() >= MAX_BRUSHES
            && let Some(oldest) = cache.order.pop_front()
        {
            cache.entries.remove(&oldest);
        }
        cache.entries.insert(key, brush.clone());
        cache.order.push_back(key);
    });
    Ok(brush)
}

/// Releases all cached brushes for a specific `ID2D1DeviceContext` (e.g. popup closed).
pub fn clear_brush_cache_for(dc: &ID2D1DeviceContext) {
    use windows::core::Interface;
    let ptr = dc.as_raw() as usize;
    BRUSH_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        cache.entries.retain(|k, _| k.dc_ptr != ptr);
        cache.order.retain(|k| k.dc_ptr != ptr);
    });
}

/// Clears all cached Direct2D brushes (e.g. on device reset or shutdown).
pub fn clear_brush_cache() {
    BRUSH_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        cache.entries.clear();
        cache.order.clear();
    });
}

static DC_DROP_HOOK: std::sync::OnceLock<fn(usize)> = std::sync::OnceLock::new();

/// Registers an optional external cache-cleanup callback (e.g. album art textures)
/// invoked whenever a `CompositionHost`'s `ID2D1DeviceContext` is dropped.
pub fn register_dc_drop_hook(hook: fn(usize)) {
    let _ = DC_DROP_HOOK.set(hook);
}

pub(crate) fn run_dc_drop_hooks(dc_ptr: usize) {
    if let Some(hook) = DC_DROP_HOOK.get() {
        hook(dc_ptr);
    }
}
