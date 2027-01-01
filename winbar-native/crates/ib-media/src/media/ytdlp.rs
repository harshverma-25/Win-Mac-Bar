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

    fn get(&mut self, key: &str) -> Option<&V> {
        let value = self.map.get(key)?;
        self.order.retain(|entry| entry != key);
        self.order.push_back(key.to_owned());
        Some(value)
    }

    fn remove(&mut self, key: &str) {
        self.map.remove(key);
        self.order.retain(|k| k != key);
    }

    fn insert(&mut self, key: String, val: V) {
        self.remove(&key);
        if self.map.len() >= self.cap
            && let Some(oldest) = self.order.pop_front()
        {
            self.map.remove(&oldest);
        }
        self.order.push_back(key.clone());
        self.map.insert(key, val);
    }
}

fn search_cache() -> &'static Mutex<BoundedCache<Vec<TrackInfo>>> {
    static C: OnceLock<Mutex<BoundedCache<Vec<TrackInfo>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(BoundedCache::new(MAX_SEARCH_CACHE)))
}

fn stream_cache() -> &'static Mutex<BoundedCache<(ResolvedStream, Instant, Instant)>> {
    static C: OnceLock<Mutex<BoundedCache<(ResolvedStream, Instant, Instant)>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(BoundedCache::new(MAX_STREAM_CACHE)))
}

fn thumb_cache() -> &'static Mutex<crate::media::art::ThumbByteCache> {
    static C: OnceLock<Mutex<crate::media::art::ThumbByteCache>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(crate::media::art::ThumbByteCache::new(MAX_THUMB_CACHE)))
}

fn inflight_preloads() -> &'static Mutex<HashMap<String, Arc<AtomicBool>>> {
    static JOBS: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();
    JOBS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn cancel_preloads_except(video_url: &str) {
    let identity = stream_identity(video_url);
    if let Ok(jobs) = inflight_preloads().lock() {
        for (url, cancel) in jobs.iter() {
            if url != &identity {
                cancel.store(true, Ordering::Release);
            }
        }
        if let Ok(mut slot) = PREPARED.lock()
            && slot
                .as_ref()
                .is_some_and(|(key, _, _, _, _)| key != &identity)
        {
            slot.take();
        }
    }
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

pub fn stream_identity(url: &str) -> String {
    let youtube_host =
        crate::media::stream_proxy::parse_url_parts(url).is_some_and(|(_, host, _, _)| {
            matches!(
                host.to_ascii_lowercase().as_str(),
                "youtube.com"
                    | "www.youtube.com"
                    | "m.youtube.com"
                    | "music.youtube.com"
                    | "youtu.be"
            )
        });
    if youtube_host && let Some(id) = extract_video_id(url) {
        return format!("https://www.youtube.com/watch?v={id}");
    }
    url.to_owned()
}

fn cache_key(url: &str, tier: u8) -> String {
    format!("{tier}:{}", stream_identity(url))
}

fn cached_stream(key: &str) -> Option<(ResolvedStream, Instant)> {
    let mut cache = stream_cache().lock().ok()?;
    let (stream, expires, resolved) = cache.get(key)?;
    if Instant::now() < *expires {
        Some((stream.clone(), *resolved))
    } else {
        cache.remove(key);
        None
    }
}

pub fn signed_stream_expiry(url: &str) -> Option<std::time::SystemTime> {
    let (_, query) = url.split_once('?')?;
    let seconds = query
        .split('&')
        .find_map(|part| part.strip_prefix("expire=")?.parse::<u64>().ok())?;
    std::time::UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
}

fn stream_lifetime(url: &str, now: std::time::SystemTime) -> Duration {
    signed_stream_expiry(url).map_or(STREAM_TTL, |expiry| {
        expiry
            .duration_since(now)
            .unwrap_or_default()
            .saturating_sub(Duration::from_secs(30))
            .min(STREAM_TTL)
    })
}

/// Reads cached thumbnail bytes if already downloaded.
pub fn get_cached_thumb(url: &str) -> Option<Arc<[u8]>> {
    thumb_cache().lock().ok()?.get_and_touch(url)
}

/// Stores thumbnail bytes in the bounded memory cache.
pub fn store_cached_thumb(url: String, bytes: Arc<[u8]>) {
    if let Ok(mut c) = thumb_cache().lock() {
        c.insert(url, bytes);
    }
}

/// Official standalone Windows `yt-dlp.exe` release download URL & checksum manifest (GitHub HTTPS).
const YTDLP_DOWNLOAD_URL: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const YTDLP_SHA256SUMS_URL: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS";
static PINNED_RELEASE_BASE: OnceLock<Mutex<Option<String>>> = OnceLock::new();

pub fn release_base() -> &'static Mutex<Option<String>> {
    PINNED_RELEASE_BASE.get_or_init(|| Mutex::new(None))
}

/// Returns the production per-user components path (`%LOCALAPPDATA%\InfinityBar\components\yt-dlp.exe`)
/// for all application builds, irrespective of the executable name or installation directory.
pub fn managed_ytdlp_path() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(local)
            .join("InfinityBar")
            .join("components")
            .join("yt-dlp.exe"),
    )
}

/// Parses an official yt-dlp `SHA2-256SUMS` text body and returns the 64-hex SHA-256 for `yt-dlp.exe`.
pub fn parse_ytdlp_sha256sums(body: &str) -> Option<String> {
    for line in body.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(name) = parts.next() else { continue };
        let clean_name = name.trim_start_matches('*');
        if clean_name.eq_ignore_ascii_case("yt-dlp.exe")
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn fetch_official_ytdlp_sha256() -> Result<String, InstallError> {
    let text_fetcher = YTDLP_TEXT_FETCHER
        .get()
        .ok_or_else(|| "No HTTPS text fetcher registered for yt-dlp SHA2-256SUMS.".to_owned())?;
    let body = text_fetcher(YTDLP_SHA256SUMS_URL).map_err(|mut error| {
        error.message = format!("Could not fetch yt-dlp checksums: {}", error.message);
        error
    })?;
    let pinned = release_base()
        .lock()
        .map_err(|_| "Could not inspect pinned yt-dlp release")?;
    if pinned
        .as_ref()
        .is_none_or(|base| !base.starts_with("https://github.com/yt-dlp/yt-dlp/releases/download/"))
    {
        return Err("Could not pin yt-dlp checksum manifest to a release version".into());
    }
    parse_ytdlp_sha256sums(&body)
        .ok_or_else(|| "Official SHA2-256SUMS missing valid yt-dlp.exe digest".into())
}

type YtdlpDownloader = fn(&str) -> Result<PathBuf, InstallError>;
type YtdlpTextFetcher = fn(&str) -> Result<String, InstallError>;
static YTDLP_DOWNLOADER: OnceLock<YtdlpDownloader> = OnceLock::new();
static YTDLP_TEXT_FETCHER: OnceLock<YtdlpTextFetcher> = OnceLock::new();

/// Registers the HTTPS download callback (with optional expected SHA-256) used by `ensure_ytdlp_exe()`.
pub fn register_ytdlp_downloader(f: YtdlpDownloader) {
    let _ = YTDLP_DOWNLOADER.set(f);
}

/// Registers the HTTPS text fetcher used to retrieve official `SHA2-256SUMS` metadata.
pub fn register_ytdlp_text_fetcher(f: YtdlpTextFetcher) {
    let _ = YTDLP_TEXT_FETCHER.set(f);
}

type YtdlpHasher = fn(&Path) -> Result<String, String>;
static YTDLP_HASHER: OnceLock<YtdlpHasher> = OnceLock::new();

pub fn register_ytdlp_hasher(hash: YtdlpHasher) {
    let _ = YTDLP_HASHER.set(hash);
}

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug)]
pub struct InstallError {
    pub message: String,
    pub transient: bool,
}

impl From<String> for InstallError {
    fn from(message: String) -> Self {
        Self {
            message,
            transient: false,
        }
    }
}

impl From<&str> for InstallError {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupStage {
    Checking,
    Checksum,
    Downloading { bytes: u64, total: Option<u64> },
    Verifying,
    Retrying { attempt: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupStatus {
    Pending,
    Installing(SetupStage),
    Ready(PathBuf),
    Failed(String),
}

static SETUP: Mutex<SetupStatus> = Mutex::new(SetupStatus::Pending);
static YTDLP_CANCEL: AtomicBool = AtomicBool::new(false);

pub fn setup_status() -> SetupStatus {
    SETUP
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

fn set_setup(status: SetupStatus) {
    *SETUP.lock().unwrap_or_else(|error| error.into_inner()) = status;
}

fn stage(stage: SetupStage) {
    set_setup(SetupStatus::Installing(stage));
}

/// Called by the HTTPS transport with bytes written for the current HTTP 200 response.
pub fn report_download_progress(bytes: u64, total: Option<u64>) {
    stage(SetupStage::Downloading { bytes, total });
}

pub fn is_ytdlp_ready() -> bool {
    matches!(
        *SETUP.lock().unwrap_or_else(|error| error.into_inner()),
        SetupStatus::Ready(_)
    )
}

pub fn ytdlp_cancel_flag() -> &'static AtomicBool {
    &YTDLP_CANCEL
}

pub fn cancel_ytdlp_download() {
    YTDLP_CANCEL.store(true, Ordering::Release);
}

pub fn retry_ytdlp_init() {
    begin_ytdlp_init(true, false);
}

static COMPATIBILITY_REPAIR_ATTEMPTED: AtomicBool = AtomicBool::new(false);

pub fn request_compatibility_repair(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    let incompatible = [
        "unsupported url",
        "unsupported extractor",
        "no suitable extractor",
        "extractor is not supported",
    ]
    .iter()
    .any(|hint| lower.contains(hint));
    if !incompatible || !matches!(setup_status(), SetupStatus::Ready(_)) {
        return false;
    }
    if COMPATIBILITY_REPAIR_ATTEMPTED.swap(true, Ordering::AcqRel) {
        return false;
    }
    begin_ytdlp_init(false, true);
    true
}

fn verify_ytdlp_pe(path: &Path) -> Result<(), String> {
    use std::io::{Seek, SeekFrom};
    let mut file = std::fs::File::open(path).map_err(|e| format!("Open yt-dlp PE: {e}"))?;
    let mut header = [0; 64];
    file.read_exact(&mut header)
        .map_err(|e| format!("Read yt-dlp DOS header: {e}"))?;
    let offset = u64::from(u32::from_le_bytes([
        header[60], header[61], header[62], header[63],
    ]));
    if &header[..2] != b"MZ" || offset < 64 {
        return Err("Invalid yt-dlp DOS header".to_owned());
    }
    let mut signature = [0; 4];
    file.seek(SeekFrom::Start(offset))
        .and_then(|_| file.read_exact(&mut signature))
        .map_err(|e| format!("Read yt-dlp PE signature: {e}"))?;
    if &signature != b"PE\0\0" {
        return Err("Invalid yt-dlp PE signature".to_owned());
    }
    Ok(())
}

fn verify_install(path: &Path, expected: &str) -> Result<(), String> {
    let hash = YTDLP_HASHER
        .get()
        .ok_or("yt-dlp SHA-256 verifier is unavailable")?;
    if hash(path)? != expected {
        return Err("yt-dlp SHA-256 mismatch".to_owned());
    }
    verify_ytdlp_pe(path)?;
    tracing::info!(path = %path.display(), "yt-dlp SHA-256 and PE verified");
    match run_ytdlp_bounded(
        path,
        &["--ignore-config", "--version"],
        Duration::from_secs(15),
    ) {
        ServiceOutcome::Success(version) if !version.trim().is_empty() => {
            tracing::info!(version = version.trim(), "yt-dlp execution verified");
            Ok(())
        }
        outcome => Err(format!(
            "yt-dlp version check failed: {}",
            outcome.user_message()
        )),
    }
}

fn check_cancelled() -> Result<(), String> {
    if YTDLP_CANCEL.load(Ordering::Acquire) || crate::media::process::shutting_down() {
        Err("yt-dlp download cancelled".to_owned())
    } else {
        Ok(())
    }
}

fn install_ytdlp(dest: &Path, receipt: &Path, force_update: bool) -> Result<(), InstallError> {
    stage(SetupStage::Checksum);
    check_cancelled()?;
    tracing::info!(
        url = YTDLP_SHA256SUMS_URL,
        "Fetching official yt-dlp SHA2-256SUMS"
    );
    let expected = fetch_official_ytdlp_sha256()?;
    tracing::info!(sha256 = %expected, "Parsed official yt-dlp checksum");
    check_cancelled()?;
    let downloader = YTDLP_DOWNLOADER
        .get()
        .ok_or("yt-dlp downloader is unavailable")?;
    let existing_verified =
        !force_update && dest.is_file() && verify_install(dest, &expected).is_ok();
    let downloaded = if existing_verified {
        None
    } else {
        tracing::info!(
            url = YTDLP_DOWNLOAD_URL,
            "Downloading official yt-dlp executable"
        );
        report_download_progress(0, None);
        Some(downloader(YTDLP_DOWNLOAD_URL)?)
    };
    stage(SetupStage::Verifying);
    // Stage on the destination volume so replacement never exposes a partial executable.
    let stage = dest.with_file_name(format!("yt-dlp-stage-{}.exe", std::process::id()));
    let stage_receipt = dest.with_extension("sha256.pending");
    let result = (|| -> Result<(), InstallError> {
        check_cancelled()?;
        if let Some(downloaded) = &downloaded {
            std::fs::copy(downloaded, &stage)
                .map_err(|e| format!("Stage yt-dlp executable: {e}"))?;
            verify_install(&stage, &expected)?;
        }
        check_cancelled()?;
        std::fs::write(&stage_receipt, &expected)
            .map_err(|e| format!("Stage yt-dlp checksum: {e}"))?;
        if downloaded.is_some() {
            std::fs::rename(&stage, dest).map_err(|e| format!("Replace yt-dlp executable: {e}"))?;
        }
        std::fs::rename(&stage_receipt, receipt)
            .map_err(|e| format!("Replace yt-dlp checksum: {e}"))?;
        if !dest.is_file() {
            return Err("Verified yt-dlp executable is missing after replacement".into());
        }
        tracing::info!(path = %dest.display(), "Installed verified yt-dlp atomically");
        Ok(())
    })();
    for file in downloaded.as_deref().into_iter().chain([stage.as_path()]) {
        let _ = std::fs::remove_file(file);
    }
    result
}

fn init_ytdlp(force_update: bool) -> Result<PathBuf, String> {
    let dest = managed_ytdlp_path().ok_or("Could not resolve managed yt-dlp location")?;
    let parent = dest
        .parent()
        .ok_or("Managed yt-dlp location has no parent")?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Create yt-dlp components directory: {e}"))?;
    tracing::info!(path = %dest.display(), "Resolved managed yt-dlp path");
    let receipt = dest.with_extension("sha256");
    let pending = dest.with_extension("sha256.pending");
    // An interrupted commit may have replaced the executable just before its receipt.
    // A matching staged receipt lets startup verify and repair that state without a download.
    for candidate in [&receipt, &pending].into_iter().filter(|_| !force_update) {
        check_cancelled()?;
        let mut expected = String::new();
        if std::fs::File::open(candidate)
            .and_then(|file| file.take(128).read_to_string(&mut expected))
            .is_err()
            || expected.trim().len() != 64
            || !expected.trim().bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            continue;
        }
        match verify_install(&dest, expected.trim()) {
            Ok(()) => {
                if candidate == &pending {
                    std::fs::rename(&pending, &receipt)
                        .map_err(|error| format!("Recover yt-dlp checksum receipt: {error}"))?;
                } else {
                    let _ = std::fs::remove_file(&pending);
                }
                tracing::info!(path = %dest.display(), "Reusing verified yt-dlp installation");
                return Ok(dest);
            }
            Err(error) => tracing::warn!(%error, "Managed yt-dlp needs repair"),
        }
    }
    for attempt in 1..=3 {
        check_cancelled()?;
        match install_ytdlp(&dest, &receipt, force_update) {
            Ok(()) => return Ok(dest),
            Err(error) => {
                tracing::warn!(attempt, error = %error.message, "yt-dlp initialization attempt failed");
                if attempt == 3 || !error.transient {
                    return Err(error.message);
                }
                stage(SetupStage::Retrying {
                    attempt: attempt + 1,
                });
                for _ in 0..attempt * 10 {
                    check_cancelled()?;
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
    unreachable!()
}

/// Playback may use only the executable verified by the startup or retry worker.
pub fn ensure_ytdlp_exe() -> Result<PathBuf, String> {
    match setup_status() {
        SetupStatus::Ready(path) if path.is_file() => Ok(path),
        SetupStatus::Ready(_) => {
            begin_ytdlp_init(false, false);
            Err("The Music Player executable was removed. Repair has started.".to_owned())
        }
        SetupStatus::Failed(error) => Err(error),
        _ => Err("Music Player setup is still running.".to_owned()),
    }
}

pub fn start_ytdlp_init() {
    begin_ytdlp_init(false, false);
}

fn begin_ytdlp_init(manual: bool, force_update: bool) {
    if crate::media::process::shutting_down() {
        return;
    }
    let previous = if force_update {
        match setup_status() {
            SetupStatus::Ready(path) => Some(path),
            _ => None,
        }
    } else {
        None
    };
    {
        let mut setup = SETUP.lock().unwrap_or_else(|error| error.into_inner());
        match &*setup {
            SetupStatus::Installing(_) => return,
            SetupStatus::Ready(path) if path.is_file() && !force_update => return,
            SetupStatus::Failed(_) if !manual => return,
            _ => {}
        }
        YTDLP_CANCEL.store(false, Ordering::Release);
        *setup = SetupStatus::Installing(SetupStage::Checking);
    }
    let worker_previous = previous.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("ytdlp-setup".into())
        .spawn(move || match init_ytdlp(force_update) {
            Ok(path) => set_setup(SetupStatus::Ready(path)),
            Err(error) => {
                tracing::warn!(%error, "Music Player setup failed");
                if force_update && let Some(path) = worker_previous {
                    tracing::warn!(path = %path.display(), "Keeping previously verified yt-dlp after compatibility update failure");
                    set_setup(SetupStatus::Ready(path));
                } else {
                    set_setup(SetupStatus::Failed(error));
                }
            }
        })
    {
        if force_update && let Some(path) = previous {
            set_setup(SetupStatus::Ready(path));
        } else {
            set_setup(SetupStatus::Failed(format!(
                "Could not start Music Player setup: {error}"
            )));
        }
    }
}

fn run_ytdlp_bounded(exe: &Path, args: &[&str], timeout: Duration) -> ServiceOutcome<String> {
    run_ytdlp_cancellable(exe, args, timeout, &AtomicBool::new(false))
}

fn run_ytdlp_cancellable(
    exe: &Path,
    args: &[&str],
    timeout: Duration,
    cancel: &AtomicBool,
) -> ServiceOutcome<String> {
    use crate::media::process;
    if cancel.load(Ordering::Acquire) || process::shutting_down() {
        return ServiceOutcome::Cancelled;
    }
    if timeout.is_zero() {
        return ServiceOutcome::Timeout;
    }
    let deadline = Instant::now() + timeout;
    let mut command = Command::new(exe);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    let (mut child, job) = match process::spawn(&mut command) {
        Ok(pair) => pair,
        Err(error) => {
            return ServiceOutcome::Failure {
                code: error.raw_os_error(),
                message: format!("Failed to launch yt-dlp: {error}"),
            };
        }
    };
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let mut out_bytes = Vec::new();
    let mut err_bytes = Vec::new();
    let mut drain = || {
        let out = stdout
            .as_mut()
            .is_some_and(|pipe| process::read_available(pipe, &mut out_bytes, 2 * 1024 * 1024));
        let err = stderr
            .as_mut()
            .is_some_and(|pipe| process::read_available(pipe, &mut err_bytes, 64 * 1024));
        out || err
    };
    let status = loop {
        if cancel.load(Ordering::Acquire) || process::shutting_down() {
            return ServiceOutcome::Cancelled;
        }
        if Instant::now() >= deadline {
            return ServiceOutcome::Timeout;
        }
        let output_ready = drain();
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                std::thread::sleep(Duration::from_millis(if output_ready { 4 } else { 20 }))
            }
            Err(error) => {
                return ServiceOutcome::Failure {
                    code: error.raw_os_error(),
                    message: format!("yt-dlp wait failed: {error}"),
                };
            }
        }
    };
    // This kills remaining descendants before the final non-blocking drain.
    drop(job);
    drain();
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
pub fn search_youtube_cancellable(
    query: &str,
    limit: usize,
    cancel: &AtomicBool,
) -> ServiceOutcome<Vec<TrackInfo>> {
    // A replacement waits only for the previous cancellable child to exit.
    static SEARCH_PROCESS: Mutex<()> = Mutex::new(());
    let _process = SEARCH_PROCESS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if cancel.load(Ordering::Acquire) {
        return ServiceOutcome::Cancelled;
    }
    let exe = match ensure_ytdlp_exe() {
        Ok(path) => path,
        Err(error) => return ServiceOutcome::Unavailable(error),
    };
    let q = query.trim();
    if q.is_empty() {
        return ServiceOutcome::Success(Vec::new());
    }
    let lim = limit.clamp(1, 10);
    let cache_key = format!("{q}:{lim}");
    if let Ok(mut cache) = search_cache().lock()
        && let Some(hit) = cache.get(&cache_key)
    {
        return ServiceOutcome::Success(hit.clone());
    }
    let target = format!("ytsearch{lim}:{q}");
    let outcome = match run_ytdlp_cancellable(
        &exe,
        &[
            "--ignore-config",
            "--flat-playlist",
            "--dump-single-json",
            "--no-warnings",
            "--no-playlist",
            "--socket-timeout",
            "10",
            &target,
        ],
        YTDLP_TIMEOUT,
        cancel,
    ) {
        ServiceOutcome::Success(raw) => ServiceOutcome::Success(parse_ytdlp_search_json(&raw, lim)),
        ServiceOutcome::Cancelled => ServiceOutcome::Cancelled,
        ServiceOutcome::Failure { code, message } => ServiceOutcome::Failure { code, message },
        other => ServiceOutcome::Unavailable(other.user_message()),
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
    resolve_audio_stream_cancellable(video_url, tier, force_refresh, &AtomicBool::new(false))
}

pub fn resolve_audio_stream_cancellable(
    video_url: &str,
    tier: u8,
    force_refresh: bool,
    cancel: &AtomicBool,
) -> ServiceOutcome<ResolvedStream> {
    resolve_audio_stream_before(video_url, tier, force_refresh, cancel, None)
}

pub fn resolve_audio_stream_before(
    video_url: &str,
    tier: u8,
    force_refresh: bool,
    cancel: &AtomicBool,
    deadline: Option<Instant>,
) -> ServiceOutcome<ResolvedStream> {
    if let Err(error) = ensure_ytdlp_exe() {
        return ServiceOutcome::Unavailable(error);
    }
    let started = Instant::now();
    if !is_valid_http_url(video_url) {
        return ServiceOutcome::Unavailable("Invalid video URL.".to_owned());
    }
    // A click can arrive while the first search result is still resolving.
    // Serialize only work for that URL and check the cache after taking the gate.
    let key = cache_key(video_url, tier);
    type Gates = std::collections::HashMap<String, Weak<Mutex<()>>>;
    static GATES: OnceLock<Mutex<Gates>> = OnceLock::new();
    let gate = {
        let mut gates = GATES
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        gates.retain(|_, gate| gate.strong_count() > 0);
        if let Some(existing) = gates.get(&key).and_then(Weak::upgrade) {
            existing
        } else {
            let gate = Arc::new(Mutex::new(()));
            gates.insert(key.clone(), Arc::downgrade(&gate));
            gate
        }
    };
    let _resolve_guard = loop {
        if cancel.load(Ordering::Acquire) {
            return ServiceOutcome::Unavailable("Track selection changed".to_owned());
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return ServiceOutcome::Timeout;
        }
        match gate.try_lock() {
            Ok(guard) => break guard,
            Err(std::sync::TryLockError::Poisoned(error)) => break error.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                std::thread::sleep(Duration::from_millis(15))
            }
        }
    };
    if let Some((hit, resolved)) = cached_stream(&key)
        && (!force_refresh || resolved >= started)
    {
        return ServiceOutcome::Success(hit);
    }

    let exe = match ensure_ytdlp_exe() {
        Ok(p) => p,
        Err(err) => return ServiceOutcome::Unavailable(err),
    };
    let fmt = match tier {
        1 => AUDIO_FORMAT_T1,
        2 => AUDIO_FORMAT_T2,
        _ => AUDIO_FORMAT_T0,
    };
    let outcome = match run_ytdlp_cancellable(
        &exe,
        &[
            "--ignore-config",
            "-f",
            fmt,
            "--extractor-args",
            "youtube:skip=dash,hls",
            "--no-warnings",
            "--no-playlist",
            "--skip-download",
            "--socket-timeout",
            "10",
            "--dump-json",
            video_url,
        ],
        deadline.map_or(YTDLP_TIMEOUT, |at| {
            at.saturating_duration_since(Instant::now())
                .min(YTDLP_TIMEOUT)
        }),
        cancel,
    ) {
        ServiceOutcome::Success(out) => match parse_resolved_stream(&out) {
            Some(stream) => ServiceOutcome::Success(stream),
            None => ServiceOutcome::Failure {
                code: None,
                message: "No playable audio stream URL returned.".to_owned(),
            },
        },
        ServiceOutcome::Failure { code, message } => ServiceOutcome::Failure { code, message },
        ServiceOutcome::Cancelled => ServiceOutcome::Cancelled,
        other => ServiceOutcome::Failure {
            code: None,
            message: other.user_message(),
        },
    };

    if let ServiceOutcome::Success(ref res) = outcome
        && let Ok(mut c) = stream_cache().lock()
    {
        let lifetime = stream_lifetime(&res.stream_url, std::time::SystemTime::now());
        c.insert(
            key,
            (res.clone(), Instant::now() + lifetime, Instant::now()),
        );
    }
    tracing::info!(
        elapsed_ms = started.elapsed().as_millis(),
        ok = matches!(outcome, ServiceOutcome::Success(_)),
        "YouTube stream extraction"
    );
    outcome
}

fn parse_resolved_stream(body: &str) -> Option<ResolvedStream> {
    let info: serde_json::Value = body
        .lines()
        .find_map(|line| serde_json::from_str(line).ok())?;
    let stream_url = info.get("url")?.as_str()?;
    if !is_valid_http_url(stream_url) {
        return None;
    }
    let http_headers = info
        .get("http_headers")
        .and_then(|value| value.as_object())
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
        .collect();
    Some(ResolvedStream {
        stream_url: stream_url.to_owned(),
        thumb_url: info
            .get("thumbnail")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned(),
        duration_sec: info
            .get("duration")
            .and_then(|v| v.as_f64())
            .unwrap_or_default(),
        content_length: info
            .get("filesize")
            .and_then(|v| v.as_u64())
            .filter(|n| *n > 0),
        mime_type: if info.get("ext").and_then(|v| v.as_str()) == Some("webm") {
            "audio/webm".to_owned()
        } else {
            "audio/mp4".to_owned()
        },
        http_headers,
    })
}

/// Fetches similar YouTube tracks via `RD<VIDEO_ID>` Radio Mix (deduplicated against `exclude`).
pub fn fetch_related_youtube(
    video_url: &str,
    exclude: &[String],
    limit: usize,
    cancel: &AtomicBool,
) -> ServiceOutcome<Vec<TrackInfo>> {
    static RADIO_PROCESS: Mutex<()> = Mutex::new(());
    let _process = RADIO_PROCESS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if cancel.load(Ordering::Acquire) {
        return ServiceOutcome::Cancelled;
    }
    let exe = match ensure_ytdlp_exe() {
        Ok(path) => path,
        Err(error) => return ServiceOutcome::Unavailable(error),
    };
    let Some(vid) = extract_video_id(video_url) else {
        return ServiceOutcome::Success(Vec::new());
    };
    let limit = limit.clamp(1, 15);
    let mix_url = format!("https://www.youtube.com/watch?v={vid}&list=RD{vid}");
    let end = (limit + 4).to_string();
    match run_ytdlp_cancellable(
        &exe,
        &[
            "--ignore-config",
            "--flat-playlist",
            "--dump-single-json",
            "--no-warnings",
            "--playlist-end",
            &end,
            "--socket-timeout",
            "10",
            &mix_url,
        ],
        YTDLP_TIMEOUT,
        cancel,
    ) {
        ServiceOutcome::Success(raw) => ServiceOutcome::Success(
            parse_ytdlp_search_json(&raw, limit + 4)
                .into_iter()
                .filter(|track| !exclude.contains(&track.reference))
                .take(limit)
                .collect(),
        ),
        ServiceOutcome::Cancelled => ServiceOutcome::Cancelled,
        ServiceOutcome::Failure { code, message } => ServiceOutcome::Failure { code, message },
        other => ServiceOutcome::Unavailable(other.user_message()),
    }
}

/// Background deduplicated stream + **first `768 KB` audio-head** preload so clicking Next
/// starts playing in milliseconds instead of waiting for TLS + CDN + DASH init.
type PreparedSource = (
    String,
    u8,
    ResolvedStream,
    String,
    windows::Media::Core::MediaSource,
);
static PREPARED: Mutex<Option<PreparedSource>> = Mutex::new(None);
static PREFETCH_RETRY: Mutex<Option<(String, Instant)>> = Mutex::new(None);
static PREPARED_CHANGED: OnceLock<std::sync::Condvar> = OnceLock::new();

pub fn take_prepared_source(
    video_url: &str,
    tier: u8,
    stream: &ResolvedStream,
) -> Option<(String, windows::Media::Core::MediaSource)> {
    let identity = stream_identity(video_url);
    let mut slot = PREPARED.lock().ok()?;
    if slot
        .as_ref()
        .is_some_and(|(key, saved_tier, prepared, _, _)| {
            key == &identity && *saved_tier == tier && prepared.stream_url == stream.stream_url
        })
    {
        return slot.take().map(|(_, _, _, route, source)| (route, source));
    }
    None
}

pub fn claim_prepared_source(
    video_url: &str,
    tier: u8,
    wait: Duration,
) -> Option<(ResolvedStream, String, windows::Media::Core::MediaSource)> {
    let identity = stream_identity(video_url);
    let key = cache_key(&identity, tier);
    let deadline = Instant::now() + wait.min(Duration::from_millis(250));
    loop {
        if let Ok(mut prepared) = PREPARED.lock()
            && prepared
                .as_ref()
                .is_some_and(|(id, saved_tier, stream, _, _)| {
                    id == &identity
                        && *saved_tier == tier
                        && cached_stream(&key)
                            .is_some_and(|(cached, _)| cached.stream_url == stream.stream_url)
                })
        {
            return prepared
                .take()
                .map(|(_, _, stream, route, source)| (stream, route, source));
        }
        if wait.is_zero() || Instant::now() >= deadline {
            if let Ok(jobs) = inflight_preloads().lock()
                && let Some(cancel) = jobs.get(&identity)
            {
                cancel.store(true, Ordering::Release);
            }
            return None;
        }
        let pending = inflight_preloads()
            .lock()
            .is_ok_and(|jobs| jobs.contains_key(&identity));
        if !pending {
            return None;
        }
        let Ok(prepared) = PREPARED.lock() else {
            return None;
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        match PREPARED_CHANGED
            .get_or_init(std::sync::Condvar::new)
            .wait_timeout(prepared, remaining)
        {
            Ok((guard, timeout)) => {
                drop(guard);
                if timeout.timed_out() {
                    if let Ok(jobs) = inflight_preloads().lock()
                        && let Some(cancel) = jobs.get(&identity)
                    {
                        cancel.store(true, Ordering::Release);
                    }
                    return None;
                }
            }
            Err(_) => return None,
        }
    }
}

pub fn preload_youtube_stream(video_url: String, tier: u8) -> bool {
    if !is_ytdlp_ready() || !is_valid_http_url(&video_url) {
        return false;
    }
    let video_url = stream_identity(&video_url);
    let key = cache_key(&video_url, tier);
    if let Ok(mut slot) = PREPARED.lock() {
        if slot
            .as_ref()
            .is_some_and(|(id, saved_tier, prepared, _, _)| {
                id == &video_url
                    && *saved_tier == tier
                    && cached_stream(&key)
                        .is_some_and(|(stream, _)| stream.stream_url == prepared.stream_url)
            })
        {
            return true;
        }
        slot.take();
    }
    if PREFETCH_RETRY.lock().is_ok_and(|slot| {
        slot.as_ref()
            .is_some_and(|(id, until)| id == &key && Instant::now() < *until)
    }) {
        return false;
    }
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let Ok(mut jobs) = inflight_preloads().lock() else {
            return false;
        };
        if jobs.contains_key(&video_url) || jobs.len() >= 2 {
            return false;
        }
        jobs.insert(video_url.clone(), cancel.clone());
    }
    let job_url = video_url.clone();
    let result = std::thread::Builder::new()
        .name("winbar-v3-ytdlp-preload".into())
        .spawn(move || {
            let prepared = (|| {
                let ServiceOutcome::Success(stream) =
                    resolve_audio_stream_cancellable(&job_url, tier, false, &cancel)
                else {
                    return None;
                };
                let url = crate::media::stream_proxy::register_preload_stream(&job_url, &stream)?;
                if cancel.load(Ordering::Acquire) {
                    return None;
                }
                let ServiceOutcome::Success(source) =
                    crate::media::backend::MediaFoundationPlayer::open_stream_source(&url, &cancel)
                else {
                    return None;
                };
                let _ = crate::media::stream_proxy::preload_head_cancellable(
                    &job_url, &stream, &cancel,
                );
                Some((job_url.clone(), tier, stream, url, source))
            })();
            if let Ok(mut jobs) = inflight_preloads().lock() {
                if !cancel.load(Ordering::Acquire) {
                    if let Some(prepared) = prepared {
                        if let Ok(mut slot) = PREPARED.lock() {
                            *slot = Some(prepared);
                        }
                    } else if let Ok(mut retry) = PREFETCH_RETRY.lock() {
                        *retry = Some((key, Instant::now() + Duration::from_secs(3)));
                    }
                }
                jobs.remove(&job_url);
            }
            PREPARED_CHANGED
                .get_or_init(std::sync::Condvar::new)
                .notify_all();
        });
    if result.is_err()
        && let Ok(mut jobs) = inflight_preloads().lock()
    {
        jobs.remove(&video_url);
    }
    false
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

    if crate::media::process::shutting_down() {
        return None;
    }
    let deadline = Instant::now() + Duration::from_secs(9);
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
                if crate::media::process::shutting_down() || Instant::now() >= deadline {
                    out.clear();
                    break;
                }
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
pub fn download_thumb_cached(url: &str) -> Option<Arc<[u8]>> {
    if crate::media::process::shutting_down() || !is_valid_http_url(url) {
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
    let bytes = download_bytes_winhttp(url, 2 * 1024 * 1024);
    if let Ok(mut set) = inflight_thumbs().lock() {
        set.remove(url);
    }
    let bytes = bytes?;
    if !bytes.is_empty() {
        let bytes: Arc<[u8]> = bytes.into();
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
    fn stream_cache_keeps_recent_hits_and_caps_signed_url_lifetime() {
        let mut cache = BoundedCache::new(2);
        cache.insert("a".into(), 1);
        cache.insert("b".into(), 2);
        assert_eq!(cache.get("a"), Some(&1));
        cache.insert("c".into(), 3);
        assert_eq!(cache.get("b"), None);
        let now = std::time::UNIX_EPOCH + Duration::from_secs(1000);
        assert_eq!(
            stream_lifetime("https://example.test/?a=1&expire=1080", now),
            Duration::from_secs(50)
        );
        assert_eq!(
            stream_lifetime("https://example.test/?expire=1020", now),
            Duration::ZERO
        );
        assert_eq!(
            stream_lifetime("https://example.test/?expire=9000", now),
            STREAM_TTL
        );
    }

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
    fn resolved_metadata_uses_selected_format_and_exact_size() {
        let raw = r#"{"url":"https://example.test/audio","ext":"m4a","duration":60,"filesize_approx":1234,"http_headers":{"User-Agent":"test"}}"#;
        let stream = parse_resolved_stream(raw).unwrap();
        assert_eq!(stream.mime_type, "audio/mp4");
        assert_eq!(stream.duration_sec, 60.0);
        assert_eq!(stream.content_length, None);
        assert_eq!(
            stream.http_headers,
            vec![("User-Agent".into(), "test".into())]
        );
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

    #[test]
    fn parses_official_ytdlp_sha256sums() {
        let digest = "a".repeat(64);
        let body = format!(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  yt-dlp\n\
             {digest} *yt-dlp.exe\n"
        );
        assert_eq!(
            parse_ytdlp_sha256sums(&body).as_deref(),
            Some(digest.as_str())
        );
        assert!(parse_ytdlp_sha256sums("deadbeef  yt-dlp.exe\n").is_none());
        assert!(parse_ytdlp_sha256sums("empty").is_none());
    }

    #[test]
    fn rejects_corrupt_non_pe_ytdlp_download() {
        let tmp = std::env::temp_dir().join(format!("ib-ytdlp-bad-{}.exe", std::process::id()));
        std::fs::write(&tmp, b"not an executable").unwrap();
        assert!(verify_ytdlp_pe(&tmp).is_err());
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn ytdlp_cancellation_flag_can_be_reset() {
        cancel_ytdlp_download();
        assert!(ytdlp_cancel_flag().load(Ordering::Acquire));
        YTDLP_CANCEL.store(false, Ordering::Release);
        assert!(!ytdlp_cancel_flag().load(Ordering::Acquire));
    }
}
