//! Transport for the official yt-dlp release assets, separate from app updates.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::validate_redirect_host;
use crate::media::ytdlp::{InstallError, report_download_progress};

const RELEASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/";
const VERSIONED_RELEASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/download/";

fn pin_release_from_redirect(url: &str, location: &str) {
    if !url.starts_with(RELEASE) {
        return;
    }
    let Some(versioned) = location.strip_prefix(VERSIONED_RELEASE) else {
        return;
    };
    let Some((tag, asset)) = versioned.split_once('/') else {
        return;
    };
    if tag.is_empty()
        || !tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        || !matches!(asset, "yt-dlp.exe" | "SHA2-256SUMS")
    {
        return;
    }
    let base = format!("{VERSIONED_RELEASE}{tag}/");
    if let Ok(mut slot) = crate::media::ytdlp::release_base().lock() {
        *slot = Some(base);
        tracing::info!(release = tag, "Pinned yt-dlp assets to one release version");
    }
}

fn system_curl() -> Result<PathBuf, String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    }
    let mut buffer = [0; 260];
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err("Could not locate the Windows system directory".to_owned());
    }
    use std::os::windows::ffi::OsStringExt;
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len])).join("curl.exe"))
}

fn release_host(url: &str) -> Result<&str, String> {
    let (host, _) = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
        .ok_or("yt-dlp release URL must use HTTPS")?;
    // Require a bare DNS name so curl and the allowlist cannot disagree about
    // credentials, ports, escaped authority text, or backslashes.
    if host.is_empty()
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')
    {
        return Err("Invalid yt-dlp release host".to_owned());
    }
    validate_redirect_host(url)?;
    Ok(host)
}

fn content_length(headers: &str) -> Option<Option<u64>> {
    let response = headers.trim_end().rsplit("\r\n\r\n").next()?;
    let mut lines = response.lines();
    let status = lines.next()?;
    if status.split_whitespace().nth(1)? != "200"
        || status
            .to_ascii_lowercase()
            .contains("connection established")
    {
        return None;
    }
    Some(
        lines
            .filter_map(|line| line.split_once(':'))
            .find_map(|(name, value)| {
                if name.eq_ignore_ascii_case("content-length") {
                    value
                        .trim()
                        .parse::<u64>()
                        .ok()
                        .filter(|&length| length != 0)
                } else {
                    None
                }
            }),
    )
}

fn transfer(
    asset: &str,
    dest: &Path,
    limit: &str,
    headers: Option<&Path>,
) -> Result<(), InstallError> {
    let curl = system_curl()?;
    let cancel = crate::media::ytdlp::ytdlp_cancel_flag();
    let pinned = crate::media::ytdlp::release_base()
        .lock()
        .ok()
        .and_then(|base| base.clone());
    let mut url = pinned
        .map(|base| format!("{base}{asset}"))
        .unwrap_or_else(|| format!("{RELEASE}{asset}"));
    for hop in 0..=5 {
        if cancel.load(Ordering::Acquire) {
            return Err("yt-dlp download cancelled".into());
        }
        let host = release_host(&url)?;
        let mut command = Command::new(&curl);
        if let Some(headers) = headers {
            let _ = fs::remove_file(headers);
            let _ = fs::remove_file(dest);
            command.arg("--dump-header").arg(headers);
        }
        command
            .args([
                "--disable",
                "--silent",
                "--globoff",
                "--proto",
                "=https",
                "--connect-timeout",
                "12",
                "--max-time",
                "75",
                "--max-filesize",
                limit,
                "--write-out",
                "%{http_code}\n%{redirect_url}",
                "--output",
            ])
            .arg(dest)
            .args(["--", &url])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(0x0800_0000);
        let (mut child, job) = crate::media::process::spawn(&mut command)
            .map_err(|error| format!("Could not launch Windows HTTPS client: {error}"))?;
        let mut stdout = child.stdout.take();
        let mut stderr = child.stderr.take();
        let mut output = Vec::new();
        let mut stderr_bytes = Vec::new();
        let mut drain = || {
            if let Some(pipe) = &mut stdout {
                crate::media::process::read_available(pipe, &mut output, 16 * 1024);
            }
            if let Some(pipe) = &mut stderr {
                crate::media::process::read_available(pipe, &mut stderr_bytes, 4 * 1024);
            }
        };
        let mut final_response = None;
        let mut last_bytes = 0;
        let status = loop {
            drain();
            if let Some(headers) = headers {
                if final_response.is_none() {
                    final_response = fs::read_to_string(headers)
                        .ok()
                        .and_then(|text| content_length(&text));
                }
                if let Some(total) = final_response
                    && let Ok(metadata) = fs::metadata(dest)
                    && metadata.len() != last_bytes
                {
                    last_bytes = metadata.len();
                    report_download_progress(last_bytes, total);
                }
            }
            if cancel.load(Ordering::Acquire) || crate::media::process::shutting_down() {
                return Err("yt-dlp download cancelled".into());
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(error) => {
                    return Err(format!("Could not wait for Windows HTTPS client: {error}").into());
                }
            }
        };
        drop(job);
        drain();
        let output = String::from_utf8_lossy(&output);
        let (code, location) = output.split_once('\n').unwrap_or((&output, ""));
        tracing::info!(asset, %host, hop, http_status = code.trim(), exit = ?status.code(), "yt-dlp HTTP response");
        if !status.success() {
            let err_code = status.code();
            let raw_err = String::from_utf8_lossy(&stderr_bytes);
            let detail = sanitize_curl_error(err_code, &raw_err);
            tracing::warn!(asset, %host, exit = ?err_code, detail = %detail, "yt-dlp curl error");
            return Err(InstallError {
                message: format!("yt-dlp transfer from {host} failed: {detail}"),
                transient: matches!(err_code, Some(5 | 6 | 7 | 18 | 28 | 52 | 55 | 56 | 92)),
            });
        }
        match code.trim() {
            "200" => return Ok(()),
            "301" | "302" | "303" | "307" | "308" if !location.trim().is_empty() => {
                pin_release_from_redirect(&url, location.trim());
                url = location.trim().to_owned();
            }
            code => {
                return Err(InstallError {
                    message: format!("yt-dlp transfer from {host} returned HTTP {code}"),
                    transient: matches!(code, "408" | "429" | "500" | "502" | "503" | "504"),
                });
            }
        }
    }
    Err("Too many yt-dlp release redirects".into())
}

fn sanitize_curl_error(code: Option<i32>, raw_stderr: &str) -> String {
    let category = match code {
        Some(5) => "proxy resolution failed",
        Some(6) => "could not resolve host (check internet/DNS)",
        Some(7) => "connection failed (network or firewall)",
        Some(28) => "connection timed out",
        Some(35 | 51 | 58 | 60 | 77 | 83) => "TLS/certificate verification failed",
        _ => "",
    };
    let line = raw_stderr.lines().next().unwrap_or("").trim();
    // Redact any embedded credentials in URLs (e.g. `https://user:pass@proxy`).
    let redacted = if let Some(at_pos) = line.find('@') {
        if let Some(scheme_end) = line[..at_pos].find("://") {
            format!("{}***@{}", &line[..scheme_end + 3], &line[at_pos + 1..])
        } else {
            line.to_owned()
        }
    } else {
        line.to_owned()
    };
    let clipped: String = redacted.chars().take(160).collect();
    match (category.is_empty(), clipped.is_empty()) {
        (false, false) => format!("{category} ({clipped})"),
        (false, true) => category.to_owned(),
        (true, false) => clipped,
        (true, true) => format!("curl exit {:?}", code),
    }
}

pub fn fetch_ytdlp_checksums(url: &str) -> Result<String, InstallError> {
    let asset = "SHA2-256SUMS";
    if url.strip_prefix(RELEASE) != Some(asset) {
        return Err("Unexpected yt-dlp checksum URL".into());
    }
    *crate::media::ytdlp::release_base()
        .lock()
        .map_err(|_| "Could not reset yt-dlp release selection")? = None;
    let temp = std::env::temp_dir().join(format!("InfinityBar-ytdlp-{}.txt", std::process::id()));
    let result = transfer(asset, &temp, "65536", None).and_then(|()| {
        if crate::media::ytdlp::release_base()
            .lock()
            .map_err(|_| "Could not read pinned yt-dlp release")?
            .is_none()
        {
            return Err("GitHub did not provide a versioned yt-dlp release URL".into());
        }
        fs::read_to_string(&temp)
            .map_err(|e| format!("Read official yt-dlp checksum list: {e}").into())
    });
    let _ = fs::remove_file(temp);
    result
}

pub fn download_ytdlp(url: &str) -> Result<PathBuf, InstallError> {
    let asset = "yt-dlp.exe";
    if url.strip_prefix(RELEASE) != Some(asset) {
        return Err("Unexpected yt-dlp executable URL".into());
    }
    let temp =
        std::env::temp_dir().join(format!("InfinityBar-ytdlp-{}.download", std::process::id()));
    let headers = temp.with_extension("headers");
    let result = transfer(asset, &temp, "67108864", Some(&headers));
    let _ = fs::remove_file(&headers);
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map(|()| temp)
}

#[cfg(test)]
mod tests {
    use super::release_host;

    #[test]
    fn yt_dlp_redirects_require_unambiguous_github_https_authority() {
        assert!(release_host("https://release-assets.githubusercontent.com/asset").is_ok());
        assert!(release_host("https://github.com/yt-dlp").is_ok());
        for url in [
            "http://github.com/yt-dlp",
            "https://github.com:secret@other.example/asset",
            "https://github.com:443/asset",
            "https://github.com.other.example/asset",
            "https://github.com%40other.example/asset",
        ] {
            assert!(release_host(url).is_err(), "{url}");
        }
    }
}
