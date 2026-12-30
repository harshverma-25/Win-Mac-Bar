//! Direct in-process WinRT & Win32 Bluetooth/radio service (zero PowerShell)
//! with accurate `IsConnected` via `FindAllAsyncAqsFilterAndAdditionalProperties`,
//! device category classification, and native Win32 `BluetoothSetServiceState` connect/disconnect.

use std::time::Duration;

use windows::Devices::Enumeration::{DeviceInformation, DevicePairingResultStatus};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Win32::Devices::Bluetooth::{
    BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BLUETOOTH_SERVICE_DISABLE,
    BLUETOOTH_SERVICE_ENABLE, BluetoothFindDeviceClose, BluetoothFindFirstDevice,
    BluetoothFindNextDevice, BluetoothSetServiceState,
};
use windows::core::{GUID, HSTRING};
use windows_collections::IIterable;

use crate::await_winrt_op;
use crate::services::ServiceOutcome;

const RADIO_TIMEOUT: Duration = Duration::from_secs(4);
const RADIO_SET_TIMEOUT: Duration = Duration::from_secs(6);
const BT_QUERY_TIMEOUT: Duration = Duration::from_secs(7);
const BT_PAIR_TIMEOUT: Duration = Duration::from_secs(25);

/// Standard Bluetooth Classic Audio Sink (A2DP) service GUID.
const AUDIO_SINK_GUID: GUID = GUID::from_u128(0x0000110b_0000_1000_8000_00805f9b34fb);
/// Standard Bluetooth Hands-Free (HFP) service GUID.
const HANDSFREE_GUID: GUID = GUID::from_u128(0x0000111e_0000_1000_8000_00805f9b34fb);
/// Standard Bluetooth Headset (HSP) service GUID.
const HEADSET_GUID: GUID = GUID::from_u128(0x00001108_0000_1000_8000_00805f9b34fb);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioStateKind {
    On,
    Off,
    Disabled,
    Unknown,
}

/// Visual icon category inferred for a Bluetooth device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BtDeviceKind {
    Headphones,
    Speaker,
    Keyboard,
    Mouse,
    Gamepad,
    Phone,
    #[default]
    Generic,
}

impl BtDeviceKind {
    pub fn icon_key(self) -> &'static str {
        match self {
            Self::Headphones => "headphones",
            Self::Speaker => "speaker",
            Self::Keyboard => "keyboard",
            Self::Mouse => "mouse",
            Self::Gamepad => "gamepad",
            Self::Phone => "phone",
            Self::Generic => "bluetooth",
        }
    }
}

/// Classifies a Bluetooth device from its friendly name for crisp category iconography.
pub fn classify_bt_device(name: &str) -> BtDeviceKind {
    let n = name.to_ascii_lowercase();
    if [
        "airpod",
        "pods",
        "buds",
        "headphone",
        "headset",
        "wh-1000",
        "wf-1000",
        "qc",
        "quietcomfort",
        "earbud",
        "earphone",
        "beats",
        "rockerz",
        "airdopes",
        "boult",
        "oneplus bullets",
        "galaxy buds",
        "freebuds",
        "tws",
        "neckband",
    ]
    .iter()
    .any(|k| n.contains(k))
    {
        BtDeviceKind::Headphones
    } else if [
        "speaker",
        "soundbar",
        "jbl",
        "homepod",
        "echo",
        "flip ",
        "charge ",
        "boom",
        "marshall",
        "stone ",
        "bose soundlink",
    ]
    .iter()
    .any(|k| n.contains(k))
    {
        BtDeviceKind::Speaker
    } else if ["keyboard", "keychron", "mx keys", "k380", "k480"]
        .iter()
        .any(|k| n.contains(k))
    {
        BtDeviceKind::Keyboard
    } else if [
        "mouse",
        "mx master",
        "mx anywhere",
        "trackpad",
        "deathadder",
    ]
    .iter()
    .any(|k| n.contains(k))
    {
        BtDeviceKind::Mouse
    } else if [
        "controller",
        "gamepad",
        "xbox",
        "dualsense",
        "dualshock",
        "joy-con",
    ]
    .iter()
    .any(|k| n.contains(k))
    {
        BtDeviceKind::Gamepad
    } else if [
        "iphone", "pixel", "galaxy s", "galaxy a", "galaxy z", "oneplus", "xiaomi", "redmi",
        "phone",
    ]
    .iter()
    .any(|k| n.contains(k))
    {
        BtDeviceKind::Phone
    } else {
        BtDeviceKind::Generic
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDeviceInfo {
    pub id: String,
    pub name: String,
    pub paired: bool,
    pub connected: bool,
    pub kind: BtDeviceKind,
    pub address: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioToggleResult {
    pub ok: bool,
    pub state: RadioStateKind,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairResult {
    pub ok: bool,
    pub status_label: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BtConnectResult {
    pub ok: bool,
    pub connected: bool,
    pub needs_settings: bool,
    pub message: String,
}

/// Queries effective Bluetooth radio state via WinRT `Radio::GetRadiosAsync()` (strictly read-only).
pub fn query_bluetooth_radio_state() -> ServiceOutcome<RadioStateKind> {
    query_radio_state(RadioKind::Bluetooth)
}

/// Queries effective Wi-Fi radio state via WinRT `Radio::GetRadiosAsync()` (strictly read-only).
pub fn query_wifi_radio_state() -> ServiceOutcome<RadioStateKind> {
    query_radio_state(RadioKind::WiFi)
}

fn query_radio_state(kind: RadioKind) -> ServiceOutcome<RadioStateKind> {
    let op = match Radio::GetRadiosAsync() {
        Ok(o) => o,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: "Radio::GetRadiosAsync failed".to_owned(),
            };
        }
    };
    let radios = match await_winrt_op!(op, RADIO_TIMEOUT) {
        Ok(list) => list,
        Err(ServiceOutcome::Timeout) => return ServiceOutcome::Timeout,
        Err(ServiceOutcome::Cancelled) => return ServiceOutcome::Cancelled,
        Err(ServiceOutcome::Failure { code, message }) => {
            return ServiceOutcome::Failure { code, message };
        }
        Err(_) => {
            return ServiceOutcome::Failure {
                code: None,
                message: "Radio::GetRadiosAsync wait failed".to_owned(),
            };
        }
    };
    for radio in radios {
        if radio.Kind().ok() == Some(kind) {
            return match radio.State() {
                Ok(RadioState::On) => ServiceOutcome::Success(RadioStateKind::On),
                Ok(RadioState::Off) => ServiceOutcome::Success(RadioStateKind::Off),
                Ok(RadioState::Disabled) => ServiceOutcome::Success(RadioStateKind::Disabled),
                _ => ServiceOutcome::Success(RadioStateKind::Unknown),
            };
        }
    }
    ServiceOutcome::Unavailable("No matching radio adapter found.".to_owned())
}

/// Toggles a Wi-Fi or Bluetooth radio via WinRT and reads back the actual resulting Windows state.
pub fn set_radio_state(kind: RadioKind, target_on: bool) -> RadioToggleResult {
    let op = match Radio::GetRadiosAsync() {
        Ok(o) => o,
        Err(err) => {
            return RadioToggleResult {
                ok: false,
                state: RadioStateKind::Unknown,
                message: format!("Radio enumeration failed (0x{:08X}).", err.code().0 as u32),
            };
        }
    };
    let radios = match await_winrt_op!(op, RADIO_TIMEOUT) {
        Ok(l) => l,
        Err(err) => {
            return RadioToggleResult {
                ok: false,
                state: RadioStateKind::Unknown,
                message: err.user_message(),
            };
        }
    };
    let Some(radio) = radios.into_iter().find(|r| r.Kind().ok() == Some(kind)) else {
        return RadioToggleResult {
            ok: false,
            state: RadioStateKind::Unknown,
            message: "No radio adapter found.".to_owned(),
        };
    };

    if let Ok(access_op) = Radio::RequestAccessAsync()
        && let Ok(access) = await_winrt_op!(access_op, RADIO_TIMEOUT)
        && access != RadioAccessStatus::Allowed
    {
        return RadioToggleResult {
            ok: false,
            state: RadioStateKind::Disabled,
            message: "Radio access denied by Windows settings.".to_owned(),
        };
    }

    let wanted = if target_on {
        RadioState::On
    } else {
        RadioState::Off
    };
    let set_res = match radio.SetStateAsync(wanted) {
        Ok(op) => await_winrt_op!(op, RADIO_SET_TIMEOUT),
        Err(err) => Err(ServiceOutcome::Failure {
            code: Some(err.code().0),
            message: format!("Radio toggle failed (0x{:08X}).", err.code().0 as u32),
        }),
    };
    if let Err(err) = set_res {
        return RadioToggleResult {
            ok: false,
            state: query_radio_state(kind)
                .ok_ref()
                .copied()
                .unwrap_or(RadioStateKind::Unknown),
            message: err.user_message(),
        };
    }
    let actual = query_radio_state(kind)
        .ok_ref()
        .copied()
        .unwrap_or(RadioStateKind::Unknown);
    let ok = (target_on && actual == RadioStateKind::On)
        || (!target_on && actual == RadioStateKind::Off);
    RadioToggleResult {
        ok,
        state: actual,
        message: if ok {
            String::new()
        } else {
            format!("Radio state is {:?}.", actual)
        },
    }
}

/// Fast Win32 Classic Bluetooth enumeration returning `(address, name, connected)`.
fn enum_win32_classic_bt() -> Vec<(u64, String, bool)> {
    let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: true.into(),
        fReturnRemembered: true.into(),
        fReturnUnknown: false.into(),
        fReturnConnected: true.into(),
        fIssueInquiry: false.into(),
        cTimeoutMultiplier: 0,
        hRadio: windows::Win32::Foundation::HANDLE::default(),
    };
    let mut info = BLUETOOTH_DEVICE_INFO {
        dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    let mut out = Vec::new();
    let hfind = unsafe { BluetoothFindFirstDevice(&params, &mut info) };
    let Ok(handle) = hfind else {
        return out;
    };
    loop {
        let addr = unsafe { info.Address.Anonymous.ullLong };
        let end = info
            .szName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szName.len());
        let name = String::from_utf16_lossy(&info.szName[..end])
            .trim()
            .to_owned();
        let connected = info.fConnected.as_bool();
        if !name.is_empty() && addr != 0 {
            out.push((addr, name, connected));
        }
        info.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
        if unsafe { BluetoothFindNextDevice(handle, &mut info) }.is_err() {
            break;
        }
    }
    unsafe {
        let _ = BluetoothFindDeviceClose(handle);
    }
    out
}

/// Lightweight read-only count of currently connected paired Bluetooth devices.
/// Used by the slow telemetry loop so external connects trigger the top-bar spin animation.
pub fn query_bluetooth_connected_count() -> u32 {
    let classic = enum_win32_classic_bt();
    classic.iter().filter(|(_, _, c)| *c).count() as u32
}

fn parse_bt_addr_str(s: &str) -> Option<u64> {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() == 12 {
        u64::from_str_radix(&hex, 16).ok()
    } else {
        None
    }
}

/// Enumerates paired Bluetooth Classic & LE devices WITH accurate `IsConnected` status.
pub fn list_paired_bluetooth_devices() -> ServiceOutcome<Vec<BluetoothDeviceInfo>> {
    // Merge fast Win32 Classic Bluetooth connected flags & addresses first.
    let classic = enum_win32_classic_bt();
    let mut classic_by_addr: std::collections::HashMap<u64, (String, bool)> =
        std::collections::HashMap::new();
    let mut classic_by_name: std::collections::HashMap<String, (u64, bool)> =
        std::collections::HashMap::new();
    for (addr, name, conn) in &classic {
        classic_by_addr.insert(*addr, (name.clone(), *conn));
        classic_by_name.insert(name.to_ascii_lowercase(), (*addr, *conn));
    }

    // Request additionalProperties explicitly so Windows populates IsConnected & DeviceAddress!
    let props: IIterable<HSTRING> = vec![
        HSTRING::from("System.Devices.Aep.IsConnected"),
        HSTRING::from("System.Devices.Aep.DeviceAddress"),
        HSTRING::from("System.Devices.Aep.IsPaired"),
    ]
    .into();
    let aqs = HSTRING::from(
        "System.Devices.Aep.ProtocolId:=\"{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}\" OR System.Devices.Aep.ProtocolId:=\"{bb7bb05e-5972-42b5-94fc-76eaa7084d49}\"",
    );
    let classic_fallback =
        |items: Vec<(u64, String, bool)>| -> ServiceOutcome<Vec<BluetoothDeviceInfo>> {
            let mut out: Vec<BluetoothDeviceInfo> = items
                .into_iter()
                .map(|(addr, name, connected)| BluetoothDeviceInfo {
                    id: format!("bt-addr:{addr:012x}"),
                    kind: classify_bt_device(&name),
                    name,
                    paired: true,
                    connected,
                    address: Some(addr),
                })
                .collect();
            out.sort_by(|a, b| {
                b.connected
                    .cmp(&a.connected)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
            ServiceOutcome::Success(out)
        };
    let op = match DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&aqs, &props) {
        Ok(o) => o,
        Err(err) => {
            if !classic.is_empty() {
                return classic_fallback(classic);
            }
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: "Bluetooth device query failed".to_owned(),
            };
        }
    };
    let col = match await_winrt_op!(op, BT_QUERY_TIMEOUT) {
        Ok(c) => c,
        Err(other) => {
            // Surface Win32 Classic paired/connected devices even when WinRT times out or is cancelled.
            if !classic.is_empty() {
                return classic_fallback(classic);
            }
            return match other {
                ServiceOutcome::Timeout => ServiceOutcome::Timeout,
                ServiceOutcome::Cancelled => ServiceOutcome::Cancelled,
                ServiceOutcome::Failure { code, message } => {
                    ServiceOutcome::Failure { code, message }
                }
                _ => ServiceOutcome::Failure {
                    code: None,
                    message: "Bluetooth device query wait failed".to_owned(),
                },
            };
        }
    };

    let mut out = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();
    let mut seen_addrs = std::collections::HashSet::new();
    let mut seen_names_no_addr = std::collections::HashSet::new();
    for info in col {
        let name = info.Name().map(|s| s.to_string()).unwrap_or_default();
        if name.trim().is_empty() {
            continue;
        }
        let id = info.Id().map(|s| s.to_string()).unwrap_or_default();
        if !seen_ids.insert(id.clone()) {
            continue;
        }
        let paired = info.Pairing().and_then(|p| p.IsPaired()).unwrap_or(false);
        if !paired {
            continue;
        }
        let mut connected = info
            .Properties()
            .and_then(|props| {
                let key = HSTRING::from("System.Devices.Aep.IsConnected");
                if props.HasKey(&key).unwrap_or(false) {
                    let v = props.Lookup(&key)?;
                    let pr: windows::Foundation::IReference<bool> =
                        windows::core::Interface::cast(&v)?;
                    pr.Value()
                } else {
                    Ok(false)
                }
            })
            .unwrap_or(false);
        let mut addr = info
            .Properties()
            .and_then(|props| {
                let key = HSTRING::from("System.Devices.Aep.DeviceAddress");
                if props.HasKey(&key).unwrap_or(false) {
                    let v = props.Lookup(&key)?;
                    let pr: windows::Foundation::IReference<HSTRING> =
                        windows::core::Interface::cast(&v)?;
                    Ok(parse_bt_addr_str(&pr.Value()?.to_string()))
                } else {
                    Ok(None)
                }
            })
            .unwrap_or(None);

        // Merge authoritative Win32 Classic Bluetooth connected state & address!
        if let Some(a) = addr {
            if let Some((_, c_conn)) = classic_by_addr.get(&a) {
                connected |= *c_conn;
            }
            seen_addrs.insert(a);
        } else if let Some((c_addr, c_conn)) = classic_by_name.get(&name.to_ascii_lowercase()) {
            addr = Some(*c_addr);
            connected |= *c_conn;
            seen_addrs.insert(*c_addr);
        } else {
            seen_names_no_addr.insert(name.to_ascii_lowercase());
        }

        out.push(BluetoothDeviceInfo {
            id,
            kind: classify_bt_device(&name),
            name,
            paired: true,
            connected,
            address: addr,
        });
    }

    // Add any Win32 Classic paired devices not returned by the WinRT query (dedup by address first).
    for (addr, name, connected) in classic {
        if seen_addrs.contains(&addr) {
            continue;
        }
        if seen_names_no_addr.contains(&name.to_ascii_lowercase()) {
            continue;
        }
        seen_addrs.insert(addr);
        out.push(BluetoothDeviceInfo {
            id: format!("bt-addr:{addr:012x}"),
            kind: classify_bt_device(&name),
            name,
            paired: true,
            connected,
            address: Some(addr),
        });
    }

    out.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    ServiceOutcome::Success(out)
}

/// Discovers unpaired Bluetooth devices currently visible nearby (with `IsPresent` & `CanPair`).
pub fn discover_bluetooth_devices() -> ServiceOutcome<Vec<BluetoothDeviceInfo>> {
    let props: IIterable<HSTRING> = vec![
        HSTRING::from("System.Devices.Aep.IsPresent"),
        HSTRING::from("System.Devices.Aep.CanPair"),
        HSTRING::from("System.Devices.Aep.DeviceAddress"),
    ]
    .into();
    let aqs = HSTRING::from(
        "System.Devices.Aep.ProtocolId:=\"{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}\" OR System.Devices.Aep.ProtocolId:=\"{bb7bb05e-5972-42b5-94fc-76eaa7084d49}\"",
    );
    let op = match DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&aqs, &props) {
        Ok(o) => o,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: Some(err.code().0),
                message: "Bluetooth discovery failed".to_owned(),
            };
        }
    };
    let col = match await_winrt_op!(op, BT_QUERY_TIMEOUT) {
        Ok(c) => c,
        Err(ServiceOutcome::Timeout) => return ServiceOutcome::Timeout,
        Err(ServiceOutcome::Cancelled) => return ServiceOutcome::Cancelled,
        Err(ServiceOutcome::Failure { code, message }) => {
            return ServiceOutcome::Failure { code, message };
        }
        Err(_) => {
            return ServiceOutcome::Failure {
                code: None,
                message: "Bluetooth discovery wait failed".to_owned(),
            };
        }
    };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for info in col {
        let name = info.Name().map(|s| s.to_string()).unwrap_or_default();
        if name.trim().is_empty() {
            continue;
        }
        let id = info.Id().map(|s| s.to_string()).unwrap_or_default();
        if !seen.insert(id.clone()) {
            continue;
        }
        let paired = info.Pairing().and_then(|p| p.IsPaired()).unwrap_or(false);
        if paired {
            continue;
        }
        let can_pair = info.Pairing().and_then(|p| p.CanPair()).unwrap_or(false);
        if !can_pair {
            continue;
        }
        out.push(BluetoothDeviceInfo {
            id,
            kind: classify_bt_device(&name),
            name,
            paired: false,
            connected: false,
            address: None,
        });
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    ServiceOutcome::Success(out)
}

/// Connects or disconnects a paired Classic Bluetooth audio/headset device in-process via
/// Win32 `BluetoothSetServiceState` (zero PowerShell), and verifies actual Windows state.
pub fn toggle_bluetooth_device_connection(
    device: &BluetoothDeviceInfo,
    target_connect: bool,
) -> BtConnectResult {
    let Some(addr) = device.address else {
        return BtConnectResult {
            ok: false,
            connected: device.connected,
            needs_settings: true,
            message: format!("Open Bluetooth Settings to connect {}.", device.name),
        };
    };

    let mut info = BLUETOOTH_DEVICE_INFO {
        dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    info.Address.Anonymous.ullLong = addr;
    let flag = if target_connect {
        BLUETOOTH_SERVICE_ENABLE
    } else {
        BLUETOOTH_SERVICE_DISABLE
    };

    // Only toggle Classic BT audio services for audio devices (WB-04).
    if !matches!(
        device.kind,
        BtDeviceKind::Headphones | BtDeviceKind::Speaker
    ) {
        return BtConnectResult {
            ok: false,
            connected: device.connected,
            needs_settings: true,
            message: format!("Open Bluetooth Settings to manage {}.", device.name),
        };
    }

    let mut any_ok = false;
    for svc in [&AUDIO_SINK_GUID, &HANDSFREE_GUID, &HEADSET_GUID] {
        let rc = unsafe { BluetoothSetServiceState(None, &info, svc, flag) };
        if rc == 0 {
            any_ok = true;
        }
    }

    if !any_ok {
        return BtConnectResult {
            ok: false,
            connected: device.connected,
            needs_settings: true,
            message: format!("Windows requires Settings to manage {}.", device.name),
        };
    }

    // Verify actual Windows connection state quickly (up to ~3.6 s at 180 ms poll).
    let mut last_observed = device.connected;
    let deadline = std::time::Instant::now() + Duration::from_millis(3600);
    while std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(180));
        let classic = enum_win32_classic_bt();
        if let Some((_, _, conn)) = classic.iter().find(|(a, _, _)| *a == addr) {
            last_observed = *conn;
            if *conn == target_connect {
                return BtConnectResult {
                    ok: true,
                    connected: *conn,
                    needs_settings: false,
                    message: if *conn {
                        format!("Connected to {}.", device.name)
                    } else {
                        format!("Disconnected {}.", device.name)
                    },
                };
            }
        }
    }

    // Return last observed Windows state instead of guessing `!target_connect` (WB-05).
    BtConnectResult {
        ok: false,
        connected: last_observed,
        needs_settings: false,
        message: if target_connect {
            format!("Could not verify connection to {}.", device.name)
        } else {
            format!("Could not verify disconnect from {}.", device.name)
        },
    }
}

/// Initiates native WinRT `DeviceInformation.Pairing.PairAsync()` allowing Windows consent UI.
pub fn pair_bluetooth_device(device_id: &str) -> PairResult {
    let id = HSTRING::from(device_id);
    let info_op = match DeviceInformation::CreateFromIdAsync(&id) {
        Ok(o) => o,
        Err(err) => {
            return PairResult {
                ok: false,
                status_label: "error".to_owned(),
                message: format!("Device lookup failed (0x{:08X}).", err.code().0 as u32),
            };
        }
    };
    let info = match await_winrt_op!(info_op, BT_QUERY_TIMEOUT) {
        Ok(i) => i,
        Err(err) => {
            return PairResult {
                ok: false,
                status_label: err.status_label().to_owned(),
                message: err.user_message(),
            };
        }
    };
    let pairing = match info.Pairing() {
        Ok(p) => p,
        Err(err) => {
            return PairResult {
                ok: false,
                status_label: "error".to_owned(),
                message: format!("Pairing unavailable (0x{:08X}).", err.code().0 as u32),
            };
        }
    };
    let pair_op = match pairing.PairAsync() {
        Ok(o) => o,
        Err(err) => {
            return PairResult {
                ok: false,
                status_label: "error".to_owned(),
                message: format!("Pairing request failed (0x{:08X}).", err.code().0 as u32),
            };
        }
    };
    let res = match await_winrt_op!(pair_op, BT_PAIR_TIMEOUT) {
        Ok(r) => r,
        Err(err) => {
            return PairResult {
                ok: false,
                status_label: err.status_label().to_owned(),
                message: err.user_message(),
            };
        }
    };
    match res.Status().unwrap_or(DevicePairingResultStatus::Failed) {
        DevicePairingResultStatus::Paired => PairResult {
            ok: true,
            status_label: "paired".to_owned(),
            message: "Paired successfully.".to_owned(),
        },
        DevicePairingResultStatus::AlreadyPaired => PairResult {
            ok: true,
            status_label: "already_paired".to_owned(),
            message: "Device is already paired.".to_owned(),
        },
        DevicePairingResultStatus::RejectedByHandler => PairResult {
            ok: false,
            status_label: "cancelled".to_owned(),
            message: "Pairing cancelled or rejected.".to_owned(),
        },
        DevicePairingResultStatus::AccessDenied => PairResult {
            ok: false,
            status_label: "denied".to_owned(),
            message: "Pairing access denied by Windows.".to_owned(),
        },
        other => PairResult {
            ok: false,
            status_label: format!("{other:?}"),
            message: format!("Pairing failed ({other:?})."),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_bt_device_categories_accurately() {
        assert_eq!(
            classify_bt_device("Sony WH-1000XM5"),
            BtDeviceKind::Headphones
        );
        assert_eq!(
            classify_bt_device("boAt Airdopes 141"),
            BtDeviceKind::Headphones
        );
        assert_eq!(classify_bt_device("JBL Flip 6"), BtDeviceKind::Speaker);
        assert_eq!(
            classify_bt_device("Keychron K2 Keyboard"),
            BtDeviceKind::Keyboard
        );
        assert_eq!(
            classify_bt_device("Logitech MX Master 3S"),
            BtDeviceKind::Mouse
        );
        assert_eq!(
            classify_bt_device("Xbox Wireless Controller"),
            BtDeviceKind::Gamepad
        );
        assert_eq!(classify_bt_device("Unknown Gadget"), BtDeviceKind::Generic);
        assert_eq!(parse_bt_addr_str("AA:BB:CC:11:22:33"), Some(0xAABBCC112233));
    }
}
