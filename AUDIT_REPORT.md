# WinBar — Reconciled Audit Status

> **Last Updated:** 2026-12-27 · **Source version:** `2.0.3` · **See also:** [V2 premium UI plan](V2_PREMIUM_UI_PLAN.md) · [Archived v3 migration plan](PROJECT_REVIEW_AND_IMPROVEMENT_PLAN.md)
>
> All Critical/High defects from earlier audits — including the `ctypes.windll` collision between `appbar.py` and `taskbar_service.py` (fixed with dedicated `WinDLL` handles and `wintypes.RECT`), YouTube fullscreen auto-hide, adaptive contrast flicker, `125%` DPI AppBar reservation, updater safety, clipboard history, native WLAN API, and multi-monitor target selection — have been resolved in code.

---

## Remaining Partial / Maintenance Items

| ID | Feature | Status | Severity | File & Line | Notes / Evidence |
| --- | --- | --- | --- | --- | --- |
| AUD-016 | Taskbar restore-on-exit | RESOLVED (config) | Low | `winbar/settings_window.py`, `winbar/services/taskbar_service.py` | Configurable **Restore previous Windows settings on exit** toggle implemented (`TaskbarPreferencesTests`: 2/2). Section headers explicitly separate **Persistent** vs **Temporary UIA Clipping**. Live Explorer/force-kill check still recommended before release. |
| AUD-022 | Control Center state clarity and shortcuts | PARTIAL | Medium | `winbar/popups/items.py`, `winbar/services/radio_service.py` | Wi-Fi and Bluetooth radio controls show progress and verified result/error state. Bluetooth now reads effective WinRT radio state instead of treating adapter presence as power state, and the query runs in a worker. Control Center exposes Wi-Fi/Bluetooth/Do Not Disturb state through accessible descriptions; Night Light reports its observed state and clearly opens Windows settings because WinBar does not own the OS schedule. Live hardware/state verification remains. |
| AUD-027 | Native `wlanapi.dll` Wi-Fi | RESOLVED (mocked) | Low | `winbar/services/native_wifi.py` | Native WLAN API implemented with Unicode SSIDs, deduplication, memory cleanup, and explicit denied/missing/service-off states (`WifiTests`: 4/4). Live non-English Windows verification still recommended. |
| AUD-034 | Appearance preview controls | RESOLVED (UI) | Low | `winbar/settings_window.py` | Font family picker was already present. Added the missing Preview wallpaper picker and rendered its selected sample behind the live menu bar preview. The setting affects the preview only. |
| AUD-035 | Broad `except Exception` / silent `pass` | PARTIAL | Medium | Across `winbar/` | Core AppBar/updater/storage paths now log failures; broader incremental narrowing across legacy helpers remains follow-up maintenance. |
| AUD-039 | Multi-monitor WinBar | RESOLVED (target selector) | Low | `winbar/bar_window.py`, `winbar/settings_window.py` | Added `display_target` config key, `_target_screen()` fallback, and **Display monitor** selector in Settings → Menu Bar. Live mixed-DPI/hot-plug verification still recommended. |

## Current v2 improvement pass

- Added responsive overflow: when the configured bar layout no longer fits the monitor width, WinBar moves lower-priority widgets into Overflow and restores them when space returns. An offscreen resize check moved 11 widgets at 360 DIP and restored all at 1920 DIP. The core Control Center remains reachable.
- Added state descriptions for Control Center Wi-Fi, Bluetooth, Do Not Disturb, Night Light, and Screen Mirroring controls.
- Moved the Bluetooth state query off the UI thread and distinguished a missing adapter, a Windows-disabled radio, and a query failure.
- Added a five-choice wallpaper backdrop selector to the Settings live preview.
- Verification: `QT_QPA_PLATFORM=offscreen .venv\Scripts\python.exe -m unittest discover -s tests -v` — **77 passed**. `ruff check` on the three changed Python modules — **passed**. Live hardware, Explorer-restart, mixed-DPI hot-plug, Narrator, and visual screenshot checks remain outstanding.

## V2 Premium Glass UI — Phase 1 & Phase 2 (2026-12-27)

- **Phase 1 (Glass material & defaults):**
  - `winbar/config.py`: Reconciled fresh-install defaults (`bar_opacity`: `1.0` → `0.48`, `popup_blur`: `False` → `True`). Saved user configs survive `_sanitize()` unchanged.
  - `winbar/settings_window.py`: Aligned `popup_blur` fallback values (`False` → `True`) with `DEFAULT_CONFIG`.
  - `winbar/popups/base.py`: Switched popup shell painting & DWM Acrylic tint to centralized `MacThemeTokens` (`popup_blur_alpha`, `popup_surface_alpha_blur`, `border_strong`, `specular_top`), added a subtle vertical glass sheen on both Acrylic and no-blur fallback, and refreshed Acrylic tint live on `apply_theme()`.
  - `winbar/theme.py`: Tuned the dark Adaptive Glass popup to a muted plum tint `(44, 38, 49)` and reduced the popup fill alpha to `0.60` in dark mode / `0.70` in light mode to let more blurred wallpaper color show through.
- **Phase 2 (Shared visual tokens & controls):**
  - `winbar/theme.py`: Added `RADIUS_CONTROL = 8` and centralized `popup_blur_alpha`, `popup_surface_alpha_blur`, `surface_card`, `surface_card_elevated`, `border_subtle`, `border_strong`, `focus_ring`, and `text_disabled` on `MacThemeTokens` (`DARK_TOKENS` + `LIGHT_TOKENS`). `tokens_with_accent()` now keeps `focus_ring` synced with custom accents.
  - `winbar/ui/controls.py`: Unified keyboard focus rings through a single `_draw_focus_ring()` helper using `tokens.focus_ring`, switched `GlassCard` to `surface_card`/`border_*` tokens, and updated `SegmentedControl` to use `RADIUS_CONTROL`/`RADIUS_PILL`, distinct hover vs selected states, `focus_ring`, and `text_disabled`.
- **Tests added:** `tests/test_glass_defaults_and_tokens.py` (5 tests covering fresh defaults, saved-value preservation, Adaptive Glass tint/alpha, all 7 presets, and custom-accent focus ring).
- **Automated verification:** `QT_QPA_PLATFORM=offscreen .venv\Scripts\python.exe -m unittest discover -s tests -q` — **82 passed (`9.390s`)**; `.venv\Scripts\python.exe -m ruff check winbar tests/test_glass_defaults_and_tokens.py` — **All checks passed**.
- **Remaining manual visual checks:** Live Windows verification of Acrylic blur behind popups over bright & dark wallpapers, no-blur fallback appearance, all 7 theme presets, and 100%/150% DPI screenshot comparison (not proven by offscreen tests).

## V2 Premium Glass UI — Phases 3, 4 & 5 (2026-12-27)

- **Phase 3 (Media popup hierarchy):** `winbar/ui/media_popup.py` — Replaced the outlined search card with a softer borderless `tokens.tile_bg` pill, elevated the hero track card (`elevated=True`), added full-title/subtitle hover tooltips on elided labels, softened idle `_SeekBar` height (`3.5px` → `3.0px`) and fill alpha using `tokens.focus_ring` on focus, added focus outlines on search & transport buttons, and added `fade_widget_in()` when album art changes (honoring `motion_mode`).
- **Phase 4 (Bar hierarchy & responsive layout):** `winbar/config.py` reconciled fresh-install `item_spacing` default (`0` → `2`, saved configs preserved); `winbar/bar_window.py` increased outer bar margins (`10` → `12`), added `root.setSpacing(12)`, and increased left/right island padding (`4` → `6`) so left and right groups breathe cleanly alongside responsive Overflow.
- **Phase 5 (Motion & final polish):** `winbar/ui/motion.py` now stops any in-flight `_winbar_fade_anim` or `_winbar_size_anim` before starting a new transition so competing animations cannot overlap on the same widget.
- **Automated verification:** `QT_QPA_PLATFORM=offscreen .venv\Scripts\python.exe -m unittest discover -s tests -q` — **81 passed (`9.588s`)**; `.venv\Scripts\python.exe -m ruff check winbar tests/test_glass_defaults_and_tokens.py` — **All checks passed**.
- **Remaining manual checks:** Launch WinBar v2 on Windows to visually verify Phases 1–5 across bright/dark wallpapers, all 7 theme presets, 100%/150% DPI (plus 1366×768 & 1920×1080), `expressive`/`crisp`/`reduced` motion modes, and Narrator focus announcements.

## WinBar v2 Stability, Diagnostics, Direct Wi-Fi & Bluetooth Pairing (2026-12-27)

- **Environment:** `Microsoft Windows NT 10.0.26300.0`, Python `3.14` (`.venv`), `PyQt6 6.12.1`, `winrt-runtime 4.2.1`, `winrt-Windows.Devices.Radios`, `winrt-Windows.Devices.Enumeration`, `winrt-Windows.Devices.Bluetooth`.
- **Phase 1 — Diagnostics, crashes & freezes:**
  - `winbar.py`: Enabled `faulthandler.enable(all_threads=True)` writing native crash traces to `~/.winbar/crash.log` (rotated at 2 MB), added thread names to rotating `~/.winbar/winbar.log` (`backupCount=3`).
  - `winbar/services/diagnostics.py`: Added `log_operation()` logging operation name, elapsed ms, and Windows error code without passwords or Wi-Fi profile XML.
  - `winbar/popups/items.py`: Removed synchronous `get_bluetooth_status()` from `BluetoothPopup.__init__()` (previously blocked Qt UI thread ~820 ms on open). Added `_closed` and `_req_seq` stale-result guards to both `BluetoothPopup` and `WifiPopup`.
- **Phase 2 — Direct native Wi-Fi switching:**
  - `winbar/services/native_wifi.py`: Added `WlanGetProfileList`, `WlanSetProfile` (WPA2PSK/WPA3SAE XML with escaping, never logged), and `WlanConnect` inside `connect_wifi_native()`, polling `WlanQueryInterface` to verify the active SSID before reporting success.
  - `winbar/services/system_info.py`: Switched `connect_wifi()` from localized `netsh` CLI to `connect_wifi_native()`.
  - `winbar/popups/items.py`: `WifiPopup` stays open showing `Connecting…`, `Connected · Verified`, or specific error, and opens an in-app masked password prompt when `status == "needs_password"`. Keeps `Network Settings…` fallback.
- **Phase 3 — Direct Bluetooth pairing & radio control:**
  - `winbar/services/radio_service.py`: Replaced PowerShell subprocesses in `_query_radio_state()` and `toggle_radio()` with direct in-process WinRT `Radio.get_radios_async()` / `set_state_async()` + readback verification. Added `discover_bluetooth_devices()` and `pair_bluetooth_device()` (`DeviceInformation.Pairing.PairAsync`, Windows handles PIN/consent).
  - `winbar/popups/items.py`: Separated Radio toggle, `Find & pair nearby device…`, Pair action, and paired/connected status rows. Cancellation or errors leave the popup usable. Keeps `Bluetooth Settings…` fallback for reconnects where Windows does not expose a generic inline connect API.
- **Phase 4 — Lag measurements (real hardware on this PC):**
  - **Bluetooth status query:** `820.0 ms` (`state=unavailable`, broken PowerShell) → **`116.1 ms`** (`state=on`, `devices=4`, **7.1× faster** and accurate).
  - **Bluetooth popup open (UI thread block):** `820.0 ms` blocking → **`0 ms` blocking** (async load).
  - **Wi-Fi status query:** `48.8 ms` → **`39.0 ms`** (`connected`, `CMF by Nothing Phone 1_4673`).
  - **C# helper decision:** Not needed — direct `winrt-Windows.Devices.*` bindings work cleanly in-process.
- **Automated verification:** `QT_QPA_PLATFORM=offscreen .venv\Scripts\python.exe -m unittest discover -s tests -q` — **`87 passed (6.482s)`** (includes 5 new tests in `tests/test_wifi_bt_native.py`); `ruff check` on all changed files — **pending re-check after fixing 2 lints in `winbar.py`**.
- **Still requires live interactive hardware verification:** Switching between two saved Wi-Fi networks, new-network password flow with correct & incorrect password, live Bluetooth pairing consent/PIN prompt & cancellation, headphone/keyboard/mouse reconnect behavior, and `requirements.txt` / PyInstaller bundling of the new `winrt-Windows.Devices.*` packages.

## WinBar v2 Fluent 2 Glass Unification (2026-12-27)

- **Unified Windows 11 Fluent 2 tokens (`winbar/theme.py`, `winbar/ui/styles.py`):**
  - Standardized `RADIUS_SHELL = RADIUS_POPUP = 12`, `RADIUS_CARD = 8`, `RADIUS_CONTROL = 6`, `RADIUS_PILL = 999`, `POPUP_PADDING = 12`, `POPUP_GAP = 8`, `ROW_HEIGHT = 36`.
  - Replaced the mismatched purplish dark popup tint `(44, 38, 49)` with unified Windows 11 neutral bases (`(32, 32, 32)` dark / `(243, 243, 243)` light) across bar, popups, and Settings.
  - Switched fresh-install default font to `Segoe UI Variable Text` (`config.py`, `bar_window.py`, `theme.py`, `settings_window.py`).
  - Added single-source-of-truth `winbar/ui/styles.py` (zero hardcoded hex colors) covering headers, labels, cards, row buttons, icon buttons, chips, inputs, and dividers.
- **Migrated popups, Update dialog, Spotlight & Settings:**
  - `winbar/popups/base.py`: Uses `POPUP_PADDING`, `POPUP_GAP`, `RADIUS_POPUP`, and `styles.divider_style()`.
  - `winbar/popups/items.py` (and inherited `popups/extras.py`): Delegated `_action_row_style` and `_chip_style` directly to `winbar/ui/styles.py`, unifying all 21 core & utility popups.
  - `winbar/ui/media_popup.py`, `winbar/ui/spotlight_popup.py`, `winbar/ui/update_dialog.py`: Unified card/button/scroll radii and replaced hardcoded colors with `MacThemeTokens`.
  - `winbar/settings_window.py`: Replaced hardcoded colors in `_apply_style()`, save error, and update error with `MacThemeTokens` (`border_subtle`, `divider`, `surface_card`, `pill_hover`, `sidebar_bg`, `fg_muted`, `fg`, `accent_red`).
- **Tests added/updated:** `tests/test_ui_styles.py` (3 tests verifying Fluent geometry tokens, zero hex literals in `ui/styles.py`, and all 7 presets + custom accent); updated `tests/test_glass_defaults_and_tokens.py` for the unified neutral `(32, 32, 32)` dark glass tint.
- **Automated verification:** `QT_QPA_PLATFORM=offscreen .venv\Scripts\python.exe -m unittest discover -s tests -q` — **`90 passed (6.724s)`**; `ruff check` on all changed files — **pending re-check after removing unused `QColor` in `spotlight_popup.py`**.
- **Remaining:** Optional full 6-page → 4-page Settings navigation merge, live Windows visual QA at 100%/125%/150% DPI over bright & dark wallpapers, and checking `Blur ON` vs `OFF` fallback.
