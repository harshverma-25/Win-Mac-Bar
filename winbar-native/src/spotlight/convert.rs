//! Offline unit conversions (length, weight, data, time, temperature) and cached FX lookup.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::spotlight::math::format_num;

const FX_TTL_SEC: f64 = 12.0 * 3600.0;

pub const FX_CODES: &[&str] = &[
    "usd", "eur", "gbp", "inr", "jpy", "aud", "cad", "chf", "cny", "hkd", "sgd", "nzd", "sek",
    "nok", "krw", "mxn", "brl", "zar", "aed", "sar",
];

const LENGTH_TO_M: &[(&str, f64)] = &[
    ("mm", 0.001),
    ("cm", 0.01),
    ("m", 1.0),
    ("km", 1000.0),
    ("in", 0.0254),
    ("inch", 0.0254),
    ("inches", 0.0254),
    ("ft", 0.3048),
    ("foot", 0.3048),
    ("feet", 0.3048),
    ("yd", 0.9144),
    ("mi", 1609.344),
    ("mile", 1609.344),
    ("miles", 1609.344),
];

const WEIGHT_TO_KG: &[(&str, f64)] = &[
    ("mg", 1e-6),
    ("g", 0.001),
    ("kg", 1.0),
    ("t", 1000.0),
    ("oz", 0.028_349_5),
    ("lb", 0.453_592_37),
    ("lbs", 0.453_592_37),
];

const DATA_TO_B: &[(&str, f64)] = &[
    ("b", 1.0),
    ("kb", 1024.0),
    ("mb", 1_048_576.0),
    ("gb", 1_073_741_824.0),
    ("tb", 1_099_511_627_776.0),
];

const TIME_TO_S: &[(&str, f64)] = &[
    ("s", 1.0),
    ("sec", 1.0),
    ("secs", 1.0),
    ("min", 60.0),
    ("mins", 60.0),
    ("hr", 3600.0),
    ("hrs", 3600.0),
    ("h", 3600.0),
    ("day", 86400.0),
    ("days", 86400.0),
    ("d", 86400.0),
];

/// Deserialized exchange-rate cache compatible with v2 `fx_cache.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct FxCache {
    pub ts: f64,
    pub rates: HashMap<String, f64>,
}

/// Result returned for currency queries with honest freshness/offline status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FxOutcome {
    pub title: String,
    pub subtitle: String,
    pub copy_value: String,
    pub is_stale: bool,
}

/// Loads `fx_cache.json` read-only without triggering network traffic.
pub fn load_fx_cache(path: &Path) -> Option<FxCache> {
    let raw = fs::read_to_string(path).ok()?;
    let parsed: FxCache = serde_json::from_str(&raw).ok()?;
    let rates: HashMap<String, f64> = parsed
        .rates
        .into_iter()
        .filter(|(_, v)| v.is_finite() && *v > 0.0)
        .map(|(k, v)| (k.to_ascii_lowercase(), v))
        .collect();
    if rates.is_empty() {
        None
    } else {
        Some(FxCache {
            ts: parsed.ts,
            rates,
        })
    }
}

fn parse_unit_query(expr: &str) -> Option<(f64, String, String)> {
    let s = expr.trim();
    let lower = s.to_ascii_lowercase();
    let (lhs, rhs) = lower
        .split_once(" to ")
        .or_else(|| lower.split_once(" in "))?;
    let u_to = rhs.trim();
    if u_to.is_empty() || !u_to.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let lhs_t = lhs.trim();
    let split_idx = lhs_t.find(|c: char| c.is_ascii_alphabetic())?;
    let num_str = lhs_t[..split_idx].trim().replace(',', "");
    let u_from = lhs_t[split_idx..].trim();
    if u_from.is_empty() || !u_from.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let val: f64 = num_str.parse().ok()?;
    if !val.is_finite() {
        return None;
    }
    Some((val, u_from.to_owned(), u_to.to_owned()))
}

fn temp_symbol(u: &str) -> Option<&'static str> {
    match u {
        "c" | "celsius" => Some("°C"),
        "f" | "fahrenheit" => Some("°F"),
        "k" | "kelvin" => Some("K"),
        _ => None,
    }
}

/// Evaluates offline unit conversion queries like `"5 km to mi"` or `"32 f in c"`.
pub fn eval_unit_conversion(expr: &str) -> Option<(String, String)> {
    let (val, u_from, u_to) = parse_unit_query(expr)?;
    if let (Some(sf), Some(st)) = (temp_symbol(&u_from), temp_symbol(&u_to)) {
        let res = if sf == st {
            val
        } else {
            let c = match sf {
                "°C" => val,
                "°F" => (val - 32.0) * 5.0 / 9.0,
                _ => val - 273.15,
            };
            match st {
                "°C" => c,
                "°F" => c * 9.0 / 5.0 + 32.0,
                _ => c + 273.15,
            }
        };
        return Some((
            format!("{} {st}", format_num(res)),
            format!("{val} {sf} → {st}"),
        ));
    }
    for table in [LENGTH_TO_M, WEIGHT_TO_KG, DATA_TO_B, TIME_TO_S] {
        let f_mul = table.iter().find(|(k, _)| *k == u_from).map(|(_, v)| *v);
        let t_mul = table.iter().find(|(k, _)| *k == u_to).map(|(_, v)| *v);
        if let (Some(fm), Some(tm)) = (f_mul, t_mul) {
            let res = val * fm / tm;
            return Some((
                format!("{} {u_to}", format_num(res)),
                format!("{val} {u_from} → {u_to}"),
            ));
        }
    }
    None
}

/// Evaluates currency conversions against cached rates with honest offline/stale labeling.
pub fn eval_currency_conversion(expr: &str, cache: Option<&FxCache>) -> Option<FxOutcome> {
    let (val, u_from, u_to) = parse_unit_query(expr)?;
    if !FX_CODES.contains(&u_from.as_str()) || !FX_CODES.contains(&u_to.as_str()) {
        return None;
    }
    let Some(fx) = cache else {
        return Some(FxOutcome {
            title: "Rates unavailable (offline cache empty)".to_owned(),
            subtitle: format!(
                "{val:.2} {} → {} · refresh requires network approval",
                u_from.to_ascii_uppercase(),
                u_to.to_ascii_uppercase()
            ),
            copy_value: String::new(),
            is_stale: true,
        });
    };
    let (Some(&r_from), Some(&r_to)) = (fx.rates.get(&u_from), fx.rates.get(&u_to)) else {
        return Some(FxOutcome {
            title: "Currency unavailable".to_owned(),
            subtitle: "Code not present in cached FX table".to_owned(),
            copy_value: String::new(),
            is_stale: true,
        });
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(fx.ts);
    let age_sec = (now - fx.ts).max(0.0);
    let age_min = (age_sec / 60.0) as u64;
    let stale = age_sec > FX_TTL_SEC;
    let converted = val * (r_to / r_from);
    let value = format!("{converted:.2} {}", u_to.to_ascii_uppercase());
    let suffix = if stale { " · offline/stale" } else { "" };
    Some(FxOutcome {
        title: value.clone(),
        subtitle: format!(
            "{val:.2} {} → {} · rates {age_min} min old{suffix}",
            u_from.to_ascii_uppercase(),
            u_to.to_ascii_uppercase()
        ),
        copy_value: value,
        is_stale: stale,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_length_weight_data_time_and_temperature() {
        assert_eq!(eval_unit_conversion("1 km to m").unwrap().0, "1,000 m");
        assert_eq!(eval_unit_conversion("2 lb in kg").unwrap().0, "0.907185 kg");
        assert_eq!(eval_unit_conversion("1 gb to mb").unwrap().0, "1,024 mb");
        assert_eq!(eval_unit_conversion("2 hr to min").unwrap().0, "120 min");
        assert_eq!(eval_unit_conversion("0 c to f").unwrap().0, "32 °F");
        assert_eq!(eval_unit_conversion("212 f in c").unwrap().0, "100 °C");
        assert!(eval_unit_conversion("5 km to kg").is_none());
    }

    #[test]
    fn currency_reports_offline_and_converts_with_cache() {
        let off = eval_currency_conversion("10 usd to inr", None).unwrap();
        assert!(off.is_stale);
        assert!(off.copy_value.is_empty());

        let mut rates = HashMap::new();
        rates.insert("usd".to_owned(), 1.0);
        rates.insert("inr".to_owned(), 84.0);
        let cache = FxCache { ts: 1.0, rates };
        let ok = eval_currency_conversion("10 usd to inr", Some(&cache)).unwrap();
        assert_eq!(ok.copy_value, "840.00 INR");
        assert!(ok.is_stale); // ts=1.0 is older than 12h TTL
    }
}
