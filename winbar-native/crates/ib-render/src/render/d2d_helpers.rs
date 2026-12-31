//! Safe RAII Direct2D helpers & shared `DrawCtx` to eliminate repeated `unsafe` clip
//! boilerplate and reduce `clippy::too_many_arguments` across renderers.

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1Factory1, ID2D1Geometry,
};
use windows::core::Interface;
use windows_numerics::Matrix3x2;

use crate::error::Result;
use crate::render::text::TextRenderer;
use crate::theme::tokens::SemanticTokens;
use crate::ui::Rect;

/// Bundled rendering context passed to widget/popup drawers instead of 4+ loose arguments.
pub struct DrawCtx<'a> {
    pub dc: &'a ID2D1DeviceContext,
    pub factory: &'a ID2D1Factory1,
    pub text: &'a mut TextRenderer,
    pub tok: &'a SemanticTokens,
}

/// Runs `f` inside an axis-aligned clip rect, guaranteeing balanced `PopAxisAlignedClip`.
pub fn with_axis_clip<F>(dc: &ID2D1DeviceContext, rect: Rect, f: F) -> Result<()>
where
    F: FnOnce(&ID2D1DeviceContext) -> Result<()>,
{
    let clip = D2D_RECT_F {
        left: rect.x,
        top: rect.y,
        right: rect.right(),
        bottom: rect.bottom(),
    };
    unsafe {
        dc.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    let res = f(dc);
    unsafe {
        dc.PopAxisAlignedClip();
    }
    res
}

/// Runs `f` clipped cleanly to a rounded-rectangle geometry layer, guaranteeing balanced
/// `PopLayer` and explicit `ManuallyDrop::drop` cleanup on both `Ok` and `Err`.
pub fn with_rounded_clip<F>(
    dc: &ID2D1DeviceContext,
    factory: &ID2D1Factory1,
    rect: Rect,
    radius: f32,
    f: F,
) -> Result<()>
where
    F: FnOnce(&ID2D1DeviceContext) -> Result<()>,
{
    let rr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: rect.x,
            top: rect.y,
            right: rect.right(),
            bottom: rect.bottom(),
        },
        radiusX: radius,
        radiusY: radius,
    };
    let Ok(geom) = (unsafe { factory.CreateRoundedRectangleGeometry(&rr) }) else {
        return with_axis_clip(dc, rect, f);
    };
    let Ok(mask_iface) = geom.cast::<ID2D1Geometry>() else {
        return with_axis_clip(dc, rect, f);
    };
    let params = D2D1_LAYER_PARAMETERS1 {
        contentBounds: D2D_RECT_F {
            left: rect.x - 1.0,
            top: rect.y - 1.0,
            right: rect.right() + 1.0,
            bottom: rect.bottom() + 1.0,
        },
        geometricMask: std::mem::ManuallyDrop::new(Some(mask_iface)),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2::identity(),
        opacity: 1.0,
        opacityBrush: std::mem::ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
    };
    unsafe {
        dc.PushLayer(&params, None);
    }
    let res = f(dc);
    unsafe {
        dc.PopLayer();
        let mut mask = params.geometricMask;
        let mut op = params.opacityBrush;
        std::mem::ManuallyDrop::drop(&mut mask);
        std::mem::ManuallyDrop::drop(&mut op);
    }
    res
}

/// Runs `f` with a temporary Direct2D transform matrix, always restoring the prior transform.
pub fn with_transform<F>(dc: &ID2D1DeviceContext, xform: Matrix3x2, f: F) -> Result<()>
where
    F: FnOnce(&ID2D1DeviceContext) -> Result<()>,
{
    let mut prev = Matrix3x2::identity();
    unsafe {
        dc.GetTransform(&mut prev);
        dc.SetTransform(&xform);
    }
    let res = f(dc);
    unsafe {
        dc.SetTransform(&prev);
    }
    res
}
