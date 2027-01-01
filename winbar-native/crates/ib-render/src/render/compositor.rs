//! Windows.UI.Composition visual tree hosting true host backdrop blur, tint, highlight, and
//! a dedicated per-window `DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL` Composition SwapChain.
//!
//! Why SwapChain instead of `CompositionDrawingSurface`:
//! `CompositionDrawingSurface` packs multiple windows into a shared virtual atlas whose
//! `BeginDraw` `updateOffset` changes between frames (`(2,0)`, `(1,2)`, `(453,2)`, `(1,39)`),
//! causing DirectWrite pixel-snapping / text vertical jitter on 125%+ DPI. A dedicated
//! SwapChain always renders at exact origin `(0.0, 0.0)` with zero jitter and zero edge bleed.

use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    AnimationIterationBehavior, CompositionBrush, CompositionGeometricClip,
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
use crate::render::effect::Effect;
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
    backdrop_brush: Option<CompositionBrush>,
    backdrop_is_dark: Option<bool>,
    last_glass: Option<ResolvedGlass>,
    media_wave: Vec<(SpriteVisual, CompositionRoundedRectangleGeometry)>,
    #[allow(clippy::type_complexity)]
    media_wave_frame: Option<((f32, f32, f32, f32, Rgba), [f32; 5])>,
    media_wave_brush: Option<windows::UI::Composition::CompositionColorBrush>,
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
        // Opt the HWND into DWM's HostBackdropBrush on Windows 11 (without this attribute,
        // `CreateHostBackdropBrush()` renders solid pitch black RGB(0, 0, 0)!).
        if enable_backdrop {
            let on: i32 = 1;
            unsafe {
                let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                    hwnd,
                    windows::Win32::Graphics::Dwm::DWMWA_USE_HOSTBACKDROPBRUSH,
                    (&on as *const i32).cast(),
                    std::mem::size_of::<i32>() as u32,
                );
            }
        }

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
            build_saturated_backdrop(&compositor, true)
        } else {
            None
        };
        let backdrop_supported = backdrop_brush.is_some();
        let backdrop_is_dark = backdrop_supported.then_some(true);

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
            backdrop_is_dark,
            last_glass: None,
            media_wave: Vec::new(),
            media_wave_frame: None,
            media_wave_brush: None,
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
        let _ = self.clip_geom.StopAnimation(windows::core::h!("Offset"));
        let _ = self.clip_geom.StopAnimation(windows::core::h!("Size"));
        let _ = self
            .clip_geom
            .StopAnimation(windows::core::h!("CornerRadius"));
        let _ = self.clip_geom.SetOffset(Vector2 { X: 0.0, Y: 0.0 });
        self.clip_geom
            .SetSize(sz)
            .map_err(comp_err("clip.SetSize"))?;
        let clamped_r = radius_px.max(0.0).min(w.min(h) * 0.5);
        self.clip_geom
            .SetCornerRadius(Vector2 {
                X: clamped_r,
                Y: clamped_r,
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

    /// Updates the retained media indicator without presenting the bar swap chain.
    pub fn update_media_wave(
        &mut self,
        placement: Option<(f32, f32, f32, f32, Rgba)>,
        levels: [f32; 5],
    ) -> Result<()> {
        let frame = placement.map(|placement| (placement, levels));
        if self.media_wave_frame == frame {
            return Ok(());
        }
        let Some((x, center_y, scale, visibility, color)) = placement else {
            for (visual, _) in &self.media_wave {
                visual
                    .SetIsVisible(false)
                    .map_err(comp_err("media wave hide"))?;
            }
            self.media_wave_frame = None;
            return Ok(());
        };
        if self.media_wave_brush.is_none() {
            self.media_wave_brush = Some(
                self.compositor
                    .CreateColorBrushWithColor(to_winrt_color(color))
                    .map_err(comp_err("media wave brush"))?,
            );
        }
        let Some(brush) = &self.media_wave_brush else {
            return Ok(());
        };
        let color = to_winrt_color(color);
        if brush.Color().ok() != Some(color) {
            brush
                .SetColor(color)
                .map_err(comp_err("media wave color"))?;
        }
        while self.media_wave.len() < levels.len() {
            let visual = self
                .compositor
                .CreateSpriteVisual()
                .map_err(comp_err("media wave visual"))?;
            let geometry = self
                .compositor
                .CreateRoundedRectangleGeometry()
                .map_err(comp_err("media wave geometry"))?;
            let clip = self
                .compositor
                .CreateGeometricClipWithGeometry(&geometry)
                .map_err(comp_err("media wave clip"))?;
            visual
                .SetClip(&clip)
                .map_err(comp_err("media wave set clip"))?;
            visual
                .SetBrush(brush)
                .map_err(comp_err("media wave set brush"))?;
            self.root
                .Children()
                .map_err(comp_err("media wave children"))?
                .InsertAtTop(&visual)
                .map_err(comp_err("media wave insert"))?;
            self.media_wave.push((visual, geometry));
        }
        for (i, ((visual, geometry), level)) in self.media_wave.iter().zip(levels).enumerate() {
            let height = (13.0 * level * (0.65 + 0.35 * visibility)).max(2.6) * scale;
            let size = Vector2 {
                X: 2.4 * scale,
                Y: height,
            };
            let radius = 1.2 * scale;
            geometry
                .SetSize(size)
                .map_err(comp_err("media wave geometry size"))?;
            geometry
                .SetCornerRadius(Vector2 {
                    X: radius,
                    Y: radius,
                })
                .map_err(comp_err("media wave radius"))?;
            visual.SetSize(size).map_err(comp_err("media wave size"))?;
            visual
                .SetOffset(Vector3 {
                    X: (x + i as f32 * 4.0) * scale,
                    Y: center_y * scale - height * 0.5,
                    Z: 0.0,
                })
                .map_err(comp_err("media wave offset"))?;
            visual
                .SetIsVisible(true)
                .map_err(comp_err("media wave show"))?;
        }
        self.media_wave_frame = frame;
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
            let theme_flipped = self.backdrop_is_dark != Some(glass.is_dark);
            if theme_flipped
                && let Some(brush) = build_saturated_backdrop(&self.compositor, glass.is_dark)
            {
                self.backdrop_brush = Some(brush);
                self.backdrop_is_dark = Some(glass.is_dark);
            }
            if let Some(brush) = self.backdrop_brush.as_ref()
                && (!prev_use || self.last_glass.is_none() || theme_flipped)
            {
                self.backdrop
                    .SetBrush(brush)
                    .map_err(comp_err("backdrop.SetBrush"))?;
                for (vis, _, _) in &self.island_backdrops {
                    let _ = vis.SetBrush(brush);
                }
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

        let tint_changed = self.last_glass.map(|g| (g.tint, g.tint_top, g.tint_bot))
            != Some((glass.tint, glass.tint_top, glass.tint_bot));
        if tint_changed {
            if glass.tint.a == 0 {
                let clear = self
                    .compositor
                    .CreateColorBrushWithColor(to_winrt_color(glass.tint))
                    .map_err(comp_err("CreateColorBrush(tint)"))?;
                self.tint
                    .SetBrush(&clear)
                    .map_err(comp_err("tint.SetBrush"))?;
            } else if let Ok(grad) = self.compositor.CreateLinearGradientBrush() {
                // Exact v4 vertical gradient tint: luminance-locked HSL top & bottom stops.
                let _ = grad.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 });
                let _ = grad.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 });
                if let Ok(stops) = grad.ColorStops() {
                    let top = self
                        .compositor
                        .CreateColorGradientStopWithOffsetAndColor(
                            0.0,
                            to_winrt_color(glass.tint_top),
                        )
                        .map_err(comp_err("tint.stop0"))?;
                    let bot = self
                        .compositor
                        .CreateColorGradientStopWithOffsetAndColor(
                            1.0,
                            to_winrt_color(glass.tint_bot),
                        )
                        .map_err(comp_err("tint.stop1"))?;
                    let _ = stops.Append(&top);
                    let _ = stops.Append(&bot);
                }
                self.tint
                    .SetBrush(&grad)
                    .map_err(comp_err("tint.SetBrush"))?;
            } else {
                let tint_brush = self
                    .compositor
                    .CreateColorBrushWithColor(to_winrt_color(glass.tint))
                    .map_err(comp_err("CreateColorBrush(tint)"))?;
                self.tint
                    .SetBrush(&tint_brush)
                    .map_err(comp_err("tint.SetBrush"))?;
            }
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

    /// Plays a GPU compositor spring entrance (matching Smooth's `panel` spring:
    /// `omega = 15 rad/s, zeta = 0.78`) with snappy opacity fade-in.
    pub fn play_entrance_scaled(&self, mode: MotionMode, dpi_scale: f32) -> Result<()> {
        stop_visual_anims(&self.root);

        let _ = self.root.SetCenterPoint(Vector3 {
            X: self.width_px * 0.5,
            Y: 0.0,
            Z: 0.0,
        });
        let Some(k) = spring_speed(mode) else {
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
        };

        let s = dpi_scale.clamp(0.75, 3.0);
        start_fade(
            &self.compositor,
            &self.root,
            0.0,
            1.0,
            (145.0 / k).round() as u32,
        );
        start_spring_vec3(
            &self.compositor,
            &self.root,
            "Offset",
            15.0 * k,
            0.78,
            Vector3 {
                X: 0.0,
                Y: -14.0 * s,
                Z: 0.0,
            },
            Vector3 {
                X: 0.0,
                Y: 0.0,
                Z: 0.0,
            },
        );
        start_spring_vec3(
            &self.compositor,
            &self.root,
            "Scale",
            15.0 * k,
            0.78,
            Vector3 {
                X: 0.96,
                Y: 0.96,
                Z: 1.0,
            },
            Vector3 {
                X: 1.0,
                Y: 1.0,
                Z: 1.0,
            },
        );
        Ok(())
    }

    /// `infinity-v4`-style **expand-from-bar-pill morph** entrance driven natively by a
    /// `CompositionPropertySet` (`x, y, w, h, r`) + `ExpressionAnimation` + `SpringScalarAnimation`
    /// on the GPU compositor (0% CPU cost, silky 60/120/144 Hz).
    #[allow(clippy::too_many_arguments)]
    pub fn play_expand_from_anchor(
        &self,
        mode: MotionMode,
        dpi_scale: f32,
        anchor_x_px: f32,
        anchor_w_px: f32,
        anchor_h_px: f32,
        pill_r_px: f32,
        target_r_px: f32,
    ) -> Result<()> {
        stop_visual_anims(&self.root);
        let _ = self.content.StopAnimation(windows::core::h!("Opacity"));
        let _ = self.clip_geom.StopAnimation(windows::core::h!("Offset"));
        let _ = self.clip_geom.StopAnimation(windows::core::h!("Size"));
        let _ = self
            .clip_geom
            .StopAnimation(windows::core::h!("CornerRadius"));

        let Some(k) = spring_speed(mode) else {
            let _ = self.root.SetOpacity(1.0);
            let _ = self.content.SetOpacity(1.0);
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
            let _ = self.clip_geom.SetOffset(Vector2 { X: 0.0, Y: 0.0 });
            let _ = self.clip_geom.SetSize(Vector2 {
                X: self.width_px,
                Y: self.height_px,
            });
            let clamped = target_r_px
                .max(0.0)
                .min(self.width_px.min(self.height_px) * 0.5);
            let _ = self.clip_geom.SetCornerRadius(Vector2 {
                X: clamped,
                Y: clamped,
            });
            return Ok(());
        };

        let props = self
            .compositor
            .CreatePropertySet()
            .map_err(comp_err("CreatePropertySet(expand)"))?;
        let start_w = anchor_w_px.clamp(28.0, self.width_px);
        let start_h = anchor_h_px.clamp(20.0, self.height_px);
        let start_x = anchor_x_px.clamp(0.0, (self.width_px - start_w).max(0.0));
        let start_r = pill_r_px.clamp(0.0, start_w.min(start_h) * 0.5);
        let end_r = target_r_px
            .max(0.0)
            .min(self.width_px.min(self.height_px) * 0.5);

        let _ = props.InsertScalar(windows::core::h!("x"), start_x);
        let _ = props.InsertScalar(windows::core::h!("y"), 0.0);
        let _ = props.InsertScalar(windows::core::h!("w"), start_w);
        let _ = props.InsertScalar(windows::core::h!("h"), start_h);
        let _ = props.InsertScalar(windows::core::h!("r"), start_r);

        let bind_expr = |prop: &windows::core::HSTRING, expr: &windows::core::HSTRING| {
            if let Ok(anim) = self
                .compositor
                .CreateExpressionAnimationWithExpression(expr)
            {
                let _ = anim.SetReferenceParameter(windows::core::h!("g"), &props);
                let _ = self.clip_geom.StartAnimation(prop, &anim);
            }
        };
        bind_expr(
            windows::core::h!("Offset"),
            windows::core::h!("Vector2(g.x, g.y)"),
        );
        bind_expr(
            windows::core::h!("Size"),
            windows::core::h!("Vector2(g.w, g.h)"),
        );
        bind_expr(
            windows::core::h!("CornerRadius"),
            windows::core::h!("Vector2(Min(g.r, Min(g.w, g.h) / 2), Min(g.r, Min(g.w, g.h) / 2))"),
        );

        let omega = 14.0 * k;
        let zeta = 0.76;
        start_spring_prop(&self.compositor, &props, "x", omega, zeta, start_x, 0.0);
        start_spring_prop(
            &self.compositor,
            &props,
            "w",
            omega,
            zeta,
            start_w,
            self.width_px,
        );
        start_spring_prop(
            &self.compositor,
            &props,
            "h",
            omega,
            zeta,
            start_h,
            self.height_px,
        );
        start_spring_prop(
            &self.compositor,
            &props,
            "r",
            15.5 * k,
            0.80,
            start_r,
            end_r,
        );

        // Tuck starting edge right into the bar pill so the glass unfolds straight out of it.
        let s = dpi_scale.clamp(0.75, 3.0);
        let _ = self.root.SetScale(Vector3 {
            X: 1.0,
            Y: 1.0,
            Z: 1.0,
        });
        start_fade(
            &self.compositor,
            &self.root,
            0.55,
            1.0,
            (95.0 / k).round() as u32,
        );
        start_fade_sprite(
            &self.compositor,
            &self.content,
            0.0,
            1.0,
            (175.0 / k).round() as u32,
        );
        start_spring_vec3(
            &self.compositor,
            &self.root,
            "Offset",
            omega,
            0.80,
            Vector3 {
                X: 0.0,
                Y: -(start_h * 0.65).max(16.0 * s),
                Z: 0.0,
            },
            Vector3 {
                X: 0.0,
                Y: 0.0,
                Z: 0.0,
            },
        );
        Ok(())
    }

    /// Reverses the morph: collapses the glass panel smoothly back toward its bar pill on close.
    #[allow(clippy::too_many_arguments)]
    pub fn play_collapse_to_anchor(
        &self,
        mode: MotionMode,
        dpi_scale: f32,
        anchor_x_px: f32,
        anchor_w_px: f32,
        anchor_h_px: f32,
        pill_r_px: f32,
        current_r_px: f32,
    ) -> Result<()> {
        let Some(k) = spring_speed(mode) else {
            let _ = self.root.SetOpacity(0.0);
            return Ok(());
        };
        let props = self
            .compositor
            .CreatePropertySet()
            .map_err(comp_err("CreatePropertySet(collapse)"))?;
        let end_w = anchor_w_px.clamp(28.0, self.width_px);
        let end_h = anchor_h_px.clamp(20.0, self.height_px);
        let end_x = anchor_x_px.clamp(0.0, (self.width_px - end_w).max(0.0));
        let end_r = pill_r_px.clamp(0.0, end_w.min(end_h) * 0.5);
        let start_r = current_r_px
            .max(0.0)
            .min(self.width_px.min(self.height_px) * 0.5);

        let _ = props.InsertScalar(windows::core::h!("x"), 0.0);
        let _ = props.InsertScalar(windows::core::h!("y"), 0.0);
        let _ = props.InsertScalar(windows::core::h!("w"), self.width_px);
        let _ = props.InsertScalar(windows::core::h!("h"), self.height_px);
        let _ = props.InsertScalar(windows::core::h!("r"), start_r);

        let bind_expr = |prop: &windows::core::HSTRING, expr: &windows::core::HSTRING| {
            if let Ok(anim) = self
                .compositor
                .CreateExpressionAnimationWithExpression(expr)
            {
                let _ = anim.SetReferenceParameter(windows::core::h!("g"), &props);
                let _ = self.clip_geom.StartAnimation(prop, &anim);
            }
        };
        bind_expr(
            windows::core::h!("Offset"),
            windows::core::h!("Vector2(g.x, g.y)"),
        );
        bind_expr(
            windows::core::h!("Size"),
            windows::core::h!("Vector2(g.w, g.h)"),
        );
        bind_expr(
            windows::core::h!("CornerRadius"),
            windows::core::h!("Vector2(Min(g.r, Min(g.w, g.h) / 2), Min(g.r, Min(g.w, g.h) / 2))"),
        );

        let omega = 22.0 * k;
        start_spring_prop(&self.compositor, &props, "x", omega, 0.90, 0.0, end_x);
        start_spring_prop(
            &self.compositor,
            &props,
            "w",
            omega,
            0.90,
            self.width_px,
            end_w,
        );
        start_spring_prop(
            &self.compositor,
            &props,
            "h",
            omega,
            0.90,
            self.height_px,
            end_h,
        );
        start_spring_prop(&self.compositor, &props, "r", omega, 0.90, start_r, end_r);

        let s = dpi_scale.clamp(0.75, 3.0);
        start_fade_sprite(
            &self.compositor,
            &self.content,
            1.0,
            0.0,
            (90.0 / k).round() as u32,
        );
        start_fade(
            &self.compositor,
            &self.root,
            1.0,
            0.0,
            (140.0 / k).round() as u32,
        );
        start_spring_vec3(
            &self.compositor,
            &self.root,
            "Offset",
            omega,
            0.90,
            Vector3 {
                X: 0.0,
                Y: 0.0,
                Z: 0.0,
            },
            Vector3 {
                X: 0.0,
                Y: -(end_h * 0.55).max(12.0 * s),
                Z: 0.0,
            },
        );
        Ok(())
    }

    /// Smooth GPU spring drill-down when switching from the Tools hub into a sub-widget
    /// (Screenshot, Clipboard, Notes, or Pomodoro).
    pub fn play_tool_transition(&self, mode: MotionMode, dpi_scale: f32) -> Result<()> {
        stop_visual_anims(&self.root);
        let _ = self.root.SetCenterPoint(Vector3 {
            X: self.width_px * 0.5,
            Y: 0.0,
            Z: 0.0,
        });
        let Some(k) = spring_speed(mode) else {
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
        };
        let s = dpi_scale.clamp(0.75, 3.0);
        start_fade(
            &self.compositor,
            &self.root,
            0.0,
            1.0,
            (140.0 / k).round() as u32,
        );
        start_spring_vec3(
            &self.compositor,
            &self.root,
            "Offset",
            17.5 * k,
            0.80,
            Vector3 {
                X: 12.0 * s,
                Y: -8.0 * s,
                Z: 0.0,
            },
            Vector3 {
                X: 0.0,
                Y: 0.0,
                Z: 0.0,
            },
        );
        start_spring_vec3(
            &self.compositor,
            &self.root,
            "Scale",
            17.5 * k,
            0.80,
            Vector3 {
                X: 0.955,
                Y: 0.955,
                Z: 1.0,
            },
            Vector3 {
                X: 1.0,
                Y: 1.0,
                Z: 1.0,
            },
        );
        Ok(())
    }

    /// Plays a Raycast/macOS-style GPU spring entrance (`scale 0.935→1.0`, `offsetY -18→0`).
    pub fn play_spotlight_entrance(&self, mode: MotionMode, dpi_scale: f32) -> Result<()> {
        stop_visual_anims(&self.root);
        let _ = self.root.SetCenterPoint(Vector3 {
            X: self.width_px * 0.5,
            Y: self.height_px * 0.35,
            Z: 0.0,
        });
        let Some(k) = spring_speed(mode) else {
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
        };
        let s = dpi_scale.clamp(0.75, 3.0);
        start_fade(
            &self.compositor,
            &self.root,
            0.0,
            1.0,
            (120.0 / k).round() as u32,
        );
        start_spring_vec3(
            &self.compositor,
            &self.root,
            "Offset",
            20.0 * k,
            0.80,
            Vector3 {
                X: 0.0,
                Y: -18.0 * s,
                Z: 0.0,
            },
            Vector3 {
                X: 0.0,
                Y: 0.0,
                Z: 0.0,
            },
        );
        start_spring_vec3(
            &self.compositor,
            &self.root,
            "Scale",
            20.0 * k,
            0.80,
            Vector3 {
                X: 0.935,
                Y: 0.935,
                Z: 1.0,
            },
            Vector3 {
                X: 1.0,
                Y: 1.0,
                Z: 1.0,
            },
        );
        Ok(())
    }

    /// Plays a critically damped GPU retreat spring (`zeta = 1.0`: zero overshoot bounce on exit).
    pub fn play_spotlight_exit(&self, mode: MotionMode, dpi_scale: f32) -> Result<()> {
        stop_visual_anims(&self.root);
        let Some(k) = spring_speed(mode) else {
            let _ = self.root.SetOpacity(0.0);
            return Ok(());
        };
        let _ = self.root.SetCenterPoint(Vector3 {
            X: self.width_px * 0.5,
            Y: self.height_px * 0.35,
            Z: 0.0,
        });
        let s = dpi_scale.clamp(0.75, 3.0);
        start_fade(
            &self.compositor,
            &self.root,
            1.0,
            0.0,
            (95.0 / k).round() as u32,
        );
        start_spring_vec3(
            &self.compositor,
            &self.root,
            "Offset",
            22.0 * k,
            1.0,
            Vector3 {
                X: 0.0,
                Y: 0.0,
                Z: 0.0,
            },
            Vector3 {
                X: 0.0,
                Y: -10.0 * s,
                Z: 0.0,
            },
        );
        start_spring_vec3(
            &self.compositor,
            &self.root,
            "Scale",
            22.0 * k,
            1.0,
            Vector3 {
                X: 1.0,
                Y: 1.0,
                Z: 1.0,
            },
            Vector3 {
                X: 0.965,
                Y: 0.965,
                Z: 1.0,
            },
        );
        Ok(())
    }

    /// Plays a critically damped compositor retreat exit (for smooth popup dismissal).
    pub fn play_exit(&self, mode: MotionMode) -> Result<()> {
        stop_visual_anims(&self.root);
        let Some(k) = spring_speed(mode) else {
            self.root.SetOpacity(0.0).map_err(comp_err("SetOpacity"))?;
            return Ok(());
        };
        let _ = self.root.SetCenterPoint(Vector3 {
            X: self.width_px * 0.5,
            Y: 0.0,
            Z: 0.0,
        });
        start_fade(
            &self.compositor,
            &self.root,
            1.0,
            0.0,
            (100.0 / k).round() as u32,
        );
        start_spring_vec3(
            &self.compositor,
            &self.root,
            "Offset",
            22.0 * k,
            1.0,
            Vector3 {
                X: 0.0,
                Y: 0.0,
                Z: 0.0,
            },
            Vector3 {
                X: 0.0,
                Y: -8.0,
                Z: 0.0,
            },
        );
        start_spring_vec3(
            &self.compositor,
            &self.root,
            "Scale",
            22.0 * k,
            1.0,
            Vector3 {
                X: 1.0,
                Y: 1.0,
                Z: 1.0,
            },
            Vector3 {
                X: 0.97,
                Y: 0.97,
                Z: 1.0,
            },
        );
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

/// Builds a live `HostBackdropBrush` boosted through Direct2D's `Saturation` effect
/// (`1.55` dark / `1.35` light), matching Smooth's liquid-glass vibrancy.
fn build_saturated_backdrop(compositor: &Compositor, is_dark: bool) -> Option<CompositionBrush> {
    let behind = compositor.CreateHostBackdropBrush().ok()?;
    let sat = if is_dark { 1.55 } else { 1.35 };
    let compiled = (|| -> windows::core::Result<CompositionBrush> {
        let src = windows::UI::Composition::CompositionEffectSourceParameter::Create(
            windows::core::h!("behind"),
        )?;
        let fx = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, sat);
        let brush = compositor.CreateEffectFactory(&fx)?.CreateBrush()?;
        brush.SetSourceParameter(windows::core::h!("behind"), &behind)?;
        brush.cast()
    })();
    compiled.ok().or_else(|| behind.cast().ok())
}

fn stop_visual_anims(target: &ContainerVisual) {
    for p in [
        "Opacity", "Offset", "Offset.X", "Offset.Y", "Scale", "Scale.X", "Scale.Y",
    ] {
        let _ = target.StopAnimation(&windows::core::HSTRING::from(p));
    }
}

fn spring_speed(mode: MotionMode) -> Option<f32> {
    match mode {
        MotionMode::Expressive => Some(1.0),
        MotionMode::Crisp => Some(1.38),
        MotionMode::Reduced => None,
    }
}

fn start_fade(compositor: &Compositor, target: &ContainerVisual, from: f32, to: f32, dur_ms: u32) {
    let prop = windows::core::HSTRING::from("Opacity");
    let Ok(anim) = compositor.CreateScalarKeyFrameAnimation() else {
        let _ = target.SetOpacity(to);
        return;
    };
    let _ = anim.InsertKeyFrame(0.0, from);
    if let Ok(ease) = compositor
        .CreateCubicBezierEasingFunction(Vector2 { X: 0.22, Y: 1.0 }, Vector2 { X: 0.36, Y: 1.0 })
    {
        let _ = anim.InsertKeyFrameWithEasingFunction(1.0, to, &ease);
    } else {
        let _ = anim.InsertKeyFrame(1.0, to);
    }
    let _ = anim.SetDuration(windows::Foundation::TimeSpan {
        Duration: (dur_ms.max(40) as i64) * 10_000,
    });
    let _ = anim.SetIterationBehavior(AnimationIterationBehavior::Count);
    let _ = anim.SetIterationCount(1);
    let _ = target.StartAnimation(&prop, &anim);
}

fn start_fade_sprite(
    compositor: &Compositor,
    target: &SpriteVisual,
    from: f32,
    to: f32,
    dur_ms: u32,
) {
    let prop = windows::core::HSTRING::from("Opacity");
    let Ok(anim) = compositor.CreateScalarKeyFrameAnimation() else {
        let _ = target.SetOpacity(to);
        return;
    };
    let _ = anim.InsertKeyFrame(0.0, from);
    if let Ok(ease) = compositor
        .CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1.0 }, Vector2 { X: 0.3, Y: 1.0 })
    {
        let _ = anim.InsertKeyFrameWithEasingFunction(1.0, to, &ease);
    } else {
        let _ = anim.InsertKeyFrame(1.0, to);
    }
    let _ = anim.SetDuration(windows::Foundation::TimeSpan {
        Duration: (dur_ms.max(40) as i64) * 10_000,
    });
    let _ = anim.SetIterationBehavior(AnimationIterationBehavior::Count);
    let _ = anim.SetIterationCount(1);
    let _ = target.StartAnimation(&prop, &anim);
}

fn start_spring_prop(
    compositor: &Compositor,
    props: &windows::UI::Composition::CompositionPropertySet,
    name: &str,
    omega: f32,
    zeta: f32,
    from: f32,
    to: f32,
) {
    let prop = windows::core::HSTRING::from(name);
    let Ok(spring) = compositor.CreateSpringScalarAnimation() else {
        let _ = props.InsertScalar(&prop, to);
        return;
    };
    let period_s = (1.0 / omega.max(1.0)).max(0.005);
    let _ = spring.SetPeriod(windows::Foundation::TimeSpan {
        Duration: (period_s * 10_000_000.0) as i64,
    });
    let _ = spring.SetDampingRatio(zeta.clamp(0.1, 1.5));
    if let Ok(r) = windows::Foundation::PropertyValue::CreateSingle(from)
        .and_then(|v| v.cast::<windows::Foundation::IReference<f32>>())
    {
        let _ = spring.SetInitialValue(&r);
    }
    if let Ok(r) = windows::Foundation::PropertyValue::CreateSingle(to)
        .and_then(|v| v.cast::<windows::Foundation::IReference<f32>>())
    {
        let _ = spring.SetFinalValue(&r);
    }
    let _ = props.StartAnimation(&prop, &spring);
}

fn start_spring_scalar(
    compositor: &Compositor,
    target: &ContainerVisual,
    property: &str,
    omega: f32,
    zeta: f32,
    from: f32,
    to: f32,
) {
    let prop = windows::core::HSTRING::from(property);
    let Ok(spring) = compositor.CreateSpringScalarAnimation() else {
        return;
    };
    // Period in Windows Composition spring physics is 1 / omega (seconds), not 2*pi/omega.
    let period_s = (1.0 / omega.max(1.0)).max(0.005);
    let _ = spring.SetPeriod(windows::Foundation::TimeSpan {
        Duration: (period_s * 10_000_000.0) as i64,
    });
    let _ = spring.SetDampingRatio(zeta.clamp(0.1, 1.5));
    if let Ok(r) = windows::Foundation::PropertyValue::CreateSingle(from)
        .and_then(|v| v.cast::<windows::Foundation::IReference<f32>>())
    {
        let _ = spring.SetInitialValue(&r);
    }
    if let Ok(r) = windows::Foundation::PropertyValue::CreateSingle(to)
        .and_then(|v| v.cast::<windows::Foundation::IReference<f32>>())
    {
        let _ = spring.SetFinalValue(&r);
    }
    let _ = target.StartAnimation(&prop, &spring);
}

fn start_spring_vec3(
    compositor: &Compositor,
    target: &ContainerVisual,
    property: &str,
    omega: f32,
    zeta: f32,
    from: Vector3,
    to: Vector3,
) {
    if (from.X - to.X).abs() > 1e-4 {
        start_spring_scalar(
            compositor,
            target,
            &format!("{property}.X"),
            omega,
            zeta,
            from.X,
            to.X,
        );
    }
    if (from.Y - to.Y).abs() > 1e-4 {
        start_spring_scalar(
            compositor,
            target,
            &format!("{property}.Y"),
            omega,
            zeta,
            from.Y,
            to.Y,
        );
    }
    if (from.Z - to.Z).abs() > 1e-4 {
        start_spring_scalar(
            compositor,
            target,
            &format!("{property}.Z"),
            omega,
            zeta,
            from.Z,
            to.Z,
        );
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
        crate::render::cache::run_dc_drop_hooks(self.d2d_dc.as_raw() as usize);
    }
}
