# WinBar — Phase 1 QA & Engineering Audit Report

> **Audit Mode:** Phase 1 complete · **Phase 2 fixes applied (7 commits, 31 issues resolved).**
>
> **Environment Audited:** Windows 11 Home Single Language (`26H2`, Build `26300.10253`, `1536×864` @ `125%` DPI, single monitor), Python `3.14.2`, PyQt6 `6.12.1`, `comtypes 1.5.0`, `pycaw 20260927`, `yt-dlp 2026.12.12`, commit `ca86674` (`v1.0.4`).

---

## Phase 2 Fix Status (2026-12-21)

| Commit | Fixed IDs | Summary |
| --- | --- | --- |
| `b7de5c5` | `AUD-001`, `AUD-017`, `AUD-018`, `AUD-019`, `AUD-020` | Unified relative-path `WinBar.spec` (tracked in git) with all 11 lazy/UI/service hidden imports, `%~dp0` `.bat` scripts, CI on Python `3.14` without unused `pillow`, pinned `requirements.txt`, Inno Setup `[UninstallRun]` + unconditional `Run\WinBar` cleanup, and `README.md` updated to `v1.0.4`. |
| `3038f98` | `AUD-002`, `AUD-008`, `AUD-009`, `AUD-010`, `AUD-036` | Replaced unsafe `QTimer.singleShot` in Spotlight `play <song>` with `pyqtSignal`, delayed `Restart WinBar` past mutex release + `CloseHandle(mutex)`, validated/clamped all new config keys + `utf-8-sig` BOM support, and stopped `BufferedMedia` from resetting per-track retry cap. |
| `7b5fcee` | `AUD-004`, `AUD-005` | Added `QMessageBox` confirmation dialogs for `Restart PC`, `Shut Down PC`, `Empty Recycle Bin`, and `Restart Explorer`; `_apply_tb()` now checks return values, reverts toggles on failure, and shows amber UCPD/access-denied warning. |
| `0502bb4` | `AUD-006`, `AUD-007`, `AUD-014`, `AUD-015`, `AUD-024`, `AUD-025` | Moved UIA taskbar clipping onto a single persistent background COM thread (`500ms` interval) and removed double-apply, preserved `preset`/`accent_color` in `_check_adaptive_contrast()`, fixed `CPU 0%` popup readout, deduplicated `VolumePopup` sessions with `CoUninitialize()`, wired live numeric slider readouts, and synced all Taskbar/Spotlight controls on Restore Defaults & Import. |
| `999dfca` | `AUD-003` | Added zero-CPU detached `--restore-watchdog <pid>` (`WaitForSingleObject` on parent PID + `clip_active.flag`) so `Shell_TrayWnd` region is immediately restored even on Task Manager force-kill or hard crash. |
| `eadb5c6` | `AUD-011`, `AUD-012`, `AUD-013`, `AUD-023`, `AUD-026`, `AUD-028`, `AUD-029`, `AUD-037` | Applied `taskbar_hide_clock` on startup/Explorer restart, updated Taskbar size compatibility label, restored secondary monitor taskbars, used `CreateKeyEx` for DND, cached avatar at boot + debounced brightness, read LAN IP via `psutil` without dialing `8.8.8.8`, split `_update_blur_only()` from AppBar geometry updates, and stopped `_scheduler`/`theme_watcher._timer` in `cleanup()`. |
| `4d9e800` | `AUD-030`, `AUD-031`, `AUD-032`, `AUD-033`, `AUD-038` | Added Spotlight `enable_blur` + outside-click dismiss + `"Fetching rates…"` placeholder + removed `"m_time"`, persisted `media_volume`/`media_shuffle`/`media_repeat` in `config.json`, locked thumb/search/stream caches, trimmed 813 dead lines from `items.py`, and fixed Control Center Display gear (`ms-settings:display`) + in-place Mute toggle. |

**Verification:** `py_compile` passed across all modified files; `verify_fixes.py`, `WATCHDOG FORCE-KILL TEST`, and `ITEMS_IMPORT & SPOTLIGHT_FIXES` passed. Remaining feature/architectural items (`AUD-016` persistent clock preference, `AUD-021` full BT WinRT radio, `AUD-022` WinRT Night Light, `AUD-027` native `wlanapi.dll`, `AUD-034` unused font/wallpaper keys, `AUD-035` narrowing remaining broad excepts, `AUD-039` multi-monitor WinBar) are documented below.

---

## Executive Summary

WinBar has strong visual polish and working core widgets, **but there are several real reliability, threading, packaging, and Windows 11 taskbar bugs** hiding behind optimistic UI feedback and broad `except Exception` blocks (`164` broad excepts, `79` silent `pass` swallows).

- **Taskbar registry snapshot recorded before audit (confirmed unchanged after audit):**
  - `ADV\TaskbarAl = 1`, `ADV\TaskbarSi = 1`, `ADV\TaskbarGlomLevel = 0`, `ADV\ShowTaskViewButton = 0`
  - `ADV\TaskbarDa = 1`, `ADV\TaskbarMn = 0`, `ADV\ShowSystrayDateTimeValueName = 0`
  - `SEARCH\SearchboxTaskbarMode = 0`, `RUN\WinBar = "H:\Project\WinBar\.venv\Scripts\pythonw.exe" "H:\Project\WinBar\winbar.py"`
- **Running instance during audit:** None running initially; clean live tests run in isolation without mutating `~/.winbar/config.json` or Windows settings.
- **Counts across all audited items:** Multiple **Critical** packaging/threading/data-safety gaps, **High** UIA performance, taskbar false-success, adaptive-contrast wipeout, and restart-mutex bugs, plus dead code and documentation drift.

---

## Top 10 Fixes (Priority Order)

1. **`AUD-001` (Critical) — Built `.exe` / Installer Missing Lazy-Imported Modules:** `.github/workflows/release.yml`, `build_installer.bat`, and `WinBar.spec` omit `winbar.ui.spotlight_popup`, `winbar.services.spotlight_service`, and `winbar.services.taskbar_service` (plus `media_service`/`local_player` in `.bat`/`.spec`), so packaged builds crash with `ModuleNotFoundError` when opening Spotlight or Taskbar Settings.
2. **`AUD-002` (Critical) — `play <song>` in Spotlight Calls `QTimer.singleShot` From a Daemon Thread:** `winbar/bar_window.py:1529` invokes `QTimer.singleShot(0, ...)` inside a non-Qt Python thread, which is unsafe in PyQt6 and can silently drop playback requests.
3. **`AUD-003` (Critical) — Taskbar Stays Clipped on Hard Crash / Force-Kill:** `taskbar_pill_mode` defaults to `True`, yet restoration only runs in `cleanup()` / `atexit` / `sys.excepthook`. Force-killing `WinBar` (Task Manager, BSOD, power loss) leaves `Shell_TrayWnd` clipped until Explorer or WinBar restarts.
4. **`AUD-004` (Critical) — Destructive Actions Execute Immediately With Zero Confirmation:** `Restart PC`, `Shut Down PC`, and `Empty Recycle Bin` (`SHERB_NOCONFIRMATION`) run instantaneously from Spotlight, `UserPopup` (`Restart…`/`Shut Down…`), and `RecycleBinPopup`, plus `Restart Explorer` in Taskbar Settings.
5. **`AUD-005` (High) — Taskbar UI Reports Green Success Even When Windows Blocks the Write:** `winbar.log` proves `TaskbarDa` (Widgets) fails with `[WinError 5] Access is denied` (Windows 11 UCPD protection), yet `_apply_tb()` ignores return values and displays `● Widgets button updated`.
6. **`AUD-006` (High) — UIA Taskbar Clipper Burns ~2.5% CPU & Blocks the UI Thread:** Measured `avg=17.70ms`, `max=62.81ms` per `_measure_elements()` scan on the main Qt thread every `220ms` (`2.49%` of one core continuously), plus `apply_clip_mode` runs **twice** on combo change.
7. **`AUD-007` (High) — Smart Adaptive Contrast Wipes Out Selected Preset & Accent Color:** `winbar/bar_window.py:1294-1297` passes raw `DARK_TOKENS`/`LIGHT_TOKENS` directly to `_on_theme_changed()`, overriding the user's chosen `preset` and `accent_color` every 3 seconds when `adaptive_contrast=True` (now the **default**!).
8. **`AUD-008` (High) — `Restart WinBar` Races With Single-Instance Mutex:** `_restart_app()` (`bar_window.py:575`) spawns the new process *before* exiting the current one, so the new instance can hit `ERROR_ALREADY_EXISTS` and silently quit.
9. **`AUD-009` (High) — `ConfigManager._sanitize()` Does Not Validate New Keys:** Invalid types like `"taskbar_pill_radius": "notanint"`, `"taskbar_pill_padding": 99999`, `"spotlight_hotkey": "bogus_key"`, `"accent_color": "nothex"`, and `"font_family": 12345` pass through unchanged (confirmed in temp test).
10. **`AUD-010` (High) — YouTube Auto-Retry Resets Forever on Mid-Song `Demuxing failed`:** `winbar.log` shows the same track (`Y7G-tYRzwYY`) failing 3 times ~40s apart because `BufferedMedia` clears `_retry_counts`, resetting the 3-retry limit indefinitely.

---

## Master Findings Table

| ID | Feature | Status | Severity | File & Line | How to Reproduce | Root Cause | Proposed Fix |
| --- | --- | --- | --- | --- | --- | --- | --- |
| AUD-001 | Build / PyInstaller hidden imports | FIXED (`b7de5c5`) | Critical | `.github/workflows/release.yml:32-47`, `build_installer.bat:6-8`, `WinBar.spec:9` | Build exe with `build_installer.bat` or CI; open Spotlight (`Alt+Space`) or Taskbar page | Lazy imports (`spotlight_popup`, `spotlight_service`, `taskbar_service`) are missing from `--hidden-import`; `build_installer.bat` and `WinBar.spec` also omit `media_service`/`local_player` | Unify build on a relative-path `WinBar.spec` listing every lazy module |
| AUD-002 | Spotlight `play <song>` | FIXED (`3038f98`) | Critical | `winbar/bar_window.py:1520-1532` | Open Spotlight, type `play tose naina`, press Enter | `QTimer.singleShot(0, ...)` called from plain `threading.Thread` (no Qt event loop) | Emit a `pyqtSignal(object)` from worker thread to UI slot |
| AUD-003 | Taskbar clip recovery after crash | FIXED (`999dfca`) | Critical | `winbar/bar_window.py:1803-1814`, `winbar.py:98-115` | Enable `Floating pill` mode, then End Task `pythonw.exe` in Task Manager | No `SetWindowRgn` watchdog/marker or console ctrl handler; only `atexit`/`excepthook` run | Write a small `~/.winbar/clip_state.json` marker or run a minimal detached guard / check & warn, and reconsider keeping `taskbar_pill_mode=False` by default |
| AUD-004 | Power / Recycle Bin / Explorer safety | FIXED (`7b5fcee`) | Critical | `winbar/popups/items.py:1532-1534`, `winbar/bar_window.py:1553-1570`, `winbar/popups/extras.py:324`, `winbar/services/system_info.py:1032`, `winbar/settings_window.py:787` | Click `Shut Down…`, `Restart…`, `Empty Recycle Bin`, or `Restart Explorer` | Executes immediately with zero confirmation dialog; `empty_recycle_bin()` passes `SHERB_NOCONFIRMATION` (`0x7`) | Add `QMessageBox` confirmation prompt before destructive actions |
| AUD-005 | Taskbar `_apply_tb` false success | FIXED (`7b5fcee`) | High | `winbar/settings_window.py:799-808`, `winbar/services/taskbar_service.py:462-466` | Toggle **Widgets button** in Settings → Taskbar and inspect `~/.winbar/winbar.log` | `_apply_tb()` ignores boolean/None return value; `winbar.log` proves `TaskbarDa` raises `[WinError 5] Access is denied` while UI shows green `● Widgets button updated` | Return `bool` / error text from `taskbar_service` functions and show red/amber failure state in UI + revert toggle |
| AUD-006 | Taskbar UIA clipper CPU & UI lag | FIXED (`0502bb4`) | High | `winbar/services/taskbar_service.py:207-360`, `winbar/bar_window.py:1464-1495`, `winbar/settings_window.py:708-714` | Enable `Floating pill` or `Hide right-side tray`; monitor CPU & frame pacing | Full UIA tree scan runs on the **UI thread** every `220ms` (`avg=17.70ms`, `max=62.81ms`, `2.49%` single-core CPU); switching Trim mode also invokes `apply_clip_mode` **twice** | Move UIA scan onto a background thread (or `SetWinEventHook`), skip double-apply, widen fallback interval to `500–750ms` when idle |
| AUD-007 | Smart adaptive contrast wipes theme | FIXED (`0502bb4`) | High | `winbar/bar_window.py:1273-1300` | Pick any Surface style (e.g. `Aurora Frost`) or Accent color with `Appearance=Auto` and `Smart adaptive contrast=ON` | `_check_adaptive_contrast()` replaces `self.tokens` directly with raw `DARK_TOKENS`/`LIGHT_TOKENS`, discarding preset and accent; also calls `screen.grabWindow(0, ...)` every 3s on UI thread and samples active window titlebar, not wallpaper | Pass `is_dark` through `build_tokens(preset, "dark" if want_dark else "light", accent_pref)` and sample wallpaper/desktop or throttle |
| AUD-008 | Tray `Restart WinBar` mutex race | FIXED (`3038f98`) | High | `winbar/bar_window.py:575-582`, `winbar.py:67-71` | Click tray icon → **Restart WinBar** | Spawns new process *before* exiting old process; new instance hits `WinBar_SingleInstance_Mutex_v1` (`ERROR_ALREADY_EXISTS`) and exits silently | Launch via tiny delayed helper (`ping`/PowerShell) or release mutex handle before spawning child |
| AUD-009 | `ConfigManager._sanitize()` gaps | FIXED (`3038f98`) | High | `winbar/config.py:182-222` | Put `"taskbar_pill_radius": "notanint"`, `"taskbar_pill_padding": 99999`, `"spotlight_hotkey": "bogus_key"`, `"accent_color": "nothex"` in `config.json` | New keys (`taskbar_pill_radius`, `taskbar_pill_padding`, `spotlight_hotkey`, `accent_color`, `font_family`) are never validated/clamped; `int("notanint")` later crashes `_tick_taskbar_clip` | Validate and clamp all keys inside `_sanitize()` |
| AUD-010 | Music player mid-song retry loop | FIXED (`3038f98`) | High | `winbar/services/local_player.py:800-915` | Stream YouTube tracks that stall mid-playback (e.g. `Y7G-tYRzwYY` in `winbar.log` at `10:06:06`, `10:06:54`, `10:07:30`) | `BufferedMedia` immediately clears `_retry_counts[track.ref]`, so a track that drops every ~40s retries indefinitely | Only reset `_retry_counts` after e.g. 15–30s of uninterrupted playback or cap total retries per track |
| AUD-011 | `taskbar_hide_clock` unused in `bar_window.py` | FIXED (`eadb5c6`) | Medium | `winbar/bar_window.py:1453-1481` | Set `taskbar_hide_clock=True` in `config.json` and restart Explorer or WinBar | `dirty` checks `taskbar_hide_clock`, but `_apply_taskbar_overrides()` ignores it completely | Call `tb.set_clock_visible(False)` when enabled (and consider re-applying on `WM_TASKBAR_CREATED`) |
| AUD-012 | `TaskbarSi` (Small taskbar) unreliable on Win11 | FIXED (`eadb5c6`) | Medium | `winbar/services/taskbar_service.py:432-447`, `winbar/settings_window.py:667-676` | Select `Small` taskbar size in Settings → Taskbar | Modern Windows 11 builds (`22H2`–`26H2`) ignore `TaskbarSi` natively even after Explorer restart; UI still shows green success | Add honest compatibility note (requires supported Win11 build / Explorer restart) or verify actual taskbar height after restart |
| AUD-013 | Taskbar clipper ignores secondary monitors | FIXED (`eadb5c6`) | Medium | `winbar/services/taskbar_service.py:157-159`, `280-355` | Connect a 2nd monitor and enable `Floating pill` or `Hide right-side tray` | Only queries `Shell_TrayWnd` (primary); `Shell_SecondaryTrayWnd` is never clipped | Enumerate `Shell_SecondaryTrayWnd` and clip each monitor's taskbar |
| AUD-014 | `_restore_taskbar_defaults()` & `_sync_all_controls()` incomplete | FIXED (`0502bb4`) | Medium | `winbar/settings_window.py:810-832`, `1415-1445` | Change Alignment/Search/Combine/Pill sliders, then click `Restore Windows Defaults` or `Import…` | `_restore_taskbar_defaults()` does not reset `cb_tb_align`, `cb_tb_search`, `cb_tb_combine`, `sl_tb_rad`, `sl_tb_pad`; `_sync_all_controls()` skips all Taskbar and Spotlight controls | Sync all combos, sliders, and toggles in both methods |
| AUD-015 | Settings sliders missing live numeric readouts | FIXED (`0502bb4`) | Medium | `winbar/settings_window.py:718-738`, `879-902`, `576-588` | Drag `Pill corner radius`, `Pill side padding`, `Corner radius`, or `Font size` | `right_lbl` is static text set once at widget creation (`10px`, `16 px`, `15 px`) and never updates while dragging | Store `right_lbl` and update it inside the slider callback |
| AUD-016 | `Taskbar` page `ToggleSwitch` / `Restore` ignores `taskbar_hide_clock` revert on quit | PARTIAL | Medium | `winbar/bar_window.py:1803-1814` | Quit WinBar with `taskbar_hide_clock=True` | `cleanup()` restores `SetWindowRgn` clip only, leaving Windows clock hidden (`ShowSystrayDateTimeValueName=0`) | Document persistent registry settings clearly vs transient clip mode (or restore option) |
| AUD-017 | Hardcoded local paths in build/launch scripts | FIXED (`b7de5c5`) | Medium | `build_installer.bat:3`, `WinBar.spec:5,8,35`, `run_winbar.bat:2` | Run scripts on another PC or directory | Hardcoded `h:\Project\WinBar\...` paths break on any other machine | Use `%~dp0` in `.bat` files and `SPECPATH` / relative paths in `WinBar.spec` |
| AUD-018 | CI Python version & unused `pillow` dep | FIXED (`b7de5c5`) | Medium | `.github/workflows/release.yml:21,26`, `requirements.txt:1-7` | Compare CI vs local dev | CI builds with **Python 3.12** while local dev uses **Python 3.14.2**; CI installs `pillow` even though zero `.py` files import it; `winrt-*` and `yt-dlp` are unpinned in `requirements.txt` | Align CI Python version with tested version, drop `pillow`, and pin known-good min/max bounds |
| AUD-019 | `README.md` version & feature drift | FIXED (`b7de5c5`) | Medium | `README.md:6,11,16` vs `winbar/__init__.py:3`, `installer/WinBar.iss:3` | Compare README download link & tabs with code | README links `WinBar-Setup-v1.0.1.exe` (actual: `v1.0.4`), says `"Single macOS Glass Theme"` (actual: 7 presets), and lists old tabs (`Layout, Appearance, Widgets, System`) | Update `README.md` to match `v1.0.4`, current tabs, Taskbar/Spotlight/Music features |
| AUD-020 | Installer uninstall leaves running WinBar / manual autostart | FIXED (`b7de5c5`) | Medium | `installer/WinBar.iss:42-47` | Enable `Launch at login` inside WinBar Settings (without installer task), then uninstall | No `[UninstallRun]` to terminate running `WinBar.exe` / restore taskbar clip; `uninsdeletevalue` only runs if `autostart` task was selected at install | Add `[UninstallRun]` close hook and unconditional `HKCU\...\Run\WinBar` cleanup on uninstall |
| AUD-021 | `Bluetooth` tile & widget are launch-only | STATIC/FAKE | Medium | `winbar/bar_window.py:1620-1621`, `winbar/popups/items.py:403-404` | Click Bluetooth icon in bar or Control Center | Hardcoded `"Devices"` subtitle, `active=False`; cannot detect BT radio state, paired devices, or toggle BT — only opens `ms-settings:bluetooth` | Implement real WinRT `Radio` / Bluetooth device state or label clearly as `"Settings…"` |
| AUD-022 | Control Center `Night Light`, `Screen Mirroring`, `Wi-Fi` row are shortcuts only | PARTIAL | Medium | `winbar/popups/items.py:400-450` | Click `Wi-Fi`, `Night Light`, or `Screen Mirroring` in Control Center | Clicking `Wi-Fi` row opens Windows Settings instead of toggling/scanning; `Night Light` has no on/off state (also uses `kbd_brightness` icon!); `Spotify` idle card hardcodes `"Spotify"` even if uninstalled | Add inline Wi-Fi toggle/expand, use proper moon/sun icon for Night Light, and hide Spotify branding if absent |
| AUD-023 | `set_dnd_state()` toggles `ToastEnabled`, not Win11 Focus/DND | FIXED (`eadb5c6`) | Medium | `winbar/services/system_info.py:407-430`, `winbar/popups/items.py:424-434` | Toggle Focus / DND icon | Uses `OpenKey` (fails if missing instead of `CreateKeyEx`) and sets legacy `ToastEnabled=0` rather than Win11 Focus Assist / DND state; Control Center also flips UI optimistically even on failure | Use `CreateKeyEx`, check return value before flipping UI, and note toast-suppression vs Win11 Focus |
| AUD-024 | `SystemStatsPopup` always shows `CPU 0%` on open | FIXED (`0502bb4`) | Medium | `winbar/services/system_info.py:727-741`, `winbar/bar_window.py:1178` | Enable `System Stats`, wait for bar poll, click popup | `psutil.cpu_percent(interval=None)` returns `0%` when called twice within `<1ms` (confirmed: `get_system_stats_detail()` returned `'cpu': '0%'`) | Cache last sampled CPU % from `_poll_fast()` instead of re-calling `cpu_percent(interval=None)` |
| AUD-025 | `VolumePopup` duplicates apps & leaks COM init | FIXED (`0502bb4`) | Medium | `winbar/services/system_info.py:865-890`, `winbar/popups/items.py:824-832` | Open Volume popup while Brave is playing audio | Confirmed returning two separate `Brave` rows (`pid=50748`, `pid=6924`); worker calls `comtypes.CoInitialize()` without matching `CoUninitialize()`; `set_app_session_volume` enumerates all sessions on UI thread per drag pixel | Group/merge or label sessions, call `CoUninitialize()` in `finally`, and cache session refs |
| AUD-026 | Blocking calls on UI thread | FIXED (`eadb5c6`) | Medium | `winbar/services/system_info.py:255,468,1018,1103`, `winbar/popups/items.py:481`, `winbar/popups/extras.py:306,337` | Open Recycle Bin (`135.7ms`), Power Plan (`59.9ms`), drag Brightness slider (`251.6ms` WMI init), or first render User Avatar (`55.1ms` `whoami`) | Synchronous COM/subprocess calls block Qt event loop during interaction | Move to `QThreadPool` / worker threads with debouncing for brightness slider |
| AUD-027 | `netsh` Wi-Fi parsing breaks on non-English Windows | PARTIAL | Medium | `winbar/services/system_info.py:280-346` | Run on non-English Windows locale | Regex parses English words `"State"`, `"SSID"`, `"Signal"`, `"connected"`, `"disconnected"` | Replace with native `wlanapi.dll` via `ctypes` |
| AUD-028 | `get_local_ip()` dials `8.8.8.8:80` every poll | FIXED (`eadb5c6`) | Low | `winbar/services/system_info.py:268-274` | Disconnect internet / inspect `net_traffic` | Opens UDP socket to `8.8.8.8:80` every `net_traffic` (2s) & network (8s) poll; fails when offline/no default route | Read active interface IP via `psutil.net_if_addrs()` instead of connecting to external IP |
| AUD-029 | `reposition_and_blur()` spams Win32 during slider drags | FIXED (`eadb5c6`) | Medium | `winbar/bar_window.py:1439-1440`, `707-747` | Drag **Opacity** or **Blur strength** slider | Calls `SHAppBarMessage(ABM_QUERYPOS/ABM_SETPOS)` + `DwmSetWindowAttribute` on every slider pixel | Split geometry/AppBar registration from blur/opacity paint updates |
| AUD-030 | `SpotlightPopup` gaps: blur, FX empty state, `m_time`, `Tab` | FIXED (`4d9e800`) | Low | `winbar/ui/spotlight_popup.py:280-326`, `winbar/services/spotlight_service.py:363,454-468` | Open Spotlight with `popup_blur=True`, type `100 usd to inr` on cold cache, or press `Tab` | `show_spotlight_centered()` skips `apply_acrylic_blur` and `_outside_timer`; cold FX cache returns `None` (shows Google fallback instead of `"Fetching rates…"`); `_TIME_TO_S` has dead key `"m_time"`; `Tab` completes ghost/next row rather than toggling quick-action hint | Add blur/timer in `show_spotlight_centered()`, emit loading placeholder for FX, remove `"m_time"`, align `Tab` hint text |
| AUD-031 | `BuiltInMusicPlayer` does not persist volume/shuffle/repeat | FIXED (`4d9e800`) | Low | `winbar/services/local_player.py:330-332` | Change player volume/shuffle/repeat and restart WinBar | Stored only in memory (`_volume=85`, `_shuffle=False`, `_repeat_mode="off"`) | Persist in `config.json` |
| AUD-032 | Unsynchronized caches in `local_player.py` & `media_popup.py` | FIXED (`4d9e800`) | Low | `winbar/services/local_player.py:30-31`, `winbar/ui/media_popup.py:35,384,545` | Search/play quickly while closing `MediaPopup` | `_STREAM_CACHE`, `_SEARCH_CACHE`, and `_THUMB_CACHE` mutated across threads without locks; `sip.isdeleted(self)` check before `.emit()` has a tiny TOCTOU race | Guard caches with `threading.Lock` and catch `RuntimeError` on emit |
| AUD-033 | Dead / duplicate code bloating repo (~950 lines) | FIXED (`4d9e800`) | Low | `winbar/popups/items.py:119,134,1070,1553` | Search references to `items.MediaPopup`, `items.SearchPopup`, `_ControlTile`, `SmoothSlider` | Replaced by `winbar/ui/media_popup.py`, `winbar/ui/spotlight_popup.py`, `_CCRowButton`, `CapsuleSlider`, but old classes remain | Remove dead classes after confirming zero external imports |
| AUD-034 | Unused config keys (`font_family`, `preview_wallpaper`) | STATIC/FAKE | Low | `winbar/config.py:82-84` | Open all 6 Settings pages looking for Font family or preview wallpaper picker | Saved in `DEFAULT_CONFIG` and `config.json` with no UI controls anywhere in `SettingsWindow` | Add UI controls or drop unused keys |
| AUD-035 | Broad `except Exception` & silent `pass` overuse | PARTIAL | Medium | Across repo (`164` broad excepts, `79` silent `pass`) | Inspect `winbar/services/system_info.py` (`55`/`25`), `appbar.py` (`12`/`11`), `bar_window.py` (`12`/`9`) | Errors are silently discarded instead of logged/surfaced | Narrow exception types and log unexpected failures at `DEBUG`/`WARNING` |
| AUD-036 | `config.json` UTF-8 BOM treated as corrupt | FIXED (`3038f98`) | Low | `winbar/config.py:225-239` | Save `config.json` with UTF-8 BOM (confirmed in temp test) | Uses `encoding="utf-8"` instead of `"utf-8-sig"`, backing up valid JSON as corrupt | Open with `encoding="utf-8-sig"` |
| AUD-037 | `winbar.py` mutex & `cleanup()` timer shutdown | FIXED (`eadb5c6`) | Low | `winbar.py:67-71`, `winbar/bar_window.py:1803-1834` | Launch 2nd copy of WinBar; quit during active tick | 2nd copy exits silently with no notice/focus; `cleanup()` doesn't stop `_scheduler` or `theme_watcher._timer` | Stop all timers in `cleanup()` and close mutex handle cleanly |
| AUD-038 | `ControlCenterPopup` minor UX quirks | FIXED (`4d9e800`) | Low | `winbar/popups/items.py:487,507` | Click gear next to Display slider or Mute circle next to Sound slider | Gear icon opens **WinBar Settings** (not Display Settings); Mute button closes the entire Control Center popup | Update tooltip/icon or target, and keep Control Center open on mute toggle |
| AUD-039 | Single-monitor bar only | PARTIAL | Low | `winbar/bar_window.py:708-710` | Connect a 2nd monitor | Hardcoded to `QGuiApplication.primaryScreen()`; no display target selector | Add screen selector (`Primary` / specific monitor) |
| AUD-040 | `get_active_app_info()` ignores WinBar & Settings cleanly, minor fallback | PASS | Low | `winbar/services/system_info.py:610-638` | Focus Brave/VS Code/Settings | Verified returning `('Brave', 66860)` in `0.2ms` | No change needed |

---

## Step-by-Step Checklist Matrices

### A. All 25 Widgets (`WIDGET_CATALOG`)

| # | Widget ID | Default Zone | Status | Evidence / Notes |
| --- | --- | --- | --- | --- |
| 1 | `active_app` | Left | PASS | Verified `get_active_app_info()` -> `('Brave', 66860)` in `0.2ms`; actions menu works via `window_action()` |
| 2 | `user` | Left | PARTIAL | Avatar verified (`55.1ms` sync `whoami` on first call); `Restart…`/`Shut Down…` lack confirmation (`AUD-004`, `AUD-026`) |
| 3 | `media` | Left | PARTIAL | Dynamic 4-mode bar + spinning disc + equalizer + SMTC + local + YT work; mid-song retry loop bug (`AUD-010`) & unpersisted prefs (`AUD-031`) |
| 4 | `sys_stats` | Right | FAIL | Bar readout works (`CPU 30% RAM 93%`), but popup reports `CPU 0%` (`AUD-024`) |
| 5 | `dnd` | Right | PARTIAL | Toggles `ToastEnabled`, NOT Win11 Focus Assist; uses `OpenKey` instead of `CreateKeyEx` (`AUD-023`) |
| 6 | `bluetooth` | Right | STATIC/FAKE | Only opens `ms-settings:bluetooth`; no radio state or device list (`AUD-021`) |
| 7 | `volume` | Right | PARTIAL | Master slider works; app mixer duplicates `Brave` & leaks `CoInitialize` (`AUD-025`) |
| 8 | `battery` | Right | PASS | Verified `BatteryStatus(has_battery=True, percent=80, charging=True, plugged_in=True)` in `0.0ms` |
| 9 | `wifi` | Right | PARTIAL | Verified connected SSID/signal/IP & scan (`147.9ms`/`164.0ms`); English `netsh` parsing (`AUD-027`); `connect_wifi` silent on failure |
| 10 | `search` | Right | PARTIAL | Two-column UI, math/units/fuzzy/native icons work; `play <song>` unsafe thread call (`AUD-002`); blur/FX/Tab gaps (`AUD-030`) |
| 11 | `overflow` | Right | PASS | Lists `layout.overflow` items and triggers `_open_popup_for` cleanly |
| 12 | `control_center` | Right | PARTIAL | Sliders & Keep Awake work; BT static, Wi-Fi/Night Light/Mirroring shortcut-only, Spotify hardcoded, Mute closes popup (`AUD-021`, `AUD-022`, `AUD-038`) |
| 13 | `clock` | Right | PASS | Formatting (12/24h, weekday, date, seconds) & interactive calendar month navigation verified by code trace |
| 14 | `display` | Overflow | PARTIAL | In-process WMI brightness verified (`251.6ms` init, `52%`), synchronous on UI thread during drag (`AUD-026`) |
| 15 | `keep_awake` | Overflow | PASS | Calls `SetThreadExecutionState` with timed countdown + auto-reset on quit |
| 16 | `screenshot` | Overflow | PASS | Launches `ms-screenclip:`, `ms-screensketch:`, `SnippingTool.exe` |
| 17 | `clipboard` | Overflow | PASS | Tracks last 20 text items via `clipboard().dataChanged`, click-to-copy & clear |
| 18 | `timer` | Overflow | PASS | 1s tick via coalesced `_scheduler`, tray notification on completion |
| 19 | `notes` | Overflow | PASS | Auto-saves plain text/markdown to `~/.winbar/notes.md` |
| 20 | `weather` | Overflow | NOT TESTED | Uses `wttr.in/?format=j1` cached locally; verify online/offline manually (see below) |
| 21 | `language` | Off | PASS | Verified `get_input_language() -> 'A'`, `get_installed_layout_count() -> 2` |
| 22 | `net_traffic` | Off | PARTIAL | Verified `psutil.net_io_counters()` (`20.9ms`), but `get_local_ip()` dials `8.8.8.8:80` every poll (`AUD-028`) |
| 23 | `power_plan` | Off | PARTIAL | Verified `powercfg /list` (`59.9ms` sync UI thread); switching not run (ask-first rule) |
| 24 | `recycle_bin` | Off | FAIL | Verified `(5, 5902250)` (`135.7ms` sync UI thread); `Empty` passes `SHERB_NOCONFIRMATION` (`AUD-004`) |
| 25 | `capslock` | Off | PASS | Verified `get_key_locks() -> (False, True)` in `0.2ms` |

### B. Taskbar Page (`winbar/services/taskbar_service.py`)

| Feature | Status | Notes |
| --- | --- | --- |
| Alignment (`Center`/`Left`) | NOT TESTED | Registry write (`TaskbarAl`) traced; left unchanged per snapshot rule |
| Auto-hide taskbar | PASS (read) / NOT TESTED (write) | `get_auto_hide()` verified returning `True` (matches OS state) |
| Search mode (`hidden`/`icon`/`pill`/`box`) | PASS (read) / NOT TESTED (write) | `SearchboxTaskbarMode` read as `0` (`hidden`) |
| Combine mode (`always`/`full`/`never`) | PASS (read) / NOT TESTED (write) | `TaskbarGlomLevel` read as `0` (`always`) |
| Size (`Small`/`Normal`) | PARTIAL | `TaskbarSi` write ignored by modern Win11 builds without ExplorerPatcher; UI always shows green success (`AUD-012`) |
| Task View button | PASS (read) / NOT TESTED (write) | `ShowTaskViewButton` read as `0` |
| **Widgets button (`TaskbarDa`)** | **FAIL** | **Live `winbar.log` proves `[WinError 5] Access is denied` (UCPD block), yet UI reports green success (`AUD-005`)** |
| Chat button (`TaskbarMn`) | PASS (read) / NOT TESTED (write) | `TaskbarMn` read as `0` |
| Clock & date (`ShowSystrayDateTimeValueName`) | PARTIAL | Read as `0`; clock absent in live UIA tree, but `bar_window.py` ignores `taskbar_hide_clock` on startup/Explorer restart (`AUD-011`) |
| Hide right-side tray (UIA clip) | PASS (measure) / FAIL (perf) | Live UIA sees `tray_left=1265`; clips cleanly, but runs `17.7ms` avg on UI thread every `220ms` (`AUD-006`) |
| Floating pill mode (UIA clip) | PASS (measure) / FAIL (crash/perf) | Live UIA sees `app_rc=(591,862,944,910)`; stays clipped on hard crash (`AUD-003`), primary monitor only (`AUD-013`), ~2.5% CPU (`AUD-006`) |
| Restore Windows Defaults | FAIL | Resets registry/region, **misses** syncing `cb_tb_align`, `cb_tb_search`, `cb_tb_combine`, `sl_tb_rad`, `sl_tb_pad` (`AUD-014`) |
| Restart Explorer | PARTIAL | Works via `taskkill /f /im explorer.exe & start explorer.exe`, **no confirmation prompt** (`AUD-004`) |

### C. Settings Pages, Config, Tray & Preview Bar

| Area | Status | Notes |
| --- | --- | --- |
| Menu Bar page + `_MiniBarPreview` | PASS | Drag/drop, move buttons, filter, live preview update cleanly; `Restore Defaults` lacks confirmation |
| Taskbar page | FAIL | See matrix B + static slider readouts (`AUD-015`) + false success (`AUD-005`) |
| Appearance page | FAIL | Adaptive contrast wipes preset/accent (`AUD-007`), slider drag spams AppBar (`AUD-029`), static readouts (`AUD-015`), missing `font_family`/`preview_wallpaper` UI (`AUD-034`) |
| Date & Time page | PASS | Live clock preview updates every 1s and matches bar output |
| Widgets page (Now Playing + Status + Spotlight) | PASS / PARTIAL | Live Now Playing preview + hotkey conflict indicator work; `_sync_all_controls()` skips Spotlight controls (`AUD-014`) |
| General page (Import/Export, Startup, RAM) | PASS | `Export…`/`Import…` and RAM readout work; Import doesn't sync Taskbar/Spotlight controls (`AUD-014`) |
| System Tray icon | FAIL | `Restart WinBar` races single-instance mutex (`AUD-008`); Quit/Settings/Log/Config work |

### D. Stability & Edge Cases

| Check | Status | Evidence |
| --- | --- | --- |
| Missing `config.json` | PASS | Temp test loaded `DEFAULT_CONFIG` (`docked`, `pill_mode=True`) |
| Corrupt `config.json` | PASS | Temp test backed up file to `config.corrupt.<ts>.json` |
| UTF-8 BOM `config.json` | FAIL | Temp test treated valid BOM JSON as corrupt (`AUD-036`) |
| Invalid key types in `config.json` | FAIL | `pill_rad='notanint'`, `pill_pad=99999`, `hotkey='bogus_key'` passed unvalidated (`AUD-009`) |
| Two copies running at once | PARTIAL | Mutex prevents duplicate; 2nd copy exits silently with no notice (`AUD-037`) |
| `requirements.txt` clean venv | PASS | `pip install --dry-run -r requirements.txt` exited `0` on Python `3.14.2` |
| Broad `except` / silent `pass` | FAIL | `164` broad excepts, `79` silent `pass` blocks (`AUD-035`) |
| Multi-monitor / 100%-150% DPI | NOT TESTED | Single monitor (`1536×864`, `125%`) attached during audit |
| No internet / no battery / no BT / sleep-wake / fullscreen | NOT TESTED | Requires manual verification (steps below) |

### E. Build & Release Pipeline

| Check | Status | Evidence |
| --- | --- | --- |
| Version parity (`__init__.py` vs `WinBar.iss` vs `README.md`) | FAIL | Code & `WinBar.iss`: `1.0.4`; `README.md`: `v1.0.1` (`AUD-019`) |
| `build_installer.bat` & `WinBar.spec` portability | FAIL | Hardcoded `h:\Project\WinBar\...` paths (`AUD-017`) |
| Hidden imports parity (`bat` vs `spec` vs `release.yml`) | FAIL | All 3 miss `spotlight_popup`, `spotlight_service`, `taskbar_service`; `bat`/`spec` also miss `media_service`, `local_player` (`AUD-001`) |
| CI Python version vs local dev | FAIL | CI: `3.12`; local dev: `3.14.2`; unused `pillow` installed in CI (`AUD-018`) |
| Installer & Portable exe without Python | NOT TESTED | `dist/installer` does not exist locally (`False`); requires CI build or local Inno Setup run |
| Uninstaller cleanup | PARTIAL | Missing `[UninstallRun]` & unconditional `Run\WinBar` cleanup (`AUD-020`) |

---

## Manual Verification Steps (Items Marked `NOT TESTED`)

1. **Taskbar toggles (Alignment, Auto-hide, Search mode, Combine, Task View, Chat):** Toggle each one in **Settings → Taskbar** and verify visually on the Windows 11 taskbar, then restore to original snapshot (`Al=1, Si=1, Glom=0, TaskView=0, Da=1, Mn=0, Clock=0, Search=0`).
2. **Taskbar `Small` size (requires approval to restart Explorer):** Toggle **Taskbar size → Small**, approve restarting Explorer, check if height shrinks below `48px` on build `26300.10253`.
3. **Weather widget online/offline:** Move `Weather` from Overflow to Right; check live temperature loads, then disconnect Wi-Fi and verify cached readout remains without crashing.
4. **No battery / desktop & no Bluetooth:** Test on a desktop PC (or disable BT radio) to verify battery shows `AC` and Bluetooth icon does not crash.
5. **Sleep / Wake & monitor plug/unplug:** Plug in an external display or change scaling (`100%` / `125%` / `150%`), sleep and resume PC, confirm bar repositions, AppBar reservation stays intact, and taskbar pill re-clips.
6. **Fullscreen apps:** Play a YouTube video or game in fullscreen; confirm WinBar smoothly fades away and reappears cleanly on exit.
7. **Built Installer & Portable `.exe`:** After fixing `AUD-001`/`AUD-017`/`AUD-018`, run CI tag build or local PyInstaller + Inno Setup, test on a clean Windows user/VM without Python, verify Spotlight (`Alt+Space`), Taskbar tab, and uninstall cleanup.
8. **Destructive actions (only with explicit approval):** After adding confirmations (`AUD-004`), test cancelling each dialog (`Restart`, `Shut Down`, `Empty Recycle Bin`, `Restart Explorer`).

---

**Phase 1 complete — stopping here for your approval before making any code changes in Phase 2.**

