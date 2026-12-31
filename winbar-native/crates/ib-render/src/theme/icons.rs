//! SVG icon lookup, optical sizing, and lightweight Direct2D primitive extractor.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_CAP_STYLE_ROUND, D2D1_COMBINE_MODE_EXCLUDE, D2D1_ELLIPSE, D2D1_LINE_JOIN_ROUND,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, ID2D1Brush, ID2D1DeviceContext, ID2D1Factory1,
    ID2D1PathGeometry, ID2D1StrokeStyle,
};
use windows_numerics::{Matrix3x2, Vector2};

use crate::render::svg::build_geometry;
use crate::theme::icons_catalog::{IconDef, OPTICAL_SIZES, SVG_ICONS};

/// Looks up an icon definition by exact WinBar catalog key.
pub fn find_icon(key: &str) -> Option<&'static IconDef> {
    SVG_ICONS.iter().find(|d| d.key == key)
}

/// Returns the optical `(width, height)` override for `key` (or square `default_size` if none).
pub fn optical_size(key: &str, default_size: f32) -> (f32, f32) {
    OPTICAL_SIZES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, sz)| *sz)
        .unwrap_or((default_size, default_size))
}

/// Circular cutout defined inside an SVG `<mask>` (`fill="black"`).
#[derive(Debug, Clone, Copy)]
pub struct MaskCutoutCircle {
    pub cx: f32,
    pub cy: f32,
    pub r: f32,
}

/// Parsed simple SVG shape primitives covering WinBar's icon catalog (`path`, `circle`, `rect`, `ellipse`).
#[derive(Debug, Clone)]
pub enum IconShape {
    Path {
        d: String,
        filled: bool,
        opacity: f32,
        stroke_width: Option<f32>,
    },
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
        filled: bool,
        opacity: f32,
        stroke_width: Option<f32>,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rx: f32,
        filled: bool,
        opacity: f32,
        stroke_width: Option<f32>,
        mask_id: Option<String>,
    },
    Ellipse {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        filled: bool,
        opacity: f32,
        stroke_width: Option<f32>,
    },
}

/// Extracts circular cutout definitions (`<circle ... fill="black"/>`) inside `<mask id="...">`.
pub fn extract_mask_cutouts(svg: &str) -> Vec<(String, MaskCutoutCircle)> {
    let mut cutouts = Vec::new();
    let mut rest = svg;
    while let Some(pos) = rest.find("<mask") {
        rest = &rest[pos + 5..];
        let Some(gt) = rest.find('>') else { break };
        let header = &rest[..gt];
        let Some(mask_id) = attr(header, "id").map(str::to_owned) else {
            rest = &rest[gt + 1..];
            continue;
        };
        rest = &rest[gt + 1..];
        let Some(end) = rest.find("</mask>") else {
            break;
        };
        let body = &rest[..end];
        rest = &rest[end + 7..];

        let mut inner = body;
        while let Some(cpos) = inner.find("<circle") {
            inner = &inner[cpos + 7..];
            let Some(cgt) = inner.find('>') else { break };
            let ctag = &inner[..cgt];
            inner = &inner[cgt + 1..];
            if attr(ctag, "fill") == Some("black") {
                cutouts.push((
                    mask_id.clone(),
                    MaskCutoutCircle {
                        cx: attr_f32(ctag, "cx", 0.0),
                        cy: attr_f32(ctag, "cy", 0.0),
                        r: attr_f32(ctag, "r", 0.0),
                    },
                ));
            }
        }
    }
    cutouts
}

/// Extracts drawable primitives from a WinBar SVG markup string (skipping `<mask>` defs).
pub fn extract_shapes(svg: &str) -> Vec<IconShape> {
    let mut shapes = Vec::new();
    let mut rest = svg;
    while let Some(pos) = rest.find('<') {
        rest = &rest[pos + 1..];
        if rest.starts_with("mask")
            && let Some(end) = rest.find("</mask>")
        {
            rest = &rest[end + 7..];
            continue;
        }
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        let filled = attr(tag, "fill")
            .map(|f| f != "none" && f != "transparent")
            .unwrap_or(false);
        let opacity = if filled {
            attr_f32(tag, "fill-opacity", attr_f32(tag, "opacity", 1.0))
        } else {
            attr_f32(tag, "stroke-opacity", attr_f32(tag, "opacity", 1.0))
        }
        .clamp(0.0, 1.0);
        let stroke_width = attr(tag, "stroke-width").and_then(|s| s.parse::<f32>().ok());
        let mask_id = attr(tag, "mask")
            .and_then(|m| m.strip_prefix("url(#"))
            .and_then(|m| m.strip_suffix(')'))
            .map(str::to_owned);

        if let Some(body) = tag.strip_prefix("path") {
            if let Some(d) = attr(body, "d") {
                shapes.push(IconShape::Path {
                    d: d.to_owned(),
                    filled,
                    opacity,
                    stroke_width,
                });
            }
        } else if let Some(body) = tag.strip_prefix("circle") {
            shapes.push(IconShape::Circle {
                cx: attr_f32(body, "cx", 0.0),
                cy: attr_f32(body, "cy", 0.0),
                r: attr_f32(body, "r", 0.0),
                filled,
                opacity,
                stroke_width,
            });
        } else if let Some(body) = tag.strip_prefix("rect") {
            shapes.push(IconShape::Rect {
                x: attr_f32(body, "x", 0.0),
                y: attr_f32(body, "y", 0.0),
                w: attr_f32(body, "width", 0.0),
                h: attr_f32(body, "height", 0.0),
                rx: attr_f32(body, "rx", 0.0),
                filled,
                opacity,
                stroke_width,
                mask_id,
            });
        } else if let Some(body) = tag.strip_prefix("ellipse") {
            shapes.push(IconShape::Ellipse {
                cx: attr_f32(body, "cx", 0.0),
                cy: attr_f32(body, "cy", 0.0),
                rx: attr_f32(body, "rx", 0.0),
                ry: attr_f32(body, "ry", 0.0),
                filled,
                opacity,
                stroke_width,
            });
        }
    }
    shapes
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let idx = tag.find(&needle)?;
    let start = idx + needle.len();
    let end = tag[start..].find('"')?;
    Some(&tag[start..start + end])
}

fn attr_f32(tag: &str, name: &str, fallback: f32) -> f32 {
    attr(tag, name)
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or(fallback)
}

const MAX_CACHED_GEOMS: usize = 256;

#[derive(Default)]
struct IconGpuCache {
    factory_ptr: usize,
    round_stroke: Option<ID2D1StrokeStyle>,
    geoms: HashMap<(u64, u32, u32), ID2D1PathGeometry>,
    geom_order: VecDeque<(u64, u32, u32)>,
}

thread_local! {
    static ICON_CACHE: RefCell<IconGpuCache> = RefCell::new(IconGpuCache::default());
}

/// Clears cached Direct2D icon stroke styles and path geometries (e.g. on device reset).
pub fn clear_icon_caches() {
    ICON_CACHE.with(|cell| {
        let mut c = cell.borrow_mut();
        c.factory_ptr = 0;
        c.round_stroke = None;
        c.geoms.clear();
        c.geom_order.clear();
    });
}

fn hash_path_d(d: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in d.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn ensure_factory(cache: &mut IconGpuCache, factory: &ID2D1Factory1) {
    let ptr = factory as *const _ as usize;
    if cache.factory_ptr != ptr {
        cache.factory_ptr = ptr;
        cache.round_stroke = None;
        cache.geoms.clear();
        cache.geom_order.clear();
    }
}

fn round_stroke_style(factory: &ID2D1Factory1) -> Option<ID2D1StrokeStyle> {
    ICON_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        ensure_factory(&mut cache, factory);
        if let Some(ref s) = cache.round_stroke {
            return Some(s.clone());
        }
        let props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            ..Default::default()
        };
        let created = unsafe {
            windows::Win32::Graphics::Direct2D::ID2D1Factory::CreateStrokeStyle(
                factory, &props, None,
            )
        }
        .ok();
        cache.round_stroke = created.clone();
        created
    })
}

fn cached_geometry(
    factory: &ID2D1Factory1,
    d: &str,
    view_size: f32,
    target_size: f32,
) -> Option<ID2D1PathGeometry> {
    let cache_key = (
        hash_path_d(d),
        (view_size.max(1.0) * 10.0).round() as u32,
        (target_size.max(1.0) * 10.0).round() as u32,
    );
    ICON_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        ensure_factory(&mut cache, factory);
        if let Some(g) = cache.geoms.get(&cache_key) {
            return Some(g.clone());
        }
        let geom = build_geometry(factory, d, view_size, target_size).ok()?;
        if cache.geoms.len() >= MAX_CACHED_GEOMS
            && let Some(oldest) = cache.geom_order.pop_front()
        {
            cache.geoms.remove(&oldest);
        }
        cache.geoms.insert(cache_key, geom.clone());
        cache.geom_order.push_back(cache_key);
        Some(geom)
    })
}

/// Draws a WinBar SVG catalog icon scaled to `size` at `(x, y)` using Direct2D.
pub fn draw_catalog_icon(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    key: &str,
    x: f32,
    y: f32,
    size: f32,
    brush: &ID2D1Brush,
) {
    let Some(def) = find_icon(key) else {
        return;
    };
    let vw = def.view_w.max(1.0);
    let vh = def.view_h.max(1.0);
    let (ow, oh) = optical_size(key, size);
    let target_max = size * (ow.max(oh) / 14.0).clamp(0.88, 1.12);
    let scale = target_max.min(size) / vw.max(vh);
    let ox = x + (size - vw * scale) / 2.0;
    let oy = y + (size - vh * scale) / 2.0;
    let default_stroke_w = (1.65 / scale).max(0.8) * scale;
    let round_style = round_stroke_style(factory);
    let cutouts = extract_mask_cutouts(def.svg);

    let prev_opacity = unsafe { brush.GetOpacity() };
    for shape in extract_shapes(def.svg) {
        let shape_opacity = match &shape {
            IconShape::Path { opacity, .. }
            | IconShape::Circle { opacity, .. }
            | IconShape::Rect { opacity, .. }
            | IconShape::Ellipse { opacity, .. } => *opacity,
        };
        let shape_sw = match &shape {
            IconShape::Path { stroke_width, .. }
            | IconShape::Circle { stroke_width, .. }
            | IconShape::Rect { stroke_width, .. }
            | IconShape::Ellipse { stroke_width, .. } => stroke_width
                .map(|sw| (sw * scale).max(0.75))
                .unwrap_or(default_stroke_w),
        };
        unsafe {
            brush.SetOpacity((prev_opacity * shape_opacity).clamp(0.0, 1.0));
        }
        match shape {
            IconShape::Path { d, filled, .. } => {
                if let Some(geom) = cached_geometry(factory, &d, vw.max(vh), target_max.min(size)) {
                    draw_path(
                        dc,
                        &geom,
                        ox,
                        oy,
                        brush,
                        shape_sw,
                        round_style.as_ref(),
                        filled,
                    );
                }
            }
            IconShape::Circle {
                cx, cy, r, filled, ..
            } => {
                let el = D2D1_ELLIPSE {
                    point: Vector2 {
                        X: ox + cx * scale,
                        Y: oy + cy * scale,
                    },
                    radiusX: r * scale,
                    radiusY: r * scale,
                };
                unsafe {
                    if filled {
                        dc.FillEllipse(&el, brush);
                    } else {
                        dc.DrawEllipse(&el, brush, shape_sw, round_style.as_ref());
                    }
                }
            }
            IconShape::Ellipse {
                cx,
                cy,
                rx,
                ry,
                filled,
                ..
            } => {
                let el = D2D1_ELLIPSE {
                    point: Vector2 {
                        X: ox + cx * scale,
                        Y: oy + cy * scale,
                    },
                    radiusX: rx * scale,
                    radiusY: ry * scale,
                };
                unsafe {
                    if filled {
                        dc.FillEllipse(&el, brush);
                    } else {
                        dc.DrawEllipse(&el, brush, shape_sw, round_style.as_ref());
                    }
                }
            }
            IconShape::Rect {
                x: rx0,
                y: ry0,
                w,
                h,
                rx,
                filled,
                mask_id,
                ..
            } => {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + rx0 * scale,
                        top: oy + ry0 * scale,
                        right: ox + (rx0 + w) * scale,
                        bottom: oy + (ry0 + h) * scale,
                    },
                    radiusX: rx * scale,
                    radiusY: rx * scale,
                };
                let cut = mask_id
                    .as_deref()
                    .and_then(|mid| cutouts.iter().find(|(id, _)| id == mid).map(|(_, c)| *c));
                if filled && let Some(c) = cut {
                    draw_masked_rounded_rect(dc, factory, &rr, ox, oy, scale, c, brush);
                } else {
                    unsafe {
                        if filled {
                            dc.FillRoundedRectangle(&rr, brush);
                        } else {
                            dc.DrawRoundedRectangle(&rr, brush, shape_sw, round_style.as_ref());
                        }
                    }
                }
            }
        }
    }
    unsafe {
        brush.SetOpacity(prev_opacity);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_masked_rounded_rect(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    rr: &D2D1_ROUNDED_RECT,
    ox: f32,
    oy: f32,
    scale: f32,
    cut: MaskCutoutCircle,
    brush: &ID2D1Brush,
) {
    let ok = (|| -> Option<()> {
        let base = unsafe { factory.CreateRoundedRectangleGeometry(rr) }.ok()?;
        let hole = unsafe {
            factory.CreateEllipseGeometry(&D2D1_ELLIPSE {
                point: Vector2 {
                    X: ox + cut.cx * scale,
                    Y: oy + cut.cy * scale,
                },
                radiusX: cut.r * scale,
                radiusY: cut.r * scale,
            })
        }
        .ok()?;
        let out = unsafe { factory.CreatePathGeometry() }.ok()?;
        let sink = unsafe { out.Open() }.ok()?;
        unsafe {
            let _ = base.CombineWithGeometry(&hole, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink);
            let _ = sink.Close();
            dc.FillGeometry(&out, brush, None);
        }
        Some(())
    })();
    if ok.is_none() {
        unsafe {
            dc.FillRoundedRectangle(rr, brush);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_path(
    dc: &ID2D1DeviceContext,
    geom: &ID2D1PathGeometry,
    ox: f32,
    oy: f32,
    brush: &ID2D1Brush,
    stroke_w: f32,
    stroke_style: Option<&ID2D1StrokeStyle>,
    filled: bool,
) {
    unsafe {
        // CRITICAL: Preserve the existing transform (e.g. DirectComposition `BeginDraw` atlas
        // offset)! Overwriting with `(ox, oy)` and resetting to `(0, 0)` shifted every icon and
        // every subsequent draw call off its atlas tile at runtime, causing severe shaking/blanking.
        let mut prev = Matrix3x2::default();
        dc.GetTransform(&mut prev);
        let next = Matrix3x2 {
            M11: prev.M11,
            M12: prev.M12,
            M21: prev.M21,
            M22: prev.M22,
            M31: prev.M11 * ox + prev.M21 * oy + prev.M31,
            M32: prev.M12 * ox + prev.M22 * oy + prev.M32,
        };
        dc.SetTransform(&next);
        if filled {
            dc.FillGeometry(geom, brush, None);
        } else {
            dc.DrawGeometry(geom, brush, stroke_w, stroke_style);
        }
        dc.SetTransform(&prev);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_all_active_widget_and_nav_icons() {
        assert_eq!(SVG_ICONS.len(), 67);
        assert_eq!(OPTICAL_SIZES.len(), 39);
        for key in [
            "app_window",
            "user",
            "media_play",
            "activity",
            "camera",
            "clipboard",
            "timer",
            "notes",
            "cloud",
            "search",
            "control_center",
            "clock",
            "palette",
            "widgets_icon",
            "settings",
            "repeat",
            "info",
        ] {
            let def = find_icon(key).unwrap_or_else(|| panic!("missing icon: {key}"));
            assert!(
                !extract_shapes(def.svg).is_empty(),
                "empty shapes for {key}"
            );
        }
        let (ow, oh) = optical_size("control_center", 14.0);
        assert!(ow > 0.0 && oh > 0.0 && ow >= oh);
    }

    #[test]
    fn extract_shapes_preserves_fill_opacity_for_wifi_dimming() {
        let def = find_icon("wifi_2").unwrap();
        let shapes = extract_shapes(def.svg);
        let opacities: Vec<f32> = shapes
            .iter()
            .map(|s| match s {
                IconShape::Path { opacity, .. }
                | IconShape::Circle { opacity, .. }
                | IconShape::Rect { opacity, .. }
                | IconShape::Ellipse { opacity, .. } => *opacity,
            })
            .collect();
        assert!(opacities.iter().any(|&o| (o - 0.28).abs() < 0.01));
        assert!(opacities.iter().any(|&o| (o - 1.0).abs() < 0.01));
    }

    #[test]
    fn control_center_parses_stroke_width_and_mask_cutout() {
        let def = find_icon("control_center").unwrap();
        let shapes = extract_shapes(def.svg);
        assert!(
            shapes.iter().any(|s| matches!(
                s,
                IconShape::Rect {
                    stroke_width: Some(sw),
                    ..
                } if (*sw - 1.9).abs() < 0.01
            )),
            "expected stroke-width=1.9 on control_center top pill"
        );
        assert!(
            shapes.iter().any(|s| matches!(
                s,
                IconShape::Rect {
                    mask_id: Some(m),
                    filled: true,
                    ..
                } if m == "cc-cut"
            )),
            "expected mask=url(#cc-cut) on control_center bottom pill"
        );
        let cutouts = extract_mask_cutouts(def.svg);
        assert_eq!(cutouts.len(), 1);
        assert_eq!(cutouts[0].0, "cc-cut");
        assert!((cutouts[0].1.cx - 5.5).abs() < 0.01);
        assert!((cutouts[0].1.r - 2.5).abs() < 0.01);
    }
}
