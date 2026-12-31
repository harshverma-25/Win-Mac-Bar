//! Glass material resolution, capability probing, and readable solid fallback.
//!
//! Uses real Windows host backdrop composition when available and transparency is enabled;
//! never simulates blur via desktop capture loops.

use windows::UI::ViewManagement::UISettings;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows::core::HSTRING;

use crate::theme::tokens::SemanticTokens;

/// Target window surface kind used to compute single-layer glass tint without double-blending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlassSurface {
    /// Top menu bar (blur on `HostBackdropBrush`, single scrim painted per-bar/per-island in D2D).
    Bar,
    /// Floating popup shell (single tint owned by Composition backdrop + translucent D2D cards).
    Popup,
    /// Opaque window such as Settings (no `HostBackdropBrush` allocation).
    Opaque,
}

/// Material modes supported by the WinBar glass engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GlassMaterial {
    /// True translucent host backdrop (`Live`) blurring windows behind.
    #[default]
    Frosted,
    /// Lighter host backdrop letting more desktop color through.
    Clear,
    /// Cost-saving wallpaper-tinted translucent glass without live behind-window blur.
    Wallpaper,
    /// High-legibility opaque/dense fallback when transparency is off or unsupported.
    Solid,
}

impl GlassMaterial {
    pub fn label(self) -> &'static str {
        match self {
            Self::Frosted => "Live",
            Self::Clear => "Clear",
            Self::Wallpaper => "Wallpaper",
            Self::Solid => "Solid",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "frosted" | "live" => Some(Self::Frosted),
            "clear" => Some(Self::Clear),
            "wallpaper" => Some(Self::Wallpaper),
            "solid" => Some(Self::Solid),
            _ => None,
        }
    }

    pub fn all() -> [Self; 3] {
        [Self::Frosted, Self::Wallpaper, Self::Solid]
    }
}

/// Premultiplied/straight ARGB color descriptor (`0..=255` per channel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Converts to normalized straight-alpha `(r, g, b, a)` floats for Direct2D.
    pub fn to_d2d(self) -> (f32, f32, f32, f32) {
        (
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        )
    }
}

/// Resolved layer colors and backdrop decision for a glass shell (v4-parity vertical gradient tint + rim).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedGlass {
    pub requested: GlassMaterial,
    pub effective: GlassMaterial,
    pub use_host_backdrop: bool,
    pub use_wallpaper_backdrop: bool,
    pub is_dark: bool,
    pub tint: Rgba,
    pub tint_top: Rgba,
    pub tint_bot: Rgba,
    pub rim_top: Rgba,
    pub rim_bot: Rgba,
    pub border: Rgba,
    pub specular_top: Rgba,
    pub text_primary: Rgba,
    pub text_muted: Rgba,
    pub pill_bg: Rgba,
    pub pill_hover: Rgba,
    pub pill_active: Rgba,
    pub accent: Rgba,
}

/// Probes whether Windows currently allows transparency / advanced composition effects.
/// Checks both `UISettings::AdvancedEffectsEnabled()` and registry `EnableTransparency`.
pub fn system_transparency_enabled() -> bool {
    let advanced_ok = match UISettings::new() {
        Ok(settings) => settings.AdvancedEffectsEnabled().unwrap_or(false),
        Err(_) => false,
    };
    if !advanced_ok {
        return false;
    }
    let sub = HSTRING::from(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let val = HSTRING::from("EnableTransparency");
    let mut hkey = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &sub, None, KEY_READ, &mut hkey) }.is_ok() {
        let mut kind = REG_VALUE_TYPE::default();
        let mut buf = [0u8; 4];
        let mut size = buf.len() as u32;
        let ok = unsafe {
            RegQueryValueExW(
                hkey,
                &val,
                None,
                Some(&mut kind),
                Some(buf.as_mut_ptr()),
                Some(&mut size),
            )
        };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if ok.is_ok() && size == 4 && u32::from_le_bytes(buf) == 0 {
            return false;
        }
    }
    true
}

/// WCA Acrylic tint alpha formula shared by Bar, Islands, and Popups.
///
/// Tuned for clear, airy frosted glass so the wallpaper and backscreen windows stay visibly clear.
pub fn acrylic_tint_alpha(opacity: f32, blur_strength: i32, is_dark: bool) -> f32 {
    if blur_strength <= 0 {
        return 0.0;
    }
    let op = opacity.clamp(0.0, 1.0);
    let b_scale = (blur_strength as f32 / 100.0).clamp(0.0, 1.0);
    let base = if is_dark {
        (op * 0.28 + 0.06).clamp(0.06, 0.36)
    } else {
        (op * 0.32 + 0.08).clamp(0.08, 0.46)
    };
    base * b_scale
}

/// Translucent glass tint scrim overlaid on top of the saturated Composition `HostBackdropBrush`.
///
/// Tuned after Smooth's liquid glass: vibrant wallpaper colours shine through while text stays crisp.
pub fn glass_scrim_alpha(opacity: f32, blur_strength: i32, is_dark: bool) -> f32 {
    let op = opacity.clamp(0.0, 1.0);
    if blur_strength <= 0 {
        return (op + 0.28).clamp(0.86, 0.97);
    }
    if is_dark {
        (0.34 + op * 0.32).clamp(0.34, 0.74)
    } else {
        (0.42 + op * 0.32).clamp(0.42, 0.80)
    }
}

/// Converts RGB `(0..=255)` to HSL `(hue 0..360, sat 0..1, light 0..1)`.
fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let mx = rf.max(gf).max(bf);
    let mn = rf.min(gf).min(bf);
    let l = (mx + mn) * 0.5;
    let d = mx - mn;
    if d < 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
    let h = if (mx - rf).abs() < 1e-5 {
        ((gf - bf) / d).rem_euclid(6.0)
    } else if (mx - gf).abs() < 1e-5 {
        (bf - rf) / d + 2.0
    } else {
        (rf - gf) / d + 4.0
    };
    (h * 60.0, s.min(1.0), l)
}

/// Converts HSL `(hue 0..360, sat 0..1, light 0..1)` to opaque `Rgba`.
fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    (q(r + m), q(g + m), q(b + m))
}

/// Computes `infinity-v4`'s exact HSL luminance-locked vertical gradient glass palette:
/// `(tint_top, tint_bot, rim_top, rim_bot, solid)`.
pub fn v4_glass_palette(
    accent: Rgba,
    is_dark: bool,
    tint_pct: i32,
) -> (Rgba, Rgba, Rgba, Rgba, Rgba) {
    let (h, _, _) = rgb_to_hsl(accent.r, accent.g, accent.b);
    let raw = (tint_pct.clamp(0, 100) as f32) / 100.0;
    // Keep glass visibly translucent across the entire 0..=100% slider (`0.28..=0.78` dark)
    // so even 100% Tint looks like rich coloured glass instead of a flat opaque brick.
    let strength = (0.28 + raw * 0.50).clamp(0.28, 0.78);
    let q = |a: f32| (a.clamp(0.0, 1.0) * 255.0).round() as u8;
    if is_dark {
        let base = hsl_to_rgb(h, 0.16, 0.075);
        let deep = hsl_to_rgb(h, 0.20, 0.055);
        let solid = hsl_to_rgb(h, 0.10, 0.09);
        (
            Rgba::new(base.0, base.1, base.2, q(strength)),
            Rgba::new(deep.0, deep.1, deep.2, q((strength + 0.08).min(0.86))),
            Rgba::new(255, 255, 255, q(0.16)),
            Rgba::new(255, 255, 255, q(0.048)),
            Rgba::new(solid.0, solid.1, solid.2, 255),
        )
    } else {
        // White glass needs extra body so a dark wallpaper doesn't make it look dirty.
        let s = (0.48 + raw * 0.36).clamp(0.48, 0.84);
        let base = hsl_to_rgb(h, 0.30, 0.97);
        let deep_target = hsl_to_rgb(h, 0.35, 0.90);
        let deep = mix_rgb(base, deep_target, 0.6);
        let solid = hsl_to_rgb(h, 0.16, 0.95);
        (
            Rgba::new(base.0, base.1, base.2, q(s)),
            Rgba::new(deep.0, deep.1, deep.2, q((s + 0.06).min(0.90))),
            Rgba::new(255, 255, 255, q(0.70)),
            Rgba::new(255, 255, 255, q(0.21)),
            Rgba::new(solid.0, solid.1, solid.2, 255),
        )
    }
}

/// Maps the user-facing **Tint** slider (`0..=100`) and active glass mode to exact scrim alpha.
pub fn glass_tint_alpha(tint_pct: i32, mode: GlassMaterial, is_dark: bool) -> f32 {
    let raw = tint_pct.clamp(0, 100) as f32 / 100.0;
    let strength = (0.28 + raw * 0.50).clamp(0.28, 0.78);
    match mode {
        GlassMaterial::Frosted | GlassMaterial::Wallpaper => {
            if is_dark {
                strength
            } else {
                (0.48 + raw * 0.36).clamp(0.48, 0.84)
            }
        }
        GlassMaterial::Clear => {
            if is_dark {
                (strength * 0.72).clamp(0.18, 0.72)
            } else {
                (strength * 0.80).clamp(0.26, 0.82)
            }
        }
        GlassMaterial::Solid => 1.0,
    }
}

fn mix_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let k = t.clamp(0.0, 1.0);
    (
        (a.0 as f32 + (b.0 as f32 - a.0 as f32) * k).round() as u8,
        (a.1 as f32 + (b.1 as f32 - a.1 as f32) * k).round() as u8,
        (a.2 as f32 + (b.2 as f32 - a.2 as f32) * k).round() as u8,
    )
}

/// Resolves v4-parity glass surface settings from `WinBarConfig::glass_background` and `glass_tint`.
#[allow(clippy::too_many_arguments)]
pub fn resolve_glass_for_config(
    background: ib_core::config::schema::GlassBackground,
    glass_tint: i32,
    tok: &SemanticTokens,
    bar_opacity: f32,
    blur_strength: i32,
    surface: GlassSurface,
    backdrop_supported: bool,
    transparency_enabled: bool,
) -> ResolvedGlass {
    let requested = match background {
        ib_core::config::schema::GlassBackground::Live => GlassMaterial::Frosted,
        ib_core::config::schema::GlassBackground::Wallpaper => GlassMaterial::Wallpaper,
        ib_core::config::schema::GlassBackground::Solid => GlassMaterial::Solid,
    };
    let mut g = resolve_glass_for_tokens(
        requested,
        tok,
        bar_opacity,
        blur_strength,
        surface,
        backdrop_supported,
        transparency_enabled,
    );
    if tok.high_contrast || surface == GlassSurface::Opaque {
        return g;
    }
    let (ttop, tbot, rtop, rbot, solid) = v4_glass_palette(tok.accent, tok.is_dark, glass_tint);
    g.rim_top = rtop;
    g.rim_bot = rbot;
    g.use_wallpaper_backdrop = matches!(g.effective, GlassMaterial::Wallpaper);
    match g.effective {
        GlassMaterial::Solid => {
            g.tint_top = solid;
            g.tint_bot = solid;
            g.tint = solid;
        }
        GlassMaterial::Frosted | GlassMaterial::Clear | GlassMaterial::Wallpaper => {
            g.tint_top = ttop;
            g.tint_bot = tbot;
            g.tint = Rgba::new(
                ttop.r,
                ttop.g,
                ttop.b,
                if surface == GlassSurface::Bar {
                    0
                } else {
                    ttop.a
                },
            );
        }
    }
    if surface == GlassSurface::Bar {
        // Keep Composition tint transparent on Bar so `paint.rs` paints the vertical gradient
        // cleanly inside Rounded/Floating/Islands clips without tinting gaps.
        g.tint = Rgba::new(g.tint_top.r, g.tint_top.g, g.tint_top.b, 0);
    }
    g
}

/// Keeps dark base RGBs rich and transparent (avoiding pitch-black OR milky grey).
pub fn acrylic_tint_rgb(rgb: (u8, u8, u8), is_dark: bool) -> (u8, u8, u8) {
    if is_dark {
        (rgb.0.max(14), rgb.1.max(16), rgb.2.max(24))
    } else {
        rgb
    }
}

/// Token-driven glass resolver honoring presets, `bar_opacity`, `blur_strength`, `popup_blur`,
/// and High Contrast fallback — eliminating hardcoded dark/light RGBs and double tinting.
pub fn resolve_glass_for_tokens(
    requested: GlassMaterial,
    tok: &SemanticTokens,
    _bar_opacity: f32,
    blur_strength: i32,
    surface: GlassSurface,
    backdrop_supported: bool,
    transparency_enabled: bool,
) -> ResolvedGlass {
    let can_blur = surface != GlassSurface::Opaque
        && !tok.high_contrast
        && backdrop_supported
        && transparency_enabled
        && blur_strength.clamp(0, 100) > 0;
    let effective = match requested {
        GlassMaterial::Solid => GlassMaterial::Solid,
        GlassMaterial::Wallpaper => GlassMaterial::Wallpaper,
        GlassMaterial::Frosted | GlassMaterial::Clear if !can_blur => GlassMaterial::Solid,
        other => other,
    };
    let use_host_backdrop = matches!(effective, GlassMaterial::Frosted | GlassMaterial::Clear);

    let tint = if tok.high_contrast {
        Rgba::new(0, 0, 0, 255)
    } else {
        match surface {
            GlassSurface::Bar => {
                // Single tint source: when blurred, WCA Acrylic owns the blur+tint and D2D paints
                // only the minimal `glass_scrim_alpha` overlay.
                if use_host_backdrop {
                    Rgba::new(tok.bar_bg_rgb.0, tok.bar_bg_rgb.1, tok.bar_bg_rgb.2, 0)
                } else {
                    Rgba::new(tok.bar_bg_rgb.0, tok.bar_bg_rgb.1, tok.bar_bg_rgb.2, 245)
                }
            }
            GlassSurface::Popup => {
                // Composition owns the single saturated HostBackdropBrush + vertical gradient tint.
                let rgb = acrylic_tint_rgb(tok.popup_bg_rgb, tok.is_dark);
                let a = if use_host_backdrop {
                    let s = glass_scrim_alpha(_bar_opacity, blur_strength, tok.is_dark);
                    (s * 255.0).round().clamp(86.0, 205.0) as u8
                } else {
                    (tok.popup_alpha.clamp(0.88, 1.0) * 255.0).round() as u8
                };
                Rgba::new(rgb.0, rgb.1, rgb.2, a)
            }
            GlassSurface::Opaque => Rgba::new(
                tok.window_bg_rgb.0,
                tok.window_bg_rgb.1,
                tok.window_bg_rgb.2,
                255,
            ),
        }
    };

    ResolvedGlass {
        requested,
        effective,
        use_host_backdrop,
        use_wallpaper_backdrop: matches!(effective, GlassMaterial::Wallpaper),
        is_dark: tok.is_dark,
        tint,
        tint_top: Rgba::new(tint.r, tint.g, tint.b, tint.a.saturating_sub(10)),
        tint_bot: Rgba::new(tint.r, tint.g, tint.b, tint.a.saturating_add(14)),
        rim_top: if tok.high_contrast {
            tok.bar_border
        } else if tok.is_dark {
            Rgba::new(255, 255, 255, 41)
        } else {
            Rgba::new(255, 255, 255, 179)
        },
        rim_bot: if tok.high_contrast {
            tok.bar_border
        } else if tok.is_dark {
            Rgba::new(255, 255, 255, 12)
        } else {
            Rgba::new(255, 255, 255, 54)
        },
        border: if tok.high_contrast {
            tok.bar_border
        } else if tok.is_dark {
            Rgba::new(255, 255, 255, if use_host_backdrop { 36 } else { 28 })
        } else {
            Rgba::new(0, 0, 0, 24)
        },
        specular_top: if tok.high_contrast {
            tok.specular_top
        } else if tok.is_dark {
            Rgba::new(255, 255, 255, if use_host_backdrop { 64 } else { 28 })
        } else {
            Rgba::new(255, 255, 255, 224)
        },
        text_primary: tok.fg,
        text_muted: tok.fg_muted,
        pill_bg: tok.control_bg,
        pill_hover: tok.control_hover,
        pill_active: Rgba::new(tok.accent.r, tok.accent.g, tok.accent.b, 224),
        accent: tok.accent,
    }
}

/// Computes the exact tint, border, specular hairline, and fallback for a glass surface.
pub fn resolve_glass(
    requested: GlassMaterial,
    is_dark: bool,
    backdrop_supported: bool,
    transparency_enabled: bool,
) -> ResolvedGlass {
    let can_blur = backdrop_supported && transparency_enabled;
    let effective = match requested {
        GlassMaterial::Solid => GlassMaterial::Solid,
        GlassMaterial::Wallpaper => GlassMaterial::Wallpaper,
        GlassMaterial::Frosted | GlassMaterial::Clear if !can_blur => GlassMaterial::Solid,
        other => other,
    };
    let use_host_backdrop = matches!(effective, GlassMaterial::Frosted | GlassMaterial::Clear);

    let tint = if is_dark {
        match effective {
            GlassMaterial::Frosted => Rgba::new(28, 30, 38, 152),
            GlassMaterial::Clear => Rgba::new(28, 30, 38, 92),
            GlassMaterial::Wallpaper => Rgba::new(26, 30, 42, 224),
            GlassMaterial::Solid => Rgba::new(24, 26, 34, 245),
        }
    } else {
        match effective {
            GlassMaterial::Frosted => Rgba::new(243, 244, 248, 180),
            GlassMaterial::Clear => Rgba::new(243, 244, 248, 118),
            GlassMaterial::Wallpaper => Rgba::new(240, 242, 248, 228),
            GlassMaterial::Solid => Rgba::new(243, 243, 246, 248),
        }
    };

    if is_dark {
        ResolvedGlass {
            requested,
            effective,
            use_host_backdrop,
            use_wallpaper_backdrop: matches!(effective, GlassMaterial::Wallpaper),
            is_dark: true,
            tint,
            tint_top: Rgba::new(tint.r, tint.g, tint.b, tint.a.saturating_sub(10)),
            tint_bot: Rgba::new(tint.r, tint.g, tint.b, tint.a.saturating_add(14)),
            rim_top: Rgba::new(255, 255, 255, 41),
            rim_bot: Rgba::new(255, 255, 255, 12),
            border: Rgba::new(255, 255, 255, if use_host_backdrop { 28 } else { 36 }),
            specular_top: Rgba::new(255, 255, 255, if use_host_backdrop { 44 } else { 24 }),
            text_primary: Rgba::new(245, 246, 250, 255),
            text_muted: Rgba::new(210, 214, 226, 178),
            pill_bg: Rgba::new(255, 255, 255, 20),
            pill_hover: Rgba::new(255, 255, 255, 36),
            pill_active: Rgba::new(10, 132, 255, 220),
            accent: Rgba::new(10, 132, 255, 255),
        }
    } else {
        ResolvedGlass {
            requested,
            effective,
            use_host_backdrop,
            use_wallpaper_backdrop: matches!(effective, GlassMaterial::Wallpaper),
            is_dark: false,
            tint,
            tint_top: Rgba::new(tint.r, tint.g, tint.b, tint.a.saturating_sub(10)),
            tint_bot: Rgba::new(tint.r, tint.g, tint.b, tint.a.saturating_add(14)),
            rim_top: Rgba::new(255, 255, 255, 179),
            rim_bot: Rgba::new(255, 255, 255, 54),
            border: Rgba::new(0, 0, 0, if use_host_backdrop { 22 } else { 32 }),
            specular_top: Rgba::new(255, 255, 255, 210),
            text_primary: Rgba::new(24, 25, 30, 255),
            text_muted: Rgba::new(40, 42, 52, 168),
            pill_bg: Rgba::new(0, 0, 0, 14),
            pill_hover: Rgba::new(0, 0, 0, 26),
            pill_active: Rgba::new(0, 103, 192, 230),
            accent: Rgba::new(0, 103, 192, 255),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_solid_when_transparency_disabled_or_unsupported() {
        let off = resolve_glass(GlassMaterial::Frosted, true, true, false);
        assert_eq!(off.effective, GlassMaterial::Solid);
        assert!(!off.use_host_backdrop);
        assert!(off.tint.a >= 240);

        let unsup = resolve_glass(GlassMaterial::Clear, false, false, true);
        assert_eq!(unsup.effective, GlassMaterial::Solid);
        assert!(!unsup.use_host_backdrop);
        assert!(unsup.tint.a >= 240);
    }

    #[test]
    fn uses_host_backdrop_for_frosted_and_clear_when_supported() {
        let frosted = resolve_glass(GlassMaterial::Frosted, true, true, true);
        let clear = resolve_glass(GlassMaterial::Clear, true, true, true);
        assert!(frosted.use_host_backdrop);
        assert!(clear.use_host_backdrop);
        assert!(clear.tint.a < frosted.tint.a);
    }

    #[test]
    fn parses_material_names_case_insensitively() {
        assert_eq!(
            GlassMaterial::parse("Frosted"),
            Some(GlassMaterial::Frosted)
        );
        assert_eq!(GlassMaterial::parse("CLEAR"), Some(GlassMaterial::Clear));
        assert_eq!(GlassMaterial::parse("solid"), Some(GlassMaterial::Solid));
        assert_eq!(GlassMaterial::parse("unknown"), None);
    }

    #[test]
    fn token_glass_uses_single_tint_respects_blur_strength_and_high_contrast() {
        use crate::theme::tokens::{ThemeMode, ThemePresetId, build_tokens};
        let tok = build_tokens(
            ThemePresetId::AuroraFrost,
            ThemeMode::Dark,
            None,
            true,
            false,
        );
        let bar_blur = resolve_glass_for_tokens(
            GlassMaterial::Frosted,
            &tok,
            0.5,
            80,
            GlassSurface::Bar,
            true,
            true,
        );
        assert!(bar_blur.use_host_backdrop);
        // Bar keeps tint alpha 0 while blurred so D2D draws the single per-island scrim.
        assert_eq!(bar_blur.tint.a, 0);
        assert_eq!(bar_blur.tint.r, tok.bar_bg_rgb.0);

        let no_blur = resolve_glass_for_tokens(
            GlassMaterial::Frosted,
            &tok,
            0.5,
            0,
            GlassSurface::Popup,
            true,
            true,
        );
        assert!(!no_blur.use_host_backdrop);
        assert_eq!(no_blur.effective, GlassMaterial::Solid);

        let hc_tok = build_tokens(
            ThemePresetId::AdaptiveGlass,
            ThemeMode::Dark,
            None,
            true,
            true,
        );
        let hc = resolve_glass_for_tokens(
            GlassMaterial::Frosted,
            &hc_tok,
            0.5,
            80,
            GlassSurface::Popup,
            true,
            true,
        );
        assert!(!hc.use_host_backdrop);
        assert_eq!(hc.tint, Rgba::new(0, 0, 0, 255));
        assert_eq!(hc.accent, hc_tok.accent);
    }

    #[test]
    fn v4_glass_palette_produces_gradient_tint_and_top_lit_rim() {
        let (t0, t1, r0, r1, solid) = v4_glass_palette(Rgba::new(10, 132, 255, 255), true, 55);
        assert!(t1.a > t0.a, "bottom tint deeper than top");
        assert!(r0.a > r1.a, "top rim brighter than bottom");
        assert_eq!(solid.a, 255);
        let (lt0, lt1, lr0, lr1, lsolid) = v4_glass_palette(Rgba::new(10, 132, 255, 255), false, 0);
        assert!(lt0.a >= 120, "light glass keeps body even at 0% tint");
        assert!(lt1.a > lt0.a);
        assert!(lr0.a > lr1.a);
        assert_eq!(lsolid.a, 255);
    }
}
