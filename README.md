<div align="center">
  <img src="assets/winbar.png" alt="WinBar Logo" width="96" height="96" />
  <h1>WinBar</h1>
  <p><strong>A clean, smooth macOS-style top menu bar for Windows 11.</strong></p>
  <p>
    <a href="https://github.com/harshverma-25/Win-Mac-Bar/releases/latest">
      <img src="https://img.shields.io/github/v/release/harshverma-25/Win-Mac-Bar?style=flat-square&color=007AFF" alt="Latest Release" />
    </a>
    <a href="LICENSE">
      <img src="https://img.shields.io/badge/license-MIT-green?style=flat-square" alt="MIT License" />
    </a>
    <img src="https://img.shields.io/badge/platform-Windows%2011-0078D4?style=flat-square" alt="Windows 11" />
  </p>
</div>

---

## Screenshots

| Full Desktop (Top Menu Bar + Floating Taskbar) |
| :---: |
| ![WinBar Desktop](assets/ss/ss.png) |

| Menu Bar Close-Up | Settings Window |
| :---: | :---: |
| ![Menu Bar](assets/ss/winbar.png) | ![WinBar Settings](assets/ss/menubar.png) |

---

## Download (Latest Release — v2.0.2)

No Python installation required. Pick either option below:

| Edition | Best For | Direct Download |
| :--- | :--- | :--- |
| **Windows Installer** | Most users (Start Menu shortcut, optional auto-start, uninstaller, in-app auto-updates) | [**Download WinBar-Setup-v2.0.2.exe**](https://github.com/harshverma-25/Win-Mac-Bar/releases/latest/download/WinBar-Setup-v2.0.2.exe) |
| **Portable `.exe`** | Running without installing (single executable) | [**Download WinBar-Portable.exe**](https://github.com/harshverma-25/Win-Mac-Bar/releases/latest/download/WinBar-Portable.exe) |
| **All Releases** | Release notes & older versions | [**GitHub Releases**](https://github.com/harshverma-25/Win-Mac-Bar/releases/latest) |

> **Built-in Auto-Updater:** WinBar checks GitHub Releases on launch and shows a macOS-style **Software Update** popup (plus a blue dot badge in **Settings → General**) so you can update in-place without uninstalling.

---

## What's Included

- **macOS Look & Feel:** 7 frosted glass presets (`Adaptive Glass`, `Liquid Obsidian`, `Aurora Frost`, `Midnight Indigo`, `Warm Graphite`, `Daylight Pearl`, `Sakura Glass`), Windows 11 DWM Acrylic blur, `Docked`, `Floating`, and `Split Islands` bar styles, and automatic light/dark contrast.
- **25+ Customizable Widgets:** Organize widgets across **Left**, **Right**, **Overflow (`•••`)**, and **Off**:
  - **System & Status:** Active App menu, Control Center, Wi-Fi / Ethernet, Bluetooth (paired devices + radio toggle), Battery (charging bolt + `%`), Sound / Volume (scroll + per-app mixer), Focus / DND, Display & Brightness, Privacy Dots (mic & camera), Input Source, Power Plan, System Stats (CPU / RAM / Disk), Network Traffic.
  - **Daily Utilities:** Date & Time + Calendar, Spotlight Search (`Alt+Space` / `Ctrl+Space`), User Profile & Power menu, Keep Awake (Caffeine), Screenshot, Clipboard History, Timer / Pomodoro, Quick Notes, Weather, Recycle Bin.
- **Built-in Music Player:** Controls Spotify, browsers, local music, and YouTube playback directly from the menu bar with 4 compact/full display modes, album art, queue, and Bluetooth audio switching.
- **Spotlight Launcher (`Alt+Space`):** Fast app launcher, inline math/unit/currency converter, file search, clipboard search, and quick commands (`lock`, `sleep`, `play <song>`).
- **Windows 11 Taskbar Controls:** Center/Left alignment, Small/Normal size, Auto-hide, Hide right-side tray, or Floating Pill mode via UI Automation — with a one-click **Restore Windows Defaults** button.

---

## RAM & Resource Usage

WinBar is built with **Python + PyQt6** and tuned to stay light in the background:

- **Memory (RAM):** **~77–105 MB** at idle *(Windows 11, Python 3.14 + PyQt6, idle desktop with popups closed, measured via Settings → General and Task Manager)*. Popups, Spotlight, and the Settings window are lazy-loaded only when opened, and Pillow is not used.
- **CPU:** **~0% at idle** — background polling uses coalesced timers and worker threads, and UIA taskbar clipping only updates when taskbar bounds change.

---

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Alt + Space` | Open Spotlight Search *(customizable in Settings → Widgets)* |
| `Scroll` on Volume / Brightness | Adjust volume or screen brightness directly on the bar |
| `Middle-click` on Volume | Mute / unmute audio |
| `Right-click` on Bar or Tray Icon | Open Settings, Check for Updates, Restart, or Quit |

---

## Run from Source (Developers)

```powershell
git clone https://github.com/harshverma-25/Win-Mac-Bar.git
cd Win-Mac-Bar
python -m venv .venv
.venv\Scripts\python.exe -m pip install -r requirements.txt
.venv\Scripts\pythonw.exe winbar.py
```

Or double-click `run_winbar.bat`.

> **Tip:** Drop `SF Pro` `.ttf`/`.otf` files into `assets/fonts/` and WinBar will automatically load them on startup.  
> User settings and logs are stored in `~/.winbar/`.

---

## License

Released under the [MIT License](LICENSE).
