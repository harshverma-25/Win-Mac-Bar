//! Dedicated STA COM worker owning WMI monitor brightness (eliminates `RPC_E_WRONG_THREAD`).
//!
//! Direct port of the v2.0.3 fix (`0x8001010E` root cause): all COM proxies stay pinned to
//! one single lazy daemon worker thread with coalesced `set()` requests and bounded timeouts.

use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Variant::{
    VARIANT, VT_BSTR, VT_I2, VT_I4, VT_UI1, VT_UI2, VT_UI4, VariantClear,
};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator,
};
use windows::core::BSTR;

use crate::error::format_hresult;
use crate::platform::com::ApartmentGuard;
use crate::services::ServiceOutcome;

type GetWaiter = (Arc<(Mutex<Option<ServiceOutcome<u8>>>, Condvar)>,);

/// Optional callback invoked on the WMI worker thread when a queued write completes.
pub type BrightnessWriteCallback = Arc<dyn Fn(ServiceOutcome<u8>) + Send + Sync + 'static>;

struct WorkerShared {
    stopped: bool,
    done: bool,
    pending_set: Option<u8>,
    get_waiters: Vec<GetWaiter>,
    on_write_done: Option<BrightnessWriteCallback>,
}

/// Thread-safe handle to a single dedicated STA WMI brightness worker thread.
pub struct BrightnessWorker {
    shared: Arc<(Mutex<WorkerShared>, Condvar)>,
    thread: Option<JoinHandle<()>>,
    timeout: Duration,
}

impl Default for BrightnessWorker {
    fn default() -> Self {
        Self::new()
    }
}

impl BrightnessWorker {
    pub fn new() -> Self {
        let shared = Arc::new((
            Mutex::new(WorkerShared {
                stopped: false,
                done: false,
                pending_set: None,
                get_waiters: Vec::new(),
                on_write_done: None,
            }),
            Condvar::new(),
        ));
        let shared_bg = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("winbar-v3-wmi-brightness".to_owned())
            .spawn(move || run_worker(shared_bg))
            .ok();
        Self {
            shared,
            thread,
            timeout: Duration::from_millis(2500),
        }
    }

    /// Reads current brightness (`0..=100`) on the owning STA worker with bounded timeout.
    pub fn get(&self) -> ServiceOutcome<u8> {
        let reply = Arc::new((Mutex::new(None), Condvar::new()));
        {
            let (lock, cv) = &*self.shared;
            let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
            if st.stopped {
                return ServiceOutcome::Cancelled;
            }
            st.get_waiters.push((Arc::clone(&reply),));
            cv.notify_one();
        }
        let (rlock, rcv) = &*reply;
        let guard = rlock.lock().unwrap_or_else(|p| p.into_inner());
        let (guard, _to) = rcv
            .wait_timeout_while(guard, self.timeout, |opt| opt.is_none())
            .unwrap_or_else(|p| p.into_inner());
        guard.clone().unwrap_or(ServiceOutcome::Timeout)
    }

    /// Registers a callback delivering verified brightness readback/errors after writes.
    pub fn set_write_callback(&self, cb: BrightnessWriteCallback) {
        let (lock, _) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
        st.on_write_done = Some(cb);
    }

    /// Queues a coalesced brightness write (latest value wins; never executed in automated tests).
    pub fn queue_set(&self, percent: u8) {
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
        if !st.stopped {
            st.pending_set = Some(percent.min(100));
            cv.notify_one();
        }
    }

    /// Stops the owning worker with a bounded wait so shutdown never hangs on `WBEM_INFINITE`.
    pub fn shutdown(&mut self) {
        let handle = self.thread.take();
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
        st.stopped = true;
        st.get_waiters.clear();
        cv.notify_all();
        if handle.is_none() {
            return;
        }
        let (st, timed_out) = cv
            .wait_timeout_while(st, Duration::from_millis(400), |s| !s.done)
            .unwrap_or_else(|p| p.into_inner());
        let finished = st.done;
        drop(st);
        if finished && let Some(h) = handle {
            let _ = h.join();
        } else if timed_out.timed_out() {
            tracing::warn!("WMI brightness worker did not stop within 400 ms; detaching");
            drop(handle);
        }
    }
}

impl Drop for BrightnessWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct DoneGuard(Arc<(Mutex<WorkerShared>, Condvar)>);
impl Drop for DoneGuard {
    fn drop(&mut self) {
        let (lock, cv) = &*self.0;
        let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
        st.done = true;
        cv.notify_all();
    }
}

fn run_worker(shared: Arc<(Mutex<WorkerShared>, Condvar)>) {
    let _done = DoneGuard(Arc::clone(&shared));
    let _apt = match ApartmentGuard::init_sta("wmi-brightness") {
        Ok(g) => g,
        Err(err) => {
            tracing::warn!(error = %err, "WMI brightness worker apartment init failed");
            return;
        }
    };
    let mut svc: Option<IWbemServices> = None;

    loop {
        let (pending_set, waiters, cb) = {
            let (lock, cv) = &*shared;
            let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
            while !st.stopped && st.pending_set.is_none() && st.get_waiters.is_empty() {
                st = cv.wait(st).unwrap_or_else(|p| p.into_inner());
            }
            if st.stopped && st.pending_set.is_none() && st.get_waiters.is_empty() {
                return;
            }
            (
                st.pending_set.take(),
                std::mem::take(&mut st.get_waiters),
                st.on_write_done.clone(),
            )
        };

        if let Some(val) = pending_set {
            let outcome = set_wmi_brightness(&mut svc, val);
            if !outcome.is_ok() {
                tracing::warn!(target_pct = val, status = outcome.status_label(), msg = %outcome.user_message(), "WMI brightness set failed");
            }
            if let Some(callback) = cb {
                callback(outcome);
            }
        }

        if !waiters.is_empty() {
            let outcome = query_wmi_brightness(&mut svc);
            for (reply,) in waiters {
                let (rlock, rcv) = &*reply;
                *rlock.lock().unwrap_or_else(|p| p.into_inner()) = Some(outcome.clone());
                rcv.notify_one();
            }
        }
    }
}

fn ensure_wmi_service(
    svc_slot: &mut Option<IWbemServices>,
) -> std::result::Result<(), ServiceOutcome<u8>> {
    if svc_slot.is_some() {
        return Ok(());
    }
    let locator: IWbemLocator =
        match unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) } {
            Ok(l) => l,
            Err(err) => {
                return Err(ServiceOutcome::Failure {
                    code: Some(err.code().0),
                    message: format!("WbemLocator failed: {}", format_hresult(err.code().0)),
                });
            }
        };
    let ns = BSTR::from(r"ROOT\WMI");
    match unsafe {
        locator.ConnectServer(
            &ns,
            &BSTR::new(),
            &BSTR::new(),
            &BSTR::new(),
            0,
            &BSTR::new(),
            None,
        )
    } {
        Ok(s) => {
            // Apply standard WMI proxy security blanket (`RPC_C_AUTHN_WINNT` = 10, `RPC_C_AUTHZ_NONE` = 0).
            if let Err(err) = unsafe {
                CoSetProxyBlanket(
                    &s,
                    10,
                    0,
                    None,
                    RPC_C_AUTHN_LEVEL_CALL,
                    RPC_C_IMP_LEVEL_IMPERSONATE,
                    None,
                    EOAC_NONE,
                )
            } {
                tracing::warn!(error = %err, "CoSetProxyBlanket warning on ROOT\\WMI");
            }
            *svc_slot = Some(s);
            Ok(())
        }
        Err(err) => Err(ServiceOutcome::Unavailable(format!(
            "WMI ROOT\\WMI unavailable: {}",
            format_hresult(err.code().0)
        ))),
    }
}

/// Fast `< 1 ms` `\\.\LCD` IOCTL panel brightness path (ported from `infinity-v4`),
/// eliminating WMI COM latency on laptop displays.
const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;
const IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS: u32 = 0x0023_049C;

fn ac_plugged() -> Option<bool> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    match s.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn panel_brightness_ioctl(set: Option<u8>) -> Option<u8> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    unsafe {
        let h = CreateFileW(
            windows::core::w!(r"\\.\LCD"),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
        .ok()?;
        let mut n = 0u32;
        let out = if let Some(pct) = set {
            let p = pct.min(100);
            let buf = [3u8, p, p];
            DeviceIoControl(
                h,
                IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
                Some(buf.as_ptr().cast()),
                3,
                None,
                0,
                Some(&mut n),
                None,
            )
            .ok()
            .map(|_| p)
        } else {
            let mut buf = [0u8; 3];
            DeviceIoControl(
                h,
                IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
                None,
                0,
                Some(buf.as_mut_ptr().cast()),
                3,
                Some(&mut n),
                None,
            )
            .ok()
            .filter(|_| n == 3)
            .map(|_| {
                let raw = match buf[0] {
                    1 => buf[1],
                    2 => buf[2],
                    _ if ac_plugged() == Some(false) => buf[2],
                    _ => buf[1],
                };
                raw.min(100)
            })
        };
        let _ = CloseHandle(h);
        out
    }
}

fn set_wmi_brightness(svc_slot: &mut Option<IWbemServices>, target: u8) -> ServiceOutcome<u8> {
    // Try instant `\\.\LCD` IOCTL first (< 1 ms, matches `infinity-v4`).
    if let Some(actual) = panel_brightness_ioctl(Some(target)) {
        return ServiceOutcome::Success(actual);
    }
    if let Err(e) = ensure_wmi_service(svc_slot) {
        return e;
    }
    let Some(svc) = svc_slot.as_ref() else {
        return ServiceOutcome::Unavailable("No WMI service".to_owned());
    };
    let lang = BSTR::from("WQL");
    let query = BSTR::from("SELECT __RELPATH FROM WmiMonitorBrightnessMethods");
    let enumerator = match unsafe {
        svc.ExecQuery(
            &lang,
            &query,
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    } {
        Ok(e) => e,
        Err(err) => {
            *svc_slot = None;
            return ServiceOutcome::Unavailable(format!(
                "WmiMonitorBrightnessMethods unsupported ({})",
                format_hresult(err.code().0)
            ));
        }
    };
    let mut objs = [None];
    let mut returned = 0u32;
    if unsafe { enumerator.Next(3000, &mut objs, &mut returned) }.is_err() || returned == 0 {
        return ServiceOutcome::Unavailable(
            "Display does not support brightness control".to_owned(),
        );
    }
    let Some(inst) = objs[0].as_ref() else {
        return ServiceOutcome::Unavailable(
            "Empty WmiMonitorBrightnessMethods instance".to_owned(),
        );
    };
    let mut rel_var = VARIANT::default();
    if unsafe { inst.Get(windows::core::w!("__RELPATH"), 0, &mut rel_var, None, None) }.is_err() {
        return ServiceOutcome::Failure {
            code: None,
            message: "Missing __RELPATH on WmiMonitorBrightnessMethods".to_owned(),
        };
    }
    let relpath_res = unsafe {
        let v = &rel_var.Anonymous.Anonymous;
        if v.vt == VT_BSTR {
            Some(BSTR::from(v.Anonymous.bstrVal.to_string()))
        } else {
            None
        }
    };
    unsafe {
        let _ = VariantClear(&mut rel_var);
    }
    let Some(relpath) = relpath_res else {
        return ServiceOutcome::Failure {
            code: None,
            message: "Unexpected __RELPATH VARIANT type".to_owned(),
        };
    };

    let class_name = BSTR::from("WmiMonitorBrightnessMethods");
    let mut class_obj: Option<IWbemClassObject> = None;
    if let Err(err) = unsafe {
        svc.GetObject(
            &class_name,
            Default::default(),
            None,
            Some(&mut class_obj),
            None,
        )
    } {
        *svc_slot = None;
        return ServiceOutcome::Failure {
            code: Some(err.code().0),
            message: format!("GetObject failed: {}", format_hresult(err.code().0)),
        };
    }
    let Some(class_obj) = class_obj else {
        return ServiceOutcome::Failure {
            code: None,
            message: "WmiMonitorBrightnessMethods class unavailable".to_owned(),
        };
    };
    let mut in_sig: Option<IWbemClassObject> = None;
    if let Err(err) = unsafe {
        class_obj.GetMethod(
            windows::core::w!("WmiSetBrightness"),
            0,
            &mut in_sig,
            std::ptr::null_mut(),
        )
    } {
        return ServiceOutcome::Failure {
            code: Some(err.code().0),
            message: format!(
                "GetMethod(WmiSetBrightness) failed: {}",
                format_hresult(err.code().0)
            ),
        };
    }
    let Some(in_sig) = in_sig else {
        return ServiceOutcome::Failure {
            code: None,
            message: "Missing WmiSetBrightness signature".to_owned(),
        };
    };
    let in_params = match unsafe { in_sig.SpawnInstance(0) } {
        Ok(p) => p,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("SpawnInstance failed: {}", format_hresult(err.code().0)),
            };
        }
    };

    let clamped = target.min(100);
    let mut v_timeout = VARIANT::default();
    let mut v_bright = VARIANT::default();
    unsafe {
        let vt = &mut v_timeout.Anonymous.Anonymous;
        vt.vt = VT_UI4;
        vt.Anonymous.ulVal = 1;
        let vb = &mut v_bright.Anonymous.Anonymous;
        vb.vt = VT_UI1;
        vb.Anonymous.bVal = clamped;
    }
    let put_t = unsafe { in_params.Put(windows::core::w!("Timeout"), 0, &v_timeout, 0) };
    let put_b = unsafe { in_params.Put(windows::core::w!("Brightness"), 0, &v_bright, 0) };
    if let Err(err) = put_t.and(put_b) {
        return ServiceOutcome::Failure {
            code: Some(err.code().0),
            message: format!(
                "WmiSetBrightness param error: {}",
                format_hresult(err.code().0)
            ),
        };
    }
    let method_name = BSTR::from("WmiSetBrightness");
    if let Err(err) = unsafe {
        svc.ExecMethod(
            &relpath,
            &method_name,
            Default::default(),
            None,
            &in_params,
            None,
            None,
        )
    } {
        *svc_slot = None;
        return ServiceOutcome::Failure {
            code: Some(err.code().0),
            message: format!("WmiSetBrightness failed: {}", format_hresult(err.code().0)),
        };
    }
    // Verify actual backlight state via readback.
    query_wmi_brightness(svc_slot)
}

fn query_wmi_brightness(svc_slot: &mut Option<IWbemServices>) -> ServiceOutcome<u8> {
    // Try instant `\\.\LCD` IOCTL first (< 1 ms, matches `infinity-v4`).
    if let Some(actual) = panel_brightness_ioctl(None) {
        return ServiceOutcome::Success(actual);
    }
    if let Err(e) = ensure_wmi_service(svc_slot) {
        return e;
    }
    let Some(svc) = svc_slot.as_ref() else {
        return ServiceOutcome::Unavailable("No WMI service".to_owned());
    };
    let lang = BSTR::from("WQL");
    let query = BSTR::from("SELECT CurrentBrightness FROM WmiMonitorBrightness");
    let enumerator = match unsafe {
        svc.ExecQuery(
            &lang,
            &query,
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    } {
        Ok(e) => e,
        Err(err) => {
            *svc_slot = None;
            return ServiceOutcome::Unavailable(format!(
                "WmiMonitorBrightness unsupported ({})",
                format_hresult(err.code().0)
            ));
        }
    };

    let mut objs = [None];
    let mut returned = 0u32;
    if unsafe { enumerator.Next(3000, &mut objs, &mut returned) }.is_err() || returned == 0 {
        return ServiceOutcome::Unavailable("Display does not report WMI brightness".to_owned());
    }
    let Some(obj) = objs[0].as_ref() else {
        return ServiceOutcome::Unavailable("Empty WMI brightness object".to_owned());
    };
    let mut var = VARIANT::default();
    let prop = windows::core::w!("CurrentBrightness");
    if unsafe { obj.Get(prop, 0, &mut var, None, None) }.is_err() {
        return ServiceOutcome::Unavailable("Missing CurrentBrightness property".to_owned());
    }
    let raw_val = unsafe {
        let v = &var.Anonymous.Anonymous;
        match v.vt {
            VT_UI1 => Some(v.Anonymous.bVal as i32),
            VT_I2 => Some(v.Anonymous.iVal as i32),
            VT_UI2 => Some(v.Anonymous.uiVal as i32),
            VT_I4 => Some(v.Anonymous.lVal),
            VT_UI4 => Some(v.Anonymous.ulVal as i32),
            _ => None,
        }
    };
    unsafe {
        let _ = windows::Win32::System::Variant::VariantClear(&mut var);
    }
    match raw_val {
        Some(v) => ServiceOutcome::Success(v.clamp(0, 100) as u8),
        None => ServiceOutcome::Failure {
            code: None,
            message: "Unexpected CurrentBrightness VARIANT type".to_owned(),
        },
    }
}
