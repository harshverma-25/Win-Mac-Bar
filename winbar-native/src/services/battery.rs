//! Native Win32 battery & AC power status service (`GetSystemPowerStatus`).

use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

use crate::services::ServiceOutcome;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatterySnapshot {
    pub has_battery: bool,
    pub percent: u8,
    pub charging: bool,
    pub plugged_in: bool,
    pub seconds_left: Option<u32>,
}

/// Queries live battery & AC state (strictly read-only).
pub fn query_battery() -> ServiceOutcome<BatterySnapshot> {
    let mut sps = SYSTEM_POWER_STATUS::default();
    if let Err(err) = unsafe { GetSystemPowerStatus(&mut sps) } {
        return ServiceOutcome::Failure {
            code: Some(err.code().0),
            message: "GetSystemPowerStatus failed".to_owned(),
        };
    }
    let no_bat = (sps.BatteryFlag & 128) != 0 || sps.BatteryLifePercent == 255;
    if no_bat {
        return ServiceOutcome::Success(BatterySnapshot {
            has_battery: false,
            percent: 100,
            charging: false,
            plugged_in: sps.ACLineStatus == 1,
            seconds_left: None,
        });
    }
    let pct = sps.BatteryLifePercent.min(100);
    let charging = (sps.BatteryFlag & 8) != 0 || (sps.ACLineStatus == 1 && pct < 100);
    let seconds_left = if sps.BatteryLifeTime == u32::MAX {
        None
    } else {
        Some(sps.BatteryLifeTime)
    };
    ServiceOutcome::Success(BatterySnapshot {
        has_battery: true,
        percent: pct,
        charging,
        plugged_in: sps.ACLineStatus == 1,
        seconds_left,
    })
}

/// Formats remaining battery time cleanly (`2h 14m` or `45m`).
pub fn format_battery_eta(secs: Option<u32>) -> String {
    let Some(s) = secs.filter(|&v| v > 0) else {
        return String::new();
    };
    let h = s / 3600;
    let m = (s % 3600) / 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else {
        format!("{m}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_battery_eta_cleanly() {
        assert_eq!(format_battery_eta(None), "");
        assert_eq!(format_battery_eta(Some(0)), "");
        assert_eq!(format_battery_eta(Some(900)), "15m");
        assert_eq!(format_battery_eta(Some(8100)), "2h 15m");
    }
}
