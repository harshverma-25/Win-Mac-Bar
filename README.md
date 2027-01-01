<div align="center">
  <img src="assets/infinity-bar-obsidian.png" alt="Infinity Bar Logo" width="92" height="92" />

  <h1>Infinity Bar</h1>

  <!-- Animated tagline (lightweight SVG typing banner) -->
  <a href="https://github.com/harshverma-25/infinity-bar/releases/latest">
    <img src="https://readme-typing-svg.demolab.com?font=Inter&weight=600&size=20&duration=2800&pause=1100&color=60A5FA&center=true&vCenter=true&width=620&lines=Native+Rust+%2B+Direct2D+menu+bar+for+Windows+11;Liquid+glass%2C+spring+animations+%26+0%25+idle+CPU;~5.3+MB+standalone+exe+%E2%80%94+no+installer+needed" alt="Infinity Bar — Native Rust + Direct2D menu bar for Windows 11" />
  </a>

  <p>
    <a href="https://github.com/harshverma-25/infinity-bar/releases/latest">
      <img src="https://img.shields.io/github/v/release/harshverma-25/infinity-bar?style=for-the-badge&color=3B82F6&label=Release" alt="Latest Release" />
    </a>
    <a href="https://github.com/harshverma-25/infinity-bar/releases/latest/download/InfinityBar.exe">
      <img src="https://img.shields.io/github/downloads/harshverma-25/infinity-bar/total?style=for-the-badge&color=10B981&label=Downloads" alt="Downloads" />
    </a>
    <a href="LICENSE">
      <img src="https://img.shields.io/badge/License-MIT-A78BFA?style=for-the-badge" alt="MIT License" />
    </a>
    <img src="https://img.shields.io/badge/Windows-11-0078D4?style=for-the-badge&logo=windows11&logoColor=white" alt="Windows 11" />
  </p>

  <br />

  <!-- Primary 1-Click Direct Download CTA -->
  <p>
    <a href="https://github.com/harshverma-25/infinity-bar/releases/latest/download/InfinityBar.exe">
      <img src="https://img.shields.io/badge/%E2%AC%87%EF%B8%8F_Download_InfinityBar.exe_(Latest)-~5.3_MB_Standalone-2563EB?style=for-the-badge" alt="Download Latest InfinityBar.exe" />
    </a>
    &nbsp;
    <a href="https://github.com/harshverma-25/infinity-bar/releases/latest">
      <img src="https://img.shields.io/badge/Optional_Setup_Installer-Releases-1F2937?style=for-the-badge" alt="Download Setup Installer" />
    </a>
  </p>

  <sub>No Python, no admin prompt, no wizard — just double-click <code>InfinityBar.exe</code>. Automatically updates in-place with signed ECDSA P-256 manifests.</sub>
</div>

<br />

<p align="center">
  <img src="assets/Screenshots/Desktop.png" alt="Infinity Bar on Windows 11 Desktop" width="100%" />
</p>

<p align="center">
  <img src="assets/Screenshots/top-bar.png" alt="Infinity Bar Top Menu Bar" width="100%" />
</p>

---

## ✨ Gallery

<table>
  <tr>
    <td width="50%" align="center">
      <b>Control Center</b><br />
      <img src="assets/Screenshots/control-center.png" alt="Control Center" width="100%" />
    </td>
    <td width="50%" align="center">
      <b>Music Player</b><br />
      <img src="assets/Screenshots/Music-player.png" alt="Music Player" width="100%" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <b>Home &amp; Profile Panel</b><br />
      <img src="assets/Screenshots/Profile-bar.png" alt="Profile Panel" width="100%" />
    </td>
    <td width="50%" align="center">
      <b>Weather</b><br />
      <img src="assets/Screenshots/weather.png" alt="Weather Widget" width="100%" />
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <b>System Stats</b><br />
      <img src="assets/Screenshots/sys-main.png" alt="System Stats" width="100%" />
    </td>
    <td width="50%" align="center">
      <b>Settings</b><br />
      <img src="assets/Screenshots/setting.png" alt="Settings Window" width="100%" />
    </td>
  </tr>
</table>

---

## 📥 Download

| Option | Size | Link |
| :--- | :---: | :--- |
| **Standalone `InfinityBar.exe`** *(recommended — always downloads latest)* | **~5.3 MB** | [**Direct Download**](https://github.com/harshverma-25/infinity-bar/releases/latest/download/InfinityBar.exe) |
| **Windows Setup Installer** *(Start Menu, optional auto-start, uninstaller)* | **~3.8 MB** | [**Latest Release**](https://github.com/harshverma-25/infinity-bar/releases/latest) |
| **Release Notes & Checksums** | — | [**All Releases**](https://github.com/harshverma-25/infinity-bar/releases) |

> **Zero-bloat Music setup:** `yt-dlp.exe` is **not** bundled into the download. Infinity Bar fetches it once in the background (with official SHA-256 + PE verification) into `%LOCALAPPDATA%\InfinityBar\components\`.

---

## 🚀 Highlights

- **Native Rust + Direct2D Engine:** Ultra-fast startup, GPU-accelerated liquid glass (`Live` / `Wallpaper` / `Solid` + tint slider), and smooth Windows Composition spring animations.
- **Music Player:** Controls Spotify, browsers (SMTC), and built-in YouTube Music search/radio with live album art, visualizer, queue, and seamless preloading.
- **Control Center:** Wi-Fi, Bluetooth, Battery, Brightness, Volume & per-app audio mixer, Focus/DND, Night Light, and Keep Awake.
- **Home Panel:** Greeting & avatar, Focus timer, Clipboard history with drag-out & live preview, and To-do list.
- **More Widgets:** Date & Time + Calendar, Weather, System Stats (CPU / RAM / Disk), Quick Notes, Screenshot, Timer, Active App, and Spotlight (`Alt + Space`).
- **Drag & Rearrange:** Reorder widgets directly across Left, Right, or Off, or switch presets anytime.
- **Signed Silent Auto-Updater:** Pure-Rust handover updater (zero PowerShell flashes), ECDSA P-256 manifest signatures (`signature_v2`), SHA-256 verification, and automatic health-check rollback.

---

## ⌨️ Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Alt + Space` | Open Spotlight Search |
| `Scroll` on Volume / Brightness | Adjust levels directly from the bar |
| `Middle-click` on Volume | Mute / unmute |
| `Right-click` on Bar or Tray | Settings, Check for Updates, Restart, or Quit |

---

## 🛠️ Build from Source

```powershell
git clone https://github.com/harshverma-25/infinity-bar.git
cd infinity-bar/winbar-native
cargo build --locked --release
```

Output: `winbar-native/target/release/winbar-native.exe`  
User data is stored in `%LOCALAPPDATA%\InfinityBar` *(dev/target builds stay isolated in `~/.winbar-v3-dev`)*.

---

## 📄 License

Released under the [MIT License](LICENSE).
