//! Native Windows WLAN API service (`wlanapi.dll`) with RAII handle safety and XML escaping.
//!
//! Security rule: never log passwords, passphrases, or generated profile XML.

use std::collections::HashMap;
use std::ptr;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SERVICE_NOT_ACTIVE, HANDLE};
use windows::Win32::NetworkManagement::WiFi::{
    DOT11_AUTH_ALGO_80211_OPEN, DOT11_AUTH_ALGO_RSNA, DOT11_AUTH_ALGO_RSNA_PSK,
    DOT11_AUTH_ALGO_WPA, DOT11_AUTH_ALGO_WPA_PSK, DOT11_AUTH_ALGO_WPA3, DOT11_AUTH_ALGO_WPA3_SAE,
    WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES, WLAN_CONNECTION_PARAMETERS,
    WLAN_INTERFACE_INFO_LIST, WLAN_PROFILE_INFO_LIST, WlanCloseHandle, WlanConnect,
    WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList, WlanGetProfile,
    WlanGetProfileList, WlanOpenHandle, WlanQueryInterface, WlanScan, WlanSetProfile,
    dot11_BSS_type_infrastructure, wlan_connection_mode_profile, wlan_interface_state_connected,
    wlan_intf_opcode_current_connection,
};
use windows::core::{HSTRING, PCWSTR};

use crate::services::ServiceOutcome;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiSnapshot {
    pub connected: bool,
    pub ssid: String,
    pub signal: u8,
    pub available_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNetworkEntry {
    pub ssid: String,
    pub signal: u8,
    pub secured: bool,
    pub saved: bool,
    pub connected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiConnectStatus {
    Connected,
    NeedsPassword,
    Denied,
    Unavailable,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiConnectResult {
    pub status: WifiConnectStatus,
    pub ssid: String,
    pub message: String,
}

struct WlanHandle(HANDLE);

impl Drop for WlanHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = WlanCloseHandle(self.0, None);
            }
            self.0 = HANDLE::default();
        }
    }
}

/// Maps Win32 WLAN error codes into explicit `ServiceOutcome` variants.
pub fn map_wlan_error<T>(code: u32, op: &str) -> ServiceOutcome<T> {
    if code == ERROR_ACCESS_DENIED.0 {
        ServiceOutcome::PermissionDenied(
            "Wi-Fi access denied. Check Windows Location permissions for desktop apps.".to_owned(),
        )
    } else if code == ERROR_SERVICE_NOT_ACTIVE.0 {
        ServiceOutcome::Unavailable("Windows WLAN AutoConfig service is not running.".to_owned())
    } else {
        ServiceOutcome::Failure {
            code: Some(code as i32),
            message: format!("{op} failed (Windows error {code})"),
        }
    }
}

fn open_first_interface()
-> std::result::Result<(WlanHandle, windows::core::GUID, bool), (u32, &'static str)> {
    let mut neg_ver = 0u32;
    let mut raw_handle = HANDLE::default();
    let err = unsafe { WlanOpenHandle(2, None, &mut neg_ver, &mut raw_handle) };
    if err != 0 {
        return Err((err, "WlanOpenHandle"));
    }
    let handle = WlanHandle(raw_handle);

    let mut iface_ptr: *mut WLAN_INTERFACE_INFO_LIST = ptr::null_mut();
    let err = unsafe { WlanEnumInterfaces(handle.0, None, &mut iface_ptr) };
    if err != 0 || iface_ptr.is_null() {
        return Err((err, "WlanEnumInterfaces"));
    }
    unsafe {
        let count = (*iface_ptr).dwNumberOfItems as usize;
        if count == 0 {
            WlanFreeMemory(iface_ptr.cast());
            return Err((0, "No Wi-Fi adapter found"));
        }
        let infos = std::slice::from_raw_parts((*iface_ptr).InterfaceInfo.as_ptr(), count);
        let chosen = infos
            .iter()
            .find(|info| info.isState == wlan_interface_state_connected)
            .or_else(|| {
                infos.iter().find(|info| {
                    let desc = String::from_utf16_lossy(&info.strInterfaceDescription)
                        .to_ascii_lowercase();
                    !desc.contains("virtual") && !desc.contains("wi-fi direct")
                })
            })
            .unwrap_or(&infos[0]);
        let guid = chosen.InterfaceGuid;
        let connected = chosen.isState == wlan_interface_state_connected;
        WlanFreeMemory(iface_ptr.cast());
        Ok((handle, guid, connected))
    }
}

/// Explicit link state returned by `WlanQueryInterface` (never confuses authenticating with connected).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WifiLinkState {
    Connected { ssid: String, signal: u8 },
    Connecting(String),
    Disconnected,
}

fn query_current_link_state(handle: HANDLE, guid: &windows::core::GUID) -> WifiLinkState {
    let mut data_size = 0u32;
    let mut data_ptr: *mut std::ffi::c_void = ptr::null_mut();
    let qerr = unsafe {
        WlanQueryInterface(
            handle,
            guid,
            wlan_intf_opcode_current_connection,
            None,
            &mut data_size,
            &mut data_ptr,
            None,
        )
    };
    if qerr != 0 || data_ptr.is_null() {
        return WifiLinkState::Disconnected;
    }
    unsafe {
        let conn = &*(data_ptr as *const WLAN_CONNECTION_ATTRIBUTES);
        let state = conn.isState;
        let dot11 = &conn.wlanAssociationAttributes.dot11Ssid;
        let len = (dot11.uSSIDLength as usize).min(32);
        let ssid = String::from_utf8_lossy(&dot11.ucSSID[..len]).into_owned();
        let signal = conn.wlanAssociationAttributes.wlanSignalQuality.min(100) as u8;
        WlanFreeMemory(data_ptr);
        if state == wlan_interface_state_connected && !ssid.is_empty() {
            WifiLinkState::Connected { ssid, signal }
        } else if !ssid.is_empty() {
            WifiLinkState::Connecting(ssid)
        } else {
            WifiLinkState::Disconnected
        }
    }
}

fn query_current_connection(handle: HANDLE, guid: &windows::core::GUID) -> Option<(String, u8)> {
    match query_current_link_state(handle, guid) {
        WifiLinkState::Connected { ssid, signal } => Some((ssid, signal)),
        _ => None,
    }
}

fn utf16_z_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Queries live Wi-Fi connection status and available network count (strictly read-only).
pub fn query_wifi_snapshot() -> ServiceOutcome<WifiSnapshot> {
    let (handle, guid, iface_connected) = match open_first_interface() {
        Ok(v) => v,
        Err((0, msg)) => return ServiceOutcome::Unavailable(msg.to_owned()),
        Err((code, op)) => return map_wlan_error(code, op),
    };

    let mut connected = iface_connected;
    let mut ssid = String::new();
    let mut signal = 0u8;
    if connected && let Some((cur_ssid, cur_sig)) = query_current_connection(handle.0, &guid) {
        ssid = cur_ssid;
        signal = cur_sig;
        connected = !ssid.is_empty() || connected;
    }

    // Background snapshot avoids WlanGetAvailableNetworkList driver scans every tick;
    // full network enumeration runs only when the user opens the Control Center Wi-Fi page.
    let available_count = 0usize;

    ServiceOutcome::Success(WifiSnapshot {
        connected,
        ssid,
        signal,
        available_count,
    })
}

/// Requests an asynchronous WLAN scan on the primary Wi-Fi interface.
pub fn request_wifi_scan() -> ServiceOutcome<()> {
    let (handle, guid, _) = match open_first_interface() {
        Ok(v) => v,
        Err((0, msg)) => return ServiceOutcome::Unavailable(msg.to_owned()),
        Err((code, op)) => return map_wlan_error(code, op),
    };
    let err = unsafe { WlanScan(handle.0, &guid, None, None, None) };
    if err == 0 {
        ServiceOutcome::Success(())
    } else {
        map_wlan_error(err, "WlanScan")
    }
}

/// Lists nearby Wi-Fi networks merged with saved Windows profiles (strictly read-only).
pub fn list_wifi_networks() -> ServiceOutcome<Vec<WifiNetworkEntry>> {
    let (handle, guid, iface_connected) = match open_first_interface() {
        Ok(v) => v,
        Err((0, msg)) => return ServiceOutcome::Unavailable(msg.to_owned()),
        Err((code, op)) => return map_wlan_error(code, op),
    };

    let current_ssid = if iface_connected {
        query_current_connection(handle.0, &guid)
            .map(|(s, _)| s)
            .unwrap_or_default()
    } else {
        String::new()
    };

    let mut saved_profiles = std::collections::HashSet::new();
    let mut prof_ptr: *mut WLAN_PROFILE_INFO_LIST = ptr::null_mut();
    unsafe {
        if WlanGetProfileList(handle.0, &guid, None, &mut prof_ptr) == 0 && !prof_ptr.is_null() {
            let count = (*prof_ptr).dwNumberOfItems as usize;
            let slice = std::slice::from_raw_parts((*prof_ptr).ProfileInfo.as_ptr(), count);
            for info in slice {
                let name = utf16_z_to_string(&info.strProfileName);
                if !name.is_empty() {
                    saved_profiles.insert(name);
                }
            }
            WlanFreeMemory(prof_ptr.cast());
        }
    }

    let mut net_ptr: *mut WLAN_AVAILABLE_NETWORK_LIST = ptr::null_mut();
    let err = unsafe { WlanGetAvailableNetworkList(handle.0, &guid, 0, None, &mut net_ptr) };
    if err != 0 || net_ptr.is_null() {
        return map_wlan_error(err, "WlanGetAvailableNetworkList");
    }

    let mut by_ssid: HashMap<String, WifiNetworkEntry> = HashMap::new();
    unsafe {
        let count = (*net_ptr).dwNumberOfItems as usize;
        let slice = std::slice::from_raw_parts((*net_ptr).Network.as_ptr(), count);
        for net in slice {
            let len = (net.dot11Ssid.uSSIDLength as usize).min(32);
            if len == 0 {
                continue;
            }
            let ssid = String::from_utf8_lossy(&net.dot11Ssid.ucSSID[..len]).into_owned();
            if ssid.trim().is_empty() {
                continue;
            }
            let signal = net.wlanSignalQuality.min(100) as u8;
            let secured = net.bSecurityEnabled.as_bool()
                && net.dot11DefaultAuthAlgorithm != DOT11_AUTH_ALGO_80211_OPEN;
            let prof_name = utf16_z_to_string(&net.strProfileName);
            let saved = !prof_name.is_empty() || saved_profiles.contains(&ssid);
            let connected = !current_ssid.is_empty() && ssid == current_ssid;

            by_ssid
                .entry(ssid.clone())
                .and_modify(|e| {
                    if signal > e.signal {
                        e.signal = signal;
                    }
                    e.saved |= saved;
                    e.connected |= connected;
                    e.secured |= secured;
                })
                .or_insert(WifiNetworkEntry {
                    ssid,
                    signal,
                    secured,
                    saved,
                    connected,
                });
        }
        WlanFreeMemory(net_ptr.cast());
    }

    let mut out: Vec<WifiNetworkEntry> = by_ssid.into_values().collect();
    out.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.saved.cmp(&a.saved))
            .then_with(|| b.signal.cmp(&a.signal))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
    ServiceOutcome::Success(out)
}

/// Builds a WPA2/WPA3-Personal WLAN XML profile (never log its return value!).
fn build_open_profile_xml(ssid: &str) -> String {
    let escaped_ssid = xml_escape(ssid);
    let hex_ssid: String = ssid.as_bytes().iter().map(|b| format!("{b:02X}")).collect();
    format!(
        r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
  <name>{escaped_ssid}</name>
  <SSIDConfig>
    <SSID>
      <hex>{hex_ssid}</hex>
      <name>{escaped_ssid}</name>
    </SSID>
  </SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>manual</connectionMode>
  <MSM>
    <security>
      <authEncryption>
        <authentication>open</authentication>
        <encryption>none</encryption>
        <useOneX>false</useOneX>
      </authEncryption>
    </security>
  </MSM>
</WLANProfile>"#
    )
}

/// Connects to an unsecured (open) Wi-Fi network by installing an open WLAN profile without
/// prompting for a password.
pub fn connect_wifi_open_native(ssid: &str) -> WifiConnectResult {
    // Preserve exact SSID (including intentional leading/trailing spaces); only reject blank names.
    if ssid.trim().is_empty() {
        return WifiConnectResult {
            status: WifiConnectStatus::Failed,
            ssid: String::new(),
            message: "Network name is empty.".to_owned(),
        };
    }
    let ssid_clean = ssid;
    let (handle, guid, _) = match open_first_interface() {
        Ok(v) => v,
        Err((0, msg)) => {
            return WifiConnectResult {
                status: WifiConnectStatus::Unavailable,
                ssid: ssid_clean.to_owned(),
                message: msg.to_owned(),
            };
        }
        Err((code, _)) => {
            return WifiConnectResult {
                status: if code == ERROR_ACCESS_DENIED.0 {
                    WifiConnectStatus::Denied
                } else {
                    WifiConnectStatus::Unavailable
                },
                ssid: ssid_clean.to_owned(),
                message: format!("Wi-Fi adapter error ({code})."),
            };
        }
    };
    let xml = build_open_profile_xml(ssid_clean);
    let xml_w = HSTRING::from(xml.as_str());
    let mut reason = 0u32;
    let serr = unsafe {
        WlanSetProfile(
            handle.0,
            &guid,
            0,
            PCWSTR(xml_w.as_ptr()),
            None,
            true,
            None,
            &mut reason,
        )
    };
    if serr != 0 {
        return WifiConnectResult {
            status: if serr == ERROR_ACCESS_DENIED.0 {
                WifiConnectStatus::Denied
            } else {
                WifiConnectStatus::Failed
            },
            ssid: ssid_clean.to_owned(),
            message: format!("Could not save open Wi-Fi profile (error {serr})."),
        };
    }
    connect_wifi_native(ssid_clean, None)
}

/// Resolves the WLAN XML `<authentication>` tag for a discovered `dot11DefaultAuthAlgorithm`,
/// returning `None` for enterprise (802.1X) or unsupported auth types so WinBar never writes a
/// bogus WPA2-PSK profile.
fn auth_xml_for_algo(
    algo: windows::Win32::NetworkManagement::WiFi::DOT11_AUTH_ALGORITHM,
) -> Option<&'static str> {
    if algo == DOT11_AUTH_ALGO_RSNA_PSK {
        Some("WPA2PSK")
    } else if algo == DOT11_AUTH_ALGO_WPA3_SAE {
        Some("WPA3SAE")
    } else if algo == DOT11_AUTH_ALGO_WPA_PSK {
        Some("WPAPSK")
    } else if algo == DOT11_AUTH_ALGO_RSNA
        || algo == DOT11_AUTH_ALGO_WPA
        || algo == DOT11_AUTH_ALGO_WPA3
    {
        // Enterprise / 802.1X must be configured through Windows Settings.
        None
    } else {
        None
    }
}

fn build_psk_profile_xml(ssid: &str, password: &str, auth: &str) -> String {
    let escaped_ssid = xml_escape(ssid);
    let escaped_pw = xml_escape(password);
    let hex_ssid: String = ssid.as_bytes().iter().map(|b| format!("{b:02X}")).collect();
    format!(
        r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
  <name>{escaped_ssid}</name>
  <SSIDConfig>
    <SSID>
      <hex>{hex_ssid}</hex>
      <name>{escaped_ssid}</name>
    </SSID>
  </SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>auto</connectionMode>
  <MSM>
    <security>
      <authEncryption>
        <authentication>{auth}</authentication>
        <encryption>AES</encryption>
        <useOneX>false</useOneX>
      </authEncryption>
      <sharedKey>
        <keyType>passPhrase</keyType>
        <protected>false</protected>
        <keyMaterial>{escaped_pw}</keyMaterial>
      </sharedKey>
    </security>
  </MSM>
</WLANProfile>"#
    )
}

/// Reads an existing WLAN profile XML into memory solely so a failed password attempt can
/// restore the previously working profile. Never log the returned string.
fn read_profile_xml(
    handle: HANDLE,
    guid: &windows::core::GUID,
    profile_name: &str,
) -> Option<String> {
    let name_w = HSTRING::from(profile_name);
    let mut xml_ptr = windows::core::PWSTR::null();
    let mut flags = 0u32;
    let mut access = 0u32;
    let rc = unsafe {
        WlanGetProfile(
            handle,
            guid,
            PCWSTR(name_w.as_ptr()),
            None,
            &mut xml_ptr,
            Some(&mut flags),
            Some(&mut access),
        )
    };
    if rc != 0 || xml_ptr.is_null() {
        return None;
    }
    unsafe {
        let s = xml_ptr.to_string().ok();
        WlanFreeMemory(xml_ptr.0.cast());
        s
    }
}

/// Discovers the actual saved profile name and default auth algorithm for `target_ssid`.
fn discover_network_info(
    handle: HANDLE,
    guid: &windows::core::GUID,
    target_ssid: &str,
) -> (
    Option<String>,
    Option<windows::Win32::NetworkManagement::WiFi::DOT11_AUTH_ALGORITHM>,
) {
    let mut profile_name = None;
    let mut auth_algo = None;
    let mut net_ptr: *mut WLAN_AVAILABLE_NETWORK_LIST = ptr::null_mut();
    if unsafe { WlanGetAvailableNetworkList(handle, guid, 0, None, &mut net_ptr) } == 0
        && !net_ptr.is_null()
    {
        unsafe {
            let count = (*net_ptr).dwNumberOfItems as usize;
            let slice = std::slice::from_raw_parts((*net_ptr).Network.as_ptr(), count);
            for net in slice {
                let len = (net.dot11Ssid.uSSIDLength as usize).min(32);
                let ssid = String::from_utf8_lossy(&net.dot11Ssid.ucSSID[..len]);
                if ssid == target_ssid {
                    let pn = utf16_z_to_string(&net.strProfileName);
                    if !pn.is_empty() && profile_name.is_none() {
                        profile_name = Some(pn);
                    }
                    if auth_algo.is_none() {
                        auth_algo = Some(net.dot11DefaultAuthAlgorithm);
                    }
                }
            }
            WlanFreeMemory(net_ptr.cast());
        }
    }
    (profile_name, auth_algo)
}

/// Connects to a Wi-Fi SSID using `WlanConnect` (saved profile) or `WlanSetProfile` + `WlanConnect`
/// when `password` is supplied. Preserves any previously working profile if authentication fails,
/// and verifies the actual connected SSID before reporting success.
/// Passwords and XML contents are never logged.
pub fn connect_wifi_native(ssid: &str, password: Option<&str>) -> WifiConnectResult {
    // Preserve exact SSID (including leading/trailing spaces); only reject blank names.
    if ssid.trim().is_empty() {
        return WifiConnectResult {
            status: WifiConnectStatus::Failed,
            ssid: String::new(),
            message: "Network name is empty.".to_owned(),
        };
    }
    let ssid_clean = ssid;

    let (handle, guid, _) = match open_first_interface() {
        Ok(v) => v,
        Err((0, msg)) => {
            return WifiConnectResult {
                status: WifiConnectStatus::Unavailable,
                ssid: ssid_clean.to_owned(),
                message: msg.to_owned(),
            };
        }
        Err((code, op)) => {
            let status = if code == ERROR_ACCESS_DENIED.0 {
                WifiConnectStatus::Denied
            } else if code == ERROR_SERVICE_NOT_ACTIVE.0 {
                WifiConnectStatus::Unavailable
            } else {
                WifiConnectStatus::Failed
            };
            return WifiConnectResult {
                status,
                ssid: ssid_clean.to_owned(),
                message: format!("{op} failed (Windows error {code})."),
            };
        }
    };

    // Resolve actual saved profile name (supports renamed profiles) and auth capability.
    let (discovered_profile, discovered_auth) = discover_network_info(handle.0, &guid, ssid_clean);
    let mut profile_to_use = discovered_profile;
    if profile_to_use.is_none() {
        let mut prof_ptr: *mut WLAN_PROFILE_INFO_LIST = ptr::null_mut();
        unsafe {
            if WlanGetProfileList(handle.0, &guid, None, &mut prof_ptr) == 0 && !prof_ptr.is_null()
            {
                let count = (*prof_ptr).dwNumberOfItems as usize;
                let slice = std::slice::from_raw_parts((*prof_ptr).ProfileInfo.as_ptr(), count);
                for info in slice {
                    let pname = utf16_z_to_string(&info.strProfileName);
                    if pname == ssid_clean {
                        profile_to_use = Some(pname);
                        break;
                    }
                }
                WlanFreeMemory(prof_ptr.cast());
            }
        }
    }

    // Back up any existing profile XML before overwriting with a user-supplied password (WB-01).
    let mut backup_xml: Option<(String, String)> = None;
    let target_profile_name = profile_to_use
        .clone()
        .unwrap_or_else(|| ssid_clean.to_owned());

    if let Some(pw) = password.filter(|p| !p.is_empty()) {
        if pw.len() < 8 || pw.len() > 63 {
            return WifiConnectResult {
                status: WifiConnectStatus::Failed,
                ssid: ssid_clean.to_owned(),
                message: "Password must be 8–63 characters.".to_owned(),
            };
        }
        // Validate auth capability before writing a PSK profile (WB-03).
        let auth_xml = match discovered_auth {
            Some(algo) => match auth_xml_for_algo(algo) {
                Some(tag) => tag,
                None => {
                    return WifiConnectResult {
                        status: WifiConnectStatus::Failed,
                        ssid: ssid_clean.to_owned(),
                        message: format!(
                            "Open Windows Settings to connect to {ssid_clean} (unsupported security type)."
                        ),
                    };
                }
            },
            None => "WPA2PSK",
        };
        if let Some(ref existing_name) = profile_to_use
            && let Some(prev_xml) = read_profile_xml(handle.0, &guid, existing_name)
        {
            backup_xml = Some((existing_name.clone(), prev_xml));
        }
        let xml = build_psk_profile_xml(ssid_clean, pw, auth_xml);
        let xml_w = HSTRING::from(xml.as_str());
        let mut reason = 0u32;
        let serr = unsafe {
            WlanSetProfile(
                handle.0,
                &guid,
                0,
                PCWSTR(xml_w.as_ptr()),
                None,
                true,
                None,
                &mut reason,
            )
        };
        if serr != 0 {
            return WifiConnectResult {
                status: if serr == ERROR_ACCESS_DENIED.0 {
                    WifiConnectStatus::Denied
                } else {
                    WifiConnectStatus::Failed
                },
                ssid: ssid_clean.to_owned(),
                message: format!("Could not save Wi-Fi profile (error {serr})."),
            };
        }
    } else if profile_to_use.is_none() {
        return WifiConnectResult {
            status: WifiConnectStatus::NeedsPassword,
            ssid: ssid_clean.to_owned(),
            message: format!("Enter password for {ssid_clean}."),
        };
    }

    let profile_w = HSTRING::from(target_profile_name.as_str());
    let params = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: PCWSTR(profile_w.as_ptr()),
        pDot11Ssid: ptr::null_mut(),
        pDesiredBssidList: ptr::null_mut(),
        dot11BssType: dot11_BSS_type_infrastructure,
        dwFlags: 0,
    };
    let cerr = unsafe { WlanConnect(handle.0, &guid, &params, None) };
    if cerr != 0 {
        if let Some((_, prev_xml)) = backup_xml {
            let prev_w = HSTRING::from(prev_xml.as_str());
            let mut reason = 0u32;
            unsafe {
                let _ = WlanSetProfile(
                    handle.0,
                    &guid,
                    0,
                    PCWSTR(prev_w.as_ptr()),
                    None,
                    true,
                    None,
                    &mut reason,
                );
            }
        }
        return WifiConnectResult {
            status: if cerr == ERROR_ACCESS_DENIED.0 {
                WifiConnectStatus::Denied
            } else {
                WifiConnectStatus::Failed
            },
            ssid: ssid_clean.to_owned(),
            message: format!("Connection request failed (error {cerr})."),
        };
    }

    // Strictly require `wlan_interface_state_connected` + target SSID + stability re-check
    // so WPA authenticating/associating or transient drops never falsely show "Connected"!
    let deadline = Instant::now() + Duration::from_secs(9);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(120));
        if matches!(
            query_current_link_state(handle.0, &guid),
            WifiLinkState::Connected { ref ssid, .. } if ssid == ssid_clean
        ) {
            std::thread::sleep(Duration::from_millis(220));
            if matches!(
                query_current_link_state(handle.0, &guid),
                WifiLinkState::Connected { ref ssid, .. } if ssid == ssid_clean
            ) {
                return WifiConnectResult {
                    status: WifiConnectStatus::Connected,
                    ssid: ssid_clean.to_owned(),
                    message: format!("Connected to {ssid_clean}."),
                };
            }
        }
    }

    // Restore the previous working profile if the new password failed to authenticate (WB-01).
    if let Some((_, prev_xml)) = backup_xml {
        let prev_w = HSTRING::from(prev_xml.as_str());
        let mut reason = 0u32;
        unsafe {
            let _ = WlanSetProfile(
                handle.0,
                &guid,
                0,
                PCWSTR(prev_w.as_ptr()),
                None,
                true,
                None,
                &mut reason,
            );
        }
    }

    WifiConnectResult {
        status: WifiConnectStatus::Failed,
        ssid: ssid_clean.to_owned(),
        message: format!("Timed out connecting to {ssid_clean}. Check password or range."),
    }
}

/// Escapes XML special characters for safe WPA2/WPA3 profile generation (never logged).
pub fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_wlan_errors_explicitly() {
        assert_eq!(
            map_wlan_error::<()>(ERROR_ACCESS_DENIED.0, "WlanOpenHandle").status_label(),
            "permission_denied"
        );
        assert_eq!(
            map_wlan_error::<()>(ERROR_SERVICE_NOT_ACTIVE.0, "WlanOpenHandle").status_label(),
            "unavailable"
        );
        assert_eq!(
            map_wlan_error::<()>(87, "WlanQueryInterface").status_label(),
            "failure"
        );
    }

    #[test]
    fn xml_escape_prevents_profile_injection() {
        assert_eq!(xml_escape("A&B<\"'"), "A&amp;B&lt;&quot;&apos;");
    }
}
