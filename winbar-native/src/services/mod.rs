//! Native Windows service layer with explicit result states and stale-request protection.
#![allow(dead_code)]

pub mod active_app;
pub mod audio;
pub mod battery;
pub mod brightness;
pub mod executor;
pub mod perf_counters;
pub mod privacy;
pub mod radio;
pub mod stats;
pub mod system_actions;
pub mod theme_probe;
pub mod wifi;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Explicit service outcome contract matching WinBar 3.0 architectural invariants.
///
/// Never represent an unverified or unsupported operation as `Success`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceOutcome<T> {
    Supported,
    Unavailable(String),
    Pending,
    Success(T),
    Cancelled,
    Timeout,
    PermissionDenied(String),
    Failure { code: Option<i32>, message: String },
    Stale,
}

impl<T> ServiceOutcome<T> {
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Success(_))
    }

    pub fn ok_ref(&self) -> Option<&T> {
        match self {
            Self::Success(v) => Some(v),
            _ => None,
        }
    }

    pub fn status_label(&self) -> &'static str {
        match self {
            Self::Supported => "supported",
            Self::Unavailable(_) => "unavailable",
            Self::Pending => "pending",
            Self::Success(_) => "ok",
            Self::Cancelled => "cancelled",
            Self::Timeout => "timeout",
            Self::PermissionDenied(_) => "permission_denied",
            Self::Failure { .. } => "failure",
            Self::Stale => "stale",
        }
    }

    /// Returns an actionable user-facing error message (never raw snake_case status codes).
    pub fn user_message(&self) -> String {
        match self {
            Self::Unavailable(msg) if !msg.trim().is_empty() => msg.clone(),
            Self::Unavailable(_) => "Service unavailable.".to_owned(),
            Self::PermissionDenied(msg) if !msg.trim().is_empty() => msg.clone(),
            Self::PermissionDenied(_) => "Permission denied by Windows.".to_owned(),
            Self::Failure { message, .. } if !message.trim().is_empty() => message.clone(),
            Self::Failure { .. } => "Operation failed.".to_owned(),
            Self::Timeout => "Operation timed out.".to_owned(),
            Self::Cancelled => "Operation cancelled.".to_owned(),
            Self::Stale => "Result superseded by a newer request.".to_owned(),
            Self::Pending => "Loading…".to_owned(),
            Self::Supported => "Supported.".to_owned(),
            Self::Success(_) => "OK".to_owned(),
        }
    }
}

/// Monotonic request ID & cooperative cancellation guard rejecting stale async completions.
#[derive(Debug, Default)]
pub struct RequestTracker {
    seq: AtomicU64,
    cancelled: AtomicBool,
}

impl RequestTracker {
    pub fn begin(&self) -> u64 {
        self.cancelled.store(false, Ordering::Release);
        self.seq.fetch_add(1, Ordering::AcqRel).wrapping_add(1)
    }

    pub fn cancel_all(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.seq.fetch_add(1, Ordering::AcqRel);
    }

    pub fn is_fresh(&self, token: u64) -> bool {
        !self.cancelled.load(Ordering::Acquire) && self.seq.load(Ordering::Acquire) == token
    }
}

/// Converts a raw service result into `Stale` if the tracker moved on while work ran.
pub fn guard_stale<T>(
    tracker: &RequestTracker,
    token: u64,
    outcome: ServiceOutcome<T>,
) -> ServiceOutcome<T> {
    if tracker.is_fresh(token) {
        outcome
    } else {
        ServiceOutcome::Stale
    }
}

/// Runs a read-only probe across all native Windows services (zero live mutations, no SSIDs/secrets).
pub fn run_readonly_probe() {
    let bat = battery::query_battery();
    tracing::info!(status = bat.status_label(), detail = ?bat.ok_ref(), "probe:battery");

    let mut cpu_sampler = stats::CpuSampler::default();
    let st = stats::query_system_stats(&mut cpu_sampler, "C:\\");
    tracing::info!(status = st.status_label(), detail = ?st.ok_ref(), "probe:stats");

    let fg = active_app::query_active_app();
    tracing::info!(status = fg.status_label(), detail = ?fg.ok_ref().map(|a| &a.app_name), "probe:active_app");

    let priv_st = privacy::query_privacy_indicators();
    tracing::info!(status = priv_st.status_label(), detail = ?priv_st.ok_ref(), "probe:privacy");

    let th = theme_probe::query_system_theme();
    tracing::info!(status = th.status_label(), detail = ?th.ok_ref(), "probe:theme");

    let wf = wifi::query_wifi_snapshot();
    // Redact SSID from logs for privacy!
    tracing::info!(
        status = wf.status_label(),
        connected = wf.ok_ref().map(|w| w.connected).unwrap_or(false),
        signal = wf.ok_ref().map(|w| w.signal).unwrap_or(0),
        network_count = wf.ok_ref().map(|w| w.available_count).unwrap_or(0),
        "probe:wifi"
    );

    let rd = radio::query_bluetooth_radio_state();
    tracing::info!(status = rd.status_label(), detail = ?rd.ok_ref(), "probe:bt_radio");

    let au = audio::query_master_audio();
    tracing::info!(status = au.status_label(), detail = ?au.ok_ref(), "probe:audio");

    let mut br = brightness::BrightnessWorker::new();
    let br_res = br.get();
    tracing::info!(status = br_res.status_label(), outcome = ?br_res, "probe:brightness");
    br.shutdown();

    let md = crate::media::smtc::query_smtc_snapshot();
    // Redact track title/artist from logs for privacy!
    tracing::info!(
        status = md.status_label(),
        has_session = md.ok_ref().map(|m| m.has_session).unwrap_or(false),
        is_playing = md.ok_ref().map(|m| m.is_playing).unwrap_or(false),
        app = md.ok_ref().map(|m| m.app_name.as_str()).unwrap_or(""),
        session_count = md.ok_ref().map(|m| m.sessions.len()).unwrap_or(0),
        duration_sec = md
            .ok_ref()
            .map(|m| m.duration_sec.round() as u64)
            .unwrap_or(0),
        has_art = md.ok_ref().map(|m| m.has_art).unwrap_or(false),
        "probe:smtc"
    );
}

/// Shared cancellation handle wrapper for future async services.
pub type CancelFlag = Arc<AtomicBool>;

/// Waits for a WinRT `IAsyncOperation<T>` with a bounded timeout, cancelling it on expiry.
///
/// Avoids unbounded `.join()` stalls on hung Bluetooth/radio/SMTC calls without spawning extra threads.
#[macro_export]
macro_rules! await_winrt_op {
    ($op:expr, $timeout:expr) => {{
        let op = &$op;
        let deadline = std::time::Instant::now() + $timeout;
        loop {
            match op.Status() {
                // AsyncStatus::Started == 0
                Ok(st) if st.0 == 0 => {
                    if std::time::Instant::now() >= deadline {
                        let _ = op.Cancel();
                        break Err($crate::services::ServiceOutcome::<()>::Timeout);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(12));
                }
                // AsyncStatus::Canceled == 2
                Ok(st) if st.0 == 2 => {
                    break Err($crate::services::ServiceOutcome::<()>::Cancelled);
                }
                // AsyncStatus::Completed == 1 or Error == 3
                Ok(_) => {
                    break op.GetResults().map_err(|err| {
                        $crate::services::ServiceOutcome::<()>::Failure {
                            code: Some(err.code().0),
                            message: format!(
                                "WinRT async failed ({})",
                                $crate::error::format_hresult(err.code().0)
                            ),
                        }
                    });
                }
                Err(err) => {
                    break Err($crate::services::ServiceOutcome::<()>::Failure {
                        code: Some(err.code().0),
                        message: format!(
                            "WinRT status failed ({})",
                            $crate::error::format_hresult(err.code().0)
                        ),
                    });
                }
            }
        }
    }};
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_tracker_rejects_stale_and_cancelled_results() {
        let rt = RequestTracker::default();
        let t1 = rt.begin();
        assert!(rt.is_fresh(t1));
        let t2 = rt.begin();
        assert!(!rt.is_fresh(t1));
        assert!(rt.is_fresh(t2));
        assert_eq!(
            guard_stale(&rt, t1, ServiceOutcome::Success(42)),
            ServiceOutcome::Stale
        );
        assert_eq!(
            guard_stale(&rt, t2, ServiceOutcome::Success(42)),
            ServiceOutcome::Success(42)
        );
        rt.cancel_all();
        assert_eq!(
            guard_stale(&rt, t2, ServiceOutcome::Success(42)),
            ServiceOutcome::Stale
        );
    }

    #[test]
    fn user_message_returns_actionable_text() {
        let denied: ServiceOutcome<()> =
            ServiceOutcome::PermissionDenied("Enable Wi-Fi access in Settings.".to_owned());
        assert_eq!(denied.user_message(), "Enable Wi-Fi access in Settings.");
        let fail: ServiceOutcome<()> = ServiceOutcome::Failure {
            code: Some(-2147024891),
            message: "Access denied by Windows.".to_owned(),
        };
        assert_eq!(fail.user_message(), "Access denied by Windows.");
        let to: ServiceOutcome<()> = ServiceOutcome::Timeout;
        assert_eq!(to.user_message(), "Operation timed out.");
    }
}
