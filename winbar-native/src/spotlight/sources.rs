//! Safe Spotlight sources: Start Menu app index, bounded file search, web bangs, and clipboard guard.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use crate::services::CancelFlag;
use crate::spotlight::{SpotlightKind, SpotlightResult, fuzzy_score};

const MAX_FILE_DEPTH: usize = 3;
const MAX_FILE_HITS: usize = 40;
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "__pycache__",
    ".venv",
    "venv",
    "appdata",
];

/// Indexes Start Menu `.lnk` shortcuts read-only (skips uninstall/readme links & symlinks).
pub fn index_start_menu_apps() -> Vec<(String, String)> {
    let mut roots = Vec::new();
    if let Some(pd) = std::env::var_os("PROGRAMDATA") {
        roots.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(ad) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for root in roots {
        if root.is_dir() {
            collect_lnk(&root, 0, &mut seen, &mut out);
        }
    }
    out.sort_by_key(|a| a.0.to_ascii_lowercase());
    out
}

fn collect_lnk(
    dir: &Path,
    depth: usize,
    seen: &mut HashSet<String>,
    out: &mut Vec<(String, String)>,
) {
    if depth > 4 || out.len() >= 1000 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if ft.is_dir() {
            collect_lnk(&path, depth + 1, seen, out);
        } else if ft.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("lnk"))
                .unwrap_or(false)
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            let name = stem.trim();
            let low = name.to_ascii_lowercase();
            if name.is_empty()
                || low.contains("uninstall")
                || low.contains("readme")
                || !seen.insert(low)
            {
                continue;
            }
            out.push((name.to_owned(), path.to_string_lossy().into_owned()));
        }
    }
}

/// Searches already-indexed apps using fuzzy/acronym ranking.
pub fn search_indexed_apps(
    query: &str,
    apps: &[(String, String)],
    limit: usize,
) -> Vec<SpotlightResult> {
    let mut scored = Vec::new();
    for (name, path) in apps {
        let s = fuzzy_score(query, name);
        if s > 0.0 {
            let parent = Path::new(path)
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("Start Menu");
            scored.push(SpotlightResult {
                kind: SpotlightKind::App,
                title: name.clone(),
                subtitle: parent.to_owned(),
                target: path.clone(),
                score: s,
                command: None,
            });
        }
    }
    scored.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.title
                    .to_ascii_lowercase()
                    .cmp(&b.title.to_ascii_lowercase())
            })
    });
    scored.truncate(limit);
    scored
}

/// Searches live Clipboard history entries cleanly (skips images with no text).
pub fn search_clipboard_history(
    query: &str,
    history: &crate::widgets::clipboard::ClipboardHistory,
    limit: usize,
) -> Vec<SpotlightResult> {
    let q = query.trim();
    if q.chars().count() < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for e in history.filtered(crate::widgets::clipboard::ClipboardFilter::All, q) {
        if e.kind == crate::widgets::clipboard::ClipboardKind::Image {
            continue;
        }
        let s = fuzzy_score(q, &e.content);
        let score = if s > 0.0 { (s - 10.0).max(40.0) } else { 44.0 };
        let title: String = e
            .content
            .lines()
            .next()
            .unwrap_or(&e.content)
            .chars()
            .take(48)
            .collect();
        out.push(SpotlightResult {
            kind: SpotlightKind::Clipboard,
            title,
            subtitle: e
                .source_app
                .clone()
                .unwrap_or_else(|| "Clipboard History".to_owned()),
            target: e.content.clone(),
            score,
            command: None,
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Searches saved multi-notes by tab title and body snippet.
pub fn search_notes_entries(
    query: &str,
    notes: &crate::widgets::notes::NotesState,
    limit: usize,
) -> Vec<SpotlightResult> {
    let q = query.trim().to_ascii_lowercase();
    if q.chars().count() < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for n in &notes.notes {
        let title = n.tab_title();
        if title.to_ascii_lowercase().contains(&q) || n.body.to_ascii_lowercase().contains(&q) {
            let preview: String = n
                .body
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("Saved note")
                .chars()
                .take(48)
                .collect();
            out.push(SpotlightResult {
                kind: SpotlightKind::Note,
                title,
                subtitle: preview,
                target: n.id.to_string(),
                score: 72.0,
                command: None,
            });
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

/// Searches held files inside the Quick Notes File Shelf.
pub fn search_shelf_entries(
    query: &str,
    shelf: &crate::widgets::shelf::ShelfState,
    limit: usize,
) -> Vec<SpotlightResult> {
    let q = query.trim();
    if q.chars().count() < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for item in &shelf.items {
        let s = fuzzy_score(q, &item.name);
        if s > 0.0 {
            out.push(SpotlightResult {
                kind: SpotlightKind::Shelf,
                title: item.name.clone(),
                subtitle: format!(
                    "File Shelf · {}",
                    crate::widgets::shelf::format_file_size(item.size_bytes)
                ),
                target: item.path.clone(),
                score: (s - 4.0).max(52.0),
                command: None,
            });
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

/// Returns compact human-readable file metadata (size + relative age) for the preview pane.
pub fn describe_file_meta(path: &str) -> Option<String> {
    let p = Path::new(path);
    let meta = fs::metadata(p).ok()?;
    let mut parts = Vec::new();
    if meta.is_dir() {
        parts.push("Folder".to_owned());
    } else {
        parts.push(crate::widgets::shelf::format_file_size(meta.len()));
    }
    if let Ok(mod_t) = meta.modified()
        && let Ok(age) = std::time::SystemTime::now().duration_since(mod_t)
    {
        let secs = age.as_secs();
        let rel = if secs < 60 {
            "Just now".to_owned()
        } else if secs < 3600 {
            format!("{}m ago", secs / 60)
        } else if secs < 86_400 {
            format!("{}h ago", secs / 3600)
        } else {
            format!("{}d ago", secs / 86_400)
        };
        parts.push(rel);
    }
    Some(parts.join("  ·  "))
}

/// Bounded, cancellable user file & folder search (`Desktop`, `Downloads`, `Documents`, `Music`, `Pictures`).
pub fn search_user_files(
    query: &str,
    roots: &[PathBuf],
    limit: usize,
    cancel: Option<&CancelFlag>,
) -> Vec<SpotlightResult> {
    let q = query.trim();
    if q.chars().count() < 2 {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let mut root_hits = Vec::new();
        walk_files(root, 0, q, cancel, &mut root_hits);
        hits.extend(root_hits);
    }
    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.title
                    .to_ascii_lowercase()
                    .cmp(&b.title.to_ascii_lowercase())
            })
    });
    hits.truncate(limit);
    hits
}

fn walk_files(
    dir: &Path,
    depth: usize,
    query: &str,
    cancel: Option<&CancelFlag>,
    out: &mut Vec<SpotlightResult>,
) {
    if depth > MAX_FILE_DEPTH || out.len() >= MAX_FILE_HITS {
        return;
    }
    if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_FILE_HITS || cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if ft.is_dir() {
            if SKIP_DIRS.contains(&name.to_ascii_lowercase().as_str()) {
                continue;
            }
            let s = fuzzy_score(query, &name);
            if s >= 55.0 {
                out.push(SpotlightResult {
                    kind: SpotlightKind::Folder,
                    title: name.clone(),
                    subtitle: dir.to_string_lossy().into_owned(),
                    target: path.to_string_lossy().into_owned(),
                    score: s - 8.0,
                    command: None,
                });
            }
            walk_files(&path, depth + 1, query, cancel, out);
        } else if ft.is_file() {
            let s = fuzzy_score(query, &name);
            if s >= 58.0 {
                out.push(SpotlightResult {
                    kind: SpotlightKind::File,
                    title: name,
                    subtitle: dir.to_string_lossy().into_owned(),
                    target: path.to_string_lossy().into_owned(),
                    score: s,
                    command: None,
                });
            }
        }
    }
}

/// Parses web bangs (`g`, `yt`, `gh`, `w`) and safe `http`/`https` domain URLs only.
pub fn parse_web_bang(query: &str) -> Option<SpotlightResult> {
    let q = query.trim();
    if let Some((prefix, rest)) = q.split_once(char::is_whitespace) {
        let term = rest.trim();
        if !term.is_empty() {
            let enc = percent_encode(term);
            let bang = match prefix.to_ascii_lowercase().as_str() {
                "g" => Some((
                    "Google Search",
                    format!("https://www.google.com/search?q={enc}"),
                )),
                "yt" => Some((
                    "YouTube Search",
                    format!("https://www.youtube.com/results?search_query={enc}"),
                )),
                "gh" => Some((
                    "GitHub Search",
                    format!("https://github.com/search?q={enc}"),
                )),
                "w" => Some((
                    "Wikipedia",
                    format!("https://en.wikipedia.org/wiki/Special:Search?search={enc}"),
                )),
                _ => None,
            };
            if let Some((label, url)) = bang {
                return Some(SpotlightResult {
                    kind: SpotlightKind::Web,
                    title: format!("{label}: \"{term}\""),
                    subtitle: format!(
                        "Open in default browser ({} bang)",
                        prefix.to_ascii_lowercase()
                    ),
                    target: url,
                    score: 95.0,
                    command: None,
                });
            }
        }
    }
    if !q.contains(' ') && q.contains('.') && !q.starts_with('.') {
        // Ignore pure numeric decimals like "1.2" or "3.14".
        if q.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return None;
        }
        let low = q.to_ascii_lowercase();
        if low.starts_with("javascript:") || low.starts_with("file:") || low.starts_with("cmd:") {
            return None;
        }
        let without_scheme = q
            .strip_prefix("https://")
            .or_else(|| q.strip_prefix("http://"))
            .unwrap_or(q);
        if let Some((host, _)) = without_scheme.split_once('.').map(|_| (without_scheme, ""))
            && host.chars().all(|c| {
                c.is_ascii_alphanumeric()
                    || matches!(c, '.' | '-' | '/' | ':' | '_' | '?' | '=' | '&')
            })
        {
            let url = if low.starts_with("http://") || low.starts_with("https://") {
                q.to_owned()
            } else {
                format!("https://{q}")
            };
            return Some(SpotlightResult {
                kind: SpotlightKind::Web,
                title: format!("Open {q}"),
                subtitle: url.clone(),
                target: url,
                score: 90.0,
                command: None,
            });
        }
    }
    None
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Filters clipboard history snippets respecting the user's capture/privacy toggle.
pub fn search_clipboard_entries(
    query: &str,
    items: &[String],
    capture_enabled: bool,
) -> Vec<SpotlightResult> {
    if !capture_enabled || query.trim().is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for item in items.iter().take(20) {
        let s = fuzzy_score(query, item);
        if s >= 50.0 {
            let preview: String = item.chars().take(64).collect();
            out.push(SpotlightResult {
                kind: SpotlightKind::Clipboard,
                title: preview,
                subtitle: "Clipboard item · Copy".to_owned(),
                target: item.clone(),
                score: s * 0.8,
                command: None,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn parses_web_bangs_and_rejects_unsafe_schemes() {
        let g = parse_web_bang("g rust windows").unwrap();
        assert_eq!(g.target, "https://www.google.com/search?q=rust+windows");
        assert!(parse_web_bang("javascript:alert(1)").is_none());
        assert!(parse_web_bang("file:///c:/windows/win.ini").is_none());
        assert!(
            parse_web_bang("yt lofi beats")
                .unwrap()
                .target
                .contains("youtube.com")
        );
    }

    #[test]
    fn respects_cancel_flag_and_clipboard_privacy() {
        let root = std::env::temp_dir().join(format!("winbar_v3_spot_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("report_notes.md"), b"hi").unwrap();

        let cancel = Arc::new(AtomicBool::new(true));
        assert!(
            search_user_files("report", std::slice::from_ref(&root), 5, Some(&cancel)).is_empty()
        );

        cancel.store(false, Ordering::Release);
        assert_eq!(
            search_user_files("report", std::slice::from_ref(&root), 5, Some(&cancel)).len(),
            1
        );

        let clips = vec!["secret token".to_owned()];
        assert!(search_clipboard_entries("secret", &clips, false).is_empty());
        assert_eq!(search_clipboard_entries("secret", &clips, true).len(), 1);
        let _ = fs::remove_dir_all(&root);
    }
}
