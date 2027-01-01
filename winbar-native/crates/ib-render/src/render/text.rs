//! DirectWrite text format cache, measurement, and crisp grayscale glass text rendering.

use std::collections::{HashMap, VecDeque};

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1Brush, ID2D1DeviceContext,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_WORD_WRAPPING_NO_WRAP,
    IDWriteFactory, IDWriteTextFormat,
};
use windows::core::HSTRING;

use crate::error::{Result, WinBarError};
use crate::theme::DEFAULT_FONT_FAMILY;

/// Semantic font weights mapped to DirectWrite `DWRITE_FONT_WEIGHT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontWeight {
    #[default]
    Regular,
    Medium,
    SemiBold,
    Bold,
}

impl FontWeight {
    pub fn to_dwrite(self) -> DWRITE_FONT_WEIGHT {
        match self {
            Self::Regular => DWRITE_FONT_WEIGHT_NORMAL,
            Self::Medium => DWRITE_FONT_WEIGHT_MEDIUM,
            Self::SemiBold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            Self::Bold => DWRITE_FONT_WEIGHT_BOLD,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct FormatKey {
    family: String,
    size_tenths: u32,
    weight: FontWeight,
    centered: bool,
}

type WidthStyle = (u32, FontWeight, bool);
type WidthsByStyle = HashMap<WidthStyle, HashMap<String, f32>>;

/// Bounded cache of DirectWrite text formats keyed by `(family, size, weight, align)`.
pub struct TextRenderer {
    factory: IDWriteFactory,
    formats: HashMap<FormatKey, IDWriteTextFormat>,
    widths: HashMap<String, WidthsByStyle>,
    width_count: usize,
    utf16_scratch: Vec<u16>,
    format_order: VecDeque<FormatKey>,
    font_family_override: Option<String>,
    font_scale: f32,
}

/// Compact font & alignment specification passed to `TextRenderer::draw_text`.
#[derive(Debug, Clone, Copy)]
pub struct TextStyle<'a> {
    pub family: &'a str,
    pub size_dip: f32,
    pub semibold: bool,
    pub centered: bool,
}

impl TextRenderer {
    pub fn new(factory: IDWriteFactory) -> Self {
        Self {
            factory,
            formats: HashMap::new(),
            widths: HashMap::new(),
            width_count: 0,
            utf16_scratch: Vec::new(),
            format_order: VecDeque::new(),
            font_family_override: None,
            font_scale: 1.0,
        }
    }

    /// Applies an optional global font family and base-size scale factor (e.g. from `WinBarConfig`).
    /// Clears cached formats only when the effective override changes.
    pub fn set_font_override(&mut self, family: Option<&str>, scale: f32) {
        let next_fam = family
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let next_scale = scale.clamp(0.8, 1.4);
        if self.font_family_override != next_fam || (self.font_scale - next_scale).abs() > 0.001 {
            self.font_family_override = next_fam;
            self.font_scale = next_scale;
            self.clear();
        }
    }

    /// Resolves the effective font family and scaled DIP size for `style`.
    fn resolve_family_and_size(&self, family: &str, size_dip: f32) -> (String, f32) {
        let resolved_family = if family == DEFAULT_FONT_FAMILY
            && let Some(ref ov) = self.font_family_override
        {
            ov.clone()
        } else {
            family.to_owned()
        };
        let resolved_size = (size_dip * self.font_scale).max(8.0);
        (resolved_family, resolved_size)
    }

    /// Returns or builds a cached `IDWriteTextFormat`.
    pub fn get_format(&mut self, style: TextStyle<'_>) -> Result<IDWriteTextFormat> {
        let weight = if style.semibold {
            FontWeight::SemiBold
        } else {
            FontWeight::Regular
        };
        self.get_format_weighted(style.family, style.size_dip, weight, style.centered)
    }

    /// Returns or builds a cached `IDWriteTextFormat` with an explicit `FontWeight`.
    pub fn get_format_weighted(
        &mut self,
        family: &str,
        size_dip: f32,
        weight: FontWeight,
        centered: bool,
    ) -> Result<IDWriteTextFormat> {
        let (resolved_family, resolved_size) = self.resolve_family_and_size(family, size_dip);
        let key = FormatKey {
            family: resolved_family.clone(),
            size_tenths: (resolved_size * 10.0).round() as u32,
            weight,
            centered,
        };
        if let Some(fmt) = self.formats.get(&key) {
            return Ok(fmt.clone());
        }
        if self.formats.len() >= 48
            && let Some(oldest) = self.format_order.pop_front()
        {
            self.formats.remove(&oldest);
        }
        let fam = HSTRING::from(resolved_family.as_str());
        let locale = HSTRING::from("en-us");
        let fmt = unsafe {
            self.factory.CreateTextFormat(
                &fam,
                None,
                weight.to_dwrite(),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                resolved_size,
                &locale,
            )
        }
        .map_err(|err| WinBarError::ComInit {
            hresult: err.code().0,
            context: "CreateTextFormat",
        })?;
        unsafe {
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let align: DWRITE_TEXT_ALIGNMENT = if centered {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            };
            let _ = fmt.SetTextAlignment(align);
        }
        self.formats.insert(key.clone(), fmt.clone());
        self.format_order.push_back(key);
        Ok(fmt)
    }

    /// Draws single-line text using grayscale AA (avoids ClearType color fringes on glass).
    pub fn draw_text(
        &mut self,
        dc: &ID2D1DeviceContext,
        text: &str,
        rect: D2D_RECT_F,
        brush: &ID2D1Brush,
        style: TextStyle<'_>,
    ) -> Result<()> {
        let weight = if style.semibold {
            FontWeight::SemiBold
        } else {
            FontWeight::Regular
        };
        self.draw_text_weighted(
            dc,
            text,
            rect,
            brush,
            style.family,
            style.size_dip,
            weight,
            style.centered,
        )
    }

    /// Draws single-line text with an explicit `FontWeight` using grayscale AA.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_weighted(
        &mut self,
        dc: &ID2D1DeviceContext,
        text: &str,
        rect: D2D_RECT_F,
        brush: &ID2D1Brush,
        family: &str,
        size_dip: f32,
        weight: FontWeight,
        centered: bool,
    ) -> Result<()> {
        let fmt = self.get_format_weighted(family, size_dip, weight, centered)?;
        self.utf16_scratch.clear();
        self.utf16_scratch.extend(text.encode_utf16());
        unsafe {
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.DrawText(
                &self.utf16_scratch,
                &fmt,
                &rect,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                Default::default(),
            );
        }
        Ok(())
    }

    /// Measures the rendered advance width (in DIPs) of single-line `text` using DirectWrite.
    pub fn measure_width(&mut self, text: &str, style: TextStyle<'_>) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let family = if style.family == DEFAULT_FONT_FAMILY {
            self.font_family_override.as_deref().unwrap_or(style.family)
        } else {
            style.family
        };
        let width_style = (
            ((style.size_dip * self.font_scale).max(8.0) * 10.0).round() as u32,
            if style.semibold {
                FontWeight::SemiBold
            } else {
                FontWeight::Regular
            },
            style.centered,
        );
        if let Some(width) = self
            .widths
            .get(family)
            .and_then(|styles| styles.get(&width_style))
            .and_then(|titles| titles.get(text))
        {
            return *width;
        }
        let family = family.to_owned();
        let Ok(fmt) = self.get_format(style) else {
            return text.chars().count() as f32 * style.size_dip * 0.56;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let Ok(layout) = (unsafe { self.factory.CreateTextLayout(&wide, &fmt, 4096.0, 128.0) })
        else {
            return text.chars().count() as f32 * style.size_dip * 0.56;
        };
        let mut metrics = windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
        if unsafe { layout.GetMetrics(&mut metrics) }.is_ok() {
            let width = metrics.widthIncludingTrailingWhitespace.max(0.0);
            if self.width_count >= 512 {
                self.widths.clear();
                self.width_count = 0;
            }
            self.widths
                .entry(family)
                .or_default()
                .entry(width_style)
                .or_default()
                .insert(text.to_owned(), width);
            self.width_count += 1;
            width
        } else {
            text.chars().count() as f32 * style.size_dip * 0.56
        }
    }

    /// Clears cached DirectWrite formats (e.g. on device reset).
    pub fn clear(&mut self) {
        self.widths.clear();
        self.width_count = 0;
        self.formats.clear();
        self.format_order.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_weight_maps_distinct_dwrite_values() {
        assert_eq!(FontWeight::Regular.to_dwrite().0, 400);
        assert_eq!(FontWeight::Medium.to_dwrite().0, 500);
        assert_eq!(FontWeight::SemiBold.to_dwrite().0, 600);
        assert_eq!(FontWeight::Bold.to_dwrite().0, 700);
    }
}
