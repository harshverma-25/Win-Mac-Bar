# WinBar — Open Issues & Audit Report

> **Status:** All previously identified Critical & High bugs — including packaging/hidden imports, threading safety, crash clip watchdog, destructive-action confirmations, UIA clipper background threading, YouTube fullscreen auto-hide (`ABN_FULLSCREENAPP`, `SHQueryUserNotificationState`, `GetAncestor`, DPI tolerance, fade fail-safe), `125%` DPI physical AppBar reservation, adaptive contrast dark↔light flicker hysteresis, and the Control Center Night Light icon — have been resolved and removed from this report.
>
> **Last Updated:** 2026-12-21 · **Repo:** `Win-Mac-Bar` (`v2.0.1+`)

---

## Remaining Open Items

Only unresolved partial, architectural, or enhancement items remain below:

| ID | Feature | Status | Severity | File & Line | Issue | Proposed Next Step |
| --- | --- | --- | --- | --- | --- | --- |
| AUD-016 | Taskbar clock restore on quit | PARTIAL | Medium | `winbar/bar_window.py` (`cleanup`) | `cleanup()` restores transient `SetWindowRgn` clip mode, but leaves persistent Windows registry edits (e.g. `ShowSystrayDateTimeValueName=0` when `taskbar_hide_clock=True`) until toggled off or **Restore Windows Defaults** is clicked. | Clearly label persistent registry toggles vs transient clip mode in Settings → Taskbar, or add an optional restore-on-quit setting. |
| AUD-022 | Control Center shortcut-only controls | PARTIAL | Medium | `winbar/popups/items.py:378-495` | `Wi-Fi` row opens Windows Settings instead of toggling inline, `Night Light` opens `ms-settings:nightlight` without reading active state, and the idle media card hardcodes `"Spotify"` even if Spotify is not installed. *(Night Light icon fixed to `"sun"`.)* | Add inline Wi-Fi toggle/expand, detect Night Light state, and hide Spotify branding when uninstalled. |
| AUD-027 | `netsh` Wi-Fi locale dependency | PARTIAL | Medium | `winbar/services/system_info.py:309-386` | `get_network_status()` and `list_wifi_networks()` parse English `netsh` output (`"State"`, `"SSID"`, `"Signal"`, `"connected"`), which can fail on non-English Windows locales. | Replace `netsh` parsing with native `wlanapi.dll` via `ctypes`. |
| AUD-034 | Unused config keys | STATIC/FAKE | Low | `winbar/config.py:85-86` | `font_family` and `preview_wallpaper` exist in `DEFAULT_CONFIG` and `config.json` without UI controls in `SettingsWindow`. | Add UI pickers in Settings → Appearance or remove unused keys. |
| AUD-035 | Broad `except Exception` / silent `pass` | PARTIAL | Medium | Across `winbar/` (`165` broad excepts, `82` silent `pass`) | Errors in Win32/COM/network paths are sometimes discarded silently rather than logged at `DEBUG`/`WARNING`. | Narrow exception types incrementally and log unexpected failures. |
| AUD-039 | Single-monitor WinBar bar | PARTIAL | Low | `winbar/bar_window.py` (`_reposition_and_blur`) | The menu bar only attaches to `QGuiApplication.primaryScreen()`; there is no display-target selector for multi-monitor setups. *(Fullscreen detection and taskbar clipping are already multi-monitor safe.)* | Add a monitor selector (`Primary` / specific display) in Settings → Menu Bar. |

---

## Manual Checks Recommended After Release

1. **YouTube & game fullscreen:** Enter fullscreen (`F` / button) in Brave, Chrome, Edge, and a game. Confirm WinBar fades out cleanly without flipping dark→light→dark, and returns cleanly on exit.
2. **125% / 150% DPI maximized windows:** Maximize a window below WinBar and confirm its titlebar sits cleanly beneath the bar with zero overlap.
3. **Non-English Windows / multi-monitor / offline weather:** Verify behavior when available.
