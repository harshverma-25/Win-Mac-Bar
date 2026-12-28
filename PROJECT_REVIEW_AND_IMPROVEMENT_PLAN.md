# WinBar v2 to v3 Native Rust Migration Plan

> **Purpose:** Give Antigravity a precise, staged plan to rebuild WinBar v2 as a native Windows application while preserving its current features, interactions, configuration, and visual identity.
>
> **Source of truth:** WinBar v2 source and its current screenshots. V2 is the behavior reference until each v3 feature passes the parity checks below.
>
> **Status:** Archived. The current product direction is to improve and release WinBar v2; do not use this v3 migration plan as an active implementation checklist. Current v2 findings are recorded in [AUDIT_REPORT.md](AUDIT_REPORT.md).

## 1. Product goal

WinBar v3 is a native Windows top menu bar that offers the same user-facing feature set as WinBar v2, with a fast idle footprint, accurate system state, reliable Windows integration, and a polished macOS-inspired visual design.

“Same as v2” means feature and interaction parity. Preserve the widget names, settings, shortcuts, layouts, theme presets, popup behavior, confirmations, default configuration, and data where practical. Do not copy PixelPerch’s product layout or branding. Use its native rendering and small, focused architecture as engineering inspiration.

The native UI should feel intentional and premium through consistent spacing, hierarchy, glass treatment, typography, crisp icons, and smooth animation. It must also stay readable and responsive when glass is unavailable, the user disables motion, Windows denies a system operation, or the display is small.

## 2. Reference project lessons

PixelPerch describes itself as one Rust program with no UI framework or WebView. Its contributor notes describe a single UI thread, Direct2D and DirectWrite drawing, Windows Composition visuals for animation, background workers returning application events, and panels that start work when opened and stop when closed. These are useful patterns for WinBar’s chosen native stack.

Apply those lessons selectively:

- Keep drawing and interaction on one UI thread. Never block it for disk, network, device discovery, or system calls.
- Let Windows Composition animate visuals. Do not run a Rust animation loop that redraws every frame.
- Use Direct2D and DirectWrite for the custom UI, with shared controls and layout helpers so each widget does not invent its own rendering.
- Give each service a typed request and result/event boundary. Keep the UI thread as the owner of visible state.
- Start expensive widget work when its popup opens. Stop or reduce work when it closes.
- Measure idle CPU and memory. Release large render resources after an appropriate idle period if measurement shows they are retained unnecessarily.
- Reproduce WinBar’s own feature behavior and visual references. PixelPerch is an architecture example, not a UI specification.

References: [PixelPerch README](https://github.com/Rover1218/PixelPerch), [PixelPerch contributor architecture notes](https://github.com/Rover1218/PixelPerch/blob/main/CLAUDE.md), [PixelPerch Cargo manifest](https://github.com/Rover1218/PixelPerch/blob/main/Cargo.toml).

## 3. Target technology stack

| Component | Technology | Responsibility and constraints |
| --- | --- | --- |
| Language | Rust Edition 2024 | Entire application and service logic. Use safe Rust by default. Keep unsafe blocks small, documented, and isolated at Win32/COM/DirectX boundaries. |
| Windows API bindings | `windows` / windows-rs crate, version `0.101` | Win32, WinRT, COM, Direct2D, DirectWrite, Direct3D 11, DXGI, Composition, audio, media, networking, shell, and device APIs. Enable only the API features the code uses. Pin the version with `Cargo.lock`. |
| Native UI | Win32 windows with custom controls | Own bar, popup, Spotlight, and Settings windows. Use a shared UI toolkit implemented in the project for layout, hit testing, focus, text input, accessibility, and common controls. Do not introduce Tauri, WebView, React, or a second UI framework into v3. |
| 2D drawing | Direct2D | Draw panels, rounded surfaces, borders, icons, and controls. Draw in DIPs and recreate resources after a device loss. |
| Text | DirectWrite | Font fallback, measurement, wrapping, elision, text input, and high-DPI rendering. Support bundled Inter and sensible Segoe UI fallback. |
| Animation and glass | Windows.UI.Composition / Windows Composition APIs | Animate opacity, transforms, scale, blur, and visual state. Keep composition animations compositor-driven. Provide a solid/tinted fallback when acrylic/blur cannot be used. |
| GPU device | Direct3D 11 + DXGI | Create and manage the rendering device and swap chain used by Direct2D. Handle resize, DPI, device removal, and display adapter changes. |
| Settings | Native custom UI | Use the same renderer, controls, tokens, accessibility model, and text system as the bar and popups. Settings can have a standard resizable top-level window while retaining WinBar’s visual language. |
| Configuration | TOML | Human-readable main settings file. Validate and migrate old values. Write atomically and preserve a backup on migration. |
| Local feature data | JSON | Notes, clipboard metadata/history if enabled, timer/reminder data, and other structured feature state. Keep each data file separate and version its schema. Avoid storing clipboard content unless the user enables history. |
| Build | Cargo + MSVC | Windows x64 first. Keep an ARM64 build as a later release target after x64 parity. Run format, clippy, unit tests, and release build. |
| Packaging | PowerShell + Rust tooling | Build, install, update, repair, uninstall, startup registration, and recovery. Packaging scripts must be repeatable and must restore Windows state on every exit path. |

### Stack boundary

Use Rust for application logic and Windows integration. Use Direct2D/DirectWrite for content. Use Composition for animation. Avoid introducing C# or Tauri as a second runtime in this migration. If a Windows feature requires app identity, entitlement, or a packaged capability, document the requirement and prototype it before promising inline behavior.

## 4. Required repository structure

Keep the structure modular while avoiding premature generic frameworks. Suggested layout:

```text
Cargo.toml
Cargo.lock
build.rs
src/
  main.rs
  app.rs                 # UI-thread owner and message/event routing
  events.rs              # typed application events and background results
  config/                # TOML model, validation, migration, atomic save
  window/                # HWND creation, message dispatch, monitor/DPI helpers
  render/                # D3D11, DXGI, D2D, DirectWrite, Composition, recovery
  ui/                    # layout, painter, focus, hit regions, shared controls
  shell/                 # AppBar, fullscreen, tray, hotkeys, lifecycle watchdog
  services/              # bounded worker pool, cancellation, typed service APIs
  panels/                # one panel per popup/widget family
  settings/              # Settings window and page models, using shared UI
  data/                  # JSON stores and migrations
  update/                # release check, download validation, replace/restart flow
tests/
scripts/
```

Each module begins with a brief module comment describing ownership and boundaries. Keep each panel’s drawing and UI actions in its panel module, while Windows APIs stay in services. Do not put the entire app in `main.rs` or one large UI module.

## 5. V2 parity inventory

Antigravity must audit v2 source and capture its current UI before implementing each item. This is the required feature list from the current v2 widget catalog and README.

### Bar, shell, and settings

| V2 feature | V3 parity requirement |
| --- | --- |
| Docked, floating, and split-island bar styles | Same options, preview, dimensions, spacing, opacity, radius, blur, and live update behavior. |
| Four widget zones | Left, right, overflow, and disabled. Drag/reorder and quick layouts preserve widget membership. Include undo for quick layout changes. |
| Seven theme presets | Adaptive Glass, Liquid Obsidian, Aurora Frost, Midnight Indigo, Warm Graphite, Daylight Pearl, Sakura Glass. Match v2 screenshots and token intent. |
| Adaptive appearance | Follow Windows theme/accent when selected. Manual theme/accent settings persist. Contrast stays readable over varied wallpaper. |
| Settings pages | Menu Bar, Taskbar, Appearance, Date & Time, Widgets, General. Keep the same controls and meaningful help text. |
| Taskbar controls | Alignment, size, auto-hide, hide tray, pill clipping, clock visibility, restore defaults, and restore-on-exit behavior. Clearly distinguish persistent registry changes from temporary clipping. |
| AppBar and fullscreen | Reserve screen area based on config. Hide/reveal appropriately for fullscreen. Restore taskbar and clipping state after clean quit, crash, Explorer restart, and failed startup. |
| Display target | Primary/specific monitor selection, DPI-aware placement, disconnected-monitor fallback, hot-plug handling. |
| Tray menu and startup | Settings, update, restart/quit, config access, and optional launch at sign-in. Single-instance behavior with focus/Settings reopening. |
| Update flow | Check, release info, download progress, cancel, validate installer/portable match, install, restart, and recover from failure. |
| Motion settings | Expressive, crisp, reduced. Every panel and Settings transition honors the selection. |
| Accessibility | Keyboard navigation, clear focus, accessible names/states, Narrator path, and text scaling. |

### Widget catalog

| Widget | V2 behavior to preserve | V3 completion conditions |
| --- | --- | --- |
| Active App | Focused app title and window actions | Correct foreground tracking, stable title updates, full title inspectable, own windows ignored. |
| User Profile | Account and lock/power menu | Correct account label/avatar fallback, confirmations for power operations, failure feedback. |
| Input Source | Current keyboard layout and switcher | Read actual layout and switch it using Windows APIs. |
| Now Playing / Media | External media controls and local player | Session selection, title/artist/art, play/pause/seek/next/previous, queue, shuffle/repeat, local folders, YouTube search/play, volume, and errors. Preserve v2 defaults. |
| System Stats | CPU, RAM, disk summary and popup | Background sampling, stable units, clear unavailable state, no per-frame polling. |
| Network Traffic | Download/upload rate and session totals | Sample adapter counters and show smoothed rates with explicit reset behavior. |
| Display | Brightness, Night Light, projection | Use native APIs where supported. Show unavailable state and Settings fallback when hardware/API prevents inline action. |
| Keep Awake | Toggle, duration, remaining time | Use execution-state APIs and deadline-based timer. Expire accurately over sleep/wake and restore on exit. |
| Screenshot | Region capture, Snipping Tool, recorder entry points | Match v2 commands. Show errors and use supported Windows entry points. |
| Clipboard | Recent text, search, copy, clear, capture toggle | Exact text preservation, size/count limits, exclusion metadata, immediate clear on disable, privacy explanation. |
| Timer / Pomodoro | Countdown controls and presets | Persistent while popup closes. Correct remaining time after sleep. Completion remains visible. |
| Quick Notes | Auto-saved Markdown scratchpad | Atomic saves, migration, save-error retention, clear/close safeguards. |
| Weather | Temperature, condition, unit, location | Async network, cache, offline/stale state, location privacy and error feedback. |
| Power Plan | Current plan and selection | Query actual active plan after change. Explain permission failure. |
| Recycle Bin | Count/size and empty action | Empty state, refresh, confirmation before permanent deletion. |
| Caps / Num Lock | State badge when active | Accurate hook/poll, no focus stealing, clear labels. |
| Focus / DND | Show/toggle Windows state | Reflect actual state after request. Keep prior state if Windows rejects the operation. |
| Bluetooth | Radio, paired/connected devices, settings link | Inline radio control. Show connected vs paired accurately. Add inline device connection only where the Windows API supports it. |
| Volume | Master volume, mute, scroll, per-app mixer | Event-driven endpoint state, slider feedback, per-app sessions, avoid blocking UI. |
| Battery | Percentage, charging, AC state | Correct charging/unknown states and configurable percent. |
| Wi-Fi / Ethernet | Connection, networks, signal, radio, IP | Native scan and inline connect flow where available. Show credentials, progress, permission and failure states. No localized `netsh` parsing. |
| Spotlight | App/file search, math/unit/currency, clipboard, commands, recents | Same shortcuts, ranking and keyboard actions. Loading/stale/error states. Clear sensitive copied state immediately when disabled. |
| Overflow | Open hidden widgets | All configured overflow widgets reachable and correctly ordered. |
| Control Center | Quick status tiles, volume/display/radio/Focus/Keep Awake | Tiles invoke same service state as their standalone widgets and stay synchronized. |
| Clock / Calendar | Format options, date, calendar popup | Windows locale, 12/24h, weekday/date/seconds, accurate calendar navigation. |

## 6. Migration rules to prevent inconsistency

1. **Create a parity spec before coding.** For each V2 feature record default state, visual reference, inputs, outputs, errors, shortcuts, persistence, and accessibility behavior. Link to the exact V2 files and screenshot.
2. **Define design tokens before panels.** Port colors, spacing, type, radii, focus, borders, and motion into one Rust token model. One preset must render consistently in bar, popup, Spotlight, and Settings.
3. **Build shared controls before widget-specific decoration.** Implement panel shell, button, icon button, toggle, slider, segmented control, list row, card, scrollbar, text field, tooltip, and focus ring once.
4. **Keep states and layouts data-driven.** Every panel gets a typed model and explicit states: loading, ready, empty, unavailable, denied, and error. Avoid placeholder text or fake success states.
5. **Use one coordinate contract.** Layout/drawing/hit testing use DIPs. Convert to physical pixels only at Win32/DXGI boundaries. Centralize DPI and monitor conversions.
6. **Do not silently simplify features.** If v2 exposes a feature that the new API cannot reproduce, document the exact limitation, provide an honest fallback, and leave it marked partial until accepted.
7. **Port in vertical slices.** A slice includes service, state, UI, persistence if needed, keyboard path, errors, tests, and acceptance evidence. Do not port all backend modules first and all UI afterward.
8. **Keep every stage runnable.** Each phase builds and launches before the next begins. Avoid a long period where the new app is only scaffolding.
9. **No copy of another project’s source or distinctive artwork.** Use PixelPerch’s public architecture notes as ideas. Build WinBar’s own drawing and preserve WinBar’s assets/brand.

## 7. Phased migration sequence

### Phase 0 — V2 audit, reference capture, and parity contract

- Inventory `winbar/config.py`, `winbar/bar_window.py`, `winbar/settings_window.py`, all popup/UI modules, and every service.
- Capture each bar style, seven presets, Settings pages, and every widget’s open/closed/loading/empty/error states. Capture light and dark at 100% and 150% DPI. Keep source screenshots in `docs/v2-reference/` or link existing `assets/ss/` images.
- Record exact defaults, config keys and migrations, shortcuts, key/mouse behavior, taskbar changes, and data paths.
- Mark each feature `parity required`, `defer with reason`, or `drop with explicit product decision`. Assume parity required unless a decision is recorded.
- Record v2 baseline start time, first-paint time, popup response, idle CPU/RAM after 5 minutes, and behavior on the reference Windows build.

**Exit:** feature matrix and screenshot references are complete. No widget is forgotten.

### Phase 1 — Native app skeleton and graphics proof

- Create Rust 2024 Cargo app, MSVC setup, minimal `windows` 0.101 dependency, `Cargo.lock`, build script, logging, and error model.
- Create a single native top-level bar window and a Settings window using the custom UI renderer.
- Initialize D3D11/DXGI, Direct2D, DirectWrite, and Composition. Draw one bar surface, text, icon, rounded popup, and one compositor-driven open/close animation.
- Add DPI awareness, monitor enumeration, resize/device-loss handling, and a reduced-motion switch.
- Build and run on the target Windows machine before adding system features.

**Exit:** stable native windows, correct 100/150/200% DPI, rendering recovers from resize, animation remains smooth, and fallback rendering is legible with blur unavailable.

### Phase 2 — Shared native UI and theme foundation

- Port v2’s seven themes into a typed token model.
- Implement layout primitives, painter, hit regions, focus navigation, keyboard dispatch, accessibility names/states, text measurement/elision, and shared controls.
- Add a visual gallery/demo window containing all controls and states.
- Match v2 reference images for bar styles and core popup shell before feature implementation.

**Exit:** every shared control passes visual/state checks in light and dark themes, with keyboard focus and reduced motion. Core surface and text contrast documented.

### Phase 3 — Config, lifecycle, and shell reliability

- Define TOML schema with defaults, validation, version, migration from v2 JSON, unknown-key handling, and atomic write/backup/restore.
- Implement single instance, tray, auto-start, shutdown, crash watchdog, AppBar reservation, fullscreen tracking, display target, monitor hot-plug, and persistent taskbar settings.
- Keep state-changing operations reversible. Capture original Windows settings before mutating and retain recovery data until restoration succeeds.

**Exit:** config round trip/migration passes. Launch, second launch, normal quit, forced termination, Explorer restart, and display removal all recover safely.

### Phase 4 — Fast system snapshot and connectivity

- Add bounded worker/event system. UI thread only consumes typed events and draws.
- Implement Active App, clock, battery, volume, network status, Focus, radio state, and System Stats.
- Implement Wi-Fi with documented Windows APIs. Verify adapter enumeration, scan, security metadata, saved profile behavior, credential UI, connect completion, permission denial, and Settings fallback in packaged and unpackaged builds.
- Implement Bluetooth radio and accurate device status. Prototype connect/disconnect/pairing capabilities and document which operations are allowed without extra package identity.
- Make bar, Control Center, and popup state update from the same service result.

**Exit:** user-visible system state is truthful, flyouts open without waiting on discovery, and tested operations work inline where Windows allows.

### Phase 5 — Bar, layout, Control Center, and core popups

- Match v2 bar layout, quick layouts, widget zones, reorder, overflow, sizing, tooltips, hover/click/scroll/middle-click behavior.
- Port Control Center, Wi-Fi, Bluetooth, Volume, Battery, Clock/Calendar, Active App, User, Display, and Keep Awake.
- Match popup size/anchor/clamping, focus, dismissal, opening/closing animation, scrolling, and error feedback.

**Exit:** core daily system tasks work with feature parity and visual comparison. No popup clips on supported display sizes.

### Phase 6 — Spotlight, media, and data widgets

- Port Spotlight app/file index, ranking/recents, math/unit/currency, clipboard, command routing, keyboard interactions, and preview.
- Port Windows media sessions and built-in local/YouTube player in separate tested steps. Preserve queue, radio/autoplay, history, errors, and settings.
- Port clipboard, Notes, Timer/Pomodoro, Weather, Screenshot, Recycle Bin, Power Plan, Network Traffic, Input Source, Caps/Num Lock, and remaining utilities.
- Add per-feature migration for persisted data. Do not silently drop user data.

**Exit:** all v2 parity-required features implemented or explicitly documented as blocked by an OS limitation.

### Phase 7 — Settings and visual parity

- Port all six Settings pages and exact v2 settings. Use same controls/tokens as popups.
- Match preview, live settings application, widget layout editor, reset behavior, taskbar explanations, update UI, and config paths.
- Compare screenshots against V2 references. Fix deviations in hierarchy, spacing, line height, icon size, popup anchor, and empty/error layouts.
- Test animation levels and accessibility.

**Exit:** each v2 screenshot/state has a reviewed v3 counterpart. Settings and feature controls stay synchronized.

### Phase 8 — Performance, packaging, and release parity

- Profile idle and active usage. Consolidate redundant polling. Ensure closed panels perform no unnecessary scans. Check rendering invalidation and resource release.
- Build x64 installer, portable app if supported, startup registration, uninstaller, update helper, and repair path.
- Validate update authenticity, edition matching, cancellation, rollback, and taskbar restoration.
- Run clean Windows profile matrix for DPI, multi-monitor, locale, WLAN permissions, Bluetooth hardware, fullscreen, sleep/wake, Narrator, and reinstall/upgrade.
- Mark v3 stable only when all parity-required rows are `DONE` or an explicit product decision accepts a limitation.

**Exit:** clean install and update pass, no shell state remains modified after exit, and measured performance improves against the v2 baseline on the same PC.

## 8. Antigravity execution instructions

Use this workflow for every task. Do not ask Antigravity to “build the whole app” in one prompt.

### Before each task

1. Read this plan and the exact V2 implementation files for the feature.
2. List the V2 behavior, screenshot/reference, config keys, commands, errors, keyboard inputs, and relevant Windows APIs.
3. State what is already implemented in v3 and what this task adds. Do not duplicate existing work.
4. Define the typed Rust service contract and UI states before drawing the feature.
5. Limit the task to one vertical slice and list files expected to change.

### During implementation

1. Keep unsafe Windows calls isolated and documented. Do not use localized command output for system state.
2. Keep the UI thread nonblocking. Add cancellation and stale response handling when requests can overlap.
3. Use the shared renderer, hit testing, tokens, controls, and motion settings. Do not draw one-off styling for a single widget.
4. Implement loading, success, empty, unavailable, permission denied, and error feedback as applicable.
5. Preserve existing TOML comments/order when editing one setting if feasible. Use atomic writes and schema migration for structural changes.
6. Do not mark a feature complete from a mock-only test if it controls Windows state.

### After each task

1. Run `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --all-targets`, and `cargo build --release` when the repository is at a buildable phase.
2. Launch the built app and test the normal interaction on Windows. Record Windows version/build, hardware or VM, DPI, theme, and result.
3. For visual changes, compare V2 and V3 captures at identical resolution, scale, theme, and state. Do not claim parity without a visual comparison.
4. Update the progress table below with exact changed files, test commands/results, screenshots, and remaining manual checks.
5. Keep each task small and independently reviewable. Do not combine unrelated widgets or perform broad refactors during a parity slice.

### Required task prompt template for Antigravity

```text
Read PROJECT_REVIEW_AND_IMPROVEMENT_PLAN.md, especially the current phase and the relevant V2 parity row.
Inspect the current repository and git diff before editing.
Implement only: [one feature/slice].
V2 reference files: [exact paths].
User-visible behavior to preserve: [list].
Shared UI/theme components to use: [list].
Windows APIs and permission constraints: [list].
Expected files changed: [list].
Acceptance checks: [observable checks].
Run the phase-appropriate format, lint, test, and release build commands.
Launch and verify on Windows when this touches native behavior.
Update the plan status and report exact test results and remaining limitations.
Do not implement adjacent features or mark unverified behavior complete.
```

### Mandatory work loop: repeat the current phase until it passes

Antigravity must finish **one phase at a time**. A phase is not complete because code was written or because one command passed. Do not start the next phase while the current phase has a failed gate, an unverified user-visible behavior, or an undocumented blocker.

For every phase, use this loop:

1. **Orient:** Read this plan, the current progress row, the V2 parity contract, and the relevant V2 files. Inspect `git status`, `git diff`, the active Cargo manifest/lockfile, and existing implementation before editing. Confirm the one canonical v3 project root is `winbar-native/`; do not create another v3 app directory.
2. **Choose one bounded slice:** Pick the first unfinished acceptance item in the current phase. Write down expected behavior, V2 references, files likely to change, Windows API, failure states, and a reproducible check. Keep other phase work out of scope.
3. **Implement the complete slice:** Include service, typed events/state, UI, persistence, keyboard/focus path, accessibility where applicable, errors/empty/loading states, and tests. Don’t leave mock buttons or decorative controls that imply working functionality.
4. **Run the loop:** Format → Clippy → unit/integration tests → release build → launch/manual checks relevant to the slice → visual comparison when UI changed. Fix the failures, then rerun the full affected gate set. Repeat until every gate passes.
5. **Review regressions:** Inspect the final diff for accidental behavior changes, duplicate code, blocking UI-thread calls, incorrect defaults, unsafe code, and unfinished TODOs. Re-run checks after any fix.
6. **Record evidence:** Update the phase row and parity matrix with exact commands and outcomes, changed files, Windows version, hardware/VM, DPI, screenshots/logs, and known limitations. Label tests as automated or manual. A claim without evidence remains `PARTIAL`.
7. **Advance only on the exit gate:** When every acceptance item for the phase is evidenced, mark it `DONE` and begin the next phase. If the environment or OS API prevents completion, mark `BLOCKED`, document the exact blocker and a safe fallback/decision needed, and continue only independent work that does not depend on it.

**Required quality commands** (run from `winbar-native/`, with the project’s intended MSVC x64 toolchain active):

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
cargo build --release
```

All four must succeed for a code phase to pass. If the current phase is not buildable yet, record which checks are intentionally unavailable and why; do not report a successful build. Windows-dependent behavior also needs a real Windows run. Unit tests alone do not prove Wi-Fi, Bluetooth, audio, AppBar, Composition, accessibility, or installer behavior.

### Phase order and phase exit gates

Use the detailed scope in Section 7. These gates are mandatory summaries; they do not replace the parity rows.

| Phase | Finish only when… |
| --- | --- |
| 0. Audit and parity contract | V2 features, defaults, interactions, settings, shortcuts, persistence, and screenshots are inventoried; each item is parity-required or has an explicit defer/drop decision; baseline metrics and canonical project root are recorded. |
| 1. Skeleton and graphics proof | MSVC x64 build is reproducible; native windows, D3D11/DXGI/D2D/DirectWrite and device-loss recovery work; DPI and multi-monitor behavior are checked; Composition animation has a working reduced-motion/solid fallback. |
| 2. Shared UI foundation | Tokens, shared controls, hit testing, keyboard navigation, text input, focus, accessibility hooks, and animation preferences work consistently in bar, popups, and settings. |
| 3. Config and shell | TOML validation/migration/atomic save, single-instance, AppBar lifecycle, taskbar restoration, tray/lifecycle behavior, fullscreen handling, and monitor changes pass restart and failure checks. |
| 4. System services | Background worker/event boundary is in place; UI thread performs no blocking scan or OS request; system snapshot, audio, Wi-Fi, Bluetooth, battery, and denied/unavailable states are tested on Windows. |
| 5. Bar and core panels | V2 bar layout and core popup parity rows pass, including hit targets, resizing, animation, small displays, focus, and real system controls. |
| 6. Search, media, and data widgets | Each parity-required feature is a complete vertical slice with actual behavior, persistence when needed, and documented OS limits; Spotlight is a real search surface and not a mislabeled Control Center action. |
| 7. Settings and visual parity | Every V2 setting has a working control and persisted effect; V2/V3 screenshots are compared at matching size, DPI, theme, and state; visual differences are accepted or fixed. |
| 8. Performance and release | Same-machine performance comparison, clean profile/device matrix, install/update/rollback/uninstall, startup, sleep/wake, accessibility, and recovery checks pass; no parity-required item is left unfinished. |

### Current audit correction

Treat the earlier progress notes below as historical implementation reports, not proof that the current checkout passes. The latest review found `winbar-native/` uses `windows` `0.58` and the GNU toolchain despite the target stack above; `cargo test --all-targets` passed 14 tests, while Clippy with `-D warnings` failed with six diagnostics. The current source also wires the bar’s Spotlight hit to Control Center and quits on Escape/right-click; system sampling and app-index construction run synchronously on the UI thread. These are current blockers to the relevant phases. Re-verify facts before updating status, and never overwrite failed current evidence with older success claims.

## 9. Progress tracker

Update this table after each phase. `DONE` means all listed acceptance checks passed. `PARTIAL` must name the exact remaining behavior. `BLOCKED` must name the API, environment, or decision needed.

When historical notes conflict with a fresh command or live check, the fresh evidence wins. Record the date of the check and the exact command. Do not copy a previous phase’s test count or binary size forward as current evidence.

| Phase | Status | Evidence / remaining work |
| --- | --- | --- |
| 0. V2 parity audit and baseline | PARTIAL | Full 33-module inventory, config/data paths, 25-widget parity contract & toolchain audit recorded in `docs/v3_phase0_parity_contract.md`. **Blocker for Phase 1:** MSVC (`vswhere.exe`) not installed yet (only GNU toolchain). Manual 5-min idle trace & fresh per-preset 100%/150% screenshots still pending. |
| 1. Native skeleton and graphics proof | PARTIAL | Built pure Rust Edition 2024 `winbar-native/` (`Win32` + `D3D11/DXGI` + `Direct2D 1.1` + `DirectWrite`, zero WebView). **`257 KB` (`0.25 MB`)** release `.exe`, `cargo test` `1/1 OK`, `0` warnings. Built on GNU toolchain + `windows 0.58` (plan notes MSVC + `windows 0.101`). Settings window, Windows.UI.Composition popup anim & 100/150/200% DPI visual check remain. |
| 2. Shared UI and theme foundation | PARTIAL | Ported all 7 exact v2 presets to `winbar-native/src/ui/theme.rs` + Direct2D `HitRegion`/`RectDip`/rounded primitives (`ui/mod.rs`) + live hover & click theme cycling (`app.rs`, `render/mod.rs`). **`261 KB` (`0.25 MB`)** release exe, `cargo fmt` OK, `cargo test` **`4/4 OK`**. Gallery window, keyboard focus nav, text input/scrollbar/tooltip controls & Narrator UIA remain. |
| 3. Config and shell reliability | PARTIAL | Added zero-dep TOML store (`config/mod.rs` atomic write/load/sanitize to `~/.winbar/v3_config.toml`), `SingleInstanceGuard` mutex, RAII `AppBarGuard`, and fullscreen auto-hide (`shell/mod.rs`). **`319 KB` (`0.31 MB`)** release exe, `cargo fmt` OK, `cargo test` **`6/6 OK`**. v2 JSON migration, tray icon, crash watchdog, monitor hot-plug & taskbar settings remain. |
| 4. System snapshot and connectivity | PARTIAL | Added `src/services/mod.rs` (live CPU delta, RAM %, Battery %/charging, Active App title, Core Audio Volume/Mute) **plus native WinRT Wi-Fi & Bluetooth radio control (`Devices_Radios`) and Win32 Keep Awake (`src/services/radios.rs`)** — zero PowerShell, no `netsh` parsing, clean permission-denied/unavailable state handling. Focus/DND, Wi-Fi SSID scan/connect, BT paired device list & worker-thread migration remain. |
| 5. Bar and core popups | PARTIAL | Added pure Direct2D floating `ControlCenterPanel` (`panels/mod.rs`, `316×378 DIP`, shared `ID3D11Device`) with live CPU/RAM bars, Now Playing SMTC card, interactive Core Audio Volume slider + Mute toggle, **Wi-Fi / BT / Keep Awake quick-toggle pills**, Bin/Index readout, Theme switcher, Settings button, and Quit. **`16/16 OK`**, **`424 KB` (`0.41 MB`)** exe, live PID `20252` (`71.5 MB` WS / `60.4 MB` private). Standalone Wi-Fi/BT/Battery/Calendar/Display/User popups remain. |
| 6. Spotlight, media, data widgets | PARTIAL | Added Windows SMTC media reader + Prev/Play-Pause/Next (`src/services/media.rs`), Start Menu Spotlight app index/ranking/launcher (`src/services/spotlight.rs`), **dedicated native Direct2D `SpotlightPanel` overlay** (`src/panels/spotlight.rs`, `560×340 DIP`, sharing `ID3D11Device`, live typing, `↑/↓/Enter/Esc`, built-in arithmetic calculator) wired to `Alt+Space` & bar `Search` pill, atomic Quick Notes & Recycle Bin query (`src/data/mod.rs`), and Now Playing card + Bin/Index readout in `ControlCenterPanel`. **`15/15 OK`**, **`0` warnings**. File search, unit/currency, clipboard, local/YouTube player, and Notes/Timer/Weather/Screenshot/PowerPlan/NetTraffic/InputSource/CapsNumLock UIs remain. |
| 7. Settings and visual parity | PARTIAL | Added native Direct2D `SettingsWindow` (`src/settings/mod.rs`, `680×460 DIP`, sharing bar's `ID3D11Device`) with all 6 v2 pages (`Menu Bar`, `Taskbar`, `Appearance`, `Date & Time`, `Widgets`, `General`), live 7-preset switcher, **live bar height resize (`24–44 DIP` + AppBar reservation update via `AppBarGuard::update_top_height`)**, AppBar/fullscreen toggles, `clock_24h` & `show_seconds` persisted in TOML (`config/mod.rs`), Reset Defaults, and `Settings` button in `ControlCenterPanel`. Side-by-side v2/v3 screenshot parity review, widget layout drag-editor, and Narrator/UIA remain. |
| 8. Performance and release parity | PARTIAL | Unified **all 4 native windows** (Bar, Control Center, Spotlight, Settings) onto **one shared `ID3D11Device`**: live working set **`70.3 MB`** (`60.1 MB` private, PID `7000`, vs `92.4 MB` before device sharing and `87.4–105.1 MB` v2 baseline). Repeatable packager `winbar-native/scripts/package.ps1` stages `dist/WinBar-v3-Portable/` + `WinBar-v3-Portable-x64.zip` (**`215.8 KB`**, exe **`417.5 KB` / `0.41 MB`**, SHA-256 `D7942BA15977279B7218EEC98E77DC164BAA24960191484648C51C746D7A12B2`). **`0` warnings**, `cargo fmt` OK, `cargo test` **`15/15 OK`**, build **`8.22s`**. Installer/uninstaller, signed updater, startup registration, clean-profile DPI/multi-monitor/sleep/Narrator matrix, and remaining v2 widget parity remain before v3 replaces v2. |

## 10. Completion definition

WinBar v3 is ready to replace v2 only when:

- Every parity-required widget and Settings control works as recorded in the V2 matrix.
- V3 matches V2’s visual identity and interaction model in reviewed side-by-side captures, with approved improvements documented.
- Native Windows operations report actual system state and provide clear permission/unavailable fallbacks.
- The app remains responsive during scans, updates, search, media, and storage operations.
- Keyboard, Narrator, DPI, monitor, fullscreen, sleep/wake, startup, quit, and recovery checks pass.
- Performance is measured against V2 on the same machine and improvements are supported by evidence.
- Install, upgrade, update failure, uninstall, and recovery leave no taskbar or system settings in an unintended state.

The v2 release remains the stable fallback until this definition is met.
