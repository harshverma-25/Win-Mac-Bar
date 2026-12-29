//! `timer` widget: countdown & Pomodoro timer using sleep-inclusive monotonic deadlines (`GetTickCount64`).

/// Returns monotonic uptime in milliseconds (includes sleep/hibernate on Windows).
pub fn monotonic_now_ms() -> u64 {
    use windows::Win32::System::SystemInformation::GetTickCount64;
    unsafe { GetTickCount64() }
}

/// Built-in timer presets matching WinBar v2.
pub const TIMER_PRESETS_SEC: &[(&str, u64)] = &[
    ("5m", 5 * 60),
    ("15m", 15 * 60),
    ("25m", 25 * 60),
    ("45m", 45 * 60),
];

/// Pomodoro phase category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimerPhase {
    #[default]
    Focus,
    ShortBreak,
    LongBreak,
}

impl TimerPhase {
    pub fn default_seconds(self) -> u64 {
        match self {
            Self::Focus => 25 * 60,
            Self::ShortBreak => 5 * 60,
            Self::LongBreak => 15 * 60,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Focus => "Focus",
            Self::ShortBreak => "Short",
            Self::LongBreak => "Long",
        }
    }

    pub fn tab_index(self) -> f32 {
        match self {
            Self::Focus => 0.0,
            Self::ShortBreak => 1.0,
            Self::LongBreak => 2.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerStatus {
    Idle,
    Running,
    Paused,
    Expired,
}

#[derive(Debug, Clone)]
pub struct TimerState {
    pub phase: TimerPhase,
    pub total_ms: u64,
    deadline_ms: Option<u64>,
    paused_remaining_ms: u64,
    pub status: TimerStatus,
    pub completed_sessions: u8,
}

impl Default for TimerState {
    fn default() -> Self {
        Self::new_seconds(25 * 60)
    }
}

impl TimerState {
    pub fn new_seconds(seconds: u64) -> Self {
        let total = seconds.max(1) * 1000;
        Self {
            phase: TimerPhase::Focus,
            total_ms: total,
            deadline_ms: None,
            paused_remaining_ms: total,
            status: TimerStatus::Idle,
            completed_sessions: 0,
        }
    }

    pub fn set_phase(&mut self, phase: TimerPhase) {
        self.phase = phase;
        self.total_ms = phase.default_seconds() * 1000;
        self.deadline_ms = None;
        self.paused_remaining_ms = self.total_ms;
        self.status = TimerStatus::Idle;
    }

    /// Adjusts total/remaining time by `delta_sec` (e.g. `-60` or `+60`), clamped to `1m..=180m`.
    pub fn adjust_seconds(&mut self, delta_sec: i64, now_ms: u64) {
        let delta_ms = delta_sec * 1000;
        let max_ms = 180 * 60 * 1000i64;
        let min_ms = 60 * 1000i64;
        match self.status {
            TimerStatus::Running => {
                let rem = self.remaining_ms(now_ms) as i64;
                let next_rem = (rem + delta_ms).clamp(min_ms, max_ms) as u64;
                self.deadline_ms = Some(now_ms.saturating_add(next_rem));
                self.paused_remaining_ms = next_rem;
                if next_rem > self.total_ms {
                    self.total_ms = next_rem;
                }
            }
            TimerStatus::Paused => {
                let next_rem =
                    (self.paused_remaining_ms as i64 + delta_ms).clamp(min_ms, max_ms) as u64;
                self.paused_remaining_ms = next_rem;
                if next_rem > self.total_ms {
                    self.total_ms = next_rem;
                }
            }
            TimerStatus::Idle | TimerStatus::Expired => {
                let next = (self.total_ms as i64 + delta_ms).clamp(min_ms, max_ms) as u64;
                self.total_ms = next;
                self.paused_remaining_ms = next;
                self.status = TimerStatus::Idle;
            }
        }
    }

    pub fn start(&mut self, now_ms: u64) {
        let rem = match self.status {
            TimerStatus::Paused => self.paused_remaining_ms,
            TimerStatus::Idle | TimerStatus::Expired => self.total_ms,
            TimerStatus::Running => return,
        };
        if rem == 0 {
            self.status = TimerStatus::Expired;
            return;
        }
        self.deadline_ms = Some(now_ms.saturating_add(rem));
        self.paused_remaining_ms = rem;
        self.status = TimerStatus::Running;
    }

    pub fn pause(&mut self, now_ms: u64) {
        if self.status != TimerStatus::Running {
            return;
        }
        self.paused_remaining_ms = self.remaining_ms(now_ms);
        self.deadline_ms = None;
        self.status = if self.paused_remaining_ms == 0 {
            TimerStatus::Expired
        } else {
            TimerStatus::Paused
        };
    }

    pub fn reset(&mut self) {
        self.deadline_ms = None;
        self.paused_remaining_ms = self.total_ms;
        self.status = TimerStatus::Idle;
    }

    /// Returns remaining milliseconds; transitions to `Expired` when deadline passes.
    /// Increments `completed_sessions` once when a `Focus` timer expires.
    pub fn remaining_ms(&mut self, now_ms: u64) -> u64 {
        match (self.status, self.deadline_ms) {
            (TimerStatus::Running, Some(dl)) => {
                if now_ms >= dl {
                    self.status = TimerStatus::Expired;
                    self.deadline_ms = None;
                    self.paused_remaining_ms = 0;
                    if self.phase == TimerPhase::Focus {
                        self.completed_sessions = self.completed_sessions.saturating_add(1).min(4);
                    }
                    0
                } else {
                    dl - now_ms
                }
            }
            (TimerStatus::Paused | TimerStatus::Idle, _) => self.paused_remaining_ms,
            (TimerStatus::Expired, _) => 0,
            _ => 0,
        }
    }

    /// Smooth remaining progress ratio (`1.0` full → `0.0` expired).
    pub fn progress_ratio(&mut self, now_ms: u64) -> f32 {
        if self.total_ms == 0 {
            return 0.0;
        }
        (self.remaining_ms(now_ms) as f64 / self.total_ms as f64).clamp(0.0, 1.0) as f32
    }

    pub fn formatted_remaining(&mut self, now_ms: u64) -> String {
        let secs = self.remaining_ms(now_ms).div_ceil(1000);
        let m = secs / 60;
        let s = secs % 60;
        format!("{m:02}:{s:02}")
    }

    pub fn status_label(&self) -> &'static str {
        match self.status {
            TimerStatus::Idle => "Ready",
            TimerStatus::Running => match self.phase {
                TimerPhase::Focus => "Focusing",
                TimerPhase::ShortBreak | TimerPhase::LongBreak => "Break",
            },
            TimerStatus::Paused => "Paused",
            TimerStatus::Expired => "Done!",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadline_timer_does_not_drift_and_handles_pause_resume_expiry() {
        let mut t = TimerState::new_seconds(10);
        t.start(1_000);
        assert_eq!(t.remaining_ms(4_500), 6_500);
        assert!((t.progress_ratio(4_500) - 0.65).abs() < 0.01);
        t.pause(4_500);
        assert_eq!(t.status, TimerStatus::Paused);
        // Time advances while paused (does not subtract).
        assert_eq!(t.remaining_ms(20_000), 6_500);
        t.start(20_000);
        // Sleep-inclusive deadline expires immediately once now >= deadline.
        assert_eq!(t.remaining_ms(27_000), 0);
        assert_eq!(t.status, TimerStatus::Expired);
        assert_eq!(t.completed_sessions, 1);
        assert_eq!(t.status_label(), "Done!");
        t.reset();
        assert_eq!(t.status, TimerStatus::Idle);
        assert_eq!(t.status_label(), "Ready");
        assert_eq!(t.formatted_remaining(0), "00:10");
    }

    #[test]
    fn phases_and_adjust_seconds_clamp_properly() {
        let mut t = TimerState::default();
        t.set_phase(TimerPhase::ShortBreak);
        assert_eq!(t.total_ms, 5 * 60 * 1000);
        t.adjust_seconds(60, 0);
        assert_eq!(t.total_ms, 6 * 60 * 1000);
        t.adjust_seconds(-600, 0);
        assert_eq!(t.total_ms, 60 * 1000);
    }
}
