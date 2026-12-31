//! Native Windows Core Audio master endpoint & per-app `IAudioSessionManager2` mixer service,
//! plus a single coalesced STA `AudioWorker` (zero thread storms, zero COM `PWSTR` leaks).

#![allow(non_snake_case)] // for `IPolicyConfig::SetDefaultEndpoint`

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    IAudioSessionControl2, IAudioSessionEnumerator, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{Interface, PWSTR};

use crate::platform::com::ApartmentGuard;
use crate::services::ServiceOutcome;

/// RAII wrapper ensuring COM-allocated `PWSTR` buffers are always released via `CoTaskMemFree`.
struct CoTaskMemPwstr(PWSTR);

impl CoTaskMemPwstr {
    fn to_lossy_string(&self) -> Option<String> {
        if self.0.0.is_null() {
            return None;
        }
        unsafe { self.0.to_string() }.ok()
    }
}

impl Drop for CoTaskMemPwstr {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe {
                CoTaskMemFree(Some(self.0.0.cast()));
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioSnapshot {
    pub volume_pct: u8,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSessionEntry {
    pub pid: u32,
    pub name: String,
    pub volume_pct: u8,
    pub muted: bool,
}

/// Active audio render output endpoint (speakers, headphones, HDMI, Bluetooth).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub headphones: bool,
    pub active: bool,
}

/// Undocumented Windows `IPolicyConfig` COM interface used by `infinity-v4` to switch default audio output.
#[windows::core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: windows::core::IUnknown {
    fn a(&self) -> windows::core::HRESULT;
    fn b(&self) -> windows::core::HRESULT;
    fn c(&self) -> windows::core::HRESULT;
    fn d(&self) -> windows::core::HRESULT;
    fn e(&self) -> windows::core::HRESULT;
    fn f(&self) -> windows::core::HRESULT;
    fn g(&self) -> windows::core::HRESULT;
    fn h(&self) -> windows::core::HRESULT;
    fn i(&self) -> windows::core::HRESULT;
    fn j(&self) -> windows::core::HRESULT;
    fn SetDefaultEndpoint(
        &self,
        id: windows::core::PCWSTR,
        role: windows::Win32::Media::Audio::ERole,
    ) -> windows::core::HRESULT;
}

const POLICY_CONFIG_CLSID: windows::core::GUID =
    windows::core::GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Lists all active Windows render audio endpoints (speakers, headphones, BT audio) with active flag.
pub fn list_audio_outputs() -> ServiceOutcome<Vec<AudioOutputDevice>> {
    use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::{DEVICE_STATE_ACTIVE, PKEY_AudioEndpoint_FormFactor};
    use windows::Win32::System::Com::STGM_READ;

    let enumerator: IMMDeviceEnumerator =
        match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
            Ok(e) => e,
            Err(err) => {
                return ServiceOutcome::Unavailable(format!(
                    "Audio enumerator unavailable (0x{:08X})",
                    err.code().0 as u32
                ));
            }
        };
    let active_id = default_render_device_from(&enumerator)
        .ok()
        .and_then(|d| unsafe { d.GetId().ok() })
        .and_then(|p| CoTaskMemPwstr(p).to_lossy_string())
        .unwrap_or_default();
    let Ok(collection) = (unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) })
    else {
        return ServiceOutcome::Unavailable("Could not enumerate audio outputs".to_owned());
    };
    let count = unsafe { collection.GetCount() }.unwrap_or(0);
    let mut out = Vec::new();
    for i in 0..count {
        let Ok(dev) = (unsafe { collection.Item(i) }) else {
            continue;
        };
        let Some(id) =
            (unsafe { dev.GetId().ok() }).and_then(|p| CoTaskMemPwstr(p).to_lossy_string())
        else {
            continue;
        };
        let Ok(props) = (unsafe { dev.OpenPropertyStore(STGM_READ) }) else {
            continue;
        };
        let name_key = PROPERTYKEY {
            fmtid: DEVPKEY_Device_FriendlyName.fmtid,
            pid: DEVPKEY_Device_FriendlyName.pid,
        };
        let name = unsafe { props.GetValue(&name_key) }
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "Audio Output".to_owned());
        let form = unsafe { props.GetValue(&PKEY_AudioEndpoint_FormFactor) }
            .ok()
            .and_then(|v| u32::try_from(&v).ok())
            .unwrap_or(1);
        let headphones = matches!(form as i32, 3 | 5);
        let active = id == active_id;
        out.push(AudioOutputDevice {
            id,
            name,
            headphones,
            active,
        });
    }
    out.sort_by_key(|d| (!d.active, d.name.to_lowercase()));
    ServiceOutcome::Success(out)
}

/// Switches the Windows default audio render endpoint across Console, Multimedia & Communications roles.
pub fn set_default_audio_output(device_id: &str) -> ServiceOutcome<()> {
    use windows::Win32::Media::Audio::{eCommunications, eConsole};
    use windows::core::HSTRING;

    let policy: IPolicyConfig =
        match unsafe { CoCreateInstance(&POLICY_CONFIG_CLSID, None, CLSCTX_ALL) } {
            Ok(p) => p,
            Err(err) => {
                return ServiceOutcome::Failure {
                    code: Some(err.code().0),
                    message: format!("IPolicyConfig unavailable (0x{:08X})", err.code().0 as u32),
                };
            }
        };
    let id_h = HSTRING::from(device_id);
    for role in [eConsole, eMultimedia, eCommunications] {
        let hr = unsafe { policy.SetDefaultEndpoint(windows::core::PCWSTR(id_h.as_ptr()), role) };
        if hr.is_err() {
            return ServiceOutcome::Failure {
                code: Some(hr.0),
                message: format!("SetDefaultEndpoint failed (0x{:08X})", hr.0 as u32),
            };
        }
    }
    ServiceOutcome::Success(())
}

fn default_render_device() -> std::result::Result<windows::Win32::Media::Audio::IMMDevice, String> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(|err| {
            format!(
                "Audio enumerator unavailable (0x{:08X})",
                err.code().0 as u32
            )
        })?;
    default_render_device_from(&enumerator)
}

fn default_render_device_from(
    enumerator: &IMMDeviceEnumerator,
) -> std::result::Result<windows::Win32::Media::Audio::IMMDevice, String> {
    unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) }.map_err(|err| {
        format!(
            "No default audio output device (0x{:08X})",
            err.code().0 as u32
        )
    })
}

/// Queries the default render endpoint's volume & mute state (strictly read-only).
pub fn query_master_audio() -> ServiceOutcome<AudioSnapshot> {
    let device = match default_render_device() {
        Ok(d) => d,
        Err(msg) => return ServiceOutcome::Unavailable(msg),
    };
    let endpoint: IAudioEndpointVolume = match unsafe { device.Activate(CLSCTX_ALL, None) } {
        Ok(ep) => ep,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: "IAudioEndpointVolume activation failed".to_owned(),
            };
        }
    };
    let scalar = match unsafe { endpoint.GetMasterVolumeLevelScalar() } {
        Ok(v) => v,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: "GetMasterVolumeLevelScalar failed".to_owned(),
            };
        }
    };
    let muted = match unsafe { endpoint.GetMute() } {
        Ok(b) => b.as_bool(),
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("GetMute failed (0x{:08X})", err.code().0 as u32),
            };
        }
    };
    ServiceOutcome::Success(AudioSnapshot {
        volume_pct: (scalar.clamp(0.0, 1.0) * 100.0).round() as u8,
        muted,
    })
}

/// Sets master render endpoint volume (`0..=100`) and clears mute when `pct > 0`.
pub fn set_master_volume(pct: u8) -> ServiceOutcome<AudioSnapshot> {
    let device = match default_render_device() {
        Ok(d) => d,
        Err(msg) => return ServiceOutcome::Unavailable(msg),
    };
    set_master_volume_on(&device, pct)
}

fn set_master_volume_on(
    device: &windows::Win32::Media::Audio::IMMDevice,
    pct: u8,
) -> ServiceOutcome<AudioSnapshot> {
    let endpoint: IAudioEndpointVolume = match unsafe { device.Activate(CLSCTX_ALL, None) } {
        Ok(ep) => ep,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: "IAudioEndpointVolume activation failed".to_owned(),
            };
        }
    };
    let clamped = pct.min(100);
    let scalar = clamped as f32 / 100.0;
    if let Err(err) = unsafe { endpoint.SetMasterVolumeLevelScalar(scalar, std::ptr::null()) } {
        return ServiceOutcome::Failure {
            code: Some(err.code().0),
            message: "SetMasterVolumeLevelScalar failed".to_owned(),
        };
    }
    if clamped > 0
        && let Err(err) = unsafe { endpoint.SetMute(false, std::ptr::null()) }
    {
        return ServiceOutcome::Failure {
            code: Some(err.code().0),
            message: format!("SetMute(false) failed (0x{:08X})", err.code().0 as u32),
        };
    }
    let muted = match unsafe { endpoint.GetMute() } {
        Ok(b) => b.as_bool(),
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("GetMute readback failed (0x{:08X})", err.code().0 as u32),
            };
        }
    };
    ServiceOutcome::Success(AudioSnapshot {
        volume_pct: clamped,
        muted,
    })
}

/// Toggles master mute state and returns the verified resulting `AudioSnapshot`.
pub fn toggle_master_mute() -> ServiceOutcome<AudioSnapshot> {
    let device = match default_render_device() {
        Ok(d) => d,
        Err(msg) => return ServiceOutcome::Unavailable(msg),
    };
    toggle_master_mute_on(&device)
}

fn toggle_master_mute_on(
    device: &windows::Win32::Media::Audio::IMMDevice,
) -> ServiceOutcome<AudioSnapshot> {
    let endpoint: IAudioEndpointVolume = match unsafe { device.Activate(CLSCTX_ALL, None) } {
        Ok(ep) => ep,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: "IAudioEndpointVolume activation failed".to_owned(),
            };
        }
    };
    let cur = match unsafe { endpoint.GetMute() } {
        Ok(b) => b.as_bool(),
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("GetMute failed (0x{:08X})", err.code().0 as u32),
            };
        }
    };
    let next = !cur;
    if let Err(err) = unsafe { endpoint.SetMute(next, std::ptr::null()) } {
        return ServiceOutcome::Failure {
            code: Some(err.code().0),
            message: "SetMute failed".to_owned(),
        };
    }
    let vol = match unsafe { endpoint.GetMasterVolumeLevelScalar() } {
        Ok(v) => (v.clamp(0.0, 1.0) * 100.0).round() as u8,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!(
                    "GetMasterVolumeLevelScalar readback failed (0x{:08X})",
                    err.code().0 as u32
                ),
            };
        }
    };
    ServiceOutcome::Success(AudioSnapshot {
        volume_pct: vol,
        muted: next,
    })
}

fn process_display_name(pid: u32) -> String {
    if pid == 0 {
        return "System Sounds".to_owned();
    }
    let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return format!("App ({pid})");
    };
    let mut buf = [0u16; 260];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
    };
    unsafe {
        let _ = CloseHandle(h);
    }
    if ok.is_err() || len == 0 {
        return format!("App ({pid})");
    }
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    let base = full
        .rsplit('\\')
        .next()
        .unwrap_or(&full)
        .strip_suffix(".exe")
        .or_else(|| {
            full.rsplit('\\')
                .next()
                .and_then(|s| s.strip_suffix(".EXE"))
        })
        .unwrap_or_else(|| full.rsplit('\\').next().unwrap_or(&full));
    let mut chars = base.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => format!("App ({pid})"),
    }
}

/// Lists active per-app render audio sessions via `IAudioSessionManager2` (strictly read-only).
pub fn list_audio_sessions() -> ServiceOutcome<Vec<AudioSessionEntry>> {
    let device = match default_render_device() {
        Ok(d) => d,
        Err(msg) => return ServiceOutcome::Unavailable(msg),
    };
    let mgr: IAudioSessionManager2 = match unsafe { device.Activate(CLSCTX_ALL, None) } {
        Ok(m) => m,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: "IAudioSessionManager2 activation failed".to_owned(),
            };
        }
    };
    let enumerator: IAudioSessionEnumerator = match unsafe { mgr.GetSessionEnumerator() } {
        Ok(e) => e,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: "GetSessionEnumerator failed".to_owned(),
            };
        }
    };
    let count = match unsafe { enumerator.GetCount() } {
        Ok(c) => c,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!("Session GetCount failed (0x{:08X})", err.code().0 as u32),
            };
        }
    };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for i in 0..count {
        let Ok(ctrl) = (unsafe { enumerator.GetSession(i) }) else {
            continue;
        };
        let Ok(ctrl2): std::result::Result<IAudioSessionControl2, _> = ctrl.cast() else {
            continue;
        };
        let pid = unsafe { ctrl2.GetProcessId() }.unwrap_or(0);
        if pid == 0 || !seen.insert(pid) {
            continue;
        }
        let Ok(vol): std::result::Result<ISimpleAudioVolume, _> = ctrl.cast() else {
            continue;
        };
        let scalar = unsafe { vol.GetMasterVolume() }.unwrap_or(1.0);
        let muted = unsafe { vol.GetMute() }
            .map(|b| b.as_bool())
            .unwrap_or(false);
        let display_name = unsafe { ctrl2.GetDisplayName() }
            .ok()
            .map(CoTaskMemPwstr)
            .and_then(|p| {
                let s = p.to_lossy_string()?;
                if s.trim().is_empty() || s.starts_with('@') {
                    None
                } else {
                    Some(s)
                }
            })
            .unwrap_or_else(|| process_display_name(pid));
        out.push(AudioSessionEntry {
            pid,
            name: display_name,
            volume_pct: (scalar.clamp(0.0, 1.0) * 100.0).round() as u8,
            muted,
        });
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    ServiceOutcome::Success(out)
}

/// Adjusts an active app audio session's volume (`0..=100`) by PID.
pub fn set_app_session_volume(pid: u32, pct: u8) -> ServiceOutcome<()> {
    let device = match default_render_device() {
        Ok(d) => d,
        Err(msg) => return ServiceOutcome::Unavailable(msg),
    };
    set_app_session_volume_on(&device, pid, pct)
}

fn set_app_session_volume_on(
    device: &windows::Win32::Media::Audio::IMMDevice,
    pid: u32,
    pct: u8,
) -> ServiceOutcome<()> {
    let mgr: IAudioSessionManager2 = match unsafe { device.Activate(CLSCTX_ALL, None) } {
        Ok(m) => m,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: "IAudioSessionManager2 activation failed".to_owned(),
            };
        }
    };
    let enumerator = match unsafe { mgr.GetSessionEnumerator() } {
        Ok(e) => e,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!(
                    "Audio session enumerator failed (0x{:08X})",
                    err.code().0 as u32
                ),
            };
        }
    };
    let count = unsafe { enumerator.GetCount() }.unwrap_or(0);
    let scalar = pct.min(100) as f32 / 100.0;
    for i in 0..count {
        if let Ok(ctrl) = unsafe { enumerator.GetSession(i) }
            && let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>()
            && unsafe { ctrl2.GetProcessId() }.unwrap_or(u32::MAX) == pid
            && let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>()
        {
            if let Err(err) = unsafe { vol.SetMasterVolume(scalar, std::ptr::null()) } {
                return ServiceOutcome::Failure {
                    code: Some(err.code().0),
                    message: format!("SetMasterVolume failed (0x{:08X})", err.code().0 as u32),
                };
            }
            if pct > 0
                && let Err(err) = unsafe { vol.SetMute(false, std::ptr::null()) }
            {
                return ServiceOutcome::Failure {
                    code: Some(err.code().0),
                    message: format!("SetMute(false) failed (0x{:08X})", err.code().0 as u32),
                };
            }
            return ServiceOutcome::Success(());
        }
    }
    ServiceOutcome::Unavailable("Audio session no longer active".to_owned())
}

/// Toggles mute on an active app audio session by PID.
pub fn toggle_app_session_mute(pid: u32) -> ServiceOutcome<bool> {
    let device = match default_render_device() {
        Ok(d) => d,
        Err(msg) => return ServiceOutcome::Unavailable(msg),
    };
    toggle_app_session_mute_on(&device, pid)
}

fn toggle_app_session_mute_on(
    device: &windows::Win32::Media::Audio::IMMDevice,
    pid: u32,
) -> ServiceOutcome<bool> {
    let mgr: IAudioSessionManager2 = match unsafe { device.Activate(CLSCTX_ALL, None) } {
        Ok(m) => m,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: "IAudioSessionManager2 activation failed".to_owned(),
            };
        }
    };
    let enumerator = match unsafe { mgr.GetSessionEnumerator() } {
        Ok(e) => e,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: format!(
                    "Audio session enumerator failed (0x{:08X})",
                    err.code().0 as u32
                ),
            };
        }
    };
    let count = unsafe { enumerator.GetCount() }.unwrap_or(0);
    for i in 0..count {
        if let Ok(ctrl) = unsafe { enumerator.GetSession(i) }
            && let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>()
            && unsafe { ctrl2.GetProcessId() }.unwrap_or(u32::MAX) == pid
            && let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>()
        {
            let cur = match unsafe { vol.GetMute() } {
                Ok(b) => b.as_bool(),
                Err(err) => {
                    return ServiceOutcome::Failure {
                        code: Some(err.code().0),
                        message: format!("GetMute failed (0x{:08X})", err.code().0 as u32),
                    };
                }
            };
            let next = !cur;
            if let Err(err) = unsafe { vol.SetMute(next, std::ptr::null()) } {
                return ServiceOutcome::Failure {
                    code: Some(err.code().0),
                    message: format!("SetMute failed (0x{:08X})", err.code().0 as u32),
                };
            }
            return ServiceOutcome::Success(next);
        }
    }
    ServiceOutcome::Unavailable("Audio session no longer active".to_owned())
}

/// Callback event emitted from the single coalesced `AudioWorker` back to the UI thread.
pub type AudioWorkerCallback = Box<dyn Fn(AudioWorkerResult) + Send + 'static>;

#[derive(Debug, Clone)]
pub enum AudioWorkerResult {
    Master(ServiceOutcome<AudioSnapshot>),
    AppVolume {
        pid: u32,
        outcome: ServiceOutcome<()>,
    },
    AppMute {
        pid: u32,
        outcome: ServiceOutcome<bool>,
    },
}

#[derive(Default)]
struct AudioQueueState {
    stopped: bool,
    done: bool,
    pending_master_vol: Option<u8>,
    pending_master_mute_toggle: bool,
    pending_app_vols: HashMap<u32, u8>,
    pending_app_mute_toggles: Vec<u32>,
}

/// Single dedicated STA worker coalescing all master & per-app audio mutations (zero thread storms).
pub struct AudioWorker {
    shared: Arc<(Mutex<AudioQueueState>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl AudioWorker {
    pub fn new(on_result: AudioWorkerCallback) -> Self {
        let shared = Arc::new((Mutex::new(AudioQueueState::default()), Condvar::new()));
        let bg = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("winbar-v3-audio-worker".to_owned())
            .spawn(move || run_audio_worker(bg, on_result))
            .ok();
        if thread.is_none() {
            tracing::warn!("Failed to spawn winbar-v3-audio-worker");
        }
        Self { shared, thread }
    }

    pub fn set_master_volume(&self, pct: u8) {
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
        if !st.stopped {
            st.pending_master_vol = Some(pct.min(100));
            cv.notify_one();
        }
    }

    pub fn toggle_master_mute(&self) {
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
        if !st.stopped {
            st.pending_master_mute_toggle = !st.pending_master_mute_toggle;
            cv.notify_one();
        }
    }

    pub fn set_app_volume(&self, pid: u32, pct: u8) {
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
        if !st.stopped {
            st.pending_app_vols.insert(pid, pct.min(100));
            cv.notify_one();
        }
    }

    pub fn toggle_app_mute(&self, pid: u32) {
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
        if !st.stopped && !st.pending_app_mute_toggles.contains(&pid) {
            st.pending_app_mute_toggles.push(pid);
            cv.notify_one();
        }
    }

    pub fn shutdown(&mut self) {
        let handle = self.thread.take();
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
        st.stopped = true;
        st.pending_master_vol = None;
        st.pending_master_mute_toggle = false;
        st.pending_app_vols.clear();
        st.pending_app_mute_toggles.clear();
        cv.notify_all();
        if handle.is_none() {
            return;
        }
        let (st, to) = cv
            .wait_timeout_while(st, Duration::from_millis(400), |s| !s.done)
            .unwrap_or_else(|p| p.into_inner());
        let done = st.done;
        drop(st);
        if done && let Some(h) = handle {
            let _ = h.join();
        } else if to.timed_out() {
            tracing::warn!("Audio worker did not stop within 400 ms; detaching");
            drop(handle);
        }
    }
}

impl Drop for AudioWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct AudioDoneGuard(Arc<(Mutex<AudioQueueState>, Condvar)>);
impl Drop for AudioDoneGuard {
    fn drop(&mut self) {
        let (lock, cv) = &*self.0;
        let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
        st.done = true;
        cv.notify_all();
    }
}

fn run_audio_worker(
    shared: Arc<(Mutex<AudioQueueState>, Condvar)>,
    on_result: AudioWorkerCallback,
) {
    let _done = AudioDoneGuard(Arc::clone(&shared));
    let _apt = match ApartmentGuard::init_sta("audio-worker") {
        Ok(g) => g,
        Err(err) => {
            tracing::warn!(error = %err, "Audio worker STA init failed");
            return;
        }
    };
    let mut cached_enum: Option<IMMDeviceEnumerator> = None;

    loop {
        let (m_vol, m_mute, app_vols, app_mutes) = {
            let (lock, cv) = &*shared;
            let mut st = lock.lock().unwrap_or_else(|p| p.into_inner());
            while !st.stopped
                && st.pending_master_vol.is_none()
                && !st.pending_master_mute_toggle
                && st.pending_app_vols.is_empty()
                && st.pending_app_mute_toggles.is_empty()
            {
                st = cv.wait(st).unwrap_or_else(|p| p.into_inner());
            }
            if st.stopped {
                return;
            }
            let mv = st.pending_master_vol.take();
            let mm = std::mem::take(&mut st.pending_master_mute_toggle);
            let av = std::mem::take(&mut st.pending_app_vols);
            let am = std::mem::take(&mut st.pending_app_mute_toggles);
            (mv, mm, av, am)
        };

        let dev_res =
            (|| -> std::result::Result<windows::Win32::Media::Audio::IMMDevice, String> {
                if cached_enum.is_none() {
                    let e: IMMDeviceEnumerator =
                        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                            .map_err(|err| {
                                format!(
                                    "Audio enumerator unavailable (0x{:08X})",
                                    err.code().0 as u32
                                )
                            })?;
                    cached_enum = Some(e);
                }
                match default_render_device_from(cached_enum.as_ref().unwrap()) {
                    Ok(d) => Ok(d),
                    Err(_) => {
                        // Retry once with a fresh enumerator if output device topology changed.
                        cached_enum = None;
                        default_render_device()
                    }
                }
            })();

        if let Some(pct) = m_vol {
            let res = match &dev_res {
                Ok(d) => set_master_volume_on(d, pct),
                Err(msg) => ServiceOutcome::Unavailable(msg.clone()),
            };
            on_result(AudioWorkerResult::Master(res));
        }
        if m_mute {
            let res = match &dev_res {
                Ok(d) => toggle_master_mute_on(d),
                Err(msg) => ServiceOutcome::Unavailable(msg.clone()),
            };
            on_result(AudioWorkerResult::Master(res));
        }
        for (pid, pct) in app_vols {
            let res = match &dev_res {
                Ok(d) => set_app_session_volume_on(d, pid, pct),
                Err(msg) => ServiceOutcome::Unavailable(msg.clone()),
            };
            on_result(AudioWorkerResult::AppVolume { pid, outcome: res });
        }
        for pid in app_mutes {
            let res = match &dev_res {
                Ok(d) => toggle_app_session_mute_on(d, pid),
                Err(msg) => ServiceOutcome::Unavailable(msg.clone()),
            };
            on_result(AudioWorkerResult::AppMute { pid, outcome: res });
        }
    }
}
