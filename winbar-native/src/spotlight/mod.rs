//! WinBar 3.0 Spotlight launcher core types, fuzzy/acronym scoring, and allowlisted commands.
#![allow(dead_code)]

pub mod anim;
pub mod convert;
pub mod math;
pub mod render;
pub mod sources;

use crate::services::RequestTracker;

/// Result category matching WinBar v2 (`SpotlightResult.kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpotlightKind {
    Math,
    Unit,
    Currency,
    App,
    Command,
    File,
    Folder,
    Clipboard,
    Note,
    Shelf,
    Music,
    Web,
}

impl SpotlightKind {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Math => "Math",
            Self::Unit => "Unit",
            Self::Currency => "FX",
            Self::App => "App",
            Self::Command => "Command",
            Self::File => "File",
            Self::Folder => "Folder",
            Self::Clipboard => "Clipboard",
            Self::Note => "Note",
            Self::Shelf => "Shelf",
            Self::Music => "Music",
            Self::Web => "Web",
        }
    }

    pub fn icon_key(self) -> &'static str {
        match self {
            Self::Math | Self::Unit | Self::Currency => "sparkles",
            Self::App => "app_window",
            Self::Command => "bolt",
            Self::File => "notes",
            Self::Folder => "folder",
            Self::Clipboard => "clipboard",
            Self::Note => "notes",
            Self::Shelf => "folder",
            Self::Music => "music_note",
            Self::Web => "globe",
        }
    }
}

/// Safe allowlisted Spotlight command identifiers (never executes arbitrary shell strings).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpotlightCommand {
    LockScreen,
    SleepDevice,
    OpenSettings,
    OpenMusicFolder,
    PlayMusic,
    TakeScreenshot,
    ToggleTheme,
    OpenDownloads,
    OpenDesktop,
    OpenTaskManager,
    WifiSettings,
    BluetoothSettings,
    ClearClipboard,
    RestartWinBar,
}

/// Single scored Spotlight search result row.
#[derive(Debug, Clone, PartialEq)]
pub struct SpotlightResult {
    pub kind: SpotlightKind,
    pub title: String,
    pub subtitle: String,
    pub target: String,
    pub score: f32,
    pub command: Option<SpotlightCommand>,
}

/// Redesigned centered Raycast-grade Spotlight launcher dimensions (`720×416 DIP`).
pub const SPOTLIGHT_W_DIP: f32 = 720.0;
pub const SPOTLIGHT_H_DIP: f32 = 416.0;

/// Pure UI-thread state for the Spotlight launcher popup.
#[derive(Debug)]
pub struct SpotlightState {
    pub query: String,
    pub results: Vec<SpotlightResult>,
    pub recent_launches: Vec<SpotlightResult>,
    pub selected: usize,
    pub hovered_row: Option<usize>,
    pub hovered_control: u8, // 0=none, 1=clear_query, 2=clear_recents, 3=primary_btn, 4=reveal_btn
    pub confirm_clear_recents: bool,
    pub preview_meta: Option<String>,
    pub is_loading: bool,
    pub error: Option<String>,
    pub hotkey_conflict: Option<String>,
    pub hotkey_label: String,
    pub native_edit_active: bool,
    pub anim: anim::SpotlightAnimState,
    pub requests: RequestTracker,
}

impl Default for SpotlightState {
    fn default() -> Self {
        Self {
            query: String::new(),
            results: Vec::new(),
            recent_launches: Vec::new(),
            selected: 0,
            hovered_row: None,
            hovered_control: 0,
            confirm_clear_recents: false,
            preview_meta: None,
            is_loading: false,
            error: None,
            hotkey_conflict: None,
            hotkey_label: "Alt+Space".to_owned(),
            native_edit_active: false,
            anim: anim::SpotlightAnimState::default(),
            requests: RequestTracker::default(),
        }
    }
}

impl SpotlightState {
    /// Returns active list (search results when query non-empty, else recent launches).
    pub fn active_items(&self) -> &[SpotlightResult] {
        if self.query.trim().is_empty() {
            &self.recent_launches
        } else {
            &self.results
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        let len = self.active_items().len();
        if len == 0 {
            self.selected = 0;
            return;
        }
        let next = (self.selected as isize + delta).rem_euclid(len as isize);
        self.selected = next as usize;
    }

    pub fn selected_result(&self) -> Option<&SpotlightResult> {
        self.active_items().get(self.selected)
    }
}

/// Persisted minimal recent launch record inside `~/.winbar-v3-dev/spotlight_recents.json`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct RecentRecord {
    kind: String,
    title: String,
    subtitle: String,
    target: String,
}

fn kind_from_str(s: &str) -> SpotlightKind {
    match s {
        "app" => SpotlightKind::App,
        "folder" => SpotlightKind::Folder,
        "web" => SpotlightKind::Web,
        "command" => SpotlightKind::Command,
        _ => SpotlightKind::File,
    }
}

fn kind_to_str(k: SpotlightKind) -> &'static str {
    match k {
        SpotlightKind::App => "app",
        SpotlightKind::Folder => "folder",
        SpotlightKind::Web => "web",
        SpotlightKind::Command => "command",
        _ => "file",
    }
}

/// Loads recent launches from isolated V3 data dir (never touches V2 config).
pub fn load_recent_launches(data_dir: &std::path::Path) -> Vec<SpotlightResult> {
    let path = data_dir.join("spotlight_recents.json");
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(items) = serde_json::from_str::<Vec<RecentRecord>>(&raw) else {
        return Vec::new();
    };
    items
        .into_iter()
        .take(10)
        .map(|r| SpotlightResult {
            kind: kind_from_str(&r.kind),
            title: r.title,
            subtitle: r.subtitle,
            target: r.target,
            score: 100.0,
            command: None,
        })
        .collect()
}

/// Clears all persisted recent launches inside isolated V3 data dir.
pub fn clear_recent_launches(data_dir: &std::path::Path) {
    let dst = data_dir.join("spotlight_recents.json");
    let _ = std::fs::remove_file(dst);
}

/// Records a launched item atomically into isolated V3 data dir (max 10 entries).
pub fn record_recent_launch(data_dir: &std::path::Path, item: &SpotlightResult) {
    if !matches!(
        item.kind,
        SpotlightKind::App | SpotlightKind::File | SpotlightKind::Folder | SpotlightKind::Web
    ) {
        return;
    }
    let mut list = load_recent_launches(data_dir);
    list.retain(|x| !x.target.eq_ignore_ascii_case(&item.target));
    list.insert(0, item.clone());
    list.truncate(10);
    let serial: Vec<RecentRecord> = list
        .into_iter()
        .map(|r| RecentRecord {
            kind: kind_to_str(r.kind).to_owned(),
            title: r.title,
            subtitle: r.subtitle,
            target: r.target,
        })
        .collect();
    if let Ok(json) = serde_json::to_string_pretty(&serial) {
        let tmp = data_dir.join("spotlight_recents.json.tmp");
        let dst = data_dir.join("spotlight_recents.json");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(tmp, dst);
        }
    }
}

/// Copies UTF-16 text to the Windows clipboard safely (used for Math / Unit / FX results).
pub fn copy_text_to_clipboard(hwnd: windows::Win32::Foundation::HWND, text: &str) -> bool {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            let _ = windows::Win32::Foundation::GlobalFree(Some(hmem));
            let _ = CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(hmem);
        let ok = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(HGLOBAL(hmem.0).0))).is_ok();
        if !ok {
            let _ = windows::Win32::Foundation::GlobalFree(Some(hmem));
        }
        let _ = CloseClipboard();
        ok
    }
}

/// Reveals a file or folder in File Explorer via `explorer.exe /select,"<path>"`.
pub fn reveal_in_explorer(path: &str) -> bool {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::HSTRING;
    if path.trim().is_empty() {
        return false;
    }
    let verb = HSTRING::from("open");
    let exe = HSTRING::from("explorer.exe");
    let args = HSTRING::from(format!("/select,\"{}\"", path.replace('"', "")));
    let rc = unsafe { ShellExecuteW(None, &verb, &exe, &args, None, SW_SHOWNORMAL) };
    rc.0 as isize > 32
}

/// Launches an app, file, folder, or safe `https://` web URL via `ShellExecuteW`.
pub fn open_shell_target(target: &str) -> bool {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::HSTRING;
    let t = target.trim();
    if t.is_empty() {
        return false;
    }
    let low = t.to_ascii_lowercase();
    for blocked in [
        "javascript:",
        "vbscript:",
        "data:",
        "ms-msdt:",
        "search-ms:",
        "mhtml:",
        "hta:",
    ] {
        if low.starts_with(blocked) {
            return false;
        }
    }
    let verb = HSTRING::from("open");
    let tgt = HSTRING::from(t);
    let rc = unsafe { ShellExecuteW(None, &verb, &tgt, None, None, SW_SHOWNORMAL) };
    rc.0 as isize > 32
}

/// Returns standard user search directories (`Desktop`, `Downloads`, `Documents`, `Music`, `Pictures`).
pub fn default_file_search_roots() -> Vec<std::path::PathBuf> {
    let Some(home) = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from) else {
        return Vec::new();
    };
    ["Desktop", "Downloads", "Documents", "Music", "Pictures"]
        .into_iter()
        .map(|sub| home.join(sub))
        .filter(|p| p.is_dir())
        .collect()
}

/// Exact fuzzy/acronym scorer ported from WinBar v2 (`_fuzzy_score`).
pub fn fuzzy_score(query: &str, text: &str) -> f32 {
    let q = query.trim().to_ascii_lowercase();
    let t = text.trim().to_ascii_lowercase();
    if q.is_empty() || t.is_empty() {
        return 0.0;
    }
    if t == q {
        return 120.0;
    }
    if t.starts_with(&q) {
        let penalty =
            ((t.chars().count().saturating_sub(q.chars().count())) as f32 * 0.4).min(15.0);
        return 100.0 - penalty;
    }
    let words: Vec<&str> = t
        .split(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '.' | '/'))
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|w| w.starts_with(&q)) {
        return 82.0;
    }
    if q.chars().count() >= 2 {
        let acronym: String = words.iter().filter_map(|w| w.chars().next()).collect();
        if acronym.starts_with(&q) {
            return 76.0;
        }
    }
    if let Some(pos) = t.find(&q) {
        return 68.0 - (pos as f32 * 0.8).min(20.0);
    }
    let q_chars: Vec<char> = q.chars().collect();
    if q_chars.len() >= 2 {
        let mut t_iter = t.char_indices();
        let mut prev_idx: Option<usize> = None;
        let mut gaps = 0usize;
        for ch in &q_chars {
            let mut found = None;
            for (idx, tc) in t_iter.by_ref() {
                if tc == *ch {
                    found = Some(idx);
                    break;
                }
            }
            let Some(cur_idx) = found else {
                return 0.0;
            };
            if let Some(p) = prev_idx {
                gaps += cur_idx.saturating_sub(p + 1);
            }
            prev_idx = Some(cur_idx);
        }
        if gaps <= q_chars.len() * 3 {
            return (52.0 - gaps as f32 * 3.0).max(25.0);
        }
    }
    0.0
}

/// Evaluates allowlisted built-in commands matching the query.
pub fn match_commands(query: &str) -> Vec<SpotlightResult> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let ql = q.to_ascii_lowercase();
    let mut out = Vec::new();
    if let Some(prefix) = q.get(..5)
        && prefix.eq_ignore_ascii_case("play ")
    {
        let song = q[5..].trim();
        if !song.is_empty() {
            out.push(SpotlightResult {
                kind: SpotlightKind::Music,
                title: format!("Play \"{song}\""),
                subtitle: "Search local library / player queue".to_owned(),
                target: song.to_owned(),
                score: 94.0,
                command: Some(SpotlightCommand::PlayMusic),
            });
        }
    }
    let builtins = [
        (
            "lock",
            "Lock Screen",
            "Lock Windows session",
            SpotlightCommand::LockScreen,
        ),
        (
            "sleep",
            "Sleep",
            "Suspend device",
            SpotlightCommand::SleepDevice,
        ),
        (
            "settings",
            "WinBar Settings",
            "Open WinBar preferences",
            SpotlightCommand::OpenSettings,
        ),
        (
            "screenshot",
            "Take Screenshot",
            "Instant region capture",
            SpotlightCommand::TakeScreenshot,
        ),
        (
            "theme",
            "Toggle Dark / Light Theme",
            "Switch WinBar appearance mode",
            SpotlightCommand::ToggleTheme,
        ),
        (
            "downloads",
            "Open Downloads",
            "Open user Downloads folder",
            SpotlightCommand::OpenDownloads,
        ),
        (
            "desktop",
            "Open Desktop",
            "Open user Desktop folder",
            SpotlightCommand::OpenDesktop,
        ),
        (
            "taskmgr",
            "Task Manager",
            "Open Windows Task Manager",
            SpotlightCommand::OpenTaskManager,
        ),
        (
            "wifi",
            "Wi-Fi Settings",
            "Open Windows Network & Wi-Fi",
            SpotlightCommand::WifiSettings,
        ),
        (
            "bluetooth",
            "Bluetooth Settings",
            "Open Windows Bluetooth devices",
            SpotlightCommand::BluetoothSettings,
        ),
        (
            "clear clipboard",
            "Clear Clipboard",
            "Remove unpinned clipboard history",
            SpotlightCommand::ClearClipboard,
        ),
        (
            "restart winbar",
            "Restart WinBar",
            "Relaunch WinBar cleanly",
            SpotlightCommand::RestartWinBar,
        ),
        (
            "music",
            "Open Music Folder",
            "Reveal user Music directory",
            SpotlightCommand::OpenMusicFolder,
        ),
    ];
    for (kw, title, sub, cmd) in builtins {
        let s = fuzzy_score(&ql, kw).max(fuzzy_score(&ql, title) * 0.9);
        if s >= 68.0 {
            out.push(SpotlightResult {
                kind: SpotlightKind::Command,
                title: title.to_owned(),
                subtitle: sub.to_owned(),
                target: kw.to_owned(),
                score: s,
                command: Some(cmd),
            });
        }
    }
    out
}

/// Evaluates all synchronous Spotlight sources + supplied app/file lists cleanly.
pub fn search_sync(
    query: &str,
    apps: &[(String, String)],
    enable_conversions: bool,
    fx_rates: Option<&convert::FxCache>,
) -> Vec<SpotlightResult> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let mut results = Vec::new();

    if let Some((val, expr)) = math::eval_math(q) {
        results.push(SpotlightResult {
            kind: SpotlightKind::Math,
            title: val.clone(),
            subtitle: format!("{expr} · Copy result"),
            target: val,
            score: 150.0,
            command: None,
        });
    }

    if enable_conversions {
        if let Some((val, desc)) = convert::eval_unit_conversion(q) {
            results.push(SpotlightResult {
                kind: SpotlightKind::Unit,
                title: val.clone(),
                subtitle: desc,
                target: val,
                score: 145.0,
                command: None,
            });
        }
        if let Some(fx) = convert::eval_currency_conversion(q, fx_rates) {
            results.push(SpotlightResult {
                kind: SpotlightKind::Currency,
                title: fx.title,
                subtitle: fx.subtitle,
                target: fx.copy_value,
                score: 140.0,
                command: None,
            });
        }
    }

    if let Some(web) = sources::parse_web_bang(q) {
        results.push(web);
    }

    results.extend(match_commands(q));
    results.extend(sources::search_indexed_apps(q, apps, 6));

    results.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.title
                    .to_ascii_lowercase()
                    .cmp(&b.title.to_ascii_lowercase())
            })
    });
    results.truncate(10);
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_scoring_ranks_exact_prefix_acronym_and_subsequence() {
        assert_eq!(fuzzy_score("code", "Code"), 120.0);
        assert!(fuzzy_score("vs", "VS Code") > fuzzy_score("vsc", "Visual Studio Code"));
        assert!(fuzzy_score("vsc", "Visual Studio Code") >= 76.0);
        assert_eq!(fuzzy_score("zzz", "Calculator"), 0.0);
    }

    #[test]
    fn allowlisted_commands_never_run_arbitrary_shell_text() {
        let cmds = match_commands("lock");
        assert!(
            cmds.iter()
                .any(|c| c.command == Some(SpotlightCommand::LockScreen))
        );
        assert!(match_commands("cmd.exe /c whoami").is_empty());
        let play = match_commands("play Kesariya");
        assert!(
            play.iter()
                .any(|c| c.kind == SpotlightKind::Music && c.target == "Kesariya")
        );
    }

    #[test]
    fn selection_wraps_and_search_combines_math_units_and_apps() {
        let mut st = SpotlightState::default();
        let apps = vec![("Calculator".to_owned(), "C:\\calc.lnk".to_owned())];
        st.results = search_sync("15% of 240", &apps, true, None);
        assert_eq!(st.results[0].kind, SpotlightKind::Math);
        assert_eq!(st.results[0].title, "36");
        st.move_selection(-1);
        assert_eq!(st.selected, st.results.len() - 1);
    }
}
