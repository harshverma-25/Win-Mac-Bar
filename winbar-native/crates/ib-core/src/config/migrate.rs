//! Legacy v2 JSON parsing, sanitization, migration reporting, and ephemeral-file guards.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value};

use crate::config::schema::{
    ACTIVE_WIDGET_IDS, CornerStyle, LayoutConfig, SCHEMA_VERSION, WinBarConfig,
};

/// Ephemeral/log/recovery files that must NEVER be migrated as user settings.
pub const FORBIDDEN_MIGRATION_FILES: &[&str] = &[
    "clip_active.flag",
    "crash.log",
    "crash.log.1",
    "winbar.log",
    "watchdog.log",
    "update_check.json",
    "fx_cache.json",
    "weather_cache.json",
];

/// Structured summary of adjustments performed while loading/migrating a JSON config.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MigrationReport {
    pub migrated_corner_style: bool,
    pub migrated_legacy_zones: bool,
    pub dropped_widget_ids: Vec<String>,
    pub clamped_keys: Vec<&'static str>,
    pub preserved_unknown_keys: Vec<String>,
}

/// Checks whether a filename is an ephemeral/sensitive artifact banned from migration.
pub fn is_forbidden_migration_file(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    FORBIDDEN_MIGRATION_FILES
        .iter()
        .any(|f| f.eq_ignore_ascii_case(&low))
        || low.ends_with(".log")
        || low.ends_with(".flag")
}

/// Parses raw JSON (tolerating UTF-8 BOM) into a sanitized `WinBarConfig` + `MigrationReport`.
pub fn parse_and_migrate(raw: &str) -> Result<(WinBarConfig, MigrationReport), serde_json::Error> {
    let stripped = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let value: Value = serde_json::from_str(stripped)?;
    let Some(obj) = value.as_object() else {
        return Err(serde::de::Error::custom(
            "config root must be a JSON object",
        ));
    };
    Ok(migrate_object(obj))
}

/// Migrates a raw JSON object cleanly without dropping unknown keys or failing on bad fields.
pub fn migrate_object(obj: &Map<String, Value>) -> (WinBarConfig, MigrationReport) {
    let mut cfg = WinBarConfig::default();
    let mut report = MigrationReport::default();

    cfg.schema_version = SCHEMA_VERSION;

    // Strings & enums (with explicit fallback reporting).
    if let Some(v) = obj.get("preset").and_then(Value::as_str)
        && !v.trim().is_empty()
    {
        cfg.preset = v.to_owned();
    }
    cfg.bar_style = parse_enum(obj, "bar_style", cfg.bar_style, &mut report);
    cfg.theme_mode = parse_enum(obj, "theme_mode", cfg.theme_mode, &mut report);
    cfg.motion_mode = parse_enum(obj, "motion_mode", cfg.motion_mode, &mut report);
    cfg.preview_wallpaper =
        parse_enum(obj, "preview_wallpaper", cfg.preview_wallpaper, &mut report);
    cfg.media_bar_style = parse_enum(obj, "media_bar_style", cfg.media_bar_style, &mut report);
    cfg.media_wheel_action = parse_enum(
        obj,
        "media_wheel_action",
        cfg.media_wheel_action,
        &mut report,
    );
    cfg.media_repeat = parse_enum(obj, "media_repeat", cfg.media_repeat, &mut report);
    cfg.weather_unit = parse_enum(obj, "weather_unit", cfg.weather_unit, &mut report);
    cfg.spotlight_hotkey = parse_enum(obj, "spotlight_hotkey", cfg.spotlight_hotkey, &mut report);

    if obj.contains_key("corner_style") {
        cfg.corner_style = parse_enum(obj, "corner_style", cfg.corner_style, &mut report);
    } else if let Some(rad) = obj.get("corner_radius").and_then(Value::as_i64) {
        cfg.corner_style = if rad <= 0 {
            CornerStyle::Sharp
        } else if rad <= 6 {
            CornerStyle::Soft
        } else {
            CornerStyle::Rounded
        };
        report.migrated_corner_style = true;
    }

    if let Some(acc) = obj.get("accent_color").and_then(Value::as_str) {
        if is_valid_accent(acc) {
            cfg.accent_color = acc.to_owned();
        } else {
            report.clamped_keys.push("accent_color");
        }
    }
    if let Some(fam) = obj.get("font_family").and_then(Value::as_str)
        && !fam.trim().is_empty()
    {
        cfg.font_family = fam.to_owned();
    }
    if let Some(dt) = obj.get("display_target").and_then(Value::as_str)
        && !dt.trim().is_empty()
    {
        cfg.display_target = dt.to_owned();
    }

    // Integers & floats (clamped).
    cfg.corner_radius = clamp_i32(obj, "corner_radius", 0, 16, cfg.corner_radius, &mut report);
    cfg.glass_tint = clamp_i32(obj, "glass_tint", 0, 100, cfg.glass_tint, &mut report);
    cfg.blur_strength = clamp_i32(obj, "blur_strength", 0, 100, cfg.blur_strength, &mut report);
    cfg.bar_height = clamp_i32(obj, "bar_height", 24, 40, cfg.bar_height, &mut report);
    cfg.item_spacing = clamp_i32(obj, "item_spacing", 0, 14, cfg.item_spacing, &mut report);
    cfg.media_volume = clamp_i32(obj, "media_volume", 0, 100, cfg.media_volume, &mut report);
    cfg.taskbar_pill_radius = clamp_i32(
        obj,
        "taskbar_pill_radius",
        0,
        24,
        cfg.taskbar_pill_radius,
        &mut report,
    );
    cfg.taskbar_pill_padding = clamp_i32(
        obj,
        "taskbar_pill_padding",
        0,
        48,
        cfg.taskbar_pill_padding,
        &mut report,
    );
    cfg.taskbar_search_mode = clamp_i32(
        obj,
        "taskbar_search_mode",
        0,
        3,
        cfg.taskbar_search_mode as i32,
        &mut report,
    ) as u8;
    cfg.taskbar_alignment = clamp_i32(
        obj,
        "taskbar_alignment",
        0,
        1,
        cfg.taskbar_alignment as i32,
        &mut report,
    ) as u8;
    cfg.taskbar_size = clamp_i32(
        obj,
        "taskbar_size",
        0,
        1,
        cfg.taskbar_size as i32,
        &mut report,
    ) as u8;
    cfg.taskbar_combine = clamp_i32(
        obj,
        "taskbar_combine",
        0,
        2,
        cfg.taskbar_combine as i32,
        &mut report,
    ) as u8;
    cfg.bar_opacity = clamp_f64(obj, "bar_opacity", 0.15, 1.0, cfg.bar_opacity, &mut report);
    cfg.font_size = clamp_f64(obj, "font_size", 11.0, 15.0, cfg.font_size, &mut report);

    // Booleans (preserving explicit false!).
    macro_rules! read_bool {
        ($field:ident) => {
            if let Some(b) = obj.get(stringify!($field)).and_then(Value::as_bool) {
                cfg.$field = b;
            }
        };
    }
    read_bool!(adaptive_contrast);
    read_bool!(reactive_media_tint);
    read_bool!(show_visualizer);
    read_bool!(media_show_art);
    read_bool!(media_scroll_title);
    read_bool!(media_shuffle);
    read_bool!(clipboard_capture);
    read_bool!(taskbar_restore_on_exit);
    read_bool!(spotlight_files);
    read_bool!(spotlight_conversions);
    read_bool!(spotlight_clipboard);
    read_bool!(spotlight_recents);
    read_bool!(taskbar_hide_tray);
    read_bool!(taskbar_hide_clock);
    read_bool!(taskbar_pill_mode);
    read_bool!(taskbar_hide_task_view);
    read_bool!(taskbar_auto_hide);
    read_bool!(popup_blur);
    read_bool!(show_battery_percent);
    read_bool!(clock_24h);
    read_bool!(clock_show_weekday);
    read_bool!(clock_show_date);
    read_bool!(clock_show_seconds);
    read_bool!(auto_hide_fullscreen);
    read_bool!(reserve_screen_space);
    read_bool!(auto_check_updates);

    // Deduplicated music folders (max 32).
    if let Some(arr) = obj.get("music_folders").and_then(Value::as_array) {
        let mut seen_f = HashSet::new();
        let mut folders = Vec::new();
        for item in arr {
            if let Some(s) = item.as_str() {
                let t = s.trim();
                if !t.is_empty() && seen_f.insert(t.to_owned()) && folders.len() < 32 {
                    folders.push(t.to_owned());
                }
            }
        }
        if arr.len() > folders.len() {
            report.clamped_keys.push("music_folders");
        }
        cfg.music_folders = folders;
    }

    // Layout migration (`overflow` / `hidden` -> `disabled`, strip removed IDs, deduplicate).
    if let Some(raw_layout) = obj.get("layout").and_then(Value::as_object) {
        cfg.layout = migrate_layout(raw_layout, &mut report);
    }

    // Preserve unknown top-level keys verbatim.
    let known: HashSet<&str> = KNOWN_KEYS.iter().copied().collect();
    let mut extra = BTreeMap::new();
    for (k, v) in obj {
        if !known.contains(k.as_str()) {
            extra.insert(k.clone(), v.clone());
            report.preserved_unknown_keys.push(k.clone());
        }
    }
    cfg.extra = extra;

    (cfg, report)
}

fn migrate_layout(raw: &Map<String, Value>, report: &mut MigrationReport) -> LayoutConfig {
    let valid: HashSet<&str> = ACTIVE_WIDGET_IDS.iter().copied().collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut left = Vec::new();
    let mut right = Vec::new();
    let mut disabled = Vec::new();

    if raw.contains_key("overflow") || raw.contains_key("hidden") {
        report.migrated_legacy_zones = true;
    }

    let push_zone = |items: Option<&Vec<Value>>,
                     dst: &mut Vec<String>,
                     seen: &mut HashSet<String>,
                     report: &mut MigrationReport| {
        if let Some(arr) = items {
            for val in arr {
                let Some(wid) = val.as_str() else { continue };
                if !valid.contains(wid) {
                    if !report.dropped_widget_ids.iter().any(|x| x == wid) {
                        report.dropped_widget_ids.push(wid.to_owned());
                    }
                    continue;
                }
                if seen.insert(wid.to_owned()) {
                    dst.push(wid.to_owned());
                }
            }
        }
    };

    push_zone(
        raw.get("left").and_then(Value::as_array),
        &mut left,
        &mut seen,
        report,
    );
    push_zone(
        raw.get("right").and_then(Value::as_array),
        &mut right,
        &mut seen,
        report,
    );
    let legacy_disabled = raw.get("overflow").or_else(|| raw.get("hidden"));
    push_zone(
        legacy_disabled.and_then(Value::as_array),
        &mut disabled,
        &mut seen,
        report,
    );
    push_zone(
        raw.get("disabled").and_then(Value::as_array),
        &mut disabled,
        &mut seen,
        report,
    );

    for &wid in ACTIVE_WIDGET_IDS {
        if !seen.contains(wid) {
            if wid == "active_app" {
                left.insert(0, wid.to_owned());
            } else {
                disabled.push(wid.to_owned());
            }
        }
    }

    let mut center = Vec::new();
    if let Some(arr) = raw.get("center").and_then(Value::as_array) {
        for v in arr {
            if let Some(s) = v.as_str() {
                let s = s.trim();
                if valid.contains(s) && seen.insert(s.to_owned()) {
                    center.push(s.to_owned());
                }
            }
        }
    }
    LayoutConfig {
        left,
        center,
        right,
        disabled,
    }
}

fn parse_enum<T>(
    obj: &Map<String, Value>,
    key: &'static str,
    default: T,
    report: &mut MigrationReport,
) -> T
where
    T: serde::de::DeserializeOwned,
{
    let Some(val) = obj.get(key) else {
        return default;
    };
    match serde_json::from_value::<T>(val.clone()) {
        Ok(parsed) => parsed,
        Err(_) => {
            report.clamped_keys.push(key);
            default
        }
    }
}

fn clamp_i32(
    obj: &Map<String, Value>,
    key: &'static str,
    lo: i32,
    hi: i32,
    default: i32,
    report: &mut MigrationReport,
) -> i32 {
    let Some(val) = obj.get(key) else {
        return default;
    };
    let Some(n) = val.as_i64().or_else(|| {
        val.as_f64()
            .filter(|f| {
                f.is_finite() && f.fract() == 0.0 && *f >= i64::MIN as f64 && *f <= i64::MAX as f64
            })
            .map(|f| f as i64)
    }) else {
        report.clamped_keys.push(key);
        return default;
    };
    let clamped = (n.clamp(lo as i64, hi as i64)) as i32;
    if clamped as i64 != n {
        report.clamped_keys.push(key);
    }
    clamped
}

fn clamp_f64(
    obj: &Map<String, Value>,
    key: &'static str,
    lo: f64,
    hi: f64,
    default: f64,
    report: &mut MigrationReport,
) -> f64 {
    let Some(val) = obj.get(key) else {
        return default;
    };
    let Some(n) = val.as_f64() else {
        report.clamped_keys.push(key);
        return default;
    };
    if !n.is_finite() {
        report.clamped_keys.push(key);
        return default;
    }
    let clamped = n.clamp(lo, hi);
    if (clamped - n).abs() > f64::EPSILON {
        report.clamped_keys.push(key);
    }
    clamped
}

fn is_valid_accent(acc: &str) -> bool {
    if acc == "system" {
        return true;
    }
    acc.len() == 7 && acc.starts_with('#') && acc.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

const KNOWN_KEYS: &[&str] = &[
    "schema_version",
    "preset",
    "bar_style",
    "theme_mode",
    "corner_style",
    "corner_radius",
    "glass_background",
    "glass_tint",
    "blur_strength",
    "bar_height",
    "item_spacing",
    "bar_opacity",
    "accent_color",
    "adaptive_contrast",
    "reactive_media_tint",
    "show_visualizer",
    "media_bar_style",
    "media_show_art",
    "media_scroll_title",
    "media_wheel_action",
    "media_volume",
    "media_shuffle",
    "media_repeat",
    "music_folders",
    "clipboard_capture",
    "taskbar_restore_on_exit",
    "spotlight_hotkey",
    "spotlight_files",
    "spotlight_conversions",
    "spotlight_clipboard",
    "spotlight_recents",
    "taskbar_hide_tray",
    "taskbar_hide_clock",
    "taskbar_pill_mode",
    "taskbar_autofit_pill",
    "taskbar_pill_radius",
    "taskbar_pill_padding",
    "taskbar_hide_task_view",
    "taskbar_hide_widgets",
    "taskbar_search_mode",
    "taskbar_alignment",
    "taskbar_size",
    "taskbar_combine",
    "taskbar_auto_hide",
    "popup_blur",
    "motion_mode",
    "preview_wallpaper",
    "font_family",
    "font_size",
    "show_battery_percent",
    "weather_unit",
    "clock_24h",
    "clock_show_weekday",
    "clock_show_date",
    "clock_show_seconds",
    "auto_hide_fullscreen",
    "reserve_screen_space",
    "auto_check_updates",
    "display_target",
    "user_display_name",
    "layout",
];
