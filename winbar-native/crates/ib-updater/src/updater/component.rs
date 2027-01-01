//! Transport for the official yt-dlp release assets, separate from app updates.

use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::{constant_time_eq, validate_redirect_host, verify::sha256_file, verify_pe_header};

const RELEASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/";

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

fn transfer(asset: &str, dest: &Path, limit: &str) -> Result<(), String> {
    let curl = system_curl()?;
    let cancel = crate::media::ytdlp::ytdlp_cancel_flag();
    let mut url = format!("{RELEASE}{asset}");
    for hop in 0..=5 {
        if cancel.load(Ordering::Acquire) {
            return Err("yt-dlp download cancelled".to_owned());
        }
        let host = release_host(&url)?;
        let mut child = Command::new(&curl)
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
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| format!("Could not launch Windows HTTPS client: {e}"))?;
        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Could not capture yt-dlp HTTP response".to_owned());
        };
        let response = std::thread::spawn(move || {
            let mut buf = Vec::new();
            stdout
                .by_ref()
                .take(16 * 1024)
                .read_to_end(&mut buf)
                .map(|_| buf)
        });
        let status = loop {
            if cancel.load(Ordering::Acquire) {
                let _ = child.kill();
                let _ = child.wait();
                break Err("yt-dlp download cancelled".to_owned());
            }
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(format!("Could not wait for Windows HTTPS client: {e}"));
                }
            }
        };
        let output = response
            .join()
            .map_err(|_| "yt-dlp HTTP output reader failed")?
            .map_err(|e| format!("Could not read yt-dlp HTTP response: {e}"))?;
        let output = String::from_utf8_lossy(&output);
        let (code, location) = output.split_once('\n').unwrap_or((&output, ""));
        let status = status?;
        tracing::info!(asset, %host, hop, http_status = code.trim(), exit = ?status.code(), "yt-dlp HTTP response");
        if !status.success() {
            return Err(format!("yt-dlp transfer from {host} failed: curl {status}"));
        }
        match code.trim() {
            "200" => return Ok(()),
            "301" | "302" | "303" | "307" | "308" if !location.trim().is_empty() => {
                url = location.trim().to_owned();
            }
            code => return Err(format!("yt-dlp transfer from {host} returned HTTP {code}")),
        }
    }
    Err("Too many yt-dlp release redirects".to_owned())
}

pub fn fetch_ytdlp_checksums(url: &str) -> Result<String, String> {
    let asset = "SHA2-256SUMS";
    if url.strip_prefix(RELEASE) != Some(asset) {
        return Err("Unexpected yt-dlp checksum URL".to_owned());
    }
    let temp = std::env::temp_dir().join(format!("InfinityBar-ytdlp-{}.txt", std::process::id()));
    let result = transfer(asset, &temp, "65536").and_then(|()| {
        fs::read_to_string(&temp).map_err(|e| format!("Read official yt-dlp checksum list: {e}"))
    });
    let _ = fs::remove_file(temp);
    result
}

pub fn download_ytdlp(url: &str, _: &str, expected: Option<&str>) -> Result<PathBuf, String> {
    let asset = "yt-dlp.exe";
    if url.strip_prefix(RELEASE) != Some(asset) {
        return Err("Unexpected yt-dlp executable URL".to_owned());
    }
    let expected = expected.ok_or("Official yt-dlp checksum is required")?;
    let temp =
        std::env::temp_dir().join(format!("InfinityBar-ytdlp-{}.download", std::process::id()));
    let result = transfer(asset, &temp, "67108864").and_then(|()| {
        let mut header = Vec::with_capacity(4096);
        fs::File::open(&temp)
            .and_then(|file| file.take(4096).read_to_end(&mut header))
            .map_err(|e| format!("Read downloaded yt-dlp PE header: {e}"))?;
        verify_pe_header(&header)?;
        if !constant_time_eq(&sha256_file(&temp)?, expected) {
            return Err("Official yt-dlp checksum mismatch".to_owned());
        }
        tracing::info!(asset, "Downloaded yt-dlp passed PE and SHA-256 validation");
        Ok(())
    });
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
