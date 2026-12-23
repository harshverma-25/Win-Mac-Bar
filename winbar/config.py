"""WinBar configuration manager with 4-zone layout, key-diff signals, and safe migration."""

from __future__ import annotations

import datetime
import json
import logging
import sys
import winreg
from copy import deepcopy
from pathlib import Path
from typing import Any

from PyQt6.QtCore import QObject, pyqtSignal
from winbar.storage import atomic_write_text

CONFIG_DIR = Path.home() / ".winbar"
CONFIG_FILE = CONFIG_DIR / "config.json"
RUN_REG_PATH = r"Software\Microsoft\Windows\CurrentVersion\Run"
RUN_REG_NAME = "WinBar"

# Human-readable metadata and accurate unique icons for every supported widget.
WIDGET_CATALOG: dict[str, dict[str, str]] = {
    "active_app": {"label": "Active App", "desc": "Focused app name with window actions menu", "icon": "app_window"},
    "user": {"label": "User Profile", "desc": "Windows account avatar with Lock & Power menu", "icon": "user"},
    "language": {"label": "Input Source", "desc": "Keyboard layout badge (A / HI) & switcher", "icon": "keyboard"},
    "media": {"label": "Now Playing", "desc": "Play/pause icon & media controls popover", "icon": "media_play"},
    "sys_stats": {"label": "System Stats", "desc": "Compact CPU, RAM & disk summary + popover", "icon": "activity"},
    "net_traffic": {"label": "Network Traffic", "desc": "Live download/upload speed + session totals", "icon": "net_speed"},
    "display": {"label": "Display", "desc": "Brightness slider, Night Light & projection", "icon": "sun"},
    "keep_awake": {"label": "Keep Awake", "desc": "Prevent sleep indefinitely or on a timer", "icon": "coffee"},
    "screenshot": {"label": "Screenshot", "desc": "Region snip, Snipping Tool & recorder", "icon": "camera"},
    "clipboard": {"label": "Clipboard", "desc": "Last 20 copied text items with click-to-copy", "icon": "clipboard"},
    "timer": {"label": "Timer / Pomodoro", "desc": "Countdown timer & 25m Pomodoro presets", "icon": "timer"},
    "notes": {"label": "Quick Notes", "desc": "Auto-saved local markdown scratchpad", "icon": "notes"},
    "weather": {"label": "Weather", "desc": "Live temperature & conditions (cached locally)", "icon": "cloud"},
    "power_plan": {"label": "Power Plan", "desc": "Switch Windows power plans", "icon": "bolt"},
    "recycle_bin": {"label": "Recycle Bin", "desc": "Deleted item count/size & one-click Empty", "icon": "trash"},
    "capslock": {"label": "Caps / Num Lock", "desc": "Badge shown only when Caps or Num Lock is ON", "icon": "key_lock"},
    "dnd": {"label": "Focus / DND", "desc": "Windows Do Not Disturb / Focus status toggle", "icon": "dnd"},
    "bluetooth": {"label": "Bluetooth", "desc": "Bluetooth status & device settings", "icon": "bluetooth"},
    "volume": {"label": "Sound / Volume", "desc": "Master slider, scroll & per-app mixer", "icon": "volume_high"},
    "battery": {"label": "Battery", "desc": "Monochrome fill, charging bolt & optional %", "icon": "battery"},
    "wifi": {"label": "Wi-Fi / Ethernet", "desc": "Signal or wired icon, scan & local IP copy", "icon": "wifi_3"},
    "search": {"label": "Spotlight Search", "desc": "Apps, math & commands (Alt+Space)", "icon": "search"},
    "overflow": {"label": "Overflow (•••)", "desc": "Dropdown holding widgets placed in Overflow", "icon": "overflow"},
    "control_center": {"label": "Control Center", "desc": "Quick tiles, Display & Sound sliders", "icon": "control_center"},
    "clock": {"label": "Date & Time", "desc": "Clock & interactive monthly calendar", "icon": "clock"},
}

LAYOUT_ZONES = ("left", "right", "overflow", "disabled")

DEFAULT_CONFIG: dict[str, Any] = {
    "preset": "adaptive_glass",  # see THEME_PRESETS in winbar.theme
    "bar_style": "docked",  # "docked" | "floating" | "islands"
    "theme_mode": "auto",  # "auto" | "dark" | "light"
    "corner_style": "rounded",  # "sharp" | "soft" | "rounded"
    "corner_radius": 10,  # 0..16 continuous radius
    "blur_strength": 100,  # 0..100 Acrylic blur strength
    "bar_height": 28,
    "item_spacing": 0,
    "bar_opacity": 1.0,
    "accent_color": "system",  # "system" or "#RRGGBB"
    "adaptive_contrast": True,
    "reactive_media_tint": False,
    "show_visualizer": True,
    "media_bar_style": "full",  # "dynamic_icon" | "controls" | "compact" | "full"
    "media_show_art": True,
    "media_scroll_title": True,
    "media_wheel_action": "volume",  # "volume" | "skip"
    "media_volume": 85,
    "media_shuffle": False,
    "media_repeat": "off",  # "off" | "all" | "one"
    "music_folders": [],
    "clipboard_capture": True,
    "taskbar_restore_on_exit": False,
    "spotlight_hotkey": "alt_space",  # "alt_space" | "ctrl_space"
    "spotlight_files": True,
    "spotlight_conversions": True,
    "spotlight_clipboard": True,
    "spotlight_recents": True,
    "taskbar_hide_tray": False,
    "taskbar_hide_clock": True,
    "taskbar_pill_mode": True,
    "taskbar_pill_radius": 11,
    "taskbar_pill_padding": 10,
    "popup_blur": False,
    "motion_mode": "expressive",  # "expressive" | "crisp" | "reduced"
    "preview_wallpaper": "daylight",  # "aurora" | "midnight" | "sunset" | "ocean" | "daylight"
    "font_family": "SF Pro Text",
    "font_size": 12.5,
    "show_battery_percent": True,
    "weather_unit": "C",  # "C" | "F"
    "clock_24h": False,
    "clock_show_weekday": True,
    "clock_show_date": True,
    "clock_show_seconds": False,
    "auto_hide_fullscreen": True,
    "reserve_screen_space": True,
    "auto_check_updates": True,
    "display_target": "primary",
    "layout": {
        "left": [
            "user",
            "active_app",
            "media",
        ],
        "right": [
            "sys_stats",
            "dnd",
            "bluetooth",
            "volume",
            "battery",
            "wifi",
            "search",
            "overflow",
            "control_center",
            "clock",
        ],
        "overflow": [
            "display",
            "keep_awake",
            "screenshot",
            "clipboard",
            "timer",
            "notes",
            "weather",
        ],
        "disabled": [
            "language",
            "net_traffic",
            "power_plan",
            "recycle_bin",
            "capslock",
        ],
    },
}


class ConfigManager(QObject):
    """Singleton configuration store emitting both `changed` and diffed `keys_changed`."""

    changed = pyqtSignal(dict)
    keys_changed = pyqtSignal(dict, set)
    save_failed = pyqtSignal(str)
    saved = pyqtSignal()

    def __init__(self) -> None:
        super().__init__()
        self._data: dict[str, Any] = self._load()

    def _sanitize(self, raw: dict[str, Any]) -> dict[str, Any]:
        merged = deepcopy(DEFAULT_CONFIG)
        for key, value in raw.items():
            if key == "layout" and isinstance(value, dict):
                continue
            if key in merged:
                merged[key] = value

        # Migrate legacy corner_radius int -> honest Win11 corner_style
        if "corner_style" not in raw and "corner_radius" in raw:
            try:
                rad = int(raw["corner_radius"])
                merged["corner_style"] = "sharp" if rad <= 0 else ("soft" if rad <= 6 else "rounded")
            except Exception:
                pass

        # Migrate legacy 3-zone layout (hidden -> overflow / disabled)
        raw_layout = raw.get("layout") if isinstance(raw.get("layout"), dict) else DEFAULT_CONFIG["layout"]
        layout: dict[str, list[str]] = {z: [] for z in LAYOUT_ZONES}
        seen: set[str] = set()

        zone_sources = [
            ("left", raw_layout.get("left", [])),
            ("right", raw_layout.get("right", [])),
            ("overflow", raw_layout.get("overflow", raw_layout.get("hidden", []))),
            ("disabled", raw_layout.get("disabled", [])),
        ]
        for zone, items in zone_sources:
            if not isinstance(items, list):
                continue
            for wid in items:
                if isinstance(wid, str) and wid in WIDGET_CATALOG and wid not in seen:
                    layout[zone].append(wid)
                    seen.add(wid)

        # Place newly added widgets cleanly in disabled (never cluttering Overflow unexpectedly!)
        for wid in WIDGET_CATALOG:
            if wid not in seen:
                if wid == "active_app":
                    layout["left"].insert(0, wid)
                else:
                    layout["disabled"].append(wid)

        if merged["bar_style"] not in ("docked", "floating", "islands"):
            merged["bar_style"] = "floating"
        if merged["theme_mode"] not in ("auto", "dark", "light"):
            merged["theme_mode"] = "auto"
        if merged["corner_style"] not in ("sharp", "soft", "rounded"):
            merged["corner_style"] = "rounded"
        if merged["motion_mode"] not in ("expressive", "crisp", "reduced"):
            merged["motion_mode"] = "expressive"
        if merged["preview_wallpaper"] not in ("aurora", "midnight", "sunset", "ocean", "daylight"):
            merged["preview_wallpaper"] = "aurora"
        if merged["media_bar_style"] not in ("dynamic_icon", "controls", "compact", "full"):
            merged["media_bar_style"] = "full"
        if merged["media_wheel_action"] not in ("volume", "skip"):
            merged["media_wheel_action"] = "volume"
        if merged.get("media_repeat") not in ("off", "all", "one"):
            merged["media_repeat"] = "off"
        try:
            merged["media_volume"] = max(0, min(100, int(merged.get("media_volume", 85))))
        except Exception:
            merged["media_volume"] = 85
        if merged["weather_unit"] not in ("C", "F"):
            merged["weather_unit"] = "C"
        if merged["spotlight_hotkey"] not in ("alt_space", "ctrl_space"):
            merged["spotlight_hotkey"] = "alt_space"
        acc = merged.get("accent_color", "system")
        if not isinstance(acc, str) or (acc != "system" and not (len(acc) == 7 and acc.startswith("#") and all(c in "0123456789abcdefABCDEF" for c in acc[1:]))):
            merged["accent_color"] = "system"
        if not isinstance(merged.get("font_family"), str) or not merged["font_family"].strip():
            merged["font_family"] = "SF Pro Text"

        merged["layout"] = layout
        folders = merged.get("music_folders", [])
        merged["music_folders"] = list(dict.fromkeys(p for p in folders if isinstance(p, str) and p.strip()))[:32] if isinstance(folders, list) else []
        try:
            merged["corner_radius"] = max(0, min(16, int(merged["corner_radius"])))
        except Exception:
            merged["corner_radius"] = 10
        try:
            merged["taskbar_pill_radius"] = max(0, min(18, int(merged["taskbar_pill_radius"])))
        except Exception:
            merged["taskbar_pill_radius"] = 11
        try:
            merged["taskbar_pill_padding"] = max(0, min(24, int(merged["taskbar_pill_padding"])))
        except Exception:
            merged["taskbar_pill_padding"] = 10
        for bkey in (
            "clipboard_capture",
            "taskbar_restore_on_exit",
            "spotlight_files",
            "spotlight_conversions",
            "spotlight_clipboard",
            "spotlight_recents",
            "taskbar_hide_tray",
            "taskbar_hide_clock",
            "taskbar_pill_mode",
            "adaptive_contrast",
            "reactive_media_tint",
            "popup_blur",
            "show_visualizer",
            "media_show_art",
            "media_scroll_title",
            "media_shuffle",
            "show_battery_percent",
            "clock_24h",
            "clock_show_weekday",
            "clock_show_date",
            "clock_show_seconds",
            "auto_hide_fullscreen",
            "reserve_screen_space",
            "auto_check_updates",
        ):
            merged[bkey] = bool(merged.get(bkey, DEFAULT_CONFIG[bkey]))
        try:
            merged["blur_strength"] = max(0, min(100, int(merged["blur_strength"])))
        except Exception:
            merged["blur_strength"] = 78
        try:
            merged["bar_height"] = max(24, min(40, int(merged["bar_height"])))
        except Exception:
            merged["bar_height"] = 29
        try:
            merged["item_spacing"] = max(0, min(14, int(merged["item_spacing"])))
        except Exception:
            merged["item_spacing"] = 2
        try:
            merged["bar_opacity"] = max(0.15, min(1.0, float(merged["bar_opacity"])))
        except Exception:
            merged["bar_opacity"] = 0.48
        if not isinstance(merged.get("display_target"), str) or not merged["display_target"].strip():
            merged["display_target"] = "primary"
        try:
            merged["font_size"] = max(11.0, min(15.0, float(merged["font_size"])))
        except Exception:
            merged["font_size"] = 12.5
        return merged

    def _load(self) -> dict[str, Any]:
        if CONFIG_FILE.exists():
            try:
                with CONFIG_FILE.open("r", encoding="utf-8-sig") as fh:
                    raw = json.load(fh)
                if isinstance(raw, dict):
                    return self._sanitize(raw)
            except Exception as exc:
                logging.warning("Corrupt config.json backed up: %s", exc)
                try:
                    stamp = datetime.datetime.now().strftime("%Y%m%d_%H%M%S")
                    backup = CONFIG_DIR / f"config.corrupt.{stamp}.json"
                    CONFIG_FILE.replace(backup)
                except Exception:
                    logging.warning("Failed to back up corrupt config.json", exc_info=True)
        return deepcopy(DEFAULT_CONFIG)

    def save(self) -> bool:
        try:
            atomic_write_text(CONFIG_FILE, json.dumps(self._data, indent=2))
            self.saved.emit()
            return True
        except Exception:
            logging.warning("Failed to save config.json", exc_info=True)
            self.save_failed.emit("Could not save settings. Check folder permissions and free disk space.")
            return False

    @property
    def data(self) -> dict[str, Any]:
        return self._data

    def get(self, key: str, default: Any = None) -> Any:
        return self._data.get(key, default)

    def update(self, **kwargs: Any) -> None:
        dirty: set[str] = set()
        for key, value in kwargs.items():
            if self._data.get(key) != value:
                dirty.add(key)
            self._data[key] = value
        self._data = self._sanitize(self._data)
        self.save()
        if dirty:
            self.keys_changed.emit(self._data, dirty)
            self.changed.emit(self._data)

    def set_layout(
        self,
        left: list[str],
        right: list[str],
        overflow: list[str],
        disabled: list[str],
    ) -> None:
        self._data["layout"] = {
            "left": list(left),
            "right": list(right),
            "overflow": list(overflow),
            "disabled": list(disabled),
        }
        self._data = self._sanitize(self._data)
        self.save()
        self.keys_changed.emit(self._data, {"layout"})
        self.changed.emit(self._data)

    def move_widget(self, wid: str, target_zone: str, index: int | None = None) -> None:
        if wid not in WIDGET_CATALOG or target_zone not in LAYOUT_ZONES:
            return
        cur = {z: list(self._data["layout"].get(z, [])) for z in LAYOUT_ZONES}
        for z in LAYOUT_ZONES:
            if wid in cur[z]:
                cur[z].remove(wid)
        if index is None or index < 0 or index > len(cur[target_zone]):
            cur[target_zone].append(wid)
        else:
            cur[target_zone].insert(index, wid)
        self.set_layout(cur["left"], cur["right"], cur["overflow"], cur["disabled"])

    def reorder_widget(self, wid: str, delta: int) -> None:
        cur = {z: list(self._data["layout"].get(z, [])) for z in LAYOUT_ZONES}
        for z in LAYOUT_ZONES:
            if wid in cur[z]:
                idx = cur[z].index(wid)
                new_idx = max(0, min(len(cur[z]) - 1, idx + delta))
                if new_idx != idx:
                    cur[z].pop(idx)
                    cur[z].insert(new_idx, wid)
                    self.set_layout(cur["left"], cur["right"], cur["overflow"], cur["disabled"])
                return

    def export_to(self, path: Path) -> bool:
        try:
            path.write_text(json.dumps(self._data, indent=2), encoding="utf-8")
            return True
        except Exception:
            logging.warning("Failed to export config to %s", path, exc_info=True)
            return False

    def import_from(self, path: Path) -> bool:
        try:
            raw = json.loads(path.read_text(encoding="utf-8"))
            if not isinstance(raw, dict):
                return False
            previous = self._data
            self._data = self._sanitize(raw)
            if not self.save():
                self._data = previous
                return False
            self.keys_changed.emit(self._data, set(self._data.keys()))
            self.changed.emit(self._data)
            return True
        except Exception:
            logging.warning("Failed to import config from %s", path, exc_info=True)
            return False

    def reset_defaults(self) -> None:
        self._data = deepcopy(DEFAULT_CONFIG)
        self.save()
        self.keys_changed.emit(self._data, set(self._data.keys()))
        self.changed.emit(self._data)

    @staticmethod
    def is_startup_enabled() -> bool:
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN_REG_PATH, 0, winreg.KEY_READ) as key:
                winreg.QueryValueEx(key, RUN_REG_NAME)
                return True
        except OSError:
            return False

    @staticmethod
    def set_startup_enabled(enabled: bool) -> None:
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN_REG_PATH, 0, winreg.KEY_SET_VALUE) as key:
                if enabled:
                    if getattr(sys, "frozen", False):
                        cmd = f'"{sys.executable}"'
                    else:
                        script = Path(__file__).resolve().parent.parent / "winbar.py"
                        pythonw = Path(sys.executable).with_name("pythonw.exe")
                        exe = str(pythonw if pythonw.exists() else Path(sys.executable))
                        cmd = f'"{exe}" "{script}"'
                    winreg.SetValueEx(key, RUN_REG_NAME, 0, winreg.REG_SZ, cmd)
                else:
                    try:
                        winreg.DeleteValue(key, RUN_REG_NAME)
                    except FileNotFoundError:
                        pass
        except OSError:
            logging.warning("Failed to toggle startup registry key", exc_info=True)
