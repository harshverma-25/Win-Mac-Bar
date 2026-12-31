//! Shared service outcome contract and app data folder constant.

/// Isolated developer/installed data directory name (avoids colliding with v2 `.winbar`).
pub const DEV_DATA_DIR_NAME: &str = ".winbar-v3-dev";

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

/// Polls a WinRT `IAsyncOperation` with a bounded timeout, returning `ServiceOutcome` errors.
#[macro_export]
macro_rules! await_winrt_op {
    ($op:expr, $timeout:expr) => {{
        let op = &$op;
        let deadline = std::time::Instant::now() + $timeout;
        loop {
            match op.Status() {
                Ok(st) if st.0 == 0 => {
                    if std::time::Instant::now() >= deadline {
                        let _ = op.Cancel();
                        break Err($crate::service::ServiceOutcome::<()>::Timeout);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(12));
                }
                Ok(st) if st.0 == 2 => {
                    break Err($crate::service::ServiceOutcome::<()>::Cancelled);
                }
                Ok(_) => {
                    break op.GetResults().map_err(|err| {
                        $crate::service::ServiceOutcome::<()>::Failure {
                            code: Some(err.code().0),
                            message: format!(
                                "WinRT async failed ({})",
                                $crate::error::format_hresult(err.code().0)
                            ),
                        }
                    });
                }
                Err(err) => {
                    break Err($crate::service::ServiceOutcome::<()>::Failure {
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
