# WinBar — Technical & Functional Project Context

> **Source-of-truth snapshot:** Version `2.0.3` (`winbar/__init__.py` and `installer/WinBar.iss`).
> Written directly from the live repository implementation so an AI assistant or engineer can understand WinBar completely without reading the source tree.
> Excludes personal configuration data, credentials, SSIDs, and user-specific paths.

---

## 1. Project Overview

### What WinBar Is
WinBar is a desktop utility that adds a macOS-inspired top menu bar, quick Control Center, Spotlight launcher, built-in music player, system monitors, and Windows 11 taskbar customization controls on top of Windows.

### Purpose
- Provide a unified, low-overhead, frosted-glass top menu bar on Windows 11 with a dead-center clock island.
- Replace fragmented Windows flyouts with in-bar quick controls (Wi-Fi, Bluetooth, audio, brightness, Focus/DND, Keep Awake, Night Light, display projection, battery).
- Bundle everyday utilities (active app menu, media player with YouTube/local audio, Spotlight launcher, system telemetry, clipboard history, timer/Pomodoro, quick notes, weather, screenshot tools) in one customizable bar.
- Offer reversible Windows 11 taskbar personalization controls (alignment, size, auto-hide, tray/clock visibility, floating pill clipping via UI Automation).

### Version & Supported OS
| Attribute | Value |
| --- | --- |
| Application name | `WinBar` (`winbar/__init__.py`) |
| Current version | `2.0.3` (`winbar/__init__.py`, `installer/WinBar.iss`, `README.md`) |
| Target OS | Windows 11 (Windows 10/11 Win32/WinRT APIs; DWM Acrylic, taskbar XAML bridge, and taskbar alignment/Widgets/Chat keys target Windows 11) |
| Python target | CI and release build on **Python 3.14** (`windows-latest`); `pyproject.toml` sets Ruff/Pyright target to `py312` |
| License | MIT (`LICENSE`) |
| Repository | `https://github.com/harshverma-25/Win-Mac-Bar` |

### Technology Stack & Dependencies

#### Runtime Dependencies (`requirements.txt`)
| Package | Constraint | Purpose |
| --- | --- | --- |
| `PyQt6` | `>=6.10.0,<7.0` | UI framework, Qt Widgets, QPainter, QSvgRenderer, QtMultimedia (`QMediaPlayer`, `QAudioOutput`), timers, thread pool |
| `pycaw` | `>=20260927` | Windows Core Audio (`IAudioEndpointVolume`, per-app `AudioUtilities` session mixer) |
| `comtypes` | `>=1.4.0,<2.0` | COM interop for `pycaw` and WMI (`WbemScripting.SWbemLocator`) |
| `psutil` | `>=6.0.0,<8.0` | CPU, RAM, disk, and network interface telemetry |
| `winrt-Windows.Devices.Bluetooth` | `>=4.0` | Direct in-process WinRT Bluetooth pairing & device enumeration |
| `winrt-Windows.Devices.Enumeration` | `>=4.0` | WinRT `DeviceInformation` discovery & pairing consent flow |
| `winrt-Windows.Devices.Radios` | `>=4.0` | Direct in-process WinRT Wi-Fi/Bluetooth radio state & toggle |
| `winrt-Windows.Media.Control` | `>=4.0` | SMTC (`GlobalSystemMediaTransportControls`) playback state and media controls |
| `winrt-Windows.Storage.Streams` | `>=4.0` | Reading album art streams from SMTC |
| `yt-dlp` | `>=2026.1.1` | YouTube search and audio stream URL extraction for the built-in music player |

> **Dependency parity verified:** All imported `winrt-Windows.*` packages are declared in `requirements.txt` and enforced by `tests/test_stability_packaging.py`.

#### Explicitly Excluded Packages
- `PIL` / `Pillow` are intentionally excluded in both `WinBar.spec` and `.github/workflows/release.yml` to reduce bundle size and memory footprint. All rendering uses Qt (`QPixmap`, `QPainter`, `QImage`, `QSvgRenderer`).

#### Development & Packaging Tools (`pyproject.toml`, `scripts/check_quality.ps1`)
- **Ruff** (lint: `F`, `E9`, `B`, `W6`; ignores `F403`, `B008`; `per-file-ignores` for `F401` in `winbar/services/system_info.py`; line length `140`)
- **Pyright** (basic mode on `winbar/`, excludes `tests/`)
- **Radon** (cyclomatic complexity grades D–F)
- **Vulture** (advisory dead-code scan, `min_confidence = 80`, Qt event/decorator ignore list)
- **PyInstaller** (`>=6.10,<7.0` in release CI) + **Inno Setup 6** (`ISCC.exe`)

#### Native Windows APIs Used
- **Win32 via `ctypes`**: `user32`, `kernel32`, `gdi32`, `shell32`, `dwmapi`, `ole32`, `wlanapi`, `iphlpapi`, `bthprops`
- **WinRT (`winrt-Windows.*`)**: `Media.Control`, `Storage.Streams`, `Devices.Radios`, `Devices.Bluetooth`, `Devices.Enumeration`
- **COM / WMI**: Core Audio via `pycaw`/`comtypes`, monitor brightness via `WbemScripting.SWbemLocator`
- **UI Automation / XAML Bridge**: Taskbar geometry & region clipping (`TaskbarRegionClipper`)
- **Windows Registry (`winreg`)**: Startup `HKCU\...\Run`, Windows theme/accent, taskbar preferences, privacy `ConsentStore`
- **Subprocess fallbacks**: `powershell`, `explorer`, `taskmgr`, `shutdown`, `rundll32`, `powercfg`, `snippingtool`, and `ms-settings:*` URIs (details in Section 10)

---

## 2. Project Architecture

### Repository Structure & Module Line Counts
Line counts are exact from the current source tree:

| Path | Lines | Responsibility |
| --- | ---: | --- |
| `winbar.py` | 172 | Main entry point, `--restore-watchdog` sub-mode, console suppression, rotating logs, `faulthandler`, single-instance mutex, bundled font loading, `QApplication` bootstrap, cleanup hooks |
| `winbar/__init__.py` | 5 | `APP_NAME = "WinBar"`, `__version__ = "2.0.3"` |
| `winbar/config.py` | 404 | `WIDGET_CATALOG` (12 active widgets), `LAYOUT_ZONES`, `DEFAULT_CONFIG`, `ConfigManager` (table-driven `_sanitize()`, `_sanitize_layout()`, atomic save, signals, export/import, startup registry helper) |
| `winbar/storage.py` | 21 | `atomic_write_text()` temp-file + `os.fsync()` + optional `.bak` backup + `os.replace()` |
| `winbar/theme.py` | 691 | `MacThemeTokens`, `DARK_TOKENS`, `LIGHT_TOKENS`, 7 `THEME_PRESETS`, Fluent spacing/radius/font constants, Windows accent/theme readers, `ThemeWatcher`, font helpers, `qcolor()`/`blend_colors()` |
| `winbar/icons.py` | 679 | `OPTICAL_SIZES` (39 entries), `SVG_ICONS` (67 vector keys), `rgba(...)`-aware SVG tinting and cached `QPixmap`/`QIcon` rendering |
| `winbar/appbar.py` | 510 | `AppBarController` (`SHAppBarMessage` screen-space reservation, multi-monitor `MONITORINFO`), Win32 DWM Acrylic/blur `ACCENT_POLICY`, dark caption/rounded corners |
| `winbar/bar_window.py` | 2737 | `WinBarWindow` main bar UI, `docked`/`floating`/`islands` painting, dead-center clock island, 12-widget orchestration (dead branches removed, `_update_control_center_item` & `_create_popup_for` extracted), `500 ms` master scheduler, tray icon, global hotkey dispatch, fullscreen auto-hide, adaptive contrast, async worker dispatch, `_render_battery_pill_pixmap()` |
| `winbar/settings_window.py` | 3893 | Two-panel `SettingsWindow` (sidebar search + 8 pages), `_SettingsPalette`, `_WidgetBoard` unified drag-and-drop list, `_MiniBarPreview`, 5 `_PRESETS`, undo/restore defaults |
| `winbar/popups/base.py` | 456 | `MacPopup` base frameless translucent popup shell, Acrylic blur tinting, positioning/clamping, click-outside dismissal (`_outside_timer`), Escape handling, fade/slide animation, live theme refresh |
| `winbar/popups/items.py` | 2505 | Core popups: `ControlCenterPopup` (plus inline Wi-Fi, Bluetooth, Mixer subpages), `BluetoothPopup`, `WifiPopup`, `BatteryPopup`, `VolumePopup`, `CalendarPopup`, `UserPopup` |
| `winbar/popups/extras.py` | 983 | Utility popups: `DisplayPopup`, `KeepAwakePopup`, `ScreenshotPopup`, `ClipboardPopup`, `TimerPopup`, `NotesPopup`, `RecycleBinPopup`, `PowerPlanPopup`, `WeatherPopup`, `ActiveAppPopup`, `SystemStatsPopup`, `NetTrafficPopup`, `CapsLockPopup` |
| `winbar/ui/styles.py` | 122 | Single-source-of-truth Fluent 2 QSS builders (zero hardcoded hex colors) |
| `winbar/ui/controls.py` | 848 | Reusable custom-painted controls: `GlassCard`, `IconBadge`, `ToggleSwitch`, `CapsuleSlider`, `PrecisionSlider`, `SegmentedControl`, `EqualizerBars`, `RingGauge`, `SparklineChart`, `ShimmerBar` |
| `winbar/ui/motion.py` | 91 | Motion mode scaling (`expressive`, `crisp`, `reduced`), `fade_widget_in()`, `animate_height()` |
| `winbar/ui/media_bar.py` | 457 | `NowPlayingBarWidget`, `_SpinningDisc`, `_MarqueeTitle`, `_MiniBarBtn` (4 display modes) |
| `winbar/ui/media_popup.py` | 1366 | `MediaPopup`, `_SeekBar` (Player / Up Next / Local tabs, YouTube & local search, hero card, transport, volume; `_source_badge_text` & `_patch_active_state` extracted) |
| `winbar/ui/spotlight_popup.py` | 858 | `SpotlightPopup`, `_SpotlightInput` launcher overlay |
| `winbar/ui/update_dialog.py` | 249 | `UpdateDialog` macOS-style Software Update popup |
| `winbar/services/native_lifecycle.py` | 74 | Qt-free typed Win32 `acquire_single_instance()`, `close_handle()`, `restore_watchdog()` |
| `winbar/services/diagnostics.py` | 74 | `log_operation()`, `log_warning_ratelimited()`, `hresult_name()` (`RPC_E_WRONG_THREAD` vs `RPC_E_CHANGED_MODE`) structured diagnostics without secrets |
| `winbar/services/clip_gate.py` | 35 | Gate filtering stale taskbar measurements during region clipping |
| `winbar/services/known_folders.py` | 32 | Win32 `SHGetKnownFolderPath` (`shell32`/`ole32`) lookup for Music/user folders |
| `winbar/services/clipboard_history.py` | 29 | Bounded in-memory clipboard capture (20 items, 64 KB cap) honoring Windows exclusion formats |
| `winbar/services/countdown.py` | 56 | `Countdown` deadline timer using isolated `WinDLL("kernel32").GetTickCount64` (includes sleep time on Windows) |
| `winbar/services/native_wifi.py` | 380 | Native `wlanapi.dll` + `iphlpapi.dll` Wi-Fi scan, profile list, WPA2/WPA3 XML profile write, `WlanConnect` + active SSID verification |
| `winbar/services/radio_service.py` | 367 | Direct WinRT `Radio` + `DeviceInformation` + `BluetoothDevice` status, toggle, discovery, and pairing (`bthprops`/`kernel32` helpers with typed `CloseHandle`) |
| `winbar/services/system_info.py` | 1485 | Battery, volume (`VolumeController`), dedicated STA COM `_WmiBrightness` worker thread, network/Wi-Fi facade, Recycle Bin (`SHQUERYRBINFO`), weather (`wttr.in`), active app info, power plans, Keep Awake, Night Light read, screenshot/power actions, privacy indicators |
| `winbar/services/taskbar_service.py` | 578 | `TaskbarState`, `TaskbarRegionClipper`, registry taskbar settings, Explorer restart, capture/restore defaults & preferences |
| `winbar/services/media_service.py` | 476 | `MediaState`, `MediaService` unifying Windows SMTC + `BuiltInMusicPlayer` |
| `winbar/services/local_player.py` | 1307 | `TrackResult`, `MusicLibrary`, `BuiltInMusicPlayer` (`QMediaPlayer` + `QAudioOutput` + `yt-dlp` YouTube search/streaming + local folder indexing) |
| `winbar/services/spotlight_service.py` | 651 | `SpotlightResult`, `CurrencyEvents`, `CurrencyResult`, app indexing/frecency, fuzzy search, math, unit & live FX conversion, user file search, web bangs |
| `winbar/services/update_service.py` | 331 | `UpdateInfo`, `DownloadedUpdate`, GitHub Releases check, size/SHA-256/PE validation, Inno silent upgrade, portable helper launch |
| `winbar/services/update_job.py` | 115 | `UpdateJob` background download worker with progress/cancellation signals |
| `assets/update-portable.ps1` | 58 | Atomic out-of-process `.exe` replacement & rollback helper for portable builds |
| `installer/WinBar.iss` | 63 | Inno Setup 6 per-user installer script |
| `WinBar.spec` | 73 | PyInstaller folder-bundle specification |
| `scripts/check_quality.ps1` | 67 | Local PowerShell 5.1 quality runner (`lint`, `types`, `complexity`, `deadcode`, `test`) |
| `.github/workflows/ci.yml` | 36 | Windows CI workflow (Ruff + offscreen `unittest`) |
| `.github/workflows/release.yml` | 108 | Tag-triggered (`v*`) build, parity check, test, artifact check & GitHub Release upload |

> `winbar/services/__init__.py` and `winbar/ui/__init__.py` are 2-line package markers.

### Startup Flow (`winbar.py`)
1. If invoked with `--restore-watchdog <parent_pid>`, runs `native_lifecycle.restore_watchdog()` without importing Qt, waits for parent exit, clears taskbar `SetWindowRgn` if `clip_active.flag` matches that PID, and exits.
2. `_suppress_child_console_windows()` wraps `subprocess.Popen` to OR `CREATE_NO_WINDOW` (`0x08000000`) so `yt-dlp`/JS runtimes do not flash consoles.
3. `_setup_logging()` creates `~/.winbar/winbar.log` (`RotatingFileHandler`, 2 MB × 3 backups, includes thread name), enables `faulthandler.enable(all_threads=True)` writing to `~/.winbar/crash.log` (rotated at 2 MB), and installs `sys.excepthook` and `threading.excepthook`.
4. `acquire_single_instance()` acquires named mutex `WinBar_SingleInstance_Mutex_v1`; exits cleanly (`0`) if another instance is already running.
5. Sets `PassThrough` high-DPI rounding, creates `QApplication` with `setQuitOnLastWindowClosed(False)`.
6. Loads any `.ttf`/`.otf` font files from `assets/fonts/`.
7. Instantiates `ConfigManager`, resolves UI font family, applies app font, creates `WinBarWindow(config)`.
8. Registers `atexit.register(bar.cleanup)`, wraps `sys.excepthook` to call `bar.cleanup()` before logging, hooks `SIGINT`/`SIGTERM`.
9. Calls `bar.show()` and enters `app.exec()`; closes the mutex handle in `finally`.

### Component Communication
- **Configuration bus**: `ConfigManager` emits `keys_changed(dict, set)` (dirty keys) and `changed(dict)`, plus `saved` and `save_failed(str)`. `WinBarWindow` and `SettingsWindow` subscribe so changes apply live without restarts.
- **Theme bus**: `ThemeWatcher` polls Windows registry/theme state (`1500 ms`) and notifies `WinBarWindow`, active `MacPopup`, and `SettingsWindow`.
- **Media bus**: `MediaService` merges SMTC and `BuiltInMusicPlayer` state into immutable `MediaState` snapshots and emits updates to `NowPlayingBarWidget`, `MediaPopup`, and `ControlCenterPopup`.
- **Background work → UI thread**:
  - `WinBarWindow` uses `QThreadPool` (`_AsyncNetworkTask`, `_AsyncBrightnessTask`, `_AsyncWeatherTask`) with callbacks marshaled back safely.
  - One-shot `threading.Thread` workers (`WinBar-UpdateCheck`, `WinBar-SpotlightPlay`, radio/Wi-Fi/BT popup actions) post results to Qt via signals or guarded callbacks (`_closed` + `_req_seq` sequence tokens prevent stale UI updates after popup close).
- **Popup lifecycle**: Popups are lazy-constructed on demand inside `WinBarWindow` and subclass `MacPopup`, receiving live theme updates while open.

### Configuration Persistence (`winbar/config.py`, `winbar/storage.py`)
- Location: `~/.winbar/config.json` (backup written to `~/.winbar/config.json.bak`).
- Atomic writes via `atomic_write_text()` (temp file + `fsync` + backup + `os.replace`).
- Corrupt JSON is preserved as `~/.winbar/config.corrupt.<YYYYMMDD_HHMMSS>.json` and replaced with `DEFAULT_CONFIG`.
- `_sanitize()` validates every key, clamps numeric ranges, checks accent hex format (`#RRGGBB` or `"system"`), deduplicates `music_folders` (max 32), enforces unique widget IDs across `("left", "right", "disabled")`, strips removed widget IDs, and migrates legacy `"overflow"`/`"hidden"` zones into `"disabled"`.
- Other persisted files in `~/.winbar/`: `update_check.json` (last check timestamp + skipped version), `winbar.log`, `crash.log`, `watchdog.log`, `clip_active.flag` (only while taskbar clipping is active), Spotlight launch history & FX cache, quick notes scratchpad.
- Autostart uses `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\WinBar`.

---

## 3. Complete Feature List

| Feature | Summary | Core Files / Classes | Windows APIs / Libs | User Settings | Known Limitations |
| --- | --- | --- | --- | --- | --- |
| **Top Menu Bar** | Frameless always-on-top bar with `docked`, `floating`, and `islands` styles, centered clock, adaptive contrast, fullscreen auto-hide | `winbar/bar_window.py` (`WinBarWindow`), `winbar/appbar.py` (`AppBarController`) | `SHAppBarMessage`, DWM Acrylic, `MONITORINFO` | `bar_style`, `bar_height`, `item_spacing`, `bar_opacity`, `blur_strength`, `corner_style`, `corner_radius`, `display_target`, `reserve_screen_space`, `auto_hide_fullscreen` | Mixed-DPI hot-plug still needs broader live verification |
| **Customizable Widget Layout** | 12 registered widgets across `left`, `right`, `disabled` with drag-and-drop, presets, live preview | `winbar/config.py`, `winbar/settings_window.py` (`_WidgetBoard`, `_MiniBarPreview`) | Qt drag/drop | `layout` | Overflow zone & 12 standalone widgets removed (Section 4) |
| **Control Center** | Unified hub for Wi-Fi, Bluetooth, Focus/DND, Keep Awake, Night Light, Project, Display, Sound, Now Playing, Battery, inline Wi-Fi/BT/Mixer subpages | `winbar/popups/items.py` (`ControlCenterPopup`), `winbar/services/native_wifi.py`, `winbar/services/radio_service.py`, `winbar/services/system_info.py` | `wlanapi.dll`, WinRT `Radios`/`Bluetooth`/`Enumeration`, `pycaw`, WMI brightness, `ms-settings:*` | `show_battery_percent`, `popup_blur` | Night Light toggle opens Windows Settings (no public OS schedule API); BT reconnect for some devices requires Settings fallback |
| **Built-in Music Player & SMTC** | Controls Spotify/browsers/SMTC **and** plays local audio folders + YouTube audio streams via `yt-dlp` & `QMediaPlayer` | `winbar/services/media_service.py`, `winbar/services/local_player.py`, `winbar/ui/media_bar.py`, `winbar/ui/media_popup.py` | WinRT `Media.Control`/`Storage.Streams`, `QtMultimedia`, `yt-dlp` | `media_bar_style`, `media_show_art`, `media_scroll_title`, `media_wheel_action`, `show_visualizer`, `reactive_media_tint`, `media_volume`, `media_shuffle`, `media_repeat`, `music_folders` | Requires working network & up-to-date `yt-dlp` for YouTube streaming |
| **Spotlight Launcher** | Global hotkey (`Alt+Space` / `Ctrl+Space`) launcher: apps (frecency), math, units, live currency FX, user files, clipboard search, web bangs (`g`, `yt`, `gh`, `w`), commands (`lock`, `sleep`, `play <song>`) | `winbar/ui/spotlight_popup.py`, `winbar/services/spotlight_service.py` | Global hotkey (`user32`), `explorer`, `open.er-api.com` | `spotlight_hotkey`, `spotlight_files`, `spotlight_conversions`, `spotlight_clipboard`, `spotlight_recents` | Live FX depends on internet reachability (cached locally) |
| **Calendar & Clock** | Always-centered bar clock + Bento popover with live clock strip, week number, timezone, 4×3 month/year picker, 6×7 day grid, relative date + ISO copy | `winbar/bar_window.py`, `winbar/popups/items.py` (`CalendarPopup`) | Local clock / `datetime` | `clock_24h`, `clock_show_weekday`, `clock_show_date`, `clock_show_seconds` | Read-only calendar (no Outlook/Google event sync) |
| **System Telemetry** | CPU/RAM/Disk summary & Bento popup with sparklines, thin meters, Free/Used disk toggle, Task Manager launcher | `winbar/popups/extras.py` (`SystemStatsPopup`), `winbar/services/system_info.py` | `psutil` | `layout` | Live polling pauses when popup is closed (bar summary polls every `2 s`) |
| **User Profile & Power Menu** | Windows account avatar with Lock, Sleep, Restart, Shut Down, Sign Out, Settings | `winbar/bar_window.py`, `winbar/popups/items.py` (`UserPopup`) | `user32`, `shutdown`, account avatar lookup | `layout` | Some power actions invoke `shutdown` / Win32 APIs directly |
| **Active App Menu** | Foreground app label with window actions (minimize, maximize, close, pin/stay-on-top, etc.) | `winbar/bar_window.py`, `winbar/popups/extras.py` (`ActiveAppPopup`) | `user32` foreground window / HWND APIs | `layout` | Displays executable/window title heuristics |
| **Optional Productivity Widgets** | Disabled by default: Screenshot, Clipboard History, Timer/Pomodoro, Quick Notes, Weather | `winbar/popups/extras.py`, `winbar/services/clipboard_history.py`, `winbar/services/countdown.py`, `winbar/services/system_info.py` | `snippingtool`, Qt clipboard MIME filters, `GetTickCount64`, `wttr.in` | `clipboard_capture`, `weather_unit` | Weather uses `https://wttr.in/?format=j1` IP geolocation |
| **Taskbar Customization** | Persistent registry settings (alignment, size, auto-hide, search, combine, Task View, Widgets, Chat, clock, tray) + temporary UIA floating pill region clipping + watchdog crash recovery | `winbar/services/taskbar_service.py`, `winbar/services/native_lifecycle.py`, `winbar/services/clip_gate.py` | `winreg`, `user32`/`gdi32`/`shell32`, UI Automation | `taskbar_hide_tray`, `taskbar_hide_clock`, `taskbar_pill_mode`, `taskbar_pill_radius`, `taskbar_pill_padding`, `taskbar_restore_on_exit` | UIA clipping is temporary and depends on Windows 11 `Shell_TrayWnd` XAML bridge structure |
| **Settings Application** | Two-panel Fluent settings UI with sidebar search, 8 pages, 7 theme presets, 5 layout presets, live preview, config export/import | `winbar/settings_window.py` | `winreg` (startup) | All keys in `DEFAULT_CONFIG` | Large single module (`3893` lines) |
| **In-App Auto-Updater** | Checks GitHub Releases every `12 h`, downloads installer or portable `.exe`, validates size + SHA-256 digest + PE headers, applies silently or via atomic PowerShell helper | `winbar/services/update_service.py`, `winbar/services/update_job.py`, `winbar/ui/update_dialog.py`, `assets/update-portable.ps1` | HTTPS (`urllib`), Inno `/SILENT /CLOSEAPPLICATIONS`, PowerShell `File::Replace` | `auto_check_updates` | Release workflow portable build omits `radio_service` hidden import (Section 12) |
| **Privacy Indicators** | Detects active mic/camera usage via Windows `ConsentStore` | `winbar/bar_window.py`, `winbar/services/system_info.py` | `winreg` | Always active in fast poll | Registry-based polling (`2 s`), not push events |
| **Crash Diagnostics & Recovery** | Rotating logs, `faulthandler` native crash traces, structured Win32/WinRT latency/error logs, taskbar restore watchdog | `winbar.py`, `winbar/services/diagnostics.py`, `winbar/services/native_lifecycle.py` | `kernel32` (`OpenProcess`, `WaitForSingleObject`), `user32` (`SetWindowRgn`) | Automatic | No automated Windows minidump (`.dmp`) collector |

---

## 4. Menu Bar

### Architecture (`winbar/bar_window.py`, `winbar/appbar.py`)
`WinBarWindow` is a frameless, translucent, always-on-top `QWidget` hosted at the top edge of the selected monitor (`_target_screen()`, keyed by `display_target`). It uses `AppBarController` to:
- Register/unregister a Windows AppBar via `SHAppBarMessage` when `reserve_screen_space` is `True` so maximized windows stop below the bar.
- Apply Win32 DWM Acrylic/blur-behind attributes via `SetWindowCompositionAttribute` (`ACCENT_POLICY`) and `dwmapi`.
- Compute logical geometry cleanly under high DPI (`PassThrough` rounding).

### Layout Modes (`bar_style`)
1. **`docked`** — Edge-to-edge top bar with subtle neutral `1px` hairline border and soft `6px` rounded bottom/outer styling (no blue accent border).
2. **`floating`** — Single floating pill bar inset from the screen edges.
3. **`islands`** — Separate split glass pills for the left group, centered clock island, and right group.

### Dead-Center Clock Rule
Whenever `"clock"` is enabled (whether stored in `layout["left"]` or `layout["right"]`), `WinBarWindow` renders it in the **dead-center** slot/island so the date & time stay centered independently of left/right widget widths.

### Registered Widget Registry (12 Active Widgets)
Defined in `WIDGET_CATALOG` (`winbar/config.py`) with `LAYOUT_ZONES = ("left", "right", "disabled")`:

| Zone | Default Widgets |
| --- | --- |
| `left` | `user`, `active_app`, `media` |
| `right` | `sys_stats`, `search`, `control_center`, `clock` |
| `disabled` | `screenshot`, `clipboard`, `timer`, `notes`, `weather` |

### Layout Presets (`SettingsWindow._PRESETS` in `winbar/settings_window.py`)
| Preset | Description | Left | Right | Disabled |
| --- | --- | --- | --- | --- |
| `Win11 Tray` | Balanced tray & status | `user`, `active_app`, `media` | `sys_stats`, `search`, `control_center`, `clock` | `timer`, `notes`, `clipboard`, `screenshot`, `weather` |
| `Compact` | Essential status icons | `active_app` | `control_center`, `clock` | remaining 9 |
| `Minimal` | Clean & distraction-free | `active_app` | `clock` | remaining 10 |
| `Work` | Focus & system stats | `active_app`, `user` | `sys_stats`, `search`, `control_center`, `clock` | remaining 6 |
| `Media` | Now Playing front & center | `active_app`, `media` | `search`, `control_center`, `clock` | remaining 7 |

### Removed Features (Important for AI Assistants)
Do **not** assume these exist as active widgets or zones:
- **Overflow zone & `OverflowPopup`**: Completely removed from `LAYOUT_ZONES`, `WIDGET_CATALOG`, and the Settings UI. Legacy `"overflow"` and `"hidden"` entries in old `config.json` files are migrated to `"disabled"` by `ConfigManager._sanitize()`. (The `"overflow"` SVG key still exists in `winbar/icons.py`, and stale docs like `README.md` / `docs/AI_CONTEXT.md` still mention Overflow.)
- **12 standalone widgets removed from `WIDGET_CATALOG`**, `_PRESETS`, and `DEFAULT_CONFIG`:
  `display`, `power_plan`, `keep_awake`, `net_traffic`, `wifi`, `volume`, `bluetooth`, `battery`, `dnd`, `language`, `recycle_bin`, `capslock`.
  - Their functionality for networking, audio, display, battery, DND, Keep Awake, and Night Light is consolidated into **`control_center`**.
  - **Legacy code note:** Dead `elif wid == ...` branches for all 12 removed IDs still exist in `winbar/bar_window.py`, and their popup classes remain in `winbar/popups/items.py` and `winbar/popups/extras.py` (used by tests, Spotlight, or future re-use).

### Multi-Monitor, Fullscreen & DPI
- **Multi-monitor:** `display_target` selects `"primary"` or a specific screen name; `_target_screen()` falls back gracefully to the primary screen on disconnect.
- **Fullscreen auto-hide:** Checked every `500 ms` in `_on_tick()` (`_check_fullscreen()`); hides bar over fullscreen apps/videos when `auto_hide_fullscreen` is `True`.
- **Adaptive contrast:** Re-evaluated every `3 s` (`t % 6`) when `adaptive_contrast` is `True`.
- **DPI:** `QGuiApplication.setHighDpiScaleFactorRoundingPolicy(PassThrough)`; `icons.py` and `_render_battery_pill_pixmap()` render at device pixel ratio (`dpr`).

### Tray Icon & Context Menu
`WinBarWindow._setup_tray_icon()` creates a `QSystemTrayIcon` (with `app_logo_icon`) providing: **WinBar Settings…**, **Focus Menu Bar**, **Check for Updates…**, restart, and quit actions.

---

## 5. Individual Widgets

Every widget currently registered in `WIDGET_CATALOG` (`winbar/config.py`):

| ID | Label | Icon Key | Bar UI & Interactions | Popup / Action | Data Source & Native API | Update Cadence | Key Config / Source |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `user` | User Profile | `user` | Account avatar / icon button | `UserPopup` (`popups/items.py`): account info, Lock, Sleep, Restart, Shut Down, Sign Out, Settings | Cached Windows account avatar (`1100 ms` startup delay); `user32` / `shutdown` | Static after startup | `layout`; `bar_window.py` |
| `active_app` | Active App | `app_window` | Focused app name | `ActiveAppPopup` (`popups/extras.py`): window actions (minimize, maximize, close, pin, etc.) | Foreground HWND inspection via `user32` | Every `500 ms` (`_update_active_app()`) | `layout`; `bar_window.py` |
| `media` | Now Playing | `media_play` | `NowPlayingBarWidget` (`ui/media_bar.py`) with 4 styles: `dynamic_icon`, `controls`, `compact`, `full`; spinning disc, marquee title on hover, equalizer bars, mini transport buttons, scroll wheel for volume/skip | `MediaPopup` (`ui/media_popup.py`): tabs `Player` / `Up Next` / `Local`, search bar (YouTube + local library), fixed-height (`86 px`) hero card with `"YouTube"` source badge normalization, `_SeekBar`, shuffle/prev/play-pause/next/repeat, volume slider | `MediaService` (WinRT SMTC + `Storage.Streams`) + `BuiltInMusicPlayer` (`QMediaPlayer` + `QAudioOutput` + `yt-dlp`) | Event-driven signals; `_SpinningDisc` `45 ms` (only when visible & playing); `_MarqueeTitle` `35 ms` (hover overflow only) | `media_*`, `show_visualizer`, `reactive_media_tint`, `music_folders` |
| `sys_stats` | System Stats | `activity` | Compact CPU / RAM text summary | `SystemStatsPopup` (`popups/extras.py`): Bento Telemetry layout with `_BentoSparkline`, `_ThinMeter`, clickable Free/Used disk toggle, Task Manager footer | `psutil` via `system_info.py` | Bar: every `2 s` (`_poll_fast`); Popup: `1500 ms` only while open | `layout`; `popups/extras.py` |
| `search` | Spotlight Search | `search` | Search icon pill | `SpotlightPopup` (`ui/spotlight_popup.py`): apps, frecency recents, inline math, units, FX currency, user files, clipboard search, web bangs (`g`, `yt`, `gh`, `w`), commands (`lock`, `sleep`, `play <song>`) | `spotlight_service.py`, `open.er-api.com` FX (cached), `explorer` | On demand + app index rebuilt async at `1100 ms` after startup | `spotlight_hotkey`, `spotlight_files`, `spotlight_conversions`, `spotlight_clipboard`, `spotlight_recents` |
| `control_center` | Control Center | `control_center` | Combined tray pill: Bluetooth, Wi-Fi, volume, and custom vector battery icon (`_render_battery_pill_pixmap`: shell, terminal nub, proportional fill, green charging bolt + optional `%`) | `ControlCenterPopup` (`popups/items.py`) + inline Wi-Fi, Bluetooth, and per-app Mixer subpages (Section 6) | `native_wifi.py`, `radio_service.py`, `system_info.py`, `pycaw`, WMI brightness, `MediaService` | Fast poll every `2 s` (battery, volume, privacy); slow async poll every `8 s` (Wi-Fi/BT via `QThreadPool`) | `show_battery_percent`, `popup_blur` |
| `clock` | Date & Time | `clock` | Always dead-center date/time island | `CalendarPopup` (`popups/items.py`): Refined Bento popover, fixed `44 px` live clock strip with `W<wk> · <TZ>` pill, inline 4×3 month/year picker, recessed 6×7 circular `32 px` day grid, overflow days, relative readout + ISO copy button, elevated footer | Python `datetime` | Bar: every `1 s` (`t % 2`); Popup: `1000 ms` only while open | `clock_24h`, `clock_show_weekday`, `clock_show_date`, `clock_show_seconds` |
| `screenshot` | Screenshot | `camera` | Camera icon (default disabled) | `ScreenshotPopup` (`popups/extras.py`): region snip, Snipping Tool, recorder shortcuts | `snippingtool` / `system_info.py` | On demand | `layout` |
| `clipboard` | Clipboard | `clipboard` | Clipboard icon (default disabled) | `ClipboardPopup` (`popups/extras.py`): last 20 copied text items, click to copy, clear | `clipboard_history.py` (Qt `QClipboard` MIME check, max `64 KB`/item, honors `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory`, `application/x-kde-passwordManagerHint`) | Qt clipboard signal | `clipboard_capture` |
| `timer` | Timer / Pomodoro | `timer` | Timer icon / live countdown (default disabled) | `TimerPopup` (`popups/extras.py`): countdown & 25m Pomodoro presets | `countdown.py` (`GetTickCount64` deadline-based; survives sleep) | Every `1 s` (`_tick_timers()`) | `layout` |
| `notes` | Quick Notes | `notes` | Notes icon (default disabled) | `NotesPopup` (`popups/extras.py`): auto-saved local markdown scratchpad | Local file under `~/.winbar/` | On edit / debounce | `layout` |
| `weather` | Weather | `cloud` | Temp/condition summary (default disabled) | `WeatherPopup` (`popups/extras.py`): live conditions & forecast | `https://wttr.in/?format=j1` via `_AsyncWeatherTask` on `QThreadPool` | Every `20 min` (`t % 2400`) when widget enabled | `weather_unit` (`"C"`/`"F"`) |

---

## 6. Control Center

`ControlCenterPopup` (`winbar/popups/items.py`) is the primary quick-settings flyout bound to the `control_center` widget.

### Layout Structure
- **Top row (asymmetric bento):**
  - **Left Connectivity `GlassCard`**: Stacked **Wi-Fi** row and **Bluetooth** row separated by a `1px` inset hairline divider. Clicking the circular icon toggles the radio in place; clicking the row/chevron opens the inline subpage.
  - **Right 2×2 Utility Cluster**: **Focus** (DND), **Awake** (Keep Awake / Caffeine), **Night** (Night Light), **Project** (Screen projection / display mirroring).
- **Sliders card:**
  - **Display** (brightness) flat-pill slider (`CapsuleSlider`) with percentage readout and chevron/action.
  - **Sound** (master volume) flat-pill slider with clickable mute icon toggle, percentage readout, and chevron opening the inline per-app **Mixer** subpage.
- **Now Playing card:** Current track artwork (gradient music-note fallback when absent), title/subtitle, prev/play-pause/next buttons, and bottom progress bar.
- **Footer:** Battery icon (turns green when charging) + `% · Charging`/status + Settings gear button.

### Inline Subpages (with Circular Back Button & Rescan)
1. **Wi-Fi subpage (`_render_cc_wifi`)**:
   - Uses `native_wifi.connect_wifi_native()` / scan snapshots.
   - Displays saved/nearby networks inside `GlassCard` rows with hairline dividers, signal icons, and verified states (`Connecting…`, `Connected · Verified`, or explicit error).
   - Opens an in-app masked password prompt for new WPA2-PSK / WPA3-SAE networks (`WlanSetProfile` XML is never logged).
   - Provides a Windows `ms-settings:network-wifi` fallback link.
2. **Bluetooth subpage (`_render_cc_bt`, `_render_cc_bt_paired`)**:
   - Separates radio toggle, paired devices list (distinguishing **Paired** vs **Connected**), and `Find & pair nearby device…` discovery.
   - Uses WinRT `DeviceInformation.Pairing.PairAsync` via `pair_bluetooth_device()` (compact `24 px` `Pair` pills); Windows owns PIN/consent dialogs, and cancellation leaves the popup usable.
   - Provides `ms-settings:bluetooth` fallback for reconnect flows where WinRT does not expose a generic connect action.
3. **Mixer subpage (`_render_cc_mixer`)**:
   - Lists active per-app audio sessions via `pycaw` `AudioUtilities` with individual sliders/mute.

### Control-to-Windows Mapping & Error Handling
- **Wi-Fi**: `wlanapi.dll` (`WlanOpenHandle`, `WlanGetAvailableNetworkList`, `WlanGetProfileList`, `WlanSetProfile`, `WlanConnect`, `WlanQueryInterface` polling to verify active SSID) + `iphlpapi.dll`. Handles denied access, missing adapter, WLAN service off, timeout, and `needs_password`.
- **Bluetooth**: In-process WinRT `Radio.get_radios_async()` / `set_state_async()` with readback verification (measured ~`116 ms` vs broken `820 ms` PowerShell previously).
- **Volume / Mute / Mixer**: `pycaw` + `comtypes` Core Audio endpoints/sessions.
- **Brightness**: `_WmiBrightness` (`WbemScripting.SWbemLocator`) pinned to a dedicated lazy STA daemon worker thread (`WinBar-WmiBrightness`), eliminating the prior `0x8001010E` (`RPC_E_WRONG_THREAD`) cross-thread proxy crashes recorded in `crash.log`. Handles `RPC_E_CHANGED_MODE` (`0x80010106`) distinctly via `diagnostics.hresult_name()` and coalesces rapid `set()` calls.
- **Focus / DND**: Windows quiet hours / `ms-settings:quiethours` fallback.
- **Keep Awake**: `kernel32` `SetThreadExecutionState` (prevent display/system sleep while active).
- **Night Light**: Reads observed state; opens `ms-settings:nightlight` because Windows does not expose a public schedule API for direct toggling.
- **Project**: Opens display projection / `ms-settings:display`.
- **Stale-result safety**: Popups track `_closed` and monotonic `_req_seq` counters so slow worker completions are discarded if the popup was closed or reopened. All Win32/WinRT operations log structured `log_operation(op, elapsed_ms, ok, error_code, detail)` entries without secrets.

---

## 7. Taskbar

Implemented in `winbar/services/taskbar_service.py` with crash-safe recovery in `winbar/services/native_lifecycle.py` and measurement gating in `winbar/services/clip_gate.py`.

### Two Categories of Taskbar Control
1. **Persistent Windows Registry Settings** (survive restart; can be captured/restored via **Restore previous Windows settings on exit** or **Restore Windows Defaults**):
   - Alignment (Center / Left)
   - Taskbar size (Small / Normal / Large)
   - Auto-hide taskbar (`_APPBARDATA` / `SHAppBarMessage`)
   - Search bar mode
   - Combine taskbar buttons mode
   - Task View, Widgets, and Chat button visibility
   - Clock & date visibility
   - Right-side system tray visibility
   - Settings writes call `_broadcast_setting_change()` so Explorer picks up changes; `restart_explorer()` is available if needed.
2. **Temporary UIA Floating Pill Region Clipping (`TaskbarRegionClipper`)**:
   - Inspects primary `Shell_TrayWnd` and secondary `Shell_SecondaryTrayWnd` windows and locates the Windows 11 XAML bridge (`_find_xaml_bridge()`).
   - Uses UI Automation on a background thread (`_tb_clip_thread`) polled on `_tb_clip_timer` (`500 ms`) to compute taskbar button bounds and apply rounded region clipping via `SetWindowRgn`.
   - `ClipGate` excludes stale measurements while a clip region is being applied or removed.
   - Customizable `taskbar_pill_mode`, `taskbar_pill_radius` (`0..18`), and `taskbar_pill_padding` (`0..24`).
   - **Crash / force-kill safety:** Writes `~/.winbar/clip_active.flag` containing the WinBar PID while clipping is active. A detached `--restore-watchdog <pid>` process (`native_lifecycle.restore_watchdog()`) waits on the parent process handle and resets `SetWindowRgn(hwnd, None, True)` on all primary and secondary taskbars if WinBar exits abnormally without cleaning up.

---

## 8. Settings Application

`SettingsWindow` (`winbar/settings_window.py`, `3893` lines) is lazy-opened from the bar, tray icon, or Control Center gear button.

### Architecture
- **Two-panel layout**: Fixed left sidebar (`_SidebarNav` with `_SidebarNavDelegate`, WinBar branding, live settings search, grouped navigation with colored outline icons, active highlight, version label at bottom) + scrollable right content area.
- **Dedicated palette**: `_SettingsPalette` holds resolved hex/color tokens for dark and light modes so raw `QColor` calls never receive `rgba(...)` strings.
- **Reusable controls**: `_SettingsSwitch`, `_UnderlineSegment`, `_SideSegmented`, `_GroupedCard`, `_ColorSwatch`, `_ElidedLabel`, `PrecisionSlider`, `ToggleSwitch`.

### Navigation Pages (8 Total)
#### Personalization
1. **Menu Bar** (`_build_menubar_page`):
   - Live menu bar preview (`_MiniBarPreview`) honoring `preview_wallpaper`
   - 5 layout presets (`Win11 Tray`, `Compact`, `Minimal`, `Work`, `Media`)
   - Enabled widget count & search filter
   - Unified vertical widget list (`_WidgetBoard` / `_UnifiedWidgetRow`) with drag grip (`_DragGrip`), `_DropLineOverlay`, icon, name, description, `Left | Right` segmented selector (`_SideSegmented`), and ON/OFF toggle (`_SettingsSwitch`). Search disables unsafe reordering; keyboard reordering (`Alt+Up/Down`) supported.
   - Restore defaults & undo support.
2. **Taskbar** (`_build_taskbar_page`):
   - Persistent section: Alignment, Taskbar size, Auto-hide taskbar, Search bar, Combine taskbar buttons, Task View button, Widgets button, Chat button, Show clock & date, Restore previous Windows settings on exit, Restore Windows Defaults.
   - Temporary UIA Clipping section: Trim mode, Pill corner radius, Pill side padding.
3. **Appearance** (`_build_appearance_page`):
   - Color mode (`auto`/`dark`/`light`), Surface style (`THEME_PRESETS`, 7 options), Accent color swatches, Preview wallpaper (`aurora`/`midnight`/`sunset`/`ocean`/`daylight`), Size (`bar_height`), Item spacing, Bar style (`docked`/`floating`/`islands`), Display monitor (`display_target`), Opacity, Blur strength, Corner radius, Font size, Font family, Smart adaptive contrast, Popup backdrop blur, Album-art ambient tint, Reduce motion (`motion_mode`).
4. **Date & Time** (`_build_datetime_page`):
   - 24-hour clock, weekday, date, and seconds display options.
5. **Widgets** (`_build_widgets_page`):
   - Media: Menu bar style (`dynamic_icon`/`controls`/`compact`/`full`), show album art, animate equalizer & spinning disc, scroll long song titles on hover, scroll wheel action (`volume`/`skip`), music folders management.
   - Status/Utility: Show battery percentage, weather temperature unit (`C`/`F`), capture clipboard history.
   - Spotlight: Global shortcut (`alt_space`/`ctrl_space`), file & folder search, unit & currency conversions, clipboard history search, show recent launches.

#### System
6. **General** (`_build_general_page`):
   - Reserve top screen space, Auto-hide in full screen, Launch at login (`HKCU\...\Run`), configuration export/import, logs/diagnostics info.
7. **Updates** (`_build_updates_page`):
   - Automatically check for updates toggle, manual check button, version/status display, triggers `UpdateDialog`.
8. **About** (`_build_about_page`):
   - Application name, version (`2.0.3`), license/repo links, credits.

---

## 9. UI and Design System

### Theme Tokens & Presets (`winbar/theme.py`, `winbar/ui/styles.py`)
`MacThemeTokens` is the central immutable token dataclass (`DARK_TOKENS` + `LIGHT_TOKENS`), with `tokens_with_accent()` syncing `focus_ring` to custom user accents.

#### 7 Theme Presets (`THEME_PRESETS`)
| Key | Description |
| --- | --- |
| `adaptive_glass` | Syncs with Windows theme & accent (default; neutral `(32, 32, 32)` dark / `(243, 243, 243)` light base) |
| `liquid_obsidian` | Deep charcoal glass & ice rim |
| `aurora_frost` | Translucent slate, cyan to violet |
| `midnight_indigo` | Velvet indigo & electric blue |
| `warm_graphite` | Studio dark with amber warmth |
| `daylight_pearl` | Crisp alabaster frosted glass |
| `sakura_glass` | Soft blush rose translucent tint |

#### Verified Geometry & Typography Constants (`winbar/theme.py`)
- **Radii**: `RADIUS_SHELL = 16`, `RADIUS_POPUP = 16`, `RADIUS_BAR = 8`, `RADIUS_CARD = 8`, `RADIUS_TILE = 8`, `RADIUS_CONTROL = 6`, `RADIUS_BUTTON = 6`, `RADIUS_PILL = 6`.
- **Spacing**: `POPUP_PADDING = 12`, `POPUP_GAP = 8`, `ROW_HEIGHT = 36`, `SPACE_XS = 4`, `SPACE_SM = 8`, `SPACE_MD = 12`, `SPACE_LG = 16`.
- **Typography scale**: `FONT_CAPTION = 11`, `FONT_SMALL = 11`, `FONT_BODY = 12`, `FONT_SUBHEAD = 13`, `FONT_TITLE = 14`, `FONT_HEADING = 18`. Default font family: `"Segoe UI Variable Text"` (falls back via `resolve_ui_font_family()`, auto-loads `assets/fonts/*.ttf|*.otf` if present). Font hinting uses `PreferDefaultHinting`.

> **Doc discrepancy note:** `AUDIT_REPORT.md` mentions `RADIUS_POPUP = 12` and `RADIUS_PILL = 999` from an earlier pass, whereas the live `winbar/theme.py` currently defines `RADIUS_POPUP = 16` and `RADIUS_PILL = 6`.

### Reusable Styles & Components
- **`winbar/ui/styles.py`** (zero hardcoded hex literals): `text_label`, `section_label`, `divider_style`, `card_style`, `row_button_style`, `icon_button_style`, `chip_style`, `input_style`, `popup_header`.
- **`winbar/ui/controls.py`**: `GlassCard`, `IconBadge`, `ToggleSwitch`, `CapsuleSlider`, `PrecisionSlider`, `SegmentedControl`, `EqualizerBars`, `RingGauge`, `SparklineChart`, `ShimmerBar`. Focus rings are drawn via a shared helper using `tokens.focus_ring`.
- **Custom-painted widget helpers**: `_render_battery_pill_pixmap()` (`bar_window.py`), `_BentoSparkline` & `_ThinMeter` (`popups/extras.py`), `_BatteryHeroBar` (`popups/items.py`), `_SpinningDisc` & `_MarqueeTitle` (`ui/media_bar.py`), `_SeekBar` (`ui/media_popup.py`).

### Icon System (`winbar/icons.py`)
- `SVG_ICONS`: **67** inline vector SVG keys:
  `control_center`, `overflow`, `search`, `wifi_3`, `wifi_2`, `wifi_1`, `wifi_off`, `volume_high`, `volume_mid`, `volume_low`, `volume_mute`, `bluetooth`, `dnd`, `dnd_outline`, `media_play`, `media_pause`, `media_prev`, `media_next`, `transport_play`, `transport_pause`, `user`, `brightness`, `settings`, `lock`, `power`, `airplay`, `sun`, `coffee`, `camera`, `clipboard`, `timer`, `notes`, `trash`, `cloud`, `bolt`, `activity`, `clock`, `app_window`, `keyboard`, `net_speed`, `ethernet`, `palette`, `layout_icon`, `widgets_icon`, `folder`, `check`, `minus`, `window_min`, `window_max`, `window_close`, `pin`, `key_lock`, `music_note`, `chevron_left`, `chevron_right`, `sparkles`, `globe`, `info`, `spotify`, `screen_mirror`, `kbd_brightness`, `shuffle`, `repeat`, `repeat_one`, `open_external`, `queue_list`, `close_x`.
- `OPTICAL_SIZES`: **39** per-icon optical scaling overrides.
- Supports tinting with `rgba(...)` strings cleanly before rasterization via `QSvgRenderer` (cached by key, color, size, and DPR).

### Popup Shell & Motion (`winbar/popups/base.py`, `winbar/ui/motion.py`)
- `MacPopup` applies DWM Acrylic tinting (`popup_blur_alpha`, `popup_surface_alpha_blur`), subtle vertical glass sheen, screen-edge clamping, live `apply_theme()` refresh, Escape close, and click-outside detection (`_outside_timer`, `30 ms`).
- `motion.py` scales animation durations by `motion_mode`: `expressive` (`1.0×`), `crisp` (`0.62×`), `reduced` (`0.0×`). Stops in-flight animations before starting new ones to avoid competing transitions on the same widget.
- In `MediaPopup`, `_sync_popup_height()` keeps the `QStackedWidget` synced so switching between initial playback and reopened playing states keeps consistent geometry.

---

## 10. Native Windows Integration

| Module | DLLs / APIs / Subprocesses | Purpose | Known Limitations |
| --- | --- | --- | --- |
| `winbar/appbar.py` | `dwmapi`, `gdi32`, `shell32`, `user32` | `SHAppBarMessage` screen reservation, `MONITORINFO` multi-monitor geometry, `SetWindowCompositionAttribute` Acrylic blur | Acrylic appearance varies by Windows build, transparency setting, and wallpaper |
| `winbar/services/native_lifecycle.py` | `kernel32`, `user32` (typed `WinDLL`) | Single-instance mutex, `OpenProcess`/`WaitForSingleObject` watchdog, taskbar `SetWindowRgn` reset | Qt-free by design so watchdog stays lightweight |
| `winbar/services/native_wifi.py` | `wlanapi`, `iphlpapi` | Native Wi-Fi interface query, network scan, profile enumeration, WPA2/WPA3 XML `WlanSetProfile`, `WlanConnect` + SSID verification | Needs broader live testing on non-English Windows locales and multi-adapter PCs |
| `winbar/services/radio_service.py` | WinRT `Radios`, `Bluetooth`, `Enumeration`; `bthprops`, `kernel32` | Direct radio state read/toggle with readback, nearby BT discovery, `PairAsync` pairing | `winrt-Windows.Devices.*` missing from `requirements.txt` & release portable hidden imports |
| `winbar/services/media_service.py` | WinRT `Media.Control`, `Storage.Streams` | System SMTC session control and album art stream reading | Dependent on app SMTC conformance |
| `winbar/services/system_info.py` | `kernel32`, `shell32`, `user32`; `pycaw`/`comtypes`; WMI; `psutil`; subprocesses (`explorer`, `powercfg`, `powershell`, `rundll32`, `shutdown`, `snippingtool`, `taskmgr`) | Battery, volume, brightness, Recycle Bin, power plans, Keep Awake, screenshots, Night Light read, weather (`wttr.in`), privacy indicators | `get_brightness()` WMI COM can hit `RPC_E_CHANGED_MODE` (`0x8001010e`) on thread-pool threads |
| `winbar/services/taskbar_service.py` | `gdi32`, `shell32`, `user32`; `winreg`; UI Automation; `explorer` | Registry taskbar settings + temporary `SetWindowRgn` floating pill clipping | Line 46 still uses `ctypes.windll.gdi32` rather than dedicated `ctypes.WinDLL("gdi32")` |
| `winbar/services/known_folders.py` | `ole32`, `shell32` | `SHGetKnownFolderPath` (Music/user folders) | Windows-only |
| `winbar/services/countdown.py` | `kernel32` (`GetTickCount64`) | Sleep-inclusive deadline countdown | Windows-only tick path; falls back to `time.monotonic()` elsewhere |
| `winbar/bar_window.py` | `user32`; subprocesses (`powershell`, `shutdown`, `taskmgr`) | Foreground window tracking, global hotkey, power/settings launchers | Dead branches for 12 removed widgets remain |
| `winbar/popups/base.py` | `user32` | Popup window attributes & click-outside coordinate checks | Uses `30 ms` polling timer while popup is visible |
| `winbar/ui/spotlight_popup.py` | `explorer` | Open files/folders/commands from Spotlight | No Windows Search Index integration (direct bounded scan) |
| `winbar/services/update_service.py` | `powershell` (portable helper) | Launches `assets/update-portable.ps1` with `-ExecutionPolicy Bypass` | Requires helper readiness handshake within `10 s` |

### `ms-settings:*` Fallback URIs Used
`ms-settings:batterysaver`, `ms-settings:bluetooth`, `ms-settings:dateandtime`, `ms-settings:display`, `ms-settings:network`, `ms-settings:network-wifi`, `ms-settings:nightlight`, `ms-settings:quiethours`, `ms-settings:regionlanguage`, `ms-settings:sound`.

---

## 11. Performance and Resource Management

### Master Scheduler (`WinBarWindow._on_tick` in `winbar/bar_window.py`)
One coalesced `QTimer` ticks at **`500 ms`**:
- Every tick (`500 ms`): `_update_active_app()`, `_check_fullscreen()`
- Every 2 ticks (`1 s`): `_update_clock()`, `_tick_timers()`
- Every 4 ticks (`2 s`): `_poll_fast()` (battery, volume when Control Center/popup active, `sys_stats`, privacy indicators)
- Every 6 ticks (`3 s`): `_check_adaptive_contrast()`
- Every 16 ticks (`8 s`): `_poll_slow_async()` via `QThreadPool` (`_AsyncNetworkTask` for Wi-Fi/BT, non-overlapping)
- Every 2400 ticks (`20 min`): `_poll_weather_async()` (only when `"weather"` is in `self._items`)

### Delayed Startup Work
- `0 ms`: async `_poll_brightness_once()`
- `250 ms`: `MediaService.start()`
- `400 ms` / `900 ms`: `_apply_taskbar_overrides()`
- `600 ms`: `_reposition_and_blur()`
- `1100 ms`: Spotlight app index build & Windows avatar cache
- `8000 ms`: automatic GitHub Releases update check (`WinBar-UpdateCheck` thread)

### Secondary Timers (Active Only When Needed)
- `ThemeWatcher`: `1500 ms`
- Taskbar clip timer (`_tb_clip_timer`): `500 ms` (worker thread `_tb_clip_thread`)
- `SystemStatsPopup`: `1500 ms` (only while open)
- `CalendarPopup`: `1000 ms` (only while open)
- `_SpinningDisc`: `45 ms` (paused when hidden or paused)
- `_MarqueeTitle`: `35 ms` (only while hovering overflowing title)
- `MacPopup._outside_timer`: `30 ms` (only while popup open)

### Memory & Optimization Notes
- `README.md` reports **~77–105 MB idle RAM** and **~0% idle CPU** (Windows 11, popups closed).
- Popups, `SpotlightPopup`, and `SettingsWindow` are lazy-loaded.
- Pillow is excluded from dependencies and PyInstaller bundles.
- `icons.py` caches rendered pixmaps.
- Measured real-hardware latency improvements recorded in `AUDIT_REPORT.md`: Bluetooth status query dropped from `820.0 ms` (broken PowerShell) to `116.1 ms` (WinRT); Bluetooth popup open UI-thread blocking dropped from `820.0 ms` to `0 ms` (async); Wi-Fi status query dropped from `48.8 ms` to `39.0 ms`.

### Cleanup & Lifecycle
- `WinBarWindow.cleanup()` tears down AppBar reservation, taskbar clip region, timers, hotkey, and tray icon.
- Registered with `atexit`, `SIGINT`/`SIGTERM`, and the outer `sys.excepthook` wrapper in `winbar.py`.
- Detached `--restore-watchdog` process provides out-of-process taskbar region recovery on force-kill/crash.

---

## 12. Installation and Distribution

### Build Modes
1. **From source**: `run_winbar.bat` or `.venv\Scripts\pythonw.exe winbar.py`.
2. **PyInstaller folder bundle (`WinBar.spec`)**: Produces `dist\WinBar\WinBar.exe` + `_internal\`, bundles `assets/`, excludes `PIL`/`Pillow`, uses UPX and `console=False`.
3. **PyInstaller portable single-file (`WINBAR_PORTABLE=1` with `WinBar.spec`)**: Reuses the exact same `HIDDEN_IMPORTS` list (including `radio_service`, `diagnostics`, `styles`) producing `dist\WinBar-Portable.exe`.
4. **Inno Setup 6 installer (`installer/WinBar.iss`)**: Per-user install (`PrivilegesRequired=lowest`, `{localappdata}\Programs\WinBar`), `lzma2/max` solid compression, optional desktop icon and `HKCU\...\Run` autostart, `taskkill` + `*.log` cleanup + `HKCU\...\Run` removal on uninstall. Output: `dist\installer\WinBar-Setup-v2.0.3.exe`.

### Unified Build Configuration
Both folder and portable builds are driven from `WinBar.spec` (via `WINBAR_PORTABLE=1` in `.github/workflows/release.yml`), eliminating hidden-import drift between editions. Enforced by `tests/test_stability_packaging.py`.

### In-App Auto-Updater (`winbar/services/update_service.py`, `update_job.py`, `assets/update-portable.ps1`)
- Polls `https://api.github.com/repos/harshverma-25/Win-Mac-Bar/releases/latest` at most every `12 h` (`AUTO_CHECK_INTERVAL_SEC = 43200`).
- Detects install mode: `"installed"` (`unins000.exe` or `_internal` present), `"portable"` (frozen single-file), or `"source"`.
- Security/integrity checks before executing any downloaded asset:
  1. HTTPS scheme and `.exe` extension enforced.
  2. Streamed download with cancellation support, `100 KB` min and `1 GB` max bounds, exact `Content-Length` / release `size` match.
  3. SHA-256 `digest` match when provided by GitHub Releases.
  4. `is_windows_executable()` validates DOS (`MZ`), PE (`PE\0\0`), machine architecture (`x86`/`x64`/`ARM64`), section count & bounds.
- Apply behavior:
  - **Installed**: Launches downloaded installer with `["/SILENT", "/CLOSEAPPLICATIONS"]` (`shell=False`).
  - **Portable**: Stages `assets/update-portable.ps1`, writes `request.json`, waits up to `10 s` for `ready` flag before quitting. Helper holds parent process handle, waits up to `120 s` for exit, swaps executables atomically with `[IO.File]::Replace()` keeping a rollback backup, relaunches, and rolls back if replacement/launch fails.

### CI & Release Workflows
- **CI (`.github/workflows/ci.yml`)**: On push/PR to `main` (`windows-latest`, Python 3.14): installs `requirements.txt` + `ruff`, runs `ruff check winbar tests --output-format=concise`, runs `QT_QPA_PLATFORM=offscreen python -B -m unittest discover -s tests -v`.
- **Release (`.github/workflows/release.yml`)**: On `v*` tag push: verifies version parity across Git tag, `winbar.__version__`, and `installer/WinBar.iss`, runs regression tests, builds folder bundle + portable exe + Inno installer, verifies both artifacts exist and are `>= 1 MB`, uploads via `softprops/action-gh-release@v2`.
- **Local quality script (`scripts/check_quality.ps1`)**: Windows PowerShell 5.1 compatible; accepts `lint`, `types`, `complexity`, `deadcode`, `test`, or `all`.

---

## 13. Testing and Stability

### Test Suite (11 Files, 101 Test Methods)
Run command (PowerShell 5.1):
```powershell
$env:QT_QPA_PLATFORM = "offscreen"
.venv\Scripts\python.exe -B -m unittest discover -s tests -v
```
Or via quality script:
```powershell
.\scripts\check_quality.ps1 test
```

| Test File | Tests | Scope |
| --- | ---: | --- |
| `tests/test_batches_1_4.py` | 4 | Cross-batch regression checks |
| `tests/test_glass_defaults_and_tokens.py` | 6 | Fresh-install glass defaults, saved-value preservation, neutral tint, 7 presets, custom-accent `focus_ring` |
| `tests/test_music_phase1.py` | 5 | Music player & media state checks |
| `tests/test_popup_smoke.py` | 1 | Popup instantiation smoke test |
| `tests/test_portable_helper.py` | 3 | Portable updater script behavior |
| `tests/test_review_batch2.py` | 32 | Core review regression tests |
| `tests/test_review_fixes.py` | 30 | Bugfix regression tests (layout, storage, lifecycle, etc.) |
| `tests/test_settings_unified.py` | 10 | Unified Settings window, 12-widget catalog, presets, drag/drop |
| `tests/test_ui_styles.py` | 3 | Fluent geometry tokens, zero hex literals in `ui/styles.py`, preset/accent styling |
| `tests/test_version_parity.py` | 2 | Version parity between package & installer metadata |
| `tests/test_wifi_bt_native.py` | 5 | Native Wi-Fi & WinRT Bluetooth mocked flows |
| **Total** | **101** | |

### Diagnostics & Error Handling
- Rotating app log: `~/.winbar/winbar.log` (2 MB × 3 backups, thread names included).
- Native crash log: `~/.winbar/crash.log` via `faulthandler.enable(all_threads=True)` (rotated at 2 MB).
- Watchdog log: `~/.winbar/watchdog.log`.
- Structured operation logs (`winbar/services/diagnostics.py`): `op=<name> ok=<bool> elapsed_ms=<n> [win_err=<code>] [detail=<sanitized>]`; passwords and Wi-Fi profile XML are never logged.

### Known Bugs, Limitations & Technical Debt
1. **Missing runtime dependencies in `requirements.txt`**: `winrt-Windows.Devices.Radios`, `winrt-Windows.Devices.Bluetooth`, and `winrt-Windows.Devices.Enumeration` are imported by `radio_service.py` but omitted from `requirements.txt`.
2. **Release portable PyInstaller mismatch**: `.github/workflows/release.yml` omits `--hidden-import winbar.services.radio_service` (plus `diagnostics` and `styles`).
3. **WMI brightness COM mode error**: `get_brightness()` has triggered `0x8001010e` (`RPC_E_CHANGED_MODE`) in `~/.winbar/crash.log` on thread-pool threads.
4. **Dead widget code**: `winbar/bar_window.py` still contains `elif wid == ...` branches for the 12 removed standalone widgets; their popup classes remain in `popups/items.py` and `popups/extras.py`.
5. **Monolithic files**: `settings_window.py` (`3893` lines), `bar_window.py` (`2919` lines), and `popups/items.py` (`2505` lines) carry substantial UI + orchestration complexity.
6. **Broad exception handling**: Legacy helpers across `winbar/` still contain broad `except Exception` / silent `pass` blocks (`AUD-035`).
7. **`ctypes.windll` holdover**: `winbar/services/taskbar_service.py` line 46 still uses `ctypes.windll.gdi32` instead of an isolated `ctypes.WinDLL("gdi32")`.
8. **Stale documentation**: `README.md` still advertises "25+ Customizable Widgets" and Overflow (`•••`); `docs/AI_CONTEXT.md` still references version `2.0.2` and the old PowerShell WinRT bridge; `AUDIT_REPORT.md` lists older `RADIUS_POPUP = 12` / `RADIUS_PILL = 999` values.
9. **Pending live-hardware QA**: Switching between two saved Wi-Fi networks, new-network WPA2/WPA3 password flow (valid & invalid), live Bluetooth pairing PIN/consent & cancel, headphone/keyboard/mouse reconnect, mixed-DPI multi-monitor hot-plug, Explorer restart recovery, Narrator accessibility, and non-English Windows locales.

---

## 14. Architecture Diagrams

### 14.1 Overall Application Architecture
```mermaid
flowchart TD
    Entry["winbar.py (Entry Point & Logging)"]
    Cfg["ConfigManager (~/.winbar/config.json)"]
    Theme["theme.py + ThemeWatcher + ui/styles.py"]
    Bar["WinBarWindow (bar_window.py)"]
    AppBar["AppBarController (appbar.py)"]
    Popups["Popups (ControlCenter, Media, Spotlight, Calendar, Extras)"]
    Settings["SettingsWindow (settings_window.py)"]
    Pool["QThreadPool & Worker Threads"]
    Media["MediaService + BuiltInMusicPlayer"]
    Sys["Services (native_wifi, radio_service, system_info, taskbar_service, spotlight_service, update_service)"]
    Win["Windows OS (Win32, DWM, WinRT, UIA, Registry, COM)"]

    Entry --> Cfg
    Entry --> Bar
    Cfg -->|"keys_changed / changed"| Bar
    Cfg -->|"keys_changed / changed"| Settings
    Theme --> Bar
    Theme --> Popups
    Theme --> Settings
    Bar --> AppBar
    Bar --> Popups
    Bar --> Settings
    Bar --> Pool
    Bar --> Media
    Popups --> Sys
    Pool --> Sys
    AppBar --> Win
    Media --> Win
    Sys --> Win
```

### 14.2 Application Startup Flow
```mermaid
sequenceDiagram
    participant OS as Windows
    participant Main as winbar.py
    participant Life as native_lifecycle.py
    participant Qt as QApplication
    participant Cfg as ConfigManager
    participant Bar as WinBarWindow

    OS->>Main: Launch WinBar
    Main->>Main: Check "--restore-watchdog" arg
    Main->>Main: Suppress child console windows
    Main->>Main: Setup rotating winbar.log & faulthandler crash.log
    Main->>Life: acquire_single_instance()
    alt Already running
        Life-->>Main: None
        Main-->>OS: Exit 0
    end
    Main->>Qt: Init QApplication (PassThrough DPI) & load assets/fonts
    Main->>Cfg: Load & sanitize ~/.winbar/config.json
    Main->>Bar: Create WinBarWindow(config)
    Main->>Main: Register atexit, excepthook, SIGINT/SIGTERM cleanup
    Main->>Bar: show()
    Bar->>Bar: Start 500 ms master scheduler
    Bar-->>Bar: Delayed startup (Media 250ms, Taskbar 400ms, Index 1100ms, Update 8000ms)
    Main->>Qt: exec() event loop
```

### 14.3 Widget Lifecycle
```mermaid
flowchart LR
    Cat["WIDGET_CATALOG (12 widgets)"] --> San["ConfigManager._sanitize()"]
    San --> Zones["Layout Zones: left / right / disabled"]
    Zones --> Build["WinBarWindow builds active items"]
    Build --> Center{"wid == clock?"}
    Center -->|Yes| Island["Dead-Center Clock Island"]
    Center -->|No| Side["Left or Right Group"]
    Island --> Tick["500 ms Scheduler & Signals"]
    Side --> Tick
    Tick --> Click["User Click / Hotkey"]
    Click --> Lazy["Lazy-create MacPopup subclass"]
    Lazy --> Work["Async Worker (with _closed & _req_seq guards)"]
    Work --> UI["Update Popup UI"]
    UI --> Close["Close / Dispose / Ignore Stale Results"]
```

### 14.4 Configuration Update Flow
```mermaid
sequenceDiagram
    participant User as User
    participant SW as SettingsWindow
    participant Cfg as ConfigManager
    participant Store as storage.py
    participant Disk as ~/.winbar/config.json
    participant Bar as WinBarWindow
    participant Pop as Open Popups

    User->>SW: Change setting / drag widget / select preset
    SW->>Cfg: update(...) or set_layout(...)
    Cfg->>Cfg: _sanitize() & compute dirty keys
    Cfg->>Store: atomic_write_text() (temp + fsync + .bak + replace)
    Store->>Disk: Atomic commit
    Cfg-->>Bar: emit keys_changed(data, dirty) & changed(data)
    Cfg-->>SW: emit keys_changed / changed
    Bar->>Bar: Refresh only affected bar state/theme/layout
    Bar->>Pop: apply_theme() if open
```

### 14.5 Native Windows Integration
```mermaid
flowchart TD
    App["WinBar Services & Window Layer"]

    App --> W32["Win32 DLLs (ctypes)"]
    App --> WRT["WinRT (in-process)"]
    App --> COM["COM / WMI / Core Audio"]
    App --> REG["Windows Registry (winreg)"]
    App --> UIA["UI Automation"]
    App --> SUB["Subprocess & ms-settings Fallbacks"]

    W32 --> W32D["user32, kernel32, gdi32, shell32, dwmapi, ole32, wlanapi, iphlpapi, bthprops"]
    WRT --> WRTD["Media.Control, Storage.Streams, Devices.Radios, Devices.Bluetooth, Devices.Enumeration"]
    COM --> COMD["pycaw (volume & mixer), WbemScripting.SWbemLocator (brightness)"]
    REG --> REGD["HKCU Run, Theme/Accent, Taskbar Prefs, Privacy ConsentStore"]
    UIA --> UIAD["Shell_TrayWnd XAML Bridge & SetWindowRgn Pill Clipping"]
    SUB --> SUBD["powershell (portable update), explorer, taskmgr, shutdown, snippingtool, powercfg, ms-settings:*"]
```

