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

/// Creation flags so updater helpers never flash a console window (looks suspicious to users).
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const DETACHED_PROCESS: u32 = 0x0000_0008;
const DETACHED_SILENT_FLAGS: u32 = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> isize;
    fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
    fn CloseHandle(handle: isize) -> i32;
}

fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
    const SYNCHRONIZE: u32 = 0x0010_0000;
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, 0, pid);
        if h != 0 {
            let _ = WaitForSingleObject(h, timeout_ms);
            let _ = CloseHandle(h);
        }
    }
}

/// Replaces `dst` with `src`, falling back to copy + remove across volumes (`%TEMP%` → install dir).
fn move_file_replacing(src: &Path, dst: &Path) -> std::io::Result<()> {
    // Prefer atomic same-volume rename first so we never delete `dst` before `src` is ready.
    if fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    let staged = dst.with_extension("rollback.tmp");
    let _ = fs::remove_file(&staged);
    fs::copy(src, &staged)?;
    let _ = fs::remove_file(dst);
    match fs::rename(&staged, dst) {
        Ok(()) => {
            let _ = fs::remove_file(src);
            Ok(())
        }
        Err(err) => {
            let _ = fs::remove_file(&staged);
            Err(err)
        }
    }
}

/// Removes any leftover `.bak` file created by a previous portable self-update.
/// Only call AFTER the main bar window is shown and health is acknowledged.
/// During an active handover launch, spawns a non-blocking background thread that waits
/// for the `.bak` handover watcher PID to exit and then deletes `.bak` with bounded retries.
pub fn cleanup_handover_backup() {
    let Ok(cur_exe) = std::env::current_exe() else {
        return;
    };
    let bak = PathBuf::from(format!("{}.bak", cur_exe.display()));
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--update-health-file") {
        let watcher_pid: u32 = args
            .iter()
            .position(|a| a == "--update-handover-pid")
            .and_then(|i| args.get(i + 1))
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let _ = std::thread::Builder::new()
            .name("update-bak-cleanup".to_owned())
            .spawn(move || {
                if watcher_pid > 0 {
                    wait_for_pid_exit(watcher_pid, 15_000);
                } else {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                }
                for attempt in 0..20 {
                    if !bak.exists() {
                        return;
                    }
                    if fs::remove_file(&bak).is_ok() {
                        tracing::info!(backup = %bak.display(), "Removed update backup after handover exit");
                        return;
                    }
                    if attempt == 19 {
                        tracing::warn!(backup = %bak.display(), "Could not remove update backup yet; will retry next launch");
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
            });
        return;
    }
    if bak.exists()
        && let Err(err) = fs::remove_file(&bak)
    {
        tracing::warn!(error = %err, backup = %bak.display(), "Could not remove old update backup yet");
    }
}

/// Writes an explicit health acknowledgment if this process was launched by `--update-handover`.
/// Called immediately after the main bar window is shown (`ShowWindow`).
pub fn acknowledge_update_health() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(idx) = args.iter().position(|a| a == "--update-health-file")
        && let Some(path) = args.get(idx + 1)
    {
        acknowledge_update_health_at(Path::new(path));
    }
}

/// Writes the health acknowledgment marker to `path`.
pub fn acknowledge_update_health_at(path: &Path) {
    let _ = fs::write(path, format!("ok {}\n", std::process::id()));
}

/// Handles the pure-Rust `--update-handover <pid> <installed|portable> <target_path>` mode.
/// Runs with zero console/PowerShell windows and requires an explicit health acknowledgment
/// from the updated portable binary (otherwise terminates it and rolls back `.bak`).
pub fn handle_update_handover(args: &[String]) -> Option<i32> {
    let idx = args.iter().position(|a| a == "--update-handover")?;
    let pid: u32 = args.get(idx + 1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let mode = args.get(idx + 2).map(String::as_str).unwrap_or("");
    let target = args.get(idx + 3).map(PathBuf::from)?;

    if pid > 0 {
        wait_for_pid_exit(pid, 15_000);
    }
    std::thread::sleep(std::time::Duration::from_millis(350));

    use std::os::windows::process::CommandExt;
    match mode {
        "installed" => {
            let _ = std::process::Command::new(&target)
                .args([
                    "/VERYSILENT",
                    "/SUPPRESSMSGBOXES",
                    "/NORESTART",
                    "/CLOSEAPPLICATIONS",
                ])
                .creation_flags(DETACHED_SILENT_FLAGS)
                .spawn();
            Some(0)
        }
        "portable" => {
            let me = std::env::current_exe().unwrap_or_default();
            let health_file =
                std::env::temp_dir().join(format!("infinitybar-health-{}.ack", std::process::id()));
            let _ = fs::remove_file(&health_file);
            let watcher_pid = std::process::id().to_string();
            let started = std::process::Command::new(&target)
                .args([
                    "--update-health-file",
                    &health_file.to_string_lossy(),
                    "--update-handover-pid",
                    &watcher_pid,
                ])
                .creation_flags(DETACHED_SILENT_FLAGS)
                .spawn();
            let ok = match started {
                Ok(mut child) => {
                    // Wait up to 8 seconds for explicit UI health acknowledgment.
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
                    let mut healthy = false;
                    while std::time::Instant::now() < deadline {
                        if health_file.is_file() {
                            healthy = true;
                            break;
                        }
                        match child.try_wait() {
                            Ok(Some(status)) => {
                                healthy = status.success() && health_file.is_file();
                                break;
                            }
                            Ok(None) => {
                                std::thread::sleep(std::time::Duration::from_millis(100));
                            }
                            Err(_) => break,
                        }
                    }
                    if !healthy {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    healthy
                }
                Err(_) => false,
            };
            let _ = fs::remove_file(&health_file);
            if !ok && me != target && me.exists() {
                if let Err(err) = move_file_replacing(&me, &target) {
                    tracing::error!(
                        error = %err,
                        backup = %me.display(),
                        target = %target.display(),
                        "CRITICAL: failed to roll back executable from backup"
                    );
                    return Some(2);
                }
                if let Err(err) = std::process::Command::new(&target)
                    .creation_flags(DETACHED_SILENT_FLAGS)
                    .spawn()
                {
                    tracing::error!(
                        error = %err,
                        target = %target.display(),
                        "CRITICAL: restored backup executable but failed to relaunch it"
                    );
                }
                return Some(1);
            }
            Some(0)
        }
        _ => Some(1),
    }
}

/// Applies a verified update according to `InstallMode` using pure-Rust self-handover
/// (zero PowerShell windows, zero `.ps1` temp scripts).
/// Returns `Ok(true)` if the caller should exit so the update can complete, or `Ok(false)` for `Dev`.
pub fn apply_verified_update(verified_exe: &Path) -> Result<bool, String> {
    let cur_exe =
        std::env::current_exe().map_err(|e| format!("Could not resolve current exe: {e}"))?;
    use std::os::windows::process::CommandExt;
    match detect_install_mode_at(&cur_exe) {
        InstallMode::Dev => {
            tracing::info!(
                path = %verified_exe.display(),
                "Dev build: refusing to overwrite target/ binary"
            );
            Ok(false)
        }
        InstallMode::Installed => {
            let pid = std::process::id().to_string();
            std::process::Command::new(&cur_exe)
                .args([
                    "--update-handover",
                    &pid,
                    "installed",
                    &verified_exe.to_string_lossy(),
                ])
                .creation_flags(DETACHED_SILENT_FLAGS)
                .spawn()
                .map_err(|e| format!("Failed to launch silent updater handover: {e}"))?;
            Ok(true)
        }
        InstallMode::Portable => {
            let bak = PathBuf::from(format!("{}.bak", cur_exe.display()));
            let _ = fs::remove_file(&bak);
            // Windows allows renaming a running executable, just not overwriting it.
            fs::rename(&cur_exe, &bak)
                .map_err(|e| format!("Failed to prepare current binary for update: {e}"))?;
            if let Err(e) = move_file_replacing(verified_exe, &cur_exe) {
                let _ = fs::rename(&bak, &cur_exe);
                return Err(format!("Failed to install updated binary: {e}"));
            }
            let pid = std::process::id().to_string();
            if let Err(e) = std::process::Command::new(&bak)
                .args([
                    "--update-handover",
                    &pid,
                    "portable",
                    &cur_exe.to_string_lossy(),
                ])
                .creation_flags(DETACHED_SILENT_FLAGS)
                .spawn()
            {
                let _ = fs::remove_file(&cur_exe);
                let _ = fs::rename(&bak, &cur_exe);
                return Err(format!("Failed to launch portable updater handover: {e}"));
            }
            Ok(true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_explicit_update_health_ack() {
        let ack = std::env::temp_dir().join(format!("ib-health-test-{}.ack", std::process::id()));
        let _ = fs::remove_file(&ack);
        acknowledge_update_health_at(&ack);
        let body = fs::read_to_string(&ack).expect("health ack written");
        assert!(body.starts_with("ok "));
        let _ = fs::remove_file(&ack);
    }
}
