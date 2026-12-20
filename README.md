# WinBar

A clean, smooth **macOS-style top menu bar for Windows** built with Python and PyQt6.

## Features
- **Single macOS Glass Theme:** Auto / Dark / Light modes with native Windows 11 DWM Acrylic blur, anti-aliased rounded corners (`Docked`, `Floating`, or `Islands`), subtle vibrancy grain, and live **Windows Accent Color** sync (plus manual color swatches).
- **Cupertino / SF Symbols–Style Icons:** Fill-vs-stroke matched monochrome vector icons on a uniform 20px optical centerline, dynamic monochrome battery with bolt cutout (`%` on the left), exact stacked Control Center toggle pills, and real circular Windows account avatar.
- **25 Customizable Widgets:** Organize every widget across **Left Side**, **Right Side**, **Overflow (`•••`)**, and **Off** — no `File / Edit / View` menus and zero unwanted clutter in `•••`:
  - *Core:* Active App (window actions menu), Date & Time (calendar), Control Center (Wi-Fi / BT / Focus / Keep Awake tiles + Display & Sound sliders), Wi-Fi / Ethernet (scan & IP copy), Battery, Sound / Volume (scroll + async per-app mixer), Bluetooth, Focus / DND, Spotlight Search (`Alt+Space` — fuzzy apps, inline math, quick commands), User Profile & Power menu, Input Source, Overflow (`•••`), Privacy Dots (orange mic / green camera).
  - *Utilities:* Display & Brightness, Keep Awake (timed Caffeine), Screenshot / Snip, Clipboard History (last 20), Timer / Pomodoro, Quick Notes (auto-saved), Weather (`°C / °F`, locally cached), Power Plan switcher, Recycle Bin (count/size + Empty), System Stats (CPU / RAM / Disk + Task Manager), Network Traffic (`↓ / ↑` + session totals + IP), Caps / Num Lock badge.
- **macOS System Settings–Style Preferences:** Sidebar UI (`Layout`, `Appearance`, `Widgets`, `System`) with a **live mini-bar preview**, search filter, drag-and-drop + quick move buttons, visual style cards, color swatches, live clock preview, and Import/Export config.
- **Smooth & Reliable:** Diffed live config updates (zero slider stutter), coalesced 500ms tick scheduler, `QThreadPool` async polling, hover-scrubbing between open popups, single-click outside auto-hide, fullscreen fade auto-hide, `TaskbarCreated` Explorer-restart recovery, tray icon, and crash-safe AppBar cleanup.

## Download & Install (Recommended)
1. Go to the [**Releases**](https://github.com/harshverma-25/WinBar/releases) page.
2. Download **`WinBar-Setup-v1.0.1.exe`** (proper Windows installer with Start Menu shortcut, optional auto-start, and uninstaller) — or **`WinBar-Portable.exe`** (no install needed).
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
