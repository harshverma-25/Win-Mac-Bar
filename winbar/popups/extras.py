"""Liquid Glass interactive popups for extra daily-driver WinBar widgets (lazy-loaded)."""

from __future__ import annotations

import re
import threading
from collections import deque
from typing import Callable

from PyQt6 import sip
from PyQt6.QtCore import QRectF, QSize, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QColor, QGuiApplication, QLinearGradient, QPainter, QPainterPath, QPen
from PyQt6.QtWidgets import (
    QGridLayout,
    QHBoxLayout,
    QLineEdit,
    QMessageBox,
    QPlainTextEdit,
    QPushButton,
    QScrollArea,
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
from winbar.ui.controls import CapsuleSlider, GlassCard, IconBadge, SparklineChart

NOTES_FILE = CONFIG_DIR / "notes.md"
_NET_HISTORY_DOWN: list[float] = [0.0, 0.0]
_NET_HISTORY_UP: list[float] = [0.0, 0.0]
_CPU_HISTORY: deque[float] = deque([22.0, 24.0, 21.0, 25.0, 23.0, 24.0, 26.0, 24.0], maxlen=18)


def _format_disk_toggle(desc: str, show_used: bool) -> str:
    m = re.search(r"(\d+(?:\.\d+)?)\s*GB\s+free\s+of\s+(\d+(?:\.\d+)?)\s*GB", desc or "", re.IGNORECASE)
    if not m:
        return desc
    free_gb, total_gb = float(m.group(1)), float(m.group(2))
    if show_used:
        used_gb = max(0.0, total_gb - free_gb)
        return f"{used_gb:.1f} GB used of {total_gb:.0f} GB"
    return f"{free_gb:.1f} GB free of {total_gb:.0f} GB"


def _parse_ram_subtext(ram_text: str) -> str:
    m = re.search(r"(\d+(?:\.\d+)?)\s*/\s*(\d+(?:\.\d+)?)\s*GB", ram_text or "", re.IGNORECASE)
    if m:
        return f"{float(m.group(1)):.1f} / {float(m.group(2)):.1f} GB"
    return ram_text or ""


class _BentoSparkline(QWidget):
    """Smooth cubic-bezier sparkline with gradient fill & live endpoint dot (Bento style)."""

    def __init__(self, values: list[float], stroke_hex: str, height: int = 36, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._values = list(values) if len(values) >= 2 else [0.0, 0.0]
        self._color = QColor(stroke_hex)
        self.setFixedHeight(height)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)

    def set_data(self, values: list[float], stroke_hex: str) -> None:
        self._values = list(values) if len(values) >= 2 else [0.0, 0.0]
        self._color = QColor(stroke_hex)
        self.update()

    def paintEvent(self, _ev) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        w = float(self.width())
        h = float(self.height())
        pad_y = 4.0
        usable_h = max(4.0, h - pad_y * 2.0)
        n = len(self._values)
        step_x = (w - 4.0) / max(1, n - 1)
        pts = [
            (2.0 + i * step_x, pad_y + usable_h - (max(0.0, min(100.0, float(v))) / 100.0) * usable_h)
            for i, v in enumerate(self._values)
        ]

        line = QPainterPath()
        line.moveTo(pts[0][0], pts[0][1])
        for i in range(n - 1):
            x0, y0 = pts[i]
            x1, y1 = pts[i + 1]
            mx = (x0 + x1) / 2.0
            line.cubicTo(mx, y0, mx, y1, x1, y1)

        area = QPainterPath(line)
        area.lineTo(pts[-1][0], h)
        area.lineTo(pts[0][0], h)
        area.closeSubpath()

        grad = QLinearGradient(0, 0, 0, h)
        top_c = QColor(self._color)
        top_c.setAlpha(68)
        bot_c = QColor(self._color)
        bot_c.setAlpha(0)
        grad.setColorAt(0.0, top_c)
        grad.setColorAt(1.0, bot_c)
        p.fillPath(area, grad)

        p.setPen(QPen(self._color, 1.8, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap, Qt.PenJoinStyle.RoundJoin))
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.drawPath(line)

        lx, ly = pts[-1]
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(self._color)
        p.drawEllipse(QRectF(lx - 2.6, ly - 2.6, 5.2, 5.2))
        p.end()


class _ThinMeter(QWidget):
    """Crisp pill-rounded linear usage bar (Memory / Disk)."""

    def __init__(self, pct: float, color_hex: str, is_dark: bool, height: int = 5, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._pct = max(0.0, min(100.0, float(pct)))
        self._color = QColor(color_hex)
        self._is_dark = is_dark
        self.setFixedHeight(height)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)

    def set_state(self, pct: float, color_hex: str) -> None:
        self._pct = max(0.0, min(100.0, float(pct)))
        self._color = QColor(color_hex)
        self.update()

    def paintEvent(self, _ev) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        r = QRectF(self.rect())
        rad = r.height() / 2.0
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor(255, 255, 255, 22) if self._is_dark else QColor(0, 0, 0, 22))
        p.drawRoundedRect(r, rad, rad)
        if self._pct > 0.0:
            fw = max(r.height(), r.width() * (self._pct / 100.0))
            p.setBrush(self._color)
            p.drawRoundedRect(QRectF(r.left(), r.top(), fw, r.height()), rad, rad)
        p.end()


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
        self.body.addWidget(_label("In memory only · last 20 items · 64 KB per item", tokens.fg_muted, 11))
        if history:
            clr = QPushButton("Clear")
            clr.setCursor(Qt.CursorShape.PointingHandCursor)
            clr.setStyleSheet(
                f"QPushButton {{ background: {tokens.tile_bg}; color: {tokens.accent_red}; border: none;"
                f" border-radius: 6px; padding: 2px 8px; font-size: 11px; font-weight: 600; }}"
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
    """Bento Telemetry System Monitor popover matching system_monitor_ui_design_studio.html (1. Bento)."""

    _stats_ready = pyqtSignal(dict)

    def __init__(self, tokens: MacThemeTokens, enable_blur: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=340, parent=parent, enable_blur=enable_blur)
        self._closed = False
        self._disk_show_used: dict[str, bool] = {}
        self.body.setSpacing(10)

        d = get_system_stats_detail()
        cpu_pct = _parse_pct(d["cpu"])
        mem_pct = _parse_pct(d["ram"])
        disk_pct = float(d.get("disk_pct", _parse_pct(d["disk"])))
        _CPU_HISTORY.append(cpu_pct)

        # ---- Header: Live pulse dot + title + procs pill badge ----
        hdr = QHBoxLayout()
        hdr.setContentsMargins(2, 0, 2, 2)
        hdr.setSpacing(8)
        self._status_dot = QWidget()
        self._status_dot.setFixedSize(8, 8)
        self._status_dot.setStyleSheet(
            f"background: {'#FB7185' if (cpu_pct >= 80 or mem_pct >= 85) else '#34D399'}; border-radius: 4px;"
        )
        hdr.addWidget(self._status_dot, alignment=Qt.AlignmentFlag.AlignVCenter)
        hdr.addWidget(_label("System Monitor", tokens.fg, 14, bold=True))
        hdr.addStretch()
        self._procs_lbl = _label(f"{d['procs']} procs", tokens.fg_muted, 11)
        self._procs_lbl.setStyleSheet(
            f"color: {tokens.fg_muted}; background: {tokens.surface_card};"
            f" border: 1px solid {tokens.border_subtle}; border-radius: 9px; padding: 2px 8px;"
        )
        hdr.addWidget(self._procs_lbl)
        self.body.addLayout(hdr)

        # ---- 2-Column Bento Row: CPU Sparkline + Memory Bar ----
        bento = QHBoxLayout()
        bento.setContentsMargins(0, 0, 0, 0)
        bento.setSpacing(10)

        cpu_warn = cpu_pct >= 80.0
        cpu_col = "#FB7185" if cpu_warn else "#38BDF8"
        cpu_card = GlassCard(tokens, radius=12)
        cl = QVBoxLayout(cpu_card)
        cl.setContentsMargins(12, 10, 12, 10)
        cl.setSpacing(4)
        ch = QHBoxLayout()
        ch.addWidget(_label("CPU", tokens.fg_muted, 12))
        ch.addStretch()
        self._cpu_tag = _label("High" if cpu_warn else "Live", cpu_col if cpu_warn else tokens.fg_muted, 11)
        ch.addWidget(self._cpu_tag)
        cl.addLayout(ch)
        cv = QHBoxLayout()
        cv.setSpacing(2)
        self._cpu_val = _label(f"{int(round(cpu_pct))}", tokens.fg, 22, bold=True)
        cv.addWidget(self._cpu_val, alignment=Qt.AlignmentFlag.AlignBaseline)
        cv.addWidget(_label("%", tokens.fg_muted, 13), alignment=Qt.AlignmentFlag.AlignBaseline)
        cv.addStretch()
        cl.addLayout(cv)
        cl.addSpacing(4)
        self._cpu_spark = _BentoSparkline(list(_CPU_HISTORY), cpu_col, height=34)
        cl.addWidget(self._cpu_spark)
        bento.addWidget(cpu_card, 1)

        mem_warn = mem_pct >= 85.0
        mem_col = "#FB7185" if mem_warn else "#818CF8"
        mem_card = GlassCard(tokens, radius=12)
        ml = QVBoxLayout(mem_card)
        ml.setContentsMargins(12, 10, 12, 10)
        ml.setSpacing(4)
        mh = QHBoxLayout()
        mh.addWidget(_label("Memory", tokens.fg_muted, 12))
        mh.addStretch()
        self._mem_tag = _label("High" if mem_warn else "RAM", mem_col if mem_warn else tokens.fg_muted, 11)
        mh.addWidget(self._mem_tag)
        ml.addLayout(mh)
        mv = QHBoxLayout()
        mv.setSpacing(2)
        self._mem_val = _label(f"{int(round(mem_pct))}", tokens.fg, 22, bold=True)
        mv.addWidget(self._mem_val, alignment=Qt.AlignmentFlag.AlignBaseline)
        mv.addWidget(_label("%", tokens.fg_muted, 13), alignment=Qt.AlignmentFlag.AlignBaseline)
        mv.addStretch()
        ml.addLayout(mv)
        ml.addStretch()
        self._mem_bar = _ThinMeter(mem_pct, mem_col, tokens.is_dark, height=5)
        ml.addWidget(self._mem_bar)
        ml.addSpacing(2)
        self._mem_sub = _label(_parse_ram_subtext(d["ram"]), tokens.fg_muted, 11)
        ml.addWidget(self._mem_sub)
        bento.addWidget(mem_card, 1)
        self.body.addLayout(bento)

        # ---- Dedicated Storage Card (click any drive row to toggle Free / Used) ----
        storage_card = GlassCard(tokens, radius=12)
        sl = QVBoxLayout(storage_card)
        sl.setContentsMargins(12, 10, 12, 10)
        sl.setSpacing(6)
        sh = QHBoxLayout()
        sh.addWidget(_label("Storage", tokens.fg_muted, 12))
        sh.addStretch()
        self._disk_overall = _label(f"{int(round(disk_pct))}% used", tokens.fg, 11, bold=True)
        sh.addWidget(self._disk_overall)
        sl.addLayout(sh)

        self._drives_box = QVBoxLayout()
        self._drives_box.setContentsMargins(0, 0, 0, 0)
        self._drives_box.setSpacing(4)
        sl.addLayout(self._drives_box)
        self._last_drives = list(d.get("drives") or [])
        if not self._last_drives:
            self._last_drives = [("C:", d.get("disk", ""), disk_pct)]
        self._render_drives(self._last_drives)
        self.body.addWidget(storage_card)

        # ---- Refined Elevated Footer Button ----
        tm_btn = QPushButton()
        tm_btn.setFixedHeight(40)
        tm_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        tm_btn.setAccessibleName("Open Task Manager")
        tm_btn.setStyleSheet(
            f"QPushButton {{ background: {tokens.surface_card_elevated}; color: {tokens.fg};"
            f" border: 1px solid {tokens.border_subtle}; border-radius: 11px; }}"
            f"QPushButton:hover {{ background: {tokens.tile_bg_hover}; border: 1px solid {tokens.border_strong}; }}"
            f"QPushButton:focus {{ border: 1.5px solid {tokens.focus_ring}; }}"
        )
        tl = QHBoxLayout(tm_btn)
        tl.setContentsMargins(12, 0, 12, 0)
        tl.setSpacing(8)
        ic_l = QPushButton()
        ic_l.setIcon(render_svg_icon("activity", tokens.fg_muted, 15))
        ic_l.setIconSize(QSize(15, 15))
        ic_l.setFixedSize(18, 18)
        ic_l.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        ic_l.setStyleSheet("background: transparent; border: none;")
        tl.addWidget(ic_l)
        lbl_tm = _label("Open Task Manager", tokens.fg, 12, bold=True)
        lbl_tm.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        tl.addWidget(lbl_tm)
        tl.addStretch()
        chev = QPushButton()
        chev.setIcon(render_svg_icon("chevron_right", tokens.fg_muted, 14))
        chev.setIconSize(QSize(14, 14))
        chev.setFixedSize(16, 16)
        chev.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        chev.setStyleSheet("background: transparent; border: none;")
        tl.addWidget(chev)
        tm_btn.clicked.connect(lambda: (self.close(), open_task_manager()))
        self.body.addWidget(tm_btn)

        # Lightweight live background telemetry refresh while open
        self._stats_ready.connect(self._apply_live_stats)
        self._live_timer = QTimer(self)
        self._live_timer.setInterval(1500)
        self._live_timer.timeout.connect(self._poll_live)
        self._live_timer.start()

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self._closed = True
        self._live_timer.stop()
        super().closeEvent(event)

    def _poll_live(self) -> None:
        if self._closed or sip.isdeleted(self):
            return

        def _worker() -> None:
            data = get_system_stats_detail()
            if not self._closed and not sip.isdeleted(self):
                try:
                    self._stats_ready.emit(data)
                except RuntimeError:
                    pass

        threading.Thread(target=_worker, name="WinBar-SysMon-Poll", daemon=True).start()

    def _apply_live_stats(self, d: dict) -> None:
        if self._closed or sip.isdeleted(self):
            return
        cpu_pct = _parse_pct(d["cpu"])
        mem_pct = _parse_pct(d["ram"])
        disk_pct = float(d.get("disk_pct", _parse_pct(d["disk"])))
        _CPU_HISTORY.append(cpu_pct)

        cpu_warn = cpu_pct >= 80.0
        mem_warn = mem_pct >= 85.0
        cpu_col = "#FB7185" if cpu_warn else "#38BDF8"
        mem_col = "#FB7185" if mem_warn else "#818CF8"
        self._status_dot.setStyleSheet(
            f"background: {'#FB7185' if (cpu_warn or mem_warn) else '#34D399'}; border-radius: 4px;"
        )
        self._procs_lbl.setText(f"{d['procs']} procs")
        self._cpu_val.setText(f"{int(round(cpu_pct))}")
        self._cpu_tag.setText("High" if cpu_warn else "Live")
        self._cpu_tag.setStyleSheet(f"color: {cpu_col if cpu_warn else self.tokens.fg_muted}; background: transparent;")
        self._cpu_spark.set_data(list(_CPU_HISTORY), cpu_col)

        self._mem_val.setText(f"{int(round(mem_pct))}")
        self._mem_tag.setText("High" if mem_warn else "RAM")
        self._mem_tag.setStyleSheet(f"color: {mem_col if mem_warn else self.tokens.fg_muted}; background: transparent;")
        self._mem_bar.set_state(mem_pct, mem_col)
        self._mem_sub.setText(_parse_ram_subtext(d["ram"]))

        self._disk_overall.setText(f"{int(round(disk_pct))}% used")
        drives = list(d.get("drives") or [])
        if drives:
            self._last_drives = drives
            self._render_drives(drives)

    def _render_drives(self, drives: list) -> None:
        while self._drives_box.count():
            it = self._drives_box.takeAt(0)
            w = it.widget()
            if w is not None and not sip.isdeleted(w):
                w.hide()
                w.deleteLater()
        t = self.tokens
        for drv, desc, pct in drives[:4]:
            show_used = self._disk_show_used.get(drv, False)
            bar_col = "#F59E0B" if float(pct) >= 75.0 else "#34D399"
            row_btn = QPushButton()
            row_btn.setFixedHeight(56)
            row_btn.setCursor(Qt.CursorShape.PointingHandCursor)
            row_btn.setToolTip("Click to toggle Free / Used space")
            row_btn.setStyleSheet(
                f"QPushButton {{ background: transparent; border: none; border-radius: 9px; }}"
                f"QPushButton:hover {{ background: {t.pill_hover}; }}"
            )
            rl = QVBoxLayout(row_btn)
            rl.setContentsMargins(6, 5, 6, 5)
            rl.setSpacing(4)
            top = QHBoxLayout()
            top.setContentsMargins(0, 0, 0, 0)
            top.setSpacing(6)
            d_lbl = _label(f"Disk {drv}", t.fg, 12, bold=True)
            d_lbl.setFixedHeight(16)
            d_lbl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            p_lbl = _label(f"{int(round(float(pct)))}%", t.fg, 12, bold=True)
            p_lbl.setFixedHeight(16)
            p_lbl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            top.addWidget(d_lbl)
            top.addStretch()
            top.addWidget(p_lbl)
            rl.addLayout(top)
            meter = _ThinMeter(float(pct), bar_col, t.is_dark, height=4)
            meter.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            rl.addWidget(meter)
            sub_lbl = _label(_format_disk_toggle(desc, show_used), t.fg_muted, 11)
            sub_lbl.setFixedHeight(16)
            sub_lbl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            rl.addWidget(sub_lbl)

            def _toggle(_c=False, key=drv) -> None:
                self._disk_show_used[key] = not self._disk_show_used.get(key, False)
                self._render_drives(self._last_drives)

            row_btn.clicked.connect(_toggle)
            self._drives_box.addWidget(row_btn)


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
