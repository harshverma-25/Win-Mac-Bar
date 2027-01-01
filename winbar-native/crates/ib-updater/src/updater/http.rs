//! Zero-dependency read-only HTTPS GitHub Releases checker via built-in Windows `winhttp.dll`.
//!
//! Strictly read-only: NEVER downloads binaries or executes installers automatically.
//! Enforces TLS (`WINHTTP_FLAG_SECURE`), 6 s timeouts, 256 KB body limit, and URL allowlisting.

use std::ffi::c_void;

use serde_json::Value;

use crate::updater::validate_download_url;
use crate::updater::verify::{
    embedded_public_key_b64, manifest_signed_text, manifest_signed_text_v2,
    verify_with_embedded_key,
};
use crate::updater::{
    GITHUB_RELEASES_API, InstallMode, UpdateManifest, detect_install_mode_at, feed_url,
    is_newer_version, parse_sha256_digest, validate_download_url_allow_loopback,
};

const MAX_BODY_BYTES: usize = 256 * 1024;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    UpToDate {
        current_version: String,
        latest_tag: String,
    },
    Available {
        latest_tag: String,
        html_url: String,
        asset_url: Option<String>,
        asset_size: u64,
        asset_sha256: Option<String>,
        notes: String,
        verified_sig: bool,
    },
    Error(String),
}

/// Parses GitHub Releases JSON safely and validates any `.exe` asset URL & digest,
/// preferring the Portable binary in Portable/Dev mode and Setup installer when Installed.
pub fn parse_github_release_json(body: &str, current_version: &str) -> UpdateCheckOutcome {
    let val: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(e) => return UpdateCheckOutcome::Error(format!("Invalid release JSON: {e}")),
    };
    let tag = val
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if tag.is_empty() {
        return UpdateCheckOutcome::Error("Release response missing tag_name".to_owned());
    }
    if !is_newer_version(&tag, current_version) {
        return UpdateCheckOutcome::UpToDate {
            current_version: current_version.to_owned(),
            latest_tag: tag,
        };
    }
    let html_url = val
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or("https://github.com/harshverma-25/infinity-bar/releases")
        .to_owned();

    let mode = detect_install_mode_at(&std::env::current_exe().unwrap_or_default());
    let prefer_portable = matches!(mode, InstallMode::Portable | InstallMode::Dev);

    let mut asset_url = None;
    let mut asset_size = 0u64;
    let mut asset_sha256 = None;
    if let Some(assets) = val.get("assets").and_then(Value::as_array) {
        let mut fallback: Option<(String, u64, Option<String>)> = None;
        for a in assets {
            let url = a
                .get("browser_download_url")
                .and_then(Value::as_str)
                .unwrap_or("");
            if validate_download_url(url).is_ok() {
                let sz = a.get("size").and_then(Value::as_u64).unwrap_or(0);
                let sha = a
                    .get("digest")
                    .and_then(Value::as_str)
                    .and_then(|d| parse_sha256_digest(d).ok());
                let name_l = a
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(url)
                    .to_ascii_lowercase();
                let is_portable_asset = name_l == "infinitybar.exe" || name_l.contains("portable");
                let is_setup_asset = name_l.contains("setup");
                let matches_mode = if prefer_portable {
                    is_portable_asset
                } else {
                    is_setup_asset
                };
                if matches_mode {
                    asset_url = Some(url.trim().to_owned());
                    asset_size = sz;
                    asset_sha256 = sha;
                    break;
                }
                if fallback.is_none() {
                    fallback = Some((url.trim().to_owned(), sz, sha));
                }
            }
        }
        if asset_url.is_none()
            && let Some((u, s, d)) = fallback
        {
            asset_url = Some(u);
            asset_size = s;
            asset_sha256 = d;
        }
    }

    UpdateCheckOutcome::Available {
        latest_tag: tag,
        html_url,
        asset_url,
        asset_size,
        asset_sha256,
        notes: val
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .lines()
            .take(4)
            .collect::<Vec<_>>()
            .join("\n"),
        verified_sig: false,
    }
}

/// Parses and validates a static signed `update.json` manifest (zero GitHub API rate limits).
pub fn parse_signed_manifest_json(
    body: &str,
    current_version: &str,
    require_sig: bool,
) -> UpdateCheckOutcome {
    let manifest: UpdateManifest = match serde_json::from_str(body) {
        Ok(m) => m,
        Err(e) => return UpdateCheckOutcome::Error(format!("Invalid update.json: {e}")),
    };
    let clean_ver = manifest.version.trim().trim_start_matches(['v', 'V']);
    if clean_ver.is_empty() {
        return UpdateCheckOutcome::Error("update.json missing version".to_owned());
    }
    if !is_newer_version(clean_ver, current_version) {
        return UpdateCheckOutcome::UpToDate {
            current_version: current_version.to_owned(),
            latest_tag: format!("v{clean_ver}"),
        };
    }
    let use_portable = !manifest.portable_url.trim().is_empty()
        && matches!(
            detect_install_mode_at(&std::env::current_exe().unwrap_or_default()),
            InstallMode::Portable | InstallMode::Dev
        );
    let (chosen_url, chosen_size, chosen_sha_raw) = if use_portable {
        (
            manifest.portable_url.trim(),
            if manifest.portable_size > 0 {
                manifest.portable_size
            } else {
                manifest.size
            },
            if !manifest.portable_sha256.trim().is_empty() {
                manifest.portable_sha256.as_str()
            } else {
                manifest.sha256.as_str()
            },
        )
    } else {
        (manifest.url.trim(), manifest.size, manifest.sha256.as_str())
    };
    if let Err(e) = validate_download_url_allow_loopback(chosen_url) {
        return UpdateCheckOutcome::Error(e);
    }
    let sha_norm = match parse_sha256_digest(chosen_sha_raw) {
        Ok(s) => s,
        Err(e) => return UpdateCheckOutcome::Error(e),
    };
    let sig_sha = parse_sha256_digest(&manifest.sha256).unwrap_or_else(|_| sha_norm.clone());
    let has_portable = !manifest.portable_url.trim().is_empty();
    let portable_sha_norm = if has_portable {
        match parse_sha256_digest(&manifest.portable_sha256) {
            Ok(s) => s,
            Err(e) => {
                return UpdateCheckOutcome::Error(format!(
                    "Incomplete update.json portable digest: {e}"
                ));
            }
        }
    } else {
        String::new()
    };

    let verify_manifest = |m: &UpdateManifest| -> Result<(), String> {
        if !m.signature_v2.trim().is_empty() {
            if has_portable && m.portable_size == 0 {
                return Err("Incomplete update.json: missing portable_size".to_owned());
            }
            let msg = manifest_signed_text_v2(
                clean_ver,
                m.size,
                &sig_sha,
                m.url.trim(),
                m.portable_size,
                &portable_sha_norm,
                m.portable_url.trim(),
            );
            return verify_with_embedded_key(msg.as_bytes(), &m.signature_v2);
        }
        // Reject v1-only signatures for portable downloads when signing is enforced so
        // unsigned portable_url/portable_size/portable_sha256 cannot be swapped.
        if require_sig && use_portable {
            return Err(
                "Manifest signature_v2 missing — refusing unauthenticated standalone asset"
                    .to_owned(),
            );
        }
        if m.signature.trim().is_empty() {
            return Err("Unsigned update manifest rejected".to_owned());
        }
        let msg = manifest_signed_text(clean_ver, m.size, &sig_sha, m.url.trim());
        verify_with_embedded_key(msg.as_bytes(), &m.signature)
    };

    let mut verified_sig = false;
    if require_sig {
        let Some(_key) = embedded_public_key_b64() else {
            return UpdateCheckOutcome::Error(
                "Update signing key is not configured — refusing unsigned manifest".to_owned(),
            );
        };
        if let Err(e) = verify_manifest(&manifest) {
            return UpdateCheckOutcome::Error(e);
        }
        verified_sig = true;
    } else if (!manifest.signature_v2.trim().is_empty() || !manifest.signature.trim().is_empty())
        && embedded_public_key_b64().is_some()
    {
        if let Err(e) = verify_manifest(&manifest) {
            return UpdateCheckOutcome::Error(e);
        }
        verified_sig = true;
    }

    UpdateCheckOutcome::Available {
        latest_tag: format!("v{clean_ver}"),
        html_url: "https://github.com/harshverma-25/infinity-bar/releases/latest".to_owned(),
        asset_url: Some(chosen_url.to_owned()),
        asset_size: chosen_size,
        asset_sha256: Some(sha_norm),
        notes: manifest.notes.trim().to_owned(),
        verified_sig,
    }
}

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        user_agent: *const u16,
        access_type: u32,
        proxy_name: *const u16,
        proxy_bypass: *const u16,
        flags: u32,
    ) -> *mut c_void;
    fn WinHttpConnect(
        session: *mut c_void,
        server_name: *const u16,
        server_port: u16,
        reserved: u32,
    ) -> *mut c_void;
    fn WinHttpOpenRequest(
        connect: *mut c_void,
        verb: *const u16,
        object_name: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept_types: *const *const u16,
        flags: u32,
    ) -> *mut c_void;
    fn WinHttpSetTimeouts(
        internet: *mut c_void,
        resolve_ms: i32,
        connect_ms: i32,
        send_ms: i32,
        receive_ms: i32,
    ) -> i32;
    fn WinHttpSendRequest(
        request: *mut c_void,
        headers: *const u16,
        headers_len: u32,
        optional: *mut c_void,
        optional_len: u32,
        total_len: u32,
        context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(request: *mut c_void, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        request: *mut c_void,
        info_level: u32,
        name: *const u16,
        buffer: *mut c_void,
        buffer_len: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpQueryDataAvailable(request: *mut c_void, bytes_avail: *mut u32) -> i32;
    fn WinHttpReadData(
        request: *mut c_void,
        buffer: *mut c_void,
        bytes_to_read: u32,
        bytes_read: *mut u32,
    ) -> i32;
    fn WinHttpCloseHandle(internet: *mut c_void) -> i32;
}

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Checks static `update.json` (with optional `WINBAR_UPDATE_FEED`), enforcing ECDSA signatures
/// whenever an embedded public key is configured in `res/update-key.txt`. When no signing key
/// is baked in and `update.json` is absent (e.g. HTTP 404), safely falls back to the GitHub
/// Releases API over HTTPS with asset `sha256` & PE verification.
pub fn fetch_https_text_public(url: &str) -> Result<String, String> {
    fetch_bounded_text(url)
}

pub fn check_latest_release_https(current_version: &str) -> UpdateCheckOutcome {
    let manifest_url = feed_url();
    let custom_feed = std::env::var("WINBAR_UPDATE_FEED")
        .ok()
        .is_some_and(|s| !s.trim().is_empty());
    let is_loopback = manifest_url.starts_with("http://127.0.0.1");
    let has_key = embedded_public_key_b64().is_some();
    let allow_unsigned_dev = cfg!(debug_assertions)
        && std::env::var("WINBAR_ALLOW_UNSIGNED_UPDATES")
            .ok()
            .is_some_and(|v| v == "1");
    let require_sig = !is_loopback && !allow_unsigned_dev && has_key;

    match fetch_bounded_text(&manifest_url) {
        Ok(body) => parse_signed_manifest_json(&body, current_version, require_sig),
        Err(feed_err) => {
            if custom_feed || has_key {
                return UpdateCheckOutcome::Error(feed_err);
            }
            match fetch_bounded_text(GITHUB_RELEASES_API) {
                Ok(api_body) => parse_github_release_json(&api_body, current_version),
                Err(api_err) => UpdateCheckOutcome::Error(api_err),
            }
        }
    }
}

fn fetch_bounded_text(url: &str) -> Result<String, String> {
    let (is_https, host, port, path) = match crate::media::stream_proxy::parse_url_parts(url) {
        Some(p) => p,
        None => return Err("Invalid update URL".to_owned()),
    };
    if !is_https && host != "127.0.0.1" {
        return Err("Non-HTTPS update URL forbidden".to_owned());
    }

    let ua = wide_z("InfinityBar");
    let host_w = wide_z(&host);
    let verb = wide_z("GET");
    let path_w = wide_z(&path);
    let headers = wide_z("Accept: application/vnd.github+json, application/json\r\n");

    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY_LOCAL: u32 = 4;
    let h_session = unsafe {
        WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY_LOCAL,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    if h_session.is_null() {
        return Err("WinHttpOpen failed".to_owned());
    }
    unsafe {
        let _ = WinHttpSetTimeouts(h_session, 6000, 6000, 6000, 6000);
    }

    let h_conn = unsafe { WinHttpConnect(h_session, host_w.as_ptr(), port, 0) };
    if h_conn.is_null() {
        unsafe {
            let _ = WinHttpCloseHandle(h_session);
        }
        return Err("WinHttpConnect failed".to_owned());
    }

    let flags = if is_https { WINHTTP_FLAG_SECURE } else { 0 };
    let h_req = unsafe {
        WinHttpOpenRequest(
            h_conn,
            verb.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            flags,
        )
    };
    if h_req.is_null() {
        unsafe {
            let _ = WinHttpCloseHandle(h_conn);
            let _ = WinHttpCloseHandle(h_session);
        }
        return Err("WinHttpOpenRequest failed".to_owned());
    }

    let sent = unsafe {
        WinHttpSendRequest(
            h_req,
            headers.as_ptr(),
            u32::MAX,
            std::ptr::null_mut(),
            0,
            0,
            0,
        )
    };
    let recvd = if sent != 0 {
        unsafe { WinHttpReceiveResponse(h_req, std::ptr::null_mut()) }
    } else {
        0
    };
    if sent == 0 || recvd == 0 {
        unsafe {
            let _ = WinHttpCloseHandle(h_req);
            let _ = WinHttpCloseHandle(h_conn);
            let _ = WinHttpCloseHandle(h_session);
        }
        return Err("Could not reach update feed (offline?)".to_owned());
    }

    // Verify HTTP 2xx status code before reading JSON body (UPD-10).
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
    let mut status_code: u32 = 0;
    let mut status_sz: u32 = std::mem::size_of::<u32>() as u32;
    let got_status = unsafe {
        WinHttpQueryHeaders(
            h_req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status_code as *mut u32).cast(),
            &mut status_sz,
            std::ptr::null_mut(),
        )
    };
    if got_status == 0 || !(200..300).contains(&status_code) {
        unsafe {
            let _ = WinHttpCloseHandle(h_req);
            let _ = WinHttpCloseHandle(h_conn);
            let _ = WinHttpCloseHandle(h_session);
        }
        return Err(format!("Update feed returned HTTP {status_code}"));
    }

    let mut body = Vec::new();
    let mut overflow = false;
    loop {
        let mut avail = 0u32;
        if unsafe { WinHttpQueryDataAvailable(h_req, &mut avail) } == 0 {
            unsafe {
                let _ = WinHttpCloseHandle(h_req);
                let _ = WinHttpCloseHandle(h_conn);
                let _ = WinHttpCloseHandle(h_session);
            }
            return Err("Update feed read failed mid-response".to_owned());
        }
        if avail == 0 {
            break;
        }
        if body.len() >= MAX_BODY_BYTES {
            overflow = true;
            break;
        }
        let to_read = (avail as usize).min(MAX_BODY_BYTES.saturating_sub(body.len()));
        if to_read == 0 {
            overflow = true;
            break;
        }
        let start = body.len();
        body.resize(start + to_read, 0);
        let mut read = 0u32;
        let ok = unsafe {
            WinHttpReadData(
                h_req,
                body[start..].as_mut_ptr().cast(),
                to_read as u32,
                &mut read,
            )
        };
        body.truncate(start + read as usize);
        if ok == 0 {
            unsafe {
                let _ = WinHttpCloseHandle(h_req);
                let _ = WinHttpCloseHandle(h_conn);
                let _ = WinHttpCloseHandle(h_session);
            }
            return Err("Update feed connection interrupted".to_owned());
        }
        if read == 0 {
            break;
        }
    }

    unsafe {
        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_conn);
        let _ = WinHttpCloseHandle(h_session);
    }

    if overflow {
        return Err("Update feed response exceeded maximum size".to_owned());
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_release_json_and_filters_untrusted_assets() {
        let json = r#"{
            "tag_name": "v3.1.0",
            "html_url": "https://github.com/harshverma-25/Win-Mac-Bar/releases/tag/v3.1.0",
            "assets": [
                {
                    "browser_download_url": "http://evil.example/bad.exe",
                    "size": 123
                },
                {
                    "name": "InfinityBar-Setup-v3.1.0.exe",
                    "browser_download_url": "https://github.com/harshverma-25/infinity-bar/releases/download/v3.1.0/InfinityBar-Setup-v3.1.0.exe",
                    "size": 4567,
                    "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000"
                },
                {
                    "name": "InfinityBar-Portable.exe",
                    "browser_download_url": "https://github.com/harshverma-25/infinity-bar/releases/download/v3.1.0/InfinityBar-Portable.exe",
                    "size": 5678,
                    "digest": "sha256:1111111111111111111111111111111111111111111111111111111111111111"
                }
            ]
        }"#;
        match parse_github_release_json(json, "3.0.0") {
            UpdateCheckOutcome::Available {
                latest_tag,
                asset_url,
                asset_size,
                asset_sha256,
                ..
            } => {
                assert_eq!(latest_tag, "v3.1.0");
                assert!(asset_url.unwrap().starts_with("https://github.com/"));
                assert!(asset_size == 4567 || asset_size == 5678);
                assert!(asset_sha256.is_some());
            }
            other => panic!("Expected Available, got {other:?}"),
        }

        let same = r#"{"tag_name":"v3.0.0"}"#;
        assert!(matches!(
            parse_github_release_json(same, "3.0.0"),
            UpdateCheckOutcome::UpToDate { .. }
        ));
    }

    #[test]
    fn prefers_infinitybar_exe_and_supports_legacy_portable_name() {
        let json = r#"{
            "tag_name": "v3.0.8",
            "assets": [
                {
                    "name": "InfinityBar-Setup-v3.0.8.exe",
                    "browser_download_url": "https://github.com/harshverma-25/infinity-bar/releases/download/v3.0.8/InfinityBar-Setup-v3.0.8.exe",
                    "size": 5000000
                },
                {
                    "name": "InfinityBar.exe",
                    "browser_download_url": "https://github.com/harshverma-25/infinity-bar/releases/download/v3.0.8/InfinityBar.exe",
                    "size": 4200000
                }
            ]
        }"#;
        match parse_github_release_json(json, "3.0.7") {
            UpdateCheckOutcome::Available {
                asset_url,
                asset_size,
                ..
            } => {
                assert!(asset_url.as_deref().unwrap().ends_with("/InfinityBar.exe"));
                assert_eq!(asset_size, 4200000);
            }
            other => panic!("Expected Available, got {other:?}"),
        }

        let legacy = r#"{
            "tag_name": "v3.0.7",
            "assets": [
                {
                    "name": "InfinityBar-Portable.exe",
                    "browser_download_url": "https://github.com/harshverma-25/infinity-bar/releases/download/v3.0.7/InfinityBar-Portable.exe",
                    "size": 5500000
                }
            ]
        }"#;
        match parse_github_release_json(legacy, "3.0.6") {
            UpdateCheckOutcome::Available {
                asset_url,
                asset_size,
                ..
            } => {
                assert!(
                    asset_url
                        .as_deref()
                        .unwrap()
                        .ends_with("/InfinityBar-Portable.exe")
                );
                assert_eq!(asset_size, 5500000);
            }
            other => panic!("Expected Available, got {other:?}"),
        }
    }

    #[test]
    fn parses_static_update_json_manifest() {
        let json = r#"{
            "version": "3.2.0",
            "url": "http://127.0.0.1:8765/WinBar-Setup.exe",
            "size": 4096,
            "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
            "notes": "Faster buffering\nSigned updater"
        }"#;
        match parse_signed_manifest_json(json, "3.0.0", false) {
            UpdateCheckOutcome::Available {
                latest_tag,
                asset_url,
                notes,
                ..
            } => {
                assert_eq!(latest_tag, "v3.2.0");
                assert_eq!(
                    asset_url.as_deref(),
                    Some("http://127.0.0.1:8765/WinBar-Setup.exe")
                );
                assert!(notes.contains("Faster buffering"));
            }
            other => panic!("Expected Available, got {other:?}"),
        }
    }
}
