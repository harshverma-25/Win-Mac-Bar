//! `clock` widget: configurable wall-clock formatter, ISO week, leap-year math, and 6×7 Bento calendar.

/// Clock pill formatting preferences matching WinBar v2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockSettings {
    pub clock_24h: bool,
    pub show_weekday: bool,
    pub show_date: bool,
    pub show_seconds: bool,
}

impl Default for ClockSettings {
    fn default() -> Self {
        Self {
            clock_24h: false,
            show_weekday: true,
            show_date: true,
            show_seconds: false,
        }
    }
}

/// Simple calendar date tuple (`year`, `month 1..=12`, `day 1..=31`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SimpleDate {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarCell {
    pub date: SimpleDate,
    pub in_current_month: bool,
    pub is_today: bool,
}

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 30,
    }
}

/// Sakamoto's algorithm returning day of week (`0=Sunday .. 6=Saturday`).
pub fn day_of_week_sun0(year: i32, month: u32, day: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let dow = (y + y / 4 - y / 100 + y / 400 + T[(month - 1) as usize] + day as i32).rem_euclid(7);
    dow as u32
}

pub fn weekday_short(dow_sun0: u32) -> &'static str {
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][(dow_sun0 % 7) as usize]
}

pub fn weekday_full(dow_sun0: u32) -> &'static str {
    [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ][(dow_sun0 % 7) as usize]
}

pub fn month_name(month: u32) -> &'static str {
    [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ][month.saturating_sub(1).min(11) as usize]
}

pub fn month_short(month: u32) -> &'static str {
    [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ][month.saturating_sub(1).min(11) as usize]
}

/// Ordinal day of year (`1..=366`).
pub fn day_of_year(date: SimpleDate) -> u32 {
    let mut total = date.day;
    for m in 1..date.month {
        total += days_in_month(date.year, m);
    }
    total
}

/// Computes ISO-8601 week number (`1..=53`).
pub fn iso_week_number(date: SimpleDate) -> u32 {
    let dow_mon1 = match day_of_week_sun0(date.year, date.month, date.day) {
        0 => 7,
        x => x,
    } as i32;
    let ordinal = day_of_year(date) as i32;
    let raw = (ordinal - dow_mon1 + 10) / 7;
    if raw < 1 {
        let prev_end = SimpleDate {
            year: date.year - 1,
            month: 12,
            day: 31,
        };
        iso_week_number(prev_end)
    } else if raw > 52 {
        let dec31_dow = day_of_week_sun0(date.year, 12, 31);
        if matches!(dec31_dow, 1..=3) { 1 } else { 53 }
    } else {
        raw as u32
    }
}

/// Builds a 42-cell (6×7) Sunday-first calendar grid including previous/next month overflow days.
pub fn build_calendar_grid(year: i32, month: u32, today: SimpleDate) -> Vec<CalendarCell> {
    let first_dow = day_of_week_sun0(year, month, 1) as usize;
    let dim = days_in_month(year, month);
    let (prev_y, prev_m) = if month == 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    };
    let prev_dim = days_in_month(prev_y, prev_m);
    let (next_y, next_m) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };

    let mut cells = Vec::with_capacity(42);
    for idx in 0..42usize {
        if idx < first_dow {
            let day = prev_dim - (first_dow - idx - 1) as u32;
            let date = SimpleDate {
                year: prev_y,
                month: prev_m,
                day,
            };
            cells.push(CalendarCell {
                date,
                in_current_month: false,
                is_today: date == today,
            });
        } else if idx < first_dow + dim as usize {
            let day = (idx - first_dow + 1) as u32;
            let date = SimpleDate { year, month, day };
            cells.push(CalendarCell {
                date,
                in_current_month: true,
                is_today: date == today,
            });
        } else {
            let day = (idx - first_dow - dim as usize + 1) as u32;
            let date = SimpleDate {
                year: next_y,
                month: next_m,
                day,
            };
            cells.push(CalendarCell {
                date,
                in_current_month: false,
                is_today: date == today,
            });
        }
    }
    cells
}

/// Builds a 42-cell (6×7) Monday-first calendar grid including previous/next month overflow days.
pub fn build_calendar_grid_mon0(year: i32, month: u32, today: SimpleDate) -> Vec<CalendarCell> {
    let sun0 = day_of_week_sun0(year, month, 1) as usize;
    let first_mon0 = (sun0 + 6) % 7;
    let dim = days_in_month(year, month);
    let (prev_y, prev_m) = if month == 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    };
    let prev_dim = days_in_month(prev_y, prev_m);
    let (next_y, next_m) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };

    let mut cells = Vec::with_capacity(42);
    for idx in 0..42usize {
        if idx < first_mon0 {
            let day = prev_dim - (first_mon0 - idx - 1) as u32;
            let date = SimpleDate {
                year: prev_y,
                month: prev_m,
                day,
            };
            cells.push(CalendarCell {
                date,
                in_current_month: false,
                is_today: date == today,
            });
        } else if idx < first_mon0 + dim as usize {
            let day = (idx - first_mon0 + 1) as u32;
            let date = SimpleDate { year, month, day };
            cells.push(CalendarCell {
                date,
                in_current_month: true,
                is_today: date == today,
            });
        } else {
            let day = (idx - first_mon0 - dim as usize + 1) as u32;
            let date = SimpleDate {
                year: next_y,
                month: next_m,
                day,
            };
            cells.push(CalendarCell {
                date,
                in_current_month: false,
                is_today: date == today,
            });
        }
    }
    cells
}

/// Converts a Gregorian date to days since 1970-01-01 (Howard Hinnant's civil algorithm).
pub fn days_since_epoch(d: SimpleDate) -> i64 {
    let y = d.year as i64 - if d.month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = d.month as i64;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d.day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Signed difference in days (`target - from`).
pub fn days_between(from: SimpleDate, target: SimpleDate) -> i64 {
    days_since_epoch(target) - days_since_epoch(from)
}

/// Formats a UTC offset in minutes into `UTC+05:30` / `UTC-04:00` / `UTC+00:00`.
pub fn format_utc_offset_minutes(offset_min: i32) -> String {
    let sign = if offset_min >= 0 { '+' } else { '-' };
    let abs = offset_min.unsigned_abs();
    let h = abs / 60;
    let m = abs % 60;
    format!("UTC{sign}{h:02}:{m:02}")
}

/// Returns the local machine's active UTC offset badge (e.g., `UTC+05:30`).
pub fn local_utc_offset_label() -> String {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut tzi = TIME_ZONE_INFORMATION::default();
    let state = unsafe { GetTimeZoneInformation(&mut tzi) };
    // Windows Bias satisfies: UTC = local + Bias, so local = UTC - Bias.
    let bias = match state {
        2 => tzi.Bias + tzi.DaylightBias, // TIME_ZONE_ID_DAYLIGHT
        1 => tzi.Bias + tzi.StandardBias, // TIME_ZONE_ID_STANDARD
        _ => tzi.Bias,
    };
    format_utc_offset_minutes(-bias)
}

/// Formats ISO-8601 date string (`YYYY-MM-DD`).
pub fn format_iso_date(date: SimpleDate) -> String {
    format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
}

/// Formats the centered clock pill according to `ClockSettings`.
pub fn format_clock_pill(
    date: SimpleDate,
    hour: u16,
    minute: u16,
    second: u16,
    cfg: ClockSettings,
) -> String {
    let mut parts = Vec::new();
    if cfg.show_weekday {
        parts.push(weekday_short(day_of_week_sun0(date.year, date.month, date.day)).to_owned());
    }
    if cfg.show_date {
        parts.push(format!("{} {}", month_short(date.month), date.day));
    }
    let time_str = if cfg.clock_24h {
        if cfg.show_seconds {
            format!("{hour:02}:{minute:02}:{second:02}")
        } else {
            format!("{hour:02}:{minute:02}")
        }
    } else {
        let (h12, ampm) = match hour {
            0 => (12, "AM"),
            1..=11 => (hour, "AM"),
            12 => (12, "PM"),
            _ => (hour - 12, "PM"),
        };
        if cfg.show_seconds {
            format!("{h12}:{minute:02}:{second:02} {ampm}")
        } else {
            format!("{h12}:{minute:02} {ampm}")
        }
    };
    parts.push(time_str);
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leap_year_grid_and_iso_week_are_accurate() {
        assert!(is_leap_year(2024));
        assert!(!is_leap_year(2100));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        let d = SimpleDate {
            year: 2026,
            month: 12,
            day: 28,
        };
        assert_eq!(day_of_week_sun0(d.year, d.month, d.day), 1); // Monday
        assert_eq!(format_iso_date(d), "2026-12-28");
        let grid = build_calendar_grid(2026, 12, d);
        assert_eq!(grid.len(), 42);
        assert!(grid.iter().any(|c| c.is_today && c.date == d));
        assert!(grid.iter().any(|c| !c.in_current_month));
        assert!(iso_week_number(d) >= 52);
    }

    #[test]
    fn formats_12h_and_24h_clock_pills() {
        let d = SimpleDate {
            year: 2026,
            month: 12,
            day: 28,
        };
        let p12 = format_clock_pill(d, 0, 5, 9, ClockSettings::default());
        assert_eq!(p12, "Mon Dec 28 12:05 AM");
        let p24 = format_clock_pill(
            d,
            19,
            30,
            45,
            ClockSettings {
                clock_24h: true,
                show_weekday: false,
                show_date: false,
                show_seconds: true,
            },
        );
        assert_eq!(p24, "19:30:45");
    }

    #[test]
    fn mon0_grid_days_between_and_utc_offset() {
        let dec29 = SimpleDate {
            year: 2026,
            month: 12,
            day: 29,
        };
        let jan01 = SimpleDate {
            year: 2027,
            month: 1,
            day: 1,
        };
        assert_eq!(days_between(dec29, jan01), 3);
        assert_eq!(days_between(jan01, dec29), -3);
        assert_eq!(format_utc_offset_minutes(330), "UTC+05:30");
        assert_eq!(format_utc_offset_minutes(-240), "UTC-04:00");
        let grid = build_calendar_grid_mon0(2026, 12, dec29);
        assert_eq!(grid.len(), 42);
        // Dec 1, 2026 is Tuesday -> index 1 in Monday-first grid.
        assert!(grid[1].in_current_month && grid[1].date.day == 1);
    }
}
