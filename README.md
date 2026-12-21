# WinBar

A clean, smooth **macOS-style top menu bar for Windows 11** built with Python and PyQt6.

## Features
- **macOS Glass Presets & Themes:** 7 curated surface styles (`Adaptive Glass`, `Liquid Obsidian`, `Aurora Frost`, `Midnight Indigo`, `Warm Graphite`, `Daylight Pearl`, `Sakura Glass`), Auto / Dark / Light modes, Windows 11 DWM Acrylic blur, `Docked`, `Floating`, and `Split Islands` bar styles, and live **Windows Accent Color** sync (plus manual color swatches).
- **Cupertino / SF Symbols–Style Icons:** Bundled static **Inter** typography, uniform 20px optical centerline icons, dynamic battery with green charging bolt (`%` on the left), stacked Control Center toggle pills, and circular Windows account avatar.
- **25 Customizable Widgets:** Organize across **Left**, **Right**, **Overflow (`•••`)**, and **Off**:
  - *Core:* Active App (window actions menu), Date & Time (calendar), Control Center, Wi-Fi / Ethernet, Battery, Sound / Volume (scroll + per-app mixer), Bluetooth, Focus / DND, Spotlight Search (`Alt+Space` / `Ctrl+Space`), User Profile & Power menu, Input Source, Overflow (`•••`), Privacy Dots (orange mic / green camera).
  - *Utilities:* Display & Brightness, Keep Awake (timed Caffeine), Screenshot / Snip, Clipboard History (last 20), Timer / Pomodoro, Quick Notes (auto-saved), Weather (`°C / °F`, locally cached), Power Plan switcher, Recycle Bin, System Stats (CPU / RAM / Disk), Network Traffic (`↓ / ↑`), Caps / Num Lock badge.
- **Built-in Music Player (SMTC + Local + YouTube):** Dynamic 4-mode menu bar widget (`Full`, `Compact`, `Controls Only`, `Dynamic Spinning Icon`), album art, equalizer bars, `Player / Up Next / Local` tabs, automatic similar-song radio, recently played quick switcher, auto-retry with format fallback, and automatic Bluetooth audio output switching.
- **macOS-Style Spotlight Launcher (`Alt+Space`):** Two-column floating launcher with fuzzy/acronym app search, real native icons, inline math & percentage evaluator, offline unit & cached currency conversions, debounced file search, clipboard history, web bangs (`g`, `yt`, `gh`, `w`), `play <song>`, and live hotkey conflict detection.
- **Native Windows 11 Taskbar Controls:** Alignment, size (`Small`/`Normal`), auto-hide, search bar, combine mode, Task View, Widgets, Chat, clock, and zero-injection UI Automation region clipping (`Hide right-side tray` or `Floating pill`), with **Restore Windows Defaults**.
- **macOS System Settings–Style Preferences:** Sidebar pages (`Menu Bar`, `Taskbar`, `Appearance`, `Date & Time`, `Widgets`, `General`) with live mini-bar, Now Playing, and clock previews, drag-and-drop widget layout, and Import/Export config.

## Download & Install (Recommended)
1. Go to the [**Releases**](https://github.com/harshverma-25/Win-Mac-Bar/releases) page.
2. Download **`WinBar-Setup-v1.0.4.exe`** (Windows installer with Start Menu shortcut, optional auto-start, and uninstaller) — or **`WinBar-Portable.exe`** (no install needed).
3. Run it and enjoy! *(No Python required.)*

## Run from Source (Developers)
```powershell
python -m venv .venv
.venv\Scripts\python.exe -m pip install -r requirements.txt
.venv\Scripts\pythonw.exe winbar.py
```
Or double-click `run_winbar.bat`.

> Tip: Drop `SF Pro` `.ttf`/`.otf` files into `assets/fonts/` and WinBar will automatically load them on startup.
> Config & logs live in `~/.winbar/`.
