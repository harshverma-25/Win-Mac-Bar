//! Fast native WinHTTP YouTube search autocomplete suggestions (`0 MB` extra crates).
//!
//! Calls `https://suggestqueries.google.com/complete/search?client=firefox&ds=yt&q=...`
//! directly over Windows WinHTTP (never touches or blocks the Python `yt_dlp` worker), with:
//! - Strict `2.5 s` timeouts and `16 KB` response cap.
//! - Bounded `48`-entry in-memory cache for instant backspace/repeat typing.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::{HSTRING, PCWSTR};

const MAX_CACHE: usize = 48;
const MAX_BODY_BYTES: usize = 16 * 1024;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;

struct WinHttpHandle(*mut core::ffi::c_void);
unsafe impl Send for WinHttpHandle {}

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
            self.0 = std::ptr::null_mut();
        }
    }
}

struct SuggestCache {
    map: HashMap<String, Vec<String>>,
    order: VecDeque<String>,
}

fn cache() -> &'static Mutex<SuggestCache> {
    static C: OnceLock<Mutex<SuggestCache>> = OnceLock::new();
    C.get_or_init(|| {
        Mutex::new(SuggestCache {
            map: HashMap::new(),
            order: VecDeque::new(),
        })
    })
}

/// Percent-encodes a UTF-8 search query safely for an HTTP query string.
pub fn url_encode_query(q: &str) -> String {
    let mut out = String::with_capacity(q.len() + 8);
    for b in q.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Parses YouTube/Google Firefox-client autocomplete JSON: `["query", ["s1", "s2", ...]]`.
pub fn parse_suggest_json(raw: &str, limit: usize) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(arr) = val.get(1).and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| v.as_str())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .take(limit)
        .collect()
}

/// Fetches up to `limit` live YouTube search autocomplete suggestions over WinHTTP.
pub fn fetch_youtube_suggestions(query: &str, limit: usize) -> Vec<String> {
    let trimmed = query.trim();
    if trimmed.chars().count() < 2 {
        return Vec::new();
    }
    let lim = limit.clamp(1, 8);
    let key = trimmed.to_ascii_lowercase();
    if let Ok(c) = cache().lock()
        && let Some(hit) = c.map.get(&key)
    {
        return hit.iter().take(lim).cloned().collect();
    }

    let path = format!(
        "/complete/search?client=firefox&ds=yt&q={}",
        url_encode_query(trimmed)
    );
    let Some(raw) = http_get_suggest(&path) else {
        return Vec::new();
    };
    let items = parse_suggest_json(&raw, 8);
    if !items.is_empty()
        && let Ok(mut c) = cache().lock()
    {
        if c.map.len() >= MAX_CACHE
            && !c.map.contains_key(&key)
            && let Some(old) = c.order.pop_front()
        {
            c.map.remove(&old);
        }
        if !c.map.contains_key(&key) {
            c.order.push_back(key.clone());
        }
        c.map.insert(key, items.clone());
    }
    items.into_iter().take(lim).collect()
}

fn http_get_suggest(path: &str) -> Option<String> {
    let session = WinHttpHandle(unsafe {
        WinHttpOpen(
            PCWSTR(HSTRING::from("WinBar/3.0").as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    });
    if session.0.is_null() {
        return None;
    }
    unsafe {
        let _ = WinHttpSetTimeouts(session.0, 2000, 2000, 2000, 2500);
    }
    let connect = WinHttpHandle(unsafe {
        WinHttpConnect(
            session.0,
            PCWSTR(HSTRING::from("suggestqueries.google.com").as_ptr()),
            443,
            0,
        )
    });
    if connect.0.is_null() {
        return None;
    }
    let req = WinHttpHandle(unsafe {
        WinHttpOpenRequest(
            connect.0,
            PCWSTR(HSTRING::from("GET").as_ptr()),
            PCWSTR(HSTRING::from(path).as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_OPEN_REQUEST_FLAGS(WINHTTP_FLAG_SECURE),
        )
    });
    if req.0.is_null() {
        return None;
    }
    if unsafe { WinHttpSendRequest(req.0, None, None, 0, 0, 0) }.is_err() {
        return None;
    }
    if unsafe { WinHttpReceiveResponse(req.0, std::ptr::null_mut()) }.is_err() {
        return None;
    }
    let mut status: u32 = 0;
    let mut status_len = std::mem::size_of::<u32>() as u32;
    let _ = unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut status_len,
            std::ptr::null_mut(),
        )
    };
    if status != 200 {
        return None;
    }

    let mut body = Vec::with_capacity(1024);
    loop {
        if body.len() >= MAX_BODY_BYTES {
            break;
        }
        let mut avail: u32 = 0;
        if unsafe { WinHttpQueryDataAvailable(req.0, &mut avail) }.is_err() || avail == 0 {
            break;
        }
        let want = (avail as usize).min(MAX_BODY_BYTES - body.len());
        let mut chunk = vec![0u8; want];
        let mut read_n: u32 = 0;
        if unsafe { WinHttpReadData(req.0, chunk.as_mut_ptr().cast(), want as u32, &mut read_n) }
            .is_err()
            || read_n == 0
        {
            break;
        }
        body.extend_from_slice(&chunk[..read_n as usize]);
    }
    Some(String::from_utf8_lossy(&body).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_parses_youtube_suggestions() {
        assert_eq!(url_encode_query("kesariya song"), "kesariya+song");
        assert_eq!(url_encode_query("a&b=c"), "a%26b%3Dc");
        let raw = r#"["kesariya",["kesariya","kesariya brahmastra","kesariya arijit singh","  ","kesariya lyrics"]]"#;
        let out = parse_suggest_json(raw, 3);
        assert_eq!(
            out,
            vec!["kesariya", "kesariya brahmastra", "kesariya arijit singh"]
        );
        assert!(parse_suggest_json("invalid", 5).is_empty());
    }
}
