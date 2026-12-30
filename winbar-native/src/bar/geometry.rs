//! Pure geometry engine for Docked, Floating, and Split Islands bars + popup anchoring.

use crate::config::schema::BarStyle;
use crate::ui::Rect;

/// Logical bar island rectangles returned by `compute_bar_geometry`.
#[derive(Debug, Clone, PartialEq)]
pub struct BarGeometry {
    pub style: BarStyle,
    pub bar_bounds: Rect,
    pub left_island: Option<Rect>,
    pub center_island: Option<Rect>,
    pub right_island: Option<Rect>,
    pub corner_radius: f32,
}

/// Computes exact island geometry keeping `center` geometrically centered on any screen width.
pub fn compute_bar_geometry(
    style: BarStyle,
    screen_w: f32,
    bar_height: f32,
    left_content_w: f32,
    center_content_w: f32,
    right_content_w: f32,
) -> BarGeometry {
    let inset_x = match style {
        BarStyle::Docked => 0.0,
        BarStyle::Floating | BarStyle::Islands => 10.0,
    };
    let bar_bounds = Rect::new(
        inset_x,
        0.0,
        (screen_w - inset_x * 2.0).max(1.0),
        bar_height,
    );
    let corner_radius = match style {
        BarStyle::Docked => 6.0,
        BarStyle::Floating | BarStyle::Islands => (bar_height * 0.36).min(12.0),
    };

    let center_island = if center_content_w > 0.0 {
        let cw = center_content_w.min(bar_bounds.w);
        let cx = ((screen_w - cw) * 0.5).max(bar_bounds.x);
        Some(Rect::new(cx, 0.0, cw, bar_height))
    } else {
        None
    };

    let gap = 8.0;
    let left_limit = match center_island {
        Some(c) => (c.x - gap - bar_bounds.x).max(0.0),
        None => bar_bounds.w,
    };
    let right_limit = match center_island {
        Some(c) => (bar_bounds.right() - (c.right() + gap)).max(0.0),
        None => bar_bounds.w,
    };

    let left_island = if left_content_w > 0.0 {
        let lw = left_content_w.min(left_limit);
        if lw > 0.0 {
            Some(Rect::new(bar_bounds.x, 0.0, lw, bar_height))
        } else {
            None
        }
    } else {
        None
    };

    let right_island = if right_content_w > 0.0 {
        let rw = right_content_w.min(right_limit);
        if rw > 0.0 {
            Some(Rect::new(bar_bounds.right() - rw, 0.0, rw, bar_height))
        } else {
            None
        }
    } else {
        None
    };

    BarGeometry {
        style,
        bar_bounds,
        left_island,
        center_island,
        right_island,
        corner_radius,
    }
}

/// Anchors a popup cleanly below `anchor`, clamped inside `work_area` with `margin` DIPs.
pub fn place_popup_below(
    anchor: Rect,
    popup_w: f32,
    popup_h: f32,
    work_area: Rect,
    margin: f32,
) -> Rect {
    let w = popup_w.min((work_area.w - margin * 2.0).max(1.0));
    let h = popup_h.min((work_area.h - margin * 2.0).max(1.0));
    let ideal_x = anchor.x + (anchor.w - w) * 0.5;
    let x = ideal_x.clamp(
        work_area.x + margin,
        (work_area.right() - w - margin).max(work_area.x + margin),
    );
    let ideal_y = anchor.bottom() + 6.0;
    let y = ideal_y.clamp(
        work_area.y + margin,
        (work_area.bottom() - h - margin).max(work_area.y + margin),
    );
    Rect::new(x, y, w, h)
}

/// Clamps desired popup dimensions (in DIPs) so the popup fits inside the active monitor's
/// work area with comfortable margins at any resolution or DPI scaling.
pub fn clamp_popup_dimensions(
    desired_w: f32,
    desired_h: f32,
    work_w_dip: f32,
    work_h_dip: f32,
    bar_h_dip: f32,
) -> (f32, f32) {
    let max_w = (work_w_dip - 16.0).max(180.0);
    let max_h = (work_h_dip - bar_h_dip - 16.0).max(120.0);
    (desired_w.clamp(120.0, max_w), desired_h.clamp(80.0, max_h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_stays_geometrically_centered_with_asymmetric_sides() {
        let g = compute_bar_geometry(BarStyle::Islands, 1536.0, 28.0, 320.0, 140.0, 210.0);
        let c = g.center_island.expect("center");
        let mid = c.x + c.w * 0.5;
        assert!((mid - 768.0).abs() < 0.01);
        assert!(g.left_island.unwrap().right() < c.x);
        assert!(g.right_island.unwrap().x > c.right());
    }

    #[test]
    fn narrow_screen_clamps_side_groups_without_overlapping_clock() {
        let g = compute_bar_geometry(BarStyle::Floating, 480.0, 28.0, 300.0, 120.0, 300.0);
        let c = g.center_island.expect("center");
        assert!(g.left_island.unwrap().right() <= c.x - 8.0 + 0.01);
        assert!(g.right_island.unwrap().x >= c.right() + 8.0 - 0.01);
    }

    #[test]
    fn place_popup_below_clamps_to_work_area_edges() {
        let work = Rect::new(0.0, 31.0, 1536.0, 833.0);
        let right_anchor = Rect::new(1490.0, 0.0, 40.0, 28.0);
        let p = place_popup_below(right_anchor, 320.0, 400.0, work, 8.0);
        assert!(p.right() <= work.right() - 8.0 + 0.01);
        assert!(p.y >= work.y + 8.0 - 0.01);
    }

    #[test]
    fn clamp_popup_dimensions_fits_small_and_hidpi_work_areas() {
        // Normal 1920x1080 @ 125% (1536x864 DIP): no clamping needed.
        assert_eq!(
            clamp_popup_dimensions(660.0, 496.0, 1536.0, 864.0, 31.0),
            (660.0, 496.0)
        );
        // 1366x768 @ 150% (910x512 DIP): tall clock popup clamps cleanly.
        let (w, h) = clamp_popup_dimensions(340.0, 496.0, 910.0, 512.0, 31.0);
        assert_eq!(w, 340.0);
        assert!((h - 465.0).abs() < 0.01);
        // Very narrow 480 DIP area clamps clipboard width.
        let (nw, nh) = clamp_popup_dimensions(660.0, 214.0, 480.0, 540.0, 31.0);
        assert!((nw - 464.0).abs() < 0.01);
        assert_eq!(nh, 214.0);
    }
}
