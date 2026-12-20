# WinBar

An authentic, ultra-smooth **macOS menu bar for Windows** built with Python and PyQt6.

## Features
- **Single macOS Glass Theme:** Auto-adapts to Windows Dark/Light mode with native DWM Acrylic frosted blur, `28px` height, rounded pill hover/active states, and SF-style typography (`SF Pro Text` / `Inter` / `Segoe UI Variable Text`).
- **Crisp Monochrome Icons:** HiDPI SVG icons styled after SF Symbols (Control Center, Wi-Fi, dynamic charging Battery with `%` on the left, Volume, Bluetooth, Focus/DND, Media, Spotlight Search, Input Language, User, Overflow `•••`).
- **No App Menus:** Strictly customizable **Left** and **Right** icon zones (no `File / Edit / View`).
- **Interactive Popups:** Frosted glass popups for Control Center (brightness & volume sliders, Wi-Fi/BT/Focus tiles), Wi-Fi networks, Battery details, Volume slider, Monthly Calendar, Media controls, Spotlight Search, User/Power menu, and Overflow (`•••`).
- **Drag-and-Drop GUI Preferences:** Right-click the bar → **WinBar Settings…** to drag icons between **Left Side**, **Right Side**, and **Hidden (`•••`)**, reorder ranks, and customize bar height, spacing, opacity, battery `%`, clock format, and startup — applied live.
- **AppBar & Fullscreen Auto-Hide:** Reserves top screen space so maximized windows sit cleanly below the bar, and auto-hides for fullscreen apps/games.

## Setup & Run
```powershell
python -m venv .venv
.venv\Scripts\python.exe -m pip install -r requirements.txt
.venv\Scripts\pythonw.exe winbar.py
```
Or double-click `run_winbar.bat`.

> Tip: Drop `SF Pro` `.ttf`/`.otf` files into `assets/fonts/` and WinBar will automatically load them on startup.

