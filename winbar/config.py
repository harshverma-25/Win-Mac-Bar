"""WinBar configuration manager with live Qt change notifications."""

from __future__ import annotations

import json
import sys
import winreg
from copy import deepcopy
from pathlib import Path
from typing import Any

from PyQt6.QtCore import QObject, pyqtSignal

CONFIG_DIR = Path.home() / ".winbar"
CONFIG_FILE = CONFIG_DIR / "config.json"
RUN_REG_PATH = r"Software\Microsoft\Windows\CurrentVersion\Run"
RUN_REG_NAME = "WinBar"

# Human-readable metadata for every supported widget.
WIDGET_CATALOG: dict[str, dict[str, str]] = {
    "active_app": {"label": "Active App", "desc": "Currently focused app name in bold (left side)", "icon": "airplay"},
    "user": {"label": "User Profile", "desc": "Windows account avatar with Lock & Power menu", "icon": "user"},
    "language": {"label": "Input Source", "desc": "Keyboard layout badge (A / EN) & switcher", "icon": "airplay"},
    "media": {"label": "Now Playing", "desc": "Play/pause icon & media controls popup", "icon": "media_play"},
    "sys_stats": {"label": "System Stats", "desc": "Compact CPU / RAM % & live network speed", "icon": "activity"},
    "net_traffic": {"label": "Network Traffic", "desc": "Live download & upload speed (↓ / ↑)", "icon": "activity"},
    "display": {"label": "Display & Brightness", "desc": "Brightness slider, Night Light & projection", "icon": "sun"},
    "keep_awake": {"label": "Keep Awake", "desc": "Caffeine toggle with timed durations", "icon": "coffee"},
    "screenshot": {"label": "Screenshot", "desc": "Region snip, full-screen capture & recorder", "icon": "camera"},
    "clipboard": {"label": "Clipboard History", "desc": "Recent copied text items with click-to-copy", "icon": "clipboard"},
    "timer": {"label": "Timer / Pomodoro", "desc": "Countdown timer & 25m Pomodoro presets", "icon": "timer"},
    "notes": {"label": "Quick Notes", "desc": "Local markdown scratchpad", "icon": "notes"},
    "weather": {"label": "Weather", "desc": "Live temperature & conditions (cached)", "icon": "cloud"},
    "power_plan": {"label": "Power Plan", "desc": "Switch Power Saver, Balanced & Performance", "icon": "bolt"},
    "recycle_bin": {"label": "Recycle Bin", "desc": "Deleted count/size & one-click Empty", "icon": "trash"},
    "capslock": {"label": "Caps / Num Lock", "desc": "Subtle badge shown only when active", "icon": "lock"},
    "dnd": {"label": "Focus / DND", "desc": "Do Not Disturb moon toggle", "icon": "dnd"},
    "bluetooth": {"label": "Bluetooth", "desc": "Bluetooth status & device settings", "icon": "bluetooth"},
    "volume": {"label": "Sound / Volume", "desc": "Speaker icon, scroll & slider popup", "icon": "volume_high"},
    "battery": {"label": "Battery", "desc": "Dynamic battery icon, optional % & info", "icon": "battery"},
    "wifi": {"label": "Wi-Fi", "desc": "Signal strength icon & network popup", "icon": "wifi_3"},
    "search": {"label": "Spotlight Search", "desc": "Quick app & web launcher overlay", "icon": "search"},
    "overflow": {"label": "Hidden Items (•••)", "desc": "Dropdown for widgets placed in Hidden", "icon": "overflow"},
    "control_center": {"label": "Control Center", "desc": "macOS tiles, brightness & volume sliders", "icon": "control_center"},
    "clock": {"label": "Date & Time", "desc": "Clock & interactive monthly calendar", "icon": "clock"},
}

DEFAULT_CONFIG: dict[str, Any] = {
    "bar_style": "floating",  # "docked" | "floating" | "islands"
    "bar_height": 30,
    "corner_radius": 10,
    "blur_strength": 75,  # 0..100
    "item_spacing": 2,
    "bar_opacity": 0.48,  # lower tint so real Acrylic blur shines through cleanly
    "accent_color": "system",  # "system" or hex like "#0A84FF"
    "adaptive_contrast": False,
    "show_battery_percent": True,
    "clock_24h": False,
    "clock_show_weekday": True,
    "clock_show_date": True,
    "clock_show_seconds": False,
    "auto_hide_fullscreen": True,
    "reserve_screen_space": True,
    "font_family": "SF Pro Text",
    "font_size": 13,
    "layout": {
        "left": [
            "active_app",
        ],
        "right": [
            "media",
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
        "hidden": [
            "sys_stats",
            "language",
            "user",
        ],
    },
}


class ConfigManager(QObject):
    """Singleton configuration store emitting `changed` on every update."""

    changed = pyqtSignal(dict)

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

        # Ensure every known widget appears exactly once across left/right/hidden.
        layout = {"left": [], "right": [], "hidden": []}
        seen: set[str] = set()
        raw_layout = raw.get("layout") if isinstance(raw.get("layout"), dict) else DEFAULT_CONFIG["layout"]
        for zone in ("left", "right", "hidden"):
            items = raw_layout.get(zone, [])
            if not isinstance(items, list):
                continue
            for wid in items:
                if isinstance(wid, str) and wid in WIDGET_CATALOG and wid not in seen:
                    layout[zone].append(wid)
                    seen.add(wid)

        for wid in WIDGET_CATALOG:
            if wid not in seen:
                if wid == "active_app":
                    layout["left"].insert(0, wid)
                else:
                    layout["hidden"].append(wid)

        if merged["bar_style"] not in ("docked", "floating", "islands"):
            merged["bar_style"] = "floating"
        merged["layout"] = layout
        merged["bar_height"] = max(24, min(40, int(merged["bar_height"])))
        merged["corner_radius"] = max(0, min(18, int(merged["corner_radius"])))
        merged["blur_strength"] = max(0, min(100, int(merged["blur_strength"])))
        merged["item_spacing"] = max(0, min(16, int(merged["item_spacing"])))
        merged["bar_opacity"] = max(0.15, min(1.0, float(merged["bar_opacity"])))
        merged["font_size"] = max(11, min(16, int(merged["font_size"])))
        return merged

    def _load(self) -> dict[str, Any]:
        if CONFIG_FILE.exists():
            try:
                with CONFIG_FILE.open("r", encoding="utf-8") as fh:
                    raw = json.load(fh)
                if isinstance(raw, dict):
                    return self._sanitize(raw)
            except Exception:
                # Back up corrupt config instead of silently discarding the user's file
                import datetime
                try:
                    stamp = datetime.datetime.now().strftime("%Y%m%d_%H%M%S")
                    backup = CONFIG_DIR / f"config.corrupt.{stamp}.json"
                    CONFIG_FILE.replace(backup)
                except Exception:
                    pass
        return deepcopy(DEFAULT_CONFIG)

    def save(self) -> None:
        try:
            CONFIG_DIR.mkdir(parents=True, exist_ok=True)
            with CONFIG_FILE.open("w", encoding="utf-8") as fh:
                json.dump(self._data, fh, indent=2)
        except Exception:
            pass

    @property
    def data(self) -> dict[str, Any]:
        return self._data

    def get(self, key: str, default: Any = None) -> Any:
        return self._data.get(key, default)

    def update(self, **kwargs: Any) -> None:
        for key, value in kwargs.items():
            self._data[key] = value
        self._data = self._sanitize(self._data)
        self.save()
        self.changed.emit(self._data)

    def set_layout(self, left: list[str], right: list[str], hidden: list[str]) -> None:
        self._data["layout"] = {
            "left": list(left),
            "right": list(right),
            "hidden": list(hidden),
        }
        self._data = self._sanitize(self._data)
        self.save()
        self.changed.emit(self._data)

    def reset_defaults(self) -> None:
        self._data = deepcopy(DEFAULT_CONFIG)
        self.save()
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
                    script = Path(__file__).resolve().parent.parent / "winbar.py"
                    pythonw = Path(sys.executable).with_name("pythonw.exe")
                    exe = str(pythonw if pythonw.exists() else Path(sys.executable))
                    winreg.SetValueEx(key, RUN_REG_NAME, 0, winreg.REG_SZ, f'"{exe}" "{script}"')
                else:
                    try:
                        winreg.DeleteValue(key, RUN_REG_NAME)
                    except FileNotFoundError:
                        pass
        except OSError:
            pass
