//! Pure Rust layout measurement, arrangement, scroll viewport, clipping, and text elision.

use crate::ui::{ControlId, Rect};

/// Padding insets in logical DIPs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Padding {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Padding {
    pub const fn uniform(v: f32) -> Self {
        Self {
            left: v,
            top: v,
            right: v,
            bottom: v,
        }
    }
}

/// Arranges children sequentially along `bounds` horizontally with fixed `gap`.
pub fn hstack(bounds: Rect, widths: &[f32], gap: f32) -> Vec<Rect> {
    let mut x = bounds.x;
    let mut out = Vec::with_capacity(widths.len());
    for &w in widths {
        out.push(Rect::new(x, bounds.y, w.max(0.0), bounds.h.max(0.0)));
        x += w.max(0.0) + gap;
    }
    out
}

/// Arranges children sequentially along `bounds` vertically with fixed `gap`.
pub fn vstack(bounds: Rect, heights: &[f32], gap: f32) -> Vec<Rect> {
    let mut y = bounds.y;
    let mut out = Vec::with_capacity(heights.len());
    for &h in heights {
        out.push(Rect::new(bounds.x, y, bounds.w.max(0.0), h.max(0.0)));
        y += h.max(0.0) + gap;
    }
    out
}

/// Arranges `count` items into an equal-column grid within `bounds`.
pub fn grid(bounds: Rect, count: usize, cols: usize, row_h: f32, gap: f32) -> Vec<Rect> {
    if count == 0 || cols == 0 {
        return Vec::new();
    }
    let total_gap_x = gap * (cols.saturating_sub(1) as f32);
    let cell_w = ((bounds.w - total_gap_x) / cols as f32).max(0.0);
    let mut out = Vec::with_capacity(count);
    for idx in 0..count {
        let r = idx / cols;
        let c = idx % cols;
        let x = bounds.x + c as f32 * (cell_w + gap);
        let y = bounds.y + r as f32 * (row_h + gap);
        out.push(Rect::new(x, y, cell_w, row_h));
    }
    out
}

/// Tracks scroll offset and clips visible child rectangles inside a viewport.
#[derive(Debug, Clone, Copy)]
pub struct ScrollViewport {
    pub bounds: Rect,
    pub content_height: f32,
    pub offset_y: f32,
}

impl ScrollViewport {
    pub fn max_offset(&self) -> f32 {
        (self.content_height - self.bounds.h).max(0.0)
    }

    pub fn scroll_by(&mut self, delta_y: f32) {
        self.offset_y = (self.offset_y + delta_y).clamp(0.0, self.max_offset());
    }

    pub fn visible_rect(&self, child: Rect) -> Option<Rect> {
        let shifted = Rect::new(child.x, child.y - self.offset_y, child.w, child.h);
        let clipped = shifted.intersect(&self.bounds);
        if clipped.w > 0.0 && clipped.h > 0.0 {
            Some(clipped)
        } else {
            None
        }
    }
}

/// Returns the topmost control intersecting `(px, py)` respecting optional clip rect.
pub fn hit_test(
    items: &[(ControlId, Rect)],
    clip: Option<Rect>,
    px: f32,
    py: f32,
) -> Option<ControlId> {
    if let Some(c) = clip
        && !c.contains(px, py)
    {
        return None;
    }
    items
        .iter()
        .rev()
        .find(|(_, r)| r.contains(px, py))
        .map(|(id, _)| *id)
}

/// Character-boundary-safe text elision with Unicode ellipsis (`…`).
pub fn elide_text(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    if max_chars == 1 {
        return "…".to_owned();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hstack_vstack_and_grid_compute_expected_geometry() {
        let b = Rect::new(10.0, 20.0, 220.0, 100.0);
        let hs = hstack(b, &[40.0, 60.0], 8.0);
        assert_eq!(hs[0], Rect::new(10.0, 20.0, 40.0, 100.0));
        assert_eq!(hs[1], Rect::new(58.0, 20.0, 60.0, 100.0));

        let vs = vstack(b, &[20.0, 30.0], 6.0);
        assert_eq!(vs[1].y, 46.0);

        let g = grid(Rect::new(0.0, 0.0, 210.0, 200.0), 3, 2, 40.0, 10.0);
        assert_eq!(g[0].w, 100.0);
        assert_eq!(g[1].x, 110.0);
        assert_eq!(g[2].y, 50.0);
    }

    #[test]
    fn scroll_viewport_clamps_and_clips() {
        let mut sv = ScrollViewport {
            bounds: Rect::new(0.0, 0.0, 100.0, 50.0),
            content_height: 120.0,
            offset_y: 0.0,
        };
        sv.scroll_by(999.0);
        assert_eq!(sv.offset_y, 70.0);
        assert!(sv.visible_rect(Rect::new(0.0, 0.0, 100.0, 20.0)).is_none());
        assert!(sv.visible_rect(Rect::new(0.0, 80.0, 100.0, 20.0)).is_some());
    }

    #[test]
    fn hit_test_respects_z_order_and_clip() {
        let items = [
            (ControlId(1), Rect::new(0.0, 0.0, 50.0, 50.0)),
            (ControlId(2), Rect::new(10.0, 10.0, 30.0, 30.0)),
        ];
        assert_eq!(hit_test(&items, None, 20.0, 20.0), Some(ControlId(2)));
        assert_eq!(
            hit_test(&items, Some(Rect::new(0.0, 0.0, 5.0, 5.0)), 20.0, 20.0),
            None
        );
    }

    #[test]
    fn elide_text_handles_unicode_safely() {
        assert_eq!(elide_text("Hello", 10), "Hello");
        assert_eq!(elide_text("WinBar 3.0", 7), "WinBar…");
        assert_eq!(elide_text("日本語テスト", 4), "日本語…");
    }
}
