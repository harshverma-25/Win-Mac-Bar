//! Motion timing vocabulary, OS reduced-motion detection, and easing curves for WinBar 3.0.

use std::ffi::c_void;

use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};

use crate::config::schema::MotionPref;

/// User motion preference matching WinBar v2 (`expressive`, `crisp`, `reduced`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MotionMode {
    #[default]
    Expressive,
    Crisp,
    Reduced,
}

impl MotionMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Expressive => "Expressive",
            Self::Crisp => "Crisp",
            Self::Reduced => "Reduced",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Expressive => Self::Crisp,
            Self::Crisp => Self::Reduced,
            Self::Reduced => Self::Expressive,
        }
    }

    /// Scales a base duration in milliseconds according to the active motion mode.
    ///
    /// Returns `0` in `Reduced` mode so callers apply state changes immediately.
    pub fn scaled_ms(self, base_ms: u32) -> u32 {
        match self {
            Self::Expressive => base_ms,
            Self::Crisp => ((base_ms as f32) * 0.62).round().max(30.0) as u32,
            Self::Reduced => 0,
        }
    }
}

/// Queries Windows `SPI_GETCLIENTAREAANIMATION`; returns `true` when client-area animations are on.
pub fn system_animations_enabled() -> bool {
    let mut enabled: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut i32).cast::<c_void>()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_err() || enabled != 0
}

/// Resolves the effective `MotionMode` from user config and Windows animation preference.
pub fn resolve_motion_mode(pref: MotionPref, sys_enabled: bool) -> MotionMode {
    if !sys_enabled {
        return MotionMode::Reduced;
    }
    match pref {
        MotionPref::Expressive => MotionMode::Expressive,
        MotionPref::Crisp => MotionMode::Crisp,
        MotionPref::Reduced => MotionMode::Reduced,
    }
}

/// Smooth `OutExpo` easing curve (`0.0..=1.0`).
#[allow(dead_code)]
pub fn ease_out_expo(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x >= 1.0 {
        1.0
    } else {
        1.0 - 2.0_f32.powf(-10.0 * x)
    }
}

/// Smooth `OutCubic` easing curve (`0.0..=1.0`).
#[allow(dead_code)]
pub fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

/// Computes normalized equalizer bar heights (`0.22..=0.98`) driven by playback phase angle.
///
/// Shares the media disc rotation phase so bars animate smoothly with zero extra timers.
pub fn equalizer_bars_for_phase(phase_deg: f32, playing: bool) -> [f32; 3] {
    if !playing {
        return [0.25, 0.35, 0.22];
    }
    let rad = phase_deg.to_radians();
    let b0 = 0.56 + 0.34 * (rad * 2.4).sin().abs();
    let b1 = 0.62 + 0.36 * (rad * 3.1 + 1.1).sin().abs();
    let b2 = 0.48 + 0.38 * (rad * 2.0 + 2.3).sin().abs();
    [
        b0.clamp(0.25, 0.98),
        b1.clamp(0.25, 0.98),
        b2.clamp(0.25, 0.98),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_mode_scales_durations_consistently() {
        assert_eq!(MotionMode::Expressive.scaled_ms(200), 200);
        assert_eq!(MotionMode::Crisp.scaled_ms(200), 124);
        assert_eq!(MotionMode::Crisp.scaled_ms(10), 30);
        assert_eq!(MotionMode::Reduced.scaled_ms(200), 0);
    }

    #[test]
    fn motion_mode_cycles_all_states() {
        let m = MotionMode::Expressive;
        assert_eq!(m.next(), MotionMode::Crisp);
        assert_eq!(m.next().next(), MotionMode::Reduced);
        assert_eq!(m.next().next().next(), MotionMode::Expressive);
    }

    #[test]
    fn resolve_motion_mode_honors_os_disable() {
        assert_eq!(
            resolve_motion_mode(MotionPref::Expressive, false),
            MotionMode::Reduced
        );
        assert_eq!(
            resolve_motion_mode(MotionPref::Crisp, true),
            MotionMode::Crisp
        );
        assert_eq!(
            resolve_motion_mode(MotionPref::Reduced, true),
            MotionMode::Reduced
        );
    }

    #[test]
    fn easing_curves_and_equalizer_bounds() {
        assert_eq!(ease_out_expo(0.0), 0.0);
        assert_eq!(ease_out_expo(1.0), 1.0);
        assert!(ease_out_expo(0.25) > 0.75);
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(equalizer_bars_for_phase(42.0, false), [0.25, 0.35, 0.22]);
        let p0 = equalizer_bars_for_phase(0.0, true);
        let p1 = equalizer_bars_for_phase(55.0, true);
        assert_ne!(p0, p1);
        for v in p0.into_iter().chain(p1) {
            assert!((0.25..=0.98).contains(&v));
        }
    }
}
