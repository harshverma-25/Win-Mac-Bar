//! Standalone resizable native WinBar V3 Settings window (`980 × 700` DIP, `224 DIP` sidebar).
//!
//! Launches directly from the unified `BarWindow` (tray, Control Center gear, User/Active App
//! popups, Spotlight) or standalone `--open-settings <page>`. Persists atomically to
//! `<data_dir>/config.json` and notifies the live bar via `WM_APP_SETTINGS_CHANGED`.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetClientRect,
    GetMessageW, GetWindowLongPtrW, IDC_ARROW, LoadCursorW, MINMAXINFO, MSG, PostMessageW,
    PostQuitMessage, RegisterClassExW, SW_RESTORE, SW_SHOW, SetForegroundWindow, SetTimer,
    SetWindowLongPtrW, ShowWindow, TranslateMessage, WM_APP, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCDESTROY, WM_SETTINGCHANGE, WM_SIZE, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_OVERLAPPEDWINDOW,
};
use windows::core::{HSTRING, PCWSTR};

use crate::config::schema::{ConfigThemeMode, WinBarConfig};
use crate::config::storage::atomic_write_text;
use crate::error::{Result, WinBarError};
use crate::render::anim::MotionMode;
use crate::render::compositor::CompositionHost;
use crate::render::device::GpuDevice;
use crate::render::glass::system_transparency_enabled;
use crate::render::text::TextRenderer;
use crate::services::theme_probe;
use crate::settings::render::{
    SettingsAction, SettingsHit, SliderId, WidgetDropTarget, draw_settings_window,
};
use crate::settings::{
    DragState, SearchFocus, SettingsPage, SettingsState, WidgetSide, current_process_memory_mb,
};
use crate::theme::tokens::{
    SemanticTokens, ThemeMode, ThemePresetId, build_tokens, parse_hex_rgb, read_system_accent,
    system_high_contrast,
};
use crate::theme::{SETTINGS_HEIGHT, SETTINGS_MIN_HEIGHT, SETTINGS_MIN_WIDTH, SETTINGS_WIDTH};
use crate::ui::Rect;
use crate::window::monitors::{enumerate_monitors, select_target_monitor};

const SETTINGS_CLASS: &str = "WinBarV3SettingsWindow";
const TIMER_SMOKE_CLOSE: usize = 61;
const TIMER_SAVE_DEBOUNCE: usize = 62;
const VK_ESCAPE: usize = 0x1B;
const VK_BACK: usize = 0x08;
const VK_TAB: usize = 0x09;
const VK_RETURN: usize = 0x0D;
const VK_SPACE: usize = 0x20;
const VK_LEFT: usize = 0x25;
const VK_UP: usize = 0x26;
const VK_RIGHT: usize = 0x27;
const VK_DOWN: usize = 0x28;
const VK_SHIFT: i32 = 0x10;
const WM_CAPTURECHANGED: u32 = 0x0215;

/// Posted to the owning `BarWindow` after any config change has been saved.
pub const WM_APP_SETTINGS_CHANGED: u32 = WM_APP + 120;
/// Posted to the owning `BarWindow` when the Settings window closes.
pub const WM_APP_SETTINGS_CLOSED: u32 = WM_APP + 121;
/// Posted to the Settings window when the async WinHTTP GitHub Releases check completes.
const WM_APP_UPDATE_CHECK_DONE: u32 = WM_APP + 122;

/// Events emitted by background check/download threads back to the Settings window.
pub(super) enum SettingsUpdateEvent {
    Check(crate::updater::http::UpdateCheckOutcome),
    Progress(f32),
    InstallDone(String),
    InstallError(String),
}

pub struct SettingsHostState {
    gpu: GpuDevice,
    text: TextRenderer,
    host: CompositionHost,
    state: SettingsState,
    data_dir: PathBuf,
    window_hwnd: HWND,
    notify_hwnd: Option<HWND>,
    quit_on_destroy: bool,
    dpi: u32,
    lw: f32,
    lh: f32,
    dark_mode: bool,
    transparency_on: bool,
    hovered_action: Option<SettingsAction>,
    focused_action: Option<SettingsAction>,
    hits: Vec<SettingsHit>,
    drop_targets: Vec<WidgetDropTarget>,
    dragging_slider: Option<(SliderId, Rect)>,
    config_dirty: bool,
    update_rx: std::sync::mpsc::Receiver<SettingsUpdateEvent>,
    update_tx: std::sync::mpsc::Sender<SettingsUpdateEvent>,
    update_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    update_checking: bool,
}

pub(super) fn open_path_shell(path: &Path) {
    let target = HSTRING::from(path.to_string_lossy().as_ref());
    let verb = HSTRING::from("open");
    unsafe {
        let _ = ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            None,
            None,
            SW_SHOW,
        );
    }
}

pub(super) fn format_monitor_options(monitors: &[(String, bool)]) -> Vec<(String, String)> {
    let mut out = vec![("primary".to_owned(), "Main screen".to_owned())];
    let mut extra_idx = 2usize;
    for (name, is_primary) in monitors {
        if *is_primary {
            continue;
        }
        out.push((name.clone(), format!("Screen {extra_idx}")));
        extra_idx += 1;
    }
    out
}

pub(super) fn build_monitor_options() -> Vec<(String, String)> {
    let raw: Vec<(String, bool)> = enumerate_monitors()
        .into_iter()
        .map(|m| (m.name, m.primary))
        .collect();
    format_monitor_options(&raw)
}

/// Opens (or brings to front) the standalone `980×700` DIP Settings window owned by the live bar.
#[allow(clippy::too_many_arguments)]
pub fn open_live_settings_window(
    existing: Option<HWND>,
    notify_hwnd: Option<HWND>,
    initial_page: SettingsPage,
    data_dir: &Path,
    config: WinBarConfig,
    initial_dpi: u32,
    dark_mode: bool,
    transparency_on: bool,
    quit_on_destroy: bool,
    smoke_close_ms: Option<u32>,
) -> Result<HWND> {
    if let Some(hwnd) = existing {
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsHostState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                st.state.set_page(initial_page);
                st.state.config = config;
                st.state.launch_at_login = actions::is_launch_at_login_enabled();
                st.state.monitors = build_monitor_options();
                st.state.backup_exists = data_dir.join("config.json.bak").exists();
                let _ = st.render();
            }
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
        return Ok(hwnd);
    }

    let monitors = enumerate_monitors();
    let target = select_target_monitor(&monitors, "primary").ok_or(WinBarError::Window {
        operation: "select_target_monitor(Settings)",
        win_error: 0,
    })?;
    let dpi = target.dpi.max(initial_dpi).max(96);
    let scale = dpi as f32 / 96.0;
    let w_px = (SETTINGS_WIDTH * scale).round().max(1.0) as i32;
    let h_px = (SETTINGS_HEIGHT * scale).round().max(1.0) as i32;
    let x_px = target.work_area.left
        + ((target.work_area.right - target.work_area.left - w_px) / 2).max(0);
    let y_px =
        target.work_area.top + ((target.work_area.bottom - target.work_area.top - h_px) / 2).max(0);

    let hmod = unsafe { GetModuleHandleW(None) }.map_err(|err| WinBarError::Window {
        operation: "GetModuleHandleW(Settings)",
        win_error: err.code().0 as u32,
    })?;
    let cls = HSTRING::from(SETTINGS_CLASS);
    let title = HSTRING::from("Infinity Bar Settings");
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let app_icon = unsafe {
        windows::Win32::UI::WindowsAndMessaging::LoadIconW(
            Some(HINSTANCE(hmod.0)),
            PCWSTR(std::ptr::without_provenance::<u16>(1)),
        )
        .ok()
    }
    .unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(settings_wnd_proc),
        hInstance: HINSTANCE(hmod.0),
        hIcon: app_icon,
        hIconSm: app_icon,
        hCursor: cursor,
        lpszClassName: PCWSTR(cls.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassExW(&wc);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP,
            &cls,
            &title,
            WS_OVERLAPPEDWINDOW,
            x_px,
            y_px,
            w_px,
            h_px,
            None,
            None,
            Some(HINSTANCE(hmod.0)),
            None,
        )
    }
    .map_err(|err| WinBarError::Window {
        operation: "CreateWindowExW(Settings)",
        win_error: err.code().0 as u32,
    })?;

    unsafe {
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&round as *const _) as *const _,
            std::mem::size_of_val(&round) as u32,
        );
        // DWMWA_USE_IMMERSIVE_DARK_MODE == 20: match Win32 non-client titlebar to theme.
        let dark_val: i32 = i32::from(dark_mode);
        let _ = DwmSetWindowAttribute(
            hwnd,
            windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(20),
            (&dark_val as *const _) as *const _,
            std::mem::size_of_val(&dark_val) as u32,
        );
    }

    let mut rc = windows::Win32::Foundation::RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    let cw_px = (rc.right - rc.left).max(1) as u32;
    let ch_px = (rc.bottom - rc.top).max(1) as u32;
    let gpu = GpuDevice::create()?;
    let text = TextRenderer::new(gpu.dwrite_factory.clone());
    // Enable real Composition `HostBackdropBrush` so Settings mirrors v4's live liquid glass.
    let host = CompositionHost::new_with_options(hwnd, &gpu, cw_px, ch_px, 12.0 * scale, true)?;

    let mut state = SettingsState::new(config);
    state.launch_at_login = actions::is_launch_at_login_enabled();
    state.set_page(initial_page);
    state.set_paths(data_dir);
    state.monitors = build_monitor_options();

    let (update_tx, update_rx) = std::sync::mpsc::channel();
    let mut st = Box::new(SettingsHostState {
        gpu,
        text,
        host,
        state,
        data_dir: data_dir.to_path_buf(),
        window_hwnd: hwnd,
        notify_hwnd,
        quit_on_destroy,
        dpi,
        lw: cw_px as f32 / scale,
        lh: ch_px as f32 / scale,
        dark_mode,
        transparency_on,
        hovered_action: None,
        focused_action: None,
        hits: Vec::new(),
        drop_targets: Vec::new(),
        dragging_slider: None,
        config_dirty: false,
        update_rx,
        update_tx,
        update_cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        update_checking: false,
    });
    let entrance_mode = match st.state.config.motion_mode {
        crate::config::schema::MotionPref::Expressive => MotionMode::Expressive,
        crate::config::schema::MotionPref::Crisp => MotionMode::Crisp,
        crate::config::schema::MotionPref::Reduced => MotionMode::Reduced,
    };
    st.render()?;
    st.host.play_entrance(entrance_mode)?;

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        if let Some(ms) = smoke_close_ms {
            let _ = SetTimer(Some(hwnd), TIMER_SMOKE_CLOSE, ms.max(10), None);
        }
    }
    Ok(hwnd)
}

/// Standalone preview runner kept for `--settings-preview` compatibility.
pub fn run_settings_preview(
    initial_page: SettingsPage,
    initial_dpi: u32,
    smoke_close_ms: Option<u32>,
) -> Result<i32> {
    let data_dir = crate::app::resolve_dev_data_dir();
    let cfg = crate::config::ConfigStore::load_from_dir(&data_dir)
        .config()
        .clone();
    let theme_snap = theme_probe::query_system_theme();
    let dark_mode = theme_snap.ok_ref().map(|t| t.system_dark).unwrap_or(true);
    let transparency_on = theme_snap
        .ok_ref()
        .map(|t| t.transparency_on)
        .unwrap_or_else(system_transparency_enabled);

    let _hwnd = open_live_settings_window(
        None,
        None,
        initial_page,
        &data_dir,
        cfg,
        initial_dpi,
        dark_mode,
        transparency_on,
        true,
        smoke_close_ms,
    )?;

    let mut msg = MSG::default();
    loop {
        let status = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if status.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(msg.wParam.0 as i32)
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut SettingsHostState;
    if !ptr.is_null() {
        let st = unsafe { &mut *ptr };
        let scale = st.dpi.max(96) as f32 / 96.0;
        match msg {
            0x0014 /* WM_ERASEBKGND */ => {
                return LRESULT(1);
            }
            WM_GETMINMAXINFO => {
                let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                info.ptMinTrackSize = POINT {
                    x: (SETTINGS_MIN_WIDTH * scale).round() as i32,
                    y: (SETTINGS_MIN_HEIGHT * scale).round() as i32,
                };
                return LRESULT(0);
            }
            WM_SIZE => {
                let w_px = (lparam.0 & 0xFFFF) as u16 as u32;
                let h_px = ((lparam.0 >> 16) & 0xFFFF) as u16 as u32;
                if w_px > 0 && h_px > 0 {
                    st.lw = w_px as f32 / scale;
                    st.lh = h_px as f32 / scale;
                    let _ = st.host.resize(w_px, h_px, 8.0 * scale);
                    let _ = st.render();
                }
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
                st.state.scroll_y =
                    (st.state.scroll_y - delta * 48.0).clamp(0.0, st.state.max_scroll_y);
                let _ = st.render();
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
                if let Some((sid, rect)) = st.dragging_slider {
                    let ratio = ((x - (rect.x + 8.0)) / (rect.w - 16.0).max(1.0)).clamp(0.0, 1.0);
                    if st.apply_slider_ratio(sid, ratio) {
                        unsafe {
                            let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(
                                Some(hwnd),
                                TIMER_SAVE_DEBOUNCE,
                                180,
                                None,
                            );
                        }
                        let _ = st.render();
                    }
                    return LRESULT(0);
                }
                if let Some(drag) = st.state.drag.as_mut() {
                    drag.curr_y = y;
                    if let Some(best) = st.drop_targets.iter().min_by(|a, b| {
                        (a.line_y - y)
                            .abs()
                            .partial_cmp(&(b.line_y - y).abs())
                            .unwrap_or(std::cmp::Ordering::Equal)
                    }) {
                        drag.target_side = best.side;
                        drag.target_index = best.index;
                    }
                    let _ = st.render();
                    return LRESULT(0);
                }
                let next_act = st
                    .hits
                    .iter()
                    .find(|h| h.rect.contains(x, y))
                    .map(|h| h.action.clone());
                if next_act != st.hovered_action {
                    st.hovered_action = next_act;
                    let _ = st.render();
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as f32 / scale;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale;
                let hit = st.hits.iter().find(|h| h.rect.contains(x, y)).cloned();
                if let Some(hit) = hit {
                    st.dispatch(hit.action, x, y, hwnd);
                } else {
                    st.state.search_focus = SearchFocus::None;
                    let _ = st.render();
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                if st.dragging_slider.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    st.flush_debounced_save(hwnd);
                    return LRESULT(0);
                }
                if let Some(drag) = st.state.drag.take() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    st.state
                        .reorder_widget_to(drag.id, drag.target_side, drag.target_index);
                    st.persist_and_notify();
                    let _ = st.render();
                    return LRESULT(0);
                }
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                let mut changed = false;
                if st.dragging_slider.take().is_some() {
                    st.flush_debounced_save(hwnd);
                    changed = true;
                }
                if st.state.drag.take().is_some() {
                    changed = true;
                }
                if changed {
                    let _ = st.render();
                }
                return LRESULT(0);
            }
            WM_CHAR => {
                let ch_u = wparam.0 as u32;
                if let Some(ch) = char::from_u32(ch_u) {
                    if st.state.search_focus == SearchFocus::ProfileName {
                        let changed = if ch_u == VK_BACK as u32 {
                            st.state.config.user_display_name.pop().is_some()
                        } else if !ch.is_control()
                            && st.state.config.user_display_name.chars().count() < 28
                        {
                            st.state.config.user_display_name.push(ch);
                            true
                        } else {
                            false
                        };
                        if changed {
                            st.persist_and_notify();
                            let _ = st.render();
                        }
                        return LRESULT(0);
                    }
                    let target = match st.state.search_focus {
                        SearchFocus::Sidebar => Some(&mut st.state.nav_search),
                        SearchFocus::Widgets => Some(&mut st.state.widget_search),
                        _ => None,
                    };
                    if let Some(buf) = target {
                        if ch_u == VK_BACK as u32 {
                            buf.pop();
                            let _ = st.render();
                            return LRESULT(0);
                        } else if !ch.is_control() {
                            buf.push(ch);
                            let _ = st.render();
                            return LRESULT(0);
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_SYSKEYDOWN => {
                if let Some(sel) = st.state.selected_widget {
                    let moved = match wparam.0 {
                        VK_UP => st.state.move_widget_order(sel, -1),
                        VK_DOWN => st.state.move_widget_order(sel, 1),
                        _ => false,
                    };
                    if moved {
                        st.persist_and_notify();
                        let _ = st.render();
                        return LRESULT(0);
                    }
                }
            }
            WM_KEYDOWN if wparam.0 == VK_TAB => {
                st.state.search_focus = SearchFocus::None;
                if !st.hits.is_empty() {
                    let shift =
                        unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(VK_SHIFT) }
                            < 0;
                    let len = st.hits.len();
                    let cur = st
                        .focused_action
                        .as_ref()
                        .and_then(|fa| st.hits.iter().position(|h| &h.action == fa));
                    let next = match (cur, shift) {
                        (None, false) => 0,
                        (None, true) => len - 1,
                        (Some(i), false) => (i + 1) % len,
                        (Some(i), true) => (i + len - 1) % len,
                    };
                    st.focused_action = Some(st.hits[next].action.clone());
                    let _ = st.render();
                }
                return LRESULT(0);
            }
            WM_KEYDOWN if (wparam.0 == VK_RETURN || wparam.0 == VK_SPACE)
                && st.state.search_focus == SearchFocus::None =>
            {
                if let Some(fa) = st.focused_action.clone()
                    && let Some(hit) = st.hits.iter().find(|h| h.action == fa).cloned()
                {
                    let cx = hit.rect.x + hit.rect.w * 0.5;
                    let cy = hit.rect.y + hit.rect.h * 0.5;
                    st.dispatch(fa, cx, cy, hwnd);
                    return LRESULT(0);
                }
            }
            WM_KEYDOWN if (wparam.0 == VK_LEFT || wparam.0 == VK_RIGHT)
                && st.state.search_focus == SearchFocus::None =>
            {
                if let Some(SettingsAction::Slider(sid)) = st.focused_action {
                    let (lo, hi) = sid.bounds();
                    let step = 1.0 / (hi - lo).max(1) as f32;
                    let cur = st.current_slider_ratio(sid);
                    let delta = if wparam.0 == VK_RIGHT { step } else { -step };
                    if st.apply_slider_ratio(sid, (cur + delta).clamp(0.0, 1.0)) {
                        st.persist_and_notify();
                        let _ = st.render();
                    }
                    return LRESULT(0);
                }
            }
            WM_KEYDOWN if wparam.0 == VK_ESCAPE => {
                if st.state.search_focus != SearchFocus::None {
                    match st.state.search_focus {
                        SearchFocus::Sidebar => st.state.nav_search.clear(),
                        SearchFocus::Widgets => st.state.widget_search.clear(),
                        SearchFocus::ProfileName => {
                            st.state.config.user_display_name.clear();
                            st.persist_and_notify();
                        }
                        SearchFocus::None => {}
                    }
                    st.state.search_focus = SearchFocus::None;
                    let _ = st.render();
                } else if st.focused_action.take().is_some() {
                    let _ = st.render();
                } else {
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                }
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                let new_dpi = (wparam.0 & 0xFFFF) as u32;
                if new_dpi >= 96 {
                    st.dpi = new_dpi;
                }
                if lparam.0 != 0 {
                    let suggested =
                        unsafe { &*(lparam.0 as *const windows::Win32::Foundation::RECT) };
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
                            hwnd,
                            None,
                            suggested.left,
                            suggested.top,
                            suggested.right - suggested.left,
                            suggested.bottom - suggested.top,
                            windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER
                                | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
                        );
                    }
                }
                let new_scale = st.dpi.max(96) as f32 / 96.0;
                let mut rc = windows::Win32::Foundation::RECT::default();
                unsafe {
                    let _ = GetClientRect(hwnd, &mut rc);
                }
                let cw_px = (rc.right - rc.left).max(1) as u32;
                let ch_px = (rc.bottom - rc.top).max(1) as u32;
                st.lw = cw_px as f32 / new_scale;
                st.lh = ch_px as f32 / new_scale;
                let _ = st.host.resize(cw_px, ch_px, 8.0 * new_scale);
                if let Some(t) = theme_probe::query_system_theme().ok_ref() {
                    st.dark_mode = t.system_dark;
                    st.transparency_on = t.transparency_on;
                }
                let _ = st.render();
                return LRESULT(0);
            }
            WM_SETTINGCHANGE => {
                if let Some(t) = theme_probe::query_system_theme().ok_ref() {
                    st.dark_mode = t.system_dark;
                    st.transparency_on = t.transparency_on;
                }
                let _ = st.render();
                return LRESULT(0);
            }
            WM_APP_UPDATE_CHECK_DONE => {
                while let Ok(ev) = st.update_rx.try_recv() {
                    match ev {
                        SettingsUpdateEvent::Check(out) => {
                            st.update_checking = false;
                            match out {
                                crate::updater::http::UpdateCheckOutcome::UpToDate {
                                    latest_tag,
                                    ..
                                } => {
                                    st.state.update_available_tag = None;
                                    st.state.update_available_url = None;
                                    st.state.update_status =
                                        Some(format!("You're up to date (latest: {latest_tag})."));
                                    let state_path = st.data_dir.join("update_state.json");
                                    let mut u_state =
                                        crate::updater::UpdateCheckState::load(&state_path);
                                    u_state.last_check = std::time::SystemTime::now()
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .map(|d| d.as_secs_f64())
                                        .unwrap_or(0.0);
                                    let _ = u_state.save(&state_path);
                                }
                                crate::updater::http::UpdateCheckOutcome::Available {
                                    latest_tag,
                                    asset_url,
                                    asset_size,
                                    asset_sha256,
                                    notes,
                                    verified_sig,
                                    ..
                                } => {
                                    let state_path = st.data_dir.join("update_state.json");
                                    let mut u_state =
                                        crate::updater::UpdateCheckState::load(&state_path);
                                    if !u_state.should_show_tag(&latest_tag) {
                                        st.state.update_available_tag = None;
                                        st.state.update_status = Some(format!(
                                            "Update {latest_tag} is currently skipped."
                                        ));
                                    } else {
                                        st.state.update_available_tag = Some(latest_tag.clone());
                                        st.state.update_available_url = asset_url;
                                        st.state.update_available_size = asset_size;
                                        st.state.update_available_sha256 = asset_sha256;
                                        st.state.update_available_notes = notes;
                                        st.state.update_available_verified = verified_sig;
                                        st.state.update_status = Some(if verified_sig {
                                            format!(
                                                "Update {latest_tag} available (ECDSA P-256 verified)."
                                            )
                                        } else {
                                            format!(
                                                "Update {latest_tag} available on GitHub Releases."
                                            )
                                        });
                                    }
                                    u_state.last_check = std::time::SystemTime::now()
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .map(|d| d.as_secs_f64())
                                        .unwrap_or(0.0);
                                    let _ = u_state.save(&state_path);
                                }
                                crate::updater::http::UpdateCheckOutcome::Error(err) => {
                                    st.state.update_status =
                                        Some(format!("Update check failed: {err}"));
                                }
                            }
                        }
                        SettingsUpdateEvent::Progress(p) => {
                            st.state.update_progress = Some(p);
                        }
                        SettingsUpdateEvent::InstallDone(msg) => {
                            st.state.update_downloading = false;
                            st.state.update_progress = None;
                            st.state.update_status = Some(msg);
                        }
                        SettingsUpdateEvent::InstallError(err) => {
                            st.state.update_downloading = false;
                            st.state.update_progress = None;
                            st.state.update_status = Some(format!("Update failed: {err}"));
                        }
                    }
                }
                let _ = st.render();
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_SAVE_DEBOUNCE => {
                st.flush_debounced_save(hwnd);
                return LRESULT(0);
            }
            WM_TIMER if wparam.0 == TIMER_SMOKE_CLOSE => {
                st.flush_debounced_save(hwnd);
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }
            WM_CLOSE => {
                st.flush_debounced_save(hwnd);
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return LRESULT(0);
            }
            WM_DESTROY => {
                st.update_cancel
                    .store(true, std::sync::atomic::Ordering::Release);
                st.flush_debounced_save(hwnd);
                if let Some(target) = st.notify_hwnd {
                    unsafe {
                        let _ = PostMessageW(
                            Some(target),
                            WM_APP_SETTINGS_CLOSED,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                if st.quit_on_destroy {
                    unsafe {
                        PostQuitMessage(0);
                    }
                }
                return LRESULT(0);
            }
            WM_NCDESTROY => {
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(ptr));
                }
                return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            }
            _ => {}
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

mod actions;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_monitor_options_deduplicates_primary() {
        let one = format_monitor_options(&[("\\\\.\\DISPLAY1".to_owned(), true)]);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0], ("primary".to_owned(), "Main screen".to_owned()));

        let two = format_monitor_options(&[
            ("\\\\.\\DISPLAY1".to_owned(), true),
            ("\\\\.\\DISPLAY2".to_owned(), false),
            ("\\\\.\\DISPLAY3".to_owned(), false),
        ]);
        assert_eq!(two.len(), 3);
        assert_eq!(
            two[1],
            ("\\\\.\\DISPLAY2".to_owned(), "Screen 2".to_owned())
        );
        assert_eq!(
            two[2],
            ("\\\\.\\DISPLAY3".to_owned(), "Screen 3".to_owned())
        );
    }
}
