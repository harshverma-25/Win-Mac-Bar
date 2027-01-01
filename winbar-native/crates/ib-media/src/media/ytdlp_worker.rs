//! Warm persistent `yt_dlp` Python JSON-lines worker matching WinBar V2 (`local_player.py`).
//!
//! Keeps warm `_SEARCH_YDL` and `_STREAM_YDL` instances alive in one hidden background process
//! (`CREATE_NO_WINDOW`) so repeat YouTube searches, stream resolves, Radio Mix (`RD<ID>`) fetches,
//! and thumbnail downloads run instantaneously without cold Python/yt-dlp startup overhead.
//! Gracefully reports `Unavailable` if no Python with `yt_dlp` is installed so `ytdlp.rs` can
//! fall back to the standalone `yt-dlp.exe` CLI.

use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::media::{TrackInfo, TrackSource};
use crate::services::ServiceOutcome;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_RESPAWNS: u32 = 3;
const WORKER_READ_TIMEOUT: Duration = Duration::from_secs(12);

/// Exact V2 `yt_dlp` warm worker script (JSON-lines over stdin/stdout, UTF-8).
const WORKER_SCRIPT: &str = r#"
import base64, json, re, sys, urllib.request
try:
    import yt_dlp
except Exception as exc:
    sys.stdout.write(json.dumps({"ready": False, "error": str(exc)}) + "\n")
    sys.stdout.flush()
    sys.exit(2)

AUDIO_T0 = (
    "bestaudio[ext=m4a][protocol=https]/"
    "bestaudio[acodec^=mp4a][protocol=https]/"
    "bestaudio[protocol=https]/"
    "bestaudio[ext=m4a]/"
    "bestaudio"
)
AUDIO_T1 = (
    "bestaudio[ext=webm][protocol=https]/"
    "bestaudio[acodec=opus][protocol=https]/"
    "bestaudio[protocol=https]/"
    "bestaudio"
)
AUDIO_T2 = (
    "worstaudio[ext=m4a][protocol=https]/"
    "worstaudio[protocol=https]/"
    "bestaudio"
)

_search_ydl = yt_dlp.YoutubeDL({
    "quiet": True,
    "no_warnings": True,
    "extract_flat": True,
    "skip_download": True,
    "noplaylist": True,
    "socket_timeout": 10,
})
_stream_ydls = {}
def _get_stream_ydl(tier):
    fmt = AUDIO_T0 if tier == 0 else (AUDIO_T1 if tier == 1 else AUDIO_T2)
    ydl = _stream_ydls.get(tier)
    if ydl is None:
        ydl = yt_dlp.YoutubeDL({
            "quiet": True,
            "no_warnings": True,
            "skip_download": True,
            "noplaylist": True,
            "socket_timeout": 10,
            "format": fmt,
        })
        _stream_ydls[tier] = ydl
    return ydl
_radio_ydl = yt_dlp.YoutubeDL({
    "quiet": True,
    "no_warnings": True,
    "extract_flat": True,
    "skip_download": True,
    "playlistend": 14,
    "socket_timeout": 10,
})

def _to_track(e):
    vid_url = e.get("url") or (f"https://www.youtube.com/watch?v={e['id']}" if e.get("id") else "")
    if not vid_url or not str(vid_url).startswith(("http://", "https://")):
        return None
    thumbs = e.get("thumbnails") or []
    thumb_url = thumbs[-1].get("url", "") if thumbs else ""
    return {
        "source": "youtube",
        "title": (e.get("title") or "Untitled").strip(),
        "artist": (e.get("uploader") or e.get("channel") or "YouTube").strip(),
        "ref": str(vid_url),
        "duration": float(e.get("duration") or 0.0),
        "thumb_url": str(thumb_url or ""),
    }

def _extract_vid(url):
    m = re.search(r"(?:v=|youtu\.be/|/shorts/)([A-Za-z0-9_-]{11})", url or "")
    return m.group(1) if m else None

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
sys.stdout.write(json.dumps({"ready": True}) + "\n")
sys.stdout.flush()

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    try:
        req = json.loads(line)
    except Exception:
        continue
    cmd = req.get("cmd")
    rid = req.get("id", 0)
    if cmd == "quit":
        sys.stdout.write(json.dumps({"id": rid, "ok": True}) + "\n")
        sys.stdout.flush()
        break
    try:
        if cmd == "search":
            q = str(req.get("query") or "").strip()
            lim = max(1, min(10, int(req.get("limit") or 6)))
            info = _search_ydl.extract_info(f"ytsearch{lim}:{q}", download=False)
            entries = (info or {}).get("entries") or []
            tracks = [t for t in (_to_track(e) for e in entries if e) if t is not None][:lim]
            resp = {"id": rid, "ok": True, "tracks": tracks}
        elif cmd == "resolve":
            url = str(req.get("url") or "").strip()
            tier = int(req.get("tier") or 0)
            if not url.startswith(("http://", "https://")):
                raise ValueError("Invalid URL")
            info = _get_stream_ydl(tier).extract_info(url, download=False)
            s_url = (info or {}).get("url") or ""
            if not s_url.startswith(("http://", "https://")):
                raise RuntimeError("No playable HTTP audio stream URL")
            resp = {
                "id": rid,
                "ok": True,
                "stream_url": s_url,
                "thumb_url": str((info or {}).get("thumbnail") or ""),
                "duration": float((info or {}).get("duration") or 0.0),
                "content_length": int((info or {}).get("filesize") or (info or {}).get("filesize_approx") or 0),
                "mime_type": f"audio/{(info or {}).get('ext') or 'mp4'}",
                "http_headers": {str(k): str(v) for k, v in ((info or {}).get("http_headers") or {}).items()},
            }
        elif cmd == "radio":
            url = str(req.get("url") or "").strip()
            exclude = set(req.get("exclude") or [])
            lim = max(1, min(15, int(req.get("limit") or 10)))
            vid = _extract_vid(url)
            if not vid:
                resp = {"id": rid, "ok": True, "tracks": []}
            else:
                mix = _radio_ydl.extract_info(f"https://www.youtube.com/watch?v={vid}&list=RD{vid}", download=False)
                entries = (mix or {}).get("entries") or []
                tracks = []
                for e in entries:
                    if not e:
                        continue
                    t = _to_track(e)
                    if not t:
                        continue
                    eid = e.get("id") or ""
                    if t["ref"] in exclude or (eid and any(eid in x for x in exclude)):
                        continue
                    tracks.append(t)
                    if len(tracks) >= lim:
                        break
                resp = {"id": rid, "ok": True, "tracks": tracks}
        elif cmd == "thumb":
            url = str(req.get("url") or "").strip()
            if not url.startswith(("http://", "https://")):
                raise ValueError("Invalid thumbnail URL")
            rq = urllib.request.Request(url, headers={"User-Agent": "WinBar/3.0"})
            with urllib.request.urlopen(rq, timeout=4.0) as r:
                data = r.read(2 * 1024 * 1024)
            resp = {"id": rid, "ok": True, "b64": base64.b64encode(data).decode("ascii")}
        else:
            resp = {"id": rid, "ok": False, "error": f"Unknown cmd: {cmd}"}
    except Exception as exc:
        resp = {"id": rid, "ok": False, "error": str(exc)[:160]}
    sys.stdout.write(json.dumps(resp) + "\n")
    sys.stdout.flush()
"#;

/// Resolved YouTube stream info returned by the warm `yt_dlp` worker.
#[derive(Debug, Clone)]
pub struct ResolvedStream {
    pub stream_url: String,
    pub thumb_url: String,
    pub duration_sec: f64,
    pub content_length: Option<u64>,
    pub mime_type: String,
    pub http_headers: Vec<(String, String)>,
}

struct WorkerConn {
    _job: crate::media::process::MusicChildJob,
    child: Child,
    stdin: ChildStdin,
    stdout_rx: mpsc::Receiver<Option<String>>,
    next_id: u64,
    last_used: Instant,
}

struct WorkerSlot {
    conn: Option<WorkerConn>,
    respawns: u32,
    permanently_unavailable: bool,
}

fn slot() -> &'static Mutex<WorkerSlot> {
    static S: OnceLock<Mutex<WorkerSlot>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(WorkerSlot {
            conn: None,
            respawns: 0,
            permanently_unavailable: false,
        })
    })
}

/// Locates a Python interpreter with `yt_dlp` installed (prefers project `.venv`).
pub fn find_python_exe() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        let mut dir_opt = exe.parent();
        for _ in 0..5 {
            let Some(dir) = dir_opt else { break };
            let cand = dir.join(".venv").join("Scripts").join("python.exe");
            if cand.is_file() {
                return Some(cand);
            }
            dir_opt = dir.parent();
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let cand = dir.join("python.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn spawn_worker() -> std::result::Result<WorkerConn, String> {
    if !cfg!(debug_assertions) {
        return Err("Production uses the managed standalone yt-dlp component".to_owned());
    }
    let py = find_python_exe().ok_or_else(|| "Python with yt_dlp not found".to_owned())?;
    let mut command = Command::new(&py);
    command
        .args(["-u", "-c", WORKER_SCRIPT])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    let (mut child, job) = crate::media::process::spawn(&mut command)
        .map_err(|error| format!("Failed to start yt_dlp worker: {error}"))?;
    let stdin = child.stdin.take().ok_or("missing worker stdin")?;
    let stdout = child.stdout.take().ok_or("missing worker stdout")?;
    let (tx, stdout_rx) = mpsc::sync_channel(8);
    let _ = std::thread::Builder::new()
        .name("winbar-v3-ytdlp-reader".to_owned())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => {
                        let _ = tx.send(None);
                        break;
                    }
                    Ok(_) => {
                        if tx.send(Some(line)).is_err() {
                            break;
                        }
                    }
                }
            }
        });
    let ready_line = stdout_rx
        .recv_timeout(WORKER_READ_TIMEOUT)
        .map_err(|_| {
            let _ = child.kill();
            let _ = child.wait();
            "worker ready timed out".to_owned()
        })?
        .ok_or_else(|| {
            let _ = child.kill();
            let _ = child.wait();
            "worker exited before ready".to_owned()
        })?;
    let ready: Value = serde_json::from_str(ready_line.trim())
        .map_err(|e| format!("worker ready parse failed: {e}"))?;
    if !ready
        .get("ready")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        let _ = child.kill();
        let _ = child.wait();
        let msg = ready
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("yt_dlp unavailable");
        return Err(msg.to_owned());
    }
    tracing::info!(python = %py.display(), "Warm yt_dlp worker initialized (T0/T1/T2/radio pooled)");
    Ok(WorkerConn {
        _job: job,
        child,
        stdin,
        stdout_rx,
        next_id: 1,
        last_used: Instant::now(),
    })
}

fn call_worker(mut payload: Value) -> ServiceOutcome<Value> {
    let Ok(mut guard) = slot().lock() else {
        return ServiceOutcome::Failure {
            code: None,
            message: "yt_dlp worker lock poisoned".to_owned(),
        };
    };
    if guard.permanently_unavailable {
        return ServiceOutcome::Unavailable("yt_dlp Python worker unavailable".to_owned());
    }
    if guard.conn.is_none() {
        if guard.respawns >= MAX_RESPAWNS {
            guard.permanently_unavailable = true;
            return ServiceOutcome::Unavailable("yt_dlp Python worker unavailable".to_owned());
        }
        guard.respawns += 1;
        match spawn_worker() {
            Ok(c) => guard.conn = Some(c),
            Err(msg) => {
                tracing::info!(reason = %msg, "Warm yt_dlp worker unavailable; CLI fallback enabled");
                guard.permanently_unavailable = true;
                return ServiceOutcome::Unavailable(msg);
            }
        }
    }
    let conn = guard.conn.as_mut().unwrap();
    let rid = conn.next_id;
    conn.next_id += 1;
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("id".to_owned(), json!(rid));
    }
    let line = format!("{payload}\n");
    if conn.stdin.write_all(line.as_bytes()).is_err() || conn.stdin.flush().is_err() {
        let mut dead = guard.conn.take().unwrap();
        let _ = dead.child.kill();
        let _ = dead.child.wait();
        return ServiceOutcome::Unavailable("yt_dlp worker pipe closed".to_owned());
    }
    let resp_line = match conn.stdout_rx.recv_timeout(WORKER_READ_TIMEOUT) {
        Ok(Some(line)) => line,
        Ok(None) => {
            let mut dead = guard.conn.take().unwrap();
            let _ = dead.child.kill();
            let _ = dead.child.wait();
            return ServiceOutcome::Unavailable("yt_dlp worker exited".to_owned());
        }
        Err(_) => {
            tracing::warn!("Warm yt_dlp worker timed out; restarting cleanly");
            let mut dead = guard.conn.take().unwrap();
            let _ = dead.child.kill();
            let _ = dead.child.wait();
            return ServiceOutcome::Failure {
                code: None,
                message: "YouTube request timed out — retrying…".to_owned(),
            };
        }
    };
    conn.last_used = Instant::now();
    let Ok(val) = serde_json::from_str::<Value>(resp_line.trim()) else {
        return ServiceOutcome::Failure {
            code: None,
            message: "Invalid response from yt_dlp worker".to_owned(),
        };
    };
    if let Some(resp_id) = val.get("id").and_then(|v| v.as_u64())
        && resp_id != rid
    {
        tracing::warn!(
            expected = rid,
            got = resp_id,
            "Mismatched yt_dlp JSON-RPC id"
        );
        let mut dead = guard.conn.take().unwrap();
        let _ = dead.child.kill();
        let _ = dead.child.wait();
        return ServiceOutcome::Failure {
            code: None,
            message: "YouTube worker desynchronized — retrying…".to_owned(),
        };
    }
    // Successful round-trip resets respawn budget so transient crashes don't permanently disable worker.
    guard.respawns = 0;
    if val.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        ServiceOutcome::Success(val)
    } else {
        let err = val
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("yt_dlp request failed")
            .to_owned();
        ServiceOutcome::Failure {
            code: None,
            message: err,
        }
    }
}

fn parse_tracks(val: &Value) -> Vec<TrackInfo> {
    val.get("tracks")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    let r = e.get("ref").and_then(|v| v.as_str())?;
                    let title = e.get("title").and_then(|v| v.as_str())?;
                    if !crate::media::ytdlp::is_valid_http_url(r) {
                        return None;
                    }
                    Some(TrackInfo {
                        source: TrackSource::YouTube,
                        title: title.to_owned(),
                        artist: e
                            .get("artist")
                            .and_then(|v| v.as_str())
                            .unwrap_or("YouTube")
                            .to_owned(),
                        reference: r.to_owned(),
                        duration_sec: e.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0),
                        thumb_url: e
                            .get("thumb_url")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn search(query: &str, limit: usize) -> ServiceOutcome<Vec<TrackInfo>> {
    match call_worker(json!({ "cmd": "search", "query": query, "limit": limit })) {
        ServiceOutcome::Success(v) => ServiceOutcome::Success(parse_tracks(&v)),
        ServiceOutcome::Unavailable(m) => ServiceOutcome::Unavailable(m),
        ServiceOutcome::Failure { code, message } => ServiceOutcome::Failure { code, message },
        other => ServiceOutcome::Failure {
            code: None,
            message: other.user_message(),
        },
    }
}

pub fn resolve(url: &str, tier: u8) -> ServiceOutcome<ResolvedStream> {
    match call_worker(json!({ "cmd": "resolve", "url": url, "tier": tier })) {
        ServiceOutcome::Success(v) => {
            let stream_url = v
                .get("stream_url")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_owned();
            if !crate::media::ytdlp::is_valid_http_url(&stream_url) {
                return ServiceOutcome::Failure {
                    code: None,
                    message: "Invalid stream URL returned".to_owned(),
                };
            }
            let content_length = v
                .get("content_length")
                .and_then(|d| d.as_u64())
                .filter(|&l| l > 0);
            let mime_raw = v
                .get("mime_type")
                .and_then(|s| s.as_str())
                .unwrap_or("audio/mp4");
            let mime_type = if mime_raw.contains("webm") {
                "audio/webm".to_owned()
            } else if mime_raw.contains("ogg") {
                "audio/ogg".to_owned()
            } else {
                "audio/mp4".to_owned()
            };
            let http_headers: Vec<(String, String)> = v
                .get("http_headers")
                .and_then(|h| h.as_object())
                .map(|obj| {
                    obj.iter()
                        .filter_map(|(k, val)| Some((k.clone(), val.as_str()?.to_owned())))
                        .collect()
                })
                .unwrap_or_default();
            ServiceOutcome::Success(ResolvedStream {
                stream_url,
                thumb_url: v
                    .get("thumb_url")
                    .and_then(|s| s.as_str())
                    .unwrap_or("")
                    .to_owned(),
                duration_sec: v.get("duration").and_then(|d| d.as_f64()).unwrap_or(0.0),
                content_length,
                mime_type,
                http_headers,
            })
        }
        ServiceOutcome::Unavailable(m) => ServiceOutcome::Unavailable(m),
        ServiceOutcome::Failure { code, message } => ServiceOutcome::Failure { code, message },
        other => ServiceOutcome::Failure {
            code: None,
            message: other.user_message(),
        },
    }
}

pub fn fetch_radio(
    video_url: &str,
    exclude: &[String],
    limit: usize,
) -> ServiceOutcome<Vec<TrackInfo>> {
    match call_worker(json!({
        "cmd": "radio",
        "url": video_url,
        "exclude": exclude,
        "limit": limit,
    })) {
        ServiceOutcome::Success(v) => ServiceOutcome::Success(parse_tracks(&v)),
        ServiceOutcome::Unavailable(m) => ServiceOutcome::Unavailable(m),
        ServiceOutcome::Failure { code, message } => ServiceOutcome::Failure { code, message },
        other => ServiceOutcome::Failure {
            code: None,
            message: other.user_message(),
        },
    }
}

pub fn fetch_thumb(url: &str) -> Option<Vec<u8>> {
    if !crate::media::ytdlp::is_valid_http_url(url) {
        return None;
    }
    let ServiceOutcome::Success(v) = call_worker(json!({ "cmd": "thumb", "url": url })) else {
        return None;
    };
    let b64 = v.get("b64").and_then(|s| s.as_str())?;
    decode_base64(b64)
}

/// Pre-spawns the warm Python `yt_dlp` worker in the background so first search/play is fast.
pub fn prewarm() {
    if !cfg!(debug_assertions) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("winbar-v3-ytdlp-prewarm".to_owned())
        .spawn(|| {
            if let Ok(mut guard) = slot().lock()
                && guard.conn.is_none()
                && !guard.permanently_unavailable
                && guard.respawns < MAX_RESPAWNS
            {
                guard.respawns += 1;
                match spawn_worker() {
                    Ok(c) => {
                        guard.respawns = 0;
                        guard.conn = Some(c);
                    }
                    Err(_) => {
                        guard.permanently_unavailable = true;
                    }
                }
            }
        });
}

/// Retires the development worker between bursts of requests without waiting on the UI thread.
pub fn retire_idle_worker() {
    if !cfg!(debug_assertions) {
        return;
    }
    let Ok(mut guard) = slot().try_lock() else {
        return;
    };
    if guard
        .conn
        .as_ref()
        .is_some_and(|conn| conn.last_used.elapsed() >= Duration::from_secs(60))
        && let Some(mut conn) = guard.conn.take()
    {
        let _ = conn.child.kill();
        std::thread::spawn(move || {
            let _ = conn.child.wait();
        });
    }
}

/// Cleanly terminates the warm Python `yt_dlp` worker process on app shutdown.
pub fn shutdown() {
    if let Ok(mut guard) = slot().try_lock() {
        guard.permanently_unavailable = true;
        guard.conn.take();
    }
    // The shared process registry has already terminated worker jobs. Do not join an
    // in-flight request or write into a potentially full worker stdin during shutdown.
}

/// Compact pure-Rust standard base64 decoder (avoids adding an external crate).
pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a' + 26) as u32),
            b'0'..=b'9' => Some((b - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        if chunk.len() < 2 {
            break;
        }
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push(((a << 2) | (b >> 4)) as u8);
        if chunk.len() >= 3 && chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((((b & 0x0F) << 4) | (c >> 2)) as u8);
            if chunk.len() >= 4 && chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((((c & 0x03) << 6) | d) as u8);
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_decoder_round_trips_samples() {
        assert_eq!(
            decode_base64("SGVsbG8=").as_deref(),
            Some(b"Hello".as_slice())
        );
        assert_eq!(
            decode_base64("V2luQmFy").as_deref(),
            Some(b"WinBar".as_slice())
        );
        assert_eq!(decode_base64("").as_deref(), Some(b"".as_slice()));
    }
}
