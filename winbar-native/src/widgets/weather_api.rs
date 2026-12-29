//! Free zero-API-key native WinHTTP weather client:
//! - Forecast: `https://api.open-meteo.com/v1/forecast` (current + 6h hourly + 5d daily)
//! - City search: `https://geocoding-api.open-meteo.com/v1/search`
//! - One-time auto-location: `https://ipwho.is/`

use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::{HSTRING, PCWSTR};

use crate::widgets::weather::{
    CitySuggestion, DailyPoint, HourlyPoint, WeatherCache, WmoKind, now_unix_sec,
};

const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const MAX_BODY_BYTES: usize = 128 * 1024;

struct WinHttpHandle(*mut core::ffi::c_void);
unsafe impl Send for WinHttpHandle {}

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
            self.0 = std::ptr::null_mut();
        }
    }
}

fn http_get_https(host: &str, path: &str, timeout_ms: i32) -> Option<String> {
    let session = WinHttpHandle(unsafe {
        WinHttpOpen(
            PCWSTR(HSTRING::from("WinBar/3.0").as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    });
    if session.0.is_null() {
        return None;
    }
    unsafe {
        let _ = WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
    }
    let connect = WinHttpHandle(unsafe {
        WinHttpConnect(session.0, PCWSTR(HSTRING::from(host).as_ptr()), 443, 0)
    });
    if connect.0.is_null() {
        return None;
    }
    let req = WinHttpHandle(unsafe {
        WinHttpOpenRequest(
            connect.0,
            PCWSTR(HSTRING::from("GET").as_ptr()),
            PCWSTR(HSTRING::from(path).as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_OPEN_REQUEST_FLAGS(WINHTTP_FLAG_SECURE),
        )
    });
    if req.0.is_null() {
        return None;
    }
    if unsafe { WinHttpSendRequest(req.0, None, None, 0, 0, 0) }.is_err() {
        return None;
    }
    if unsafe { WinHttpReceiveResponse(req.0, std::ptr::null_mut()) }.is_err() {
        return None;
    }
    let mut status: u32 = 0;
    let mut status_len = std::mem::size_of::<u32>() as u32;
    let _ = unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut status_len,
            std::ptr::null_mut(),
        )
    };
    if !(200..300).contains(&status) {
        return None;
    }

    let mut out = Vec::with_capacity(4096);
    loop {
        let mut avail: u32 = 0;
        if unsafe { WinHttpQueryDataAvailable(req.0, &mut avail) }.is_err() || avail == 0 {
            break;
        }
        let room = MAX_BODY_BYTES.saturating_sub(out.len());
        if room == 0 {
            break;
        }
        let take = (avail as usize).min(room).min(8192);
        let mut buf = vec![0u8; take];
        let mut read: u32 = 0;
        if unsafe { WinHttpReadData(req.0, buf.as_mut_ptr().cast(), take as u32, &mut read) }
            .is_err()
            || read == 0
        {
            break;
        }
        out.extend_from_slice(&buf[..read as usize]);
    }
    String::from_utf8(out).ok()
}

/// Auto-detects approximate city & coordinates once via free `ipwho.is` (no API key).
pub fn fetch_auto_location() -> Option<(f64, f64, String)> {
    let raw = http_get_https("ipwho.is", "/", 3200)?;
    parse_ipwho_json(&raw)
}

pub fn parse_ipwho_json(raw: &str) -> Option<(f64, f64, String)> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    if v.get("success").and_then(|s| s.as_bool()) == Some(false) {
        return None;
    }
    let lat = v.get("latitude").and_then(|x| x.as_f64())?;
    let lon = v.get("longitude").and_then(|x| x.as_f64())?;
    let city = v
        .get("city")
        .and_then(|x| x.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| v.get("region").and_then(|x| x.as_str()))
        .unwrap_or("Local Weather")
        .trim()
        .to_owned();
    if lat.is_finite() && lon.is_finite() {
        Some((lat, lon, city))
    } else {
        None
    }
}

/// Searches cities via Open-Meteo Geocoding API (free, no key).
pub fn search_cities(query: &str) -> Vec<CitySuggestion> {
    let q = query.trim();
    if q.chars().count() < 2 {
        return Vec::new();
    }
    let encoded = crate::media::suggest::url_encode_query(q);
    let path = format!("/v1/search?name={encoded}&count=5&language=en&format=json");
    let Some(raw) = http_get_https("geocoding-api.open-meteo.com", &path, 3500) else {
        return Vec::new();
    };
    parse_geocoding_json(&raw)
}

pub fn parse_geocoding_json(raw: &str) -> Vec<CitySuggestion> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(arr) = v.get("results").and_then(|r| r.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.trim().to_owned();
            let lat = item.get("latitude")?.as_f64()?;
            let lon = item.get("longitude")?.as_f64()?;
            if name.is_empty() || !lat.is_finite() || !lon.is_finite() {
                return None;
            }
            let region = item
                .get("admin1")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_owned();
            let country = item
                .get("country")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .trim()
                .to_owned();
            Some(CitySuggestion {
                name,
                region,
                country,
                lat,
                lon,
            })
        })
        .take(5)
        .collect()
}

/// Fetches current weather + 6-hour forecast + 5-day outlook in one HTTPS request.
pub fn fetch_forecast(lat: f64, lon: f64, location_name: &str) -> Option<WeatherCache> {
    let path = format!(
        "/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,surface_pressure,wind_speed_10m&hourly=temperature_2m,precipitation_probability,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,uv_index_max&forecast_days=5&forecast_hours=12&timezone=auto"
    );
    let raw = http_get_https("api.open-meteo.com", &path, 4500)?;
    parse_open_meteo_json(&raw, lat, lon, location_name, now_unix_sec())
}

fn format_hour_label(iso: &str, idx: usize) -> String {
    if idx == 0 {
        return "Now".to_owned();
    }
    let hh = iso
        .split('T')
        .nth(1)
        .and_then(|t| t.split(':').next())
        .and_then(|h| h.parse::<u32>().ok());
    match hh {
        Some(0) => "12AM".to_owned(),
        Some(12) => "12PM".to_owned(),
        Some(h) if h < 12 => format!("{h}AM"),
        Some(h) => format!("{}PM", h - 12),
        None => format!("+{idx}h"),
    }
}

fn weekday_short_from_iso(iso: &str, idx: usize) -> String {
    if idx == 0 {
        return "Today".to_owned();
    }
    let mut parts = iso.split('-');
    let (Some(y), Some(m), Some(d)) = (
        parts.next().and_then(|s| s.parse::<i32>().ok()),
        parts.next().and_then(|s| s.parse::<u32>().ok()),
        parts.next().and_then(|s| s.parse::<u32>().ok()),
    ) else {
        return iso.to_owned();
    };
    let sun0 = crate::widgets::clock::day_of_week_sun0(y, m, d);
    crate::widgets::clock::weekday_short(sun0).to_owned()
}

pub fn parse_open_meteo_json(
    raw: &str,
    lat: f64,
    lon: f64,
    location_name: &str,
    ts_sec: f64,
) -> Option<WeatherCache> {
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let cur = v.get("current")?;
    let temp_c = cur.get("temperature_2m")?.as_f64()?;
    if !temp_c.is_finite() {
        return None;
    }
    let code = cur
        .get("weather_code")
        .and_then(|x| x.as_u64())
        .unwrap_or(0) as u16;
    let is_day = cur.get("is_day").and_then(|x| x.as_u64()).unwrap_or(1) != 0;
    let feels_like_c = cur.get("apparent_temperature").and_then(|x| x.as_f64());
    let humidity_pct = cur
        .get("relative_humidity_2m")
        .and_then(|x| x.as_f64())
        .map(|h| h.round().clamp(0.0, 100.0) as u8);
    let wind_kph = cur.get("wind_speed_10m").and_then(|x| x.as_f64());
    let pressure_hpa = cur.get("surface_pressure").and_then(|x| x.as_f64());

    let mut hourly = Vec::new();
    if let Some(h_obj) = v.get("hourly") {
        let times = h_obj.get("time").and_then(|x| x.as_array());
        let temps = h_obj.get("temperature_2m").and_then(|x| x.as_array());
        let codes = h_obj.get("weather_code").and_then(|x| x.as_array());
        let probs = h_obj
            .get("precipitation_probability")
            .and_then(|x| x.as_array());
        let days = h_obj.get("is_day").and_then(|x| x.as_array());
        if let (Some(times), Some(temps)) = (times, temps) {
            let count = times.len().min(temps.len()).min(6);
            for i in 0..count {
                let Some(t) = temps[i].as_f64() else {
                    continue;
                };
                let iso = times[i].as_str().unwrap_or("");
                let wc = codes
                    .and_then(|a| a.get(i))
                    .and_then(|x| x.as_u64())
                    .unwrap_or(code as u64) as u16;
                let prob = probs
                    .and_then(|a| a.get(i))
                    .and_then(|x| x.as_f64())
                    .unwrap_or(0.0)
                    .round()
                    .clamp(0.0, 100.0) as u8;
                let h_day = days
                    .and_then(|a| a.get(i))
                    .and_then(|x| x.as_u64())
                    .map(|d| d != 0)
                    .unwrap_or(is_day);
                hourly.push(HourlyPoint {
                    label: format_hour_label(iso, i),
                    temp_c: t,
                    weather_code: wc,
                    is_day: h_day,
                    precip_prob: prob,
                });
            }
        }
    }

    let mut daily = Vec::new();
    let mut uv_index = None;
    if let Some(d_obj) = v.get("daily") {
        let times = d_obj.get("time").and_then(|x| x.as_array());
        let mins = d_obj.get("temperature_2m_min").and_then(|x| x.as_array());
        let maxs = d_obj.get("temperature_2m_max").and_then(|x| x.as_array());
        let codes = d_obj.get("weather_code").and_then(|x| x.as_array());
        uv_index = d_obj
            .get("uv_index_max")
            .and_then(|x| x.as_array())
            .and_then(|a| a.first())
            .and_then(|x| x.as_f64());
        if let (Some(times), Some(mins), Some(maxs)) = (times, mins, maxs) {
            let count = times.len().min(mins.len()).min(maxs.len()).min(5);
            for i in 0..count {
                let (Some(lo), Some(hi)) = (mins[i].as_f64(), maxs[i].as_f64()) else {
                    continue;
                };
                let iso = times[i].as_str().unwrap_or("");
                let wc = codes
                    .and_then(|a| a.get(i))
                    .and_then(|x| x.as_u64())
                    .unwrap_or(code as u64) as u16;
                daily.push(DailyPoint {
                    day_label: weekday_short_from_iso(iso, i),
                    weather_code: wc,
                    min_c: lo,
                    max_c: hi,
                });
            }
        }
    }

    let condition = WmoKind::from_wmo(code).label(is_day).to_owned();
    Some(WeatherCache {
        ts: ts_sec,
        temp_c,
        condition,
        location: location_name.trim().to_owned(),
        lat: Some(lat),
        lon: Some(lon),
        weather_code: Some(code),
        is_day,
        feels_like_c,
        humidity_pct,
        wind_kph,
        pressure_hpa,
        uv_index,
        hourly,
        daily,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_open_meteo_forecast_and_geocoding() {
        let raw = r#"{
            "current": {
                "temperature_2m": 28.4,
                "relative_humidity_2m": 46,
                "apparent_temperature": 30.1,
                "is_day": 1,
                "weather_code": 2,
                "surface_pressure": 1012.3,
                "wind_speed_10m": 14.2
            },
            "hourly": {
                "time": ["2026-12-29T15:00","2026-12-29T16:00"],
                "temperature_2m": [28.4, 29.0],
                "precipitation_probability": [10, 20],
                "weather_code": [2, 0],
                "is_day": [1, 1]
            },
            "daily": {
                "time": ["2026-12-29","2026-12-30"],
                "weather_code": [2, 61],
                "temperature_2m_min": [18.0, 17.5],
                "temperature_2m_max": [31.0, 26.5],
                "uv_index_max": [5.4, 3.1]
            }
        }"#;
        let c = parse_open_meteo_json(raw, 23.02, 72.57, "Ahmedabad", 100.0).unwrap();
        assert_eq!(c.location, "Ahmedabad");
        assert_eq!(c.kind(), WmoKind::PartlyCloudy);
        assert_eq!(c.humidity_pct, Some(46));
        assert_eq!(c.hourly.len(), 2);
        assert_eq!(c.hourly[0].label, "Now");
        assert_eq!(c.hourly[1].label, "4PM");
        assert_eq!(c.daily.len(), 2);
        assert_eq!(c.daily[0].day_label, "Today");

        let geo = r#"{"results":[{"name":"Mumbai","admin1":"Maharashtra","country":"India","latitude":19.07,"longitude":72.87}]}"#;
        let hits = parse_geocoding_json(geo);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].display_label(), "Mumbai, Maharashtra, India");
    }

    #[test]
    fn parses_ipwho_success_and_rejects_failure() {
        let ok = parse_ipwho_json(
            r#"{"success":true,"latitude":23.02,"longitude":72.57,"city":"Ahmedabad"}"#,
        );
        assert_eq!(ok.unwrap().2, "Ahmedabad");
        assert!(parse_ipwho_json(r#"{"success":false}"#).is_none());
    }
}
