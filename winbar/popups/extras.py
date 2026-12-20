"""Interactive frosted popups for extra daily-driver WinBar widgets (lazy-loaded)."""

from __future__ import annotations

from typing import Callable

from PyQt6.QtCore import Qt
from PyQt6.QtGui import QGuiApplication
from PyQt6.QtWidgets import (
    QHBoxLayout,
    QLineEdit,
    QPlainTextEdit,
    QPushButton,
    QSlider,
    QWidget,
)

from winbar.config import CONFIG_DIR
from winbar.icons import render_svg_icon
from winbar.popups.base import MacPopup
from winbar.popups.items import _action_row_style, _label, _slider_style
from winbar.services.system_info import (
    empty_recycle_bin,
    format_bytes,
    get_key_locks,
    get_network_traffic_detail,
    get_power_plans,
    get_recycle_bin_info,
    get_system_stats_detail,
    launch_snip,
    open_task_manager,
    open_windows_settings,
    set_brightness,
    set_power_plan,
    window_action,
    window_is_topmost,
)
from winbar.theme import MacThemeTokens

NOTES_FILE = CONFIG_DIR / "notes.md"


class DisplayPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        brightness: int,
        on_brightness_changed: Callable[[int], None],
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=268, parent=parent)
        hdr = QHBoxLayout()
        hdr.addWidget(_label("Display", tokens.fg, 13, bold=True))
        hdr.addStretch()
        val_lbl = _label(f"{brightness}%", tokens.fg_muted, 12, bold=True)
        hdr.addWidget(val_lbl)
        self.body.addLayout(hdr)

        sl = QSlider(Qt.Orientation.Horizontal)
        sl.setRange(5, 100)
        sl.setValue(brightness)
        sl.setStyleSheet(_slider_style(tokens))
        sl.valueChanged.connect(lambda v: (val_lbl.setText(f"{v}%"), set_brightness(v), on_brightness_changed(v)))
        self.body.addWidget(sl)

        for label, icon_name, fn in (
            ("Night Light Settings…", "dnd_outline", lambda: open_windows_settings("ms-settings:nightlight")),
            ("Projection (Win+P)", "airplay", lambda: launch_snip("projection")),
            ("Display Settings…", "settings", lambda: open_windows_settings("ms-settings:display")),
        ):
            btn = QPushButton(f"  {label}")
            btn.setIcon(render_svg_icon(icon_name, tokens.fg, 14))
            btn.setStyleSheet(_action_row_style(tokens))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.clicked.connect(lambda _, f=fn: (self.close(), f()))
            self.body.addWidget(btn)


class KeepAwakePopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        active: bool,
        remaining_text: str,
        on_select_minutes: Callable[[int | None], None],
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=230, parent=parent)
        status = f"Active ({remaining_text})" if (active and remaining_text) else ("Active (Indefinitely)" if active else "Off")
        self.body.addWidget(_label("Keep Awake", tokens.fg, 13, bold=True))
        self.body.addWidget(_label(status, tokens.fg_muted, 11))

        options: list[tuple[str, int | None]] = [
            ("Turn Off" if active else "Indefinitely", 0 if active else -1),
            ("For 15 minutes", 15),
            ("For 30 minutes", 30),
            ("For 1 hour", 60),
            ("For 2 hours", 120),
        ]
        for label, mins in options:
            btn = QPushButton(f"  {label}")
            btn.setStyleSheet(_action_row_style(tokens))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.clicked.connect(lambda _, m=mins: (self.close(), on_select_minutes(m)))
            self.body.addWidget(btn)


class ScreenshotPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=230, parent=parent)
        self.body.addWidget(_label("Capture", tokens.fg, 13, bold=True))
        for label, mode in (
            ("Region Snip", "region"),
            ("Open Snipping Tool", "snipping"),
            ("Screen Recorder", "record"),
        ):
            btn = QPushButton(f"  {label}")
            btn.setIcon(render_svg_icon("camera", tokens.fg, 14))
            btn.setStyleSheet(_action_row_style(tokens))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.clicked.connect(lambda _, m=mode: (self.close(), launch_snip(m)))
            self.body.addWidget(btn)


class ClipboardPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        history: list[str],
        on_clear: Callable[[], None],
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=310, parent=parent)
        hdr = QHBoxLayout()
        hdr.addWidget(_label("Clipboard", tokens.fg, 13, bold=True))
        hdr.addStretch()
        if history:
            clr = QPushButton("Clear")
            clr.setStyleSheet(_action_row_style(tokens))
            clr.setCursor(Qt.CursorShape.PointingHandCursor)
            clr.clicked.connect(lambda: (on_clear(), self.close()))
            hdr.addWidget(clr)
        self.body.addLayout(hdr)

        if not history:
            self.body.addWidget(_label("No recent copied text yet", tokens.fg_muted, 11))
            return

        for text in history[:8]:
            preview = text.replace("\n", " ").strip()
            if len(preview) > 40:
                preview = preview[:39] + "…"
            btn = QPushButton(preview)
            btn.setToolTip(text[:300])
            btn.setStyleSheet(_action_row_style(tokens))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)

            def _copy(val: str = text) -> None:
                cb = QGuiApplication.clipboard()
                if cb is not None:
                    cb.setText(val)
                self.close()

            btn.clicked.connect(_copy)
            self.body.addWidget(btn)


class TimerPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        remaining_sec: int,
        running: bool,
        on_start: Callable[[int], None],
        on_toggle_pause: Callable[[], None],
        on_reset: Callable[[], None],
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=230, parent=parent)
        m, s = divmod(max(0, remaining_sec), 60)
        self.body.addWidget(_label("Timer / Pomodoro", tokens.fg, 13, bold=True))
        self.body.addWidget(_label(f"{m:02d}:{s:02d}" if remaining_sec > 0 else "Ready", tokens.fg_muted, 15, bold=True))

        if remaining_sec > 0:
            ctrl_row = QHBoxLayout()
            p_btn = QPushButton("Pause" if running else "Resume")
            p_btn.setStyleSheet(_action_row_style(tokens))
            p_btn.clicked.connect(lambda: (on_toggle_pause(), self.close()))
            r_btn = QPushButton("Reset")
            r_btn.setStyleSheet(_action_row_style(tokens))
            r_btn.clicked.connect(lambda: (on_reset(), self.close()))
            ctrl_row.addWidget(p_btn)
            ctrl_row.addWidget(r_btn)
            self.body.addLayout(ctrl_row)

        for label, secs in (
            ("25m Pomodoro", 25 * 60),
            ("15m Focus", 15 * 60),
            ("5m Break", 5 * 60),
            ("1m Quick", 60),
        ):
            btn = QPushButton(f"  {label}")
            btn.setIcon(render_svg_icon("timer", tokens.fg, 14))
            btn.setStyleSheet(_action_row_style(tokens))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.clicked.connect(lambda _, sec=secs: (on_start(sec), self.close()))
            self.body.addWidget(btn)


class NotesPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=320, parent=parent)
        self.body.addWidget(_label("Quick Notes", tokens.fg, 13, bold=True))
        editor = QPlainTextEdit()
        editor.setPlaceholderText("Write quick notes or a checklist… (auto-saved)")
        editor.setMinimumHeight(180)
        editor.setStyleSheet(
            f"QPlainTextEdit {{ background: {tokens.tile_bg}; color: {tokens.fg}; border: none; border-radius: 8px; padding: 8px; font-size: 12px; }}"
        )
        try:
            if NOTES_FILE.exists():
                editor.setPlainText(NOTES_FILE.read_text(encoding="utf-8"))
        except Exception:
            pass

        def _save() -> None:
            try:
                CONFIG_DIR.mkdir(parents=True, exist_ok=True)
                NOTES_FILE.write_text(editor.toPlainText(), encoding="utf-8")
            except Exception:
                pass

        editor.textChanged.connect(_save)
        self.body.addWidget(editor)


class RecycleBinPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, on_emptied: Callable[[], None], parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=240, parent=parent)
        count, size = get_recycle_bin_info()
        self.body.addWidget(_label("Recycle Bin", tokens.fg, 13, bold=True))
        if count == 0:
            self.body.addWidget(_label("Empty", tokens.fg_muted, 12))
        else:
            self.body.addWidget(_label(f"{count} item{'s' if count != 1 else ''} · {format_bytes(size)}", tokens.fg_muted, 12))
            emp_btn = QPushButton("  Empty Recycle Bin")
            emp_btn.setIcon(render_svg_icon("trash", tokens.accent_red, 14))
            emp_btn.setStyleSheet(_action_row_style(tokens))
            emp_btn.setCursor(Qt.CursorShape.PointingHandCursor)
            emp_btn.clicked.connect(lambda: (empty_recycle_bin(), on_emptied(), self.close()))
            self.body.addWidget(emp_btn)


class PowerPlanPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=250, parent=parent)
        self.body.addWidget(_label("Power Plan", tokens.fg, 13, bold=True))
        plans = get_power_plans()
        if not plans:
            self.body.addWidget(_label("No power plans detected", tokens.fg_muted, 12))
        for guid, name, active in plans:
            prefix = "✓  " if active else "    "
            btn = QPushButton(f"{prefix}{name}")
            btn.setStyleSheet(_action_row_style(tokens))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.clicked.connect(lambda _, g=guid: (set_power_plan(g), self.close()))
            self.body.addWidget(btn)


class WeatherPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        temp: str,
        detail: str,
        on_refresh: Callable[[], None],
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=265, parent=parent)
        hdr = QHBoxLayout()
        hdr.addWidget(_label("Weather", tokens.fg, 13, bold=True))
        hdr.addStretch()
        hdr.addWidget(_label(temp, tokens.fg, 15, bold=True))
        self.body.addLayout(hdr)
        lbl = _label(detail, tokens.fg_muted, 12)
        lbl.setWordWrap(True)
        self.body.addWidget(lbl)
        ref = QPushButton("  Refresh Weather")
        ref.setIcon(render_svg_icon("cloud", tokens.fg, 14))
        ref.setStyleSheet(_action_row_style(tokens))
        ref.setCursor(Qt.CursorShape.PointingHandCursor)
        ref.clicked.connect(lambda: (on_refresh(), self.close()))
        self.body.addWidget(ref)


class ActiveAppPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        app_name: str,
        hwnd: int,
        on_open_settings: Callable[[], None],
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=230, parent=parent)
        self.body.addWidget(_label(app_name, tokens.fg, 13, bold=True))
        topmost = window_is_topmost(hwnd)
        actions = [
            ("Minimize", "window_min", lambda: window_action(hwnd, "minimize")),
            ("Maximize / Restore", "window_max", lambda: window_action(hwnd, "maximize")),
            ("✓ Always on Top" if topmost else "Always on Top", "pin", lambda: window_action(hwnd, "topmost")),
            ("Close Window", "window_close", lambda: window_action(hwnd, "close")),
        ]
        if hwnd and app_name != "Desktop":
            for label, icon_name, fn in actions:
                btn = QPushButton(f"  {label}")
                btn.setIcon(render_svg_icon(icon_name, tokens.fg, 14))
                btn.setStyleSheet(_action_row_style(tokens))
                btn.setCursor(Qt.CursorShape.PointingHandCursor)
                btn.clicked.connect(lambda _, f=fn: (self.close(), f()))
                self.body.addWidget(btn)
        else:
            self.body.addWidget(_label("No active window focused", tokens.fg_muted, 11))

        s_btn = QPushButton("  WinBar Settings…")
        s_btn.setIcon(render_svg_icon("settings", tokens.fg, 14))
        s_btn.setStyleSheet(_action_row_style(tokens))
        s_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        s_btn.clicked.connect(lambda: (self.close(), on_open_settings()))
        self.body.addWidget(s_btn)


class SystemStatsPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=270, parent=parent)
        d = get_system_stats_detail()
        self.body.addWidget(_label("System Monitor", tokens.fg, 13, bold=True))
        for k, v in (
            ("CPU Usage", d["cpu"]),
            ("Memory", d["ram"]),
            ("Disk", d["disk"]),
            ("Processes", d["procs"]),
        ):
            row = QHBoxLayout()
            row.addWidget(_label(k, tokens.fg_muted, 12))
            row.addStretch()
            row.addWidget(_label(v, tokens.fg, 12, bold=(k == "CPU Usage")))
            self.body.addLayout(row)

        tm_btn = QPushButton("  Open Task Manager")
        tm_btn.setIcon(render_svg_icon("activity", tokens.fg, 14))
        tm_btn.setStyleSheet(_action_row_style(tokens))
        tm_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        tm_btn.clicked.connect(lambda: (self.close(), open_task_manager()))
        self.body.addWidget(tm_btn)


class NetTrafficPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=255, parent=parent)
        _, d = get_network_traffic_detail()
        self.body.addWidget(_label("Network Traffic", tokens.fg, 13, bold=True))
        for k, v in (
            ("Download", d["down"]),
            ("Upload", d["up"]),
            ("Session In", d["session_rx"]),
            ("Session Out", d["session_tx"]),
            ("Local IP", d["ip"]),
        ):
            row = QHBoxLayout()
            row.addWidget(_label(k, tokens.fg_muted, 12))
            row.addStretch()
            row.addWidget(_label(v, tokens.fg, 12))
            self.body.addLayout(row)

        ip_val = d["ip"]
        if ip_val and ip_val not in ("--", "Unavailable"):
            copy_btn = QPushButton(f"  Copy IP ({ip_val})")
            copy_btn.setIcon(render_svg_icon("clipboard", tokens.fg, 14))
            copy_btn.setStyleSheet(_action_row_style(tokens))
            copy_btn.setCursor(Qt.CursorShape.PointingHandCursor)

            def _cp() -> None:
                cb = QGuiApplication.clipboard()
                if cb is not None:
                    cb.setText(ip_val)
                self.close()

            copy_btn.clicked.connect(_cp)
            self.body.addWidget(copy_btn)


class CapsLockPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=210, parent=parent)
        caps, num = get_key_locks()
        self.body.addWidget(_label("Key Locks", tokens.fg, 13, bold=True))
        for name, on in (("Caps Lock", caps), ("Num Lock", num)):
            row = QHBoxLayout()
            row.addWidget(_label(name, tokens.fg_muted, 12))
            row.addStretch()
            row.addWidget(_label("ON" if on else "OFF", tokens.accent_blue if on else tokens.fg_muted, 12, bold=on))
            self.body.addLayout(row)

