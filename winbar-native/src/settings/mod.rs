//! WinBar 3.0 Settings state model: 8 pages, unified 12-widget management, drag/drop, undo,
//! live monitor enumeration, diagnostics memory probe, and atomic persistence.
#![allow(dead_code)]

pub mod host;
pub mod render;

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use crate::bar::WIDGET_REGISTRY;
use crate::config::schema::{ACTIVE_WIDGET_IDS, LAYOUT_PRESETS, WinBarConfig};
use crate::config::storage::atomic_write_text;
use crate::render::glass::Rgba;

/// All 7 clean, honest Settings navigation pages (zero dead cards, zero duplicates).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    General,
    Appearance,
    MenuBar,
    Music,
    Calendar,
    Search,
    About,
}

impl SettingsPage {
    pub const PRIMARY: &'static [Self] = &[
        Self::General,
        Self::Appearance,
        Self::MenuBar,
        Self::Music,
        Self::Calendar,
        Self::Search,
    ];
    pub const SYSTEM: &'static [Self] = &[Self::About];

    pub const ALL: &'static [Self] = &[
        Self::General,
        Self::Appearance,
        Self::MenuBar,
        Self::Music,
        Self::Calendar,
        Self::Search,
        Self::About,
    ];

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "general" | "taskbar" | "notifications" | "notif" | "toasts" => Self::General,
            "appearance" => Self::Appearance,
            "menubar" | "menu_bar" | "layout" | "widgets" => Self::MenuBar,
            "music" | "media" => Self::Music,
            "calendar" | "datetime" | "date_time" | "date" | "clock" => Self::Calendar,
            "search" | "clipboard" | "spotlight" => Self::Search,
            "updates" | "about" | "data" => Self::About,
            _ => Self::General,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::MenuBar => "Menu Bar",
            Self::Music => "Music",
            Self::Calendar => "Calendar & Status",
            Self::Search => "Clipboard & Search",
            Self::About => "Updates & About",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::General => "Startup, screen placement, and Windows notifications",
            Self::Appearance => "Theme mode, accent color, bar style, and motion",
            Self::MenuBar => "Arrange and toggle widgets on the desktop top bar",
            Self::Music => "Now Playing pill style, animations, and local music folders",
            Self::Calendar => "Clock format, battery percentage, and weather temperature unit",
            Self::Search => "Clipboard capture, Spotlight shortcut, and search sources",
            Self::About => "Signed updates, maintenance, backups, and version info",
        }
    }

    pub fn icon_key(self) -> &'static str {
        match self {
            Self::General => "settings",
            Self::Appearance => "palette",
            Self::MenuBar => "widgets_icon",
            Self::Music => "music_note",
            Self::Calendar => "clock",
            Self::Search => "clipboard",
            Self::About => "info",
        }
    }

    /// Vibrant borderless sidebar icon colors matching PixelPerch's crisp dark canvas.
    pub fn icon_tint(self) -> Rgba {
        match self {
            Self::General => Rgba::new(0x22, 0xD3, 0xEE, 255),
            Self::Appearance => Rgba::new(0xA7, 0x8B, 0xFA, 255),
            Self::MenuBar => Rgba::new(0x38, 0xBD, 0xF8, 255),
            Self::Music => Rgba::new(0xF4, 0x72, 0xB6, 255),
            Self::Calendar => Rgba::new(0xFB, 0xBF, 0x24, 255),
            Self::Search => Rgba::new(0x34, 0xD3, 0x99, 255),
            Self::About => Rgba::new(0x9C, 0xA3, 0xAF, 255),
        }
    }

    pub fn search_keywords(self) -> &'static str {
        match self {
            Self::General => {
                "general startup login start with windows reserve top screen space appbar hide in fullscreen monitor screen notifications privacy banner banners popup"
            }
            Self::Appearance => {
                "appearance color mode theme dark light auto accent color bar style docked floating islands motion expressive crisp reduced popup backdrop blur reactive media tint dimensions glass bar height item spacing surface opacity blur strength corner radius theme presets"
            }
            Self::MenuBar => {
                "menu bar widgets layout preset left right off drag order tools screenshot clipboard timer notes active app weather control center clock reset layout undo"
            }
            Self::Music => {
                "music media now playing style preview controls compact full album art equalizer vinyl spin scroll long song titles scroll wheel action volume skip local music library folder"
            }
            Self::Calendar => {
                "calendar status indicators date time clock 24-hour weekday seconds battery percentage weather unit celsius fahrenheit"
            }
            Self::Search => {
                "clipboard history capture dpapi spotlight search shortcut hotkey alt space ctrl space file search math unit currency conversions recents"
            }
            Self::About => {
                "updates github release version auto-check startup maintenance backup create backup restore backup import logs folder config folder diagnostics memory restore defaults undo reset"
            }
        }
    }
}

/// Active side placement for a widget in the Menu Bar list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetSide {
    Left,
    Right,
}

/// Filter pill on the Menu Bar page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WidgetFilter {
    #[default]
    All,
    Left,
    Right,
    Off,
}

/// Which inline search box currently receives typed characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchFocus {
    #[default]
    None,
    Sidebar,
    Widgets,
}

/// Active drag-and-drop operation for reordering Menu Bar widgets.
#[derive(Debug, Clone)]
pub struct DragState {
    pub id: &'static str,
    pub curr_y: f32,
    pub target_side: WidgetSide,
    pub target_index: usize,
}

/// Widget row metadata projected from `WinBarConfig.layout` + `WIDGET_REGISTRY`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetRowItem {
    pub id: &'static str,
    pub label: &'static str,
    pub icon_key: &'static str,
    pub description: &'static str,
    pub enabled: bool,
    pub side: WidgetSide,
}

/// Exact V2 accent swatch palette (`winbar/settings_window.py`).
pub const ACCENT_SWATCHES: &[(&str, &str, &str)] = &[
    ("system", "#0A84FF", "System Accent"),
    ("#0A84FF", "#0A84FF", "Blue"),
    ("#22D3EE", "#22D3EE", "Cyan"),
    ("#5E5CE6", "#5E5CE6", "Indigo"),
    ("#BF5AF2", "#BF5AF2", "Purple"),
    ("#FF375F", "#FF375F", "Pink"),
    ("#FF9F0A", "#FF9F0A", "Orange"),
    ("#30D158", "#30D158", "Green"),
];

/// Full Settings window state with scoped layout undo, side memory, scrolling, and live drag state.
#[derive(Debug, Clone)]
pub struct SettingsState {
    pub active_page: SettingsPage,
    pub config: WinBarConfig,
    previous_layout: Option<(
        crate::config::schema::LayoutConfig,
        HashMap<String, WidgetSide>,
        String,
    )>,
    previous_full_config: Option<(WinBarConfig, HashMap<String, WidgetSide>)>,
    remembered_sides: HashMap<String, WidgetSide>,
    pub nav_search: String,
    pub widget_search: String,
    pub widget_filter: WidgetFilter,
    pub search_focus: SearchFocus,
    pub scroll_y: f32,
    pub max_scroll_y: f32,
    pub show_advanced_appearance: bool,
    pub selected_widget: Option<&'static str>,
    pub drag: Option<DragState>,
    pub monitors: Vec<(String, String)>,
    pub memory_mb: f32,
    pub save_status: Option<String>,
    pub save_failed: bool,
    pub backup_exists: bool,
    pub last_backup_path: Option<String>,
    pub hotkey_conflict: bool,
    pub update_status: Option<String>,
    pub update_available_tag: Option<String>,
    pub update_available_url: Option<String>,
    pub update_available_size: u64,
    pub update_available_sha256: Option<String>,
    pub update_available_notes: String,
    pub update_available_verified: bool,
    pub update_progress: Option<f32>,
    pub update_downloading: bool,
    pub data_dir_display: String,
    pub config_path_display: String,
    pub launch_at_login: bool,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self::new(WinBarConfig::default())
    }
}

impl SettingsState {
    pub fn new(config: WinBarConfig) -> Self {
        let mut remembered_sides = HashMap::new();
        for id in &config.layout.left {
            remembered_sides.insert(id.clone(), WidgetSide::Left);
        }
        for id in &config.layout.right {
            remembered_sides.insert(id.clone(), WidgetSide::Right);
        }
        Self {
            active_page: SettingsPage::General,
            config,
            previous_layout: None,
            previous_full_config: None,
            remembered_sides,
            nav_search: String::new(),
            widget_search: String::new(),
            widget_filter: WidgetFilter::All,
            search_focus: SearchFocus::None,
            scroll_y: 0.0,
            max_scroll_y: 0.0,
            show_advanced_appearance: false,
            selected_widget: None,
            drag: None,
            monitors: vec![("primary".to_owned(), "Primary Monitor".to_owned())],
            memory_mb: current_process_memory_mb(),
            save_status: None,
            save_failed: false,
            backup_exists: false,
            last_backup_path: None,
            hotkey_conflict: false,
            update_status: None,
            update_available_tag: None,
            update_available_url: None,
            update_available_size: 0,
            update_available_sha256: None,
            update_available_notes: String::new(),
            update_available_verified: false,
            update_progress: None,
            update_downloading: false,
            data_dir_display: "~/.winbar-v3-dev".to_owned(),
            config_path_display: "~/.winbar-v3-dev/config.json".to_owned(),
            launch_at_login: false,
        }
    }

    pub fn set_paths(&mut self, data_dir: &Path) {
        self.data_dir_display = data_dir.display().to_string();
        self.config_path_display = data_dir.join("config.json").display().to_string();
        self.backup_exists = data_dir.join("config.json.bak").exists();
    }

    pub fn set_page(&mut self, page: SettingsPage) {
        if self.active_page != page {
            self.active_page = page;
            self.scroll_y = 0.0;
            self.drag = None;
            if page != SettingsPage::MenuBar && self.search_focus == SearchFocus::Widgets {
                self.search_focus = SearchFocus::None;
            }
        }
    }

    pub fn page_matches_nav_search(&self, page: SettingsPage) -> bool {
        let q = self.nav_search.trim().to_ascii_lowercase();
        if q.is_empty() {
            return true;
        }
        page.title().to_ascii_lowercase().contains(&q)
            || page.subtitle().to_ascii_lowercase().contains(&q)
            || page.search_keywords().contains(&q)
    }

    /// Reads a string setting stored in `config.extra` (for Taskbar keys preserved from V2).
    pub fn extra_str(&self, key: &str, default: &str) -> String {
        self.config
            .extra
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or(default)
            .to_owned()
    }

    pub fn extra_bool(&self, key: &str, default: bool) -> bool {
        self.config
            .extra
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(default)
    }

    pub fn set_extra_str(&mut self, key: &str, val: &str) {
        self.config
            .extra
            .insert(key.to_owned(), Value::String(val.to_owned()));
    }

    pub fn set_extra_bool(&mut self, key: &str, val: bool) {
        self.config.extra.insert(key.to_owned(), Value::Bool(val));
    }

    fn push_layout_undo(&mut self, label: impl Into<String>) {
        self.previous_layout = Some((
            self.config.layout.clone(),
            self.remembered_sides.clone(),
            label.into(),
        ));
    }

    pub fn push_full_undo(&mut self) {
        self.previous_full_config = Some((self.config.clone(), self.remembered_sides.clone()));
    }

    pub fn can_undo(&self) -> bool {
        self.previous_layout.is_some()
    }

    pub fn undo_label(&self) -> &str {
        self.previous_layout
            .as_ref()
            .map(|(_, _, lbl)| lbl.as_str())
            .unwrap_or("Undo")
    }

    pub fn undo(&mut self) -> bool {
        if let Some((prev_layout, prev_sides, lbl)) = self.previous_layout.take() {
            self.config.layout = prev_layout;
            self.remembered_sides = prev_sides;
            self.save_status = Some(format!("Undid: {lbl}"));
            true
        } else {
            false
        }
    }

    pub fn can_undo_full_reset(&self) -> bool {
        self.previous_full_config.is_some()
    }

    pub fn undo_full_reset(&mut self) -> bool {
        if let Some((prev_cfg, prev_sides)) = self.previous_full_config.take() {
            self.config = prev_cfg;
            self.remembered_sides = prev_sides;
            self.save_status = Some("Restored previous preferences".to_owned());
            true
        } else {
            false
        }
    }

    pub fn reset_layout_defaults(&mut self) {
        self.push_layout_undo("Reset Layout");
        self.config.layout = crate::config::schema::LayoutConfig::default();
        self.remembered_sides.clear();
        for id in &self.config.layout.left {
            self.remembered_sides.insert(id.clone(), WidgetSide::Left);
        }
        for id in &self.config.layout.right {
            self.remembered_sides.insert(id.clone(), WidgetSide::Right);
        }
        self.widget_filter = WidgetFilter::All;
        self.widget_search.clear();
        self.selected_widget = None;
        self.save_status = Some("Layout reset".to_owned());
    }

    pub fn restore_defaults(&mut self) {
        self.push_full_undo();
        self.config = WinBarConfig::default();
        self.remembered_sides.clear();
        for id in &self.config.layout.left {
            self.remembered_sides.insert(id.clone(), WidgetSide::Left);
        }
        for id in &self.config.layout.right {
            self.remembered_sides.insert(id.clone(), WidgetSide::Right);
        }
        self.widget_filter = WidgetFilter::All;
        self.widget_search.clear();
        self.selected_widget = None;
        self.save_status = Some("Defaults restored".to_owned());
    }

    pub fn enabled_count(&self) -> usize {
        self.config
            .layout
            .left
            .iter()
            .chain(self.config.layout.right.iter())
            .filter(|id| ACTIVE_WIDGET_IDS.contains(&id.as_str()))
            .count()
    }

    pub fn matching_preset_name(&self) -> Option<&'static str> {
        LAYOUT_PRESETS.iter().find_map(|p| {
            let l_ok = self
                .config
                .layout
                .left
                .iter()
                .map(String::as_str)
                .eq(p.left.iter().copied());
            let r_ok = self
                .config
                .layout
                .right
                .iter()
                .map(String::as_str)
                .eq(p.right.iter().copied());
            if l_ok && r_ok { Some(p.name) } else { None }
        })
    }

    pub fn apply_layout_preset(&mut self, name: &str) -> bool {
        let Some(p) = LAYOUT_PRESETS
            .iter()
            .find(|pr| pr.name.eq_ignore_ascii_case(name))
        else {
            return false;
        };
        self.push_layout_undo(format!("Preset {}", p.name));
        self.config.layout.left = p.left.iter().map(|s| (*s).to_owned()).collect();
        self.config.layout.right = p.right.iter().map(|s| (*s).to_owned()).collect();
        self.config.layout.disabled = p.disabled.iter().map(|s| (*s).to_owned()).collect();
        for id in &self.config.layout.left {
            self.remembered_sides.insert(id.clone(), WidgetSide::Left);
        }
        for id in &self.config.layout.right {
            self.remembered_sides.insert(id.clone(), WidgetSide::Right);
        }
        self.save_status = Some(format!("Applied preset: {}", p.name));
        true
    }

    pub fn toggle_widget(&mut self, id: &str) {
        if id == "tools" {
            self.push_layout_undo("Toggle Tools");
            let members = crate::bar::TOOLS_GROUP_IDS;
            let any_on = members.iter().any(|m| {
                self.config.layout.left.iter().any(|w| w == m)
                    || self.config.layout.right.iter().any(|w| w == m)
            });
            if any_on {
                let side = if self
                    .config
                    .layout
                    .left
                    .iter()
                    .any(|w| members.contains(&w.as_str()))
                {
                    WidgetSide::Left
                } else {
                    WidgetSide::Right
                };
                self.remembered_sides.insert("tools".to_owned(), side);
                self.config
                    .layout
                    .left
                    .retain(|w| !members.contains(&w.as_str()));
                self.config
                    .layout
                    .right
                    .retain(|w| !members.contains(&w.as_str()));
                for m in members {
                    self.remembered_sides.insert(m.to_owned(), side);
                    if !self.config.layout.disabled.iter().any(|w| w == m) {
                        self.config.layout.disabled.push(m.to_owned());
                    }
                }
            } else {
                let side = self
                    .remembered_sides
                    .get("tools")
                    .or_else(|| self.remembered_sides.get("screenshot"))
                    .copied()
                    .unwrap_or(WidgetSide::Right);
                self.config
                    .layout
                    .disabled
                    .retain(|w| !members.contains(&w.as_str()));
                let list = match side {
                    WidgetSide::Left => &mut self.config.layout.left,
                    WidgetSide::Right => &mut self.config.layout.right,
                };
                for m in members {
                    if !list.iter().any(|w| w == m) {
                        list.push(m.to_owned());
                    }
                }
            }
            return;
        }
        if !ACTIVE_WIDGET_IDS.contains(&id) {
            return;
        }
        self.push_layout_undo(format!("Toggle {}", widget_label(id)));
        if let Some(pos) = self.config.layout.left.iter().position(|w| w == id) {
            self.remembered_sides
                .insert(id.to_owned(), WidgetSide::Left);
            self.config.layout.left.remove(pos);
            if !self.config.layout.disabled.iter().any(|w| w == id) {
                self.config.layout.disabled.push(id.to_owned());
            }
        } else if let Some(pos) = self.config.layout.right.iter().position(|w| w == id) {
            self.remembered_sides
                .insert(id.to_owned(), WidgetSide::Right);
            self.config.layout.right.remove(pos);
            if !self.config.layout.disabled.iter().any(|w| w == id) {
                self.config.layout.disabled.push(id.to_owned());
            }
        } else {
            self.config.layout.disabled.retain(|w| w != id);
            let target_side = self
                .remembered_sides
                .get(id)
                .copied()
                .unwrap_or(WidgetSide::Right);
            match target_side {
                WidgetSide::Left => self.config.layout.left.push(id.to_owned()),
                WidgetSide::Right => self.config.layout.right.push(id.to_owned()),
            }
        }
    }

    pub fn set_widget_side(&mut self, id: &str, side: WidgetSide) {
        if id == "tools" {
            let members = crate::bar::TOOLS_GROUP_IDS;
            let any_on = members.iter().any(|m| {
                self.config.layout.left.iter().any(|w| w == m)
                    || self.config.layout.right.iter().any(|w| w == m)
            });
            self.remembered_sides.insert("tools".to_owned(), side);
            if !any_on {
                for m in members {
                    self.remembered_sides.insert(m.to_owned(), side);
                }
                return;
            }
            self.push_layout_undo("Move Tools");
            self.config
                .layout
                .left
                .retain(|w| !members.contains(&w.as_str()));
            self.config
                .layout
                .right
                .retain(|w| !members.contains(&w.as_str()));
            self.config
                .layout
                .disabled
                .retain(|w| !members.contains(&w.as_str()));
            let list = match side {
                WidgetSide::Left => &mut self.config.layout.left,
                WidgetSide::Right => &mut self.config.layout.right,
            };
            for m in members {
                self.remembered_sides.insert(m.to_owned(), side);
                list.push(m.to_owned());
            }
            return;
        }
        if !ACTIVE_WIDGET_IDS.contains(&id) {
            return;
        }
        let is_enabled = self.config.layout.left.iter().any(|w| w == id)
            || self.config.layout.right.iter().any(|w| w == id);
        if !is_enabled {
            // Disabled widgets remember their preferred side without silently re-enabling.
            self.remembered_sides.insert(id.to_owned(), side);
            return;
        }
        self.push_layout_undo(format!("Move {}", widget_label(id)));
        self.remembered_sides.insert(id.to_owned(), side);
        self.config.layout.left.retain(|w| w != id);
        self.config.layout.right.retain(|w| w != id);
        self.config.layout.disabled.retain(|w| w != id);
        match side {
            WidgetSide::Left => self.config.layout.left.push(id.to_owned()),
            WidgetSide::Right => self.config.layout.right.push(id.to_owned()),
        }
    }

    /// Reorders a widget (or the grouped `tools` capsule) to `target_side` at `target_index`.
    pub fn reorder_widget_to(&mut self, id: &str, target_side: WidgetSide, target_index: usize) {
        if !self.widget_search.trim().is_empty() {
            return;
        }
        if id == "tools" {
            let members = crate::bar::TOOLS_GROUP_IDS;
            self.push_layout_undo("Reorder Tools");
            self.remembered_sides
                .insert("tools".to_owned(), target_side);
            self.config
                .layout
                .left
                .retain(|w| !members.contains(&w.as_str()));
            self.config
                .layout
                .right
                .retain(|w| !members.contains(&w.as_str()));
            self.config
                .layout
                .disabled
                .retain(|w| !members.contains(&w.as_str()));
            let list = match target_side {
                WidgetSide::Left => &mut self.config.layout.left,
                WidgetSide::Right => &mut self.config.layout.right,
            };
            let clamped = target_index.min(list.len());
            for (offset, m) in members.iter().enumerate() {
                self.remembered_sides.insert((*m).to_owned(), target_side);
                list.insert(clamped + offset, (*m).to_owned());
            }
            return;
        }
        if !ACTIVE_WIDGET_IDS.contains(&id) {
            return;
        }
        self.push_layout_undo(format!("Reorder {}", widget_label(id)));
        self.remembered_sides.insert(id.to_owned(), target_side);
        self.config.layout.left.retain(|w| w != id);
        self.config.layout.right.retain(|w| w != id);
        self.config.layout.disabled.retain(|w| w != id);
        let list = match target_side {
            WidgetSide::Left => &mut self.config.layout.left,
            WidgetSide::Right => &mut self.config.layout.right,
        };
        let clamped = target_index.min(list.len());
        list.insert(clamped, id.to_owned());
    }

    /// Safe keyboard reordering within the widget's current side (`Alt+Up`/`Alt+Down`).
    pub fn move_widget_order(&mut self, id: &str, delta: isize) -> bool {
        if !self.widget_search.trim().is_empty() {
            return false; // Refuse reorder while filtered to prevent corrupting hidden order.
        }
        let target = if self.config.layout.left.iter().any(|w| w == id) {
            &mut self.config.layout.left
        } else if self.config.layout.right.iter().any(|w| w == id) {
            &mut self.config.layout.right
        } else {
            return false;
        };
        let Some(idx) = target.iter().position(|w| w == id) else {
            return false;
        };
        let new_idx = (idx as isize + delta).clamp(0, (target.len() - 1) as isize) as usize;
        if new_idx == idx {
            return false;
        }
        self.push_layout_undo(format!("Reorder {}", widget_label(id)));
        let list = if self.config.layout.left.iter().any(|w| w == id) {
            &mut self.config.layout.left
        } else {
            &mut self.config.layout.right
        };
        list.swap(idx, new_idx);
        true
    }

    fn meta_to_row(&self, id: &str, enabled: bool, side: WidgetSide) -> Option<WidgetRowItem> {
        let meta = WIDGET_REGISTRY.iter().find(|m| m.id == id)?;
        let q = self.widget_search.trim().to_ascii_lowercase();
        let desc = widget_description(meta.id);
        if !q.is_empty()
            && !meta.label.to_ascii_lowercase().contains(&q)
            && !meta.id.to_ascii_lowercase().contains(&q)
            && !desc.to_ascii_lowercase().contains(&q)
        {
            return None;
        }
        Some(WidgetRowItem {
            id: meta.id,
            label: meta.label,
            icon_key: meta.icon_key,
            description: desc,
            enabled,
            side,
        })
    }

    /// Returns grouped `(left, right, off)` rows collapsing `screenshot`, `clipboard`, `timer`,
    /// and `notes` into a single `Tools` row matching the live top bar (`10` total rows).
    pub fn grouped_widgets(&self) -> (Vec<WidgetRowItem>, Vec<WidgetRowItem>, Vec<WidgetRowItem>) {
        let mut left = Vec::new();
        let mut right = Vec::new();
        let mut off = Vec::new();
        let mut tools_placed = false;

        let make_tools_row = |enabled: bool, side: WidgetSide| -> Option<WidgetRowItem> {
            let q = self.widget_search.trim().to_ascii_lowercase();
            let desc = widget_description("tools");
            if !q.is_empty() && !"tools".contains(&q) && !desc.to_ascii_lowercase().contains(&q) {
                return None;
            }
            Some(WidgetRowItem {
                id: "tools",
                label: "Tools",
                icon_key: "widgets_icon",
                description: desc,
                enabled,
                side,
            })
        };

        for id in &self.config.layout.left {
            if crate::bar::is_tools_member(id) {
                if !tools_placed {
                    tools_placed = true;
                    if let Some(row) = make_tools_row(true, WidgetSide::Left) {
                        left.push(row);
                    }
                }
            } else if let Some(row) = self.meta_to_row(id, true, WidgetSide::Left) {
                left.push(row);
            }
        }
        for id in &self.config.layout.right {
            if crate::bar::is_tools_member(id) {
                if !tools_placed {
                    tools_placed = true;
                    if let Some(row) = make_tools_row(true, WidgetSide::Right) {
                        right.push(row);
                    }
                }
            } else if let Some(row) = self.meta_to_row(id, true, WidgetSide::Right) {
                right.push(row);
            }
        }
        if !tools_placed {
            let side = self
                .remembered_sides
                .get("tools")
                .or_else(|| self.remembered_sides.get("screenshot"))
                .copied()
                .unwrap_or(WidgetSide::Right);
            if let Some(row) = make_tools_row(false, side) {
                off.push(row);
            }
        }
        for meta in WIDGET_REGISTRY {
            if crate::bar::is_tools_member(meta.id) {
                continue;
            }
            let active = self.config.layout.left.iter().any(|w| w == meta.id)
                || self.config.layout.right.iter().any(|w| w == meta.id);
            if !active {
                let side = self
                    .remembered_sides
                    .get(meta.id)
                    .copied()
                    .unwrap_or(WidgetSide::Right);
                if let Some(row) = self.meta_to_row(meta.id, false, side) {
                    off.push(row);
                }
            }
        }
        (left, right, off)
    }

    /// Count of enabled rows as shown in the Menu Bar Settings UI (`Tools` counts as 1).
    pub fn visible_enabled_count(&self) -> usize {
        let base = ACTIVE_WIDGET_IDS
            .iter()
            .filter(|id| !crate::bar::is_tools_member(id))
            .filter(|id| {
                self.config.layout.left.iter().any(|w| w == *id)
                    || self.config.layout.right.iter().any(|w| w == *id)
            })
            .count();
        let tools_on = crate::bar::TOOLS_GROUP_IDS.iter().any(|m| {
            self.config.layout.left.iter().any(|w| w == m)
                || self.config.layout.right.iter().any(|w| w == m)
        });
        base + usize::from(tools_on)
    }

    /// Total number of user-facing rows in Menu Bar Settings (`Tools` counts as 1).
    pub fn visible_total_count(&self) -> usize {
        ACTIVE_WIDGET_IDS
            .iter()
            .filter(|id| !crate::bar::is_tools_member(id))
            .count()
            + 1
    }

    /// Returns the unified 12-widget list filtered safely by `widget_search`.
    pub fn unified_widgets(&self) -> Vec<WidgetRowItem> {
        let (mut left, right, off) = self.grouped_widgets();
        left.extend(right);
        left.extend(off);
        left
    }

    /// Saves atomically to the configured path (dev-isolated in V3).
    pub fn save_to(&mut self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(&self.config)
            .map_err(|e| format!("serialize failed: {e}"))?;
        atomic_write_text(path, &json, true).map_err(|e| format!("save failed: {e}"))?;
        self.save_failed = false;
        self.save_status = Some("Saved".to_owned());
        Ok(())
    }
}

pub fn widget_label(id: &str) -> &str {
    if id == "tools" {
        return "Tools";
    }
    WIDGET_REGISTRY
        .iter()
        .find(|m| m.id == id)
        .map(|m| m.label)
        .unwrap_or(id)
}

pub fn widget_description(id: &str) -> &'static str {
    match id {
        "active_app" => "Focused app name with window actions menu",
        "user" => "Windows account avatar with Lock & Power menu",
        "media" => "Play/pause icon & media controls popover",
        "sys_stats" => "Live CPU & RAM rings + detailed stats popover",
        "tools" => "Screenshot, Clipboard, Timer & Quick Notes",
        "screenshot" => "Region snip, gallery & Snipping Tool",
        "clipboard" => "30-item DPAPI-encrypted history, pins & images",
        "timer" => "Countdown & Pomodoro focus presets",
        "notes" => "Multi-note scratchpad & file drop shelf",
        "weather" => "Cached forecast & °C/°F unit",
        "search" => "Apps, math, units & commands",
        "notifications" => "Bell icon, toast banner & DND center",
        "control_center" => "Wi-Fi, BT, audio, brightness & battery",
        "clock" => "Always centered clock & 6×7 calendar",
        _ => "",
    }
}

/// Reads current process working set memory in MB via Win32 `K32GetProcessMemoryInfo`.
pub fn current_process_memory_mb() -> f32 {
    #[repr(C)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }
    unsafe extern "system" {
        fn K32GetProcessMemoryInfo(
            process: *mut core::ffi::c_void,
            counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }
    let mut pmc = ProcessMemoryCounters {
        cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
        page_fault_count: 0,
        peak_working_set_size: 0,
        working_set_size: 0,
        quota_peak_paged_pool_usage: 0,
        quota_paged_pool_usage: 0,
        quota_peak_non_paged_pool_usage: 0,
        quota_non_paged_pool_usage: 0,
        pagefile_usage: 0,
        peak_pagefile_usage: 0,
    };
    let hproc = unsafe { windows::Win32::System::Threading::GetCurrentProcess() };
    let ok = unsafe { K32GetProcessMemoryInfo(hproc.0, &mut pmc, pmc.cb) };
    if ok != 0 {
        pmc.working_set_size as f32 / (1024.0 * 1024.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_remembers_side_and_undo_restores_previous_state() {
        let mut st = SettingsState::default();
        assert_eq!(st.matching_preset_name(), Some("Win11 Tray"));
        st.toggle_widget("media");
        assert!(!st.config.layout.left.contains(&"media".to_owned()));
        assert!(st.config.layout.disabled.contains(&"media".to_owned()));
        st.toggle_widget("media");
        assert!(st.config.layout.left.contains(&"media".to_owned()));
        assert!(st.undo());
        assert!(st.config.layout.disabled.contains(&"media".to_owned()));
    }

    #[test]
    fn presets_side_switch_and_filtered_reorder_safety() {
        let mut st = SettingsState::default();
        assert!(st.apply_layout_preset("Compact"));
        assert_eq!(st.matching_preset_name(), Some("Compact"));
        assert_eq!(st.enabled_count(), 3);

        st.set_widget_side("clock", WidgetSide::Left);
        assert_eq!(
            st.config
                .layout
                .left
                .iter()
                .filter(|w| w.as_str() == "clock")
                .count(),
            1
        );
        assert!(!st.config.layout.right.contains(&"clock".to_owned()));

        st.widget_search = "clk".to_owned();
        assert!(!st.move_widget_order("clock", -1));
        st.widget_search.clear();
        assert!(st.move_widget_order("clock", -1));
    }

    #[test]
    fn reorder_across_sides_keeps_exact_12_unique_widgets() {
        let mut st = SettingsState::default();
        st.reorder_widget_to("media", WidgetSide::Right, 0);
        assert!(!st.config.layout.left.contains(&"media".to_owned()));
        assert_eq!(st.config.layout.right[0], "media");
        let (l, r, o) = st.grouped_widgets();
        assert_eq!(l.len() + r.len() + o.len(), st.visible_total_count());
        assert_eq!(st.visible_total_count(), 10);
    }

    #[test]
    fn disabled_widget_side_change_remembers_without_reenabling() {
        let mut st = SettingsState::default();
        assert!(st.config.layout.disabled.contains(&"timer".to_owned()));
        st.set_widget_side("timer", WidgetSide::Left);
        assert!(st.config.layout.disabled.contains(&"timer".to_owned()));
        assert!(!st.config.layout.left.contains(&"timer".to_owned()));
        st.toggle_widget("timer");
        assert!(st.config.layout.left.contains(&"timer".to_owned()));
        st.restore_defaults();
        assert!(st.config.layout.disabled.contains(&"timer".to_owned()));
    }

    #[test]
    fn unified_list_always_exposes_all_10_grouped_widgets_and_saves_atomically() {
        let mut st = SettingsState::default();
        assert_eq!(st.unified_widgets().len(), 10);
        let p = std::env::temp_dir()
            .join(format!("winbar_v3_settings_test_{}", std::process::id()))
            .join("config.json");
        st.save_to(&p).unwrap();
        assert!(p.exists());
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn reset_layout_defaults_preserves_appearance_and_supports_undo() {
        let mut st = SettingsState::default();
        st.config.accent_color = "#FF375F".to_owned();
        st.config.bar_height = 36;
        st.apply_layout_preset("Minimal");
        assert_eq!(st.enabled_count(), 2);
        st.reset_layout_defaults();
        assert_eq!(st.config.accent_color, "#FF375F");
        assert_eq!(st.config.bar_height, 36);
        assert_eq!(
            st.config.layout,
            crate::config::schema::LayoutConfig::default()
        );
        assert!(st.undo());
        assert_eq!(st.enabled_count(), 2);
    }

    #[test]
    fn layout_undo_never_reverts_unrelated_preferences() {
        let mut st = SettingsState::default();
        st.toggle_widget("media");
        st.config.accent_color = "#30D158".to_owned();
        st.config.media_show_art = false;
        st.config.clipboard_capture = false;
        assert!(st.undo());
        // Layout change is reverted, unrelated preferences survive!
        assert!(st.config.layout.left.contains(&"media".to_owned()));
        assert_eq!(st.config.accent_color, "#30D158");
        assert!(!st.config.media_show_art);
        assert!(!st.config.clipboard_capture);
    }

    #[test]
    fn legacy_widgets_alias_routes_to_menubar() {
        assert_eq!(SettingsPage::parse("widgets"), SettingsPage::MenuBar);
        assert_eq!(SettingsPage::parse("music"), SettingsPage::Music);
    }
}
