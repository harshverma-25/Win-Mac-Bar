# WinBar — Reconciled Audit Status

> **Last Updated:** 2026-12-23 · **Source version:** `2.0.2` · **See also:** [PROJECT_REVIEW_AND_IMPROVEMENT_PLAN.md](PROJECT_REVIEW_AND_IMPROVEMENT_PLAN.md)
>
> All Critical/High defects from earlier audits — including the `ctypes.windll` collision between `appbar.py` and `taskbar_service.py` (fixed with dedicated `WinDLL` handles and `wintypes.RECT`), YouTube fullscreen auto-hide, adaptive contrast flicker, `125%` DPI AppBar reservation, updater safety, clipboard history, native WLAN API, and multi-monitor target selection — have been resolved in code.

---

## Remaining Partial / Maintenance Items

| ID | Feature | Status | Severity | File & Line | Notes / Evidence |
| --- | --- | --- | --- | --- | --- |
| AUD-016 | Taskbar restore-on-exit | RESOLVED (config) | Low | `winbar/settings_window.py`, `winbar/services/taskbar_service.py` | Configurable **Restore previous Windows settings on exit** toggle implemented (`TaskbarPreferencesTests`: 2/2). Section headers explicitly separate **Persistent** vs **Temporary UIA Clipping**. Live Explorer/force-kill check still recommended before release. |
| AUD-022 | Control Center shortcut-only controls | PARTIAL | Medium | `winbar/popups/items.py` | Night Light icon fixed to `"sun"`, idle `"Spotify"` subtitle replaced with `"No media active"`, and shortcut tooltips clarify `"Open Windows … settings"`. Inline Wi-Fi expand & Night Light state readout remain optional future work. |
| AUD-027 | Native `wlanapi.dll` Wi-Fi | RESOLVED (mocked) | Low | `winbar/services/native_wifi.py` | Native WLAN API implemented with Unicode SSIDs, deduplication, memory cleanup, and explicit denied/missing/service-off states (`WifiTests`: 4/4). Live non-English Windows verification still recommended. |
| AUD-034 | Missing UI pickers for `font_family` & `preview_wallpaper` | PARTIAL | Low | `winbar/config.py:85-86` | `font_family` is already consumed by `winbar.py` and `bar_window.py`; only Settings UI pickers remain optional. |
| AUD-035 | Broad `except Exception` / silent `pass` | PARTIAL | Medium | Across `winbar/` | Core AppBar/updater/storage paths now log failures; broader incremental narrowing across legacy helpers remains follow-up maintenance. |
| AUD-039 | Multi-monitor WinBar | RESOLVED (target selector) | Low | `winbar/bar_window.py`, `winbar/settings_window.py` | Added `display_target` config key, `_target_screen()` fallback, and **Display monitor** selector in Settings → Menu Bar. Live mixed-DPI/hot-plug verification still recommended. |
