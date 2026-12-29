//! Semantic theme tokens, 7 WinBar presets, system accent, and high-contrast detection.

use windows::UI::ViewManagement::{AccessibilitySettings, UIColorType, UISettings};

use crate::render::glass::Rgba;

/// All 7 WinBar theme presets preserved with exact v2 identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePresetId {
    #[default]
    AdaptiveGlass,
    LiquidObsidian,
    AuroraFrost,
    MidnightIndigo,
    WarmGraphite,
    DaylightPearl,
    SakuraGlass,
}

/// Settings/panel surface RGB triples matching `winbar/theme.py`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowSurfaces {
    pub window_bg: (u8, u8, u8),
    pub sidebar_bg: (u8, u8, u8),
    pub card_bg: (u8, u8, u8),
}

impl ThemePresetId {
    pub const ALL: [Self; 7] = [
        Self::AdaptiveGlass,
        Self::LiquidObsidian,
        Self::AuroraFrost,
        Self::MidnightIndigo,
        Self::WarmGraphite,
        Self::DaylightPearl,
        Self::SakuraGlass,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::AdaptiveGlass => "adaptive_glass",
            Self::LiquidObsidian => "liquid_obsidian",
            Self::AuroraFrost => "aurora_frost",
            Self::MidnightIndigo => "midnight_indigo",
            Self::WarmGraphite => "warm_graphite",
            Self::DaylightPearl => "daylight_pearl",
            Self::SakuraGlass => "sakura_glass",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AdaptiveGlass => "Adaptive Glass",
            Self::LiquidObsidian => "Liquid Obsidian",
            Self::AuroraFrost => "Aurora Frost",
            Self::MidnightIndigo => "Midnight Indigo",
            Self::WarmGraphite => "Warm Graphite",
            Self::DaylightPearl => "Daylight Pearl",
            Self::SakuraGlass => "Sakura Glass",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "adaptive_glass" => Some(Self::AdaptiveGlass),
            "liquid_obsidian" => Some(Self::LiquidObsidian),
            "aurora_frost" => Some(Self::AuroraFrost),
            "midnight_indigo" => Some(Self::MidnightIndigo),
            "warm_graphite" => Some(Self::WarmGraphite),
            "daylight_pearl" => Some(Self::DaylightPearl),
            "sakura_glass" => Some(Self::SakuraGlass),
            _ => None,
        }
    }

    /// Fixed dark/light preference if the preset mandates one; `None` follows system/mode.
    pub fn forced_dark(self) -> Option<bool> {
        match self {
            Self::AdaptiveGlass => None,
            Self::DaylightPearl => Some(false),
            _ => Some(true),
        }
    }

    pub fn bar_bg_rgb(self, is_dark: bool) -> (u8, u8, u8) {
        match self {
            // Exact V2 values from winbar/theme.py (DARK_TOKENS / LIGHT_TOKENS / THEME_PRESETS).
            Self::AdaptiveGlass => {
                if is_dark {
                    (10, 12, 20)
                } else {
                    (243, 243, 243)
                }
            }
            Self::LiquidObsidian => (14, 16, 22),
            Self::AuroraFrost => (18, 24, 38),
            Self::MidnightIndigo => (20, 18, 42),
            Self::WarmGraphite => (28, 24, 22),
            Self::DaylightPearl => (246, 247, 252),
            Self::SakuraGlass => (36, 22, 32),
        }
    }

    pub fn popup_bg_rgb(self, is_dark: bool) -> (u8, u8, u8) {
        match self {
            Self::AdaptiveGlass => {
                if is_dark {
                    (10, 12, 20)
                } else {
                    (243, 243, 243)
                }
            }
            Self::LiquidObsidian => (16, 18, 25),
            Self::AuroraFrost => (20, 26, 42),
            Self::MidnightIndigo => (24, 21, 48),
            Self::WarmGraphite => (32, 27, 24),
            Self::DaylightPearl => (248, 249, 254),
            Self::SakuraGlass => (40, 24, 36),
        }
    }

    pub fn default_accent(self, is_dark: bool) -> Rgba {
        match self {
            Self::AdaptiveGlass => {
                if is_dark {
                    Rgba::new(0x0A, 0x84, 0xFF, 255)
                } else {
                    Rgba::new(0x00, 0x67, 0xC0, 255)
                }
            }
            Self::LiquidObsidian => Rgba::new(0x64, 0xD2, 0xFF, 255),
            Self::AuroraFrost => Rgba::new(0x22, 0xD3, 0xEE, 255),
            Self::MidnightIndigo => Rgba::new(0x63, 0x66, 0xF1, 255),
            Self::WarmGraphite => Rgba::new(0xFF, 0x9F, 0x0A, 255),
            Self::DaylightPearl => Rgba::new(0x00, 0x7A, 0xFF, 255),
            Self::SakuraGlass => Rgba::new(0xFF, 0x5C, 0x8D, 255),
        }
    }

    pub fn window_surfaces_rgb(self, is_dark: bool) -> WindowSurfaces {
        // Returns (window_bg, sidebar_bg, card_bg_hex) matching winbar/theme.py verbatim.
        let (window_bg, sidebar_bg, card_bg) = match self {
            Self::AdaptiveGlass => {
                if is_dark {
                    ((0x0D, 0x0F, 0x17), (0x11, 0x13, 0x1D), (0x18, 0x1B, 0x26))
                } else {
                    ((0xF3, 0xF3, 0xF3), (0xED, 0xED, 0xED), (0xFF, 0xFF, 0xFF))
                }
            }
            Self::LiquidObsidian => ((0x0C, 0x0E, 0x13), (0x11, 0x14, 0x1B), (0x18, 0x1C, 0x26)),
            Self::AuroraFrost => ((0x0F, 0x15, 0x23), (0x14, 0x1B, 0x2D), (0x1C, 0x25, 0x3B)),
            Self::MidnightIndigo => ((0x10, 0x0E, 0x21), (0x16, 0x13, 0x2C), (0x1E, 0x1A, 0x3B)),
            Self::WarmGraphite => ((0x15, 0x12, 0x11), (0x1C, 0x18, 0x16), (0x26, 0x20, 0x1D)),
            Self::DaylightPearl => ((0xEE, 0xF1, 0xF7), (0xE4, 0xE8, 0xF2), (0xFF, 0xFF, 0xFF)),
            Self::SakuraGlass => ((0x1A, 0x10, 0x17), (0x23, 0x15, 0x1F), (0x2E, 0x1C, 0x29)),
        };
        WindowSurfaces {
            window_bg,
            sidebar_bg,
            card_bg,
        }
    }

    pub fn popup_alpha(self, is_dark: bool) -> f32 {
        match self {
            Self::AdaptiveGlass => {
                if is_dark {
                    0.92
                } else {
                    0.95
                }
            }
            Self::LiquidObsidian | Self::DaylightPearl => 0.90,
            Self::AuroraFrost => 0.86,
            Self::MidnightIndigo | Self::WarmGraphite => 0.88,
            Self::SakuraGlass => 0.87,
        }
    }
}

/// User color mode selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    Auto,
    Dark,
    Light,
}

/// Complete resolved semantic palette consumed by all reusable UI controls.
///
/// Text and icons stay independent from backdrop material tint to preserve readability.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SemanticTokens {
    pub preset: ThemePresetId,
    pub is_dark: bool,
    pub high_contrast: bool,
    pub bar_bg_rgb: (u8, u8, u8),
    pub popup_bg_rgb: (u8, u8, u8),
    pub window_bg_rgb: (u8, u8, u8),
    pub sidebar_bg_rgb: (u8, u8, u8),
    pub card_bg_rgb: (u8, u8, u8),
    pub popup_alpha: f32,
    pub popup_blur_alpha: f32,
    pub popup_surface_alpha_blur: f32,
    pub shadow_alpha: u8,
    pub bar_border: Rgba,
    pub fg: Rgba,
    pub fg_muted: Rgba,
    pub fg_disabled: Rgba,
    pub surface_card: Rgba,
    pub surface_card_elevated: Rgba,
    pub control_bg: Rgba,
    pub control_hover: Rgba,
    pub control_pressed: Rgba,
    pub border_subtle: Rgba,
    pub border_strong: Rgba,
    pub divider: Rgba,
    pub accent: Rgba,
    pub accent_fg: Rgba,
    pub focus_ring: Rgba,
    pub status_ok: Rgba,
    pub status_warn: Rgba,
    pub status_err: Rgba,
    pub specular_top: Rgba,
}

/// Parses a `#RRGGBB` hex string into an opaque `Rgba`.
pub fn parse_hex_rgb(raw: &str) -> Option<Rgba> {
    let s = raw.trim().strip_prefix('#')?;
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some(Rgba::new(r, g, b, 255))
}

/// Reads the Windows system accent color, falling back cleanly if unavailable.
pub fn read_system_accent(is_dark: bool) -> Rgba {
    if let Ok(settings) = UISettings::new()
        && let Ok(c) = settings.GetColorValue(UIColorType::Accent)
    {
        return Rgba::new(c.R, c.G, c.B, 255);
    }
    if is_dark {
        Rgba::new(10, 132, 255, 255)
    } else {
        Rgba::new(0, 103, 192, 255)
    }
}

/// Reads whether Windows High Contrast mode is currently enabled.
pub fn system_high_contrast() -> bool {
    AccessibilitySettings::new()
        .and_then(|s| s.HighContrast())
        .unwrap_or(false)
}

/// Resolves semantic tokens for any preset, mode, accent override (`"system"` or `#RRGGBB`).
pub fn build_tokens(
    preset: ThemePresetId,
    mode: ThemeMode,
    accent_override: Option<Rgba>,
    system_is_dark: bool,
    high_contrast: bool,
) -> SemanticTokens {
    let is_dark = match preset.forced_dark() {
        Some(forced) => forced,
        None => match mode {
            ThemeMode::Auto => system_is_dark,
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
        },
    };
    let bar_bg_rgb = preset.bar_bg_rgb(is_dark);
    let popup_bg_rgb = preset.popup_bg_rgb(is_dark);
    let surfaces = preset.window_surfaces_rgb(is_dark);
    let (window_bg_rgb, sidebar_bg_rgb, card_bg_rgb) =
        (surfaces.window_bg, surfaces.sidebar_bg, surfaces.card_bg);
    let accent = accent_override.unwrap_or_else(|| preset.default_accent(is_dark));

    if high_contrast {
        return SemanticTokens {
            preset,
            is_dark: true,
            high_contrast: true,
            bar_bg_rgb: (0, 0, 0),
            popup_bg_rgb: (0, 0, 0),
            window_bg_rgb: (0, 0, 0),
            sidebar_bg_rgb: (0, 0, 0),
            card_bg_rgb: (0, 0, 0),
            popup_alpha: 1.0,
            popup_blur_alpha: 1.0,
            popup_surface_alpha_blur: 1.0,
            shadow_alpha: 0,
            bar_border: Rgba::new(255, 255, 255, 255),
            fg: Rgba::new(255, 255, 255, 255),
            fg_muted: Rgba::new(255, 255, 255, 230),
            fg_disabled: Rgba::new(160, 160, 160, 255),
            surface_card: Rgba::new(0, 0, 0, 255),
            surface_card_elevated: Rgba::new(18, 18, 18, 255),
            control_bg: Rgba::new(0, 0, 0, 255),
            control_hover: Rgba::new(50, 50, 0, 255),
            control_pressed: Rgba::new(80, 80, 0, 255),
            border_subtle: Rgba::new(255, 255, 255, 255),
            border_strong: Rgba::new(255, 255, 0, 255),
            divider: Rgba::new(255, 255, 255, 255),
            accent: Rgba::new(255, 255, 0, 255),
            accent_fg: Rgba::new(0, 0, 0, 255),
            focus_ring: Rgba::new(0, 255, 255, 255),
            status_ok: Rgba::new(0, 255, 0, 255),
            status_warn: Rgba::new(255, 255, 0, 255),
            status_err: Rgba::new(255, 80, 80, 255),
            specular_top: Rgba::new(255, 255, 255, 255),
        };
    }

    if is_dark {
        SemanticTokens {
            preset,
            is_dark: true,
            high_contrast: false,
            bar_bg_rgb,
            popup_bg_rgb,
            window_bg_rgb,
            sidebar_bg_rgb,
            card_bg_rgb,
            popup_alpha: preset.popup_alpha(true),
            popup_blur_alpha: 0.38,
            popup_surface_alpha_blur: 0.10,
            shadow_alpha: 24,
            bar_border: Rgba::new(255, 255, 255, 15), // 0.06
            fg: Rgba::new(255, 255, 255, 255),        // #FFFFFF
            fg_muted: Rgba::new(255, 255, 255, 158),  // 0.62
            fg_disabled: Rgba::new(255, 255, 255, 92), // 0.36
            surface_card: Rgba::new(255, 255, 255, 14), // 0.055
            surface_card_elevated: Rgba::new(255, 255, 255, 22), // 0.085
            control_bg: Rgba::new(255, 255, 255, 17), // 0.065
            control_hover: Rgba::new(255, 255, 255, 29), // 0.115
            control_pressed: Rgba::new(255, 255, 255, 38), // 0.15
            border_subtle: Rgba::new(255, 255, 255, 10), // 0.04
            border_strong: Rgba::new(255, 255, 255, 20), // 0.08
            divider: Rgba::new(255, 255, 255, 18),    // 0.07
            accent,
            accent_fg: Rgba::new(255, 255, 255, 255),
            focus_ring: accent,
            status_ok: Rgba::new(48, 209, 88, 255), // #30D158
            status_warn: Rgba::new(255, 159, 10, 255), // #FF9F0A (Night Light amber)
            status_err: Rgba::new(255, 69, 58, 255), // #FF453A
            specular_top: Rgba::new(255, 255, 255, 18), // 0.07
        }
    } else {
        SemanticTokens {
            preset,
            is_dark: false,
            high_contrast: false,
            bar_bg_rgb,
            popup_bg_rgb,
            window_bg_rgb,
            sidebar_bg_rgb,
            card_bg_rgb,
            popup_alpha: preset.popup_alpha(false),
            popup_blur_alpha: 0.60,
            popup_surface_alpha_blur: 0.72,
            shadow_alpha: 14,
            bar_border: Rgba::new(0, 0, 0, 20),          // 0.08
            fg: Rgba::new(27, 27, 27, 255),              // #1B1B1B
            fg_muted: Rgba::new(27, 27, 27, 158),        // 0.62
            fg_disabled: Rgba::new(27, 27, 27, 92),      // 0.36
            surface_card: Rgba::new(255, 255, 255, 179), // 0.70
            surface_card_elevated: Rgba::new(255, 255, 255, 219), // 0.86
            control_bg: Rgba::new(0, 0, 0, 10),          // 0.04
            control_hover: Rgba::new(0, 0, 0, 19),       // 0.075
            control_pressed: Rgba::new(0, 0, 0, 23),     // 0.09
            border_subtle: Rgba::new(0, 0, 0, 18),       // 0.07
            border_strong: Rgba::new(0, 0, 0, 31),       // 0.12
            divider: Rgba::new(0, 0, 0, 20),             // 0.08
            accent,
            accent_fg: Rgba::new(255, 255, 255, 255),
            focus_ring: accent,
            status_ok: Rgba::new(16, 124, 16, 255), // #107C10
            status_warn: Rgba::new(255, 159, 10, 255), // #FF9F0A
            status_err: Rgba::new(196, 43, 28, 255), // #C42B1C
            specular_top: Rgba::new(255, 255, 255, 217), // 0.85
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_seven_presets_round_trip_and_sync_focus_ring() {
        let custom = parse_hex_rgb("#FF55AA").expect("valid hex");
        for preset in ThemePresetId::ALL {
            assert_eq!(ThemePresetId::parse(preset.id()), Some(preset));
            let tok = build_tokens(preset, ThemeMode::Auto, Some(custom), true, false);
            assert_eq!(tok.accent, custom);
            assert_eq!(tok.focus_ring, custom);
        }
        assert_eq!(parse_hex_rgb("invalid"), None);
    }

    #[test]
    fn daylight_pearl_forces_light_and_high_contrast_overrides() {
        let dp = build_tokens(
            ThemePresetId::DaylightPearl,
            ThemeMode::Dark,
            None,
            true,
            false,
        );
        assert!(!dp.is_dark);

        let hc = build_tokens(
            ThemePresetId::AdaptiveGlass,
            ThemeMode::Light,
            None,
            false,
            true,
        );
        assert!(hc.high_contrast);
        assert_eq!(hc.bar_bg_rgb, (0, 0, 0));
        assert_eq!(hc.fg, Rgba::new(255, 255, 255, 255));
    }

    #[test]
    fn dark_and_light_tokens_match_v2_theme_py_verbatim() {
        let dk = build_tokens(
            ThemePresetId::AdaptiveGlass,
            ThemeMode::Dark,
            None,
            true,
            false,
        );
        assert_eq!(dk.bar_bg_rgb, (10, 12, 20));
        assert_eq!(dk.popup_bg_rgb, (10, 12, 20));
        assert_eq!(dk.window_bg_rgb, (0x0D, 0x0F, 0x17));
        assert_eq!(dk.sidebar_bg_rgb, (0x11, 0x13, 0x1D));
        assert_eq!(dk.card_bg_rgb, (0x18, 0x1B, 0x26));
        assert_eq!(dk.accent, Rgba::new(0x0A, 0x84, 0xFF, 255));
        assert_eq!(dk.fg, Rgba::new(255, 255, 255, 255));
        assert_eq!(dk.popup_alpha, 0.92);
        assert_eq!(dk.popup_blur_alpha, 0.38);
        assert_eq!(dk.popup_surface_alpha_blur, 0.10);
        assert_eq!(dk.shadow_alpha, 24);

        let lt = build_tokens(
            ThemePresetId::AdaptiveGlass,
            ThemeMode::Light,
            None,
            false,
            false,
        );
        assert_eq!(lt.bar_bg_rgb, (243, 243, 243));
        assert_eq!(lt.window_bg_rgb, (0xF3, 0xF3, 0xF3));
        assert_eq!(lt.accent, Rgba::new(0x00, 0x67, 0xC0, 255));
        assert_eq!(lt.popup_blur_alpha, 0.60);
        assert_eq!(lt.popup_surface_alpha_blur, 0.72);
    }
}
