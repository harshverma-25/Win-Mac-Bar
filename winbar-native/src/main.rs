//! WinBar 3.0 — Real unified native Windows 11 top menu bar entry point.
//!
//! Default (no flags): launches the real unified `AppRuntime` + `BarWindow` (`bar::v2_bar`)
//! with live Windows services, exact V2 visual tokens, tray menu, and centralized `PopupRouter`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub use ib_core::{await_winrt_op, config, diagnostics, error, events, popups};
pub use ib_media::media;
pub use ib_platform::{platform, taskbar, window};
pub use ib_render::{render, theme, ui};
pub use ib_services::services;
pub use ib_updater::updater;

mod app;
mod bar;
mod control_center;
mod runtime;
mod settings;
mod spotlight;
mod widgets;

use app::{DEV_MUTEX_NAME, parse_smoke_close_ms, resolve_dev_data_dir};
use config::schema::BarStyle;
use error::Result;
use platform::com::ApartmentGuard;
use platform::dpi::enable_per_monitor_v2;
use platform::lifecycle::{DispatcherQueueGuard, SingleInstanceGuard};

fn parse_flag_value(args: &[String], flag: &str) -> Option<String> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == flag {
            return iter.next().cloned();
        }
    }
    None
}

fn parse_bar_style(raw: &str) -> Option<BarStyle> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "docked" => Some(BarStyle::Docked),
        "floating" => Some(BarStyle::Floating),
        "islands" => Some(BarStyle::Islands),
        _ => None,
    }
}

fn run() -> Result<i32> {
    let args: Vec<String> = std::env::args().collect();
    // Run pure-Rust silent update handover before acquiring the single-instance mutex or creating UI.
    if let Some(code) = updater::apply::handle_update_handover(&args) {
        return Ok(code);
    }
    let smoke_close = parse_smoke_close_ms(&args);
    let safe_mode = args.iter().any(|a| a == "--safe-mode");
    let no_appbar = args.iter().any(|a| a == "--no-appbar");
    let no_tray = args.iter().any(|a| a == "--no-tray");
    let services_probe = args.iter().any(|a| a == "--services-probe");
    let taskbar_probe = args.iter().any(|a| a == "--taskbar-probe");
    let restore_taskbar = args.iter().any(|a| a == "--restore-taskbar");
    let updater_info = args.iter().any(|a| a == "--updater-info");
    let style_override = parse_flag_value(&args, "--bar-style").and_then(|s| parse_bar_style(&s));
    let open_popup = parse_flag_value(&args, "--open-popup");
    let open_settings = parse_flag_value(&args, "--open-settings");
    let cc_page = parse_flag_value(&args, "--cc-page");
    let theme_mode_override = parse_flag_value(&args, "--theme-mode");
    let restart_wait_ms = parse_flag_value(&args, "--restart-wait-ms")
        .and_then(|s| s.parse::<u64>().ok())
        .map(|ms| ms.min(5000))
        .unwrap_or(0);
    if restart_wait_ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(restart_wait_ms));
    }

    let data_dir = resolve_dev_data_dir();
    let log_path = diagnostics::init(&data_dir)?;
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        data_dir = %data_dir.display(),
        log_path = %log_path.display(),
        safe_mode,
        "WinBar 3.0 starting"
    );

    let Some(_instance) = SingleInstanceGuard::acquire(DEV_MUTEX_NAME)? else {
        tracing::info!(
            mutex = DEV_MUTEX_NAME,
            "Another WinBar 3.0 instance is already running; exiting"
        );
        return Ok(0);
    };
    updater::apply::cleanup_handover_backup();

    enable_per_monitor_v2();
    render::cache::register_dc_drop_hook(media::art::clear_art_cache_for_dc);
    media::ytdlp::register_ytdlp_text_fetcher(updater::http::fetch_https_text_public);
    media::ytdlp::register_ytdlp_downloader(|url, tag, expected_sha256| {
        updater::apply::download_and_verify_update(
            url,
            tag,
            0,
            expected_sha256,
            media::ytdlp::ytdlp_cancel_flag(),
            |_, _| {},
        )
        .map_err(|e| e.to_string())
    });
    let _apartment = ApartmentGuard::init_sta("ui-main")?;
    let _dispatcher = DispatcherQueueGuard::create_on_current_thread()?;

    if services_probe {
        services::run_readonly_probe();
        return Ok(0);
    }

    if updater_info {
        let exe = std::env::current_exe().unwrap_or_default();
        let mode = updater::detect_install_mode_at(&exe);
        tracing::info!(
            version = env!("CARGO_PKG_VERSION"),
            app_id = updater::APP_ID,
            install_mode = ?mode,
            releases_api = updater::GITHUB_RELEASES_API,
            "probe:updater (strictly offline read-only)"
        );
        return Ok(0);
    }

    if restore_taskbar {
        let jpath = data_dir.join("taskbar_snapshot.json");
        match taskbar::live::restore_taskbar_from_journal(&jpath) {
            Ok(msg) => {
                tracing::info!(%msg, "taskbar:restore completed");
                return Ok(0);
            }
            Err(err) => {
                tracing::error!(error = %err, "taskbar:restore failed");
                return Ok(1);
            }
        }
    }

    if taskbar_probe {
        let (cap, st) = taskbar::win32_probe::probe_taskbar_readonly(safe_mode);
        tracing::info!(
            shell_tray_found = cap.shell_tray_found,
            explorer_pid = cap.explorer_pid,
            rect_w = cap.rect_w,
            rect_h = cap.rect_h,
            safe_mode = cap.safe_mode_active,
            alignment = ?st.alignment,
            search_mode = ?st.search_mode,
            combine_mode = ?st.combine_mode,
            size = ?st.size,
            show_task_view = st.show_task_view,
            show_widgets = st.show_widgets,
            show_chat = st.show_chat,
            "probe:taskbar (strictly read-only)"
        );
        return Ok(0);
    }

    let opts = bar::v2_bar::WinBarOptions {
        bar_style_override: style_override,
        theme_mode_override,
        open_popup,
        open_settings,
        cc_page,
        disable_appbar: no_appbar,
        disable_tray: no_tray,
        safe_mode,
        smoke_close_ms: smoke_close.map(|d| d.as_millis() as u32),
    };
    bar::v2_bar::run_winbar(data_dir, opts)
}

fn main() {
    match run() {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            tracing::error!(error = %err, "Fatal startup error");
            std::process::exit(1);
        }
    }
}
