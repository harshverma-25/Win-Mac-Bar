//! YouTube search, 3-tier stream resolution, Radio Mix (`RD<ID>`), caching & preloading.
//!
//! Matches WinBar V2 (`winbar/services/local_player.py`):
//! - Prefers the warm persistent `yt_dlp` Python worker (`ytdlp_worker`) for fast repeat calls.
//! - Falls back cleanly to standalone `yt-dlp.exe` CLI with `CREATE_NO_WINDOW` and 20 s timeout.
//! - Exact V2 caches: Search (`30`), Stream (`40`, `30 min` TTL), Thumb (`64`), deduplicated preloads.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use crate::media::ytdlp_worker::ResolvedStream;
use crate::media::{TrackInfo, TrackSource};
use crate::services::ServiceOutcome;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const YTDLP_TIMEOUT: Duration = Duration::from_secs(20);
pub const STREAM_TTL: Duration = Duration::from_secs(30 * 60);
const MAX_SEARCH_CACHE: usize = 30;
const MAX_STREAM_CACHE: usize = 40;
const MAX_THUMB_CACHE: usize = 64;

const AUDIO_FORMAT_T0: &str = "bestaudio[ext=m4a][protocol=https]/bestaudio[acodec^=mp4a][protocol=https]/bestaudio[protocol=https]/bestaudio[ext=m4a]/bestaudio";
const AUDIO_FORMAT_T1: &str = "bestaudio[ext=webm][protocol=https]/bestaudio[acodec=opus][protocol=https]/bestaudio[protocol=https]/bestaudio";
const AUDIO_FORMAT_T2: &str =
    "worstaudio[ext=m4a][protocol=https]/worstaudio[protocol=https]/bestaudio";

struct BoundedCache<V> {
    map: HashMap<String, V>,
    order: VecDeque<String>,
    cap: usize,
}

impl<V> BoundedCache<V> {
    fn new(cap: usize) -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
            cap,
        }
    }

    fn get(&self, key: &str) -> Option<&V> {
        self.map.get(key)
    }

    fn remove(&mut self, key: &str) {
        self.map.remove(key);
        self.order.retain(|k| k != key);
    }

    fn insert(&mut self, key: String, val: V) {
        if !self.map.contains_key(&key) {
            if self.map.len() >= self.cap
                && let Some(oldest) = self.order.pop_front()
            {
                self.map.remove(&oldest);
            }
            self.order.push_back(key.clone());
        }
        self.map.insert(key, val);
    }
}

fn search_cache() -> &'static Mutex<BoundedCache<Vec<TrackInfo>>> {
    static C: OnceLock<Mutex<BoundedCache<Vec<TrackInfo>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(BoundedCache::new(MAX_SEARCH_CACHE)))
}

fn stream_cache() -> &'static Mutex<BoundedCache<(ResolvedStream, Instant)>> {
    static C: OnceLock<Mutex<BoundedCache<(ResolvedStream, Instant)>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(BoundedCache::new(MAX_STREAM_CACHE)))
}

fn thumb_cache() -> &'static Mutex<BoundedCache<Vec<u8>>> {
    static C: OnceLock<Mutex<BoundedCache<Vec<u8>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(BoundedCache::new(MAX_THUMB_CACHE)))
}

fn inflight_preloads() -> &'static Mutex<HashSet<String>> {
    static S: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashSet::new()))
}

fn inflight_thumbs() -> &'static Mutex<HashSet<String>> {
    static S: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Validates that `url` uses strictly `http://` or `https://` with a non-empty host.
pub fn is_valid_http_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.contains('\n') || trimmed.contains('\r') || trimmed.contains(' ') {
        return false;
    }
    let rest = if let Some(r) = trimmed.strip_prefix("https://") {
        r
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    !rest.is_empty() && !rest.starts_with('/')
}

/// Extracts an 11-character YouTube video ID from `youtube.com`/`youtu.be` URLs only.
pub fn extract_video_id(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    let is_yt = lower.contains("://youtube.com/")
        || lower.contains("://www.youtube.com/")
        || lower.contains("://m.youtube.com/")
        || lower.contains("://music.youtube.com/")
        || lower.contains("://youtu.be/");
    if !is_yt {
        return None;
    }
    for marker in ["?v=", "&v=", "youtu.be/", "/shorts/"] {
        if let Some(idx) = url.find(marker) {
            let tail = &url[idx + marker.len()..];
            let id: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if id.len() == 11 {
                return Some(id);
            }
        }
    }
    None
}

/// Checks if a fresh stream cache entry exists (0 ms playback hit!).
pub fn get_cached_stream(video_url: &str) -> Option<ResolvedStream> {
    let c = stream_cache().lock().ok()?;
    let (res, ts) = c.get(video_url)?;
    if ts.elapsed() < STREAM_TTL {
        Some(res.clone())
    } else {
        None
    }
}

/// Drops any cached stream URL for `video_url` (used before `Retry` or reconnect).
pub fn invalidate_stream_cache(video_url: &str) {
    if let Ok(mut c) = stream_cache().lock() {
        c.remove(video_url);
    }
}

/// Reads cached thumbnail bytes if already downloaded.
pub fn get_cached_thumb(url: &str) -> Option<Vec<u8>> {
    thumb_cache().lock().ok()?.get(url).cloned()
}

/// Stores thumbnail bytes in the bounded memory cache.
pub fn store_cached_thumb(url: String, bytes: Vec<u8>) {
    if let Ok(mut c) = thumb_cache().lock() {
        c.insert(url, bytes);
    }
}

/// Returns the user-local managed `yt-dlp.exe` path (`~/.winbar-v3-dev/bin/yt-dlp.exe`).
pub fn managed_ytdlp_path() -> Option<PathBuf> {
    let profile = std::env::var_os("USERPROFILE")?;
    Some(
        PathBuf::from(profile)
            .join(crate::app::DEV_DATA_DIR_NAME)
            .join("bin")
            .join("yt-dlp.exe"),
    )
}

/// Official standalone Windows `yt-dlp.exe` release download URL (GitHub HTTPS).
const YTDLP_DOWNLOAD_URL: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";

type YtdlpDownloader = fn(&str, &str) -> Result<PathBuf, String>;
static YTDLP_DOWNLOADER: OnceLock<YtdlpDownloader> = OnceLock::new();

/// Registers the HTTPS download callback used by `ensure_ytdlp_exe()` when `yt-dlp.exe` is missing.
pub fn register_ytdlp_downloader(f: YtdlpDownloader) {
    let _ = YTDLP_DOWNLOADER.set(f);
}

/// Locates `yt-dlp.exe` without spawning a shell: checks `PATH`, executable siblings,
/// parent `.venv\Scripts\yt-dlp.exe`, managed user dir, WinGet packages, Python `Scripts`,
/// and common per-user install directories.
pub fn find_ytdlp_exe() -> Option<PathBuf> {
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let cand = dir.join("yt-dlp.exe");
            if cand.is_file() {
                return Some(cand);
            }
            let cand_no_ext = dir.join("yt-dlp");
            if cand_no_ext.is_file() {
                return Some(cand_no_ext);
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut dir_opt = exe.parent();
        for depth in 0..5 {
            let Some(dir) = dir_opt else { break };
            if depth == 0 {
                for rel in ["yt-dlp.exe", "tools\\yt-dlp.exe"] {
                    let cand = dir.join(rel);
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
            let venv_cand = dir.join(".venv").join("Scripts").join("yt-dlp.exe");
            if venv_cand.is_file() {
                return Some(venv_cand);
            }
            dir_opt = dir.parent();
        }
    }
    if let Some(managed) = managed_ytdlp_path()
        && managed.is_file()
    {
        return Some(managed);
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local_path = PathBuf::from(local);
        for rel in [
            "Programs\\yt-dlp\\yt-dlp.exe",
            "Programs\\Infinity Bar\\tools\\yt-dlp.exe",
            "Programs\\WinBar\\tools\\yt-dlp.exe",
        ] {
            let cand = local_path.join(rel);
            if cand.is_file() {
                return Some(cand);
            }
        }
        // Check WinGet portable package folder (present even before a shell restarts).
        let winget_pkgs = local_path.join("Microsoft").join("WinGet").join("Packages");
        if let Ok(entries) = std::fs::read_dir(&winget_pkgs) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if name.starts_with("yt-dlp.") {
                    let cand = entry.path().join("yt-dlp.exe");
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }
        // Check per-user Python Scripts directories.
        let py_root = local_path.join("Programs").join("Python");
        if let Ok(entries) = std::fs::read_dir(&py_root) {
            for entry in entries.flatten() {
                let cand = entry.path().join("Scripts").join("yt-dlp.exe");
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let py_root = PathBuf::from(appdata).join("Python");
        if let Ok(entries) = std::fs::read_dir(&py_root) {
            for entry in entries.flatten() {
                let cand = entry.path().join("Scripts").join("yt-dlp.exe");
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let cand = PathBuf::from(profile)
            .join(".local")
            .join("bin")
            .join("yt-dlp.exe");
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Ensures standalone `yt-dlp.exe` is available, downloading it once from official GitHub
/// Releases into `~/.winbar-v3-dev/bin/yt-dlp.exe` if missing (serialized across threads).
pub fn ensure_ytdlp_exe() -> Result<PathBuf, String> {
    if let Some(p) = find_ytdlp_exe() {
        return Ok(p);
    }
    static DOWNLOAD_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let _guard = DOWNLOAD_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .map_err(|_| "yt-dlp download lock poisoned".to_owned())?;
    // Re-check after acquiring lock in case another thread finished downloading it.
    if let Some(p) = find_ytdlp_exe() {
        return Ok(p);
    }
    let dest = managed_ytdlp_path()
        .ok_or_else(|| "Could not resolve user profile directory for yt-dlp.exe".to_owned())?;
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create bin folder for yt-dlp: {e}"))?;
    }
    tracing::info!(
        url = YTDLP_DOWNLOAD_URL,
        dest = %dest.display(),
        "yt-dlp not found locally; downloading standalone yt-dlp.exe"
    );
    let downloader = YTDLP_DOWNLOADER
        .get()
        .ok_or_else(|| "yt-dlp not found and no downloader is registered.".to_owned())?;
    let tmp = downloader(YTDLP_DOWNLOAD_URL, "ytdlp")
        .map_err(|e| format!("yt-dlp not found & auto-download failed: {e}"))?;
    let _ = std::fs::remove_file(&dest);
    if std::fs::rename(&tmp, &dest).is_err() {
        // Cross-volume fallback (e.g. %TEMP% on another drive from %USERPROFILE%).
        std::fs::copy(&tmp, &dest).map_err(|e| format!("Failed to install yt-dlp.exe: {e}"))?;
        let _ = std::fs::remove_file(&tmp);
    }
    tracing::info!(path = %dest.display(), "Standalone yt-dlp.exe downloaded and verified");
    Ok(dest)
}

fn run_ytdlp_bounded(exe: &Path, args: &[&str], timeout: Duration) -> ServiceOutcome<String> {
    let mut child = match Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    {
        Ok(c) => c,
        Err(err) => {
            return ServiceOutcome::Failure {
                code: err.raw_os_error(),
                message: format!("Failed to launch yt-dlp: {err}"),
            };
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(r) = stdout {
            let _ = r.take(2 * 1024 * 1024).read_to_end(&mut buf);
        }
        buf
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(r) = stderr {
            let _ = r.take(64 * 1024).read_to_end(&mut buf);
        }
        buf
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_handle.join();
                    let _ = err_handle.join();
                    return ServiceOutcome::Failure {
                        code: None,
                        message: "yt-dlp timed out. Check your connection.".to_owned(),
                    };
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = out_handle.join();
                let _ = err_handle.join();
                return ServiceOutcome::Failure {
                    code: err.raw_os_error(),
                    message: format!("yt-dlp wait failed: {err}"),
                };
            }
        }
    };

    let out_bytes = out_handle.join().unwrap_or_default();
    let err_bytes = err_handle.join().unwrap_or_default();
    if !status.success() {
        let err_txt = String::from_utf8_lossy(&err_bytes).trim().to_owned();
        let short = err_txt
            .lines()
            .next()
            .unwrap_or("yt-dlp exited with an error");
        let clipped: String = short.chars().take(120).collect();
        return ServiceOutcome::Failure {
            code: status.code(),
            message: clipped,
        };
    }
    ServiceOutcome::Success(String::from_utf8_lossy(&out_bytes).into_owned())
}

/// Parses `yt-dlp --flat-playlist --dump-single-json` output into `TrackInfo` entries.
pub fn parse_ytdlp_search_json(raw: &str, limit: usize) -> Vec<TrackInfo> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(entries) = val.get("entries").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(entries.len().min(limit));
    for e in entries {
        if out.len() >= limit {
            break;
        }
        let id = e.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let url_field = e.get("url").and_then(|v| v.as_str()).unwrap_or("");
        let video_url = if is_valid_http_url(url_field) {
            url_field.to_owned()
        } else if !id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            format!("https://www.youtube.com/watch?v={id}")
        } else {
            continue;
        };
        let title = e
            .get("title")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Untitled")
            .to_owned();
        let artist = e
            .get("uploader")
            .or_else(|| e.get("channel"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("YouTube")
            .to_owned();
        let duration_sec = e
            .get("duration")
            .and_then(|v| v.as_f64())
            .filter(|d| d.is_finite() && *d >= 0.0)
            .unwrap_or(0.0);
        let thumb_url = e
            .get("thumbnails")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.last())
            .and_then(|t| t.get("url"))
            .and_then(|u| u.as_str())
            .filter(|u| is_valid_http_url(u))
            .unwrap_or("")
            .to_owned();
        out.push(TrackInfo {
            source: TrackSource::YouTube,
            title,
            artist,
            reference: video_url,
            duration_sec,
            thumb_url,
        });
    }
    out
}

/// Extracts the first valid HTTP(S) audio URL line from `yt-dlp -g` stdout.
pub fn parse_stream_url_output(raw: &str) -> Option<String> {
    raw.lines()
        .map(str::trim)
        .find(|line| is_valid_http_url(line))
        .map(str::to_owned)
}

/// Searches YouTube online (warm `yt_dlp` worker first, standalone CLI fallback).
pub fn search_youtube(query: &str, limit: usize) -> ServiceOutcome<Vec<TrackInfo>> {
    let q = query.trim();
    if q.is_empty() {
        return ServiceOutcome::Success(Vec::new());
    }
    let lim = limit.clamp(1, 10);
    let cache_key = format!("{}:{lim}", q.to_ascii_lowercase());
    if let Ok(c) = search_cache().lock()
        && let Some(hit) = c.get(&cache_key)
    {
        return ServiceOutcome::Success(hit.clone());
    }

    let outcome = match crate::media::ytdlp_worker::search(q, lim) {
        ServiceOutcome::Unavailable(_) => {
            let exe = match ensure_ytdlp_exe() {
                Ok(p) => p,
                Err(err) => return ServiceOutcome::Unavailable(err),
            };
            let target = format!("ytsearch{lim}:{q}");
            match run_ytdlp_bounded(
                &exe,
                &[
                    "--flat-playlist",
                    "--dump-single-json",
                    "--no-warnings",
                    "--no-playlist",
                    "--socket-timeout",
                    "10",
                    &target,
                ],
                YTDLP_TIMEOUT,
            ) {
                ServiceOutcome::Success(raw) => {
                    ServiceOutcome::Success(parse_ytdlp_search_json(&raw, lim))
                }
                ServiceOutcome::Failure { code, message } => {
                    ServiceOutcome::Failure { code, message }
                }
                other => ServiceOutcome::Failure {
                    code: None,
                    message: other.user_message(),
                },
            }
        }
        other => other,
    };

    if let ServiceOutcome::Success(ref tracks) = outcome
        && !tracks.is_empty()
        && let Ok(mut c) = search_cache().lock()
    {
        c.insert(cache_key, tracks.clone());
    }
    outcome
}

/// Resolves a YouTube watch URL using V2's 3-tier fallback (`0=m4a`, `1=webm/opus`, `2=worstaudio`).
pub fn resolve_audio_stream_tier(
    video_url: &str,
    tier: u8,
    force_refresh: bool,
) -> ServiceOutcome<ResolvedStream> {
    if !is_valid_http_url(video_url) {
        return ServiceOutcome::Unavailable("Invalid video URL.".to_owned());
    }
    // A click can arrive while the first search result is still resolving.
    // Serialize only work for that URL and check the cache after taking the gate.
    type Gates = std::collections::HashMap<String, Weak<Mutex<()>>>;
    static GATES: OnceLock<Mutex<Gates>> = OnceLock::new();
    let gate = {
        let mut gates = GATES.get_or_init(Mutex::default)
            .lock().unwrap_or_else(|e| e.into_inner());
        gates.retain(|_, gate| gate.strong_count() > 0);
        if let Some(existing) = gates.get(video_url).and_then(Weak::upgrade) {
            existing
        } else {
            let gate = Arc::new(Mutex::new(()));
            gates.insert(video_url.to_owned(), Arc::downgrade(&gate));
            gate
        }
    };
    let _resolve_guard = gate.lock().unwrap_or_else(|e| e.into_inner());
    if force_refresh {
        invalidate_stream_cache(video_url);
    } else if let Some(hit) = get_cached_stream(video_url) {
        return ServiceOutcome::Success(hit);
    }

    let outcome = match crate::media::ytdlp_worker::resolve(video_url, tier) {
        ServiceOutcome::Unavailable(_) => {
            let exe = match ensure_ytdlp_exe() {
                Ok(p) => p,
                Err(err) => return ServiceOutcome::Unavailable(err),
            };
            let fmt = match tier {
                1 => AUDIO_FORMAT_T1,
                2 => AUDIO_FORMAT_T2,
                _ => AUDIO_FORMAT_T0,
            };
            match run_ytdlp_bounded(
                &exe,
                &[
                    "-f",
                    fmt,
                    "--extractor-args",
                    "youtube:skip=dash,hls",
                    "--no-warnings",
                    "--no-playlist",
                    "--skip-download",
                    "--socket-timeout",
                    "10",
                    "-g",
                    video_url,
                ],
                YTDLP_TIMEOUT,
            ) {
                ServiceOutcome::Success(out) => match parse_stream_url_output(&out) {
                    Some(stream_url) => ServiceOutcome::Success(ResolvedStream {
                        stream_url,
                        thumb_url: String::new(),
                        duration_sec: 0.0,
                        content_length: None,
                        mime_type: match tier {
                            1 => "audio/webm".to_owned(),
                            _ => "audio/mp4".to_owned(),
                        },
                        http_headers: Vec::new(),
                    }),
                    None => ServiceOutcome::Failure {
                        code: None,
                        message: "No playable audio stream URL returned.".to_owned(),
                    },
                },
                ServiceOutcome::Failure { code, message } => {
                    ServiceOutcome::Failure { code, message }
                }
                other => ServiceOutcome::Failure {
                    code: None,
                    message: other.user_message(),
                },
            }
        }
        other => other,
    };

    if let ServiceOutcome::Success(ref res) = outcome
        && let Ok(mut c) = stream_cache().lock()
    {
        c.insert(video_url.to_owned(), (res.clone(), Instant::now()));
    }
    outcome
}

/// Fetches similar YouTube tracks via `RD<VIDEO_ID>` Radio Mix (deduplicated against `exclude`).
pub fn fetch_related_youtube(
    video_url: &str,
    exclude: &[String],
    limit: usize,
) -> ServiceOutcome<Vec<TrackInfo>> {
    let Some(vid) = extract_video_id(video_url) else {
        return ServiceOutcome::Success(Vec::new());
    };
    let lim = limit.clamp(1, 15);
    match crate::media::ytdlp_worker::fetch_radio(video_url, exclude, lim) {
        ServiceOutcome::Unavailable(_) => {
            let Some(exe) = find_ytdlp_exe() else {
                return ServiceOutcome::Success(Vec::new());
            };
            let mix_url = format!("https://www.youtube.com/watch?v={vid}&list=RD{vid}");
            let end_s = (lim + 4).to_string();
            match run_ytdlp_bounded(
                &exe,
                &[
                    "--flat-playlist",
                    "--dump-single-json",
                    "--no-warnings",
                    "--playlist-end",
                    &end_s,
                    "--socket-timeout",
                    "10",
                    &mix_url,
                ],
                YTDLP_TIMEOUT,
            ) {
                ServiceOutcome::Success(raw) => {
                    let tracks: Vec<TrackInfo> = parse_ytdlp_search_json(&raw, lim + 4)
                        .into_iter()
                        .filter(|t| !exclude.iter().any(|x| x == &t.reference))
                        .take(lim)
                        .collect();
                    ServiceOutcome::Success(tracks)
                }
                _ => ServiceOutcome::Success(Vec::new()),
            }
        }
        other => other,
    }
}

/// Background deduplicated stream + **first `768 KB` audio-head** preload so clicking Next
/// starts playing in milliseconds instead of waiting for TLS + CDN + DASH init.
pub fn preload_youtube_stream(video_url: String, preferred_tier: u8) {
    if !is_valid_http_url(&video_url) {
        return;
    }
    if crate::media::stream_proxy::is_head_cached(&video_url) {
        return;
    }
    if let Ok(mut set) = inflight_preloads().lock() {
        if !set.insert(video_url.clone()) {
            return;
        }
    } else {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("winbar-v3-ytdlp-preload".to_owned())
        .spawn(move || {
            let resolved = match resolve_audio_stream_tier(&video_url, preferred_tier, false) {
                ServiceOutcome::Success(r) => Some(r),
                _ => match resolve_audio_stream_tier(
                    &video_url,
                    if preferred_tier == 1 { 0 } else { 1 },
                    false,
                ) {
                    ServiceOutcome::Success(r) => Some(r),
                    _ => None,
                },
            };
            if let Some(res) = resolved {
                let _ = crate::media::stream_proxy::preload_head_bytes(&video_url, &res);
            }
            if let Ok(mut set) = inflight_preloads().lock() {
                set.remove(&video_url);
            }
        });
}

/// Fetches a small HTTP(S) asset (such as album/video thumbnails) directly over native
/// Windows `WinHTTP` so it never blocks behind the `yt_dlp` worker mutex and works in
/// installed builds without Python.
fn download_bytes_winhttp(url: &str, max_bytes: usize) -> Option<Vec<u8>> {
    use windows::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    };
    use windows::core::{HSTRING, PCWSTR};

    let (is_https, host, port, path) = crate::media::stream_proxy::parse_url_parts(url)?;
    let ua = HSTRING::from("InfinityBar/3.0");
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
        return None;
    }
    unsafe {
        let _ = WinHttpSetTimeouts(session, 3000, 4000, 4000, 4000);
    }
    let host_h = HSTRING::from(host.as_str());
    let h_conn = unsafe { WinHttpConnect(session, PCWSTR(host_h.as_ptr()), port, 0) };
    if h_conn.is_null() {
        unsafe {
            let _ = WinHttpCloseHandle(session);
        }
        return None;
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
        return None;
    }
    let ok = unsafe { WinHttpSendRequest(h_req, None, None, 0, 0, 0) }.is_ok()
        && unsafe { WinHttpReceiveResponse(h_req, std::ptr::null_mut()) }.is_ok();
    let mut out = Vec::new();
    if ok {
        let mut status: u32 = 0;
        let mut sz = std::mem::size_of::<u32>() as u32;
        let got_status = unsafe {
            WinHttpQueryHeaders(
                h_req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                None,
                Some((&mut status as *mut u32).cast()),
                &mut sz,
                std::ptr::null_mut(),
            )
            .is_ok()
        };
        if got_status && (200..300).contains(&status) {
            loop {
                let mut avail = 0u32;
                if unsafe { WinHttpQueryDataAvailable(h_req, &mut avail) }.is_err() || avail == 0 {
                    break;
                }
                let remaining = max_bytes.saturating_sub(out.len());
                if remaining == 0 {
                    break;
                }
                let chunk_len = (avail as usize).min(64 * 1024).min(remaining);
                let mut buf = vec![0u8; chunk_len];
                let mut read_n = 0u32;
                if unsafe {
                    WinHttpReadData(
                        h_req,
                        buf.as_mut_ptr().cast(),
                        chunk_len as u32,
                        &mut read_n,
                    )
                }
                .is_err()
                    || read_n == 0
                {
                    break;
                }
                out.extend_from_slice(&buf[..read_n as usize]);
            }
        }
    }
    unsafe {
        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_conn);
        let _ = WinHttpCloseHandle(session);
    }
    if out.is_empty() { None } else { Some(out) }
}

/// Downloads thumbnail bytes directly via native WinHTTP (bypasses the `yt_dlp` worker mutex
/// and works in installed builds without Python) with bounded cache + in-flight deduplication.
pub fn download_thumb_cached(url: &str) -> Option<Vec<u8>> {
    if !is_valid_http_url(url) {
        return None;
    }
    if let Some(hit) = get_cached_thumb(url) {
        return Some(hit);
    }
    if let Ok(mut set) = inflight_thumbs().lock()
        && !set.insert(url.to_owned())
    {
        return None;
    }
    let bytes = download_bytes_winhttp(url, 2 * 1024 * 1024)
        .or_else(|| crate::media::ytdlp_worker::fetch_thumb(url));
    if let Ok(mut set) = inflight_thumbs().lock() {
        set.remove(url);
    }
    let bytes = bytes?;
    if !bytes.is_empty() {
        store_cached_thumb(url.to_owned(), bytes.clone());
        Some(bytes)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_http_urls_strictly() {
        assert!(is_valid_http_url("https://www.youtube.com/watch?v=abc123"));
        assert!(is_valid_http_url("http://example.com/audio.m4a"));
        assert!(!is_valid_http_url("file:///C:/secret.txt"));
        assert!(!is_valid_http_url("javascript:alert(1)"));
        assert!(!is_valid_http_url("https://bad url.com/a"));
        assert!(!is_valid_http_url("https://"));
    }

    #[test]
    fn extracts_youtube_video_ids() {
        assert_eq!(
            extract_video_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=RD1").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            extract_video_id("https://youtu.be/lTRiuFIWV54").as_deref(),
            Some("lTRiuFIWV54")
        );
        assert_eq!(
            extract_video_id("https://youtube.com/shorts/abcdefghijk").as_deref(),
            Some("abcdefghijk")
        );
        assert!(extract_video_id("https://example.com/no-id").is_none());
        assert!(extract_video_id("https://evil.example/?v=dQw4w9WgXcQ").is_none());
        assert!(extract_video_id("https://www.youtube.com/watch?prev=dQw4w9WgXcQ").is_none());
    }

    #[test]
    fn parses_ytdlp_search_json_entries() {
        let json = r#"{
            "entries": [
                {"id": "dQw4w9WgXcQ", "title": "Song One", "uploader": "Artist A", "duration": 212, "thumbnails": [{"url": "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"}]},
                {"url": "https://www.youtube.com/watch?v=xyz", "title": "Song Two", "channel": "Channel B", "duration": 180.5},
                {"url": "file:///C:/evil", "title": "Ignored"}
            ]
        }"#;
        let tracks = parse_ytdlp_search_json(json, 6);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].source, TrackSource::YouTube);
        assert_eq!(tracks[0].title, "Song One");
        assert_eq!(tracks[0].artist, "Artist A");
        assert_eq!(tracks[0].duration_sec, 212.0);
        assert_eq!(
            tracks[0].reference,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert_eq!(
            tracks[0].thumb_url,
            "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"
        );
        assert_eq!(tracks[1].artist, "Channel B");
    }

    #[test]
    fn parses_stream_url_line_ignoring_noise() {
        let raw = "WARNING: something\nhttps://rr1.googlevideo.com/videoplayback?itag=140\n";
        assert_eq!(
            parse_stream_url_output(raw).as_deref(),
            Some("https://rr1.googlevideo.com/videoplayback?itag=140")
        );
        assert!(parse_stream_url_output("not a url").is_none());
    }
}
