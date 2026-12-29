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
    /// True translucent host backdrop with balanced neutral tint for legibility.
    #[default]
    Frosted,
    /// Lighter host backdrop letting more desktop color through.
    Clear,
    /// High-legibility opaque/dense fallback when transparency is off or unsupported.
    Solid,
}

impl GlassMaterial {
    pub fn label(self) -> &'static str {
        match self {
            Self::Frosted => "Frosted",
            Self::Clear => "Clear",
            Self::Solid => "Solid",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "frosted" => Some(Self::Frosted),
            "clear" => Some(Self::Clear),
            "solid" => Some(Self::Solid),
            _ => None,
        }
    }

    pub fn all() -> [Self; 3] {
        [Self::Frosted, Self::Clear, Self::Solid]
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

/// Resolved layer colors and backdrop decision for a glass shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedGlass {
    pub requested: GlassMaterial,
    pub effective: GlassMaterial,
    pub use_host_backdrop: bool,
    pub tint: Rgba,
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

/// Minimal D2D/Composition overlay scrim alpha so underlying Acrylic blur stays crisp and clear.
pub fn glass_scrim_alpha(opacity: f32, blur_strength: i32, is_dark: bool) -> f32 {
    let op = opacity.clamp(0.0, 1.0);
    if blur_strength <= 0 {
        return (op + 0.28).clamp(0.84, 0.96);
    }
    if is_dark {
        (0.02 + op * 0.08).clamp(0.02, 0.14)
    } else {
        (0.06 + op * 0.14).clamp(0.06, 0.24)
    }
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
                // Single tint source matching the top bar: when blurred, WCA Acrylic owns blur+tint
                // so Composition adds zero duplicate fog layer behind popup Bento cards.
                let rgb = acrylic_tint_rgb(tok.popup_bg_rgb, tok.is_dark);
                let a = if use_host_backdrop {
                    0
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
        tint,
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
        GlassMaterial::Frosted | GlassMaterial::Clear if !can_blur => GlassMaterial::Solid,
        other => other,
    };
    let use_host_backdrop = matches!(effective, GlassMaterial::Frosted | GlassMaterial::Clear);

    let tint = if is_dark {
        match effective {
            GlassMaterial::Frosted => Rgba::new(28, 30, 38, 152),
            GlassMaterial::Clear => Rgba::new(28, 30, 38, 92),
            GlassMaterial::Solid => Rgba::new(24, 26, 34, 245),
        }
    } else {
        match effective {
            GlassMaterial::Frosted => Rgba::new(243, 244, 248, 180),
            GlassMaterial::Clear => Rgba::new(243, 244, 248, 118),
            GlassMaterial::Solid => Rgba::new(243, 243, 246, 248),
        }
    };

    if is_dark {
        ResolvedGlass {
            requested,
            effective,
            use_host_backdrop,
            tint,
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
            tint,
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
}
