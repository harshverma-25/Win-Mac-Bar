//! Real unified WinBar V3 Top Menu Bar (`BarWindow`) with strict V2 visual parity.
//!
//! Zero mock strings, zero hardcoded telemetry, zero preview-stub popups.
//! Driven entirely by `AppRuntime` (live Windows services + `WinBarConfig`).

use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use windows::Devices::Radios::RadioKind;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE, D2D1_ELLIPSE, D2D1_SWEEP_DIRECTION, ID2D1DeviceContext,
    ID2D1Factory1,
};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, FW_NORMAL, HBRUSH, HDC, HGDIOBJ, SetTextColor,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, HWND_TOPMOST, IDC_ARROW, IDC_HAND,
    IDC_IBEAM, LoadCursorW, MSG, PostMessageW, PostQuitMessage, RegisterClassExW, SW_SHOW,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SendMessageW, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TranslateMessage, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CLOSE,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE,
    WM_TIMER, WNDCLASSEXW, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};
use windows::core::{HSTRING, PCWSTR};
use windows_numerics::Vector2;

use crate::bar::geometry::{BarGeometry, compute_bar_geometry, place_popup_below};
use crate::bar::{find_widget, resolve_bar_groups};
use crate::config::schema::{BarStyle, MediaBarStyle};
use crate::control_center::render::{CcAction, CcHit, draw_control_center};
use crate::control_center::{
    CC_POPUP_H_DIP, CC_POPUP_W_DIP, ControlCenterPage, ControlCenterState,
};
use crate::error::{Result, WinBarError};
use crate::media::backend::{MediaBackendEvent, MediaFoundationPlayer, PlaybackBackend};
use crate::media::library::{filter_tracks, scan_configured_folders_cached};
use crate::media::render::{MediaAction, MediaHit, compute_media_popup_height, draw_media_popup};
use crate::media::smtc::{
    ExternalCommand, ExternalSession, command_external, open_music_folder, open_spotify_app,
    query_smtc_snapshot_for, read_smtc_thumbnail_bytes,
};
use crate::media::{
    LOCAL_PAGE_SIZE, MAX_AUTO_RETRIES, MAX_CONSECUTIVE_SKIPS, MEDIA_POPUP_W_DIP, MediaSnapshot,
    MediaTab, PREV_RESTART_SEC, RADIO_PREFETCH_THRESHOLD, RepeatMode, STALL_TIMEOUT_SEC,
    TrackSource, retry_delay_ms_for_attempt, retry_tier_for_preferred,
};
use crate::platform::com::ApartmentGuard;
use crate::popups::PopupManager;
use crate::render::anim::{resolve_motion_mode, system_animations_enabled};
use crate::render::compositor::CompositionHost;
use crate::render::device::GpuDevice;
use crate::render::glass::{GlassSurface, Rgba, system_transparency_enabled};
use crate::render::text::{TextRenderer, TextStyle};
use crate::runtime::{AppRuntime, WM_APP_RUNTIME_UPDATE};
use crate::services::ServiceOutcome;
use crate::services::audio::{
    AudioSessionEntry, AudioSnapshot, AudioWorker, AudioWorkerResult, list_audio_sessions,
};
use crate::services::radio::{
    BluetoothDeviceInfo, PairResult, RadioStateKind, RadioToggleResult, discover_bluetooth_devices,
    list_paired_bluetooth_devices, pair_bluetooth_device, query_bluetooth_radio_state,
    set_radio_state,
};
use crate::services::system_actions::{
    PowerAction, execute_power_action, get_dnd_state, get_night_light_state, launch_display_switch,
    open_windows_settings, set_dnd_state, set_keep_awake, toggle_night_light,
};
use crate::services::wifi::{
    WifiConnectResult, WifiConnectStatus, WifiNetworkEntry, connect_wifi_native,
    list_wifi_networks, request_wifi_scan,
};
use crate::settings::SettingsPage;
use crate::settings::host::{
    WM_APP_SETTINGS_CHANGED, WM_APP_SETTINGS_CLOSED, open_live_settings_window,
};
use crate::spotlight::render::{SpotlightHit, SpotlightHitKind, draw_spotlight};
use crate::spotlight::sources::{index_start_menu_apps, search_user_files};
use crate::spotlight::{
    SPOTLIGHT_H_DIP, SPOTLIGHT_W_DIP, SpotlightCommand, SpotlightKind, SpotlightResult,
    SpotlightState, copy_text_to_clipboard, default_file_search_roots, load_recent_launches,
    open_shell_target, record_recent_launch, reveal_in_explorer, search_sync,
};
use crate::theme::icons::draw_catalog_icon;
use crate::theme::tokens::{SemanticTokens, ThemeMode};
use crate::theme::{DEFAULT_FONT_FAMILY, FONT_BODY, FONT_CAPTION};
use crate::ui::Rect;
use crate::ui::controls::{as_brush, fill_rr, make_brush, stroke_rr};
use crate::widgets::active_app::ActiveAppState;
use crate::widgets::clipboard::ClipboardHistory;
use crate::widgets::clock::SimpleDate;
use crate::widgets::notes::NotesState;
use crate::widgets::render::{WidgetAction, WidgetHit, WidgetPreviewBundle, draw_widget_popup};
use crate::widgets::sys_stats::SysStatsState;
use crate::widgets::timer::TimerState;
use crate::widgets::user::UserState;
use crate::widgets::weather::{WeatherUnit, load_weather_cache};
use crate::window::appbar::AppBarReservation;
use crate::window::monitors::{enumerate_monitors, select_target_monitor};
use crate::window::tray::{TrayAction, TrayIconGuard, WM_TRAY_CALLBACK, show_tray_context_menu};

const BAR_CLASS: &str = "WinBarV3UnifiedTopBar";
const POPUP_CLASS: &str = "WinBarV3UnifiedPopup";
const TIMER_CLOCK: usize = 101;
const TIMER_SMOKE_CLOSE: usize = 102;
const TIMER_SPOT_DEBOUNCE: usize = 104;
const TIMER_MEDIA_SEARCH_DEBOUNCE: usize = 105;
const TIMER_MEDIA_VOLUME_SAVE: usize = 106;
const EDIT_SUBCLASS_ID: usize = 0x5742_0101;
const HOTKEY_SPOTLIGHT_ID: i32 = 9001;
const VK_ESCAPE: usize = 0x1B;
const VK_RETURN: usize = 0x0D;
const VK_TAB: usize = 0x09;
const VK_UP: usize = 0x26;
const VK_DOWN: usize = 0x28;
const VK_SPACE: u32 = 0x20;
const WM_COMMAND: u32 = 0x0111;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_SETFONT: u32 = 0x0030;
const WM_CTLCOLOREDIT: u32 = 0x0133;
const WM_HOTKEY: u32 = 0x0312;
const EN_CHANGE: u32 = 0x0300;
const ES_PASSWORD: u32 = 0x0020;
const ES_AUTOHSCROLL: u32 = 0x0080;
const EM_SETCUEBANNER: u32 = 0x1501;

const PROP_POPUP_DARK: &str = "WinBarPopupDark";
const PROP_POPUP_BRUSH: &str = "WinBarPopupBrush";

const WM_APP_CC_UPDATE: u32 = WM_APP + 102;
const WM_APP_POPUP_MOVE: u32 = WM_APP + 103;
const WM_APP_POPUP_DOWN: u32 = WM_APP + 104;
const WM_APP_POPUP_UP: u32 = WM_APP + 105;
const WM_APP_POPUP_KEY: u32 = WM_APP + 106;
const WM_APP_POPUP_DEACTIVATE: u32 = WM_APP + 107;
const WM_APP_MEDIA_UPDATE: u32 = WM_APP + 108;
const WM_APP_SPOTLIGHT_UPDATE: u32 = WM_APP + 109;
const WM_APP_SPOTLIGHT_QUERY: u32 = WM_APP + 110;
const WM_APP_WIDGET_UPDATE: u32 = WM_APP + 111;
const WM_APP_POPUP_CHAR: u32 = WM_APP + 112;
const WM_APP_POPUP_SETCURSOR: u32 = WM_APP + 113;
const WM_APP_SCREENSHOT_LANDED: u32 = WM_APP + 114;
const WM_APP_SCREENSHOT_SAVED: u32 = WM_APP + 115;
const WM_APP_POPUP_WHEEL: u32 = WM_APP + 116;
const WM_APP_WEATHER_UPDATE: u32 = WM_APP + 117;
const WM_APP_POPUP_DROPFILES: u32 = WM_APP + 118;
const WM_APP_BAR_UPDATE_EVENT: u32 = WM_APP + 130;
const WM_APP_POPUP_CAPTURE_LOST: u32 = WM_APP + 143;
const TIMER_POPUP_EXIT: usize = 117;
/// Unified single-frame animation scheduler timer (16 ms active, 80 ms ambient weather, stopped when idle).
const TIMER_ANIM_FRAME: usize = 118;

static REGISTER_POPUP_CLASS: std::sync::Once = std::sync::Once::new();

/// Async results delivered off-thread for widget popups (drives, notes, weather, notifications).
enum WidgetAsyncEvent {
    CaptureFinished(Option<crate::widgets::screenshot::CapturedRegion>),
    Gallery {
        generation: u64,
        items: Vec<crate::widgets::screenshot::RecentScreenshot>,
    },
    Shelf {
        generation: u64,
        state: crate::widgets::shelf::ShelfState,
    },
    Drives(Vec<crate::services::stats::DriveInfo>),
    Notes(NotesState),
    Weather(Option<crate::widgets::weather::WeatherCache>),
    WeatherFetched {
        result: Option<crate::widgets::weather::WeatherCache>,
        offline: bool,
    },
    WeatherCities {
        query: String,
        results: Vec<crate::widgets::weather::CitySuggestion>,
    },
    SpotRecents(Vec<SpotlightResult>),
}

/// Async results delivered off-thread for Spotlight app indexing & file search.
enum SpotlightAsyncEvent {
    Apps(Vec<(String, String)>),
    Files {
        token: u64,
        files: Vec<SpotlightResult>,
    },
}

/// Async results delivered off-thread for SMTC transport, local scans, art, radio & yt-dlp streaming.
enum MediaAsyncEvent {
    Snapshot(Instant, ServiceOutcome<MediaSnapshot>),
    LocalLibrary(Vec<crate::media::TrackInfo>),
    OnlineSearch {
        token: u64,
        query: String,
        outcome: ServiceOutcome<Vec<crate::media::TrackInfo>>,
    },
    SearchSuggestions {
        token: u64,
        items: Vec<String>,
    },
    OnlineStream {
        token: u64,
        play_gen: u64,
        tier: u8,
        track: crate::media::TrackInfo,
        resume_pos_sec: f64,
        proxy_failure: Option<crate::media::stream_proxy::StreamFailure>,
        loopback_route: Option<String>,
        outcome: ServiceOutcome<(
            crate::media::ytdlp_worker::ResolvedStream,
            windows::Media::Core::MediaSource,
        )>,
    },
    ThumbBytes {
        url: String,
        bytes: std::sync::Arc<[u8]>,
        ambient: Option<Rgba>,
        for_current_gen: Option<u64>,
    },
    SmtcThumb {
        key: String,
        bytes: std::sync::Arc<[u8]>,
        ambient: Option<Rgba>,
    },
    OutputDevice(String),
}

/// Async results delivered off-thread to the UI thread for Control Center.
enum CcAsyncEvent {
    WifiList {
        token: u64,
        nets: ServiceOutcome<Vec<WifiNetworkEntry>>,
    },
    WifiConnect {
        token: u64,
        result: WifiConnectResult,
        wifi_snap: ServiceOutcome<crate::services::wifi::WifiSnapshot>,
    },
    WifiToggle {
        token: u64,
        result: RadioToggleResult,
        wifi_snap: ServiceOutcome<crate::services::wifi::WifiSnapshot>,
    },
    BtStatus {
        token: u64,
        radio: ServiceOutcome<RadioStateKind>,
        paired: ServiceOutcome<Vec<BluetoothDeviceInfo>>,
    },
    BtNearby {
        token: u64,
        nearby: ServiceOutcome<Vec<BluetoothDeviceInfo>>,
    },
    BtToggle {
        token: u64,
        result: RadioToggleResult,
        paired: ServiceOutcome<Vec<BluetoothDeviceInfo>>,
    },
    BtPair {
        token: u64,
        name: String,
        result: PairResult,
        paired: ServiceOutcome<Vec<BluetoothDeviceInfo>>,
    },
    BtConnect {
        token: u64,
        id: String,
        result: crate::services::radio::BtConnectResult,
        paired: ServiceOutcome<Vec<BluetoothDeviceInfo>>,
    },
    AudioSessions {
        token: u64,
        sessions: ServiceOutcome<Vec<AudioSessionEntry>>,
        outputs: ServiceOutcome<Vec<crate::services::audio::AudioOutputDevice>>,
    },
    MasterAudio {
        snap: ServiceOutcome<AudioSnapshot>,
    },
    AppAudioError {
        message: String,
    },
}

/// Startup options for the unified WinBar V3 top bar.
#[derive(Debug, Clone, Default)]
pub struct WinBarOptions {
    pub bar_style_override: Option<BarStyle>,
    pub theme_mode_override: Option<String>,
    pub open_popup: Option<String>,
    pub open_settings: Option<String>,
    pub cc_page: Option<String>,
    pub disable_appbar: bool,
    pub disable_tray: bool,
    pub safe_mode: bool,
    pub smoke_close_ms: Option<u32>,
}

#[derive(Debug, Clone)]
struct BarHit {
    wid: &'static str,
    rect: Rect,
}

#[derive(Debug, Clone)]
struct BarDragState {
    wid: &'static str,
    anchor: Rect,
    start_x: f32,
    cur_x: f32,
    click_x: f32,
    dragging: bool,
    target_zone: &'static str,
    target_idx: usize,
    drop_x: f32,
}

#[derive(Debug, Clone)]
pub(super) struct BarAvailableUpdate {
    pub latest_tag: String,
    pub asset_url: Option<String>,
    pub asset_size: u64,
    pub asset_sha256: Option<String>,
}

pub(super) enum BarUpdateEvent {
    CheckResult(crate::updater::http::UpdateCheckOutcome),
    Progress(f32),
    InstallError(String),
    InstallDevReady(String),
}

struct NativeCapturePeek {
    id: u64,
    landed: bool,
    pending: Option<crate::widgets::user::ScreenshotPeekState>,
}

struct SuspendedInternal {
    snapshot: MediaSnapshot,
    ambient: Option<Rgba>,
}

type RadioResult = ServiceOutcome<Vec<crate::media::TrackInfo>>;

struct RadioRequest {
    play_gen: u64,
    advance: bool,
    cancel: crate::services::CancelFlag,
    result: std::sync::Arc<std::sync::Mutex<Option<RadioResult>>>,
}

type HandoffOutcome = Option<(Instant, std::result::Result<(), String>)>;

struct InternalHandoff {
    track: crate::media::TrackInfo,
    cancel: crate::services::CancelFlag,
    result: std::sync::Arc<std::sync::Mutex<HandoffOutcome>>,
}

struct PendingMediaSeek {
    target: f64,
    confirmed: bool,
    deadline: Instant,
    next: Option<f64>,
}

#[derive(Default)]
struct MediaHistoryWrites {
    pending: Option<Vec<crate::media::TrackInfo>>,
    running: bool,
}

struct UnifiedBarState {
    runtime: AppRuntime,
    gpu: GpuDevice,
    text: TextRenderer,
    host: CompositionHost,
    _appbar: Option<AppBarReservation>,
    _tray: Option<TrayIconGuard>,
    disable_appbar: bool,
    disable_tray: bool,
    safe_mode: bool,
    taskbar_created_msg: u32,
    bar_hwnd: HWND,
    bar_height: f32,
    window_height: f32,
    top_pad: f32,
    screen_w: f32,
    screen_y: i32,
    monitor_bounds: windows::Win32::Foundation::RECT,
    fullscreen_hidden: bool,
    work_area: Rect,
    dpi: u32,
    transparency_on: bool,
    hovered: Option<&'static str>,
    bar_cursor: crate::ui::CursorKind,
    hits: Vec<BarHit>,
    bar_drag: Option<BarDragState>,
    user_avatar_bytes: Option<std::sync::Arc<[u8]>>,
    user_spin_t: f32,
    available_update: Option<BarAvailableUpdate>,
    bar_update_downloading: bool,
    bar_update_progress: Option<f32>,
    bar_update_status: Option<String>,
    bar_update_tx: mpsc::Sender<BarUpdateEvent>,
    bar_update_rx: mpsc::Receiver<BarUpdateEvent>,
    popups: PopupManager,
    popup_hwnd: Option<HWND>,
    popup_host: Option<CompositionHost>,
    popup_closing: bool,
    anim_frame_interval_ms: u32,
    popup_w_dip: f32,
    popup_h_dip: f32,
    popup_anchor_px: Option<(f32, f32, f32, f32)>,
    cc_state: ControlCenterState,
    cc_hits: Vec<CcHit>,
    cc_hovered: Option<CcAction>,
    cc_dragging: Option<(CcAction, Rect)>,
    cc_pw_hwnd: Option<HWND>,
    cc_suspend_dismiss: bool,
    auto_open_mode: bool,
    cc_tx: mpsc::SyncSender<CcAsyncEvent>,
    cc_rx: mpsc::Receiver<CcAsyncEvent>,
    audio_worker: AudioWorker,
    bg_pool: crate::services::executor::BoundedExecutor,
    media_hits: Vec<MediaHit>,
    media_hovered: Option<MediaAction>,
    media_setup_presented: Option<crate::media::ytdlp::SetupStatus>,
    media_cursor: crate::ui::CursorKind,
    media_dragging: Option<(MediaAction, Rect)>,
    media_bar_sub_hits: Vec<(MediaAction, Rect)>,
    media_bar_sub_hover: Option<MediaAction>,
    media_spin_active: bool,
    media_ambient_last: Option<Instant>,
    media_wave: Option<(f32, f32, f32, f32, Rgba)>,
    media_bar_marquee: Option<f32>,
    media_last_poll: Option<Instant>,
    media_seek: Option<PendingMediaSeek>,
    media_history_writes: std::sync::Arc<std::sync::Mutex<MediaHistoryWrites>>,
    media_last_smtc_sample: Option<Instant>,
    media_handoff: Option<InternalHandoff>,
    media_external_cancel: crate::services::CancelFlag,
    media_internal_track: Option<crate::media::TrackInfo>,
    media_suspended: Option<SuspendedInternal>,
    media_user_paused: bool,
    media_reopen_on_play: bool,
    media_retained_resume: bool,
    media_attempt_tier: u8,
    media_stream_expiry: Option<std::time::SystemTime>,
    media_loopback_route: Option<String>,
    media_recovery_deadline: Option<Instant>,
    media_recovery_progress_since: Option<Instant>,
    media_refresh_attempted: bool,
    media_last_prefetch_check: Option<Instant>,
    backdrop_key: Option<(BarStyle, [u32; 9])>,
    media_tx: mpsc::SyncSender<MediaAsyncEvent>,
    media_rx: mpsc::Receiver<MediaAsyncEvent>,
    media_edit_hwnd: Option<HWND>,
    media_search_req: crate::services::RequestTracker,
    media_search_cancel: crate::services::CancelFlag,
    media_radio_request: Option<RadioRequest>,
    media_radio_retry_at: Option<Instant>,
    media_radio_loaded: bool,
    media_suggest_req: crate::services::RequestTracker,
    media_stream_req: crate::services::RequestTracker,
    media_playback_started_at: Option<std::time::Instant>,
    media_stream_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    media_volume_save_pending: bool,
    media_last_watchdog_check: Option<Instant>,
    local_player: MediaFoundationPlayer,
    spot_state: SpotlightState,
    spot_hits: Vec<SpotlightHit>,
    spot_apps: Vec<(String, String)>,
    spot_apps_loading: bool,
    spot_pending_query: Option<String>,
    spot_edit_hwnd: Option<HWND>,
    spot_cancel: Option<crate::services::CancelFlag>,
    spot_tx: mpsc::SyncSender<SpotlightAsyncEvent>,
    spot_rx: mpsc::Receiver<SpotlightAsyncEvent>,
    spot_hotkey_registered: bool,
    spot_anim_active: bool,
    widget_tx: mpsc::SyncSender<WidgetAsyncEvent>,
    widget_rx: mpsc::Receiver<WidgetAsyncEvent>,
    widget_drives_loading: bool,
    widget_hits: Vec<WidgetHit>,
    widget_timer: TimerState,
    timer_ui: crate::widgets::render::TimerUiState,
    timer_anim_active: bool,
    widget_clipboard: ClipboardHistory,
    clipboard_ui: crate::widgets::clipboard::ClipboardUiState,
    clip_anim_active: bool,
    screenshot_ui: crate::widgets::screenshot::ScreenshotUiState,
    pending_ss_drag: Option<(usize, f32, f32)>,
    pending_clip_drag: Option<(u64, f32, f32)>,
    widget_weather_unit: WeatherUnit,
    weather_ui: crate::widgets::weather::WeatherUiState,
    weather_anim_active: bool,
    weather_anim_fast: bool,
    weather_fetching: bool,
    weather_city_seq: u64,
    widget_sys_history: SysStatsState,
    widget_cal_view: Option<(i32, u32)>,
    clock_ui: crate::widgets::render::ClockUiState,
    clock_anim_active: bool,
    clock_cursor: crate::ui::CursorKind,
    sys_stats_ui: crate::widgets::render::SysStatsUiState,
    sys_stats_anim_active: bool,
    sys_stats_cursor: crate::ui::CursorKind,
    last_stats_seq: u64,
    cc_anim_active: bool,
    last_bt_connected_count: u32,
    last_sent_brightness: Option<u8>,
    bar_anim: bar_anim::BarIconAnimState,
    bar_anim_active: bool,
    last_audio_state: Option<(u8, bool)>,
    widget_drives_cache: Vec<crate::services::stats::DriveInfo>,
    geometry_cache: Option<((BarStyle, [u32; 5]), BarGeometry)>,
    widget_load_generation: u64,
    capture_loading: bool,
    widget_drives_last_refresh: Option<Instant>,
    widget_notes_cache: NotesState,
    widget_shelf: crate::widgets::shelf::ShelfState,
    notes_hovered: Option<WidgetAction>,
    notes_copied_toast: bool,
    tools_hovered: Option<&'static str>,
    home_panel: crate::widgets::user::HomePanelState,
    todos: crate::widgets::todos::TodosState,
    home_hovered: Option<WidgetAction>,
    home_cursor: crate::ui::CursorKind,
    shot_peek: Option<crate::widgets::user::ScreenshotPeekState>,
    shot_fly: Option<shot_fly::ShotFlyAnim>,
    focus_prev_dnd: Option<bool>,
    last_clipboard_sequence: Option<u32>,
    self_copy_clipboard_sequence: Option<u32>,
    recorded_capture_ids: std::collections::VecDeque<u64>,
    native_capture_peek: Option<NativeCapturePeek>,
    pending_shelf_drag: Option<(u64, f32, f32)>,
    notes_edit_hwnd: Option<HWND>,
    widget_weather_cache: Option<crate::widgets::weather::WeatherCache>,
    popup_opened_at: Option<Instant>,
    edit_bg_brush: Option<HBRUSH>,
    edit_font: Option<HGDIOBJ>,
    settings_hwnd: Option<HWND>,
    last_clock: (String, String),
}

mod bar_anim;
mod edits;
mod paint;
mod paint_primitives;
mod popup_cc;
mod popup_media;
mod popup_spotlight;
mod popup_widgets;
mod popup_wndproc;
mod shot_fly;
mod startup;
mod window_proc;

pub use window_proc::run_winbar;

use window_proc::{edit_subclass_proc, popup_wnd_proc};
