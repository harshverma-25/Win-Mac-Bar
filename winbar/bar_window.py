"""Main frameless macOS-style top menu bar — Docked, Floating, & Islands modes."""

from __future__ import annotations

import ctypes
import datetime
import logging
import os
import re
import subprocess
import sys
import threading
import time
from ctypes import wintypes
from typing import Any, Callable
from winbar.services.countdown import Countdown

from PyQt6 import sip
from PyQt6.QtCore import (
    QEasingCurve,
    QPoint,
    QPropertyAnimation,
    QRectF,
    QRunnable,
    Qt,
    QThreadPool,
    QTimer,
    pyqtProperty,
    pyqtSignal,
)
from PyQt6.QtGui import (
    QColor,
    QFont,
    QFontMetrics,
    QGuiApplication,
    QLinearGradient,
    QPainter,
    QPainterPath,
    QPen,
    QPixmap,
    QRadialGradient,
)
from PyQt6.QtWidgets import (
    QApplication,
    QHBoxLayout,
    QLabel,
    QMenu,
    QMessageBox,
    QPushButton,
    QSystemTrayIcon,
    QWidget,
)

from winbar.appbar import (
    ABN_FULLSCREENAPP,
    AppBarController,
    WM_APPBAR_CALLBACK,
    apply_acrylic_blur,
    describe_foreground_window,
    get_foreground_root_hwnd,
    is_foreground_fullscreen,
    keep_behind,
    make_tool_window,
    set_window_rounded_region,
)
from winbar.config import CONFIG_DIR, ConfigManager, WIDGET_CATALOG
from winbar.icons import (
    app_logo_icon,
    render_avatar_pixmap,
    render_bar_icon_pixmap,
)
from winbar.popups.items import (
    CalendarPopup,
    ControlCenterPopup,
    UserPopup,
)
from winbar.ui.media_popup import MediaPopup
from winbar.services.local_player import BuiltInMusicPlayer
from winbar.services.media_service import MediaService, MediaState
from winbar.services.system_info import (
    BatteryStatus,
    BluetoothStatus,
    NetworkStatus,
    VolumeController,
    get_active_app_info,
    get_battery_status,
    get_bluetooth_status,
    get_brightness,
    get_dnd_state,
    get_network_status,
    get_privacy_indicators,
    get_system_stats_text,
    get_user_avatar_path,
    get_weather_summary,
    load_cached_weather,
    open_windows_settings,
    set_dnd_state,
    set_keep_awake,
)
from winbar.theme import (
    DARK_TOKENS,
    MacThemeTokens,
    RADIUS_PILL,
    ThemeWatcher,
    build_tokens,
    extract_dominant_color,
    glass_scrim_alpha,
    make_bar_font,
    resolve_ui_font_family,
    tokens_with_media_tint,
)
from winbar.ui.controls import EqualizerBars
from winbar.ui.media_bar import NowPlayingBarWidget
from winbar.ui.motion import scaled_ms, set_motion_mode

_user32 = ctypes.WinDLL("user32")
_user32.RegisterWindowMessageW.argtypes = [wintypes.LPCWSTR]
_user32.RegisterWindowMessageW.restype = wintypes.UINT
_user32.RegisterHotKey.argtypes = [wintypes.HWND, ctypes.c_int, wintypes.UINT, wintypes.UINT]
_user32.RegisterHotKey.restype = wintypes.BOOL
_user32.UnregisterHotKey.argtypes = [wintypes.HWND, ctypes.c_int]
_user32.UnregisterHotKey.restype = wintypes.BOOL

WM_TASKBAR_CREATED = int(_user32.RegisterWindowMessageW("TaskbarCreated"))
WM_HOTKEY = 0x0312
HOTKEY_SPOTLIGHT_ID = 1001
MOD_ALT = 0x0001
MOD_CONTROL = 0x0002
MOD_NOREPEAT = 0x4000
VK_SPACE = 0x20

CORNER_STYLE_RADIUS = {"sharp": 0, "soft": 5, "rounded": 10}


class _AsyncNetworkTask(QRunnable):
    def __init__(
        self,
        need_brightness: bool,
        need_bluetooth: bool,
        on_done: Callable[[NetworkStatus, int | None, BluetoothStatus | None], None],
    ) -> None:
        super().__init__()
        self._need_brightness = need_brightness
        self._need_bluetooth = need_bluetooth
        self._on_done = on_done

    def run(self) -> None:
        net = get_network_status()
        br = get_brightness() if self._need_brightness else None
        bt = get_bluetooth_status() if self._need_bluetooth else None
        self._on_done(net, br, bt)


class _AsyncBrightnessTask(QRunnable):
    def __init__(self, on_done: Callable[[int | None], None]) -> None:
        super().__init__()
        self._on_done = on_done

    def run(self) -> None:
        self._on_done(get_brightness())


class _AsyncWeatherTask(QRunnable):
    def __init__(self, unit: str, on_done: Callable[[str, str], None]) -> None:
        super().__init__()
        self._unit = unit
        self._on_done = on_done

    def run(self) -> None:
        temp, detail = get_weather_summary(self._unit)
        self._on_done(temp, detail)


# ---------------------------------------------------------------------------
# Claude Design Blood Moon Top Bar Visual Helpers
# ---------------------------------------------------------------------------
def _render_accent_dot_pixmap(accent_hex: str, size: int = 12, dpr: float = 2.0) -> QPixmap:
    px = max(1, int(round(size * dpr)))
    pm = QPixmap(px, px)
    pm.fill(Qt.GlobalColor.transparent)
    pm.setDevicePixelRatio(dpr)
    p = QPainter(pm)
    p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    ac = QColor(accent_hex)
    if not ac.isValid():
        ac = QColor("#FF7A3D")
    glow = QRadialGradient(size / 2.0, size / 2.0, size / 2.0)
    gc = QColor(ac)
    gc.setAlpha(120)
    glow.setColorAt(0.0, gc)
    glow.setColorAt(0.55, QColor(ac.red(), ac.green(), ac.blue(), 42))
    glow.setColorAt(1.0, QColor(0, 0, 0, 0))
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(glow)
    p.drawEllipse(QRectF(0, 0, size, size))
    d = max(5.0, size * 0.56)
    p.setBrush(ac)
    p.drawEllipse(QRectF((size - d) / 2.0, (size - d) / 2.0, d, d))
    p.end()
    return pm


def _render_sys_stats_pixmap(
    cpu_pct: int | None,
    ram_pct: int | None,
    fg: str,
    is_dark: bool,
    font: QFont,
    dpr: float = 2.0,
) -> QPixmap:
    """Render CPU & RAM circular ring gauges with clean tabular labels (Blood Moon style)."""
    base_px = max(11, int(round(font.pointSizeF() * 96.0 / 72.0)))
    lbl_font = QFont(font)
    lbl_font.setPixelSize(max(11, base_px - 1))
    lbl_font.setWeight(QFont.Weight.Medium)
    lbl_font.setHintingPreference(QFont.HintingPreference.PreferDefaultHinting)
    lbl_font.setStyleStrategy(QFont.StyleStrategy.PreferAntialias)
    val_font = QFont(font)
    val_font.setPixelSize(base_px)
    val_font.setWeight(QFont.Weight.DemiBold)
    val_font.setHintingPreference(QFont.HintingPreference.PreferDefaultHinting)
    val_font.setStyleStrategy(QFont.StyleStrategy.PreferAntialias)

    fm_lbl = QFontMetrics(lbl_font)
    fm_val = QFontMetrics(val_font)
    ring_d = 16.0
    gap = 5.0
    pair_gap = 12.0
    h_l = 22.0

    entries = [
        ("CPU", f"{cpu_pct}%" if cpu_pct is not None else "--%", cpu_pct or 0, "#7FB4FF"),
        ("RAM", f"{ram_pct}%" if ram_pct is not None else "--%", ram_pct or 0, "#FFB45C"),
    ]
    total_w = 0.0
    widths: list[tuple[float, float]] = []
    for k, v, _pct, _col in entries:
        wl = float(fm_lbl.horizontalAdvance(k))
        wv = float(fm_val.horizontalAdvance(v))
        widths.append((wl, wv))
        total_w += ring_d + gap + wl + 4.0 + wv
    total_w += pair_gap + 2.0

    pm = QPixmap(max(1, int(round(total_w * dpr))), max(1, int(round(h_l * dpr))))
    pm.fill(Qt.GlobalColor.transparent)
    pm.setDevicePixelRatio(dpr)
    p = QPainter(pm)
    p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    p.setRenderHint(QPainter.RenderHint.TextAntialiasing, True)

    track_col = QColor("#2C355F") if is_dark else QColor(0, 0, 0, 32)
    muted_col = QColor("#B9BFDB") if is_dark else QColor(27, 27, 27, 155)
    fg_col = QColor(fg)
    cy = h_l / 2.0
    x = 1.0
    for idx, ((k, v, pct, col_hex), (wl, wv)) in enumerate(zip(entries, widths, strict=True)):
        rr = QRectF(x, cy - ring_d / 2.0, ring_d, ring_d).adjusted(1.5, 1.5, -1.5, -1.5)
        p.setPen(QPen(track_col, 2.1, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.drawEllipse(rr)
        clamped = max(0, min(100, int(pct)))
        if clamped > 0:
            p.setPen(QPen(QColor(col_hex), 2.1, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
            p.drawArc(rr, 90 * 16, -int(round(clamped * 3.6 * 16)))
        x += ring_d + gap

        p.setFont(lbl_font)
        p.setPen(muted_col)
        p.drawText(QRectF(x, 0, wl + 2.0, h_l), Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft, k)
        x += wl + 4.0

        p.setFont(val_font)
        p.setPen(fg_col)
        p.drawText(QRectF(x, 0, wv + 2.0, h_l), Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft, v)
        x += wv + (pair_gap if idx == 0 else 0.0)
    p.end()
    return pm


def _render_battery_pill_pixmap(
    percent: int,
    charging: bool,
    show_pct: bool,
    fg: str,
    is_dark: bool,
    font: QFont,
    dpr: float = 2.0,
) -> QPixmap:
    """Render sleek rounded battery pill badge with a real battery shell, proportional fill & charging bolt."""
    pct = max(0, min(100, int(percent)))
    low = (not charging) and pct <= 20
    if charging:
        bg = QColor(75, 214, 138, 42 if is_dark else 34)
        border = QColor(75, 214, 138, 76 if is_dark else 84)
        ink = QColor("#8CF0B8") if is_dark else QColor("#059669")
        fill_col = QColor("#34D399") if is_dark else QColor("#059669")
    elif low:
        bg = QColor(255, 92, 92, 46 if is_dark else 36)
        border = QColor(255, 92, 92, 82)
        ink = QColor("#FF8A8A") if is_dark else QColor("#DC2626")
        fill_col = QColor("#FF5C5C") if is_dark else QColor("#DC2626")
    else:
        bg = QColor(255, 255, 255, 22) if is_dark else QColor(0, 0, 0, 16)
        border = QColor(255, 255, 255, 26) if is_dark else QColor(0, 0, 0, 22)
        ink = QColor(fg)
        fill_col = QColor(fg)

    pill_font = QFont(font)
    pill_font.setPixelSize(max(11, int(round(font.pointSizeF() * 96.0 / 72.0)) - 1))
    pill_font.setWeight(QFont.Weight.DemiBold)
    pill_font.setHintingPreference(QFont.HintingPreference.PreferDefaultHinting)
    pill_font.setStyleStrategy(QFont.StyleStrategy.PreferAntialias)
    fm = QFontMetrics(pill_font)
    txt = f"{pct}%" if show_pct else ""
    tw = float(fm.horizontalAdvance(txt)) if txt else 0.0
    icon_w = 21.0
    gap = 5.0 if txt else 0.0
    pad_x = 7.5
    h_l = 22.0
    total_w = pad_x * 2.0 + icon_w + gap + tw

    pm = QPixmap(max(1, int(round(total_w * dpr))), max(1, int(round(h_l * dpr))))
    pm.fill(Qt.GlobalColor.transparent)
    pm.setDevicePixelRatio(dpr)
    p = QPainter(pm)
    p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)
    p.setRenderHint(QPainter.RenderHint.TextAntialiasing, True)

    rect = QRectF(0.5, 0.5, total_w - 1.0, h_l - 1.0)
    p.setPen(QPen(border, 1.0))
    p.setBrush(bg)
    p.drawRoundedRect(rect, rect.height() / 2.0, rect.height() / 2.0)

    # Crisp vector battery icon: rounded shell + terminal nub + proportional fill + charging bolt cutout
    x = pad_x
    cy = h_l / 2.0
    bw, bh = 18.0, 10.5
    by = cy - bh / 2.0
    shell = QRectF(x, by, bw, bh)
    shell_col = QColor(ink)
    shell_col.setAlpha(200 if is_dark else 210)
    p.setPen(QPen(shell_col, 1.15))
    p.setBrush(Qt.BrushStyle.NoBrush)
    p.drawRoundedRect(shell, 2.8, 2.8)

    # Positive terminal cap
    nub_col = QColor(ink)
    nub_col.setAlpha(180)
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(nub_col)
    p.drawRoundedRect(QRectF(x + bw + 1.1, cy - 2.2, 1.7, 4.4), 0.8, 0.8)

    # Proportional inner charge bar
    inset = 2.0
    max_fw = bw - inset * 2.0
    fw = max(2.2, max_fw * (pct / 100.0)) if pct > 0 else 0.0
    if fw > 0:
        p.setBrush(fill_col)
        p.drawRoundedRect(QRectF(x + inset, by + inset, fw, bh - inset * 2.0), 1.4, 1.4)

    # Clean high-contrast charging bolt centered on the battery body
    if charging:
        cx_b = x + bw / 2.0
        bolt = QPainterPath()
        bolt.moveTo(cx_b + 0.9, cy - 4.0)
        bolt.lineTo(cx_b - 2.4, cy + 0.5)
        bolt.lineTo(cx_b - 0.1, cy + 0.5)
        bolt.lineTo(cx_b - 1.0, cy + 4.0)
        bolt.lineTo(cx_b + 2.5, cy - 0.7)
        bolt.lineTo(cx_b + 0.2, cy - 0.7)
        bolt.closeSubpath()
        p.setPen(QPen(QColor("#0B1F16") if is_dark else QColor("#FFFFFF"), 0.8))
        p.setBrush(QColor("#FFFFFF") if is_dark else QColor("#064E3B"))
        p.drawPath(bolt)

    if txt:
        p.setFont(pill_font)
        p.setPen(ink)
        p.drawText(
            QRectF(x + icon_w + gap, 0.0, tw + 2.0, h_l),
            Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft,
            txt,
        )
    p.end()
    return pm


class _BarDivider(QWidget):
    """Crisp 1px vertical hairline separating logical groups inside the top bar."""

    def __init__(self, is_dark: bool = True, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._is_dark = is_dark
        self.setFixedSize(9, 16)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)

    def set_dark(self, is_dark: bool) -> None:
        if self._is_dark != is_dark:
            self._is_dark = is_dark
            self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        col = QColor(255, 255, 255, 36) if self._is_dark else QColor(0, 0, 0, 30)
        p.setPen(QPen(col, 1.0))
        cx = self.width() // 2
        p.drawLine(cx, 1, cx, self.height() - 2)
        p.end()


class _CenterClockPill(QPushButton):
    """Always-centered Clock widget: Bold Time · Glowing Accent Dot · Soft Date."""

    activated = pyqtSignal(object)

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.widget_id = "clock"
        self.setAccessibleName("Date & Time")
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self._time_text = ""
        self._date_text = ""
        self._tokens: MacThemeTokens = DARK_TOKENS
        self._hovered = False
        self._active = False
        self._font_family = "Segoe UI Variable Text"
        self._base_size = 12.5
        self.clicked.connect(lambda _c=False: self.activated.emit(self))

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        self.update()

    def set_active(self, active: bool) -> None:
        if self._active != active:
            self._active = active
            self.update()

    def set_font_spec(self, family: str, base_size: float) -> None:
        self._font_family = family
        self._base_size = base_size
        self._refresh_size()

    def set_clock_parts(self, time_text: str, date_text: str) -> bool:
        if time_text == self._time_text and date_text == self._date_text:
            return False
        self._time_text = time_text
        self._date_text = date_text
        self._refresh_size()
        self.update()
        return True

    def _fonts(self) -> tuple[QFont, QFont]:
        base = max(11.0, float(round(self._base_size)))
        tf = make_bar_font(self._font_family, base + 1.0, QFont.Weight.DemiBold)
        df = make_bar_font(self._font_family, base, QFont.Weight.Medium)
        return tf, df

    def _refresh_size(self) -> None:
        tf, df = self._fonts()
        fm_t = QFontMetrics(tf)
        fm_d = QFontMetrics(df)
        tw = fm_t.horizontalAdvance(self._time_text)
        dw = fm_d.horizontalAdvance(self._date_text) if self._date_text else 0
        sep_w = 22 if self._date_text else 0
        pad_x = 18
        self.setFixedWidth(max(76, pad_x * 2 + tw + sep_w + dw + 6))

    def enterEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = True
        self.update()
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = False
        self.update()
        super().leaveEvent(event)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        p.setRenderHint(QPainter.RenderHint.TextAntialiasing, True)
        tok = self._tokens

        if self._hovered or self._active:
            alpha = (38 if self._active else 22) if tok.is_dark else (22 if self._active else 14)
            fill = QColor(255, 255, 255, alpha) if tok.is_dark else QColor(0, 0, 0, alpha)
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(fill)
            rr = QRectF(self.rect()).adjusted(2, 2, -2, -2)
            p.drawRoundedRect(rr, rr.height() / 2.0, rr.height() / 2.0)

        tf, df = self._fonts()
        fm_t = QFontMetrics(tf)
        fm_d = QFontMetrics(df)
        tw = fm_t.horizontalAdvance(self._time_text)
        dw = fm_d.horizontalAdvance(self._date_text) if self._date_text else 0
        sep_w = 22 if self._date_text else 0
        content_w = tw + sep_w + dw
        x = (self.width() - content_w) / 2.0
        h = float(self.height())

        p.setFont(tf)
        p.setPen(QColor("#F4F1EE" if tok.is_dark else tok.fg))
        p.drawText(QRectF(x, 0, tw + 2, h), Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft, self._time_text)
        x += tw

        if self._date_text:
            dot_x = x + sep_w / 2.0
            dot_y = h / 2.0
            ac = QColor(tok.accent_blue)
            glow = QColor(ac)
            glow.setAlpha(72)
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(glow)
            p.drawEllipse(QRectF(dot_x - 4.0, dot_y - 4.0, 8.0, 8.0))
            p.setBrush(ac)
            p.drawEllipse(QRectF(dot_x - 2.0, dot_y - 2.0, 4.0, 4.0))
            x += sep_w

            p.setFont(df)
            p.setPen(QColor("#B9BFDB" if tok.is_dark else tok.fg_muted))
            p.drawText(QRectF(x, 0, dw + 2, h), Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft, self._date_text)
        p.end()


class _IslandBackdrop(QWidget):
    """Click-through sibling window providing true DWM Acrylic blur behind each Island pill."""

    def __init__(self) -> None:
        super().__init__(None)
        self.setWindowFlags(
            Qt.WindowType.FramelessWindowHint
            | Qt.WindowType.WindowStaysOnTopHint
            | Qt.WindowType.Tool
            | Qt.WindowType.WindowTransparentForInput
        )
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.setAttribute(Qt.WidgetAttribute.WA_ShowWithoutActivating, True)

    def showEvent(self, event) -> None:  # type: ignore[override]
        super().showEvent(event)
        make_tool_window(int(self.winId()), click_through=True)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        # DWM renders the real blurred backdrop; keep Qt buffer transparent
        p = QPainter(self)
        p.setCompositionMode(QPainter.CompositionMode.CompositionMode_Source)
        p.fillRect(self.rect(), Qt.GlobalColor.transparent)
        p.end()


class BarItem(QPushButton):
    """Menu bar item with smooth hover fade, subtle press feedback, gradient active pill & equalizer."""

    activated = pyqtSignal(object)
    hovered_signal = pyqtSignal(object)

    def __init__(self, widget_id: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.widget_id = widget_id
        self.setAccessibleName(WIDGET_CATALOG.get(widget_id, {}).get("label", widget_id))
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.clicked.connect(lambda _checked=False: self.activated.emit(self))
        self._hovered = False
        self._pressed = False
        self._active = False
        self._feature_on = False
        self._hover_alpha = 0.0
        self._tokens: MacThemeTokens | None = None
        self._on_wheel: Callable[[int], None] | None = None

        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.setCursor(Qt.CursorShape.PointingHandCursor)

        self._hover_anim = QPropertyAnimation(self, b"hoverAlpha", self)
        self._hover_anim.setDuration(110)
        self._hover_anim.setEasingCurve(QEasingCurve.Type.OutCubic)

        self._layout = QHBoxLayout(self)
        self._layout.setContentsMargins(6, 0, 6, 0)
        self._layout.setSpacing(5)

        self.icon_label = QLabel()
        self.icon_label.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.icon_label.setStyleSheet("background: transparent;")

        self.eq_bars: EqualizerBars | None = None
        if widget_id == "media":
            self.eq_bars = EqualizerBars(DARK_TOKENS, bar_count=3, width=12, height=12, parent=self)
            self.eq_bars.hide()

        self.text_label = QLabel()
        self.text_label.setAlignment(Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft)
        self.text_label.setStyleSheet("background: transparent;")
        self.text_label.hide()

        self._layout.addWidget(self.icon_label)
        if self.eq_bars is not None:
            self._layout.addWidget(self.eq_bars)
        self._layout.addWidget(self.text_label)
        if widget_id == "battery":
            self._layout.setDirection(QHBoxLayout.Direction.RightToLeft)

    def get_hover_alpha(self) -> float:
        return self._hover_alpha

    def sizeHint(self):
        return self._layout.sizeHint()

    def set_hover_alpha(self, val: float) -> None:
        self._hover_alpha = max(0.0, min(1.0, val))
        self.update()

    hoverAlpha = pyqtProperty(float, get_hover_alpha, set_hover_alpha)

    def _animate_hover(self) -> None:
        target = 1.0 if (self._active or self._hovered) else 0.0
        dur = scaled_ms(110)
        self._hover_anim.stop()
        if dur <= 0:
            self._hover_alpha = target
            self.update()
            return
        self._hover_anim.setDuration(dur)
        self._hover_anim.setStartValue(self._hover_alpha)
        self._hover_anim.setEndValue(target)
        self._hover_anim.start()

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        if self._tokens is tokens:
            return
        self._tokens = tokens
        self.text_label.setStyleSheet(f"color: {tokens.fg}; background: transparent;")
        if self.eq_bars is not None:
            self.eq_bars.set_tokens(tokens)
        self.update()

    def set_active(self, active: bool) -> None:
        if self._active != active:
            self._active = active
            self._animate_hover()

    def set_feature_on(self, on: bool) -> None:
        if self._feature_on != on:
            self._feature_on = on
            self.update()

    def set_pixmap(self, pm: QPixmap) -> None:
        self.icon_label.setPixmap(pm)
        self.icon_label.updateGeometry()
        if not self.icon_label.isVisible():
            self.icon_label.show()
        self.updateGeometry()

    def hide_icon(self) -> None:
        if self.icon_label.isVisible():
            self.icon_label.hide()
            self.updateGeometry()

    def set_text(self, text: str) -> None:
        if text:
            if self.text_label.text() != text:
                self.text_label.setText(text)
                self.text_label.updateGeometry()
            if not self.text_label.isVisible():
                self.text_label.show()
        else:
            if self.text_label.isVisible():
                self.text_label.hide()
        self.updateGeometry()

    def set_wheel_handler(self, fn: Callable[[int], None]) -> None:
        self._on_wheel = fn

    def enterEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = True
        self._animate_hover()
        self.hovered_signal.emit(self)
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = False
        self._pressed = False
        self._layout.setContentsMargins(6, 0, 6, 0)
        self._animate_hover()
        super().leaveEvent(event)

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton:
            self._pressed = True
            self._layout.setContentsMargins(6, 1, 6, 0)
            self.update()
        super().mousePressEvent(event)

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        if self._pressed:
            self._pressed = False
            self._layout.setContentsMargins(6, 0, 6, 0)
            self.update()
        super().mouseReleaseEvent(event)

    def wheelEvent(self, event) -> None:  # type: ignore[override]
        if self._on_wheel is not None:
            self._on_wheel(event.angleDelta().y())
            event.accept()
            return
        super().wheelEvent(event)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        if self._tokens is None:
            return

        if self._feature_on and self._hover_alpha <= 0.05:
            p = QPainter(self)
            p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
            rect = QRectF(self.rect()).adjusted(1, 3, -1, -3)
            g = QLinearGradient(rect.left(), rect.top(), rect.right(), rect.bottom())
            c1 = QColor(self._tokens.accent_blue)
            c2 = QColor(self._tokens.accent_secondary)
            c1.setAlpha(74 if self._tokens.is_dark else 52)
            c2.setAlpha(60 if self._tokens.is_dark else 42)
            g.setColorAt(0.0, c1)
            g.setColorAt(1.0, c2)
            p.setPen(QPen(QColor(self._tokens.accent_blue if self._tokens.is_dark else self._tokens.accent_blue), 0.7))
            p.setBrush(g)
            r = min(float(RADIUS_PILL), rect.height() / 2.0)
            p.drawRoundedRect(rect, r, r)
            p.end()
        elif self._hover_alpha > 0.01:
            p = QPainter(self)
            p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
            inset = 1.5 if self._pressed else 0.0
            rect = QRectF(self.rect()).adjusted(1 + inset, 3 + inset * 0.4, -1 - inset, -3 - inset * 0.4)
            if self._active:
                g = QLinearGradient(rect.left(), rect.top(), rect.right(), rect.bottom())
                c1 = QColor(255, 255, 255, int(68 * self._hover_alpha)) if self._tokens.is_dark else QColor(0, 0, 0, int(42 * self._hover_alpha))
                c2 = QColor(255, 255, 255, int(46 * self._hover_alpha)) if self._tokens.is_dark else QColor(0, 0, 0, int(28 * self._hover_alpha))
                g.setColorAt(0.0, c1)
                g.setColorAt(1.0, c2)
                p.setBrush(g)
                border_c = QColor(255, 255, 255, int(48 * self._hover_alpha)) if self._tokens.is_dark else QColor(0, 0, 0, int(26 * self._hover_alpha))
                p.setPen(QPen(border_c, 0.8))
            else:
                max_a = 36 if self._tokens.is_dark else 22
                alpha = int(round(max_a * self._hover_alpha))
                fill = QColor(255, 255, 255, alpha) if self._tokens.is_dark else QColor(0, 0, 0, alpha)
                p.setPen(Qt.PenStyle.NoPen)
                p.setBrush(fill)
            r = min(float(RADIUS_PILL), rect.height() / 2.0)
            p.drawRoundedRect(rect, r, r)
            p.end()
        if self.hasFocus():
            p = QPainter(self)
            p.setPen(QPen(QColor(self._tokens.accent_blue), 2))
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.drawRoundedRect(QRectF(self.rect()).adjusted(1, 1, -1, -1), 5, 5)
            p.end()


class WinBarWindow(QWidget):
    """Main top-edge macOS menu bar supporting Docked, Floating, & Islands styles."""

    _async_state_ready = pyqtSignal(object, object, object)
    _async_brightness_ready = pyqtSignal(object)
    _async_weather_ready = pyqtSignal(str, str)
    _spotlight_track_ready = pyqtSignal(object)
    _update_checked = pyqtSignal(object, str, bool)  # (UpdateInfo | None, msg, manual)

    def __init__(self, config: ConfigManager) -> None:
        super().__init__()
        self.config = config
        set_motion_mode(str(config.get("motion_mode", "expressive")))
        self.theme_watcher = ThemeWatcher(
            accent_pref=str(config.get("accent_color", "system")),
            theme_mode=str(config.get("theme_mode", "auto")),
            preset_id=str(config.get("preset", "adaptive_glass")),
            parent=self,
        )
        self.tokens = self.theme_watcher.tokens
        self._media_tint_key: tuple[str, str, str] | None = None
        self._media_tint_hex: str | None = None
        self.volume_ctrl = VolumeController()
        self._media_service = MediaService(self)
        from winbar.services import taskbar_service as tb
        self._clock_hide_applied = False
        self._preferences_restored = False
        try:
            self._taskbar_original = tb.capture_preferences()
        except OSError:
            self._taskbar_original = None
            logging.warning("Could not snapshot taskbar preferences", exc_info=True)
        self._local_player = BuiltInMusicPlayer(config=config, parent=self)
        from winbar.services.update_job import update_job
        self._update_job = update_job()
        self._update_job.apply_update = self._apply_downloaded_update
        self._media_state = MediaState()
        self._media_service.state_changed.connect(self._on_media_state_changed)
        self._local_player.state_changed.connect(self._on_local_media_state_changed)
        self._pool = QThreadPool.globalInstance()
        self._left_backdrop = _IslandBackdrop()
        self._center_backdrop = _IslandBackdrop()
        self._right_backdrop = _IslandBackdrop()

        # Cached system states
        self._battery = BatteryStatus()
        self._bluetooth = BluetoothStatus()
        self._network = NetworkStatus()
        self._volume = 50
        self._muted = False
        self._brightness = 75
        self._dnd_on = get_dnd_state()
        self._keep_awake = False
        self._awake_countdown = Countdown()
        self._keep_awake_sec = 0
        self._mic_active = False
        self._cam_active = False
        self._lang = "A"
        self._active_app = "Desktop"
        self._active_hwnd = 0
        self._sys_stats = ""
        self._sys_cpu_pct: int | None = None
        self._sys_ram_pct: int | None = None
        self._net_traffic = "↓0K  ↑0K"
        self._caps_on = False
        self._num_on = False
        w_unit = str(config.get("weather_unit", "C"))
        self._weather_temp, self._weather_detail = load_cached_weather(w_unit)
        self._clipboard_history: list[str] = []
        self._countdown = Countdown()
        self._timer_sec = 0
        self._timer_running = False
        self._hidden_by_fullscreen = False
        self._shell_fs_hwnd = 0
        self._dismissed_track_key: tuple[str, str, str] | None = None
        self._dismissed_was_playing = False
        self._adaptive_pending_dark: bool | None = None
        self._adaptive_pending_count = 0
        self._poll_in_flight = False
        self._tick_count = 0
        self._hotkey_registered = False
        self._fs_anim: QPropertyAnimation | None = None

        self._active_popup: QWidget | None = None
        self._active_popup_wid: str | None = None
        self._last_closed_wid: str | None = None
        self._last_closed_at: float = 0.0
        self._settings_win: QWidget | None = None
        self._update_dialog: QWidget | None = None
        self._pending_update_popup = False
        self._appbar: AppBarController | None = None
        self._items: dict[str, BarItem] = {}
        self._render_cache: dict[str, Any] = {}
        self._tray: QSystemTrayIcon | None = None
        self._available_update: Any = None

        self.setWindowFlags(
            Qt.WindowType.FramelessWindowHint
            | Qt.WindowType.WindowStaysOnTopHint
            | Qt.WindowType.Tool
        )
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.setAttribute(Qt.WidgetAttribute.WA_NoSystemBackground, True)

        self._font_family = resolve_ui_font_family(str(config.get("font_family", "Segoe UI Variable Text")))
        self._refresh_fonts()

        # Three independent geometric zones so Date & Time stays mathematically dead-center!
        self.left_island = QWidget(self)
        self.left_island.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.left_box = QHBoxLayout(self.left_island)
        self.left_box.setContentsMargins(10, 0, 10, 0)

        self.center_island = QWidget(self)
        self.center_island.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.center_box = QHBoxLayout(self.center_island)
        self.center_box.setContentsMargins(0, 0, 0, 0)

        self.right_island = QWidget(self)
        self.right_island.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.right_box = QHBoxLayout(self.right_island)
        self.right_box.setContentsMargins(10, 0, 10, 0)

        self._dividers: list[_BarDivider] = []

        self.theme_watcher.theme_changed.connect(self._on_theme_changed)
        self.config.keys_changed.connect(self._on_keys_changed)
        self._async_state_ready.connect(self._apply_async_state)
        self._async_brightness_ready.connect(self._apply_brightness)
        self._async_weather_ready.connect(self._apply_weather)
        self._spotlight_track_ready.connect(lambda t: self._local_player.play_track(t, queue=[t]))
        self._update_checked.connect(self._on_update_checked)

        cb = QGuiApplication.clipboard()
        if cb is not None:
            cb.dataChanged.connect(self._on_clipboard_changed)

        gui_app = QGuiApplication.instance()
        if isinstance(gui_app, QGuiApplication):
            gui_app.screenAdded.connect(lambda _s: self._reposition_and_blur())
            gui_app.screenRemoved.connect(lambda _s: self._reposition_and_blur())
            primary = gui_app.primaryScreen()
            if primary is not None:
                primary.logicalDotsPerInchChanged.connect(lambda _d: self._on_dpi_changed())

        self._setup_tray_icon()
        self._rebuild_widgets()
        self._poll_fast()
        self._poll_slow_async()
        # Fetch initial brightness once in background (no 6s PowerShell spam unless display widget is active!)
        self._poll_brightness_once()

        self._scheduler = QTimer(self)
        self._scheduler.setInterval(500)
        self._scheduler.timeout.connect(self._on_tick)
        self._scheduler.start()

    def _refresh_fonts(self) -> None:
        fsz = max(11.0, float(round(float(self.config.get("font_size", 12.0)))))
        self._bar_font_px = int(fsz)
        self._bar_font = make_bar_font(self._font_family, fsz, QFont.Weight.Medium)
        self._bar_font_bold = make_bar_font(self._font_family, fsz, QFont.Weight.DemiBold)
        self._stats_font = make_bar_font(self._font_family, fsz, QFont.Weight.DemiBold)

    def _on_tick(self) -> None:
        self._tick_count += 1
        t = self._tick_count

        self._update_active_app()
        self._check_fullscreen()
        if t % 2 == 0:
            self._update_clock()
            self._tick_timers()
        if t % 4 == 0:
            self._poll_fast()
        if t % 6 == 0:
            self._check_adaptive_contrast()
        if t % 16 == 0:
            self._poll_slow_async()
        if t % 2400 == 0 and "weather" in self._items:
            self._poll_weather_async()

    def _setup_tray_icon(self) -> None:
        if not QSystemTrayIcon.isSystemTrayAvailable():
            return
        tray = QSystemTrayIcon(self)
        tray.setIcon(app_logo_icon("#FFFFFF" if self.tokens.is_dark else "#1D1D1F", 24))
        tray.setToolTip("WinBar")

        menu = QMenu()
        menu.addAction("WinBar Settings…", self.open_settings)
        menu.addAction("Focus Menu Bar", self._focus_menu_bar)
        menu.addAction("Check for Updates…", lambda: self.check_for_updates_async(manual=True))
        menu.addAction("Refresh Status", lambda: (self._poll_fast(), self._poll_slow_async()))
        menu.addAction("Open Config Folder", self._open_config_dir)
        menu.addAction("Open Crash Log", self._open_log)
        menu.addSeparator()
        menu.addAction("Restart WinBar", self._restart_app)
        menu.addAction("Quit WinBar", self._quit_app)

        tray.setContextMenu(menu)
        tray.activated.connect(
            lambda reason: self.open_settings() if reason == QSystemTrayIcon.ActivationReason.DoubleClick else None
        )
        tray.messageClicked.connect(lambda: self.open_settings(page_idx=5) if self._available_update is not None else None)
        tray.show()
        self._tray = tray
        QTimer.singleShot(8000, lambda: self.check_for_updates_async(manual=False))

    def check_for_updates_async(self, manual: bool = False) -> None:
        if not manual and not bool(self.config.get("auto_check_updates", True)):
            return

        def _worker() -> None:
            from winbar.services.update_service import check_for_updates

            info, msg = check_for_updates()
            if not sip.isdeleted(self):
                try:
                    self._update_checked.emit(info, msg, manual)
                except RuntimeError:
                    pass

        threading.Thread(target=_worker, name="WinBar-UpdateCheck", daemon=True).start()

    def _focus_menu_bar(self) -> None:
        self.show()
        self.raise_()
        self.activateWindow()
        for item in self._items.values():
            if item.isVisible():
                item.setFocus(Qt.FocusReason.ShortcutFocusReason)
                break

    def _show_update_dialog(self, info) -> None:
        if info is None:
            return
        if self._update_dialog is not None and not sip.isdeleted(self._update_dialog):
            try:
                self._update_dialog.show()
                self._update_dialog.raise_()
                self._update_dialog.activateWindow()
                return
            except RuntimeError:
                self._update_dialog = None
        from winbar.ui.update_dialog import UpdateDialog

        dlg = UpdateDialog(info, self.tokens, on_apply_update=self._apply_downloaded_update)
        self._update_dialog = dlg
        dlg.show()
        dlg.raise_()
        dlg.activateWindow()

    def _on_update_checked(self, info, msg: str, manual: bool) -> None:
        from winbar.services.update_service import should_show_popup

        if info is not None:
            self._available_update = info
            if manual or should_show_popup(info):
                if self._tray is not None:
                    self._tray.showMessage(
                        f"WinBar {info.tag} Available",
                        "Click here or open Settings → General to update.",
                        QSystemTrayIcon.MessageIcon.Information,
                        6000,
                    )
                # Only pop up / steal focus on explicit manual checks (WB-24)
                if manual:
                    if self._hidden_by_fullscreen:
                        self._pending_update_popup = True
                    else:
                        self._show_update_dialog(info)
        elif manual and self._tray is not None:
            self._tray.showMessage("WinBar Updates", msg, QSystemTrayIcon.MessageIcon.Information, 3500)
        if self._settings_is_alive() and self._settings_win is not None and hasattr(self._settings_win, "on_update_result"):
            self._settings_win.on_update_result(info, msg)

    def _apply_downloaded_update(self, downloaded_path, mode: str) -> bool:
        from winbar.services.update_service import launch_in_place_update

        if not self._save_pending_notes():
            return False
        if launch_in_place_update(downloaded_path, mode):
            self.cleanup()
            QApplication.quit()
            return True
        return False

    def _open_config_dir(self) -> None:
        try:
            CONFIG_DIR.mkdir(parents=True, exist_ok=True)
            os.startfile(str(CONFIG_DIR))  # type: ignore[attr-defined]
        except Exception:
            logging.warning("Failed to open config folder", exc_info=True)

    def _open_log(self) -> None:
        log_path = CONFIG_DIR / "winbar.log"
        if log_path.exists():
            try:
                os.startfile(str(log_path))  # type: ignore[attr-defined]
            except Exception:
                logging.warning("Failed to open crash log", exc_info=True)

    def _restart_app(self) -> None:
        if not self._save_pending_notes():
            return
        self.cleanup()
        # Delay child start briefly so the exiting instance releases its single-instance mutex first.
        if getattr(sys, "frozen", False):
            cmd = f'ping -n 2 127.0.0.1 >nul & start "" "{sys.executable}"'
        else:
            py_exe = sys.executable
            pythonw = os.path.join(os.path.dirname(py_exe), "pythonw.exe")
            if os.path.exists(pythonw):
                py_exe = pythonw
            script = os.path.abspath(sys.argv[0])
            cmd = f'ping -n 2 127.0.0.1 >nul & start "" "{py_exe}" "{script}"'
        subprocess.Popen(["cmd", "/c", cmd], creationflags=0x08000000, shell=False)
        QApplication.quit()

    def _quit_app(self) -> None:
        if not self._save_pending_notes():
            return
        self.cleanup()
        QApplication.quit()

    def nativeEvent(self, eventType, message):  # type: ignore[override]
        try:
            if eventType == b"windows_generic_MSG" and message is not None:
                addr = int(message)
                if addr:
                    msg = wintypes.MSG.from_address(addr)
                    if msg.message == WM_TASKBAR_CREATED:
                        QTimer.singleShot(600, self._reposition_and_blur)
                        QTimer.singleShot(900, self._apply_taskbar_overrides)
                    elif msg.message == WM_HOTKEY and msg.wParam == HOTKEY_SPOTLIGHT_ID:
                        QTimer.singleShot(0, self._toggle_spotlight)
                    elif msg.message == WM_APPBAR_CALLBACK and msg.wParam == ABN_FULLSCREENAPP:
                        entering = bool(msg.lParam)
                        QTimer.singleShot(0, lambda e=entering: self._on_shell_fullscreen(e))
        except Exception:
            pass
        return False, 0

    def _on_dpi_changed(self) -> None:
        self._render_cache.clear()
        self._reposition_and_blur()
        self._refresh_all_visuals()

    def _target_screen(self):
        target = str(self.config.get("display_target", "primary") or "primary")
        if target != "primary":
            for s in QGuiApplication.screens():
                if s.name() == target:
                    return s
        return QGuiApplication.primaryScreen()

    def _dpr(self) -> float:
        screen = self._target_screen()
        return float(screen.devicePixelRatio()) if screen else 1.0

    def _save_pending_notes(self) -> bool:
        popup = self._active_popup
        return not (popup is not None and not sip.isdeleted(popup) and hasattr(popup, "_save_notes")) or popup._save_notes()

    def _close_active_popup(self) -> bool:
        if not self._save_pending_notes():
            return False
        popup = self._active_popup
        closed_wid = self._active_popup_wid
        self._active_popup = None
        self._active_popup_wid = None
        if closed_wid is not None:
            self._last_closed_wid = closed_wid
            self._last_closed_at = time.monotonic()
        if popup is not None and not sip.isdeleted(popup):
            try:
                popup.close()
            except RuntimeError:
                pass
        return True

    def _popup_is_alive(self) -> bool:
        return self._active_popup is not None and not sip.isdeleted(self._active_popup)

    def _settings_is_alive(self) -> bool:
        return self._settings_win is not None and not sip.isdeleted(self._settings_win)

    def showEvent(self, event) -> None:  # type: ignore[override]
        super().showEvent(event)
        hwnd = int(self.winId())
        make_tool_window(hwnd)
        if self._appbar is None:
            self._appbar = AppBarController(hwnd)
        if not self._hotkey_registered:
            self._register_spotlight_hotkey(hwnd)
        self._reposition_and_blur()
        # Re-apply Windows taskbar tray/clock visibility preferences if enabled
        QTimer.singleShot(400, self._apply_taskbar_overrides)
        # Lazy-start SMTC worker after the bar window is shown so startup stays instant
        QTimer.singleShot(250, self._media_service.start)
        # Pre-build Spotlight app index & cache Windows user avatar in background ~1.1s after boot
        QTimer.singleShot(
            1100,
            lambda: threading.Thread(
                target=lambda: (
                    __import__("winbar.services.spotlight_service", fromlist=["ensure_app_index"]).ensure_app_index(),
                    get_user_avatar_path(),
                ),
                name="WinBar-BootCache",
                daemon=True,
            ).start(),
        )

    def _current_radius(self) -> int:
        style = str(self.config.get("bar_style", "floating"))
        if style == "docked":
            return 6
        if "corner_radius" in self.config.data:
            try:
                return max(0, min(16, int(self.config.get("corner_radius", 10))))
            except Exception:
                pass
        cstyle = str(self.config.get("corner_style", "rounded"))
        return CORNER_STYLE_RADIUS.get(cstyle, 10)

    def _effective_tokens(self) -> MacThemeTokens:
        if bool(self.config.get("reactive_media_tint", True)) and self._media_state.has_session and self._media_tint_hex:
            return tokens_with_media_tint(self.tokens, self._media_tint_hex)
        return self.tokens

    def _update_media_tint(self, state: MediaState) -> None:
        if not state.has_session:
            self._media_tint_key = None
            self._media_tint_hex = None
            return
        if state.thumbnail_bytes and self._media_tint_key != state.track_key:
            self._media_tint_key = state.track_key
            self._media_tint_hex = extract_dominant_color(state.thumbnail_bytes)
            self.update()

    def _position_islands(self) -> None:
        """Position left, mathematically dead-center clock, and right islands cleanly."""
        w = max(200, self.width())
        h = int(self.config.get("bar_height", 29))
        style = str(self.config.get("bar_style", "floating"))
        pad = 10 if style == "docked" else (6 if style == "floating" else 0)
        gap = 10

        self.left_box.activate()
        self.center_box.activate()
        self.right_box.activate()

        cw = self.center_island.sizeHint().width() if not self.center_island.isHidden() else 0
        lw = self.left_island.sizeHint().width() if not self.left_island.isHidden() else 0
        rw = self.right_island.sizeHint().width() if not self.right_island.isHidden() else 0

        if cw > 0:
            cx = (w - cw) // 2
            # Guarantee no overlap with left or right islands
            max_lw = max(0, cx - pad - gap)
            max_rw = max(0, w - (cx + cw) - pad - gap)
            lw_fit = min(lw, max_lw) if lw > 0 else 0
            rw_fit = min(rw, max_rw) if rw > 0 else 0
            self.center_island.setGeometry(cx, 0, cw, h)
        else:
            lw_fit = min(lw, max(0, w - pad * 2 - (gap if rw > 0 else 0)))
            rw_fit = min(rw, max(0, w - pad * 2 - lw_fit - (gap if lw_fit > 0 else 0)))

        self.left_island.setGeometry(pad, 0, lw_fit, h)
        self.right_island.setGeometry(w - pad - rw_fit, 0, rw_fit, h)

    def resizeEvent(self, event) -> None:  # type: ignore[override]
        super().resizeEvent(event)
        self._position_islands()

    def _sync_island_backdrops(self) -> None:
        style = str(self.config.get("bar_style", "floating"))
        if style != "islands" or self._hidden_by_fullscreen or not self.isVisible():
            self._left_backdrop.hide()
            self._center_backdrop.hide()
            self._right_backdrop.hide()
            return
        blur = int(self.config.get("blur_strength", 78))
        opacity = float(self.config.get("bar_opacity", 0.48))
        dpr = self._dpr()
        main_hwnd = int(self.winId())
        tok = self._effective_tokens()

        for island, bd in (
            (self.left_island, self._left_backdrop),
            (self.center_island, self._center_backdrop),
            (self.right_island, self._right_backdrop),
        ):
            if island.isVisible() and island.width() > 10:
                tl = island.mapToGlobal(QPoint(0, 0))
                r = min(island.height() / 2.0, max(12.0, float(self._current_radius())))
                bd.setGeometry(tl.x(), tl.y(), island.width(), island.height())
                if not bd.isVisible():
                    bd.show()
                bh = int(bd.winId())
                set_window_rounded_region(bh, island.width(), island.height(), r, dpr)
                apply_acrylic_blur(bh, tok.bar_bg_rgb, opacity, blur)
                keep_behind(bh, main_hwnd)
            else:
                bd.hide()

    def _reposition_and_blur(self) -> None:
        screen = self._target_screen()
        if not screen:
            return
        geo = screen.geometry()
        height = int(self.config.get("bar_height", 29))
        style = str(self.config.get("bar_style", "floating"))
        radius = self._current_radius()
        opacity = float(self.config.get("bar_opacity", 0.48))
        blur = int(self.config.get("blur_strength", 78))
        tok = self._effective_tokens()

        top_margin = 5 if style in ("floating", "islands") else 0
        side_margin = 10 if style in ("floating", "islands") else 0
        w = max(200, geo.width() - side_margin * 2)
        x = geo.x() + side_margin
        y = geo.y() + top_margin

        self.setGeometry(x, y, w, height)

        hwnd = int(self.winId())
        dpr = self._dpr()
        if style == "islands":
            apply_acrylic_blur(hwnd, tok.bar_bg_rgb, 0.0, 0)
            set_window_rounded_region(hwnd, w, height, 0, dpr)
        elif style == "floating":
            set_window_rounded_region(hwnd, w, height, radius, dpr)
            apply_acrylic_blur(hwnd, tok.bar_bg_rgb, opacity, blur)
        else:
            set_window_rounded_region(hwnd, w, height, radius, dpr)
            apply_acrylic_blur(hwnd, tok.bar_bg_rgb, opacity, blur)

        if self._appbar is not None:
            if bool(self.config.get("reserve_screen_space", True)) and not self._hidden_by_fullscreen:
                # SHAppBarMessage expects physical screen pixels (Qt geometry is logical)
                self._appbar.register(
                    int(round(geo.x() * dpr)),
                    int(round(geo.y() * dpr)),
                    int(round(geo.width() * dpr)),
                    int(round((height + top_margin * 2) * dpr)),
                )
            else:
                self._appbar.unregister()

        self._position_islands()
        self._sync_island_backdrops()
        QTimer.singleShot(0, self._sync_island_backdrops)
        self.update()

    def _paint_glass_rect(
        self,
        p: QPainter,
        rect: QRectF,
        radius: float,
        is_island: bool = False,
        is_center: bool = False,
    ) -> None:
        tok = self._effective_tokens()
        r, g, b = tok.bar_bg_rgb
        base_opacity = float(self.config.get("bar_opacity", 0.48))
        blur = int(self.config.get("blur_strength", 78))
        alpha = glass_scrim_alpha(base_opacity, blur, is_dark=tok.is_dark)
        if is_center and tok.is_dark:
            alpha = min(0.92, max(0.55, alpha * 1.65))
        elif is_island and blur > 0:
            alpha = min(0.68, alpha * 1.25)

        path = QPainterPath()
        if radius > 0:
            path.addRoundedRect(rect, radius, radius)
        else:
            path.addRect(rect)

        bg_top = QColor(r, g, b) if not is_center else QColor(max(0, r - 4), max(0, g - 4), max(0, b - 2))
        bg_bot = QColor(r, g, b) if not is_center else QColor(max(0, r - 6), max(0, g - 6), max(0, b - 4))
        bg_top.setAlphaF(max(0.08, min(0.96, alpha * 1.05)))
        bg_bot.setAlphaF(max(0.06, min(0.96, alpha * 0.95)))
        grad = QLinearGradient(rect.left(), rect.top(), rect.left(), rect.bottom())
        grad.setColorAt(0.0, bg_top)
        grad.setColorAt(1.0, bg_bot)
        p.fillPath(path, grad)

        p.save()
        p.setClipPath(path)

        # Ultra-subtle ambient media-reactive glow when music plays
        if bool(self.config.get("reactive_media_tint", True)) and self._media_state.has_session and self._media_tint_hex:
            glow = QColor(self._media_tint_hex)
            glow.setAlpha(46 if tok.is_dark else 34)
            gw = QLinearGradient(rect.right() - 260, 0, rect.right(), 0)
            gw.setColorAt(0.0, QColor(0, 0, 0, 0))
            gw.setColorAt(0.7, glow)
            gw.setColorAt(1.0, QColor(0, 0, 0, 0))
            p.fillRect(rect, gw)

        # Subtle center clock ambient glow matching Blood Moon design
        if is_center:
            ac = QColor(tok.accent_blue)
            ac.setAlpha(34 if tok.is_dark else 18)
            cg = QRadialGradient(rect.center().x(), rect.bottom(), rect.width() * 0.55)
            cg.setColorAt(0.0, ac)
            cg.setColorAt(1.0, QColor(0, 0, 0, 0))
            p.fillRect(rect, cg)

        p.restore()

        if is_center:
            ac_border = QColor(tok.accent_blue)
            ac_border.setAlpha(108 if tok.is_dark else 96)
            p.setPen(QPen(ac_border, 1.0))
            p.drawPath(path)
        elif radius > 0:
            hairline = QColor(255, 255, 255, 30) if tok.is_dark else QColor(0, 0, 0, 24)
            spec_top = QColor(255, 255, 255, 20) if tok.is_dark else QColor(255, 255, 255, 145)
            p.setPen(QPen(hairline, 1.0))
            p.drawPath(path)
            p.setPen(QPen(spec_top, 1.0))
            p.drawLine(
                int(rect.left() + radius * 0.85),
                int(rect.top() + 1),
                int(rect.right() - radius * 0.85),
                int(rect.top() + 1),
            )
        else:
            hairline = QColor(255, 255, 255, 28) if tok.is_dark else QColor(0, 0, 0, 22)
            p.setPen(QPen(hairline, 1.0))
            p.drawPath(path)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        style = str(self.config.get("bar_style", "floating"))
        radius = float(self._current_radius())

        if style == "islands":
            for island, is_c in (
                (self.left_island, False),
                (self.center_island, True),
                (self.right_island, False),
            ):
                if island.isVisible() and island.width() > 10:
                    rect = QRectF(island.geometry()).adjusted(0.5, 0.5, -0.5, -0.5)
                    pill_r = min(rect.height() / 2.0, max(12.0, radius))
                    self._paint_glass_rect(p, rect, pill_r, is_island=True, is_center=is_c)
        elif style == "floating":
            rect = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
            pill_r = min(rect.height() / 2.0, max(10.0, radius))
            self._paint_glass_rect(p, rect, pill_r)
        else:
            rect = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
            self._paint_glass_rect(p, rect, radius)

        # macOS Privacy Dots with subtle halo glow in the gap directly right of Control Center
        if self._mic_active or self._cam_active:
            cc = self._items.get("control_center")
            if cc is not None and not sip.isdeleted(cc) and cc.isVisible():
                top_right = cc.mapTo(self, cc.rect().topRight())
                dot_y = top_right.y() + 5.0
                dot_x = top_right.x() - 1.0
                p.setPen(Qt.PenStyle.NoPen)
                if self._mic_active:
                    halo = QColor("#FF9500")
                    halo.setAlpha(72)
                    p.setBrush(halo)
                    p.drawEllipse(QRectF(dot_x - 2.0, dot_y - 2.0, 9.0, 9.0))
                    p.setBrush(QColor("#FF9500"))
                    p.drawEllipse(QRectF(dot_x, dot_y, 5.0, 5.0))
                    dot_y += 7.0
                if self._cam_active:
                    halo = QColor("#30D158")
                    halo.setAlpha(72)
                    p.setBrush(halo)
                    p.drawEllipse(QRectF(dot_x - 2.0, dot_y - 2.0, 9.0, 9.0))
                    p.setBrush(QColor("#30D158"))
                    p.drawEllipse(QRectF(dot_x, dot_y, 5.0, 5.0))

        p.end()

    def _clear_box(self, box: QHBoxLayout) -> None:
        while box.count():
            item = box.takeAt(0)
            w = item.widget()
            if w is not None and not sip.isdeleted(w):
                # Hide before deleteLater instead of setParent(None), which flashes a top-level window on Windows.
                w.hide()
                w.deleteLater()

    def _update_island_visibility(self) -> None:
        def has_visible_widget(box: QHBoxLayout) -> bool:
            for index in range(box.count()):
                widget = box.itemAt(index).widget()
                if widget is not None and not sip.isdeleted(widget) and not widget.isHidden():
                    return True
            return False

        self.left_island.setVisible(has_visible_widget(self.left_box))
        self.right_island.setVisible(has_visible_widget(self.right_box))

    def _rebuild_widgets(self) -> None:
        self._close_active_popup()
        self.setUpdatesEnabled(False)
        try:
            self._rebuild_widgets_inner()
        finally:
            self.setUpdatesEnabled(True)

    def _rebuild_widgets_inner(self) -> None:
        self._clear_box(self.left_box)
        self._clear_box(self.center_box)
        self._clear_box(self.right_box)
        self._dividers.clear()
        self._items.clear()
        self._render_cache.clear()

        spacing = int(self.config.get("item_spacing", 2))
        self.left_box.setSpacing(spacing)
        self.right_box.setSpacing(spacing)

        height = int(self.config.get("bar_height", 29))
        self._refresh_fonts()
        layout_cfg = self.config.get("layout", {})
        left_raw = [w for w in layout_cfg.get("left", []) if w in WIDGET_CATALOG]
        right_raw = [w for w in layout_cfg.get("right", []) if w in WIDGET_CATALOG]

        # Date & Time is ALWAYS mounted in the dead-center island whenever enabled
        clock_enabled = ("clock" in left_raw) or ("clock" in right_raw)
        left_ids = [w for w in left_raw if w != "clock"]
        right_ids = [w for w in right_raw if w != "clock"]

        if clock_enabled:
            cp = _CenterClockPill(self.center_island)
            cp.setFixedHeight(height)
            cp.set_tokens(self.tokens)
            cp.set_font_spec(self._font_family, float(self.config.get("font_size", 12.5)))
            cp.activated.connect(self._on_item_clicked)
            self.center_box.addWidget(cp)
            cp.show()
            self._items["clock"] = cp  # type: ignore[assignment]

        telemetry_set = {"sys_stats", "net_traffic", "weather"}
        identity_set = {"user", "active_app"}

        for zone, box, ids in (("left", self.left_box, left_ids), ("right", self.right_box, right_ids)):
            parent_island = self.left_island if zone == "left" else self.right_island
            for i, wid in enumerate(ids):
                if i > 0:
                    prev_w = ids[i - 1]
                    need_div = (
                        (zone == "left" and prev_w in identity_set and wid == "media")
                        or (zone == "right" and prev_w in telemetry_set and wid not in telemetry_set)
                    )
                    if need_div:
                        div = _BarDivider(self.tokens.is_dark, parent_island)
                        box.addWidget(div)
                        div.show()
                        self._dividers.append(div)
                if wid == "media":
                    mp_w = NowPlayingBarWidget(self.tokens, parent_island)
                    mp_w.setFixedHeight(height)
                    mp_w.set_font(self._bar_font)
                    mp_w.configure(
                        str(self.config.get("media_bar_style", "full")),
                        bool(self.config.get("media_show_art", True)),
                        bool(self.config.get("show_visualizer", True)),
                        bool(self.config.get("media_scroll_title", True)),
                    )
                    mp_w.popup_requested.connect(self._on_item_clicked)
                    mp_w.play_pause_clicked.connect(lambda: self._media_action("toggle"))
                    mp_w.next_clicked.connect(lambda: self._media_action("next"))
                    mp_w.prev_clicked.connect(lambda: self._media_action("prev"))
                    mp_w.dismiss_clicked.connect(self._dismiss_current_media)
                    mp_w.wheel_scrolled.connect(self._on_media_wheel)
                    box.addWidget(mp_w)
                    mp_w.show()
                    self._items[wid] = mp_w  # type: ignore[assignment]
                    continue
                item = BarItem(wid, parent_island)
                item.setFixedHeight(height)
                item.setToolTip(WIDGET_CATALOG[wid].get("label", wid))
                if wid == "active_app":
                    item.text_label.setFont(self._bar_font_bold)
                elif wid == "sys_stats":
                    item.text_label.setFont(self._stats_font)
                else:
                    item.text_label.setFont(self._bar_font)
                item.set_tokens(self.tokens)
                item.activated.connect(self._on_item_clicked)
                item.hovered_signal.connect(self._on_item_hovered)
                if wid == "control_center":
                    item.set_wheel_handler(self._on_volume_wheel)
                box.addWidget(item)
                item.show()
                self._items[wid] = item

        self.left_island.setVisible(self.left_box.count() > 0)
        self.center_island.setVisible(self.center_box.count() > 0)
        self.right_island.setVisible(self.right_box.count() > 0)
        self._refresh_all_visuals()
        self._position_islands()
        self._sync_island_backdrops()

    def _apply_live_sizing(self) -> None:
        """Update height, spacing, and fonts smoothly without rebuilding widgets."""
        height = int(self.config.get("bar_height", 29))
        spacing = int(self.config.get("item_spacing", 2))
        self.left_box.setSpacing(spacing)
        self.right_box.setSpacing(spacing)
        self._refresh_fonts()
        for wid, item in self._items.items():
            if sip.isdeleted(item):
                continue
            item.setFixedHeight(height)
            if wid == "clock" and isinstance(item, _CenterClockPill):
                item.set_font_spec(self._font_family, float(self.config.get("font_size", 12.5)))
                continue
            if wid == "media" and isinstance(item, NowPlayingBarWidget):
                item.set_font(self._bar_font)
                continue
            if wid == "active_app":
                item.text_label.setFont(self._bar_font_bold)
            elif wid == "sys_stats":
                item.text_label.setFont(self._stats_font)
            else:
                item.text_label.setFont(self._bar_font)
        self._reposition_and_blur()

    def _update_control_center_item(self, item: BarItem, fg: str, dpr: float) -> None:
        vol_ic = (
            "volume_mute"
            if (self._muted or self._volume == 0)
            else ("volume_low" if self._volume < 35 else ("volume_mid" if self._volume < 70 else "volume_high"))
        )
        wifi_ic = (
            "ethernet"
            if (self._network.connected and self._network.kind == "ethernet")
            else ("wifi_off" if not self._network.connected else ("wifi_3" if self._network.signal >= 65 else ("wifi_2" if self._network.signal >= 35 else "wifi_1")))
        )
        bt_state = (self._bluetooth.radio_on, bool(self._bluetooth.connected_names))
        bat_present = self._battery.has_battery
        bat_pct = self._battery.percent
        bat_chg = self._battery.charging or self._battery.plugged_in
        show_pct = bat_present and bool(self.config.get("show_battery_percent", True))
        key = (
            "cc_tray_v2",
            bt_state,
            wifi_ic,
            vol_ic,
            bat_present,
            bat_pct,
            bat_chg,
            show_pct,
            fg,
            self.tokens.accent_blue,
            self.tokens.is_dark,
            self._font_family,
            self._bar_font_px,
            dpr,
        )
        if self._render_cache.get("control_center") != key:
            self._render_cache["control_center"] = key
            parts: list[QPixmap] = []
            if bt_state[0]:
                bt_col = self.tokens.accent_blue if bt_state[1] else fg
                parts.append(render_bar_icon_pixmap("bluetooth", bt_col, dpr))
            parts.append(render_bar_icon_pixmap(wifi_ic, fg, dpr))
            parts.append(render_bar_icon_pixmap(vol_ic, fg, dpr))
            if bat_present:
                parts.append(
                    _render_battery_pill_pixmap(
                        bat_pct, bat_chg, show_pct, fg, self.tokens.is_dark, self._bar_font, dpr=dpr
                    )
                )
            gap_l = 10.0
            widths_l = [pm.width() / pm.devicePixelRatio() for pm in parts]
            heights_l = [pm.height() / pm.devicePixelRatio() for pm in parts]
            total_w_l = sum(widths_l) + gap_l * max(0, len(parts) - 1)
            max_h_l = max(heights_l, default=22.0)
            canvas = QPixmap(max(1, int(round(total_w_l * dpr))), max(1, int(round(max_h_l * dpr))))
            canvas.fill(Qt.GlobalColor.transparent)
            canvas.setDevicePixelRatio(dpr)
            cp = QPainter(canvas)
            cp.setRenderHint(QPainter.RenderHint.Antialiasing, True)
            cp.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)
            cx_l = 0.0
            for pm, wl, hl in zip(parts, widths_l, heights_l, strict=True):
                cy_l = (max_h_l - hl) / 2.0
                cp.drawPixmap(QRectF(cx_l, cy_l, wl, hl), pm, QRectF(0, 0, pm.width(), pm.height()))
                cx_l += wl + gap_l
            cp.end()
            item.set_pixmap(canvas)
            item.set_text("")
        bt_tip = (
            f"Bluetooth: {', '.join(self._bluetooth.connected_names[:2])}"
            if bt_state[1]
            else ("Bluetooth: On" if bt_state[0] else "Bluetooth: Off")
        )
        wifi_tip = (
            "Ethernet"
            if (self._network.connected and self._network.kind == "ethernet")
            else (f"Wi-Fi: {self._network.ssid}" if self._network.connected else "Wi-Fi: Off")
        )
        vol_tip = "Volume: Muted" if self._muted else f"Volume: {self._volume}%"
        bat_tip = f"Battery: {bat_pct}%{' (Charging)' if bat_chg else ''}" if bat_present else ""
        item.setToolTip("  ·  ".join(x for x in (wifi_tip, bt_tip, vol_tip, bat_tip) if x))

    def _update_static_icon_item(self, wid: str, item: BarItem, icon_key: str, fg: str, dpr: float) -> None:
        key = (wid, fg, dpr)
        if self._render_cache.get(wid) != key:
            self._render_cache[wid] = key
            item.set_pixmap(render_bar_icon_pixmap(icon_key, fg, dpr))
            item.set_text("")

    def _refresh_all_visuals(self) -> None:
        dpr = self._dpr()
        fg = self.tokens.fg
        for div in self._dividers:
            if not sip.isdeleted(div):
                div.set_dark(self.tokens.is_dark)

        extra_icons = {
            "screenshot": "camera",
            "clipboard": "clipboard",
            "notes": "notes",
        }
        for wid, item in self._items.items():
            if sip.isdeleted(item):
                continue
            item.set_tokens(self.tokens)

            if wid == "active_app":
                key = ("active_app_dot", self.tokens.accent_blue, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    item.set_pixmap(_render_accent_dot_pixmap(self.tokens.accent_blue, size=10, dpr=dpr))
                item.set_text(self._active_app)
                item.setToolTip(f"{self._active_app} — click for window actions")

            elif wid == "sys_stats":
                cpu_v = self._sys_cpu_pct
                ram_v = self._sys_ram_pct
                key = ("sys_rings", cpu_v, ram_v, fg, self.tokens.is_dark, self._font_family, self._bar_font_px, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    item.set_pixmap(_render_sys_stats_pixmap(cpu_v, ram_v, fg, self.tokens.is_dark, self._stats_font, dpr))
                    item.set_text("")
                item.setToolTip(f"{self._sys_stats or 'System Stats'} — click for details & Task Manager")

            elif wid == "weather":
                key = ("weather", fg, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    item.set_pixmap(render_bar_icon_pixmap("cloud", fg, dpr))
                item.set_text(self._weather_temp)
                item.setToolTip(self._weather_detail)

            elif wid == "timer":
                key = ("timer", fg, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    item.set_pixmap(render_bar_icon_pixmap("timer", fg, dpr))
                if self._timer_sec > 0:
                    m, s = divmod(self._timer_sec, 60)
                    item.set_text(f"{m:02d}:{s:02d}")
                else:
                    item.set_text("Done" if self._countdown.finished else "")
                item.set_feature_on(self._timer_running)
                item.setToolTip("Timer / Pomodoro" + (" (Running)" if self._timer_running else ""))

            elif wid in extra_icons:
                self._update_static_icon_item(wid, item, extra_icons[wid], fg, dpr)

            elif wid == "user":
                avatar_path = get_user_avatar_path()
                key = ("user", avatar_path, fg, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    item.set_pixmap(render_avatar_pixmap(avatar_path, fg, size=16, dpr=dpr))
                    item.set_text("")
                    item.setToolTip("Windows Account & Power")

            elif wid == "media":
                if isinstance(item, NowPlayingBarWidget):
                    item.configure(
                        str(self.config.get("media_bar_style", "full")),
                        bool(self.config.get("media_show_art", True)),
                        bool(self.config.get("show_visualizer", True)),
                        bool(self.config.get("media_scroll_title", True)),
                    )
                    item.update_state(self._media_state)
                continue

            elif wid == "search":
                self._update_static_icon_item(wid, item, "search", fg, dpr)

            elif wid == "control_center":
                self._update_control_center_item(item, fg, dpr)

            elif wid == "clock":
                self._update_clock()

        self._position_islands()
        if str(self.config.get("bar_style", "floating")) == "islands":
            self._sync_island_backdrops()
        self.update()

    def _update_clock(self) -> None:
        item = self._items.get("clock")
        if item is None or sip.isdeleted(item):
            return
        now = datetime.datetime.now()
        parts: list[str] = []
        if bool(self.config.get("clock_show_weekday", True)):
            parts.append(now.strftime("%a"))
        if bool(self.config.get("clock_show_date", True)):
            parts.append(f"{now.day} {now.strftime('%b')}")
        use_24 = bool(self.config.get("clock_24h", False))
        show_sec = bool(self.config.get("clock_show_seconds", False))
        if use_24:
            t_str = now.strftime("%H:%M:%S" if show_sec else "%H:%M")
        else:
            t_str = now.strftime("%I:%M:%S %p" if show_sec else "%I:%M %p").lstrip("0")
        if len(parts) == 2:
            date_part = f"{parts[0]}, {parts[1]}"
        else:
            date_part = " ".join(parts)
        if isinstance(item, _CenterClockPill):
            resized = item.set_clock_parts(t_str, date_part)
            item.setToolTip(now.strftime("%A, %B %d, %Y"))
            if resized:
                self._position_islands()
                self._sync_island_backdrops()
        else:
            item.set_text(f"{date_part}  {t_str}" if date_part else t_str)
            item.setToolTip(now.strftime("%A, %B %d, %Y"))

    def _update_active_app(self) -> None:
        name, hwnd = get_active_app_info()
        if name != self._active_app or hwnd != self._active_hwnd:
            self._active_app = name
            self._active_hwnd = hwnd
            item = self._items.get("active_app")
            if item is not None and not sip.isdeleted(item):
                short = name if len(name) <= 22 else (name[:21].rstrip() + "…")
                item.set_text(short)
                item.setToolTip(f"{name} — click for window actions")
                self._position_islands()
                self._sync_island_backdrops()
                self.update()

    def _poll_fast(self) -> None:
        if "control_center" in self._items or self._popup_is_alive():
            self._battery = get_battery_status()
            self._volume, self._muted = self.volume_ctrl.get_state()
        if "sys_stats" in self._items:
            self._sys_stats = get_system_stats_text()
            m_cpu = re.search(r"CPU\s+(\d+)%", self._sys_stats)
            m_ram = re.search(r"RAM\s+(\d+)%", self._sys_stats)
            self._sys_cpu_pct = int(m_cpu.group(1)) if m_cpu else None
            self._sys_ram_pct = int(m_ram.group(1)) if m_ram else None
        if "weather" in self._items and self._weather_temp == "--°":
            self._poll_weather_async()
        mic, cam = get_privacy_indicators()
        if mic != self._mic_active or cam != self._cam_active:
            self._mic_active, self._cam_active = mic, cam
            self.update()
        self._refresh_all_visuals()

    def _poll_slow_async(self) -> None:
        if self._poll_in_flight:
            return
        self._poll_in_flight = True
        need_br = False
        need_bt = "control_center" in self._items

        def _done(net: NetworkStatus, br: int | None, bt: BluetoothStatus | None) -> None:
            self._poll_in_flight = False
            if not sip.isdeleted(self):
                self._async_state_ready.emit(net, br, bt)

        self._pool.start(_AsyncNetworkTask(need_br, need_bt, _done))

    def _poll_brightness_once(self) -> None:
        def _done(br: int | None) -> None:
            if not sip.isdeleted(self):
                self._async_brightness_ready.emit(br)

        self._pool.start(_AsyncBrightnessTask(_done))

    def _apply_brightness(self, br: int | None) -> None:
        if br is not None:
            self._brightness = br

    def _apply_async_state(self, net: NetworkStatus, br: int | None, bt: BluetoothStatus | None) -> None:
        self._network = net
        if br is not None:
            self._brightness = br
        if bt is not None:
            self._bluetooth = bt
        self._refresh_all_visuals()

    def _poll_weather_async(self) -> None:
        unit = str(self.config.get("weather_unit", "C"))

        def _done(temp: str, detail: str) -> None:
            if not sip.isdeleted(self):
                self._async_weather_ready.emit(temp, detail)

        self._pool.start(_AsyncWeatherTask(unit, _done))

    def _apply_weather(self, temp: str, detail: str) -> None:
        self._weather_temp = temp
        self._weather_detail = detail
        self._refresh_all_visuals()

    def _on_clipboard_changed(self) -> None:
        from winbar.services.clipboard_history import capture
        try:
            cb = QGuiApplication.clipboard()
            capture(self._clipboard_history, cb.mimeData() if cb is not None else None,
                    bool(self.config.get("clipboard_capture", True)))
        except (RuntimeError, OSError):
            logging.debug("Clipboard unavailable", exc_info=True)


    @property
    def _timer_sec(self) -> int:
        return self._countdown.remaining

    @_timer_sec.setter
    def _timer_sec(self, value: int) -> None:
        self._countdown.reset(value)

    @property
    def _timer_running(self) -> bool:
        return self._countdown.running

    @_timer_running.setter
    def _timer_running(self, value: bool) -> None:
        self._countdown.resume() if value else self._countdown.pause()

    @property
    def _keep_awake_sec(self) -> int:
        return self._awake_countdown.remaining

    @_keep_awake_sec.setter
    def _keep_awake_sec(self, value: int) -> None:
        self._awake_countdown.reset(value)
        self._awake_countdown.resume()

    def _tick_timers(self) -> None:
        changed = self._timer_running or self._awake_countdown.running
        if self._countdown.poll() and self._tray is not None:
            self._tray.showMessage("WinBar Timer", "Timer finished!", QSystemTrayIcon.MessageIcon.Information, 4000)
        if self._keep_awake and self._awake_countdown.poll():
            self._keep_awake = False
            set_keep_awake(False)
        if changed:
            self._refresh_all_visuals()

    def _check_adaptive_contrast(self) -> None:
        if not bool(self.config.get("adaptive_contrast", False)) or self._hidden_by_fullscreen or not self.isVisible():
            self._adaptive_pending_dark = None
            self._adaptive_pending_count = 0
            return
        if str(self.config.get("theme_mode", "auto")) != "auto":
            return
        # Never sample video frames or transition flashes during fullscreen
        if self._shell_fs_hwnd != 0 or is_foreground_fullscreen(self._fullscreen_ignore_hwnds(), bar_hwnd=int(self.winId())):
            return
        try:
            screen = self._target_screen()
            if not screen:
                return
            sgeo = screen.geometry()
            sample_y = min(sgeo.bottom() - 4, self.geometry().bottom() + 4)
            sample_w = max(1, sgeo.width())
            pm = screen.grabWindow(0, sgeo.x(), sample_y, sample_w, 4)
            img = pm.toImage()
            if img.isNull():
                return
            w, h = img.width(), img.height()
            step = max(1, w // 32)
            total = 0.0
            count = 0
            for x in range(0, w, step):
                c = img.pixelColor(x, h // 2)
                total += 0.2126 * c.red() + 0.7152 * c.green() + 0.0722 * c.blue()
                count += 1
            lum = total / max(1, count)
            # Hysteresis deadband prevents dark -> light -> dark flicker on video/mid-tone pages
            cur_dark = self.tokens.is_dark
            if cur_dark and lum > 175.0:
                want_dark = False
            elif not cur_dark and lum < 115.0:
                want_dark = True
            else:
                self._adaptive_pending_dark = None
                self._adaptive_pending_count = 0
                return

            if self._adaptive_pending_dark == want_dark:
                self._adaptive_pending_count += 1
            else:
                self._adaptive_pending_dark = want_dark
                self._adaptive_pending_count = 1
            if self._adaptive_pending_count < 2:
                return

            self._adaptive_pending_dark = None
            self._adaptive_pending_count = 0
            preset_id = str(self.config.get("preset", "adaptive_glass"))
            accent_pref = str(self.config.get("accent_color", "system"))
            target = build_tokens(preset_id, "dark" if want_dark else "light", accent_pref)
            if target.is_dark != self.tokens.is_dark:
                self._on_theme_changed(target)
        except Exception:
            pass

    def _fullscreen_ignore_hwnds(self) -> set[int]:
        ignore = {int(self.winId())}
        for bd in (self._left_backdrop, self._center_backdrop, self._right_backdrop):
            try:
                if bd.isVisible():
                    ignore.add(int(bd.winId()))
            except RuntimeError:
                pass
        if self._popup_is_alive() and self._active_popup is not None:
            try:
                if self._active_popup.isVisible():
                    ignore.add(int(self._active_popup.winId()))
            except RuntimeError:
                pass
        if self._settings_is_alive() and self._settings_win is not None:
            try:
                if self._settings_win.isVisible():
                    ignore.add(int(self._settings_win.winId()))
            except RuntimeError:
                pass
        return ignore

    def _on_shell_fullscreen(self, entering: bool) -> None:
        if not bool(self.config.get("auto_hide_fullscreen", True)):
            return
        if entering:
            fg = get_foreground_root_hwnd()
            if fg and fg not in self._fullscreen_ignore_hwnds():
                self._shell_fs_hwnd = fg
            logging.info("Fullscreen ENTER (shell ABN_FULLSCREENAPP): %s", describe_foreground_window())
            if not self._hidden_by_fullscreen:
                self._close_active_popup()
                self._hidden_by_fullscreen = True
                self._animate_bar_visibility(False)
        else:
            logging.info("Fullscreen EXIT (shell ABN_FULLSCREENAPP): %s", describe_foreground_window())
            self._shell_fs_hwnd = 0
            if self._hidden_by_fullscreen:
                self._check_fullscreen()

    def _animate_bar_visibility(self, show: bool) -> None:
        if self._fs_anim is not None:
            try:
                self._fs_anim.finished.disconnect()
            except (TypeError, RuntimeError):
                pass
            self._fs_anim.stop()
            self._fs_anim.deleteLater()
            self._fs_anim = None
        # Instant hide/show without windowOpacity fade (prevents breaking Acrylic & lingering over fullscreen apps).
        if show:
            self.setWindowOpacity(1.0)
            self.show()
            self._reposition_and_blur()
        else:
            self._left_backdrop.hide()
            self._center_backdrop.hide()
            self._right_backdrop.hide()
            self.hide()

    def _check_fullscreen(self) -> None:
        if not bool(self.config.get("auto_hide_fullscreen", True)):
            self._shell_fs_hwnd = 0
            if self._hidden_by_fullscreen:
                self._hidden_by_fullscreen = False
                self._animate_bar_visibility(True)
            return

        fg_root = get_foreground_root_hwnd()
        ignore = self._fullscreen_ignore_hwnds()
        if self._shell_fs_hwnd and fg_root != self._shell_fs_hwnd:
            self._shell_fs_hwnd = 0
        fs = (self._shell_fs_hwnd != 0 and fg_root == self._shell_fs_hwnd) or is_foreground_fullscreen(
            ignore, bar_hwnd=int(self.winId())
        )
        if fs and not self._hidden_by_fullscreen:
            logging.info("Fullscreen ENTER (poll): %s", describe_foreground_window())
            self._close_active_popup()
            self._hidden_by_fullscreen = True
            self._animate_bar_visibility(False)
        elif fs and self._hidden_by_fullscreen and self.isVisible() and self._fs_anim is None:
            # Ensure bar is actually hidden even if an earlier transition was interrupted
            self._left_backdrop.hide()
            self._center_backdrop.hide()
            self._right_backdrop.hide()
            self.hide()
        elif not fs and self._hidden_by_fullscreen:
            logging.info("Fullscreen EXIT (poll): %s", describe_foreground_window())
            self._hidden_by_fullscreen = False
            self._animate_bar_visibility(True)
            if self._pending_update_popup and self._available_update is not None:
                self._pending_update_popup = False
                info = self._available_update
                QTimer.singleShot(600, lambda i=info: self._show_update_dialog(i))

    def _on_volume_wheel(self, delta_y: int) -> None:
        step = 4 if delta_y > 0 else -4
        new_vol = max(0, min(100, self._volume + step))
        self.volume_ctrl.set_volume(new_vol)
        self._volume = new_vol
        self._muted = False
        self._refresh_all_visuals()

    def _active_media_source(self):
        return self._local_player if self._local_player.is_active else self._media_service

    def _media_action(self, action: str) -> None:
        src = self._active_media_source()
        if action == "toggle":
            src.toggle_play_pause()
        elif action == "next":
            src.next_track()
        elif action == "prev":
            src.prev_track()

    def _on_media_wheel(self, delta_y: int) -> None:
        mode = str(self.config.get("media_wheel_action", "volume"))
        if mode == "skip":
            self._media_action("next" if delta_y < 0 else "prev")
        else:
            step = 5 if delta_y > 0 else -5
            if self._local_player.is_active:
                self._local_player.set_volume(self._local_player.get_volume() + step)
            else:
                self._on_volume_wheel(delta_y)

    def _dismiss_current_media(self) -> None:
        """Clear the current song from the menu bar without deleting Recently Played or Queue."""
        if self._local_player.is_active:
            self._local_player.stop()
            smtc = self._media_service.state
            if smtc.has_session and not smtc.is_playing:
                self._dismissed_track_key = smtc.track_key
                self._dismissed_was_playing = False
        elif self._media_service.state.has_session:
            self._dismissed_track_key = self._media_service.state.track_key
            self._dismissed_was_playing = self._media_service.state.is_playing
        self._media_state = MediaState(has_session=False)
        self._media_tint_key = None
        self._media_tint_hex = None
        self._refresh_all_visuals()
        self._sync_island_backdrops()

    def _on_media_state_changed(self, state: MediaState) -> None:
        if state.is_playing and self._local_player.is_active:
            self._local_player.pause()
        if self._dismissed_track_key is not None:
            if not state.has_session or state.track_key != self._dismissed_track_key:
                self._dismissed_track_key = None
                self._dismissed_was_playing = False
            elif state.is_playing and not self._dismissed_was_playing:
                self._dismissed_track_key = None
                self._dismissed_was_playing = False
            else:
                return
        if not self._local_player.is_active:
            self._media_state = state
            self._update_media_tint(state)
            self._refresh_all_visuals()
            self._sync_island_backdrops()

    def _on_local_media_state_changed(self, state: MediaState) -> None:
        if self._local_player.is_active:
            if state.is_playing:
                self._dismissed_track_key = None
                self._dismissed_was_playing = False
            self._media_state = state
        else:
            smtc = self._media_service.state
            if self._dismissed_track_key is not None and smtc.track_key == self._dismissed_track_key:
                self._media_state = MediaState(has_session=False)
            else:
                self._media_state = smtc
        self._update_media_tint(self._media_state)
        self._refresh_all_visuals()
        self._sync_island_backdrops()

    def _on_theme_changed(self, tokens: MacThemeTokens) -> None:
        self.tokens = tokens
        self._render_cache.clear()
        self._update_blur_only()
        self._refresh_all_visuals()
        if self._tray is not None:
            self._tray.setIcon(app_logo_icon("#FFFFFF" if tokens.is_dark else "#1D1D1F", 24))
        self.update()

    def _on_keys_changed(self, _data: dict, dirty: set) -> None:
        """Smart diffed config update — zero widget rebuilds while dragging sliders!"""
        if "motion_mode" in dirty:
            set_motion_mode(str(self.config.get("motion_mode", "expressive")))
        if "preset" in dirty:
            self.theme_watcher.set_preset(str(self.config.get("preset", "adaptive_glass")))
        if "accent_color" in dirty:
            self.theme_watcher.set_accent_pref(str(self.config.get("accent_color", "system")))
        if "theme_mode" in dirty:
            self.theme_watcher.set_theme_mode(str(self.config.get("theme_mode", "auto")))
        self.tokens = self.theme_watcher.tokens

        if "clipboard_capture" in dirty and not self.config.get("clipboard_capture", True):
            self._clipboard_history.clear()
            if self._popup_is_alive() and hasattr(self._active_popup, "clear_clipboard_history"):
                self._active_popup.clear_clipboard_history()  # type: ignore[union-attr]
            if self._active_popup_wid in ("clipboard", "search"):
                self._close_active_popup()
        if "layout" in dirty:
            # Update bar widgets atomically without re-registering AppBar geometry (prevents desktop/Settings shake!)
            self._rebuild_widgets()
            if str(self.config.get("bar_style", "floating")) == "islands":
                self._sync_island_backdrops()

        if dirty & {"bar_height", "item_spacing", "font_size", "font_family"}:
            if "font_family" in dirty:
                self._font_family = resolve_ui_font_family(str(self.config.get("font_family", "SF Pro Text")))
                self._render_cache.clear()
            self._apply_live_sizing()
        if dirty & {"bar_style", "corner_style", "corner_radius", "reserve_screen_space", "display_target"}:
            self._reposition_and_blur()
        elif dirty & {"blur_strength", "bar_opacity", "preset", "reactive_media_tint"}:
            self._update_blur_only()
        if dirty & {"show_battery_percent", "clock_24h", "clock_show_weekday", "clock_show_date", "clock_show_seconds", "show_visualizer", "reactive_media_tint", "media_bar_style", "media_show_art", "media_scroll_title"}:
            self._refresh_all_visuals()
        if "weather_unit" in dirty:
            self._weather_temp, self._weather_detail = load_cached_weather(str(self.config.get("weather_unit", "C")))
            self._refresh_all_visuals()
            self._poll_weather_async()
        if "spotlight_hotkey" in dirty:
            self._register_spotlight_hotkey(int(self.winId()))
            if self._settings_is_alive() and self._settings_win is not None and hasattr(self._settings_win, "refresh_hotkey_status"):
                self._settings_win.refresh_hotkey_status()
        if dirty & {"taskbar_hide_tray", "taskbar_hide_clock", "taskbar_pill_mode", "taskbar_pill_radius", "taskbar_pill_padding"}:
            self._apply_taskbar_overrides()
        self.update()

    def _update_blur_only(self) -> None:
        """Update DWM Acrylic blur & paint without re-registering desktop AppBar geometry."""
        if self._hidden_by_fullscreen or not self.isVisible():
            return
        style = str(self.config.get("bar_style", "floating"))
        opacity = float(self.config.get("bar_opacity", 0.48))
        blur = int(self.config.get("blur_strength", 78))
        tok = self._effective_tokens()
        if style == "islands":
            self._sync_island_backdrops()
        else:
            apply_acrylic_blur(int(self.winId()), tok.bar_bg_rgb, opacity, blur)
        if self._popup_is_alive() and self._active_popup is not None and hasattr(self._active_popup, "set_glass_params"):
            self._active_popup.set_glass_params(opacity, blur)  # type: ignore[union-attr]
        self.update()

    def _taskbar_clip_mode(self) -> str:
        if bool(self.config.get("taskbar_pill_mode", False)):
            return "pill"
        if bool(self.config.get("taskbar_hide_tray", False)):
            return "hide_tray"
        return "none"

    def _set_clip_flag(self, active: bool) -> None:
        flag = CONFIG_DIR / "clip_active.flag"
        try:
            if active:
                CONFIG_DIR.mkdir(parents=True, exist_ok=True)
                flag.write_text(str(os.getpid()), encoding="utf-8")
                self._ensure_clip_watchdog()
            else:
                flag.unlink(missing_ok=True)
        except Exception:
            pass

    def _ensure_clip_watchdog(self) -> None:
        proc = getattr(self, "_tb_watchdog_proc", None)
        if proc is not None and proc.poll() is None:
            return
        try:
            pid_str = str(os.getpid())
            if getattr(sys, "frozen", False):
                cmd = [sys.executable, "--restore-watchdog", pid_str]
            else:
                py_exe = sys.executable
                pythonw = os.path.join(os.path.dirname(py_exe), "pythonw.exe")
                if os.path.exists(pythonw):
                    py_exe = pythonw
                cmd = [py_exe, os.path.abspath(sys.argv[0]), "--restore-watchdog", pid_str]
            self._tb_watchdog_proc = subprocess.Popen(
                cmd,
                creationflags=0x08000000,
                close_fds=True,
                shell=False,
            )
        except Exception:
            pass

    def _apply_taskbar_overrides(self) -> None:
        mode = self._taskbar_clip_mode()
        if not hasattr(self, "_tb_clip_event"):
            from winbar.services.clip_gate import ClipGate
            self._tb_clip_gate = ClipGate()
            self._tb_clip_event = threading.Event()
            self._tb_clip_stop = False
            self._tb_clip_thread: threading.Thread | None = None
        if not hasattr(self, "_tb_clip_timer"):
            self._tb_clip_timer = QTimer(self)
            self._tb_clip_timer.setInterval(500)
            self._tb_clip_timer.timeout.connect(self._tick_taskbar_clip)
        try:
            from winbar.services import taskbar_service as tb

            hide_clock = bool(self.config.get("taskbar_hide_clock", False))
            if hide_clock or self._clock_hide_applied:
                if tb.set_clock_visible(not hide_clock):
                    self._clock_hide_applied = hide_clock
                else:
                    logging.warning("Could not apply taskbar clock preference")

            if mode == "none":
                self._tb_clip_timer.stop()
                self._tb_clip_gate.invalidate()
                self._tb_clip_event.set()
                self._finish_clip_restore()
            else:
                self._tb_clip_stop = False
                self._tb_clip_gate.enable()
                self._set_clip_flag(True)
                if self._tb_clip_thread is None or not self._tb_clip_thread.is_alive():
                    self._tb_clip_thread = threading.Thread(
                        target=self._taskbar_clip_loop, name="WinBar-TaskbarClip", daemon=True
                    )
                    self._tb_clip_thread.start()
                self._tick_taskbar_clip()
                if not self._tb_clip_timer.isActive():
                    self._tb_clip_timer.start()
        except Exception:
            pass

    def _finish_clip_restore(self):
        from winbar.services import taskbar_service as tb
        if not getattr(self, "_tb_clip_stop", False) and self._taskbar_clip_mode() != "none":
            return
        if self._tb_clip_gate.restore(tb.restore_clip_region):
            self._set_clip_flag(False)
        elif not getattr(self, "_tb_clip_stop", False):
            QTimer.singleShot(200, self._finish_clip_restore)
        else:
            logging.warning("Taskbar restore still pending; recovery flag retained for watchdog")

    def _tick_taskbar_clip(self) -> None:
        mode = self._taskbar_clip_mode()
        if mode == "none":
            if hasattr(self, "_tb_clip_timer"):
                self._tb_clip_timer.stop()
            return
        if hasattr(self, "_tb_clip_event"):
            self._tb_clip_event.set()

    def _taskbar_clip_loop(self) -> None:
        import comtypes

        initialized = False
        try:
            comtypes.CoInitialize()
            initialized = True
        except Exception:
            pass
        try:
            from winbar.services import taskbar_service as tb

            clipper = tb.TaskbarRegionClipper()
            while not getattr(self, "_tb_clip_stop", False):
                self._tb_clip_event.wait(timeout=1.0)
                self._tb_clip_event.clear()
                if getattr(self, "_tb_clip_stop", False):
                    break
                generation = self._tb_clip_gate.token()
                mode = self._taskbar_clip_mode()
                if mode == "none":
                    continue
                try:
                    rad = int(self.config.get("taskbar_pill_radius", 10))
                    pad = int(self.config.get("taskbar_pill_padding", 10))
                    clipper.apply(mode, corner_radius=rad, pad_x=pad,
                                  commit=lambda operation, gen=generation: self._tb_clip_gate.commit(gen, operation))
                except Exception:
                    pass
        except Exception:
            pass
        finally:
            if initialized:
                try:
                    comtypes.CoUninitialize()
                except Exception:
                    pass

    def _register_spotlight_hotkey(self, hwnd: int) -> None:
        if self._hotkey_registered:
            try:
                _user32.UnregisterHotKey(wintypes.HWND(hwnd), HOTKEY_SPOTLIGHT_ID)
            except Exception:
                pass
            self._hotkey_registered = False
        hk = str(self.config.get("spotlight_hotkey", "alt_space"))
        mod = MOD_CONTROL if hk == "ctrl_space" else MOD_ALT
        try:
            self._hotkey_registered = bool(
                _user32.RegisterHotKey(wintypes.HWND(hwnd), HOTKEY_SPOTLIGHT_ID, mod | MOD_NOREPEAT, VK_SPACE)
            )
        except Exception:
            self._hotkey_registered = False

    def _toggle_spotlight(self) -> None:
        if self._popup_is_alive() and self._active_popup_wid == "search":
            self._close_active_popup()
            return
        self._open_popup_for("search", self._items.get("search"))

    def _spotlight_play_music(self, query: str) -> None:
        if self._media_service.state.is_playing:
            self._media_service.pause()

        def _search_and_play() -> None:
            from winbar.services.local_player import search_local_music, search_youtube

            hits = search_local_music(query, limit=1) or search_youtube(query, limit=1)
            if hits and not sip.isdeleted(self):
                try:
                    self._spotlight_track_ready.emit(hits[0])
                except RuntimeError:
                    pass

        threading.Thread(target=_search_and_play, name="WinBar-SpotlightPlay", daemon=True).start()

    def _build_spotlight_commands(self) -> list[tuple[str, str, str, str, Callable[[], object]]]:
        from winbar.services.system_info import (
            empty_recycle_bin,
            lock_workstation,
            open_windows_settings,
            restart_pc,
            shutdown_pc,
            sleep_pc,
        )

        def _toggle_awake() -> None:
            self._keep_awake = not self._keep_awake
            self._keep_awake_sec = 0
            set_keep_awake(self._keep_awake)
            self._refresh_all_visuals()

        def _toggle_theme() -> None:
            target = "light" if self.tokens.is_dark else "dark"
            self.config.update(theme_mode=target)

        def _confirm_and_run(title: str, msg: str, fn: Callable[[], None]) -> None:
            box = QMessageBox(
                QMessageBox.Icon.Warning,
                title,
                msg,
                QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            )
            box.setDefaultButton(QMessageBox.StandardButton.No)
            box.setWindowFlags(box.windowFlags() | Qt.WindowType.WindowStaysOnTopHint)
            if box.exec() == QMessageBox.StandardButton.Yes:
                fn()

        return [
            ("lock", "Lock Screen", "Lock Windows immediately", "lock", lock_workstation),
            ("sleep", "Sleep", "Put PC to sleep", "dnd", sleep_pc),
            ("restart", "Restart PC", "Reboot Windows", "power", lambda: _confirm_and_run("Restart PC", "Restart your PC now?", restart_pc)),
            ("shutdown", "Shut Down PC", "Power off Windows", "power", lambda: _confirm_and_run("Shut Down PC", "Shut down your PC now?", shutdown_pc)),
            ("settings", "WinBar Settings", "Open WinBar Preferences", "settings", self.open_settings),
            ("reload", "Refresh WinBar", "Poll network, battery & audio now", "activity", lambda: (self._poll_fast(), self._poll_slow_async())),
            ("theme dark light mode", "Switch to Light Mode" if self.tokens.is_dark else "Switch to Dark Mode", "Toggle WinBar appearance", "display", _toggle_theme),
            ("dnd focus do not disturb", "Disable Do Not Disturb" if self._dnd_on else "Enable Do Not Disturb", "Toggle Windows Focus Assist", "dnd", self._toggle_dnd),
            ("keep awake caffeine", "Disable Keep Awake" if self._keep_awake else "Enable Keep Awake", "Prevent screen sleep", "coffee", _toggle_awake),
            ("mute unmute volume audio", "Unmute Audio" if self._muted else "Mute Audio", "Toggle system master mute", "volume_mute" if not self._muted else "volume_high", lambda: (self.volume_ctrl.toggle_mute(), self._poll_fast())),
            ("wifi network", "Wi-Fi Settings", "Open Windows Wi-Fi settings", "wifi", lambda: open_windows_settings("ms-settings:network-wifi")),
            ("bluetooth devices", "Bluetooth Settings", "Manage paired devices", "bluetooth", lambda: open_windows_settings("ms-settings:bluetooth")),
            ("screenshot snip", "Take Screenshot", "Launch Windows Snipping Tool", "screenshot", lambda: open_windows_settings("ms-screenclip:")),
            ("task manager", "Task Manager", "Monitor CPU, RAM & processes", "activity", lambda: subprocess.Popen(["taskmgr.exe"], shell=False)),
            ("empty recycle bin trash", "Empty Recycle Bin", "Delete all items in Recycle Bin", "trash", lambda: _confirm_and_run("Empty Recycle Bin", "Permanently delete all items in the Recycle Bin?", empty_recycle_bin)),
        ]

    def _toggle_dnd(self) -> bool:
        target = not self._dnd_on
        if set_dnd_state(target):
            self._dnd_on = target
        else:
            # Do not show fake Focus state when Windows blocks the write; refresh from OS.
            open_windows_settings("ms-settings:quiethours")
            self._dnd_on = get_dnd_state()
        self._refresh_all_visuals()
        return self._dnd_on

    def _on_item_hovered(self, item: BarItem) -> None:
        if not self._popup_is_alive() or sip.isdeleted(item):
            return
        wid = item.widget_id
        if wid == self._active_popup_wid or wid in ("search", "dnd", "language"):
            return
        self._open_popup_for(wid, anchor=item)

    def _on_item_clicked(self, item: BarItem) -> None:
        if sip.isdeleted(item):
            return
        wid = item.widget_id
        if self._popup_is_alive() and self._active_popup_wid == wid:
            self._close_active_popup()
            return
        # Guard against Windows ActivationChange closing the popup milliseconds before mousePressEvent
        if self._last_closed_wid == wid and (time.monotonic() - self._last_closed_at) < 0.28:
            self._last_closed_wid = None
            return
        self._open_popup_for(wid, anchor=item)

    def _create_popup_for(self, wid: str, tok, p_blur: bool) -> QWidget | None:
        if wid == "control_center":
            self._poll_brightness_once()

            def _toggle_awake() -> None:
                self._keep_awake = not self._keep_awake
                self._keep_awake_sec = 0
                set_keep_awake(self._keep_awake)
                self._refresh_all_visuals()

            return ControlCenterPopup(
                tok,
                self.volume_ctrl,
                self._network,
                self._brightness,
                self._dnd_on,
                self._keep_awake,
                on_toggle_dnd=self._toggle_dnd,
                on_toggle_keep_awake=_toggle_awake,
                on_brightness_changed=lambda v: setattr(self, "_brightness", v),
                on_volume_changed=lambda _v: self._poll_fast(),
                on_open_settings=self.open_settings,
                media_service=self._media_service,
                local_player=self._local_player,
                bt_status=self._bluetooth,
                on_bluetooth_changed=lambda: QTimer.singleShot(150, self._poll_fast),
                enable_blur=p_blur,
            )
        if wid == "clock":
            return CalendarPopup(tok, enable_blur=p_blur)
        if wid == "media":
            return MediaPopup(
                tok,
                media_service=self._media_service,
                local_player=self._local_player,
                enable_blur=p_blur,
                on_dismiss=self._dismiss_current_media,
                reactive_tint=bool(self.config.get("reactive_media_tint", False)),
            )
        if wid == "user":
            u_tag = self._available_update.tag if self._available_update is not None else ""
            return UserPopup(tok, on_open_settings=self.open_settings, enable_blur=p_blur, update_tag=u_tag)
        if wid == "search":
            from winbar.ui.spotlight_popup import SpotlightPopup

            hk_label = "Ctrl+Space" if str(self.config.get("spotlight_hotkey", "alt_space")) == "ctrl_space" else "Alt+Space"
            return SpotlightPopup(
                tok,
                commands=self._build_spotlight_commands(),
                clipboard_history=self._clipboard_history,
                on_play_music=self._spotlight_play_music,
                enable_files=bool(self.config.get("spotlight_files", True)),
                enable_conversions=bool(self.config.get("spotlight_conversions", True)),
                enable_clipboard=bool(self.config.get("spotlight_clipboard", True)),
                enable_recents=bool(self.config.get("spotlight_recents", True)),
                hotkey_hint=hk_label,
                enable_blur=p_blur,
            )

        from winbar.popups import extras

        if wid == "active_app":
            return extras.ActiveAppPopup(tok, self._active_app, self._active_hwnd, self.open_settings, enable_blur=p_blur)
        if wid == "sys_stats":
            return extras.SystemStatsPopup(tok, enable_blur=p_blur)
        if wid == "screenshot":
            return extras.ScreenshotPopup(tok, enable_blur=p_blur)
        if wid == "clipboard":
            return extras.ClipboardPopup(
                tok,
                self._clipboard_history,
                lambda: self._clipboard_history.clear(),
                enable_blur=p_blur,
                capture_enabled=bool(self.config.get("clipboard_capture", True)),
                on_capture_changed=lambda enabled: self.config.update(clipboard_capture=enabled),
            )
        if wid == "timer":
            def _start_timer(secs: int) -> None:
                self._timer_sec = secs
                self._timer_running = True
                self._refresh_all_visuals()

            def _toggle_pause() -> None:
                self._timer_running = not self._timer_running
                self._refresh_all_visuals()

            def _reset_timer() -> None:
                self._timer_sec = 0
                self._timer_running = False
                self._refresh_all_visuals()

            return extras.TimerPopup(
                tok,
                self._timer_sec,
                self._timer_running,
                _start_timer,
                _toggle_pause,
                _reset_timer,
                enable_blur=p_blur,
                state_provider=lambda: (self._timer_sec, self._timer_running, self._countdown.finished),
            )
        if wid == "notes":
            return extras.NotesPopup(tok, enable_blur=p_blur)
        if wid == "weather":
            return extras.WeatherPopup(tok, self._weather_temp, self._weather_detail, self._poll_weather_async, enable_blur=p_blur)
        return None

    def _open_popup_for(self, wid: str, anchor: BarItem | None = None) -> None:
        if not self._close_active_popup():
            return
        anchor_widget: QWidget = anchor if (anchor is not None and not sip.isdeleted(anchor)) else self
        popup = self._create_popup_for(wid, self.tokens, bool(self.config.get("popup_blur", True)))

        if popup is not None:
            self._active_popup = popup
            self._active_popup_wid = wid

            if anchor is not None and not sip.isdeleted(anchor):
                anchor.set_active(True)

            def _cleanup() -> None:
                if self._active_popup is popup:
                    self._last_closed_wid = self._active_popup_wid
                    self._last_closed_at = time.monotonic()
                    self._active_popup = None
                    self._active_popup_wid = None
                if anchor is not None and not sip.isdeleted(anchor):
                    anchor.set_active(False)

            popup.destroyed.connect(_cleanup)
            if hasattr(popup, "closed"):
                popup.closed.connect(_cleanup)  # type: ignore[attr-defined]

            if hasattr(popup, "set_glass_params"):
                popup.set_glass_params(  # type: ignore[attr-defined]
                    float(self.config.get("bar_opacity", 0.48)),
                    int(self.config.get("blur_strength", 78)),
                )
            if wid == "search":
                popup.show_spotlight_centered(anchor_widget)  # type: ignore[attr-defined]
            else:
                popup.show_below(anchor_widget)  # type: ignore[attr-defined]

    def open_settings(self, page_idx: int | None = None) -> None:
        if self._settings_is_alive() and self._settings_win is not None and self._settings_win.isVisible():
            if page_idx is not None and hasattr(self._settings_win, "select_page"):
                self._settings_win.select_page(page_idx)
            self._settings_win.raise_()
            self._settings_win.activateWindow()
            return
        from winbar.settings_window import SettingsWindow

        self._settings_win = SettingsWindow(
            self.config,
            self.theme_watcher,
            hotkey_status_fn=lambda: self._hotkey_registered,
            available_update=self._available_update,
            on_check_update=lambda: self.check_for_updates_async(manual=True),
            on_apply_update=self._apply_downloaded_update,
        )
        self._settings_win.setAttribute(Qt.WidgetAttribute.WA_DeleteOnClose, True)
        self._settings_win.destroyed.connect(lambda: setattr(self, "_settings_win", None))
        if page_idx is not None:
            self._settings_win.select_page(page_idx)
        self._settings_win.show()
        self._settings_win.raise_()
        self._settings_win.activateWindow()

    def contextMenuEvent(self, event) -> None:  # type: ignore[override]
        from winbar.popups.base import style_popup_menu

        menu = QMenu(self)
        style_popup_menu(menu, self.tokens)
        menu.addAction("WinBar Settings…", self.open_settings)
        menu.addAction("Refresh Status", lambda: (self._poll_fast(), self._poll_slow_async()))
        menu.addSeparator()
        menu.addAction("Quit WinBar", self._quit_app)
        menu.exec(event.globalPos())

    def cleanup(self) -> None:
        if hasattr(self, "_update_job"):
            self._update_job.cancel()
        self._close_active_popup()
        self._tb_clip_stop = True
        if hasattr(self, "_tb_clip_event"):
            self._tb_clip_event.set()
        if hasattr(self, "_tb_clip_timer"):
            self._tb_clip_timer.stop()
        # Invalidate before restore; UIA measurements outside the gate cannot commit later.
        if hasattr(self, "_tb_clip_gate"):
            self._finish_clip_restore()
        if not self._preferences_restored and self.config.get("taskbar_restore_on_exit", False) and self._taskbar_original is not None:
            from winbar.services import taskbar_service as tb
            self._preferences_restored = tb.restore_preferences(self._taskbar_original)
        if hasattr(self, "_left_backdrop"):
            self._left_backdrop.hide()
        if hasattr(self, "_center_backdrop"):
            self._center_backdrop.hide()
        if hasattr(self, "_right_backdrop"):
            self._right_backdrop.hide()
        if hasattr(self, "_local_player"):
            self._local_player.stop()
        if hasattr(self, "_media_service"):
            self._media_service.stop()
        try:
            from winbar.services.system_info import shutdown_brightness_worker
            shutdown_brightness_worker()
        except Exception as exc:
            logging.debug("Brightness worker shutdown failed: %s", exc)
        if self._keep_awake:
            self._keep_awake = False
            set_keep_awake(False)
        if self._hotkey_registered:
            try:
                _user32.UnregisterHotKey(wintypes.HWND(int(self.winId())), HOTKEY_SPOTLIGHT_ID)
            except Exception:
                pass
            self._hotkey_registered = False
        if hasattr(self, "_scheduler"):
            self._scheduler.stop()
        if self._fs_anim is not None:
            self._fs_anim.stop()
            self._fs_anim = None
        if hasattr(self, "theme_watcher") and hasattr(self.theme_watcher, "_timer"):
            self.theme_watcher._timer.stop()
        if self._update_dialog is not None and not sip.isdeleted(self._update_dialog):
            try:
                self._update_dialog.close()
            except RuntimeError:
                pass
        if self._tray is not None:
            self._tray.hide()
        if self._appbar is not None:
            self._appbar.unregister()

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self.cleanup()
        super().closeEvent(event)
