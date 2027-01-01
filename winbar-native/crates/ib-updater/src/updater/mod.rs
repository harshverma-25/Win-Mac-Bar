//! Native WinBar 3.0 free PixelPerch-style updater: static signed `update.json` manifest,
//! Windows CNG ECDSA P-256 verification, safe download/rollback apply, and install-mode detection.
//!
//! Automated tests perform zero network downloads, installer launches, or file replacements.

pub mod apply;
pub mod component;
pub mod http;
pub mod verify;

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const APP_ID: &str = "{8D6E4A2B-7A1E-4C4B-9F22-6D1C2B3A4E5F}";
pub const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/harshverma-25/infinity-bar/releases/latest";
pub const UPDATE_MANIFEST_URL_X64: &str =
    "https://github.com/harshverma-25/infinity-bar/releases/latest/download/update.json";
pub const UPDATE_MANIFEST_URL_ARM64: &str =
    "https://github.com/harshverma-25/infinity-bar/releases/latest/download/update-arm64.json";
pub const AUTO_CHECK_INTERVAL_SEC: f64 = 3600.0;
const ALLOWED_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// Returns the active manifest feed URL, honoring optional `WINBAR_UPDATE_FEED` for local tests.
pub fn feed_url() -> String {
    if let Ok(custom) = std::env::var("WINBAR_UPDATE_FEED") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            if trimmed.ends_with(".json") {
                return trimmed.to_owned();
            }
            let base = trimmed.trim_end_matches('/');
            let file = if cfg!(target_arch = "aarch64") {
                "update-arm64.json"
            } else {
                "update.json"
            };
            return format!("{base}/{file}");
        }
    }
    if cfg!(target_arch = "aarch64") {
        UPDATE_MANIFEST_URL_ARM64.to_owned()
    } else {
        UPDATE_MANIFEST_URL_X64.to_owned()
    }
}

/// Static signed `update.json` manifest hosted on GitHub Releases (no API rate limits).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateManifest {
    pub version: String,
    pub url: String,
    #[serde(default)]
    pub portable_url: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub portable_size: u64,
    #[serde(default)]
    pub portable_sha256: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub signature: String,
    #[serde(default)]
    pub signature_v2: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMode {
    Installed,
    Portable,
    Dev,
}

/// Detects installation mode strictly from executable path & sibling `unins000.exe`.
pub fn detect_install_mode_at(exe_path: &Path) -> InstallMode {
    let s = exe_path.to_string_lossy().to_ascii_lowercase();
    if s.contains("\\target\\debug\\") || s.contains("\\target\\release\\") {
        return InstallMode::Dev;
    }
    if let Some(dir) = exe_path.parent()
        && dir.join("unins000.exe").exists()
    {
        return InstallMode::Installed;
    }
    InstallMode::Portable
}

/// Extracts numeric core version components (`"v2.0.3-rc.1"` → `[2, 0, 3]`), ignoring
/// SemVer prerelease (`-...`) and build metadata (`+...`) suffixes (UPD-05).
pub fn parse_version(raw: &str) -> Vec<u64> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in core.chars() {
        if ch.is_ascii_digit() {
            cur.push(ch);
        } else if !cur.is_empty() {
            if let Ok(v) = cur.parse::<u64>() {
                out.push(v);
            }
            cur.clear();
        }
    }
    if !cur.is_empty()
        && let Ok(v) = cur.parse::<u64>()
    {
        out.push(v);
    }
    if out.is_empty() { vec![0] } else { out }
}

/// Returns `true` when `raw` carries a SemVer prerelease suffix (e.g. `3.0.0-rc.1`).
fn has_prerelease(raw: &str) -> bool {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let no_build = trimmed.split('+').next().unwrap_or(trimmed);
    no_build.contains('-')
}

/// Compares release tag versions with zero-padding and SemVer prerelease precedence (UPD-05):
/// `3.0.0-rc.1` is NOT newer than `3.0.0`.
pub fn is_newer_version(remote_tag: &str, current_ver: &str) -> bool {
    let r = parse_version(remote_tag);
    let c = parse_version(current_ver);
    let n = r.len().max(c.len());
    for i in 0..n {
        let rv = *r.get(i).unwrap_or(&0);
        let cv = *c.get(i).unwrap_or(&0);
        if rv != cv {
            return rv > cv;
        }
    }
    // Equal core versions: stable release beats prerelease.
    has_prerelease(current_ver) && !has_prerelease(remote_tag)
}

/// Validates that an update download URL uses HTTPS, an allowlisted GitHub host, and `.exe`.
pub fn validate_download_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .ok_or_else(|| "Update URL must use HTTPS".to_owned())?;
    let host_and_path = rest.split(['?', '#']).next().unwrap_or(rest);
    let (host_raw, path) = host_and_path
        .split_once('/')
        .ok_or_else(|| "Update URL missing path".to_owned())?;
    let host = host_raw.split(':').next().unwrap_or(host_raw);
    let host_low = host.to_ascii_lowercase();
    if !ALLOWED_HOSTS.contains(&host_low.as_str()) {
        return Err(format!("Untrusted update host: {host}"));
    }
    if !path.to_ascii_lowercase().ends_with(".exe") {
        return Err("Update asset must be an .exe binary".to_owned());
    }
    Ok(())
}

/// Validates a download URL allowing plain HTTP ONLY on `127.0.0.1` loopback (tests/debug builds).
pub fn validate_download_url_allow_loopback(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    #[cfg(any(test, debug_assertions))]
    if let Some(rest) = trimmed.strip_prefix("http://") {
        let no_qf = rest.split(['?', '#']).next().unwrap_or(rest);
        let (host_port, path) = no_qf.split_once('/').unwrap_or((no_qf, ""));
        let host = host_port.split(':').next().unwrap_or(host_port);
        if host == "127.0.0.1" && path.to_ascii_lowercase().ends_with(".exe") {
            return Ok(());
        }
        return Err("Non-loopback HTTP update URLs are forbidden".to_owned());
    }
    validate_download_url(trimmed)
}

/// Validates any intermediate or final HTTPS URL host against `ALLOWED_HOSTS` (or loopback HTTP in dev/test).
pub fn validate_redirect_host(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    #[cfg(any(test, debug_assertions))]
    if let Some(rest) = trimmed.strip_prefix("http://") {
        let host_port = rest.split(['/', '?', '#']).next().unwrap_or(rest);
        let host = host_port.split(':').next().unwrap_or(host_port);
        if host == "127.0.0.1" {
            return Ok(());
        }
        return Err("Non-loopback HTTP redirect forbidden".to_owned());
    }
    let rest = trimmed
        .strip_prefix("https://")
        .ok_or_else(|| "Redirect target must use HTTPS".to_owned())?;
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host_port.split(':').next().unwrap_or(host_port);
    if ALLOWED_HOSTS.contains(&host.to_ascii_lowercase().as_str()) {
        Ok(())
    } else {
        Err(format!("Untrusted redirect host: {host}"))
    }
}

/// Verifies Windows PE header signature (`MZ` + `e_lfanew` + `PE\0\0`).
pub fn verify_pe_header(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 0x40 {
        return Err("File too small to be a valid PE executable".to_owned());
    }
    if &bytes[0..2] != b"MZ" {
        return Err("Missing MZ DOS header".to_owned());
    }
    let pe_off = u32::from_le_bytes([bytes[0x3C], bytes[0x3D], bytes[0x3E], bytes[0x3F]]) as usize;
    let Some(pe_end) = pe_off.checked_add(4) else {
        return Err("PE header offset overflow".to_owned());
    };
    if pe_end > bytes.len() {
        return Err("PE header offset out of bounds".to_owned());
    }
    if &bytes[pe_off..pe_end] != b"PE\0\0" {
        return Err("Missing PE\\0\\0 signature".to_owned());
    }
    Ok(())
}

/// Normalizes a GitHub Releases `"sha256:<64 hex chars>"` digest string.
pub fn parse_sha256_digest(raw: &str) -> Result<String, String> {
    let stripped = raw
        .trim()
        .to_ascii_lowercase()
        .strip_prefix("sha256:")
        .map(str::to_owned)
        .unwrap_or_else(|| raw.trim().to_ascii_lowercase());
    if stripped.len() != 64 || !stripped.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid SHA-256 digest format".to_owned());
    }
    Ok(stripped)
}

/// Constant-time string comparison for digest verification.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn validate_asset_size(actual: u64, expected: u64) -> Result<(), String> {
    if actual == 0 {
        return Err("Downloaded update is empty".to_owned());
    }
    if expected > 0 && actual != expected {
        return Err(format!("Size mismatch: got {actual}, expected {expected}"));
    }
    Ok(())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateCheckState {
    pub last_check: f64,
    pub skipped_version: String,
}

impl UpdateCheckState {
    #[allow(dead_code)]
    pub fn should_auto_check(&self, now_sec: f64) -> bool {
        (now_sec - self.last_check) >= AUTO_CHECK_INTERVAL_SEC
    }

    pub fn should_show_tag(&self, tag: &str) -> bool {
        let clean = tag.trim().trim_start_matches(['v', 'V']);
        let skip = self.skipped_version.trim().trim_start_matches(['v', 'V']);
        !clean.is_empty() && !clean.eq_ignore_ascii_case(skip)
    }

    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::config::storage::atomic_write_text(path, &json, false).map_err(std::io::Error::other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_matches_v2_rules() {
        assert!(is_newer_version("v3.0.1", "3.0.0"));
        assert!(is_newer_version("v2.1", "2.0.9"));
        assert!(!is_newer_version("v2.0.3", "2.0.3"));
        assert!(!is_newer_version("v2.0.2", "2.0.3"));
        // SemVer prerelease precedence (UPD-05).
        assert!(!is_newer_version("3.0.0-rc.1", "3.0.0"));
        assert!(is_newer_version("3.0.0", "3.0.0-rc.1"));
        assert!(!is_newer_version("3.0.0-beta.2", "3.0.0-beta.2"));
    }

    #[test]
    fn validates_https_github_urls_and_rejects_unsafe_ones() {
        assert!(
            validate_download_url(
                "https://github.com/harshverma-25/infinity-bar/releases/download/v3.0.0/InfinityBar-Setup.exe"
            )
            .is_ok()
        );
        assert!(validate_download_url("http://github.com/a/b/WinBar.exe").is_err());
        assert!(validate_download_url("https://evil.example/WinBar.exe").is_err());
        assert!(validate_download_url("https://github.com/a/b/WinBar.zip").is_err());
    }

    #[test]
    fn verifies_pe_header_digest_size_and_install_mode() {
        let mut fake_pe = vec![0u8; 0x80];
        fake_pe[0..2].copy_from_slice(b"MZ");
        fake_pe[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        fake_pe[0x40..0x44].copy_from_slice(b"PE\0\0");
        assert!(verify_pe_header(&fake_pe).is_ok());
        assert!(verify_pe_header(b"not a pe").is_err());

        let d = parse_sha256_digest(&format!("sha256:{}", "a".repeat(64))).unwrap();
        assert!(constant_time_eq(&d, &"a".repeat(64)));
        assert!(!constant_time_eq(&d, &"b".repeat(64)));
        assert!(validate_asset_size(100, 100).is_ok());
        assert!(validate_asset_size(0, 100).is_err());
        assert!(validate_asset_size(99, 100).is_err());

        assert_eq!(
            detect_install_mode_at(Path::new(
                r"H:\Project\WinBar\winbar-native\target\release\winbar-native.exe"
            )),
            InstallMode::Dev
        );
    }
}
