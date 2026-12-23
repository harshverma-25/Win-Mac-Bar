"""Liquid Glass interactive popups for extra daily-driver WinBar widgets (lazy-loaded)."""

from __future__ import annotations

import re
from typing import Callable

from PyQt6.QtCore import Qt, QTimer
from PyQt6.QtGui import QGuiApplication
from PyQt6.QtWidgets import (
    QGridLayout,
    QHBoxLayout,
    QMessageBox,
    QPlainTextEdit,
    QScrollArea,
    QLineEdit,
    QPushButton,
    QVBoxLayout,
    QWidget,
)

from winbar.config import CONFIG_DIR
from winbar.storage import atomic_write_text
from winbar.icons import render_svg_icon
from winbar.popups.base import MacPopup
from winbar.popups.items import _action_row_style, _chip_style, _label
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
from winbar.ui.controls import CapsuleSlider, GlassCard, IconBadge, RingGauge, SparklineChart

NOTES_FILE = CONFIG_DIR / "notes.md"
_NET_HISTORY_DOWN: list[float] = [0.0, 0.0]
_NET_HISTORY_UP: list[float] = [0.0, 0.0]


def _parse_pct(text: str) -> float:
    m = re.search(r"(\d+(?:\.\d+)?)\s*%", text or "")
    if m:
        return float(m.group(1))
    # Support "59.3 GB free of 263 GB" format for Disk gauge
    m2 = re.search(r"(\d+(?:\.\d+)?)\s*(?:GB|MB|TB)\s+free\s+of\s+(\d+(?:\.\d+)?)\s*(?:GB|MB|TB)", text or "", re.IGNORECASE)
    if m2:
        free_v, total_v = float(m2.group(1)), float(m2.group(2))
        if total_v > 0:
            return max(0.0, min(100.0, (1.0 - free_v / total_v) * 100.0))
    return 0.0


def _parse_rate_kb(text: str) -> float:
    m = re.search(r"(\d+(?:\.\d+)?)\s*(B|K|KB|M|MB|G|GB)", (text or "").upper())
    if not m:
        return 0.0
    val = float(m.group(1))
    unit = m.group(2)
    if unit.startswith("G"):
        return val * 1024 * 1024
    if unit.startswith("M"):
        return val * 1024
    if unit.startswith("K"):
        return val
    return val / 1024.0


class DisplayPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        brightness: int,
        on_brightness_changed: Callable[[int], None],
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=282, parent=parent, enable_blur=enable_blur)
        self.add_header("Display", f"{brightness}%")

        card = GlassCard(tokens, radius=12)
        cl = QVBoxLayout(card)
        cl.setContentsMargins(12, 10, 12, 10)
        cl.setSpacing(6)
        hdr = QHBoxLayout()
        hdr.addWidget(_label("Brightness", tokens.fg, 12, bold=True))
        hdr.addStretch()
        val_lbl = _label(f"{brightness}%", tokens.fg_muted, 11, bold=True)
        hdr.addWidget(val_lbl)
        cl.addLayout(hdr)

        sl = CapsuleSlider(brightness, 5, 100, tokens, icon_name="brightness", height=28)
        br_timer = QTimer(self)
        br_timer.setSingleShot(True)
        br_timer.setInterval(45)
        pending_br = [brightness]
        br_timer.timeout.connect(lambda: set_brightness(pending_br[0]))

        def _on_br(v: int) -> None:
            val_lbl.setText(f"{v}%")
            pending_br[0] = v
            on_brightness_changed(v)
            br_timer.start()

        sl.valueChanged.connect(_on_br)
        cl.addWidget(sl)
        cl.addWidget(_label("If external monitors don't respond, use Display Settings.", tokens.fg_muted, 9))
        self.body.addWidget(card)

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
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=248, parent=parent, enable_blur=enable_blur)
        status = f"Active · {remaining_text}" if (active and remaining_text) else ("Indefinite" if active else "Off")
        self.add_header("Keep Awake", status)

        hero = GlassCard(tokens, radius=12)
        hl = QHBoxLayout(hero)
        hl.setContentsMargins(10, 9, 10, 9)
        hl.setSpacing(10)
        hl.addWidget(IconBadge("coffee", tokens, size=32, active=active))
        col = QVBoxLayout()
        col.setSpacing(1)
        col.addWidget(_label("Screen Sleep Blocker", tokens.fg, 12, bold=True))
        col.addWidget(_label("Display stays awake" if active else "Normal sleep schedule", tokens.fg_muted, 10))
        hl.addLayout(col, 1)
        self.body.addWidget(hero)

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
    def __init__(self, tokens: MacThemeTokens, enable_blur: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=246, parent=parent, enable_blur=enable_blur)
        self.add_header("Capture")
        for label, mode in (
            ("Region Snip", "region"),
            ("Open Snipping Tool", "snipping"),
            ("Screen Recorder", "record"),
        ):
            btn = QPushButton()
            btn.setFixedHeight(36)
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.setStyleSheet(_action_row_style(tokens))
            rl = QHBoxLayout(btn)
            rl.setContentsMargins(6, 4, 8, 4)
            rl.setSpacing(8)
            bd = IconBadge("camera", tokens, size=24, active=(mode == "region"), circular=False)
            bd.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            rl.addWidget(bd)
            tl = _label(label, tokens.fg, 12, bold=True)
            tl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            rl.addWidget(tl, 1)
            btn.clicked.connect(lambda _, m=mode: (self.close(), launch_snip(m)))
            self.body.addWidget(btn)


class ClipboardPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        history: list[str],
        on_clear: Callable[[], None],
        enable_blur: bool = False,
        parent: QWidget | None = None,
        capture_enabled: bool = True,
        on_capture_changed: Callable[[bool], None] | None = None,
    ) -> None:
        super().__init__(tokens, width=326, parent=parent, enable_blur=enable_blur)
        hdr = self.add_header("Clipboard", str(len(history)))
        if on_capture_changed is not None:
            pause = QPushButton("Pause capture" if capture_enabled else "Resume capture")
            pause.clicked.connect(lambda: (on_capture_changed(not capture_enabled), self.close()))
            self.body.addWidget(pause)
        self.body.addWidget(_label("In memory only · last 20 items · 64 KB per item", tokens.fg_muted, 10))
        if history:
            clr = QPushButton("Clear")
            clr.setCursor(Qt.CursorShape.PointingHandCursor)
            clr.setStyleSheet(
                f"QPushButton {{ background: {tokens.tile_bg}; color: {tokens.accent_red}; border: none;"
                f" border-radius: 6px; padding: 2px 8px; font-size: 10px; font-weight: 600; }}"
                f"QPushButton:hover {{ background: {tokens.tile_bg_hover}; }}"
            )
            clr.clicked.connect(lambda: (on_clear(), self.close()))
            hdr.addWidget(clr)

        if not history:
            card = GlassCard(tokens, radius=12)
            cl = QVBoxLayout(card)
            cl.setContentsMargins(14, 16, 14, 16)
            cl.addWidget(_label("No recent copied text yet", tokens.fg_muted, 11), alignment=Qt.AlignmentFlag.AlignCenter)
            self.body.addWidget(card)
            return

        search = QLineEdit()
        search.setPlaceholderText("Search clipboard history…")
        search.setAccessibleName("Search clipboard history")
        self.body.addWidget(search)
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setMaximumHeight(280)
        scroll.setMinimumHeight(min(280, len(history) * 34 + 10))
        content = QWidget()
        rows = QVBoxLayout(content)
        rows.setContentsMargins(0, 0, 0, 0)
        scroll.setWidget(content)
        self.body.addWidget(scroll)
        buttons = []
        for idx, text in enumerate(history):
            preview = text.replace("\n", " ").strip()
            if len(preview) > 42:
                preview = preview[:41] + "…"
            btn = QPushButton(f"  {preview}")
            btn.setToolTip(text[:300])
            btn.setIcon(render_svg_icon("clipboard", tokens.accent_blue if idx == 0 else tokens.fg, 13))
            btn.setStyleSheet(_action_row_style(tokens))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)

            def _copy(_checked: bool = False, val: str = text) -> None:
                cb = QGuiApplication.clipboard()
                if cb is not None:
                    cb.setText(val)
                self.close()

            btn.clicked.connect(_copy)
            rows.addWidget(btn)
            buttons.append((btn, text))
        search.textChanged.connect(lambda query: [button.setVisible(query.casefold() in text.casefold()) for button, text in buttons])


class TimerPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        remaining_sec: int,
        running: bool,
        on_start: Callable[[int], None],
        on_toggle_pause: Callable[[], None],
        on_reset: Callable[[], None],
        enable_blur: bool = False,
        parent: QWidget | None = None,
        state_provider: Callable[[], tuple[int, bool, bool]] | None = None,
    ) -> None:
        super().__init__(tokens, width=254, parent=parent, enable_blur=enable_blur)
        m, s = divmod(max(0, remaining_sec), 60)
        header = self.add_header("Timer / Pomodoro")
        self._timer_status = _label("Running" if running else ("Paused" if remaining_sec > 0 else "Ready"), tokens.fg_muted, 10)
        header.addWidget(self._timer_status)

        hero = GlassCard(tokens, radius=12)
        hl = QVBoxLayout(hero)
        hl.setContentsMargins(14, 12, 14, 12)
        hl.setSpacing(6)
        lbl = _label(f"{m:02d}:{s:02d}" if remaining_sec > 0 else "25:00", tokens.fg, 28, bold=True)
        self._countdown_label = lbl
        self._pause_btn = None
        lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
        hl.addWidget(lbl)
        if remaining_sec > 0:
            ctrl_row = QHBoxLayout()
            ctrl_row.setSpacing(6)
            p_btn = QPushButton("Pause" if running else "Resume")
            self._pause_btn = p_btn
            p_btn.setCursor(Qt.CursorShape.PointingHandCursor)
            p_btn.setStyleSheet(
                f"QPushButton {{ background: {tokens.accent_blue}; color: #FFFFFF; border: none;"
                f" border-radius: 8px; padding: 6px; font-size: 11px; font-weight: 600; }}"
            )
            p_btn.clicked.connect(lambda: (on_toggle_pause(), self.close()))
            r_btn = QPushButton("Reset")
            r_btn.setCursor(Qt.CursorShape.PointingHandCursor)
            r_btn.setStyleSheet(
                f"QPushButton {{ background: {tokens.tile_bg}; color: {tokens.fg}; border: none;"
                f" border-radius: 8px; padding: 6px; font-size: 11px; font-weight: 600; }}"
            )
            r_btn.clicked.connect(lambda: (on_reset(), self.close()))
            ctrl_row.addWidget(p_btn, 1)
            ctrl_row.addWidget(r_btn, 1)
            hl.addLayout(ctrl_row)
        self.body.addWidget(hero)

        grid = QGridLayout()
        grid.setSpacing(6)
        for i, (label, secs) in enumerate((("25m Pomodoro", 25 * 60), ("15m Focus", 15 * 60), ("5m Break", 5 * 60), ("1m Quick", 60))):
            btn = QPushButton(label)
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.setStyleSheet(
                f"QPushButton {{ background: {tokens.tile_bg}; color: {tokens.fg}; border: none;"
                f" border-radius: 9px; padding: 8px 6px; font-size: 11px; font-weight: 600; }}"
                f"QPushButton:hover {{ background: {tokens.tile_bg_hover}; }}"
            )
            btn.clicked.connect(lambda _, sec=secs: (on_start(sec), self.close()))
            grid.addWidget(btn, i // 2, i % 2)
        self.body.addLayout(grid)
        if state_provider is not None:
            def refresh() -> None:
                seconds, is_running, finished = state_provider()
                minutes, seconds = divmod(seconds, 60)
                self._countdown_label.setText(f"{minutes:02d}:{seconds:02d}" if (minutes or seconds or finished) else "25:00")
                self._timer_status.setText("Finished" if finished else ("Running" if is_running else ("Paused" if minutes or seconds else "Ready")))
                if self._pause_btn is not None:
                    self._pause_btn.setEnabled(bool(minutes or seconds))
                    self._pause_btn.setText("Pause" if is_running else "Resume")
            self._refresh_timer = QTimer(self)
            self._refresh_timer.setInterval(200)
            self._refresh_timer.timeout.connect(refresh)
            self._refresh_timer.start()
            refresh()


class NotesPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, enable_blur: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=336, parent=parent, enable_blur=enable_blur)
        header = self.add_header("Quick Notes")
        self._save_status = _label("Saved", tokens.fg_muted, 10)
        header.addWidget(self._save_status)
        self._dirty = False
        self._save_timer = QTimer(self)
        self._save_timer.setSingleShot(True)
        self._save_timer.setInterval(400)
        self._save_timer.timeout.connect(self._save_notes)
        card = GlassCard(tokens, radius=12)
        cl = QVBoxLayout(card)
        cl.setContentsMargins(8, 8, 8, 8)
        editor = QPlainTextEdit()
        self._editor = editor
        editor.setAccessibleName("Quick notes")
        editor.setPlaceholderText("Write quick notes or a checklist…")
        editor.setMinimumHeight(185)
        editor.setStyleSheet(
            f"QPlainTextEdit {{ background: transparent; color: {tokens.fg}; border: none; padding: 4px; font-size: 12px; }}"
        )
        try:
            if NOTES_FILE.exists():
                editor.setPlainText(NOTES_FILE.read_text(encoding="utf-8"))
        except (OSError, UnicodeError):
            self._save_status.setText("Could not read notes")
            editor.setReadOnly(True)

        editor.textChanged.connect(self._schedule_save)
        cl.addWidget(editor)
        self.body.addWidget(card)

    def _schedule_save(self) -> None:
        self._dirty = True
        self._save_status.setText("Saving…")
        self._save_timer.start()

    def _save_notes(self) -> bool:
        self._save_timer.stop()
        if not self._dirty:
            return True
        try:
            atomic_write_text(NOTES_FILE, self._editor.toPlainText())
        except (OSError, UnicodeError):
            self._save_status.setText("Save failed — check disk space/permissions")
            return False
        self._dirty = False
        self._save_status.setText("Saved")
        return True

    def closeEvent(self, event) -> None:
        if not self._save_notes():
            event.ignore()
            return
        super().closeEvent(event)


class RecycleBinPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, on_emptied: Callable[[], None], enable_blur: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=250, parent=parent, enable_blur=enable_blur)
        count, size = get_recycle_bin_info()
        self.add_header("Recycle Bin", f"{count} items" if count else "Clean")
        hero = GlassCard(tokens, radius=12)
        hl = QHBoxLayout(hero)
        hl.setContentsMargins(10, 10, 10, 10)
        hl.setSpacing(10)
        hl.addWidget(IconBadge("trash", tokens, size=34, active=(count > 0), tint_hex=tokens.accent_red if count > 0 else None))
        col = QVBoxLayout()
        col.setSpacing(1)
        col.addWidget(_label("Empty" if count == 0 else format_bytes(size), tokens.fg, 14, bold=True))
        col.addWidget(_label("No deleted files" if count == 0 else f"{count} item{'s' if count != 1 else ''} ready to purge", tokens.fg_muted, 10))
        hl.addLayout(col, 1)
        self.body.addWidget(hero)
        if count > 0:
            emp_btn = QPushButton("  Empty Recycle Bin")
            emp_btn.setIcon(render_svg_icon("trash", "#FFFFFF", 13))
            emp_btn.setCursor(Qt.CursorShape.PointingHandCursor)
            emp_btn.setStyleSheet(
                f"QPushButton {{ background: {tokens.accent_red}; color: #FFFFFF; border: none;"
                f" border-radius: 9px; padding: 8px; font-size: 12px; font-weight: 600; }}"
            )
            def _confirm_empty() -> None:
                self.close()
                box = QMessageBox(
                    QMessageBox.Icon.Warning,
                    "Empty Recycle Bin",
                    f"Permanently delete {count} item{'s' if count != 1 else ''} ({format_bytes(size)}) from the Recycle Bin?",
                    QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
                )
                box.setDefaultButton(QMessageBox.StandardButton.No)
                box.setWindowFlags(box.windowFlags() | Qt.WindowType.WindowStaysOnTopHint)
                if box.exec() == QMessageBox.StandardButton.Yes:
                    empty_recycle_bin()
                    on_emptied()

            emp_btn.clicked.connect(_confirm_empty)
            self.body.addWidget(emp_btn)


class PowerPlanPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, enable_blur: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=260, parent=parent, enable_blur=enable_blur)
        self.add_header("Power Plan")
        plans = get_power_plans()
        if not plans:
            self.body.addWidget(_label("No power plans detected", tokens.fg_muted, 12))
        for guid, name, active in plans:
            btn = QPushButton(f"  {name}")
            btn.setIcon(render_svg_icon("bolt" if active else "minus", "#FFFFFF" if active else tokens.fg, 13))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            if active:
                btn.setStyleSheet(
                    f"QPushButton {{ background: qlineargradient(x1:0,y1:0,x2:1,y2:0, stop:0 {tokens.accent_blue}, stop:1 {tokens.accent_secondary});"
                    f" color: #FFFFFF; border: none; border-radius: 9px; padding: 8px 10px; text-align: left; font-size: 12px; font-weight: 600; }}"
                )
            else:
                btn.setStyleSheet(_action_row_style(tokens))
            btn.clicked.connect(lambda _, g=guid: (set_power_plan(g), self.close()))
            self.body.addWidget(btn)


class WeatherPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        temp: str,
        detail: str,
        on_refresh: Callable[[], None],
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=278, parent=parent, enable_blur=enable_blur)
        self.add_header("Weather")
        hero = GlassCard(tokens, radius=13, elevated=True)
        hl = QHBoxLayout(hero)
        hl.setContentsMargins(14, 12, 14, 12)
        hl.setSpacing(12)
        hl.addWidget(IconBadge("cloud", tokens, size=44, active=True))
        col = QVBoxLayout()
        col.setSpacing(2)
        col.addWidget(_label(temp, tokens.fg, 26, bold=True))
        d_lbl = _label(detail, tokens.fg_muted, 11)
        d_lbl.setWordWrap(True)
        col.addWidget(d_lbl)
        hl.addLayout(col, 1)
        self.body.addWidget(hero)

        ref = QPushButton("  Refresh Forecast")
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
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=246, parent=parent, enable_blur=enable_blur)
        self.add_header(app_name, "Focused" if hwnd and app_name != "Desktop" else "Desktop")
        topmost = window_is_topmost(hwnd)
        actions = [
            ("Minimize", "window_min", lambda: window_action(hwnd, "minimize")),
            ("Maximize / Restore", "window_max", lambda: window_action(hwnd, "maximize")),
            ("Always on Top" if not topmost else "✓ Always on Top", "pin", lambda: window_action(hwnd, "topmost")),
            ("Close Window", "window_close", lambda: window_action(hwnd, "close")),
        ]
        if hwnd and app_name != "Desktop":
            for label, icon_name, fn in actions:
                btn = QPushButton(f"  {label}")
                btn.setIcon(render_svg_icon(icon_name, tokens.accent_red if "Close" in label else tokens.fg, 14))
                btn.setStyleSheet(_action_row_style(tokens))
                btn.setCursor(Qt.CursorShape.PointingHandCursor)
                btn.clicked.connect(lambda _, f=fn: (self.close(), f()))
                self.body.addWidget(btn)
        else:
            self.body.addWidget(_label("No active window focused", tokens.fg_muted, 11))

        self.add_divider()
        s_btn = QPushButton("  WinBar Settings…")
        s_btn.setIcon(render_svg_icon("settings", tokens.fg, 14))
        s_btn.setStyleSheet(_action_row_style(tokens))
        s_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        s_btn.clicked.connect(lambda: (self.close(), on_open_settings()))
        self.body.addWidget(s_btn)


class SystemStatsPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, enable_blur: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=292, parent=parent, enable_blur=enable_blur)
        d = get_system_stats_detail()
        self.add_header("System Monitor", f"{d['procs']} procs")

        gauges = GlassCard(tokens, radius=13, elevated=True)
        gl = QHBoxLayout(gauges)
        gl.setContentsMargins(10, 10, 10, 8)
        gl.setSpacing(6)
        gl.addWidget(RingGauge("CPU", _parse_pct(d["cpu"]), tokens.accent_blue, tokens, size=68))
        gl.addWidget(RingGauge("Memory", _parse_pct(d["ram"]), tokens.accent_purple, tokens, size=68))
        disk_pct = float(d.get("disk_pct", _parse_pct(d["disk"])))
        gl.addWidget(RingGauge("Storage", disk_pct, tokens.accent_green, tokens, size=68))
        self.body.addWidget(gauges)

        detail_card = GlassCard(tokens, radius=12)
        dl = QVBoxLayout(detail_card)
        dl.setContentsMargins(12, 8, 12, 8)
        dl.setSpacing(4)
        rows: list[tuple[str, str]] = [("CPU", d["cpu"]), ("Memory", d["ram"])]
        drives = d.get("drives") or []
        if drives:
            for drv, desc, pct in drives[:4]:
                rows.append((f"Disk {drv}", f"{int(round(pct))}% · {desc}"))
        else:
            rows.append(("Disk", d["disk"]))
        for k, v in rows:
            row = QHBoxLayout()
            row.addWidget(_label(k, tokens.fg_muted, 11))
            row.addStretch()
            row.addWidget(_label(v, tokens.fg, 11, bold=True))
            dl.addLayout(row)
        self.body.addWidget(detail_card)

        tm_btn = QPushButton("  Open Task Manager")
        tm_btn.setIcon(render_svg_icon("activity", tokens.fg, 14))
        tm_btn.setStyleSheet(_action_row_style(tokens))
        tm_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        tm_btn.clicked.connect(lambda: (self.close(), open_task_manager()))
        self.body.addWidget(tm_btn)


class NetTrafficPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, enable_blur: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=282, parent=parent, enable_blur=enable_blur)
        _, d = get_network_traffic_detail()
        _NET_HISTORY_DOWN.append(_parse_rate_kb(d["down"]))
        _NET_HISTORY_UP.append(_parse_rate_kb(d["up"]))
        del _NET_HISTORY_DOWN[:-24]
        del _NET_HISTORY_UP[:-24]

        self.add_header("Network Traffic", "Live")

        chart_card = GlassCard(tokens, radius=12)
        cl = QVBoxLayout(chart_card)
        cl.setContentsMargins(12, 8, 12, 8)
        cl.setSpacing(4)
        hdr = QHBoxLayout()
        hdr.addWidget(_label(f"↓ {d['down']}", tokens.accent_blue, 12, bold=True))
        hdr.addStretch()
        hdr.addWidget(_label(f"↑ {d['up']}", tokens.accent_green, 12, bold=True))
        cl.addLayout(hdr)
        cl.addWidget(SparklineChart(_NET_HISTORY_DOWN, tokens.accent_blue, tokens, height=44))
        self.body.addWidget(chart_card)

        for k, v in (("Session Download", d["session_rx"]), ("Session Upload", d["session_tx"]), ("Local IP", d["ip"])):
            row = QHBoxLayout()
            row.addWidget(_label(k, tokens.fg_muted, 11))
            row.addStretch()
            row.addWidget(_label(v, tokens.fg, 11, bold=True))
            self.body.addLayout(row)

        ip_val = d["ip"]
        if ip_val and ip_val not in ("--", "Unavailable"):
            copy_btn = QPushButton(f"  Copy IP  ·  {ip_val}")
            copy_btn.setIcon(render_svg_icon("clipboard", tokens.fg, 13))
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
    def __init__(self, tokens: MacThemeTokens, enable_blur: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=224, parent=parent, enable_blur=enable_blur)
        caps, num = get_key_locks()
        self.add_header("Key Locks")
        for name, on in (("Caps Lock", caps), ("Num Lock", num)):
            row = QHBoxLayout()
            row.addWidget(_label(name, tokens.fg, 12, bold=on))
            row.addStretch()
            chip = _label("ON" if on else "OFF", "#FFFFFF" if on else tokens.fg_muted, 10, bold=True)
            chip.setStyleSheet(_chip_style(tokens, accent=on))
            row.addWidget(chip)
            self.body.addLayout(row)
