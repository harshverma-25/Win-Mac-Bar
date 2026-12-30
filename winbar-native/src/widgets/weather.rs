//! `weather` widget: rich backward-compatible forecast model, atomic cache I/O, and WMO helpers.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::widgets::render::WidgetAction;
use crate::widgets::weather_anim::WeatherAnimState;

pub const WEATHER_TTL_SEC: f64 = 20.0 * 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WeatherUnit {
    #[default]
    Celsius,
    Fahrenheit,
}

impl WeatherUnit {
    pub fn parse(raw: &str) -> Self {
        if raw.eq_ignore_ascii_case("F") {
            Self::Fahrenheit
        } else {
            Self::Celsius
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Celsius => "°C",
            Self::Fahrenheit => "°F",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WmoKind {
    #[default]
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Thunderstorm,
}

impl WmoKind {
    pub fn from_wmo(code: u16) -> Self {
        match code {
            0 | 1 => Self::Clear,
            2 => Self::PartlyCloudy,
            3 => Self::Cloudy,
            45 | 48 => Self::Fog,
            51..=57 => Self::Drizzle,
            61..=67 | 80..=82 => Self::Rain,
            71..=77 | 85 | 86 => Self::Snow,
            95..=99 => Self::Thunderstorm,
            _ => Self::Cloudy,
        }
    }

    pub fn from_condition_text(s: &str) -> Self {
        let low = s.to_ascii_lowercase();
        if low.contains("thunder") || low.contains("storm") {
            Self::Thunderstorm
        } else if low.contains("snow") || low.contains("sleet") || low.contains("blizzard") {
            Self::Snow
        } else if low.contains("drizzle") {
            Self::Drizzle
        } else if low.contains("rain") || low.contains("shower") {
            Self::Rain
        } else if low.contains("fog") || low.contains("mist") || low.contains("haze") {
            Self::Fog
        } else if low.contains("partly") {
            Self::PartlyCloudy
        } else if low.contains("cloud") || low.contains("overcast") {
            Self::Cloudy
        } else {
            Self::Clear
        }
    }

    pub fn label(self, is_day: bool) -> &'static str {
        match (self, is_day) {
            (Self::Clear, true) => "Clear Sky",
            (Self::Clear, false) => "Clear Night",
            (Self::PartlyCloudy, _) => "Partly Cloudy",
            (Self::Cloudy, _) => "Cloudy",
            (Self::Fog, _) => "Foggy",
            (Self::Drizzle, _) => "Drizzle",
            (Self::Rain, _) => "Rain Showers",
            (Self::Snow, _) => "Snowfall",
            (Self::Thunderstorm, _) => "Thunderstorm",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HourlyPoint {
    pub label: String,
    pub temp_c: f64,
    #[serde(default)]
    pub weather_code: u16,
    #[serde(default = "default_true")]
    pub is_day: bool,
    #[serde(default)]
    pub precip_prob: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DailyPoint {
    pub day_label: String,
    #[serde(default)]
    pub weather_code: u16,
    pub min_c: f64,
    pub max_c: f64,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherCache {
    pub ts: f64,
    pub temp_c: f64,
    pub condition: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub lat: Option<f64>,
    #[serde(default)]
    pub lon: Option<f64>,
    #[serde(default)]
    pub weather_code: Option<u16>,
    #[serde(default = "default_true")]
    pub is_day: bool,
    #[serde(default)]
    pub feels_like_c: Option<f64>,
    #[serde(default)]
    pub humidity_pct: Option<u8>,
    #[serde(default)]
    pub wind_kph: Option<f64>,
    #[serde(default)]
    pub pressure_hpa: Option<f64>,
    #[serde(default)]
    pub uv_index: Option<f64>,
    #[serde(default)]
    pub hourly: Vec<HourlyPoint>,
    #[serde(default)]
    pub daily: Vec<DailyPoint>,
}

impl WeatherCache {
    pub fn kind(&self) -> WmoKind {
        match self.weather_code {
            Some(code) => WmoKind::from_wmo(code),
            None => WmoKind::from_condition_text(&self.condition),
        }
    }

    pub fn display_city(&self) -> &str {
        let trimmed = self.location.trim();
        if trimmed.is_empty() {
            "Local Weather"
        } else {
            trimmed
        }
    }

    pub fn today_hi_lo(&self) -> Option<(f64, f64)> {
        self.daily.first().map(|d| (d.max_c, d.min_c))
    }

    pub fn week_temp_bounds(&self) -> (f64, f64) {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for d in &self.daily {
            if d.min_c.is_finite() {
                lo = lo.min(d.min_c);
            }
            if d.max_c.is_finite() {
                hi = hi.max(d.max_c);
            }
        }
        if !lo.is_finite() || !hi.is_finite() || (hi - lo) < 0.5 {
            (self.temp_c - 4.0, self.temp_c + 4.0)
        } else {
            (lo, hi)
        }
    }
}

#[derive(Debug, Clone)]
pub struct CitySuggestion {
    pub name: String,
    pub region: String,
    pub country: String,
    pub lat: f64,
    pub lon: f64,
}

impl CitySuggestion {
    pub fn display_label(&self) -> String {
        let mut parts = vec![self.name.as_str()];
        if !self.region.is_empty() && !self.region.eq_ignore_ascii_case(&self.name) {
            parts.push(self.region.as_str());
        }
        if !self.country.is_empty() {
            parts.push(self.country.as_str());
        }
        parts.join(", ")
    }
}

/// Transient UI & animation state for the Weather popup and top-bar pill.
#[derive(Debug, Clone, Default)]
pub struct WeatherUiState {
    pub hovered_action: Option<WidgetAction>,
    pub search_open: bool,
    pub search_query: String,
    pub search_results: Vec<CitySuggestion>,
    pub search_loading: bool,
    pub is_refreshing: bool,
    pub offline_note: Option<String>,
    pub anim: WeatherAnimState,
}

pub fn now_unix_sec() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Loads cached weather data read-only, falling back to `.json.bak` if primary JSON is corrupt.
pub fn load_weather_cache(path: &Path) -> Option<WeatherCache> {
    let try_load = |p: &Path| -> Option<WeatherCache> {
        let raw = fs::read_to_string(p).ok()?;
        let cache: WeatherCache = serde_json::from_str(&raw).ok()?;
        cache.temp_c.is_finite().then_some(cache)
    };
    try_load(path).or_else(|| try_load(&path.with_extension("json.bak")))
}

/// Writes `weather_cache.json` atomically via `.tmp` + `.bak` + rename (never deletes target first).
pub fn save_weather_cache(path: &Path, cache: &WeatherCache) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let bak = path.with_extension("json.bak");
    let json = serde_json::to_string_pretty(cache)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    fs::write(&tmp, json)?;
    if path.exists() {
        let _ = fs::copy(path, &bak);
    }
    fs::rename(&tmp, path)
}

pub fn convert_temp(temp_c: f64, unit: WeatherUnit) -> f64 {
    match unit {
        WeatherUnit::Celsius => temp_c,
        WeatherUnit::Fahrenheit => temp_c * 9.0 / 5.0 + 32.0,
    }
}

pub fn format_temp(temp_c: f64, unit: WeatherUnit) -> String {
    format!("{:.0}{}", convert_temp(temp_c, unit).round(), unit.symbol())
}

pub fn format_temp_short(temp_c: f64, unit: WeatherUnit) -> String {
    format!("{:.0}°", convert_temp(temp_c, unit).round())
}

pub fn format_age_label(ts_sec: f64) -> String {
    let age = (now_unix_sec() - ts_sec).max(0.0);
    if age < 60.0 {
        "Updated just now".to_owned()
    } else if age < 3600.0 {
        format!("Updated {}m ago", (age / 60.0).floor() as u32)
    } else if age < 86_400.0 {
        format!("Updated {}h ago", (age / 3600.0).floor() as u32)
    } else {
        "Cached forecast".to_owned()
    }
}

pub fn is_weather_stale(cache: &WeatherCache) -> bool {
    let now = now_unix_sec();
    if now <= 0.0 {
        return true;
    }
    (now - cache.ts).max(0.0) > WEATHER_TTL_SEC
}

/// Computes normalized `(start, width)` in `[0.0, 1.0]` for a daily range bar relative to week bounds.
pub fn range_bar_span(day_min: f64, day_max: f64, week_min: f64, week_max: f64) -> (f32, f32) {
    let span = (week_max - week_min).max(0.5);
    let s = ((day_min - week_min) / span).clamp(0.0, 1.0) as f32;
    let e = ((day_max - week_min) / span).clamp(s as f64, 1.0) as f32;
    (s, (e - s).max(0.08).min(1.0 - s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_celsius_and_fahrenheit_and_detects_stale_cache() {
        assert_eq!(format_temp(25.0, WeatherUnit::Celsius), "25°C");
        assert_eq!(format_temp(0.0, WeatherUnit::Fahrenheit), "32°F");
        assert_eq!(format_temp_short(25.4, WeatherUnit::Celsius), "25°");
        let stale: WeatherCache = serde_json::from_str(
            r#"{"ts":1.0,"temp_c":22.0,"condition":"Clear","location":"Home"}"#,
        )
        .expect("legacy minimal weather_cache.json must parse");
        assert!(is_weather_stale(&stale));
        assert_eq!(stale.kind(), WmoKind::Clear);
        assert!(stale.is_day);
        assert!(stale.hourly.is_empty());
    }

    #[test]
    fn maps_wmo_codes_and_range_bars() {
        assert_eq!(WmoKind::from_wmo(0), WmoKind::Clear);
        assert_eq!(WmoKind::from_wmo(2), WmoKind::PartlyCloudy);
        assert_eq!(WmoKind::from_wmo(45), WmoKind::Fog);
        assert_eq!(WmoKind::from_wmo(61), WmoKind::Rain);
        assert_eq!(WmoKind::from_wmo(73), WmoKind::Snow);
        assert_eq!(WmoKind::from_wmo(95), WmoKind::Thunderstorm);
        let (s, w) = range_bar_span(20.0, 30.0, 15.0, 35.0);
        assert!((s - 0.25).abs() < 0.01);
        assert!((w - 0.50).abs() < 0.01);
    }
}
