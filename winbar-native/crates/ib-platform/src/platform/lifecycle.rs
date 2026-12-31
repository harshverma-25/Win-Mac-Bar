//! RAII wrappers for single-instance mutex and WinRT DispatcherQueueController.

use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::core::HSTRING;

use crate::error::{Result, WinBarError};

/// Owns a named Win32 single-instance mutex; releases handle on drop.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl SingleInstanceGuard {
    /// Attempts to acquire `name`. Returns `Ok(None)` if another instance already holds it.
    pub fn acquire(name: &str) -> Result<Option<Self>> {
        let wide = HSTRING::from(name);
        // SAFETY: Valid null-terminated wide string; caller owns returned handle.
        let handle = unsafe { CreateMutexW(None, false, &wide) }.map_err(|err| {
            WinBarError::NativeHandle {
                operation: "CreateMutexW",
                win_error: err.code().0 as u32,
            }
        })?;
        // SAFETY: Immediately reading last error after CreateMutexW on same thread.
        let last_err = unsafe { GetLastError() };
        if last_err == ERROR_ALREADY_EXISTS {
            // SAFETY: Close duplicate mutex handle before returning.
            unsafe {
                let _ = CloseHandle(handle);
            }
            return Ok(None);
        }
        Ok(Some(Self { handle }))
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: `self.handle` is uniquely owned by this guard.
            unsafe {
                let _ = CloseHandle(self.handle);
            }
            self.handle = HANDLE::default();
        }
    }
}

/// Owns the WinRT `DispatcherQueueController` bound to the UI thread.
pub struct DispatcherQueueGuard {
    _controller: DispatcherQueueController,
}

impl DispatcherQueueGuard {
    /// Creates a `DispatcherQueue` on the current thread (COM already initialized by `ApartmentGuard`).
    pub fn create_on_current_thread() -> Result<Self> {
        let options = DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        // SAFETY: Options struct is fully initialized with accurate `dwSize`.
        let controller = unsafe { CreateDispatcherQueueController(options) }.map_err(|err| {
            WinBarError::DispatcherQueue {
                hresult: err.code().0,
            }
        })?;
        tracing::info!("WinRT DispatcherQueue initialized on UI thread");
        Ok(Self {
            _controller: controller,
        })
    }
}
