//! Thread-scoped COM/WinRT apartment guard guaranteeing balanced init/uninit.

use std::thread::ThreadId;

use windows::Win32::System::WinRT::{
    RO_INIT_MULTITHREADED, RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize,
};

use crate::error::{RPC_E_CHANGED_MODE, Result, WinBarError, format_hresult};

/// RAII guard for a WinRT single-threaded apartment (`RO_INIT_SINGLETHREADED`).
///
/// Must be dropped on the exact thread that created it.
pub struct ApartmentGuard {
    owner_thread: ThreadId,
    should_uninit: bool,
}

impl ApartmentGuard {
    /// Initializes WinRT STA on the current thread.
    ///
    /// If the thread already belongs to another apartment (`RPC_E_CHANGED_MODE`),
    /// logs a warning and returns a non-owning guard so callers never uninitialize
    /// an apartment they do not own.
    pub fn init_sta(context: &'static str) -> Result<Self> {
        let owner_thread = std::thread::current().id();
        // SAFETY: `RoInitialize` initializes WinRT/COM for the calling thread only.
        let res = unsafe { RoInitialize(RO_INIT_SINGLETHREADED) };
        match res {
            Ok(()) => {
                tracing::info!(context, "WinRT STA apartment initialized");
                Ok(Self {
                    owner_thread,
                    should_uninit: true,
                })
            }
            Err(err) => {
                let hr = err.code().0;
                if (hr as u32) == RPC_E_CHANGED_MODE {
                    tracing::warn!(
                        context,
                        hresult = %format_hresult(hr),
                        "Thread apartment already initialized in different mode"
                    );
                    Ok(Self {
                        owner_thread,
                        should_uninit: false,
                    })
                } else {
                    Err(WinBarError::ComInit {
                        hresult: hr,
                        context,
                    })
                }
            }
        }
    }

    /// Initializes WinRT MTA on the current thread (ideal for SMTC / async WinRT brokers).
    pub fn init_mta(context: &'static str) -> Result<Self> {
        let owner_thread = std::thread::current().id();
        // SAFETY: `RoInitialize` initializes WinRT/COM for the calling thread only.
        let res = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        match res {
            Ok(()) => {
                tracing::info!(context, "WinRT MTA apartment initialized");
                Ok(Self {
                    owner_thread,
                    should_uninit: true,
                })
            }
            Err(err) => {
                let hr = err.code().0;
                if (hr as u32) == RPC_E_CHANGED_MODE {
                    tracing::warn!(
                        context,
                        hresult = %format_hresult(hr),
                        "Thread apartment already initialized in different mode"
                    );
                    Ok(Self {
                        owner_thread,
                        should_uninit: false,
                    })
                } else {
                    Err(WinBarError::ComInit {
                        hresult: hr,
                        context,
                    })
                }
            }
        }
    }

    /// Asserts that apartment-bound work runs on the owning thread.
    pub fn is_on_owner_thread(&self) -> bool {
        std::thread::current().id() == self.owner_thread
    }
}

impl Drop for ApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            debug_assert!(
                self.is_on_owner_thread(),
                "ApartmentGuard dropped from non-owning thread"
            );
            // SAFETY: Balanced with successful `RoInitialize` on this thread.
            unsafe {
                RoUninitialize();
            }
        }
    }
}
