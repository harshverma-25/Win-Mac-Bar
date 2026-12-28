# WinBar v2.0.3 — Comprehensive Stability, Maintainability & Performance Improvement Report

> **Date:** 2026-12-28 · **Target Version:** `2.0.3` (no version bump, no commit, no push, no release)
> **Scope:** Phases 1–10 implemented safely with zero live system-setting mutations in automated tests.

---

## 1. Verified Problems & Root Causes

| # | Problem | Root Cause (Verified in Code / Logs) |
| --- | --- | --- |
| 1 | Missing WinRT runtime packages in `requirements.txt` | `winbar/services/radio_service.py` imports `winrt.windows.devices.radios`, `.bluetooth`, and `.enumeration`, which were installed locally in `.venv` (`4!10.0.28000.3231`) but omitted from `requirements.txt`. |
| 2 | PyInstaller hidden-import drift between installed and portable builds | `.github/workflows/release.yml` duplicated an inline `--onefile` command that omitted `winbar.services.radio_service`, `winbar.services.diagnostics`, and `winbar.ui.styles`, diverging from `WinBar.spec`. |
| 3 | Recurring `0x8001010e` fatal COM traces in `~/.winbar/crash.log` | **Exact HRESULT verified:** `0x8001010E` is **`RPC_E_WRONG_THREAD`**, *not* `RPC_E_CHANGED_MODE` (`0x80010106`). `_WmiBrightness` cached an STA WMI COM proxy (`_svc`, `_method_obj`, `_in_params_proto`) created on whichever `QThreadPool` worker called `get_brightness()` first, then subsequent calls arrived from other `QThreadPool` threads and the Qt main thread (`set_brightness()`). |
| 4 | Global `ctypes.windll` handle sharing & untyped `CloseHandle` | 7 lines across 5 modules (`bar_window.py`, `popups/base.py`, `services/countdown.py`, `services/system_info.py`, `services/taskbar_service.py`) still used `ctypes.windll`, and `radio_service.py` called `_kernel32.CloseHandle(h_rad)` without explicit `argtypes`/`restype` (64-bit handle truncation risk). |
| 5 | Dead code & obsolete polling for 12 removed standalone widgets | After consolidating `display`, `power_plan`, `keep_awake`, `net_traffic`, `wifi`, `volume`, `bluetooth`, `battery`, `dnd`, `language`, `recycle_bin`, and `capslock` into `control_center`, `winbar/bar_window.py` still carried dead `elif wid == ...` branches, unused imports, an unused `is_docked` parameter (flagged by Vulture), and dead checks in `_poll_fast()`. |
| 6 | High cyclomatic complexity in core methods | Radon baseline reported 9 E–F functions, led by `WinBarWindow._refresh_all_visuals` (F/95), `MediaPopup._on_state` (F/92), `ConfigManager._sanitize` (F/55), and `WinBarWindow._open_popup_for` (E/38). |
| 7 | Silent COM/battery exception swallowing | `VolumeController._ensure()` and `_WmiBrightness._init_com_on_worker()` ignored `CoInitialize()` failures silently without distinguishing `RPC_E_CHANGED_MODE`; `get_battery_status()` swallowed unexpected errors silently. |
| 8 | Stale documentation | `README.md` advertised "25+ Customizable Widgets" and Overflow (`•••`); `docs/AI_CONTEXT.md` still listed version `2.0.2`, stale line counts, and the retired PowerShell WinRT bridge. |

---

## 2. Implemented Solutions

### Phase 1 — Dependencies & Unified Build Packaging
- **`requirements.txt`**: Added `winrt-Windows.Devices.Bluetooth>=4.0`, `winrt-Windows.Devices.Enumeration>=4.0`, and `winrt-Windows.Devices.Radios>=4.0`.
- **`WinBar.spec`**: Unified folder (`WinBar`) and portable single-file (`WINBAR_PORTABLE=1` → `WinBar-Portable`) PyInstaller configurations around a single `HIDDEN_IMPORTS` list, adding `winbar.services.diagnostics` and `winbar.ui.styles` alongside `winbar.services.radio_service`.
- **`.github/workflows/release.yml`**: Replaced the duplicated inline `--onefile` PyInstaller command with `WINBAR_PORTABLE=1 pyinstaller --noconfirm --clean WinBar.spec`.

### Phase 2 — WMI Brightness COM Threading Fix
- **`winbar/services/diagnostics.py`**: Added `RPC_E_CHANGED_MODE = 0x80010106`, `RPC_E_WRONG_THREAD = 0x8001010E`, `hresult_name()`, and thread-safe `log_warning_ratelimited()`.
- **`winbar/services/system_info.py`**: Replaced `_WmiBrightness` with a lazy dedicated single-thread STA COM worker (`WinBar-WmiBrightness`):
  - Owns `CoInitialize()`/`CoUninitialize()` and all WMI proxies (`_svc`, `_method_obj`, `_in_params_proto`) exclusively on that thread.
  - Coalesces rapid `set()` calls to the latest brightness target.
  - Enforces bounded wait timeouts (`2.5 s`) so callers cannot hang.
  - Distinguishes `RPC_E_CHANGED_MODE` from other COM errors and rate-limits warnings.
  - Added `shutdown_brightness_worker()` invoked from `WinBarWindow.cleanup()`.
- **Verified live (read-only):** Calling `get_brightness()` across 4 concurrent worker threads (8 calls) + main thread returned `[46]*8` and `46` in `469.8 ms` with **zero** `0x8001010E` exceptions.

### Phase 3 — Native Windows API Standardization & Diagnostics
- Eliminated **all** remaining global `ctypes.windll` usages across `winbar/` (now **0**):
  - `winbar/bar_window.py`: `ctypes.WinDLL("user32")`
  - `winbar/popups/base.py`: `ctypes.WinDLL("user32")`
  - `winbar/services/countdown.py`: `ctypes.WinDLL("kernel32").GetTickCount64`
  - `winbar/services/system_info.py`: `ctypes.WinDLL("user32")`, `ctypes.WinDLL("kernel32")`, `ctypes.WinDLL("shell32")`
  - `winbar/services/taskbar_service.py`: `ctypes.WinDLL("gdi32")`
- **`winbar/services/radio_service.py`**: Added explicit `_kernel32.CloseHandle.argtypes = [wintypes.HANDLE]` and `.restype = wintypes.BOOL` for 64-bit handle safety.
- **`winbar/services/system_info.py`**: `VolumeController._ensure()` now distinguishes `RPC_E_CHANGED_MODE` with rate-limited warning logging; `get_battery_status()` logs unexpected failures via `log_warning_ratelimited()`.

### Phase 4 — Verified Dead Code Removal
- **`winbar/bar_window.py`**:
  - Removed 12 obsolete widget branches (`display`, `power_plan`, `keep_awake`, `net_traffic`, `wifi`, `volume`, `bluetooth`, `battery`, `dnd`, `language`, `recycle_bin`, `capslock`) from `_rebuild_widgets_inner`, `_apply_live_sizing`, `_refresh_all_visuals`, `_poll_fast`, `_poll_slow_async`, and `_open_popup_for`.
  - Removed dead `_on_brightness_wheel()` and unused imports (`render_language_badge`, `BatteryPopup`, `BluetoothPopup`, `VolumePopup`, `WifiPopup`, `cycle_input_language`, `get_input_language`, `get_key_locks`, `get_network_traffic_text`, `set_brightness`).
  - Removed unused `is_docked` parameter from `_paint_glass_rect()` (Vulture finding resolved).
  - Net reduction in `winbar/bar_window.py`: **`2919 → 2737` lines (`−182` lines)**.
- **Preserved intact:** Shared backends and popup classes in `winbar/popups/items.py`, `winbar/popups/extras.py`, and `winbar/services/system_info.py`, legacy `"overflow"`/`"hidden"` migration in `winbar/config.py`, and all 8 unreferenced SVG icon assets (kept until explicitly approved for removal).

### Phase 5 — Incremental Refactoring (Preserving Public Interfaces)
- **`winbar/bar_window.py`**: Extracted `_update_control_center_item()`, `_update_static_icon_item()`, and `_create_popup_for()`.
- **`winbar/config.py`**: Refactored `ConfigManager._sanitize()` into declarative `_ENUM_RULES`, `_INT_BOUNDS`, `_FLOAT_BOUNDS`, `_BOOL_KEYS`, `_sanitize_layout()`, and `_is_valid_accent()` while keeping identical validation and migration behavior.
- **`winbar/ui/media_popup.py`**: Extracted `MediaPopup._source_badge_text()` and `MediaPopup._patch_active_state()`.

### Phase 6 — Polling & Timer Optimizations
- **`winbar/bar_window.py` `_poll_fast()`**:
  - Removed dead checks for `"dnd"`, `"language"`, `"net_traffic"`, and `"capslock"`.
  - Gated `get_battery_status()` on `"control_center" in self._items or self._popup_is_alive()` (avoiding unnecessary polling when Control Center is disabled and no popup is open).
- **`winbar/bar_window.py` `_poll_slow_async()`**: Set `need_br = False` (brightness is polled lazily on Control Center open) and gated `need_bt` solely on `"control_center" in self._items`.

### Phase 7 — Expanded Regression & Packaging Tests
- Added **`tests/test_stability_packaging.py`** (8 new test methods):
  - All imported `winrt.windows.*` packages declared in `requirements.txt`.
  - `WinBar.spec` + `release.yml` unified portable build parity.
  - Zero global `ctypes.windll` usages under `winbar/`.
  - `diagnostics.hresult_name()` distinguishes `RPC_E_WRONG_THREAD` vs `RPC_E_CHANGED_MODE`.
  - `diagnostics.log_warning_ratelimited()` suppression & suppressed-count reporting.
  - `_WmiBrightness` executes all concurrent `get()`/`set()` calls on one dedicated worker thread.
  - `ConfigManager._sanitize()` legacy zone migration, removed-widget stripping, and bounds clamping.
  - `MediaPopup._source_badge_text()` YouTube loading/buffering normalization.

### Phase 8 — UI & Icon Consistency Audit
- Verified **12/12** `WIDGET_CATALOG` icons resolve in `SVG_ICONS` (`winbar/icons.py`).
- Verified **8/8** Settings sidebar navigation icons resolve in `SVG_ICONS`.
- Identified 8 unreferenced `SVG_ICONS` keys (`check`, `kbd_brightness`, `key_lock`, `keyboard`, `layout_icon`, `media_pause`, `net_speed`, `queue_list`) — left intact (no unapproved asset removal).

### Phase 9 — Documentation Sync
- Updated **`README.md`** (12 widgets, centered clock, 5 presets, unified Control Center, removed stale "25+" / Overflow copy).
- Updated **`docs/AI_CONTEXT.md`** (`2.0.3`, WinRT deps, exact line counts, unified `WinBar.spec`, dedicated `WinDLL`, STA brightness worker).
- Updated **`PROJECT_CONTEXT.md`** (marked resolved gaps, updated line counts, added unified packaging & STA worker details).

---

## 3. Modified & Newly Created Files

**Modified:**
- `requirements.txt`
- `WinBar.spec`
- `.github/workflows/release.yml`
- `winbar/services/diagnostics.py`
- `winbar/services/system_info.py`
- `winbar/services/radio_service.py`
- `winbar/services/taskbar_service.py`
- `winbar/services/countdown.py`
- `winbar/popups/base.py`
- `winbar/bar_window.py`
- `winbar/config.py`
- `winbar/ui/media_popup.py`
- `README.md`
- `docs/AI_CONTEXT.md`
- `PROJECT_CONTEXT.md`

**Created:**
- `tests/test_stability_packaging.py`
- `IMPROVEMENT_REPORT.md`

---

## 4. Before / After Measurements

### Complexity (Radon E–F)
| Function | Before | After |
| --- | --- | --- |
| `WinBarWindow._refresh_all_visuals` | **F (95)** | **D (26)** |
| `WinBarWindow._open_popup_for` | **E (38)** | **Below D (<21)** |
| `ConfigManager._sanitize` | **F (55)** | **D (25)** |
| `MediaPopup._on_state` | **F (92)** | **F (67)** |
| Total E–F functions in `winbar/` | **9** | **6** |

### Static Analysis & Dead Code
| Tool | Before | After |
| --- | --- | --- |
| Ruff (`F,E9,B,W6`) | All checks passed | All checks passed |
| Pyright (`basic` on `winbar/`) | — | **0 errors, 0 warnings, 0 informations** |
| Vulture (`--min-confidence 80`) | 1 unused variable (`is_docked`) | **0 findings** |
| Global `ctypes.windll` usages | 7 lines across 5 files | **0** |

### Read-Only Runtime Micro-Benchmarks (Windows 11, `.venv`, Python 3.14)
| Operation | Measured Latency |
| --- | ---: |
| `get_battery_status()` | `0.03 ms` |
| `get_active_app_info()` | `0.28 ms` |
| `get_system_stats_text()` | `1.73 ms` |
| `get_privacy_indicators()` | `2.62 ms` |
| `get_bluetooth_status()` (WinRT / `bthprops`, async) | `73.92 ms` |
| `get_network_status()` (native `wlanapi`, async) | `106.16 ms` |
| `get_brightness()` cold (spawns STA worker + connects WMI) | `119.30 ms` |
| `get_brightness()` × 9 concurrent calls (4 workers + main) | `469.8 ms` total, **0 COM faults** |
| Cold import RSS (no GUI window created) | `45.0 MB` (`config=137.1 ms`, `system_info=87.9 ms`, `bar_window=159.6 ms`) |

### Automated Test Results
- **Baseline:** `Ran 101 tests in 9.777s — OK`
- **Final (`.\scripts\check_quality.ps1 lint,complexity,deadcode,test`):** **`Ran 109 tests in 28.468s — OK`** (`Ruff`, `Radon`, `Vulture`, `unittest` all passed; note unit tests include `test_stability_packaging.py`).
- **Packaging validation:** `WinBar.spec` passed Python AST syntax check (`WinBar.spec syntax OK`). Full PyInstaller binary rebuild was **not** run locally in order to avoid touching `dist/` or the running WinBar instance.

---

## 5. Configuration Compatibility
- `ConfigManager._sanitize()` preserves full backward compatibility for existing `~/.winbar/config.json` files:
  - Legacy `"overflow"` and `"hidden"` zones migrate safely to `"disabled"`.
  - Removed widget IDs are stripped cleanly without error or data loss for active widgets.
  - All 12 active widgets, dead-center `clock`, 5 layout presets, and 7 theme presets remain unchanged.

---

## 6. Remaining Issues & Manual Hardware QA Checklist

### Remaining Maintenance Items (Not Yet Refactored)
- Remaining Radon E–F hotspots left untouched to keep changes minimal and safe: `MediaPopup._on_state` (F/67), `ControlCenterPopup.__init__` (F/45), `_MiniBarPreview.paintEvent` (F/44), `MediaService._refresh_async` (E/38), `SpotlightPopup._gather_sections` (E/37), `download_update_asset` (E/36).
- Broad `except Exception` blocks still exist in legacy UI/helper modules (`appbar.py`, `local_player.py`, `media_service.py`, `spotlight_service.py`, `update_service.py`); these can be narrowed incrementally in follow-up batches.
- Legacy standalone popup classes (`BluetoothPopup`, `WifiPopup`, `BatteryPopup`, `VolumePopup`, and unused `extras.py` popups) remain on disk pending explicit approval before deleting.
- Full clean-venv install test + PyInstaller folder & portable `.exe` build should be run on Windows CI or a clean machine before publishing the next release.

### Manual Hardware QA Checklist
- [ ] **Clean install check:** Create a fresh venv, run `pip install -r requirements.txt`, verify WinRT radio/Bluetooth imports succeed.
- [ ] **Packaged build check:** Build both `WinBar.spec` (folder) and `WINBAR_PORTABLE=1` `WinBar.spec` (portable); confirm Wi-Fi, Bluetooth, brightness, and auto-update dialog work inside frozen `.exe`s.
- [ ] **Live brightness:** Drag Control Center Display slider repeatedly while background polling runs; confirm `~/.winbar/crash.log` records **zero** `0x8001010e` errors.
- [ ] **Direct Wi-Fi switching:** Switch between two saved networks; test new WPA2/WPA3 network with both correct and incorrect passwords; verify `Connected · Verified` state and `Network Settings…` fallback.
- [ ] **Direct Bluetooth pairing:** Toggle radio on/off, scan nearby devices, initiate pairing consent/PIN prompt, test cancel recovery, and verify headphone/keyboard/mouse reconnect behavior.
- [ ] **Multi-monitor & mixed DPI:** Test 100%, 125%, and 150% DPI scaling, monitor hot-plug, and `display_target` fallback.
- [ ] **Taskbar clipping & crash recovery:** Verify pill mode clipping, restart Explorer, and force-kill WinBar to confirm `--restore-watchdog` resets the taskbar region cleanly.
- [ ] **Accessibility & visual QA:** Test Narrator focus announcements and all 7 theme presets across bright & dark wallpapers (Blur ON vs OFF).
- [ ] **Non-English Windows locale:** Verify native Wi-Fi SSIDs/status and error messages on non-English Windows.
