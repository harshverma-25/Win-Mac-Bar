# WinBar — Project Status & Release Checklist

> **Updated:** 2026-12-23 · **Source version:** `2.0.2` · **See also:** [AUDIT_REPORT.md](AUDIT_REPORT.md)

## Resolved in Code & Automated Tests

- **Document & version parity (P0):** Reconciled `AUDIT_REPORT.md` with current code (`AUD-016`, `AUD-027`, `AUD-039` updated) and added local repeatable test `tests/test_version_parity.py` verifying `winbar.__version__`, `installer/WinBar.iss`, and `README.md` match.
- **Clipboard privacy in Spotlight (P2):** Added `SpotlightPopup.clear_clipboard_history()`, invoked immediately when `clipboard_capture` is disabled in `WinBarWindow._on_keys_changed()` (covered by `tests/test_version_parity.py`).
- **Small-screen / high-DPI Spotlight (P1):** `SpotlightPopup.show_spotlight_centered()` now clamps width to `availableGeometry()` (`min(680, width - 24)`) and hides the preview pane below `560px`.
- **Taskbar scope clarity (P1):** Section headers in **Settings → Taskbar** now explicitly distinguish `(PERSISTENT WINDOWS SETTINGS)` from `(TEMPORARY UIA CLIPPING)`, alongside the restore-on-exit toggle.
- **AppBar & fullscreen `ctypes.windll` collision (Critical):** Switched `winbar/appbar.py` and `winbar/services/taskbar_service.py` to dedicated `ctypes.WinDLL(...)` handles and `wintypes.RECT`, fixing `SHAppBarMessage` and `GetWindowRect` `TypeError` collisions.
- **Release CI artifact check (P2):** `.github/workflows/release.yml` verifies version parity, runs the full `QT_QPA_PLATFORM=offscreen` unittest suite, and checks that both `WinBar-Setup-v<ver>.exe` and `WinBar-Portable.exe` exist and are `> 1 MB` before uploading.

## Remaining Live Windows / Manual Checks

These cannot be fully established by mocked/offscreen unit tests and require live desktop or clean-VM verification before calling a release fully signed off:

- **Installed & portable builds:** Clean Windows VM test of install, auto-start, upgrade, update cancellation/rollback, antivirus/permissions, and uninstall.
- **Accessibility:** Live Windows Narrator walkthrough of Settings, Control Center, Media, and Spotlight.
- **Hardware & OS edges:** Non-English Windows WLAN check, mixed-DPI / portrait / dock hot-plug, real sleep/wake timer test, and Explorer restart / force-kill taskbar recovery.
- **Screenshots & benchmarks (P3):** Refresh `assets/ss/` from the current release build and re-measure idle RAM/CPU on a documented machine.
- **Incremental maintenance (P2):** Narrow remaining broad exception handlers (`AUD-035`) and split large modules incrementally with regression coverage.

## Antigravity implementation plan

Start with batches 1 and 2. They address behavior visible in the current source. Batches 3 and 4 are proposed product improvements. Keep the completed work above as the regression baseline.

| Batch | Evidence and user impact | Implementation | Acceptance check |
| --- | --- | --- | --- |
| 1. Accurate Focus state | In `winbar/bar_window.py::_toggle_dnd`, both success and failure assign the requested value. A blocked Windows change can make the bar show Focus as enabled while Windows still has it off. | Update the indicator on success. On failure retain the last observed state, open Windows Focus settings, then refresh from Windows. | Mock both setter outcomes. A failed enable and a failed disable must each preserve the prior indicator. Confirm the bar and Control Center agree after returning from Settings. |
| 2. End of music queue | In `winbar/services/local_player.py::next_track`, natural completion of the last local track with shuffle and repeat off falls through to modulo wraparound. A two-song playlist starts over. | Handle natural completion separately from the Next button. Leave the finished queue available for replay. Preserve repeat-one, repeat-all and related-track autoplay. | Drive the EndOfMedia path for one and two local tracks. Playback must finish once with repeat off, restart the track with repeat-one, and wrap with repeat-all. Check the manual Next button separately. |
| 3. Settings button contrast | `winbar/settings_window.py::_btn_style` specifies white text and a translucent white background. Light presets can make those actions hard to read. | Use the active theme's foreground, button surface, hover and focus colors. Refresh existing buttons on theme changes. | Capture the same Settings page in Daylight Pearl and a dark preset. Inspect enabled, hovered, disabled and keyboard-focused actions. Switch themes while Settings is open. |
| 4. A quieter bar on small screens | The desktop screenshot shows CPU, RAM, media controls, system icons and the clock competing for horizontal space. A long app or track title increases that pressure. | Extend the existing layout presets in Settings with a compact option. Show active app, sound, battery and clock by default in that preset. Place secondary utilities in Overflow. Preview the layout before applying it and preserve the user's previous arrangement for undo. | On a 1366×768 display at 150%, try a long track and app name. Verify the clock and Overflow stay reachable, keyboard navigation works, and undo restores all four widget zones. |

## Batch 1–4 Implementation Status (2026-12-23)

| Batch | Status | Evidence |
| --- | --- | --- |
| 1. Accurate Focus state | **DONE** | `_toggle_dnd()` (`bar_window.py`) now preserves OS state on failure, opens `ms-settings:quiethours`, refreshes `get_dnd_state()`, and returns actual state to `ControlCenterPopup` (`items.py`). Verified in `tests/test_batches_1_4.py::Batch1FocusStateTests`. |
| 2. End of music queue | **DONE** | `BuiltInMusicPlayer.next_track(from_end=True)` (`local_player.py`) stops cleanly on the last local track when `repeat == "off"` (keeping queue for replay) while preserving `repeat="one"`, `repeat="all"`, radio autoplay, and manual Next wraparound. Verified in `tests/test_batches_1_4.py::Batch2EndOfQueueTests`. |
| 3. Settings button contrast | **DONE** | `SettingsWindow._btn_style()` now uses active `MacThemeTokens` (`t.fg`, theme surface, hover, focus border, disabled state) and refreshes registered buttons on theme switch. Verified in `tests/test_batches_1_4.py::Batch3SettingsContrastTests`. |
| 4. Compact layout + Undo | **DONE** | Added **`Compact`** quick layout (`active_app`, `volume`, `battery`, `overflow`, `control_center`, `clock`) and **`Undo`** button in Settings → Menu Bar that restores all 4 prior widget zones. |

### Execution and release handoff

1. Read the affected method and its callers for the next batch. Inspect the current diff first because this workspace already contains edits. If the behavior has since changed, record the evidence here and skip duplicate work.
2. For batches 1 and 2, write the smallest regression case that demonstrates the current behavior. Apply one batch at a time and run its focused checks. For batches 3 and 4, capture the before and after views using identical dimensions, scale and theme.
3. From the repository root in PowerShell, set `$env:QT_QPA_PLATFORM='offscreen'` and run `.\.venv\Scripts\python.exe -B -m unittest discover -s tests -v`. Record the actual count, failures and relevant files beside the completed batch.
4. Use the live Windows checklist above for release verification. For packaging, launch each built executable in a clean profile and exercise its update path. For accessibility, navigate from the bar to an action and back using the keyboard and Narrator. Record the OS build and any outstanding hardware checks.
5. Refresh the release screenshots and resource measurements after the UI settles. Update this file after each batch with its status, evidence and remaining checks. Keep unrelated refactors in a separate change.
## Premium UI and design roadmap

This plan focuses on a more polished and coherent WinBar experience across the bar, popups, Settings, and release materials. Keep the current functionality and use the existing `MacThemeTokens` system as the source for colors, surfaces, borders, and states.

### Design direction

Aim for a calm, refined Windows utility with restrained glass effects, clear hierarchy, consistent spacing, and useful motion. Premium should come from legibility, alignment, responsiveness, and reliable feedback. Keep decorative effects subtle and let the user's active theme and accent color carry through every surface.

### Staged design work

| Stage | Area | Design work | Acceptance check |
| --- | --- | --- | --- |
| 1. Shared visual rules | `winbar/theme.py`, `winbar/ui/controls.py`, `winbar/popups/base.py`, `winbar/settings_window.py` | Define shared spacing, typography sizes, corner radii, surface levels, borders, focus rings, disabled states, and semantic colors. Replace repeated hard-coded styles in shared controls with token-based helpers. | Open each theme preset and confirm labels, buttons, sliders, cards, dividers, hover, focus, and disabled states remain readable and consistent. |
| 2. Menu bar hierarchy | `winbar/bar_window.py`, `winbar/config.py`, Settings → Menu Bar | Tune default density, icon spacing, active app truncation, media title truncation, and overflow behavior. Make high-frequency controls easy to scan and low-frequency tools easy to discover in Overflow. Keep layout preview and undo visible while applying presets. | Test 1366×768 and 1920×1080 at 100%, 150%, and 200% scaling with long app and track names. Every active item and Overflow remain reachable without overlap. |
| 3. Popup consistency | `winbar/popups/base.py`, `winbar/popups/items.py`, `winbar/popups/extras.py`, `winbar/ui/media_popup.py` | Standardize popup width, header alignment, section spacing, empty/loading/error feedback, action row height, dismissal, and opening animation. Keep primary actions visually distinct and avoid oversized fixed layouts. | Compare Control Center, Wi-Fi, Bluetooth, Clipboard, Notes, Timer, and Media popups side by side in light and dark themes. Their structure and feedback feel related and fit the available screen. |
| 4. Settings polish | `winbar/settings_window.py` | Improve page hierarchy, row alignment, descriptions, grouping, widget list scanning, save/error feedback, and dangerous or persistent setting explanations. Ensure theme changes update all controls in an open Settings window. | Navigate every page using mouse and keyboard. No clipped labels at supported scale. Save failures and taskbar side effects are easy to understand. |
| 5. Spotlight refinement | `winbar/ui/spotlight_popup.py` | Refine search field prominence, result selection, category grouping, preview fallback, keyboard hints, and narrow-screen layout. Clearly distinguish actionable results from status rows. | Search apps, files, clipboard, conversions, and no-result queries at desktop and narrow widths. Focus remains visible and the selected action is clear. |
| 6. Motion and state feedback | `winbar/ui/motion.py`, `winbar/popups/base.py`, `winbar/bar_window.py` | Use short, consistent transitions for open, close, selection, and status changes. Preserve reduced-motion behavior and avoid animation that delays access to controls. | With expressive, crisp, and reduced motion settings, all actions remain immediate and popups do not flash, jump, or stay stuck. |
| 7. Accessibility and polish pass | All visible UI | Check contrast, focus visibility, accessible names, keyboard order, text scaling, and states. Add concise tooltips where icon meaning is not obvious. Avoid color-only status communication. | Complete a keyboard-only and Windows Narrator pass across the bar, Settings, Control Center, Media, and Spotlight. Record and fix any unreachable control or unclear announcement. |
| 8. Release presentation | `README.md`, `assets/ss/` | Capture current, consistent screenshots for the bar, Settings, Spotlight, and key popups. Remove confusing duplicate screenshot names and document the tested scale/theme. | Screenshots match the current release UI and show readable, uncluttered states. |

### Antigravity execution instructions

1. Read this plan and inspect the current repository diff before each stage. The code may already contain work listed here. Verify the live implementation and mark finished items with evidence instead of duplicating them.
2. Work in stage order. For each stage, first list the exact files and UI states affected. Make one cohesive stage change, then review it at the acceptance dimensions and themes above.
3. Preserve current behavior unless a design item explicitly changes it. Use existing theme tokens and controls. Avoid adding a second styling system or repeating literal colors across widgets.
4. Before changing a shared control or popup base, inspect every caller. Check for regressions in sizing, focus, animation, high DPI, and both theme modes.
5. After each stage, run the existing regression suite from the repository root with `QT_QPA_PLATFORM=offscreen`. Add targeted tests only for changed behavior. For visual work, capture before and after at the same display size, scale, and theme.
6. Update this file after every stage with `DONE`, `PARTIAL`, or `BLOCKED`, the changed files, the exact test result, and any live Windows checks still needed. Do not mark visual or OS integration work complete based only on mocked tests.
7. Finish with the live Windows accessibility and DPI pass, refresh release screenshots, and report the remaining limitations in this file.

### Current implementation status (updated 2026-12-24)

| Stage | Status | Evidence / Remaining Live Checks |
| --- | --- | --- |
| 1. Shared visual rules | **DONE (code)** | `RADIUS_*`, `SPACE_*`, and `FONT_*` scales defined in `winbar/theme.py`; `SettingsWindow._btn_style()` uses active `MacThemeTokens`. |
| 2. Menu bar hierarchy | **DONE (code)** | `Compact` quick layout, `Undo`, and 2×2 Menu Bar layout implemented. Live 1366×768 / 150–200% visual check still recommended. |
| 3. Popup consistency | **DONE (code)** | Faint inner glass bevel + `MacPopup.smooth_adjust_size()` (`popups/base.py`); replaced remaining `adjustSize()` jumps in `popups/items.py`; styled `WifiPopup` Refresh button; added Control Center inline status strip and `MediaPopup` cached ambient glow. |
| 4. Settings polish | **DONE (code)** | `fade_widget_in(cur, 140)` page transitions, theme-aware buttons, and taskbar persistent vs temporary section headers. |
| 5. Spotlight refinement | **DONE (code)** | Width clamping to `availableGeometry()`, click-anchor `_prev_btn_down` fix, hairline footer divider, and symbol shortcut hints (`↑↓`, `↵`, `Ctrl+↵`, `Tab`, `Esc`). |
| 6. Motion & state feedback | **DONE (code)** | All popup opens, height transitions, and page fades route through `scaled_ms()` so **Crisp** and **Reduced** modes stay responsive. |
| 7. Accessibility & polish | **PARTIAL** | Added `setAccessibleName()` to primary Control Center & Bluetooth controls (`items.py`) plus inline radio/Wi-Fi error text. Live Windows Narrator walkthrough still pending. |
| 8. Release presentation | **PENDING (manual)** | Refresh `assets/ss/` screenshots from the running build after live visual review. |
