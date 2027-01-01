//! `clipboard` widget: rich typed clipboard gallery (Text, Links, Colors, Images, Files)
//! with OS privacy exclusions, app ignore blocklist, pinning, search, and persistent pins.

use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::render::glass::Rgba;

/// Maximum unpinned history items (pinned items are preserved independently).
pub const MAX_CLIPBOARD_ITEMS: usize = 30;
/// Maximum UTF-8 byte length per retained text snippet (`64 KB`).
pub const MAX_CLIPBOARD_BYTES: usize = 65_536;
/// Maximum retained PNG bytes per image preview (`4 MB`).
pub const MAX_CLIPBOARD_IMAGE_BYTES: usize = 4 * 1024 * 1024;

/// Sensitive Windows clipboard format names that unconditionally exclude history capture.
pub const EXCLUDED_CLIPBOARD_FORMATS: &[&str] = &[
    "ExcludeClipboardContentFromMonitorProcessing",
    "application/x-kde-passwordManagerHint",
];

/// Windows clipboard history opt-out format (excluded only when little-endian DWORD == 0).
pub const CAN_INCLUDE_IN_HISTORY_FORMAT: &str = "CanIncludeInClipboardHistory";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipboardKind {
    Text,
    Link,
    Image,
    Files,
    Color,
}

impl ClipboardKind {
    pub fn icon_label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Link => "Link",
            Self::Image => "Image",
            Self::Files => "Files",
            Self::Color => "Color",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClipboardFilter {
    #[default]
    All,
    Text,
    Links,
    Images,
    Files,
}

impl ClipboardFilter {
    pub const ALL: &'static [Self] = &[
        Self::All,
        Self::Text,
        Self::Links,
        Self::Images,
        Self::Files,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Text => "Text",
            Self::Links => "Links",
            Self::Images => "Images",
            Self::Files => "Files",
        }
    }

    pub fn matches(self, kind: ClipboardKind) -> bool {
        match self {
            Self::All => true,
            Self::Text => matches!(kind, ClipboardKind::Text | ClipboardKind::Color),
            Self::Links => kind == ClipboardKind::Link,
            Self::Images => kind == ClipboardKind::Image,
            Self::Files => kind == ClipboardKind::Files,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClipboardEntry {
    pub id: u64,
    pub kind: ClipboardKind,
    pub content: String,
    pub image_bytes: Option<Arc<[u8]>>,
    pub file_paths: Vec<String>,
    pub source_app: Option<String>,
    pub created_epoch: u64,
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PinnedRecord {
    kind: ClipboardKind,
    content: String,
    source_app: Option<String>,
    created_epoch: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct EncryptedHistoryRecord {
    kind: ClipboardKind,
    content: String,
    #[serde(default)]
    file_paths: Vec<String>,
    #[serde(default)]
    image_file: Option<String>,
    source_app: Option<String>,
    created_epoch: u64,
    pinned: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ClipboardUiState {
    pub filter: ClipboardFilter,
    pub search_query: String,
    pub scroll_x: f32,
    pub hovered_action: Option<crate::widgets::render::WidgetAction>,
    pub search_focused: bool,
    pub confirm_clear: bool,
    pub confirm_delete_id: Option<u64>,
    pub status_hint: Option<String>,
    pub anim: crate::widgets::clipboard_anim::ClipboardAnimState,
}

/// Returns current UNIX timestamp in seconds.
pub fn now_epoch_sec() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Formats a compact relative timestamp (`Now`, `4m`, `3h`, `2d`) matching PixelPerch.
pub fn relative_time_label(created_epoch: u64, now_epoch: u64) -> String {
    let age = now_epoch.saturating_sub(created_epoch);
    if age < 60 {
        "Now".to_owned()
    } else if age < 3600 {
        format!("{}m", age / 60)
    } else if age < 86_400 {
        format!("{}h", age / 3600)
    } else {
        format!("{}d", age / 86_400)
    }
}

/// Parses `#RGB` or `#RRGGBB` hex strings into `Rgba` for live color swatch previews.
pub fn parse_hex_color(raw: &str) -> Option<Rgba> {
    let s = raw.trim();
    let hex = s.strip_prefix('#')?;
    match hex.len() {
        3 if hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
            let mut it = hex.chars();
            let r = u8::from_str_radix(&it.next()?.to_string().repeat(2), 16).ok()?;
            let g = u8::from_str_radix(&it.next()?.to_string().repeat(2), 16).ok()?;
            let b = u8::from_str_radix(&it.next()?.to_string().repeat(2), 16).ok()?;
            Some(Rgba::new(r, g, b, 255))
        }
        6 if hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(Rgba::new(r, g, b, 255))
        }
        _ => None,
    }
}

/// Classifies plain clipboard text as `Link`, `Color`, or `Text`.
pub fn classify_text(raw: &str) -> ClipboardKind {
    let t = raw.trim();
    if parse_hex_color(t).is_some() {
        return ClipboardKind::Color;
    }
    if !t.contains(char::is_whitespace)
        && (t.starts_with("https://") || t.starts_with("http://"))
        && t.len() >= 10
    {
        return ClipboardKind::Link;
    }
    ClipboardKind::Text
}

/// Parses Windows' `CanIncludeInClipboardHistory` DWORD bytes (`Some(false)` when explicitly 0).
pub fn parse_can_include_in_history(bytes: Option<&[u8]>) -> bool {
    match bytes {
        Some(raw) if raw.len() >= 4 => u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) != 0,
        _ => true,
    }
}

/// Returns `true` when any format or explicit `CanIncludeInClipboardHistory == 0` blocks capture.
pub fn is_excluded_format_present(formats: &[&str]) -> bool {
    formats.iter().any(|f| {
        EXCLUDED_CLIPBOARD_FORMATS
            .iter()
            .any(|ex| f.eq_ignore_ascii_case(ex))
    })
}

/// Checks both unconditional exclusion formats and the `CanIncludeInClipboardHistory` DWORD value.
pub fn is_clipboard_entry_excluded(formats: &[&str], can_include_dword: Option<&[u8]>) -> bool {
    if is_excluded_format_present(formats) {
        return true;
    }
    let has_flag = formats
        .iter()
        .any(|f| f.eq_ignore_ascii_case(CAN_INCLUDE_IN_HISTORY_FORMAT));
    has_flag && !parse_can_include_in_history(can_include_dword)
}

#[derive(Debug, Clone)]
pub struct ClipboardHistory {
    pub capture_enabled: bool,
    entries: VecDeque<ClipboardEntry>,
    text_view: VecDeque<String>,
    next_id: u64,
}

impl Default for ClipboardHistory {
    fn default() -> Self {
        Self {
            capture_enabled: true,
            entries: VecDeque::with_capacity(MAX_CLIPBOARD_ITEMS),
            text_view: VecDeque::with_capacity(MAX_CLIPBOARD_ITEMS),
            next_id: 1,
        }
    }
}

impl ClipboardHistory {
    /// Backward-compatible text view used by Spotlight search.
    pub fn items(&self) -> &VecDeque<String> {
        &self.text_view
    }

    pub fn entries(&self) -> &VecDeque<ClipboardEntry> {
        &self.entries
    }

    fn rebuild_text_view(&mut self) {
        self.text_view.clear();
        for e in &self.entries {
            if matches!(
                e.kind,
                ClipboardKind::Text | ClipboardKind::Link | ClipboardKind::Color
            ) {
                self.text_view.push_back(e.content.clone());
            }
        }
    }

    fn enforce_unpinned_bound(&mut self) {
        let mut unpinned_seen = 0usize;
        let mut keep = Vec::with_capacity(self.entries.len());
        for e in self.entries.drain(..) {
            if e.pinned {
                keep.push(e);
            } else if unpinned_seen < MAX_CLIPBOARD_ITEMS {
                unpinned_seen += 1;
                keep.push(e);
            }
        }
        self.entries = VecDeque::from(keep);
    }

    /// Inserts text safely enforcing capture flag, exclusion formats, 64 KB cap, and bound.
    pub fn record(&mut self, text: &str, formats: &[&str]) -> bool {
        self.record_with_history_dword(text, formats, None)
    }

    /// Inserts text while checking Windows' `CanIncludeInClipboardHistory` DWORD payload.
    pub fn record_with_history_dword(
        &mut self,
        text: &str,
        formats: &[&str],
        can_include_dword: Option<&[u8]>,
    ) -> bool {
        self.record_text_with_meta(text, formats, can_include_dword, None)
    }

    /// Inserts text with optional source app name and automatic Link/Color classification.
    pub fn record_text_with_meta(
        &mut self,
        text: &str,
        formats: &[&str],
        can_include_dword: Option<&[u8]>,
        source_app: Option<String>,
    ) -> bool {
        if !self.capture_enabled || is_clipboard_entry_excluded(formats, can_include_dword) {
            return false;
        }
        let trimmed = text.trim();
        if trimmed.is_empty() || text.len() > MAX_CLIPBOARD_BYTES {
            return false;
        }
        let kind = classify_text(text);
        let mut was_pinned = false;
        if let Some(pos) = self
            .entries
            .iter()
            .position(|e| e.kind == kind && e.content == text)
        {
            was_pinned = self.entries[pos].pinned;
            self.entries.remove(pos);
        }
        let id = self.next_id;
        self.next_id += 1;
        let entry = ClipboardEntry {
            id,
            kind,
            content: text.to_owned(),
            image_bytes: None,
            file_paths: Vec::new(),
            source_app,
            created_epoch: now_epoch_sec(),
            pinned: was_pinned,
        };
        if was_pinned {
            self.entries.push_front(entry);
        } else {
            let insert_at = self
                .entries
                .iter()
                .position(|e| !e.pinned)
                .unwrap_or(self.entries.len());
            self.entries.insert(insert_at, entry);
        }
        self.enforce_unpinned_bound();
        self.rebuild_text_view();
        true
    }

    /// Inserts a captured image (`PNG` bytes) or file list entry.
    pub fn record_media_entry(
        &mut self,
        kind: ClipboardKind,
        content: String,
        image_bytes: Option<Arc<[u8]>>,
        file_paths: Vec<String>,
        source_app: Option<String>,
    ) -> Option<u64> {
        if !self.capture_enabled {
            return None;
        }
        if let Some(ref b) = image_bytes
            && (b.is_empty() || b.len() > MAX_CLIPBOARD_IMAGE_BYTES)
        {
            return None;
        }
        if let Some(pos) = self.entries.iter().position(|e| {
            e.kind == kind
                && match (&e.image_bytes, &image_bytes) {
                    (Some(a), Some(b)) => a.len() == b.len() && a.as_ref() == b.as_ref(),
                    _ if kind == ClipboardKind::Files => e.file_paths == file_paths,
                    _ => e.content == content,
                }
        }) {
            let pinned = self.entries[pos].pinned;
            self.entries.remove(pos);
            let id = self.next_id;
            self.next_id += 1;
            let entry = ClipboardEntry {
                id,
                kind,
                content,
                image_bytes,
                file_paths,
                source_app,
                created_epoch: now_epoch_sec(),
                pinned,
            };
            if pinned {
                self.entries.push_front(entry);
            } else {
                let idx = self
                    .entries
                    .iter()
                    .position(|e| !e.pinned)
                    .unwrap_or(self.entries.len());
                self.entries.insert(idx, entry);
            }
            return Some(id);
        }
        let id = self.next_id;
        self.next_id += 1;
        let insert_at = self
            .entries
            .iter()
            .position(|e| !e.pinned)
            .unwrap_or(self.entries.len());
        self.entries.insert(
            insert_at,
            ClipboardEntry {
                id,
                kind,
                content,
                image_bytes,
                file_paths,
                source_app,
                created_epoch: now_epoch_sec(),
                pinned: false,
            },
        );
        self.enforce_unpinned_bound();
        Some(id)
    }

    /// Filters entries by tab category and live search query (pinned items stay first).
    pub fn filtered<'a>(&'a self, filter: ClipboardFilter, query: &str) -> Vec<&'a ClipboardEntry> {
        let q = query.trim().to_ascii_lowercase();
        self.entries
            .iter()
            .filter(|e| {
                filter.matches(e.kind)
                    && (q.is_empty()
                        || e.content.to_ascii_lowercase().contains(&q)
                        || e.source_app
                            .as_deref()
                            .is_some_and(|a| a.to_ascii_lowercase().contains(&q)))
            })
            .collect()
    }

    pub fn entry_by_id(&self, id: u64) -> Option<&ClipboardEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn toggle_pin(&mut self, id: u64) -> bool {
        let Some(pos) = self.entries.iter().position(|e| e.id == id) else {
            return false;
        };
        let mut entry = self.entries.remove(pos).unwrap();
        entry.pinned = !entry.pinned;
        if entry.pinned {
            self.entries.push_front(entry);
        } else {
            let insert_at = self
                .entries
                .iter()
                .position(|e| !e.pinned)
                .unwrap_or(self.entries.len());
            self.entries.insert(insert_at, entry);
        }
        self.rebuild_text_view();
        true
    }

    pub fn delete_entry(&mut self, id: u64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        if self.entries.len() != before {
            self.rebuild_text_view();
            true
        } else {
            false
        }
    }

    /// Clears only **unpinned** history so pinned clips are never accidentally lost.
    pub fn clear_unpinned(&mut self) {
        self.entries.retain(|e| e.pinned);
        self.rebuild_text_view();
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.text_view.clear();
    }

    pub fn pinned_count(&self) -> usize {
        self.entries.iter().filter(|e| e.pinned).count()
    }

    /// Saves full clipboard history (pinned + last `MAX_CLIPBOARD_ITEMS` unpinned, including
    /// encrypted image PNG blobs & file lists) encrypted with Windows DPAPI to `data_dir`.
    pub fn save_encrypted_history(&self, data_dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(data_dir)?;
        let img_dir = data_dir.join("clipboard_images");
        let mut records = Vec::with_capacity(self.entries.len());
        let mut keep_imgs = std::collections::HashSet::new();

        let has_images = self
            .entries
            .iter()
            .any(|e| e.kind == ClipboardKind::Image && e.image_bytes.is_some());
        if has_images {
            fs::create_dir_all(&img_dir)?;
        }

        for e in &self.entries {
            let mut image_file = None;
            if e.kind == ClipboardKind::Image
                && let Some(ref png) = e.image_bytes
                && png.len() <= MAX_CLIPBOARD_IMAGE_BYTES
            {
                let fname = format!(
                    "clip_{}.dpapi",
                    e.created_epoch ^ e.id.wrapping_mul(2654435761)
                );
                let fp = img_dir.join(&fname);
                if !fp.exists()
                    && let Some(enc) = crate::widgets::dpapi::protect_bytes(png)
                {
                    let _ = fs::write(&fp, enc);
                }
                if fp.exists() {
                    keep_imgs.insert(fname.clone());
                    image_file = Some(fname);
                }
            }
            records.push(EncryptedHistoryRecord {
                kind: e.kind,
                content: e.content.clone(),
                file_paths: e.file_paths.clone(),
                image_file,
                source_app: e.source_app.clone(),
                created_epoch: e.created_epoch,
                pinned: e.pinned,
            });
        }

        // Remove orphaned encrypted image blobs.
        if let Ok(rd) = fs::read_dir(&img_dir) {
            for ent in rd.flatten() {
                let name = ent.file_name().to_string_lossy().to_string();
                if !keep_imgs.contains(&name) {
                    let _ = fs::remove_file(ent.path());
                }
            }
        }

        let json = serde_json::to_vec(&records).map_err(std::io::Error::other)?;
        let Some(cipher) = crate::widgets::dpapi::protect_bytes(&json) else {
            return Err(std::io::Error::other("DPAPI protect_bytes failed"));
        };
        let target = data_dir.join("clipboard_history.dpapi");
        let tmp = data_dir.join("clipboard_history.dpapi.tmp");
        let bak = data_dir.join("clipboard_history.dpapi.bak");
        fs::write(&tmp, cipher)?;
        if target.exists() {
            let _ = fs::copy(&target, &bak);
        }
        fs::rename(&tmp, &target)
    }

    /// Loads DPAPI-encrypted full clipboard history (auto-migrates legacy `clipboard_pins.json`).
    pub fn load_encrypted_history(&mut self, data_dir: &Path) {
        let target = data_dir.join("clipboard_history.dpapi");
        let bak = data_dir.join("clipboard_history.dpapi.bak");
        let img_dir = data_dir.join("clipboard_images");
        let try_decrypt = |p: &Path| -> Option<Vec<EncryptedHistoryRecord>> {
            let cipher = fs::read(p).ok()?;
            let plain = crate::widgets::dpapi::unprotect_bytes(&cipher)?;
            serde_json::from_slice::<Vec<EncryptedHistoryRecord>>(&plain).ok()
        };
        if let Some(records) = try_decrypt(&target).or_else(|| try_decrypt(&bak)) {
            self.entries.clear();
            for r in records {
                let image_bytes = r.image_file.as_ref().and_then(|fname| {
                    let enc = fs::read(img_dir.join(fname)).ok()?;
                    let png = crate::widgets::dpapi::unprotect_bytes(&enc)?;
                    if png.is_empty() || png.len() > MAX_CLIPBOARD_IMAGE_BYTES {
                        None
                    } else {
                        Some(Arc::from(png))
                    }
                });
                if r.kind == ClipboardKind::Image && image_bytes.is_none() {
                    continue;
                }
                let id = self.next_id;
                self.next_id += 1;
                self.entries.push_back(ClipboardEntry {
                    id,
                    kind: r.kind,
                    content: r.content,
                    image_bytes,
                    file_paths: r.file_paths,
                    source_app: r.source_app,
                    created_epoch: r.created_epoch,
                    pinned: r.pinned,
                });
            }
            self.enforce_unpinned_bound();
            self.rebuild_text_view();
            return;
        }
        // Fallback: migrate legacy plaintext `clipboard_pins.json` once.
        let legacy = data_dir.join("clipboard_pins.json");
        self.load_pins(&legacy);
    }

    /// Persists pinned non-image clips atomically to `clipboard_pins.json`.
    pub fn save_pins(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let pins: Vec<PinnedRecord> = self
            .entries
            .iter()
            .filter(|e| e.pinned && e.kind != ClipboardKind::Image)
            .map(|e| PinnedRecord {
                kind: e.kind,
                content: e.content.clone(),
                source_app: e.source_app.clone(),
                created_epoch: e.created_epoch,
            })
            .collect();
        let json = serde_json::to_string_pretty(&pins).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json.as_bytes())?;
        fs::rename(&tmp, path)
    }

    /// Restores persisted pinned clips on startup.
    pub fn load_pins(&mut self, path: &Path) {
        let Ok(raw) = fs::read_to_string(path) else {
            return;
        };
        let Ok(pins) = serde_json::from_str::<Vec<PinnedRecord>>(&raw) else {
            return;
        };
        for p in pins.into_iter().rev() {
            let id = self.next_id;
            self.next_id += 1;
            self.entries.push_front(ClipboardEntry {
                id,
                kind: p.kind,
                content: p.content,
                image_bytes: None,
                file_paths: Vec::new(),
                source_app: p.source_app,
                created_epoch: p.created_epoch,
                pinned: true,
            });
        }
        self.rebuild_text_view();
    }
}

/// Reads the current OS clipboard text **only** when no exclusion format or
/// `CanIncludeInClipboardHistory == 0` flag is present.
pub fn read_os_clipboard_if_allowed(
    owner_raw: isize,
) -> Option<(String, Vec<String>, Option<[u8; 4]>)> {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardFormatNameW,
        OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    const CF_UNICODETEXT: u32 = 13;

    struct ClipboardGuard;
    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }

    let owner = if owner_raw == 0 {
        None
    } else {
        Some(HWND(owner_raw as *mut _))
    };
    if unsafe { OpenClipboard(owner) }.is_err() {
        return None;
    }
    let _guard = ClipboardGuard;

    let mut formats = Vec::new();
    let mut can_include_fmt: Option<u32> = None;
    let mut fmt = 0u32;
    loop {
        fmt = unsafe { EnumClipboardFormats(fmt) };
        if fmt == 0 {
            break;
        }
        if fmt >= 0xC000 {
            let mut name_buf = [0u16; 128];
            let len = unsafe { GetClipboardFormatNameW(fmt, &mut name_buf) };
            if len > 0 {
                let name = String::from_utf16_lossy(&name_buf[..len as usize]);
                if name.eq_ignore_ascii_case(CAN_INCLUDE_IN_HISTORY_FORMAT) {
                    can_include_fmt = Some(fmt);
                }
                formats.push(name);
            }
        }
    }

    let mut can_include_dword: Option<[u8; 4]> = None;
    if let Some(cf) = can_include_fmt
        && let Ok(HANDLE(ptr)) = unsafe { GetClipboardData(cf) }
        && !ptr.is_null()
    {
        let hglob = HGLOBAL(ptr);
        let sz = unsafe { GlobalSize(hglob) };
        if sz >= 4 {
            let locked = unsafe { GlobalLock(hglob) };
            if !locked.is_null() {
                let mut bytes = [0u8; 4];
                unsafe {
                    std::ptr::copy_nonoverlapping(locked as *const u8, bytes.as_mut_ptr(), 4);
                    let _ = GlobalUnlock(hglob);
                }
                can_include_dword = Some(bytes);
            }
        }
    }

    let name_refs: Vec<&str> = formats.iter().map(String::as_str).collect();
    if is_clipboard_entry_excluded(&name_refs, can_include_dword.as_ref().map(|b| &b[..])) {
        return None;
    }

    let HANDLE(text_ptr) = unsafe { GetClipboardData(CF_UNICODETEXT) }.ok()?;
    if text_ptr.is_null() {
        return None;
    }
    let hglob = HGLOBAL(text_ptr);
    let sz_bytes = unsafe { GlobalSize(hglob) };
    if sz_bytes == 0 || sz_bytes > (MAX_CLIPBOARD_BYTES * 2 + 2) {
        return None;
    }
    let locked = unsafe { GlobalLock(hglob) };
    if locked.is_null() {
        return None;
    }
    let max_u16 = sz_bytes / 2;
    let text = unsafe {
        let slice = std::slice::from_raw_parts(locked as *const u16, max_u16);
        let nul = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let out = String::from_utf16_lossy(&slice[..nul]);
        let _ = GlobalUnlock(hglob);
        out
    };
    if text.trim().is_empty() || text.len() > MAX_CLIPBOARD_BYTES {
        return None;
    }
    Some((text, formats, can_include_dword))
}

/// Starts a native OLE copy drag without creating a temporary file.
pub use text_drag::start_text_drag_drop;

mod text_drag {
    use super::allocate_clipboard_bytes;
    use windows::Win32::Foundation::{
        DATA_S_SAMEFORMATETC, DV_E_DVASPECT, DV_E_DVTARGETDEVICE, DV_E_FORMATETC, DV_E_LINDEX,
        DV_E_TYMED, E_NOTIMPL, E_POINTER, HWND, OLE_E_ADVISENOTSUPPORTED, S_OK,
    };
    use windows::Win32::System::Com::{
        DATADIR_GET, DVASPECT_CONTENT, FORMATETC, IAdviseSink, IDataObject, IDataObject_Impl,
        IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
    };
    use windows::Win32::System::Ole::{
        CF_UNICODETEXT, DROPEFFECT_COPY, OleInitialize, OleUninitialize,
    };
    use windows::Win32::UI::Shell::{SHCreateStdEnumFmtEtc, SHDoDragDrop};
    use windows::core::{BOOL, Error, HRESULT, Ref, Result, implement};

    fn unicode_format() -> FORMATETC {
        FORMATETC {
            cfFormat: CF_UNICODETEXT.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        }
    }

    #[implement(IDataObject)]
    struct TextDataObject {
        utf16_bytes: Vec<u8>,
        preview: std::sync::Mutex<std::collections::HashMap<u16, Vec<u8>>>,
    }

    impl IDataObject_Impl for TextDataObject_Impl {
        fn GetData(&self, format: *const FORMATETC) -> Result<STGMEDIUM> {
            self.QueryGetData(format).ok()?;
            let format = unsafe { &*format };
            let memory = if format.cfFormat == CF_UNICODETEXT.0 {
                allocate_clipboard_bytes(&self.utf16_bytes)?
            } else {
                let preview = self
                    .preview
                    .lock()
                    .map_err(|_| Error::from_hresult(E_NOTIMPL))?;
                allocate_clipboard_bytes(
                    preview
                        .get(&format.cfFormat)
                        .ok_or_else(|| Error::from_hresult(DV_E_FORMATETC))?,
                )?
            };
            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: memory },
                pUnkForRelease: std::mem::ManuallyDrop::new(None),
            })
        }

        fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
            Err(Error::from_hresult(E_NOTIMPL))
        }

        fn QueryGetData(&self, format: *const FORMATETC) -> HRESULT {
            let Some(format) = (unsafe { format.as_ref() }) else {
                return E_POINTER;
            };
            if format.cfFormat != CF_UNICODETEXT.0
                && !self
                    .preview
                    .lock()
                    .is_ok_and(|formats| formats.contains_key(&format.cfFormat))
            {
                DV_E_FORMATETC
            } else if format.dwAspect != DVASPECT_CONTENT.0 {
                DV_E_DVASPECT
            } else if format.lindex != -1 {
                DV_E_LINDEX
            } else if !format.ptd.is_null() {
                DV_E_DVTARGETDEVICE
            } else if format.tymed & TYMED_HGLOBAL.0 as u32 == 0 {
                DV_E_TYMED
            } else {
                S_OK
            }
        }

        fn GetCanonicalFormatEtc(
            &self,
            input: *const FORMATETC,
            output: *mut FORMATETC,
        ) -> HRESULT {
            let status = self.QueryGetData(input);
            let Some(output) = (unsafe { output.as_mut() }) else {
                return E_POINTER;
            };
            *output = FORMATETC::default();
            if status.is_ok() {
                DATA_S_SAMEFORMATETC
            } else {
                status
            }
        }

        fn SetData(
            &self,
            format: *const FORMATETC,
            medium: *const STGMEDIUM,
            release: BOOL,
        ) -> Result<()> {
            use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
            use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
            use windows::Win32::System::Ole::ReleaseStgMedium;

            let format =
                unsafe { format.as_ref() }.ok_or_else(|| Error::from_hresult(E_POINTER))?;
            let storage =
                unsafe { medium.as_ref() }.ok_or_else(|| Error::from_hresult(E_POINTER))?;
            let names = [
                windows::core::w!("DragImageBits"),
                windows::core::w!("DragContext"),
                windows::core::w!("IsShowingLayered"),
                windows::core::w!("UsingDefaultDragImage"),
                windows::core::w!("DragWindow"),
                windows::core::w!("DropDescription"),
            ];
            if format.cfFormat < 0xC000
                || storage.tymed != TYMED_HGLOBAL.0 as u32
                || !names.into_iter().any(|name| unsafe {
                    RegisterClipboardFormatW(name) == u32::from(format.cfFormat)
                })
            {
                return Err(Error::from_hresult(DV_E_FORMATETC));
            }
            let memory = unsafe { storage.u.hGlobal };
            let length = unsafe { GlobalSize(memory) };
            if length == 0 || length > 64 * 1024 {
                return Err(Error::from_hresult(DV_E_TYMED));
            }
            let mut preview = self
                .preview
                .lock()
                .map_err(|_| Error::from_hresult(E_NOTIMPL))?;
            let bytes = unsafe { GlobalLock(memory) }.cast::<u8>();
            if bytes.is_null() {
                return Err(Error::from_thread());
            }
            let copy = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
            let _ = unsafe { GlobalUnlock(memory) };
            preview.insert(format.cfFormat, copy);
            drop(preview);
            if release.as_bool() {
                let mut transferred = unsafe { medium.read() };
                unsafe { ReleaseStgMedium(&mut transferred) };
            }
            Ok(())
        }

        fn EnumFormatEtc(&self, direction: u32) -> Result<IEnumFORMATETC> {
            if direction != DATADIR_GET.0 as u32 {
                return Err(Error::from_hresult(E_NOTIMPL));
            }
            unsafe { SHCreateStdEnumFmtEtc(&[unicode_format()]) }
        }

        fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
            Err(Error::from_hresult(OLE_E_ADVISENOTSUPPORTED))
        }

        fn DUnadvise(&self, _: u32) -> Result<()> {
            Err(Error::from_hresult(OLE_E_ADVISENOTSUPPORTED))
        }

        fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
            Err(Error::from_hresult(OLE_E_ADVISENOTSUPPORTED))
        }
    }

    /// Keep the Shell document preview without advertising the old temporary file.
    fn add_document_drag_preview(data: &IDataObject) -> Result<()> {
        use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
        use windows::Win32::Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
            DIB_RGB_COLORS, DeleteDC, DeleteObject, SelectObject,
        };
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
        use windows::Win32::UI::Shell::{
            CLSID_DragDropHelper, IDragSourceHelper, SHDRAGIMAGE, SHGSI_ICON, SHGetStockIconInfo,
            SHSTOCKICONINFO, SIID_DOCASSOC,
        };
        use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx};

        let helper: IDragSourceHelper =
            unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }?;
        const SIDE: i32 = 32;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIDE,
                biHeight: -SIDE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut stock = SHSTOCKICONINFO {
            cbSize: size_of::<SHSTOCKICONINFO>() as u32,
            ..Default::default()
        };
        unsafe { SHGetStockIconInfo(SIID_DOCASSOC, SHGSI_ICON, &mut stock) }?;
        let result = (|| {
            let mut bits = std::ptr::null_mut();
            let bitmap =
                unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }?;
            let result = (|| {
                if bits.is_null() {
                    return Err(Error::from_hresult(E_POINTER));
                }
                unsafe { std::ptr::write_bytes(bits.cast::<u8>(), 0, (SIDE * SIDE * 4) as usize) };
                let dc = unsafe { CreateCompatibleDC(None) };
                if dc.is_invalid() {
                    return Err(Error::from_thread());
                }
                let previous = unsafe { SelectObject(dc, bitmap.into()) };
                let drawn =
                    unsafe { DrawIconEx(dc, 0, 0, stock.hIcon, SIDE, SIDE, 0, None, DI_NORMAL) };
                unsafe {
                    let _ = SelectObject(dc, previous);
                    let _ = DeleteDC(dc);
                }
                drawn?;
                let image = SHDRAGIMAGE {
                    sizeDragImage: SIZE { cx: SIDE, cy: SIDE },
                    ptOffset: POINT { x: 5, y: 5 },
                    hbmpDragImage: bitmap,
                    crColorKey: COLORREF(u32::MAX),
                };
                unsafe { helper.InitializeFromBitmap(&image, data) }
            })();
            if result.is_err() {
                let _ = unsafe { DeleteObject(bitmap.into()) };
            }
            result
        })();
        let _ = unsafe { DestroyIcon(stock.hIcon) };
        result
    }

    pub fn start_text_drag_drop(owner_hwnd: isize, text: &str) -> Result<()> {
        struct OleGuard;
        impl Drop for OleGuard {
            fn drop(&mut self) {
                unsafe { OleUninitialize() }
            }
        }
        unsafe { OleInitialize(None) }?;
        let _ole = OleGuard;
        let utf16_bytes = text
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        let data: IDataObject = TextDataObject {
            utf16_bytes,
            preview: Default::default(),
        }
        .into();
        let _ = add_document_drag_preview(&data);
        let hwnd = (owner_hwnd != 0).then_some(HWND(owner_hwnd as *mut _));
        unsafe { SHDoDragDrop(hwnd, &data, None, DROPEFFECT_COPY) }?;
        Ok(())
    }
}

/// Clipboard tag written alongside our bitmap, in the same clipboard transaction.
fn capture_clipboard_format() -> u32 {
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
    static FORMAT: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *FORMAT.get_or_init(|| unsafe {
        RegisterClipboardFormatW(windows::core::w!("InfinityBar.ScreenshotCaptureId"))
    })
}

fn allocate_clipboard_bytes(
    bytes: &[u8],
) -> windows::core::Result<windows::Win32::Foundation::HGLOBAL> {
    use windows::Win32::Foundation::GlobalFree;
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }?;
    let write = unsafe { GlobalLock(memory) }.cast::<u8>();
    if write.is_null() {
        let error = windows::core::Error::from_thread();
        let _ = unsafe { GlobalFree(Some(memory)) };
        return Err(error);
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), write, bytes.len());
        let _ = GlobalUnlock(memory);
    }
    Ok(memory)
}

/// Writes a capture identifier while the caller has the clipboard open.
pub fn write_capture_clipboard_tag(capture_id: u64) {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::{GetClipboardSequenceNumber, SetClipboardData};
    let format = capture_clipboard_format();
    if format != 0
        && let Ok(memory) = allocate_clipboard_bytes(&capture_id.to_le_bytes())
    {
        if unsafe { SetClipboardData(format, Some(HANDLE(memory.0))) }.is_ok() {
            return;
        }
        let _ = unsafe { GlobalFree(Some(memory)) };
    }
    // Rare allocation/format-registration failure: match this exact clipboard write.
    let sequence = unsafe { GetClipboardSequenceNumber() };
    if let Ok(mut fallback) = NATIVE_CAPTURE_SEQUENCE.lock() {
        *fallback = Some((sequence, capture_id));
    }
}

static NATIVE_CAPTURE_SEQUENCE: std::sync::Mutex<Option<(u32, u64)>> = std::sync::Mutex::new(None);

fn read_capture_clipboard_tag() -> Option<u64> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{GetClipboardData, GetClipboardSequenceNumber};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    let format = capture_clipboard_format();
    if format != 0
        && let Ok(handle) = unsafe { GetClipboardData(format) }
    {
        let memory = HGLOBAL(handle.0);
        if unsafe { GlobalSize(memory) } >= size_of::<u64>() {
            let ptr = unsafe { GlobalLock(memory) }.cast::<[u8; 8]>();
            if !ptr.is_null() {
                let id = u64::from_le_bytes(unsafe { ptr.read() });
                let _ = unsafe { GlobalUnlock(memory) };
                return Some(id);
            }
        }
    }
    let sequence = unsafe { GetClipboardSequenceNumber() };
    NATIVE_CAPTURE_SEQUENCE
        .lock()
        .ok()?
        .as_ref()
        .filter(|(seq, _)| *seq == sequence)
        .map(|(_, id)| *id)
}

/// Reads an OS clipboard image (`CF_BITMAP`) encoded as PNG bytes via Windows WIC (best-effort).
pub struct ClipboardImage {
    pub png: Arc<[u8]>,
    pub capture_id: Option<u64>,
    pub sequence: u32,
}

pub fn read_os_clipboard_image_png(owner_raw: isize) -> Option<ClipboardImage> {
    use windows::Win32::Foundation::{GENERIC_WRITE, HANDLE, HWND};
    use windows::Win32::Graphics::Gdi::HBITMAP;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_ContainerFormatPng, IWICImagingFactory,
        WICBitmapEncoderNoCache, WICBitmapIgnoreAlpha,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::core::HSTRING;

    const CF_BITMAP: u32 = 2;
    let owner = if owner_raw == 0 {
        None
    } else {
        Some(HWND(owner_raw as *mut _))
    };
    if unsafe { OpenClipboard(owner) }.is_err() {
        return None;
    }
    let res = (|| {
        // Respect Windows clipboard privacy exclusions (password managers, Cloud/History off).
        for excluded in [
            "ExcludeClipboardContentFromMonitorProcessing",
            "CanIncludeInClipboardHistory",
        ] {
            let wname = windows::core::HSTRING::from(excluded);
            let fmt_id =
                unsafe { windows::Win32::System::DataExchange::RegisterClipboardFormatW(&wname) };
            if fmt_id != 0
                && unsafe {
                    windows::Win32::System::DataExchange::IsClipboardFormatAvailable(fmt_id)
                }
                .is_ok()
            {
                if excluded == "ExcludeClipboardContentFromMonitorProcessing" {
                    return None;
                }
                if let Ok(HANDLE(p)) = unsafe { GetClipboardData(fmt_id) }
                    && !p.is_null()
                {
                    let lock = unsafe {
                        windows::Win32::System::Memory::GlobalLock(
                            windows::Win32::Foundation::HGLOBAL(p),
                        )
                    };
                    if !lock.is_null() {
                        let flag = unsafe { *(lock as *const u32) };
                        let _ = unsafe {
                            windows::Win32::System::Memory::GlobalUnlock(
                                windows::Win32::Foundation::HGLOBAL(p),
                            )
                        };
                        if flag == 0 {
                            return None;
                        }
                    }
                }
            }
        }
        let HANDLE(ptr) = unsafe { GetClipboardData(CF_BITMAP) }.ok()?;
        if ptr.is_null() {
            return None;
        }
        let bmp = HBITMAP(ptr);
        let tmp = std::env::temp_dir().join(format!("winbar_clip_img_{}.png", std::process::id()));
        {
            let factory: IWICImagingFactory =
                unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
                    .ok()?;
            let wic_bmp = unsafe {
                factory.CreateBitmapFromHBITMAP(
                    bmp,
                    windows::Win32::Graphics::Gdi::HPALETTE::default(),
                    WICBitmapIgnoreAlpha,
                )
            }
            .ok()?;
            let stream = unsafe { factory.CreateStream() }.ok()?;
            let path_h = HSTRING::from(tmp.to_string_lossy().as_ref());
            unsafe { stream.InitializeFromFilename(&path_h, GENERIC_WRITE.0) }.ok()?;
            let encoder =
                unsafe { factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()) }
                    .ok()?;
            unsafe { encoder.Initialize(&stream, WICBitmapEncoderNoCache) }.ok()?;
            let mut frame = None;
            unsafe { encoder.CreateNewFrame(&mut frame, std::ptr::null_mut()) }.ok()?;
            let frame = frame?;
            unsafe { frame.Initialize(None) }.ok()?;
            let mut w = 0u32;
            let mut h = 0u32;
            unsafe { wic_bmp.GetSize(&mut w, &mut h) }.ok()?;
            if w == 0 || h == 0 || w > 4096 || h > 4096 {
                return None;
            }
            unsafe { frame.SetSize(w, h) }.ok()?;
            unsafe { frame.WriteSource(&wic_bmp, std::ptr::null()) }.ok()?;
            unsafe { frame.Commit() }.ok()?;
            unsafe { encoder.Commit() }.ok()?;
        } // Drop WIC frame, encoder, and stream so file handle is closed before reading/deleting.
        let bytes = fs::read(&tmp).ok()?;
        let _ = fs::remove_file(&tmp);
        if bytes.len() > MAX_CLIPBOARD_IMAGE_BYTES {
            return None;
        }
        Some(ClipboardImage {
            png: Arc::from(bytes),
            capture_id: read_capture_clipboard_tag(),
            sequence: unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() },
        })
    })();
    unsafe {
        let _ = CloseClipboard();
    }
    res
}

/// Formats a compact file-drop label (`"report.pdf"` or `"report.pdf +2"`).
pub fn files_summary(paths: &[String]) -> String {
    let Some(first) = paths.first() else {
        return String::new();
    };
    let name = Path::new(first)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(first.as_str());
    if paths.len() > 1 {
        format!("{name} +{}", paths.len() - 1)
    } else {
        name.to_owned()
    }
}

/// Reads copied file paths (`CF_HDROP = 15`) safely from the OS clipboard.
pub fn read_os_clipboard_files(owner_raw: isize) -> Option<Vec<String>> {
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    const CF_HDROP: u32 = 15;
    let owner = if owner_raw == 0 {
        None
    } else {
        Some(HWND(owner_raw as *mut _))
    };
    if unsafe { OpenClipboard(owner) }.is_err() {
        return None;
    }
    let out = (|| {
        let excl_w = windows::core::HSTRING::from("ExcludeClipboardContentFromMonitorProcessing");
        let excl_fmt =
            unsafe { windows::Win32::System::DataExchange::RegisterClipboardFormatW(&excl_w) };
        if excl_fmt != 0
            && unsafe { windows::Win32::System::DataExchange::IsClipboardFormatAvailable(excl_fmt) }
                .is_ok()
        {
            return None;
        }
        let HANDLE(ptr) = unsafe { GetClipboardData(CF_HDROP) }.ok()?;
        if ptr.is_null() {
            return None;
        }
        let hdrop = HDROP(ptr);
        let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) }.min(32);
        if count == 0 {
            return None;
        }
        let mut paths = Vec::with_capacity(count as usize);
        for i in 0..count {
            let len = unsafe { DragQueryFileW(hdrop, i, None) };
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; len as usize + 1];
            let got = unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) };
            if got > 0 {
                paths.push(String::from_utf16_lossy(&buf[..got as usize]));
            }
        }
        if paths.is_empty() { None } else { Some(paths) }
    })();
    unsafe {
        let _ = CloseClipboard();
    }
    out
}

/// Decodes PNG bytes via Windows WIC and writes them back to the OS clipboard as `CF_BITMAP`.
pub fn write_os_clipboard_image_png(owner_raw: isize, png_bytes: &[u8]) -> Result<(), String> {
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
    };
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };

    if png_bytes.is_empty() {
        return Err("Empty image payload".to_owned());
    }
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| format!("WIC factory failed: {e}"))?;
    let stream =
        unsafe { factory.CreateStream() }.map_err(|e| format!("WIC CreateStream failed: {e}"))?;
    unsafe { stream.InitializeFromMemory(png_bytes) }
        .map_err(|e| format!("WIC InitializeFromMemory failed: {e}"))?;
    let decoder = unsafe {
        factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
    }
    .map_err(|e| format!("WIC CreateDecoderFromStream failed: {e}"))?;
    let frame = unsafe { decoder.GetFrame(0) }.map_err(|e| format!("WIC GetFrame failed: {e}"))?;
    let conv = unsafe { factory.CreateFormatConverter() }
        .map_err(|e| format!("WIC CreateFormatConverter failed: {e}"))?;
    unsafe {
        conv.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
    }
    .map_err(|e| format!("WIC converter.Initialize failed: {e}"))?;
    let mut w = 0u32;
    let mut h = 0u32;
    unsafe { conv.GetSize(&mut w, &mut h) }.map_err(|e| format!("WIC GetSize failed: {e}"))?;
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return Err("Image dimensions out of bounds".to_owned());
    }
    let stride = w * 4;
    let mut pixels = vec![0u8; (stride as usize) * (h as usize)];
    unsafe { conv.CopyPixels(std::ptr::null(), stride, &mut pixels) }
        .map_err(|e| format!("WIC CopyPixels failed: {e}"))?;

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let dib = unsafe { CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }
        .map_err(|e| format!("CreateDIBSection failed: {e}"))?;
    if !bits.is_null() {
        unsafe {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());
        }
    }
    let owner = if owner_raw == 0 {
        None
    } else {
        Some(HWND(owner_raw as *mut _))
    };
    let mut copied = false;
    if unsafe { OpenClipboard(owner) }.is_ok() {
        let _ = unsafe { EmptyClipboard() };
        if unsafe { SetClipboardData(2, Some(HANDLE(dib.0))) }.is_ok() {
            copied = true;
        }
        let _ = unsafe { CloseClipboard() };
    }
    if !copied {
        unsafe {
            let _ = DeleteObject(dib.into());
        }
        return Err("Failed to set clipboard image".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_privacy_exclusions_64kb_limit_and_30_item_bound() {
        let mut h = ClipboardHistory::default();
        assert!(!h.record("secret", &["ExcludeClipboardContentFromMonitorProcessing"]));
        assert!(!h.record("pw", &["application/x-kde-passwordManagerHint"]));
        assert!(!h.record_with_history_dword(
            "blocked-by-dword",
            &["CanIncludeInClipboardHistory"],
            Some(&0u32.to_le_bytes()),
        ));
        assert!(h.record_with_history_dword(
            "allowed-by-dword",
            &["CanIncludeInClipboardHistory"],
            Some(&1u32.to_le_bytes()),
        ));
        assert!(!h.record(&"a".repeat(MAX_CLIPBOARD_BYTES + 1), &[]));

        for i in 0..35 {
            assert!(h.record(&format!("item-{i}"), &[]));
        }
        assert_eq!(h.items().len(), MAX_CLIPBOARD_ITEMS);
        assert_eq!(h.items().front().unwrap(), "item-34");

        h.capture_enabled = false;
        assert!(!h.record("blocked", &[]));
        h.clear();
        assert!(h.items().is_empty());
    }

    #[test]
    fn classifies_links_colors_pins_filter_and_clear_unpinned() {
        assert_eq!(
            classify_text("https://github.com/test"),
            ClipboardKind::Link
        );
        assert_eq!(classify_text("#30D158"), ClipboardKind::Color);
        assert_eq!(
            parse_hex_color("#0F8"),
            Some(Rgba::new(0x00, 0xFF, 0x88, 255))
        );
        assert_eq!(classify_text("hello world"), ClipboardKind::Text);
        assert_eq!(relative_time_label(100, 130), "Now");
        assert_eq!(relative_time_label(100, 340), "4m");
        assert_eq!(relative_time_label(100, 10_900), "3h");

        let mut h = ClipboardHistory::default();
        h.record("https://example.com", &[]);
        h.record("#30D158", &[]);
        let color_id = h.entries().front().unwrap().id;
        assert!(h.toggle_pin(color_id));
        h.record("normal note", &[]);
        assert_eq!(h.filtered(ClipboardFilter::Links, "").len(), 1);
        assert_eq!(h.filtered(ClipboardFilter::All, "30d158").len(), 1);
        h.clear_unpinned();
        assert_eq!(h.entries().len(), 1);
        assert!(h.entries()[0].pinned);

        let dir = std::env::temp_dir().join(format!("winbar_v3_clip_pin_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("clipboard_pins.json");
        h.save_pins(&path).unwrap();
        let mut h2 = ClipboardHistory::default();
        h2.load_pins(&path);
        assert_eq!(h2.entries().len(), 1);
        assert_eq!(h2.entries()[0].content, "#30D158");
        assert_eq!(
            files_summary(&[
                "C:\\Docs\\report.pdf".to_owned(),
                "C:\\Docs\\a.png".to_owned()
            ]),
            "report.pdf +1"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
