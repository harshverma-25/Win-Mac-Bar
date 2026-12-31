//! Explicit error types and COM HRESULT diagnostic helpers for WinBar 3.0.

use std::fmt;

/// COM HRESULT indicating the thread apartment is already initialized in another mode.
pub const RPC_E_CHANGED_MODE: u32 = 0x8001_0106;

/// COM HRESULT indicating an apartment-bound proxy was called from the wrong thread.
pub const RPC_E_WRONG_THREAD: u32 = 0x8001_010E;

/// Formats a Windows HRESULT with canonical COM threading names when recognized.
pub fn format_hresult(raw_hr: i32) -> String {
    let code = raw_hr as u32;
    match code {
        RPC_E_CHANGED_MODE => format!("RPC_E_CHANGED_MODE (0x{code:08X})"),
        RPC_E_WRONG_THREAD => format!("RPC_E_WRONG_THREAD (0x{code:08X})"),
        _ => format!("0x{code:08X}"),
    }
}

/// Top-level error type for the WinBar native foundation.
#[derive(Debug)]
pub enum WinBarError {
    /// Failed to initialize COM/WinRT apartment on the owning thread.
    ComInit { hresult: i32, context: &'static str },
    /// Failed to initialize WinRT DispatcherQueue or message loop.
    DispatcherQueue { hresult: i32 },
    /// Failed to create or acquire a native Win32 handle or mutex.
    NativeHandle {
        operation: &'static str,
        win_error: u32,
    },
    /// Failed to register class or create a Win32 window.
    Window {
        operation: &'static str,
        win_error: u32,
    },
    /// Filesystem/logging I/O error.
    Io(std::io::Error),
}

impl fmt::Display for WinBarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ComInit { hresult, context } => {
                write!(
                    f,
                    "COM init failed ({context}): {}",
                    format_hresult(*hresult)
                )
            }
            Self::DispatcherQueue { hresult } => {
                write!(
                    f,
                    "DispatcherQueue init failed: {}",
                    format_hresult(*hresult)
                )
            }
            Self::NativeHandle {
                operation,
                win_error,
            } => write!(f, "Native handle error in {operation}: win_err={win_error}"),
            Self::Window {
                operation,
                win_error,
            } => write!(f, "Window error in {operation}: win_err={win_error}"),
            Self::Io(err) => write!(f, "I/O error: {err}"),
        }
    }
}

impl std::error::Error for WinBarError {}

impl From<std::io::Error> for WinBarError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

pub type Result<T> = std::result::Result<T, WinBarError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_hresult_distinguishes_wrong_thread_and_changed_mode() {
        let wrong = format_hresult(RPC_E_WRONG_THREAD as i32);
        let changed = format_hresult(RPC_E_CHANGED_MODE as i32);
        assert!(wrong.contains("RPC_E_WRONG_THREAD"));
        assert!(wrong.contains("0x8001010E"));
        assert!(changed.contains("RPC_E_CHANGED_MODE"));
        assert!(changed.contains("0x80010106"));
        assert_ne!(wrong, changed);
    }

    #[test]
    fn format_hresult_formats_unknown_codes_as_hex() {
        assert_eq!(format_hresult(0x8000_4005u32 as i32), "0x80004005");
    }
}
