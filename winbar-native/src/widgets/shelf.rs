//! Persistent File Hold / Drop Shelf (`shelf.json`) for the Quick Notes split hub.
//! Stores file **references only** (zero disk duplication; removing from shelf never deletes real files).

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const MAX_SHELF_ITEMS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShelfFileKind {
    Image,
    Pdf,
    Document,
    Video,
    Audio,
    Archive,
    Folder,
    Other,
}

impl ShelfFileKind {
    pub fn from_path(path: &Path) -> Self {
        if path.is_dir() {
            return Self::Folder;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "svg" => Self::Image,
            "pdf" => Self::Pdf,
            "doc" | "docx" | "txt" | "md" | "rtf" | "csv" | "xlsx" | "xls" | "pptx" | "json"
            | "rs" | "py" | "js" | "ts" | "html" | "css" => Self::Document,
            "mp4" | "mkv" | "mov" | "avi" | "webm" => Self::Video,
            "mp3" | "wav" | "flac" | "m4a" | "ogg" | "aac" => Self::Audio,
            "zip" | "rar" | "7z" | "tar" | "gz" => Self::Archive,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShelfItem {
    pub id: u64,
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub is_dir: bool,
    pub added_epoch: u64,
}

impl ShelfItem {
    pub fn exists(&self) -> bool {
        Path::new(&self.path).exists()
    }

    pub fn kind(&self) -> ShelfFileKind {
        if self.is_dir {
            ShelfFileKind::Folder
        } else {
            ShelfFileKind::from_path(Path::new(&self.path))
        }
    }

    pub fn is_previewable_image(&self) -> bool {
        !self.is_dir
            && self.size_bytes <= 4 * 1024 * 1024
            && matches!(self.kind(), ShelfFileKind::Image)
            && Path::new(&self.path)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "bmp" | "webp"
                    )
                })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ShelfState {
    pub items: Vec<ShelfItem>,
    #[serde(default)]
    pub next_id: u64,
    #[serde(skip)]
    pub confirm_clear: bool,
    #[serde(skip)]
    pub scroll_y: f32,
    #[serde(skip)]
    pub drop_flash: f32,
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", (b / KB).max(1.0))
    } else {
        format!("{bytes} B")
    }
}

impl ShelfState {
    pub fn load_from(path: &Path) -> Self {
        let try_parse = |p: &Path| -> Option<Self> {
            let raw = fs::read_to_string(p).ok()?;
            serde_json::from_str::<Self>(&raw).ok()
        };
        let Some(mut st) = try_parse(path).or_else(|| try_parse(&path.with_extension("json.bak")))
        else {
            return Self {
                next_id: 1,
                ..Default::default()
            };
        };
        let max_id = st.items.iter().map(|i| i.id).max().unwrap_or(0);
        if st.next_id <= max_id {
            st.next_id = max_id + 1;
        }
        st
    }

    pub fn save_atomic(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
        }
        let tmp = path.with_extension("json.tmp");
        let bak = path.with_extension("json.bak");
        let json =
            serde_json::to_string_pretty(self).map_err(|e| format!("serialize failed: {e}"))?;
        fs::write(&tmp, json.as_bytes()).map_err(|e| format!("temp write failed: {e}"))?;
        if path.exists() {
            let _ = fs::copy(path, &bak);
        }
        fs::rename(&tmp, path).map_err(|e| format!("atomic rename failed: {e}"))?;
        Ok(())
    }

    /// Adds a file/folder path reference to the front of the shelf (dedupes by path).
    pub fn add_path(&mut self, raw_path: &Path) -> bool {
        let path_str = raw_path.to_string_lossy().to_string();
        if path_str.trim().is_empty() {
            return false;
        }
        let meta = fs::metadata(raw_path).ok();
        let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size_bytes = if is_dir {
            0
        } else {
            meta.as_ref().map(|m| m.len()).unwrap_or(0)
        };
        let name = raw_path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&path_str)
            .to_owned();
        self.items
            .retain(|i| !i.path.eq_ignore_ascii_case(&path_str));
        if self.next_id == 0 {
            self.next_id = 1;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.items.insert(
            0,
            ShelfItem {
                id,
                path: path_str,
                name,
                size_bytes,
                is_dir,
                added_epoch: now_epoch(),
            },
        );
        self.items.truncate(MAX_SHELF_ITEMS);
        self.drop_flash = 1.0;
        true
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.id != id);
        self.items.len() != before
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.confirm_clear = false;
        self.scroll_y = 0.0;
    }

    pub fn get(&self, id: u64) -> Option<&ShelfItem> {
        self.items.iter().find(|i| i.id == id)
    }
}

/// Opens a native Windows file-picker dialog to add file(s) to the File Hold Shelf.
pub fn pick_files_dialog(owner_hwnd_raw: isize) -> Vec<std::path::PathBuf> {
    #[repr(C)]
    struct OpenFileNameW {
        l_struct_size: u32,
        hwnd_owner: *mut core::ffi::c_void,
        h_instance: *mut core::ffi::c_void,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_cust_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: *mut core::ffi::c_void,
        lp_template_name: *const u16,
        pv_reserved: *mut core::ffi::c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
    }

    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_ALLOWMULTISELECT: u32 = 0x0000_0200;
    const OFN_EXPLORER: u32 = 0x0008_0000;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;

    let mut buf = vec![0u16; 8192];
    let title: Vec<u16> = "Add files to WinBar Shelf\0".encode_utf16().collect();
    let filter: Vec<u16> = "All Files\0*.*\0\0".encode_utf16().collect();
    let mut ofn = OpenFileNameW {
        l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        hwnd_owner: owner_hwnd_raw as *mut _,
        h_instance: std::ptr::null_mut(),
        lpstr_filter: filter.as_ptr(),
        lpstr_custom_filter: std::ptr::null_mut(),
        n_max_cust_filter: 0,
        n_filter_index: 1,
        lpstr_file: buf.as_mut_ptr(),
        n_max_file: buf.len() as u32,
        lpstr_file_title: std::ptr::null_mut(),
        n_max_file_title: 0,
        lpstr_initial_dir: std::ptr::null(),
        lpstr_title: title.as_ptr(),
        flags: OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_ALLOWMULTISELECT
            | OFN_EXPLORER
            | OFN_NOCHANGEDIR,
        n_file_offset: 0,
        n_file_extension: 0,
        lpstr_def_ext: std::ptr::null(),
        l_cust_data: 0,
        lpfn_hook: std::ptr::null_mut(),
        lp_template_name: std::ptr::null(),
        pv_reserved: std::ptr::null_mut(),
        dw_reserved: 0,
        flags_ex: 0,
    };
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return Vec::new();
    }
    let parts: Vec<String> = buf
        .split(|&c| c == 0)
        .take_while(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    match parts.as_slice() {
        [] => Vec::new(),
        [single] => vec![std::path::PathBuf::from(single)],
        [dir, rest @ ..] => {
            let base = std::path::PathBuf::from(dir);
            rest.iter().map(|name| base.join(name)).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelf_dedups_saves_and_formats_sizes() {
        let dir = std::env::temp_dir().join(format!("winbar_shelf_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let sample = dir.join("report.pdf");
        fs::write(&sample, vec![0u8; 2048]).unwrap();
        let json_p = dir.join("shelf.json");

        let mut st = ShelfState::default();
        assert!(st.add_path(&sample));
        assert!(st.add_path(&sample));
        assert_eq!(st.items.len(), 1);
        assert_eq!(st.items[0].kind(), ShelfFileKind::Pdf);
        assert_eq!(format_file_size(st.items[0].size_bytes), "2 KB");
        st.save_atomic(&json_p).unwrap();

        let loaded = ShelfState::load_from(&json_p);
        assert_eq!(loaded.items.len(), 1);
        assert_eq!(loaded.items[0].name, "report.pdf");
        let _ = fs::remove_dir_all(&dir);
    }
}
