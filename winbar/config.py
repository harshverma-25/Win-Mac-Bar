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
    "media": {"label": "Now Playing", "desc": "Play/pause icon & media controls popover", "icon": "media_play"},
    "sys_stats": {"label": "System Stats", "desc": "Compact CPU, RAM & disk summary + popover", "icon": "activity"},
    "screenshot": {"label": "Screenshot", "desc": "Region snip, Snipping Tool & recorder", "icon": "camera"},
    "clipboard": {"label": "Clipboard", "desc": "Last 20 copied text items with click-to-copy", "icon": "clipboard"},
    "timer": {"label": "Timer / Pomodoro", "desc": "Countdown timer & 25m Pomodoro presets", "icon": "timer"},
    "notes": {"label": "Quick Notes", "desc": "Auto-saved local markdown scratchpad", "icon": "notes"},
    "weather": {"label": "Weather", "desc": "Live temperature & conditions (cached locally)", "icon": "cloud"},
    "search": {"label": "Spotlight Search", "desc": "Apps, math & commands (Alt+Space)", "icon": "search"},
    "control_center": {"label": "Control Center", "desc": "Wi-Fi, Bluetooth, Battery, Display & Sound", "icon": "control_center"},
    "clock": {"label": "Date & Time", "desc": "Clock & interactive monthly calendar", "icon": "clock"},
}

LAYOUT_ZONES = ("left", "right", "disabled")

DEFAULT_CONFIG: dict[str, Any] = {
    "preset": "adaptive_glass",  # see THEME_PRESETS in winbar.theme
    "bar_style": "docked",  # "docked" | "floating" | "islands"
    "theme_mode": "auto",  # "auto" | "dark" | "light"
    "corner_style": "rounded",  # "sharp" | "soft" | "rounded"
    "corner_radius": 10,  # 0..16 continuous radius
    "blur_strength": 100,  # 0..100 Acrylic blur strength
    "bar_height": 28,
    "item_spacing": 2,
    "bar_opacity": 0.48,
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
    "popup_blur": True,
    "motion_mode": "expressive",  # "expressive" | "crisp" | "reduced"
    "preview_wallpaper": "daylight",  # "aurora" | "midnight" | "sunset" | "ocean" | "daylight"
    "font_family": "Segoe UI Variable Text",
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
            "search",
            "control_center",
            "clock",
        ],
        "disabled": [
            "screenshot",
            "clipboard",
            "timer",
            "notes",
            "weather",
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

    _ENUM_RULES: dict[str, tuple[tuple[str, ...], str]] = {
        "bar_style": (("docked", "floating", "islands"), "floating"),
        "theme_mode": (("auto", "dark", "light"), "auto"),
        "corner_style": (("sharp", "soft", "rounded"), "rounded"),
        "motion_mode": (("expressive", "crisp", "reduced"), "expressive"),
        "preview_wallpaper": (("aurora", "midnight", "sunset", "ocean", "daylight"), "aurora"),
        "media_bar_style": (("dynamic_icon", "controls", "compact", "full"), "full"),
        "media_wheel_action": (("volume", "skip"), "volume"),
        "media_repeat": (("off", "all", "one"), "off"),
        "weather_unit": (("C", "F"), "C"),
        "spotlight_hotkey": (("alt_space", "ctrl_space"), "alt_space"),
    }
    _INT_BOUNDS: dict[str, tuple[int, int, int]] = {
        "media_volume": (0, 100, 85),
        "corner_radius": (0, 16, 10),
        "taskbar_pill_radius": (0, 18, 11),
        "taskbar_pill_padding": (0, 24, 10),
        "blur_strength": (0, 100, 78),
        "bar_height": (24, 40, 29),
        "item_spacing": (0, 14, 2),
    }
    _FLOAT_BOUNDS: dict[str, tuple[float, float, float]] = {
        "bar_opacity": (0.15, 1.0, 0.48),
        "font_size": (11.0, 15.0, 12.5),
    }
    _BOOL_KEYS: tuple[str, ...] = (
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
    )

    @staticmethod
    def _sanitize_layout(raw_layout: Any) -> dict[str, list[str]]:
        """Migrate legacy 4-zone/3-zone layouts (overflow & hidden -> disabled) and enforce uniqueness."""
        src = raw_layout if isinstance(raw_layout, dict) else DEFAULT_CONFIG["layout"]
        layout: dict[str, list[str]] = {z: [] for z in LAYOUT_ZONES}
        seen: set[str] = set()
        zone_sources = (
            ("left", src.get("left", [])),
            ("right", src.get("right", [])),
            ("disabled", src.get("overflow", src.get("hidden", []))),
            ("disabled", src.get("disabled", [])),
        )
        for zone, items in zone_sources:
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
                    layout["disabled"].append(wid)
        return layout

    @staticmethod
    def _is_valid_accent(acc: Any) -> bool:
        if not isinstance(acc, str):
            return False
        if acc == "system":
            return True
        return len(acc) == 7 and acc.startswith("#") and all(c in "0123456789abcdefABCDEF" for c in acc[1:])

    def _sanitize(self, raw: dict[str, Any]) -> dict[str, Any]:
        merged = deepcopy(DEFAULT_CONFIG)
        for key, value in raw.items():
            if key != "layout" and key in merged:
                merged[key] = value

        # Migrate legacy corner_radius int -> honest Win11 corner_style
        if "corner_style" not in raw and "corner_radius" in raw:
            try:
                rad = int(raw["corner_radius"])
                merged["corner_style"] = "sharp" if rad <= 0 else ("soft" if rad <= 6 else "rounded")
            except (TypeError, ValueError):
                pass

        for key, (allowed, fallback) in self._ENUM_RULES.items():
            if merged.get(key) not in allowed:
                merged[key] = fallback

        if not self._is_valid_accent(merged.get("accent_color", "system")):
            merged["accent_color"] = "system"
        if not isinstance(merged.get("font_family"), str) or not merged["font_family"].strip():
            merged["font_family"] = "SF Pro Text"
        if not isinstance(merged.get("display_target"), str) or not merged["display_target"].strip():
            merged["display_target"] = "primary"

        merged["layout"] = self._sanitize_layout(raw.get("layout"))
        folders = merged.get("music_folders", [])
        merged["music_folders"] = (
            list(dict.fromkeys(p for p in folders if isinstance(p, str) and p.strip()))[:32]
            if isinstance(folders, list)
            else []
        )

        for key, (lo, hi, fallback) in self._INT_BOUNDS.items():
            try:
                merged[key] = max(lo, min(hi, int(merged.get(key, fallback))))
            except (TypeError, ValueError):
                merged[key] = fallback
        for key, (lo, hi, fallback) in self._FLOAT_BOUNDS.items():
            try:
                merged[key] = max(lo, min(hi, float(merged.get(key, fallback))))
            except (TypeError, ValueError):
                merged[key] = fallback
        for bkey in self._BOOL_KEYS:
            merged[bkey] = bool(merged.get(bkey, DEFAULT_CONFIG[bkey]))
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
        disabled: list[str],
    ) -> None:
        self._data["layout"] = {
            "left": list(left),
            "right": list(right),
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
        self.set_layout(cur["left"], cur["right"], cur["disabled"])

    def reorder_widget(self, wid: str, delta: int) -> None:
        cur = {z: list(self._data["layout"].get(z, [])) for z in LAYOUT_ZONES}
        for z in LAYOUT_ZONES:
            if wid in cur[z]:
                idx = cur[z].index(wid)
                new_idx = max(0, min(len(cur[z]) - 1, idx + delta))
                if new_idx != idx:
                    cur[z].pop(idx)
                    cur[z].insert(new_idx, wid)
                    self.set_layout(cur["left"], cur["right"], cur["disabled"])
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
