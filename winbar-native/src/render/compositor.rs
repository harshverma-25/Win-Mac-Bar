//! Windows.UI.Composition visual tree hosting true host backdrop blur, tint, highlight, and
//! a dedicated per-window `DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL` Composition SwapChain.
//!
//! Why SwapChain instead of `CompositionDrawingSurface`:
//! `CompositionDrawingSurface` packs multiple windows into a shared virtual atlas whose
//! `BeginDraw` `updateOffset` changes between frames (`(2,0)`, `(1,2)`, `(453,2)`, `(1,39)`),
//! causing DirectWrite pixel-snapping / text vertical jitter on 125%+ DPI. A dedicated
//! SwapChain always renders at exact origin `(0.0, 0.0)` with zero jitter and zero edge bleed.

use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    AnimationIterationBehavior, CompositionBackdropBrush, CompositionGeometricClip,
    CompositionRoundedRectangleGeometry, CompositionSurfaceBrush, Compositor, ContainerVisual,
    ICompositionSurface, SpriteVisual,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, ID2D1DeviceContext,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIFactory2, IDXGISurface,
    IDXGISwapChain1,
};
use windows::Win32::System::WinRT::Composition::{ICompositorDesktopInterop, ICompositorInterop};
use windows::core::Interface;
use windows_numerics::{Matrix3x2, Vector2, Vector3};

use crate::error::{Result, WinBarError};
use crate::render::anim::MotionMode;
use crate::render::device::GpuDevice;
use crate::render::glass::{ResolvedGlass, Rgba};

/// Owns the Composition visual tree and dedicated SwapChain for one Win32 top-level window.
///
/// Visual layers (back to front):
/// 1. `backdrop`  — true `HostBackdropBrush` when supported & transparency ON, else hidden
/// 2. `tint`      — translucent neutral/theme tint
/// 3. `highlight` — subtle interactive hover/specular layer
/// 4. `content`   — premultiplied Direct2D `IDXGISwapChain1` surface at exact `(0, 0)` origin
pub struct CompositionHost {
    compositor: Compositor,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    clip_geom: CompositionRoundedRectangleGeometry,
    _clip: CompositionGeometricClip,
    backdrop: SpriteVisual,
    island_group: ContainerVisual,
    island_backdrops: Vec<(
        SpriteVisual,
        CompositionRoundedRectangleGeometry,
        CompositionGeometricClip,
    )>,
    tint: SpriteVisual,
    highlight: SpriteVisual,
    content: SpriteVisual,
    swap_chain: IDXGISwapChain1,
    _comp_surface: ICompositionSurface,
    _content_brush: CompositionSurfaceBrush,
    d2d_dc: ID2D1DeviceContext,
    pub backdrop_supported: bool,
    enable_backdrop: bool,
    using_island_rects: bool,
    backdrop_brush: Option<CompositionBackdropBrush>,
    last_glass: Option<ResolvedGlass>,
    width_px: f32,
    height_px: f32,
    buf_w: u32,
    buf_h: u32,
}

impl CompositionHost {
    /// Creates a `CompositionHost` attached to `hwnd` backed by `gpu` with host backdrop enabled.
    pub fn new(
        hwnd: HWND,
        gpu: &GpuDevice,
        width_px: u32,
        height_px: u32,
        radius_px: f32,
    ) -> Result<Self> {
        Self::new_with_options(hwnd, gpu, width_px, height_px, radius_px, true)
    }

    /// Creates a `CompositionHost`, optionally skipping `HostBackdropBrush` for opaque windows.
    pub fn new_with_options(
        hwnd: HWND,
        gpu: &GpuDevice,
        width_px: u32,
        height_px: u32,
        radius_px: f32,
        enable_backdrop: bool,
    ) -> Result<Self> {
        let compositor = Compositor::new().map_err(|err| WinBarError::ComInit {
            hresult: err.code().0,
            context: "Compositor::new",
        })?;

        let desktop_interop: ICompositorDesktopInterop =
            compositor.cast().map_err(|err| WinBarError::ComInit {
                hresult: err.code().0,
                context: "Compositor -> ICompositorDesktopInterop",
            })?;
        let target =
            unsafe { desktop_interop.CreateDesktopWindowTarget(hwnd, true) }.map_err(|err| {
                WinBarError::ComInit {
                    hresult: err.code().0,
                    context: "CreateDesktopWindowTarget",
                }
            })?;

        let comp_interop: ICompositorInterop =
            compositor.cast().map_err(|err| WinBarError::ComInit {
                hresult: err.code().0,
                context: "Compositor -> ICompositorInterop",
            })?;

        let adapter =
            unsafe { gpu._dxgi_device.GetAdapter() }.map_err(|err| WinBarError::ComInit {
                hresult: err.code().0,
                context: "IDXGIDevice::GetAdapter",
            })?;
        let dxgi_factory: IDXGIFactory2 =
            unsafe { adapter.GetParent() }.map_err(|err| WinBarError::ComInit {
                hresult: err.code().0,
                context: "IDXGIAdapter::GetParent(IDXGIFactory2)",
            })?;

        let init_w = width_px.max(1);
        let init_h = height_px.max(1);
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: init_w,
            Height: init_h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };
        let swap_chain =
            unsafe { dxgi_factory.CreateSwapChainForComposition(&gpu._d3d_device, &desc, None) }
                .map_err(|err| WinBarError::ComInit {
                    hresult: err.code().0,
                    context: "CreateSwapChainForComposition",
                })?;

        let comp_surface =
            unsafe { comp_interop.CreateCompositionSurfaceForSwapChain(&swap_chain) }.map_err(
                |err| WinBarError::ComInit {
                    hresult: err.code().0,
                    context: "CreateCompositionSurfaceForSwapChain",
                },
            )?;

        let d2d_dc = unsafe {
            gpu.d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
        }
        .map_err(|err| WinBarError::ComInit {
            hresult: err.code().0,
            context: "CreateDeviceContext",
        })?;

        let root = compositor
            .CreateContainerVisual()
            .map_err(comp_err("CreateContainerVisual"))?;
        let clip_geom = compositor
            .CreateRoundedRectangleGeometry()
            .map_err(comp_err("CreateRoundedRectangleGeometry"))?;
        let clip = compositor
            .CreateGeometricClipWithGeometry(&clip_geom)
            .map_err(comp_err("CreateGeometricClipWithGeometry"))?;
        root.SetClip(&clip).map_err(comp_err("SetClip"))?;

        let backdrop = compositor
            .CreateSpriteVisual()
            .map_err(comp_err("CreateSpriteVisual(backdrop)"))?;
        let island_group = compositor
            .CreateContainerVisual()
            .map_err(comp_err("CreateContainerVisual(islands)"))?;
        let tint = compositor
            .CreateSpriteVisual()
            .map_err(comp_err("CreateSpriteVisual(tint)"))?;
        let highlight = compositor
            .CreateSpriteVisual()
            .map_err(comp_err("CreateSpriteVisual(highlight)"))?;
        let content = compositor
            .CreateSpriteVisual()
            .map_err(comp_err("CreateSpriteVisual(content)"))?;

        let backdrop_brush = if enable_backdrop {
            compositor.CreateHostBackdropBrush().ok()
        } else {
            None
        };
        let backdrop_supported = backdrop_brush.is_some();

        let children = root.Children().map_err(comp_err("Children"))?;
        children
            .InsertAtTop(&backdrop)
            .map_err(comp_err("InsertAtTop(backdrop)"))?;
        children
            .InsertAtTop(&island_group)
            .map_err(comp_err("InsertAtTop(island_group)"))?;
        children
            .InsertAtTop(&tint)
            .map_err(comp_err("InsertAtTop(tint)"))?;
        children
            .InsertAtTop(&highlight)
            .map_err(comp_err("InsertAtTop(highlight)"))?;
        children
            .InsertAtTop(&content)
            .map_err(comp_err("InsertAtTop(content)"))?;

        let content_brush = compositor
            .CreateSurfaceBrushWithSurface(&comp_surface)
            .map_err(comp_err("CreateSurfaceBrushWithSurface"))?;
        content
            .SetBrush(&content_brush)
            .map_err(comp_err("content.SetBrush"))?;

        target.SetRoot(&root).map_err(comp_err("target.SetRoot"))?;

        let mut host = Self {
            compositor,
            _target: target,
            root,
            clip_geom,
            _clip: clip,
            backdrop,
            island_group,
            island_backdrops: Vec::new(),
            tint,
            highlight,
            content,
            swap_chain,
            _comp_surface: comp_surface,
            _content_brush: content_brush,
            d2d_dc,
            backdrop_supported,
            enable_backdrop,
            using_island_rects: false,
            backdrop_brush,
            last_glass: None,
            width_px: init_w as f32,
            height_px: init_h as f32,
            buf_w: init_w,
            buf_h: init_h,
        };
        host.resize(init_w, init_h, radius_px)?;
        Ok(host)
    }

    /// Resizes all visual layers, rounded clip geometry, and SwapChain buffers.
    pub fn resize(&mut self, width_px: u32, height_px: u32, radius_px: f32) -> Result<()> {
        let w_u = width_px.max(1);
        let h_u = height_px.max(1);
        let w = w_u as f32;
        let h = h_u as f32;
        self.width_px = w;
        self.height_px = h;
        let sz = Vector2 { X: w, Y: h };
        self.root.SetSize(sz).map_err(comp_err("root.SetSize"))?;
        self.clip_geom
            .SetSize(sz)
            .map_err(comp_err("clip.SetSize"))?;
        self.clip_geom
            .SetCornerRadius(Vector2 {
                X: radius_px.max(0.0),
                Y: radius_px.max(0.0),
            })
            .map_err(comp_err("clip.SetCornerRadius"))?;
        self.backdrop
            .SetSize(sz)
            .map_err(comp_err("backdrop.SetSize"))?;
        self.island_group
            .SetSize(sz)
            .map_err(comp_err("island_group.SetSize"))?;
        self.tint.SetSize(sz).map_err(comp_err("tint.SetSize"))?;
        self.highlight
            .SetSize(sz)
            .map_err(comp_err("highlight.SetSize"))?;
        self.content
            .SetSize(sz)
            .map_err(comp_err("content.SetSize"))?;
        if w_u != self.buf_w || h_u != self.buf_h {
            unsafe {
                self.d2d_dc.SetTarget(None);
                self.swap_chain
                    .ResizeBuffers(
                        2,
                        w_u,
                        h_u,
                        DXGI_FORMAT_B8G8R8A8_UNORM,
                        DXGI_SWAP_CHAIN_FLAG(0),
                    )
                    .map_err(|err| WinBarError::ComInit {
                        hresult: err.code().0,
                        context: "swap_chain.ResizeBuffers",
                    })?;
            }
            self.buf_w = w_u;
            self.buf_h = h_u;
        }
        Ok(())
    }

    /// Clips `HostBackdropBrush` to 1..=3 rounded-rect regions (in physical px) so gaps between
    /// Floating/Islands pills stay 100% transparent and unblurred. Pass empty slice for full-HWND.
    pub fn set_backdrop_regions(&mut self, rects_px: &[(f32, f32, f32, f32, f32)]) -> Result<()> {
        if !self.enable_backdrop || !self.backdrop_supported {
            return Ok(());
        }
        let want_blur = self
            .last_glass
            .map(|g| g.use_host_backdrop)
            .unwrap_or(false);
        if rects_px.is_empty() {
            self.using_island_rects = false;
            self.island_group
                .SetIsVisible(false)
                .map_err(comp_err("island_group.SetIsVisible(false)"))?;
            self.backdrop
                .SetIsVisible(want_blur)
                .map_err(comp_err("backdrop.SetIsVisible"))?;
            return Ok(());
        }
        self.using_island_rects = true;
        self.backdrop
            .SetIsVisible(false)
            .map_err(comp_err("backdrop.SetIsVisible(false)"))?;
        self.island_group
            .SetIsVisible(want_blur)
            .map_err(comp_err("island_group.SetIsVisible"))?;

        let Some(brush) = self.backdrop_brush.as_ref() else {
            return Ok(());
        };
        let ic = self
            .island_group
            .Children()
            .map_err(comp_err("island_group.Children"))?;
        while self.island_backdrops.len() < rects_px.len() {
            let vis = self
                .compositor
                .CreateSpriteVisual()
                .map_err(comp_err("CreateSpriteVisual(island)"))?;
            vis.SetBrush(brush).map_err(comp_err("island.SetBrush"))?;
            let geom = self
                .compositor
                .CreateRoundedRectangleGeometry()
                .map_err(comp_err("CreateRoundedRectangleGeometry(island)"))?;
            let clip = self
                .compositor
                .CreateGeometricClipWithGeometry(&geom)
                .map_err(comp_err("CreateGeometricClip(island)"))?;
            vis.SetClip(&clip).map_err(comp_err("island.SetClip"))?;
            ic.InsertAtTop(&vis)
                .map_err(comp_err("island.InsertAtTop"))?;
            self.island_backdrops.push((vis, geom, clip));
        }
        for (i, (vis, geom, _)) in self.island_backdrops.iter().enumerate() {
            if let Some(&(x, y, w, h, r)) = rects_px.get(i) {
                vis.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })
                    .map_err(comp_err("island.SetOffset"))?;
                let sz = Vector2 {
                    X: w.max(0.0),
                    Y: h.max(0.0),
                };
                vis.SetSize(sz).map_err(comp_err("island.SetSize"))?;
                geom.SetSize(sz).map_err(comp_err("island_geom.SetSize"))?;
                geom.SetCornerRadius(Vector2 {
                    X: r.max(0.0),
                    Y: r.max(0.0),
                })
                .map_err(comp_err("island_geom.SetCornerRadius"))?;
                vis.SetIsVisible(want_blur && w > 0.0 && h > 0.0)
                    .map_err(comp_err("island.SetIsVisible"))?;
            } else {
                vis.SetIsVisible(false)
                    .map_err(comp_err("island.SetIsVisible(false)"))?;
            }
        }
        Ok(())
    }

    /// Applies resolved glass backdrop/tint brushes ONLY when changed, eliminating DWM flash/blink.
    pub fn apply_glass(&mut self, glass: &ResolvedGlass) -> Result<()> {
        if self.last_glass == Some(*glass) {
            return Ok(());
        }
        let prev_use = self
            .last_glass
            .map(|g| g.use_host_backdrop)
            .unwrap_or(false);
        let want_backdrop =
            self.enable_backdrop && glass.use_host_backdrop && self.backdrop_supported;
        if want_backdrop {
            if let Some(brush) = self.backdrop_brush.as_ref()
                && (!prev_use || self.last_glass.is_none())
            {
                self.backdrop
                    .SetBrush(brush)
                    .map_err(comp_err("backdrop.SetBrush"))?;
            }
            self.backdrop
                .SetIsVisible(!self.using_island_rects)
                .map_err(comp_err("backdrop.SetIsVisible"))?;
            self.island_group
                .SetIsVisible(self.using_island_rects)
                .map_err(comp_err("island_group.SetIsVisible"))?;
        } else {
            self.backdrop
                .SetIsVisible(false)
                .map_err(comp_err("backdrop.SetIsVisible(false)"))?;
            self.island_group
                .SetIsVisible(false)
                .map_err(comp_err("island_group.SetIsVisible(false)"))?;
        }

        let tint_changed = self.last_glass.map(|g| g.tint) != Some(glass.tint);
        if tint_changed {
            let tint_brush = self
                .compositor
                .CreateColorBrushWithColor(to_winrt_color(glass.tint))
                .map_err(comp_err("CreateColorBrush(tint)"))?;
            self.tint
                .SetBrush(&tint_brush)
                .map_err(comp_err("tint.SetBrush"))?;
        }

        if self.last_glass.is_none() {
            let hi_brush = self
                .compositor
                .CreateColorBrushWithColor(to_winrt_color(Rgba::new(255, 255, 255, 0)))
                .map_err(comp_err("CreateColorBrush(hi)"))?;
            self.highlight
                .SetBrush(&hi_brush)
                .map_err(comp_err("highlight.SetBrush"))?;
        }
        self.last_glass = Some(*glass);
        Ok(())
    }

    /// Updates subtle interactive hover highlight opacity on the dedicated visual layer.
    pub fn set_hover_glow(&self, active: bool, is_dark: bool) -> Result<()> {
        let color = if active {
            if is_dark {
                Rgba::new(255, 255, 255, 10)
            } else {
                Rgba::new(0, 0, 0, 6)
            }
        } else {
            Rgba::new(0, 0, 0, 0)
        };
        let brush = self
            .compositor
            .CreateColorBrushWithColor(to_winrt_color(color))
            .map_err(comp_err("CreateColorBrush(hover)"))?;
        self.highlight
            .SetBrush(&brush)
            .map_err(comp_err("highlight.SetBrush"))?;
        Ok(())
    }

    /// Plays a compositor-driven entrance animation, stopping any prior competing animation.
    #[allow(dead_code)]
    pub fn play_entrance(&self, mode: MotionMode) -> Result<()> {
        self.play_entrance_scaled(mode, 1.0)
    }

    /// Plays a DPI-scaled compositor entrance with `OutExpo` cubic-bezier easing.
    pub fn play_entrance_scaled(&self, mode: MotionMode, dpi_scale: f32) -> Result<()> {
        let _ = self
            .root
            .StopAnimation(&windows::core::HSTRING::from("Opacity"));
        let _ = self
            .root
            .StopAnimation(&windows::core::HSTRING::from("Offset"));

        let dur_ms = mode.scaled_ms(320);
        if dur_ms == 0 {
            self.root.SetOpacity(1.0).map_err(comp_err("SetOpacity"))?;
            self.root
                .SetOffset(Vector3 {
                    X: 0.0,
                    Y: 0.0,
                    Z: 0.0,
                })
                .map_err(comp_err("SetOffset"))?;
            let _ = self.root.SetScale(Vector3 {
                X: 1.0,
                Y: 1.0,
                Z: 1.0,
            });
            return Ok(());
        }

        // Smooth macOS-style ease-out curve (visible, unhurried settle instead of instant snap).
        let ease = self
            .compositor
            .CreateCubicBezierEasingFunction(
                windows_numerics::Vector2 { X: 0.22, Y: 1.0 },
                windows_numerics::Vector2 { X: 0.36, Y: 1.0 },
            )
            .ok();

        let opacity = self
            .compositor
            .CreateScalarKeyFrameAnimation()
            .map_err(comp_err("CreateScalarKeyFrameAnimation"))?;
        opacity
            .InsertKeyFrame(0.0, 0.0)
            .map_err(comp_err("opacity.kf0"))?;
        if let Some(ref e) = ease {
            opacity
                .InsertKeyFrameWithEasingFunction(1.0, 1.0, e)
                .map_err(comp_err("opacity.kf1"))?;
        } else {
            opacity
                .InsertKeyFrame(1.0, 1.0)
                .map_err(comp_err("opacity.kf1"))?;
        }
        opacity
            .SetDuration(windows::Foundation::TimeSpan {
                Duration: (dur_ms as i64) * 10_000,
            })
            .map_err(comp_err("opacity.SetDuration"))?;
        opacity
            .SetIterationBehavior(AnimationIterationBehavior::Count)
            .map_err(comp_err("opacity.SetIterationBehavior"))?;
        opacity
            .SetIterationCount(1)
            .map_err(comp_err("opacity.SetIterationCount"))?;
        self.root
            .StartAnimation(&windows::core::HSTRING::from("Opacity"), &opacity)
            .map_err(comp_err("StartAnimation(Opacity)"))?;

        let y_off = -12.0 * dpi_scale.clamp(0.75, 3.0);
        let offset = self
            .compositor
            .CreateVector3KeyFrameAnimation()
            .map_err(comp_err("CreateVector3KeyFrameAnimation"))?;
        offset
            .InsertKeyFrame(
                0.0,
                Vector3 {
                    X: 0.0,
                    Y: y_off,
                    Z: 0.0,
                },
            )
            .map_err(comp_err("offset.kf0"))?;
        if let Some(ref e) = ease {
            offset
                .InsertKeyFrameWithEasingFunction(
                    1.0,
                    Vector3 {
                        X: 0.0,
                        Y: 0.0,
                        Z: 0.0,
                    },
                    e,
                )
                .map_err(comp_err("offset.kf1"))?;
        } else {
            offset
                .InsertKeyFrame(
                    1.0,
                    Vector3 {
                        X: 0.0,
                        Y: 0.0,
                        Z: 0.0,
                    },
                )
                .map_err(comp_err("offset.kf1"))?;
        }
        offset
            .SetDuration(windows::Foundation::TimeSpan {
                Duration: (dur_ms as i64) * 10_000,
            })
            .map_err(comp_err("offset.SetDuration"))?;
        offset
            .SetIterationBehavior(AnimationIterationBehavior::Count)
            .map_err(comp_err("offset.SetIterationBehavior"))?;
        offset
            .SetIterationCount(1)
            .map_err(comp_err("offset.SetIterationCount"))?;
        self.root
            .StartAnimation(&windows::core::HSTRING::from("Offset"), &offset)
            .map_err(comp_err("StartAnimation(Offset)"))?;
        Ok(())
    }

    /// Smooth drill-down entrance when switching from the Tools hub into a sub-widget
    /// (Screenshot, Clipboard, Notes, or Pomodoro).
    pub fn play_tool_transition(&self, mode: MotionMode, dpi_scale: f32) -> Result<()> {
        let _ = self
            .root
            .StopAnimation(&windows::core::HSTRING::from("Opacity"));
        let _ = self
            .root
            .StopAnimation(&windows::core::HSTRING::from("Offset"));
        let _ = self
            .root
            .StopAnimation(&windows::core::HSTRING::from("Scale"));
        let dur_ms = mode.scaled_ms(360);
        let _ = self.root.SetCenterPoint(Vector3 {
            X: self.width_px * 0.5,
            Y: 0.0,
            Z: 0.0,
        });
        if dur_ms == 0 {
            let _ = self.root.SetOpacity(1.0);
            let _ = self.root.SetOffset(Vector3 {
                X: 0.0,
                Y: 0.0,
                Z: 0.0,
            });
            let _ = self.root.SetScale(Vector3 {
                X: 1.0,
                Y: 1.0,
                Z: 1.0,
            });
            return Ok(());
        }
        let ease = self
            .compositor
            .CreateCubicBezierEasingFunction(
                windows_numerics::Vector2 { X: 0.22, Y: 1.0 },
                windows_numerics::Vector2 { X: 0.36, Y: 1.0 },
            )
            .ok();
        let dur = windows::Foundation::TimeSpan {
            Duration: (dur_ms as i64) * 10_000,
        };

        let opacity = self
            .compositor
            .CreateScalarKeyFrameAnimation()
            .map_err(comp_err("CreateScalarKeyFrameAnimation"))?;
        opacity
            .InsertKeyFrame(0.0, 0.0)
            .map_err(comp_err("tool.opacity.kf0"))?;
        if let Some(ref e) = ease {
            opacity
                .InsertKeyFrameWithEasingFunction(1.0, 1.0, e)
                .map_err(comp_err("tool.opacity.kf1"))?;
        } else {
            opacity
                .InsertKeyFrame(1.0, 1.0)
                .map_err(comp_err("tool.opacity.kf1"))?;
        }
        opacity
            .SetDuration(dur)
            .map_err(comp_err("tool.opacity.dur"))?;
        opacity
            .SetIterationBehavior(AnimationIterationBehavior::Count)
            .map_err(comp_err("tool.opacity.iter"))?;
        opacity
            .SetIterationCount(1)
            .map_err(comp_err("tool.opacity.cnt"))?;
        self.root
            .StartAnimation(&windows::core::HSTRING::from("Opacity"), &opacity)
            .map_err(comp_err("tool.opacity.start"))?;

        let s = dpi_scale.clamp(0.75, 3.0);
        let offset = self
            .compositor
            .CreateVector3KeyFrameAnimation()
            .map_err(comp_err("CreateVector3KeyFrameAnimation"))?;
        offset
            .InsertKeyFrame(
                0.0,
                Vector3 {
                    X: 12.0 * s,
                    Y: -10.0 * s,
                    Z: 0.0,
                },
            )
            .map_err(comp_err("tool.offset.kf0"))?;
        if let Some(ref e) = ease {
            offset
                .InsertKeyFrameWithEasingFunction(
                    1.0,
                    Vector3 {
                        X: 0.0,
                        Y: 0.0,
                        Z: 0.0,
                    },
                    e,
                )
                .map_err(comp_err("tool.offset.kf1"))?;
        } else {
            offset
                .InsertKeyFrame(
                    1.0,
                    Vector3 {
                        X: 0.0,
                        Y: 0.0,
                        Z: 0.0,
                    },
                )
                .map_err(comp_err("tool.offset.kf1"))?;
        }
        offset
            .SetDuration(dur)
            .map_err(comp_err("tool.offset.dur"))?;
        offset
            .SetIterationBehavior(AnimationIterationBehavior::Count)
            .map_err(comp_err("tool.offset.iter"))?;
        offset
            .SetIterationCount(1)
            .map_err(comp_err("tool.offset.cnt"))?;
        self.root
            .StartAnimation(&windows::core::HSTRING::from("Offset"), &offset)
            .map_err(comp_err("tool.offset.start"))?;

        let scale = self
            .compositor
            .CreateVector3KeyFrameAnimation()
            .map_err(comp_err("CreateVector3KeyFrameAnimation"))?;
        scale
            .InsertKeyFrame(
                0.0,
                Vector3 {
                    X: 0.96,
                    Y: 0.96,
                    Z: 1.0,
                },
            )
            .map_err(comp_err("tool.scale.kf0"))?;
        if let Some(ref e) = ease {
            scale
                .InsertKeyFrameWithEasingFunction(
                    1.0,
                    Vector3 {
                        X: 1.0,
                        Y: 1.0,
                        Z: 1.0,
                    },
                    e,
                )
                .map_err(comp_err("tool.scale.kf1"))?;
        } else {
            scale
                .InsertKeyFrame(
                    1.0,
                    Vector3 {
                        X: 1.0,
                        Y: 1.0,
                        Z: 1.0,
                    },
                )
                .map_err(comp_err("tool.scale.kf1"))?;
        }
        scale.SetDuration(dur).map_err(comp_err("tool.scale.dur"))?;
        scale
            .SetIterationBehavior(AnimationIterationBehavior::Count)
            .map_err(comp_err("tool.scale.iter"))?;
        scale
            .SetIterationCount(1)
            .map_err(comp_err("tool.scale.cnt"))?;
        self.root
            .StartAnimation(&windows::core::HSTRING::from("Scale"), &scale)
            .map_err(comp_err("tool.scale.start"))?;
        Ok(())
    }

    /// Plays a Raycast/macOS-style GPU entrance (`scale 0.94→1.0`, `offsetY -18→0`, `opacity 0→1`).
    pub fn play_spotlight_entrance(&self, mode: MotionMode, dpi_scale: f32) -> Result<()> {
        let _ = self
            .root
            .StopAnimation(&windows::core::HSTRING::from("Opacity"));
        let _ = self
            .root
            .StopAnimation(&windows::core::HSTRING::from("Offset"));
        let _ = self
            .root
            .StopAnimation(&windows::core::HSTRING::from("Scale"));
        let dur_ms = mode.scaled_ms(210);
        let _ = self.root.SetCenterPoint(Vector3 {
            X: self.width_px * 0.5,
            Y: self.height_px * 0.35,
            Z: 0.0,
        });
        if dur_ms == 0 {
            let _ = self.root.SetOpacity(1.0);
            let _ = self.root.SetOffset(Vector3 {
                X: 0.0,
                Y: 0.0,
                Z: 0.0,
            });
            let _ = self.root.SetScale(Vector3 {
                X: 1.0,
                Y: 1.0,
                Z: 1.0,
            });
            return Ok(());
        }
        let ease = self
            .compositor
            .CreateCubicBezierEasingFunction(
                windows_numerics::Vector2 { X: 0.16, Y: 1.0 },
                windows_numerics::Vector2 { X: 0.30, Y: 1.0 },
            )
            .ok();
        let dur = windows::Foundation::TimeSpan {
            Duration: (dur_ms as i64) * 10_000,
        };
        let opacity = self
            .compositor
            .CreateScalarKeyFrameAnimation()
            .map_err(comp_err("CreateScalarKeyFrameAnimation"))?;
        opacity.InsertKeyFrame(0.0, 0.0).map_err(comp_err("kf0"))?;
        if let Some(ref e) = ease {
            let _ = opacity.InsertKeyFrameWithEasingFunction(1.0, 1.0, e);
        } else {
            let _ = opacity.InsertKeyFrame(1.0, 1.0);
        }
        let _ = opacity.SetDuration(dur);
        let _ = opacity.SetIterationBehavior(AnimationIterationBehavior::Count);
        let _ = opacity.SetIterationCount(1);
        let _ = self
            .root
            .StartAnimation(&windows::core::HSTRING::from("Opacity"), &opacity);

        let y_off = -18.0 * dpi_scale.clamp(0.75, 3.0);
        let offset = self
            .compositor
            .CreateVector3KeyFrameAnimation()
            .map_err(comp_err("CreateVector3KeyFrameAnimation"))?;
        let _ = offset.InsertKeyFrame(
            0.0,
            Vector3 {
                X: 0.0,
                Y: y_off,
                Z: 0.0,
            },
        );
        let zero = Vector3 {
            X: 0.0,
            Y: 0.0,
            Z: 0.0,
        };
        if let Some(ref e) = ease {
            let _ = offset.InsertKeyFrameWithEasingFunction(1.0, zero, e);
        } else {
            let _ = offset.InsertKeyFrame(1.0, zero);
        }
        let _ = offset.SetDuration(dur);
        let _ = offset.SetIterationBehavior(AnimationIterationBehavior::Count);
        let _ = offset.SetIterationCount(1);
        let _ = self
            .root
            .StartAnimation(&windows::core::HSTRING::from("Offset"), &offset);

        let scale = self
            .compositor
            .CreateVector3KeyFrameAnimation()
            .map_err(comp_err("CreateVector3KeyFrameAnimation"))?;
        let _ = scale.InsertKeyFrame(
            0.0,
            Vector3 {
                X: 0.94,
                Y: 0.94,
                Z: 1.0,
            },
        );
        let one = Vector3 {
            X: 1.0,
            Y: 1.0,
            Z: 1.0,
        };
        if let Some(ref e) = ease {
            let _ = scale.InsertKeyFrameWithEasingFunction(1.0, one, e);
        } else {
            let _ = scale.InsertKeyFrame(1.0, one);
        }
        let _ = scale.SetDuration(dur);
        let _ = scale.SetIterationBehavior(AnimationIterationBehavior::Count);
        let _ = scale.SetIterationCount(1);
        let _ = self
            .root
            .StartAnimation(&windows::core::HSTRING::from("Scale"), &scale);
        Ok(())
    }

    /// Plays a crisp GPU exit (`scale 1.0→0.96`, `offsetY 0→-12`, `opacity 1→0`).
    pub fn play_spotlight_exit(&self, mode: MotionMode, dpi_scale: f32) -> Result<()> {
        let _ = self
            .root
            .StopAnimation(&windows::core::HSTRING::from("Opacity"));
        let _ = self
            .root
            .StopAnimation(&windows::core::HSTRING::from("Offset"));
        let _ = self
            .root
            .StopAnimation(&windows::core::HSTRING::from("Scale"));
        let dur_ms = mode.scaled_ms(135);
        if dur_ms == 0 {
            let _ = self.root.SetOpacity(0.0);
            return Ok(());
        }
        let _ = self.root.SetCenterPoint(Vector3 {
            X: self.width_px * 0.5,
            Y: self.height_px * 0.35,
            Z: 0.0,
        });
        let ease = self
            .compositor
            .CreateCubicBezierEasingFunction(
                windows_numerics::Vector2 { X: 0.4, Y: 0.0 },
                windows_numerics::Vector2 { X: 1.0, Y: 1.0 },
            )
            .ok();
        let dur = windows::Foundation::TimeSpan {
            Duration: (dur_ms as i64) * 10_000,
        };
        let opacity = self
            .compositor
            .CreateScalarKeyFrameAnimation()
            .map_err(comp_err("CreateScalarKeyFrameAnimation"))?;
        let _ = opacity.InsertKeyFrame(0.0, 1.0);
        if let Some(ref e) = ease {
            let _ = opacity.InsertKeyFrameWithEasingFunction(1.0, 0.0, e);
        } else {
            let _ = opacity.InsertKeyFrame(1.0, 0.0);
        }
        let _ = opacity.SetDuration(dur);
        let _ = self
            .root
            .StartAnimation(&windows::core::HSTRING::from("Opacity"), &opacity);

        let y_off = -12.0 * dpi_scale.clamp(0.75, 3.0);
        let offset = self
            .compositor
            .CreateVector3KeyFrameAnimation()
            .map_err(comp_err("CreateVector3KeyFrameAnimation"))?;
        let _ = offset.InsertKeyFrame(
            0.0,
            Vector3 {
                X: 0.0,
                Y: 0.0,
                Z: 0.0,
            },
        );
        let end_off = Vector3 {
            X: 0.0,
            Y: y_off,
            Z: 0.0,
        };
        if let Some(ref e) = ease {
            let _ = offset.InsertKeyFrameWithEasingFunction(1.0, end_off, e);
        } else {
            let _ = offset.InsertKeyFrame(1.0, end_off);
        }
        let _ = offset.SetDuration(dur);
        let _ = self
            .root
            .StartAnimation(&windows::core::HSTRING::from("Offset"), &offset);

        let scale = self
            .compositor
            .CreateVector3KeyFrameAnimation()
            .map_err(comp_err("CreateVector3KeyFrameAnimation"))?;
        let _ = scale.InsertKeyFrame(
            0.0,
            Vector3 {
                X: 1.0,
                Y: 1.0,
                Z: 1.0,
            },
        );
        let end_sc = Vector3 {
            X: 0.96,
            Y: 0.96,
            Z: 1.0,
        };
        if let Some(ref e) = ease {
            let _ = scale.InsertKeyFrameWithEasingFunction(1.0, end_sc, e);
        } else {
            let _ = scale.InsertKeyFrame(1.0, end_sc);
        }
        let _ = scale.SetDuration(dur);
        let _ = self
            .root
            .StartAnimation(&windows::core::HSTRING::from("Scale"), &scale);
        Ok(())
    }

    /// Plays a fast compositor `OutCubic` fade-out transition (for smooth popup dismissal).
    pub fn play_exit(&self, mode: MotionMode) -> Result<()> {
        let _ = self
            .root
            .StopAnimation(&windows::core::HSTRING::from("Opacity"));
        let dur_ms = mode.scaled_ms(110);
        if dur_ms == 0 {
            self.root.SetOpacity(0.0).map_err(comp_err("SetOpacity"))?;
            return Ok(());
        }
        let ease = self
            .compositor
            .CreateCubicBezierEasingFunction(
                windows_numerics::Vector2 { X: 0.33, Y: 1.0 },
                windows_numerics::Vector2 { X: 0.68, Y: 1.0 },
            )
            .ok();
        let opacity = self
            .compositor
            .CreateScalarKeyFrameAnimation()
            .map_err(comp_err("CreateScalarKeyFrameAnimation(exit)"))?;
        opacity
            .InsertKeyFrame(0.0, 1.0)
            .map_err(comp_err("exit.kf0"))?;
        if let Some(ref e) = ease {
            opacity
                .InsertKeyFrameWithEasingFunction(1.0, 0.0, e)
                .map_err(comp_err("exit.kf1"))?;
        } else {
            opacity
                .InsertKeyFrame(1.0, 0.0)
                .map_err(comp_err("exit.kf1"))?;
        }
        opacity
            .SetDuration(windows::Foundation::TimeSpan {
                Duration: (dur_ms as i64) * 10_000,
            })
            .map_err(comp_err("exit.SetDuration"))?;
        opacity
            .SetIterationBehavior(AnimationIterationBehavior::Count)
            .map_err(comp_err("exit.SetIterationBehavior"))?;
        opacity
            .SetIterationCount(1)
            .map_err(comp_err("exit.SetIterationCount"))?;
        self.root
            .StartAnimation(&windows::core::HSTRING::from("Opacity"), &opacity)
            .map_err(comp_err("StartAnimation(Opacity,exit)"))?;
        Ok(())
    }

    /// Renders a premultiplied Direct2D frame directly into the SwapChain back buffer at exact
    /// origin `(0.0, 0.0)` and presents immediately with flip-model semantics.
    pub fn draw_content<F>(&self, dpi: u32, draw_fn: F) -> Result<()>
    where
        F: FnOnce(&ID2D1DeviceContext, f32, f32) -> Result<()>,
    {
        let frame_started = std::time::Instant::now();
        let back_buf: IDXGISurface =
            unsafe { self.swap_chain.GetBuffer(0) }.map_err(|err| WinBarError::ComInit {
                hresult: err.code().0,
                context: "swap_chain.GetBuffer(0)",
            })?;
        let dpi_f = dpi.max(96) as f32;
        let bmp_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi_f,
            dpiY: dpi_f,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        let target = unsafe {
            self.d2d_dc
                .CreateBitmapFromDxgiSurface(&back_buf, Some(&bmp_props))
        }
        .map_err(|err| WinBarError::ComInit {
            hresult: err.code().0,
            context: "CreateBitmapFromDxgiSurface(SwapChain)",
        })?;

        let scale = dpi_f / 96.0;
        let logical_w = self.width_px / scale;
        let logical_h = self.height_px / scale;
        let draw_started = std::time::Instant::now();

        let draw_res = {
            unsafe {
                self.d2d_dc.SetTarget(&target);
                self.d2d_dc.SetDpi(dpi_f, dpi_f);
                self.d2d_dc
                    .SetTransform(&windows_numerics_identity(0.0, 0.0));
                self.d2d_dc.BeginDraw();
                self.d2d_dc.Clear(Some(&D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }));
            }
            draw_fn(&self.d2d_dc, logical_w, logical_h)
        };
        let end_res =
            unsafe { self.d2d_dc.EndDraw(None, None) }.map_err(|err| WinBarError::ComInit {
                hresult: err.code().0,
                context: "d2d_dc.EndDraw",
            });
        unsafe {
            self.d2d_dc.SetTarget(None);
        }
        draw_res?;
        end_res?;

        // Vsync-paced swap chain present (prevents tearing and wasted frames).
        let present_started = std::time::Instant::now();
        let hr = unsafe { self.swap_chain.Present(1, DXGI_PRESENT(0)) };
        let elapsed = frame_started.elapsed();
        if elapsed > std::time::Duration::from_millis(20) {
            tracing::debug!(
                setup_us = draw_started.duration_since(frame_started).as_micros() as u64,
                draw_us = present_started.duration_since(draw_started).as_micros() as u64,
                present_us = present_started.elapsed().as_micros() as u64,
                "Slow composition frame"
            );
        }
        if hr.is_err() {
            return Err(WinBarError::ComInit {
                hresult: hr.0,
                context: "swap_chain.Present",
            });
        }
        Ok(())
    }
}

fn to_winrt_color(c: Rgba) -> Color {
    Color {
        A: c.a,
        R: c.r,
        G: c.g,
        B: c.b,
    }
}

fn windows_numerics_identity(tx: f32, ty: f32) -> Matrix3x2 {
    Matrix3x2 {
        M11: 1.0,
        M12: 0.0,
        M21: 0.0,
        M22: 1.0,
        M31: tx,
        M32: ty,
    }
}

fn comp_err(context: &'static str) -> impl Fn(windows::core::Error) -> WinBarError {
    move |err| WinBarError::ComInit {
        hresult: err.code().0,
        context,
    }
}

impl Drop for CompositionHost {
    fn drop(&mut self) {
        use windows::core::Interface;
        crate::render::cache::clear_brush_cache_for(&self.d2d_dc);
        crate::media::art::clear_art_cache_for_dc(self.d2d_dc.as_raw() as usize);
    }
}
