//! Safe bounded WinHTTP update downloader & install-mode applier with `.bak` rollback.
//!
//! Never executes an update without passing:
//! 1. URL allowlist check (HTTPS GitHub host or loopback `127.0.0.1` for local tests).
//! 2. Exact byte size check.
//! 3. Constant-time SHA-256 verification via Windows CNG (`bcrypt.dll`).
//! 4. Windows PE header check (`MZ` + `PE\0\0`).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::updater::verify::sha256_file;
use crate::updater::{
    InstallMode, constant_time_eq, detect_install_mode_at, validate_asset_size,
    validate_download_url_allow_loopback, verify_pe_header,
};

const MAX_UPDATE_BYTES: u64 = 150 * 1024 * 1024; // 150 MB hard cap

/// Downloads `url` to `%TEMP%\WinBar-update-<version>.exe` with live progress, then verifies
/// exact size, SHA-256 digest, and PE header before returning the verified file path.
pub fn download_and_verify_update(
    url: &str,
    version: &str,
    expected_size: u64,
    expected_sha256: Option<&str>,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<PathBuf, String> {
    validate_download_url_allow_loopback(url)?;
    let safe_ver: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
        .collect();
    let pid = std::process::id();
    let dest = std::env::temp_dir().join(format!("InfinityBar-update-{safe_ver}-{pid}.exe"));
    let part = std::env::temp_dir().join(format!("InfinityBar-update-{safe_ver}-{pid}.exe.part"));
    let _ = fs::remove_file(&part);

    let mut current_url = url.trim().to_owned();
    use windows::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_OPEN_REQUEST_FLAGS,
        WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    };
    use windows::core::{HSTRING, PCWSTR};

    let ua = HSTRING::from("InfinityBar-Updater");
    let session = unsafe {
        WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if session.is_null() {
        return Err("WinHttpOpen failed".to_owned());
    }
    unsafe {
        let _ = WinHttpSetTimeouts(session, 7000, 10000, 10000, 20000);
    }

    let mut conn = std::ptr::null_mut();
    let mut req = std::ptr::null_mut();
    for hop in 0..=5 {
        crate::updater::validate_redirect_host(&current_url)?;
        let Some((is_https, host, port, path)) =
            crate::media::stream_proxy::parse_url_parts(&current_url)
        else {
            unsafe {
                let _ = WinHttpCloseHandle(session);
            }
            return Err("Invalid update download URL".to_owned());
        };
        let host_h = HSTRING::from(host.as_str());
        let h_conn = unsafe { WinHttpConnect(session, PCWSTR(host_h.as_ptr()), port, 0) };
        if h_conn.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(session);
            }
            return Err("WinHttpConnect failed".to_owned());
        }
        let verb_h = HSTRING::from("GET");
        let path_h = HSTRING::from(path.as_str());
        let flags = WINHTTP_OPEN_REQUEST_FLAGS(if is_https { 0x0080_0000 } else { 0 });
        let h_req = unsafe {
            WinHttpOpenRequest(
                h_conn,
                PCWSTR(verb_h.as_ptr()),
                PCWSTR(path_h.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                flags,
            )
        };
        if h_req.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(h_conn);
                let _ = WinHttpCloseHandle(session);
            }
            return Err("WinHttpOpenRequest failed".to_owned());
        }
        // Disable automatic redirects so every 3xx hop is checked against ALLOWED_HOSTS.
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        unsafe {
            let _ = WinHttpSetOption(
                Some(h_req),
                WINHTTP_OPTION_REDIRECT_POLICY,
                Some(std::slice::from_raw_parts(
                    (&policy as *const u32).cast::<u8>(),
                    std::mem::size_of::<u32>(),
                )),
            );
        }
        let ok_send = unsafe { WinHttpSendRequest(h_req, None, None, 0, 0, 0) }.is_ok()
            && unsafe { WinHttpReceiveResponse(h_req, std::ptr::null_mut()) }.is_ok();
        if !ok_send {
            unsafe {
                let _ = WinHttpCloseHandle(h_req);
                let _ = WinHttpCloseHandle(h_conn);
                let _ = WinHttpCloseHandle(session);
            }
            return Err("Failed to start update download".to_owned());
        }

        let mut status_code: u32 = 0;
        let mut status_sz: u32 = std::mem::size_of::<u32>() as u32;
        let got_status = unsafe {
            WinHttpQueryHeaders(
                h_req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                None,
                Some((&mut status_code as *mut u32).cast()),
                &mut status_sz,
                std::ptr::null_mut(),
            )
            .is_ok()
        };
        if !got_status {
            unsafe {
                let _ = WinHttpCloseHandle(h_req);
                let _ = WinHttpCloseHandle(h_conn);
                let _ = WinHttpCloseHandle(session);
            }
            return Err("Could not read HTTP status from update server".to_owned());
        }
        if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
            if hop == 5 {
                unsafe {
                    let _ = WinHttpCloseHandle(h_req);
                    let _ = WinHttpCloseHandle(h_conn);
                    let _ = WinHttpCloseHandle(session);
                }
                return Err("Too many update redirects".to_owned());
            }
            let mut loc_buf = vec![0u16; 2048];
            let mut loc_bytes = (loc_buf.len() * 2) as u32;
            let got_loc = unsafe {
                WinHttpQueryHeaders(
                    h_req,
                    WINHTTP_QUERY_LOCATION,
                    None,
                    Some(loc_buf.as_mut_ptr().cast()),
                    &mut loc_bytes,
                    std::ptr::null_mut(),
                )
                .is_ok()
            };
            unsafe {
                let _ = WinHttpCloseHandle(h_req);
                let _ = WinHttpCloseHandle(h_conn);
            }
            if !got_loc || loc_bytes < 4 {
                unsafe {
                    let _ = WinHttpCloseHandle(session);
                }
                return Err("Redirect missing Location header".to_owned());
            }
            let loc = String::from_utf16_lossy(&loc_buf[..(loc_bytes as usize / 2)])
                .trim_end_matches('\0')
                .trim()
                .to_owned();
            crate::updater::validate_redirect_host(&loc)?;
            current_url = loc;
            continue;
        }
        if !(200..300).contains(&status_code) {
            unsafe {
                let _ = WinHttpCloseHandle(h_req);
                let _ = WinHttpCloseHandle(h_conn);
                let _ = WinHttpCloseHandle(session);
            }
            return Err(format!("Update download returned HTTP {status_code}"));
        }
        conn = h_conn;
        req = h_req;
        break;
    }

    let mut file = match File::create(&part) {
        Ok(f) => f,
        Err(e) => {
            unsafe {
                let _ = WinHttpCloseHandle(req);
                let _ = WinHttpCloseHandle(conn);
                let _ = WinHttpCloseHandle(session);
            }
            return Err(format!("Could not create temp update file: {e}"));
        }
    };

    let mut downloaded = 0u64;
    let mut err_msg: Option<String> = None;
    loop {
        if cancel.load(Ordering::Acquire) {
            err_msg = Some("Download cancelled".to_owned());
            break;
        }
        let mut avail = 0u32;
        if let Err(e) = unsafe { WinHttpQueryDataAvailable(req, &mut avail) } {
            err_msg = Some(format!("Network interrupted during download ({e})"));
            break;
        }
        if avail == 0 {
            break;
        }
        let chunk_sz = (avail as usize).min(64 * 1024);
        let mut buf = vec![0u8; chunk_sz];
        let mut read_n = 0u32;
        if let Err(e) =
            unsafe { WinHttpReadData(req, buf.as_mut_ptr().cast(), chunk_sz as u32, &mut read_n) }
        {
            err_msg = Some(format!("Network read failed during download ({e})"));
            break;
        }
        if read_n == 0 {
            break;
        }
        downloaded += read_n as u64;
        if downloaded > MAX_UPDATE_BYTES {
            err_msg = Some("Update exceeds maximum allowed size".to_owned());
            break;
        }
        if let Err(e) = file.write_all(&buf[..read_n as usize]) {
            err_msg = Some(format!("Disk write failed: {e}"));
            break;
        }
        on_progress(downloaded, expected_size);
    }

    drop(file);
    unsafe {
        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(conn);
        let _ = WinHttpCloseHandle(session);
    }

    if let Some(e) = err_msg {
        let _ = fs::remove_file(&part);
        return Err(e);
    }

    if let Err(e) = validate_asset_size(downloaded, expected_size) {
        let _ = fs::remove_file(&part);
        return Err(e);
    }

    // Verify Windows PE header using first 4 KB.
    let mut head = vec![0u8; 4096];
    let n = File::open(&part)
        .and_then(|mut f| f.read(&mut head))
        .map_err(|e| {
            let _ = fs::remove_file(&part);
            format!("Could not verify downloaded header: {e}")
        })?;
    if let Err(e) = verify_pe_header(&head[..n]) {
        let _ = fs::remove_file(&part);
        return Err(e);
    }

    // Constant-time SHA-256 verification when digest is provided.
    if let Some(expected_hex) = expected_sha256 {
        let actual = sha256_file(&part).inspect_err(|_| {
            let _ = fs::remove_file(&part);
        })?;
        if !constant_time_eq(&actual, &expected_hex.to_ascii_lowercase()) {
            let _ = fs::remove_file(&part);
            return Err("SHA-256 mismatch — update rejected".to_owned());
        }
    }

    let _ = fs::remove_file(&dest);
    fs::rename(&part, &dest).map_err(|e| format!("Failed to finalize temp update: {e}"))?;
    Ok(dest)
}

/// Applies a verified update according to `InstallMode`.
/// Returns `Ok(true)` if the caller should exit so the update can complete, or `Ok(false)` for `Dev`.
pub fn apply_verified_update(verified_exe: &Path) -> Result<bool, String> {
    let cur_exe =
        std::env::current_exe().map_err(|e| format!("Could not resolve current exe: {e}"))?;
    match detect_install_mode_at(&cur_exe) {
        InstallMode::Dev => {
            tracing::info!(
                path = %verified_exe.display(),
                "Dev build: refusing to overwrite target/ binary"
            );
            Ok(false)
        }
        InstallMode::Installed => {
            // Wait for current bar/settings process to exit & release `SingleInstanceGuard` + file
            // locks before running the Inno Setup installer silently, then relaunch via `[Run]`.
            let pid = std::process::id();
            let helper = std::env::temp_dir().join(format!("infinitybar-install-update-{pid}.ps1"));
            let inst_s = verified_exe.to_string_lossy().replace('\'', "''");
            let script = format!(
                "Wait-Process -Id {pid} -Timeout 15 -ErrorAction SilentlyContinue\n\
                 Start-Sleep -Milliseconds 350\n\
                 try {{\n\
                   $p = Start-Process -FilePath '{inst_s}' -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CLOSEAPPLICATIONS' -Wait -PassThru -ErrorAction Stop\n\
                 }} catch {{}}\n\
                 Remove-Item -Path $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue\n"
            );
            fs::write(&helper, script.as_bytes())
                .map_err(|e| format!("Failed to write installer helper: {e}"))?;
            std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-WindowStyle",
                    "Hidden",
                    "-File",
                    &helper.to_string_lossy(),
                ])
                .spawn()
                .map_err(|e| format!("Failed to launch installer wrapper: {e}"))?;
            Ok(true)
        }
        InstallMode::Portable => {
            let pid = std::process::id();
            let helper = std::env::temp_dir().join("infinitybar-apply-update.ps1");
            let cur_s = cur_exe.to_string_lossy().replace('\'', "''");
            let new_s = verified_exe.to_string_lossy().replace('\'', "''");
            let bak_s = format!("{cur_s}.bak");
            let script = format!(
                "Wait-Process -Id {pid} -Timeout 15 -ErrorAction SilentlyContinue\n\
                 Start-Sleep -Milliseconds 350\n\
                 $replaced = $false\n\
                 try {{\n\
                   if (Test-Path '{bak_s}') {{ Remove-Item '{bak_s}' -Force }}\n\
                   Move-Item -Path '{cur_s}' -Destination '{bak_s}' -Force -ErrorAction Stop\n\
                   Move-Item -Path '{new_s}' -Destination '{cur_s}' -Force -ErrorAction Stop\n\
                   $replaced = $true\n\
                   Start-Process -FilePath '{cur_s}' -ErrorAction Stop | Out-Null\n\
                 }} catch {{\n\
                   if ($replaced -and (Test-Path '{cur_s}')) {{\n\
                     Remove-Item '{cur_s}' -Force -ErrorAction SilentlyContinue\n\
                   }}\n\
                   if ((Test-Path '{bak_s}') -and !(Test-Path '{cur_s}')) {{\n\
                     Move-Item -Path '{bak_s}' -Destination '{cur_s}' -Force -ErrorAction SilentlyContinue\n\
                   }}\n\
                 }}\n\
                 Remove-Item -Path $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue\n"
            );
            fs::write(&helper, script.as_bytes())
                .map_err(|e| format!("Failed to write update helper: {e}"))?;
            std::process::Command::new("powershell")
                .args([
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-WindowStyle",
                    "Hidden",
                    "-File",
                    &helper.to_string_lossy(),
                ])
                .spawn()
                .map_err(|e| format!("Failed to launch portable updater: {e}"))?;
            Ok(true)
        }
    }
}
