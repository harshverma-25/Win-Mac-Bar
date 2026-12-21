"""Next-level Liquid Glass popups for WinBar (100% non-blocking, animated & crash-safe)."""

from __future__ import annotations

import calendar
import datetime
import os
import subprocess
import threading
import urllib.parse
import webbrowser
from typing import Callable

from PyQt6 import sip
from PyQt6.QtCore import QRectF, QSize, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QFontMetrics, QGuiApplication, QIcon, QLinearGradient, QPainter, QPainterPath, QPen
from PyQt6.QtWidgets import (
    QGridLayout,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMessageBox,
    QPushButton,
    QSlider,
    QVBoxLayout,
    QWidget,
)

from winbar.icons import render_album_art_pixmap, render_avatar_pixmap, render_battery_pixmap, render_svg_icon, render_svg_pixmap
from winbar.popups.base import MacPopup
from winbar.services.system_info import (
    BatteryStatus,
    NetworkStatus,
    VK_MEDIA_NEXT_TRACK,
    VK_MEDIA_PLAY_PAUSE,
    VK_MEDIA_PREV_TRACK,
    VolumeController,
    connect_wifi,
    eval_math_expression,
    format_seconds,
    get_audio_sessions,
    get_user_avatar_path,
    get_username,
    launch_snip,
    list_wifi_networks,
    lock_workstation,
    open_windows_settings,
    restart_pc,
    search_start_menu_apps,
    send_media_key,
    set_app_session_volume,
    set_brightness,
    set_keep_awake,
    shutdown_pc,
    sleep_pc,
)
from winbar.theme import MacThemeTokens, extract_dominant_color
from winbar.ui.controls import CapsuleSlider, EqualizerBars, GlassCard, IconBadge, ShimmerBar, ToggleSwitch


def _label(text: str, color: str, size: int = 12, bold: bool = False) -> QLabel:
    lbl = QLabel(text)
    f = QFont()
    f.setPixelSize(size)
    f.setWeight(QFont.Weight.DemiBold if bold else QFont.Weight.Normal)
    lbl.setFont(f)
    lbl.setStyleSheet(f"color: {color}; background: transparent;")
    return lbl


def _action_row_style(t: MacThemeTokens, radius: int = 9) -> str:
    return f"""
        QPushButton {{
            background: transparent;
            color: {t.fg};
            border: none;
            border-radius: {radius}px;
            padding: 7px 10px;
            text-align: left;
            font-size: 12px;
        }}
        QPushButton:hover {{
            background: {t.pill_hover};
        }}
        QPushButton:pressed {{
            background: {t.pill_active};
        }}
    """


def _chip_style(t: MacThemeTokens, accent: bool = False) -> str:
    if accent:
        return (
            f"color: #FFFFFF; background: {t.accent_blue}; border-radius: 6px;"
            f" padding: 2px 7px; font-size: 10px; font-weight: 600;"
        )
    return (
        f"color: {t.fg_muted}; background: {t.tile_bg}; border-radius: 6px;"
        f" padding: 2px 7px; font-size: 10px; font-weight: 600;"
    )


def _slider_style(t: MacThemeTokens) -> str:
    """Kept for backwards-compatibility with any caller importing _slider_style."""
    return f"""
        QSlider {{ min-height: 22px; max-height: 22px; }}
        QSlider::groove:horizontal {{
            height: 6px; border-radius: 3px; background: {t.slider_track};
        }}
        QSlider::sub-page:horizontal {{
            height: 6px; border-radius: 3px; background: {t.accent_blue};
        }}
        QSlider::handle:horizontal {{
            width: 14px; height: 14px; margin: -4px 0; border-radius: 7px;
            background: #FFFFFF; border: 1px solid rgba(0, 0, 0, 0.16);
        }}
    """


class SmoothSlider(CapsuleSlider):
    """Backwards-compatible alias upgraded to custom-painted CapsuleSlider."""

    def __init__(
        self,
        initial: int,
        min_v: int,
        max_v: int,
        tokens: MacThemeTokens,
        parent: QWidget | None = None,
        icon_name: str | None = None,
    ) -> None:
        super().__init__(initial, min_v, max_v, tokens, icon_name=icon_name, height=26, parent=parent)


class _ControlTile(QWidget):
    """Rich 2-line Control Center tile with glowing circular IconBadge & in-place toggle."""

    clicked = pyqtSignal()

    def __init__(
        self,
        icon_name: str,
        title: str,
        subtitle: str,
        tokens: MacThemeTokens,
        active: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._tokens = tokens
        self._active = active
        self._hovered = False
        self._pressed = False
        self.setFixedHeight(54)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)

        row = QHBoxLayout(self)
        row.setContentsMargins(10, 8, 10, 8)
        row.setSpacing(10)

        self._badge = IconBadge(icon_name, tokens, size=32, active=active, circular=True)
        row.addWidget(self._badge)

        col = QVBoxLayout()
        col.setSpacing(1)
        col.setContentsMargins(0, 0, 0, 0)
        self._title_lbl = _label(title, tokens.fg, 12, bold=True)
        self._sub_lbl = _label(subtitle, tokens.fg_muted, 10)
        col.addStretch()
        col.addWidget(self._title_lbl)
        col.addWidget(self._sub_lbl)
        col.addStretch()
        row.addLayout(col, 1)

    def set_state(self, active: bool, subtitle: str, icon_name: str | None = None) -> None:
        self._active = active
        self._sub_lbl.setText(subtitle)
        self._badge.set_state(active, icon_name=icon_name, tokens=self._tokens)
        self.update()

    def enterEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = True
        self.update()
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = False
        self._pressed = False
        self.update()
        super().leaveEvent(event)

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton:
            self._pressed = True
            self.update()

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        if self._pressed and event.button() == Qt.MouseButton.LeftButton:
            self._pressed = False
            self.update()
            if self.rect().contains(event.position().toPoint()):
                self.clicked.emit()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        t = self._tokens
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        inset = 1.0 if self._pressed else 0.5
        rect = QRectF(self.rect()).adjusted(inset, inset, -inset, -inset)
        path = QPainterPath()
        path.addRoundedRect(rect, 12.0, 12.0)

        if self._active:
            c1 = QColor(t.accent_blue)
            c1.setAlpha(46 if t.is_dark else 30)
            c2 = QColor(t.accent_secondary)
            c2.setAlpha(28 if t.is_dark else 18)
            g = QLinearGradient(rect.left(), rect.top(), rect.right(), rect.bottom())
            g.setColorAt(0.0, c1)
            g.setColorAt(1.0, c2)
            p.fillPath(path, g)
            bc = QColor(t.accent_blue)
            bc.setAlpha(120 if self._hovered else 85)
        else:
            alpha = (34 if self._hovered else 20) if t.is_dark else (225 if self._hovered else 190)
            p.fillPath(path, QColor(255, 255, 255, alpha) if t.is_dark else QColor(255, 255, 255, alpha))
            bc = QColor(255, 255, 255, 42 if self._hovered else 22) if t.is_dark else QColor(0, 0, 0, 28 if self._hovered else 18)

        p.setPen(QPen(bc, 1.0))
        p.drawPath(path)
        p.end()


class _CCRowButton(QWidget):
    """Flat connectivity row inside Control Center's left stacked module card."""

    clicked = pyqtSignal()

    def __init__(
        self,
        icon_name: str,
        title: str,
        subtitle: str,
        tokens: MacThemeTokens,
        active: bool = False,
        tint_hex: str | None = None,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._tokens = tokens
        self._active = active
        self._hovered = False
        self.setFixedHeight(42)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)

        row = QHBoxLayout(self)
        row.setContentsMargins(6, 4, 6, 4)
        row.setSpacing(10)

        self._badge = IconBadge(icon_name, tokens, size=30, active=active, circular=True, tint_hex=tint_hex)
        row.addWidget(self._badge)

        col = QVBoxLayout()
        col.setSpacing(0)
        col.setContentsMargins(0, 0, 0, 0)
        self._title_lbl = _label(title, tokens.fg, 12, bold=True)
        self._sub_lbl = _label(subtitle, tokens.fg_muted, 10)
        col.addStretch()
        col.addWidget(self._title_lbl)
        col.addWidget(self._sub_lbl)
        col.addStretch()
        row.addLayout(col, 1)

    def set_state(self, active: bool, subtitle: str, icon_name: str | None = None) -> None:
        self._active = active
        self._sub_lbl.setText(subtitle)
        self._badge.set_state(active, icon_name=icon_name, tokens=self._tokens)
        self.update()

    def enterEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = True
        self.update()
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = False
        self.update()
        super().leaveEvent(event)

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton and self.rect().contains(event.position().toPoint()):
            self.clicked.emit()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        if self._hovered:
            p = QPainter(self)
            p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor(255, 255, 255, 16) if self._tokens.is_dark else QColor(0, 0, 0, 12))
            p.drawRoundedRect(QRectF(self.rect()), 9.0, 9.0)
            p.end()


class _CCSquareButton(QWidget):
    """Compact centered square tile matching macOS Control Center (Keyboard / Mirroring)."""

    clicked = pyqtSignal()

    def __init__(self, icon_name: str, label: str, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._tokens = tokens
        self._hovered = False
        self.setFixedHeight(78)
        self.setCursor(Qt.CursorShape.PointingHandCursor)

        col = QVBoxLayout(self)
        col.setContentsMargins(6, 10, 6, 8)
        col.setSpacing(6)
        col.setAlignment(Qt.AlignmentFlag.AlignCenter)
        badge = IconBadge(icon_name, tokens, size=28, active=False, circular=True)
        badge.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        col.addWidget(badge, alignment=Qt.AlignmentFlag.AlignCenter)
        lbl = _label(label, tokens.fg, 10, bold=True)
        lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
        col.addWidget(lbl)

    def enterEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = True
        self.update()
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = False
        self.update()
        super().leaveEvent(event)

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton and self.rect().contains(event.position().toPoint()):
            self.clicked.emit()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        t = self._tokens
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
        path = QPainterPath()
        path.addRoundedRect(rect, 12.0, 12.0)
        if t.is_dark:
            fill = QColor(255, 255, 255, 22 if self._hovered else 13)
            border = QColor(255, 255, 255, 24 if self._hovered else 16)
        else:
            fill = QColor(255, 255, 255, 235 if self._hovered else 210)
            border = QColor(0, 0, 0, 18)
        p.fillPath(path, fill)
        p.setPen(QPen(border, 1.0))
        p.drawPath(path)
        p.end()


# ---------------------------------------------------------------------------
# Control Center Popup (Authentic macOS Reference Layout)
# ---------------------------------------------------------------------------
class ControlCenterPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        volume_ctrl: VolumeController,
        net_status: NetworkStatus,
        brightness: int,
        dnd_on: bool,
        keep_awake: bool,
        on_toggle_dnd: Callable[[], None],
        on_toggle_keep_awake: Callable[[], None],
        on_brightness_changed: Callable[[int], None],
        on_volume_changed: Callable[[int], None],
        on_open_settings: Callable[[], None],
        media_service=None,
        local_player=None,
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=348, parent=parent, enable_blur=enable_blur)
        self._dnd_on = dnd_on
        self._keep_awake = keep_awake
        self.body.setSpacing(10)

        # Exact asymmetric 2-column top layout
        top_row = QHBoxLayout()
        top_row.setSpacing(10)

        # Left tall card: Wi-Fi / Bluetooth / Keep Awake
        conn_card = GlassCard(tokens, radius=13)
        cl = QVBoxLayout(conn_card)
        cl.setContentsMargins(6, 7, 6, 7)
        cl.setSpacing(2)

        wifi_sub = net_status.ssid if (net_status.connected and net_status.ssid) else ("Ethernet" if net_status.kind == "ethernet" else "Off")
        wifi_sub = QFontMetrics(QFont()).elidedText(wifi_sub, Qt.TextElideMode.ElideRight, 86)
        wifi_row = _CCRowButton("wifi_3" if net_status.connected else "wifi_off", "Wi-Fi", wifi_sub, tokens, active=net_status.connected)
        wifi_row.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:network-wifi")))

        bt_row = _CCRowButton("bluetooth", "Bluetooth", "Devices", tokens, active=False)
        bt_row.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:bluetooth")))

        awake_row = _CCRowButton("coffee", "Keep Awake", "On" if keep_awake else "Off", tokens, active=keep_awake)

        def _flip_awake() -> None:
            on_toggle_keep_awake()
            self._keep_awake = not self._keep_awake
            awake_row.set_state(self._keep_awake, "On" if self._keep_awake else "Off", "coffee")

        awake_row.clicked.connect(_flip_awake)
        cl.addWidget(wifi_row)
        cl.addWidget(bt_row)
        cl.addWidget(awake_row)
        top_row.addWidget(conn_card, 10)

        # Right column: Do Not Disturb wide pill + 2 compact square cards
        right_col = QVBoxLayout()
        right_col.setSpacing(10)

        dnd_card = GlassCard(tokens, radius=13)
        dnd_card.setFixedHeight(56)
        dnd_card.setCursor(Qt.CursorShape.PointingHandCursor)
        dl_dnd = QHBoxLayout(dnd_card)
        dl_dnd.setContentsMargins(8, 6, 8, 6)
        dl_dnd.setSpacing(0)
        dnd_row = _CCRowButton(
            "dnd" if dnd_on else "dnd_outline",
            "Do Not Disturb",
            "On" if dnd_on else "Off",
            tokens,
            active=dnd_on,
            tint_hex=tokens.accent_purple if dnd_on else None,
        )

        def _flip_dnd() -> None:
            on_toggle_dnd()
            self._dnd_on = not self._dnd_on
            dnd_row.set_state(self._dnd_on, "On" if self._dnd_on else "Off", "dnd" if self._dnd_on else "dnd_outline")

        dnd_row.clicked.connect(_flip_dnd)
        dl_dnd.addWidget(dnd_row)
        right_col.addWidget(dnd_card)

        sq_row = QHBoxLayout()
        sq_row.setSpacing(10)
        sq_night = _CCSquareButton("kbd_brightness", "Night\nLight", tokens)
        sq_night.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:nightlight")))
        sq_mirror = _CCSquareButton("screen_mirror", "Screen\nMirroring", tokens)
        sq_mirror.clicked.connect(lambda: (self.close(), launch_snip("projection")))
        sq_row.addWidget(sq_night, 1)
        sq_row.addWidget(sq_mirror, 1)
        right_col.addLayout(sq_row)
        top_row.addLayout(right_col, 11)
        self.body.addLayout(top_row)

        def _circle_action(icon_name: str, tip: str, fn) -> QPushButton:
            b = QPushButton()
            b.setIcon(render_svg_icon(icon_name, "#E5E5EA" if tokens.is_dark else tokens.fg, 13))
            b.setFixedSize(26, 26)
            b.setToolTip(tip)
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            bg = "#4A4A4D" if tokens.is_dark else "rgba(0,0,0,0.08)"
            hv = "#5A5A5E" if tokens.is_dark else "rgba(0,0,0,0.14)"
            b.setStyleSheet(
                f"QPushButton {{ background: {bg}; border: none; border-radius: 13px; }}"
                f"QPushButton:hover {{ background: {hv}; }}"
            )
            b.clicked.connect(fn)
            return b

        # Display card with crisp WHITE macOS pill slider + trailing Settings circle
        disp_card = GlassCard(tokens, radius=13)
        dl = QVBoxLayout(disp_card)
        dl.setContentsMargins(12, 10, 12, 11)
        dl.setSpacing(8)
        dl.addWidget(_label("Display", tokens.fg, 12, bold=True))

        b_row = QHBoxLayout()
        b_row.setSpacing(9)
        b_slider = CapsuleSlider(brightness, 5, 100, tokens, icon_name="brightness", height=24)

        def _on_b(v: int) -> None:
            set_brightness(v)
            on_brightness_changed(v)

        b_slider.valueChanged.connect(_on_b)
        b_row.addWidget(b_slider, 1)
        b_row.addWidget(_circle_action("settings", "WinBar Settings", lambda: (self.close(), on_open_settings())))
        dl.addLayout(b_row)
        self.body.addWidget(disp_card)

        # Sound card with crisp WHITE macOS pill slider + trailing Mute circle
        vol, muted = volume_ctrl.get_state()
        snd_card = GlassCard(tokens, radius=13)
        sl = QVBoxLayout(snd_card)
        sl.setContentsMargins(12, 10, 12, 11)
        sl.setSpacing(8)
        sl.addWidget(_label("Sound", tokens.fg, 12, bold=True))

        v_row = QHBoxLayout()
        v_row.setSpacing(9)
        start_ic = "volume_mute" if (muted or vol == 0) else ("volume_low" if vol < 35 else ("volume_mid" if vol < 70 else "volume_high"))
        v_slider = CapsuleSlider(0 if muted else vol, 0, 100, tokens, icon_name=start_ic, height=24)

        def _on_v(v: int) -> None:
            ic = "volume_mute" if v == 0 else ("volume_low" if v < 35 else ("volume_mid" if v < 70 else "volume_high"))
            v_slider.set_icon(ic)
            volume_ctrl.set_volume(v)
            on_volume_changed(v)

        v_slider.valueChanged.connect(_on_v)
        mute_btn = _circle_action("volume_mute", "Mute / Unmute", lambda: (volume_ctrl.toggle_mute(), on_volume_changed(-1), self.close()))
        v_row.addWidget(v_slider, 1)
        v_row.addWidget(mute_btn)
        sl.addLayout(v_row)
        self.body.addWidget(snd_card)

        # Bottom Now Playing card (exact Image 2 Spotify idle / album art active look!)
        active_src = local_player if (local_player is not None and local_player.is_active) else media_service
        has_media = active_src is not None and active_src.state.has_session
        mc = GlassCard(tokens, radius=13)
        ml = QHBoxLayout(mc)
        ml.setContentsMargins(12, 10, 10, 10)
        ml.setSpacing(11)

        if has_media:
            ms = active_src.state
            art = QLabel()
            art.setFixedSize(36, 36)
            art.setPixmap(render_album_art_pixmap(ms.thumbnail_bytes, tokens.fg, size=36, radius=8, dpr=2.0))
            art.setStyleSheet("background: transparent;")
            ml.addWidget(art)
            m_title = ms.title or "Playing"
            m_sub = ms.artist or ms.app_name or "Media"
            m_playing = ms.is_playing
        else:
            sp_badge = QLabel()
            sp_badge.setFixedSize(36, 36)
            sp_pm = render_svg_pixmap("spotify", "#000000", 24, 2.0)
            sp_badge.setAlignment(Qt.AlignmentFlag.AlignCenter)
            sp_badge.setPixmap(sp_pm)
            sp_badge.setStyleSheet("background: #1DB954; border-radius: 18px;")
            ml.addWidget(sp_badge)
            m_title = "Not Playing"
            m_sub = "Spotify"
            m_playing = False

        mcol = QVBoxLayout()
        mcol.setSpacing(1)
        tf = QFont()
        tf.setPixelSize(12)
        tf.setWeight(QFont.Weight.DemiBold)
        mcol.addWidget(_label(QFontMetrics(tf).elidedText(m_title, Qt.TextElideMode.ElideRight, 145), tokens.fg, 12, bold=True))
        mcol.addWidget(_label(QFontMetrics(tf).elidedText(m_sub, Qt.TextElideMode.ElideRight, 145), tokens.fg_muted, 11))
        ml.addLayout(mcol, 1)

        def _flat_btn(ic: str, fn) -> QPushButton:
            b = QPushButton()
            b.setIcon(render_svg_icon(ic, tokens.fg, 16))
            b.setFixedSize(28, 28)
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            b.setStyleSheet(
                f"QPushButton {{ background: transparent; border: none; border-radius: 7px; }}"
                f"QPushButton:hover {{ background: {tokens.pill_hover}; }}"
            )
            b.clicked.connect(fn)
            return b

        def _play_action() -> None:
            if has_media:
                active_src.toggle_play_pause()
            else:
                from winbar.services.media_service import open_spotify
                self.close()
                open_spotify()

        pb = _flat_btn("transport_pause" if m_playing else "transport_play", _play_action)
        nb = _flat_btn("media_next", lambda: active_src.next_track() if has_media else send_media_key(VK_MEDIA_NEXT_TRACK))
        ml.addWidget(pb)
        ml.addWidget(nb)
        self.body.addWidget(mc)


# ---------------------------------------------------------------------------
# Wi-Fi Popup
# ---------------------------------------------------------------------------
class WifiPopup(MacPopup):
    _networks_loaded = pyqtSignal(list)

    def __init__(self, tokens: MacThemeTokens, status: NetworkStatus, enable_blur: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=292, parent=parent, enable_blur=enable_blur)
        title = "Ethernet" if status.kind == "ethernet" else "Wi-Fi"
        self.add_header(title, f"{status.signal}%" if status.connected else "Offline")

        hero = GlassCard(tokens, radius=12)
        hl = QHBoxLayout(hero)
        hl.setContentsMargins(10, 9, 10, 9)
        hl.setSpacing(10)
        hl.addWidget(IconBadge("ethernet" if status.kind == "ethernet" else ("wifi_3" if status.connected else "wifi_off"), tokens, size=32, active=status.connected))
        col = QVBoxLayout()
        col.setSpacing(1)
        if status.connected and status.kind == "ethernet":
            col.addWidget(_label("Ethernet Connected", tokens.fg, 12, bold=True))
            col.addWidget(_label("Wired gigabit connection", tokens.fg_muted, 10))
        elif status.connected:
            col.addWidget(_label(status.ssid or "Connected", tokens.fg, 12, bold=True))
            col.addWidget(_label(f"Signal {status.signal}% · Secured", tokens.fg_muted, 10))
        else:
            col.addWidget(_label("Not Connected", tokens.fg, 12, bold=True))
            col.addWidget(_label("Select a network below", tokens.fg_muted, 10))
        hl.addLayout(col, 1)
        self.body.addWidget(hero)

        if status.local_ip:
            ip_btn = QPushButton(f"  Copy Local IP  ·  {status.local_ip}")
            ip_btn.setIcon(render_svg_icon("clipboard", tokens.fg, 13))
            ip_btn.setStyleSheet(_action_row_style(tokens))
            ip_btn.setCursor(Qt.CursorShape.PointingHandCursor)

            def _copy_ip(val: str = status.local_ip) -> None:
                cb = QGuiApplication.clipboard()
                if cb is not None:
                    cb.setText(val)
                self.close()

            ip_btn.clicked.connect(_copy_ip)
            self.body.addWidget(ip_btn)

        self._net_box = QVBoxLayout()
        self._net_box.setSpacing(2)
        self._shimmer: ShimmerBar | None = None
        if status.kind != "ethernet":
            self._loading = _label("Scanning nearby networks…", tokens.fg_muted, 10)
            self._shimmer = ShimmerBar(tokens, height=8)
            self._net_box.addWidget(self._loading)
            self._net_box.addWidget(self._shimmer)
            self.body.addLayout(self._net_box)
            self._networks_loaded.connect(self._populate_networks)

            def _scan() -> None:
                nets = list_wifi_networks()
                if not sip.isdeleted(self):
                    self._networks_loaded.emit(nets)

            threading.Thread(target=_scan, daemon=True).start()
        else:
            self._loading = None

        self.add_divider()
        more = QPushButton("  Network Settings…")
        more.setIcon(render_svg_icon("settings", tokens.fg, 14))
        more.setStyleSheet(_action_row_style(tokens))
        more.setCursor(Qt.CursorShape.PointingHandCursor)
        more.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:network")))
        self.body.addWidget(more)

    def _populate_networks(self, nets: list[tuple[str, int]]) -> None:
        if sip.isdeleted(self):
            return
        if self._loading is not None and not sip.isdeleted(self._loading):
            self._loading.hide()
        if self._shimmer is not None and not sip.isdeleted(self._shimmer):
            self._shimmer.hide()
        if not nets:
            self._net_box.addWidget(_label("No networks found", self.tokens.fg_muted, 11))
            self.adjustSize()
            return
        self._net_box.addWidget(_label("AVAILABLE NETWORKS", self.tokens.fg_muted, 9, bold=True))
        for ssid, sig in nets[:6]:
            btn = QPushButton(f"  {ssid}   ·   {sig}%")
            icon_name = "wifi_3" if sig >= 65 else ("wifi_2" if sig >= 35 else "wifi_1")
            btn.setIcon(render_svg_icon(icon_name, self.tokens.fg, 14))
            btn.setStyleSheet(_action_row_style(self.tokens))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.clicked.connect(lambda _, s=ssid: (self.close(), connect_wifi(s)))
            self._net_box.addWidget(btn)
        self.adjustSize()


# ---------------------------------------------------------------------------
# Battery Popup (Hero Meter Card + ToggleSwitch)
# ---------------------------------------------------------------------------
class _BatteryHeroBar(QWidget):
    def __init__(self, percent: int, charging: bool, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._pct = max(0, min(100, percent))
        self._charging = charging
        self._tokens = tokens
        self.setFixedHeight(14)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = QRectF(0, 1, self.width(), self.height() - 2)
        r = rect.height() / 2.0
        track = QColor(255, 255, 255, 30) if self._tokens.is_dark else QColor(0, 0, 0, 22)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(track)
        p.drawRoundedRect(rect, r, r)

        fw = max(rect.height(), rect.width() * (self._pct / 100.0)) if self._pct > 0 else 0
        if fw > 0:
            if self._pct <= 15 and not self._charging:
                c1, c2 = QColor("#FF453A"), QColor("#FF6B6B")
            elif self._charging:
                c1, c2 = QColor("#30D158"), QColor("#64E88A")
            else:
                c1, c2 = QColor(self._tokens.accent_blue), QColor(self._tokens.accent_secondary)
            g = QLinearGradient(rect.left(), 0, rect.left() + fw, 0)
            g.setColorAt(0.0, c1)
            g.setColorAt(1.0, c2)
            p.setBrush(g)
            p.drawRoundedRect(QRectF(rect.left(), rect.top(), min(rect.width(), fw), rect.height()), r, r)
        p.end()


class BatteryPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        status: BatteryStatus,
        show_percent: bool,
        on_toggle_percent: Callable[[], None],
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=268, parent=parent, enable_blur=enable_blur)
        self.add_header("Battery", "Charging" if status.charging else ("AC Power" if not status.has_battery else "On Battery"))

        hero = GlassCard(tokens, radius=12)
        hl = QVBoxLayout(hero)
        hl.setContentsMargins(12, 10, 12, 10)
        hl.setSpacing(8)
        top = QHBoxLayout()
        pct_lbl = _label(f"{status.percent}%" if status.has_battery else "AC", tokens.fg, 22, bold=True)
        top.addWidget(pct_lbl)
        top.addStretch()
        if status.charging:
            top.addWidget(IconBadge("bolt", tokens, size=26, active=True, tint_hex="#30D158"))
        hl.addLayout(top)
        hl.addWidget(_BatteryHeroBar(status.percent if status.has_battery else 100, status.charging, tokens))

        if status.has_battery:
            if status.charging:
                state_txt = "Power Adapter · Charging"
            elif status.plugged_in:
                state_txt = "Power Adapter · Fully Charged"
            else:
                rem = format_seconds(status.seconds_left)
                state_txt = f"{rem} remaining" if rem else "Using battery power"
        else:
            state_txt = "Desktop / AC Power"
        hl.addWidget(_label(state_txt, tokens.fg_muted, 11))
        self.body.addWidget(hero)

        sw_row = QHBoxLayout()
        sw_row.addWidget(_label("Show Percentage", tokens.fg, 12))
        sw_row.addStretch()
        sw = ToggleSwitch(show_percent, tokens)
        sw.toggled.connect(lambda _c: on_toggle_percent())
        sw_row.addWidget(sw)
        self.body.addLayout(sw_row)

        self.add_divider()
        pwr_btn = QPushButton("  Battery Settings…")
        pwr_btn.setIcon(render_svg_icon("settings", tokens.fg, 14))
        pwr_btn.setStyleSheet(_action_row_style(tokens))
        pwr_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        pwr_btn.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:batterysaver")))
        self.body.addWidget(pwr_btn)


# ---------------------------------------------------------------------------
# Volume Popup (Embedded-Icon Master CapsuleSlider + Per-App Mixer)
# ---------------------------------------------------------------------------
class VolumePopup(MacPopup):
    _sessions_loaded = pyqtSignal(list)

    def __init__(
        self,
        tokens: MacThemeTokens,
        volume_ctrl: VolumeController,
        on_volume_changed: Callable[[int], None],
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=286, parent=parent, enable_blur=enable_blur)
        vol, muted = volume_ctrl.get_state()
        self.add_header("Sound", "Muted" if muted else f"{vol}%")

        val_lbl = _label("Muted" if muted else f"{vol}%", tokens.fg_muted, 11, bold=True)
        card = GlassCard(tokens, radius=12)
        cl = QVBoxLayout(card)
        cl.setContentsMargins(12, 10, 12, 10)
        cl.setSpacing(6)
        hdr = QHBoxLayout()
        hdr.addWidget(_label("Output", tokens.fg, 12, bold=True))
        hdr.addStretch()
        hdr.addWidget(val_lbl)
        cl.addLayout(hdr)

        start_ic = "volume_mute" if (muted or vol == 0) else ("volume_low" if vol < 35 else ("volume_mid" if vol < 70 else "volume_high"))
        slider = CapsuleSlider(0 if muted else vol, 0, 100, tokens, icon_name=start_ic, height=28)

        def _on_change(v: int) -> None:
            val_lbl.setText("Muted" if v == 0 else f"{v}%")
            slider.set_icon("volume_mute" if v == 0 else ("volume_low" if v < 35 else ("volume_mid" if v < 70 else "volume_high")))
            volume_ctrl.set_volume(v)
            on_volume_changed(v)

        slider.valueChanged.connect(_on_change)
        cl.addWidget(slider)
        self.body.addWidget(card)

        self._apps_box = QVBoxLayout()
        self._apps_box.setSpacing(6)
        self.body.addLayout(self._apps_box)
        self._sessions_loaded.connect(self._populate_sessions)

        def _load_sessions() -> None:
            import comtypes

            initialized = False
            try:
                comtypes.CoInitialize()
                initialized = True
            except Exception:
                pass
            try:
                sessions = get_audio_sessions()
                if not sip.isdeleted(self):
                    self._sessions_loaded.emit(sessions)
            finally:
                if initialized:
                    try:
                        comtypes.CoUninitialize()
                    except Exception:
                        pass

        threading.Thread(target=_load_sessions, daemon=True).start()

        mute_btn = QPushButton("  Unmute Output" if muted else "  Mute Output")
        mute_btn.setIcon(render_svg_icon("volume_high" if muted else "volume_mute", tokens.fg, 14))
        mute_btn.setStyleSheet(_action_row_style(tokens))
        mute_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        mute_btn.clicked.connect(lambda: (volume_ctrl.toggle_mute(), on_volume_changed(-1), self.close()))
        self.body.addWidget(mute_btn)

        snd_btn = QPushButton("  Sound Settings…")
        snd_btn.setIcon(render_svg_icon("settings", tokens.fg, 14))
        snd_btn.setStyleSheet(_action_row_style(tokens))
        snd_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        snd_btn.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:sound")))
        self.body.addWidget(snd_btn)

    def _populate_sessions(self, sessions: list[tuple[str, int, int]]) -> None:
        if sip.isdeleted(self) or not sessions:
            return
        self._apps_box.addWidget(_label("APP MIXER", self.tokens.fg_muted, 9, bold=True))
        for app_name, pid, app_vol in sessions[:4]:
            row = QHBoxLayout()
            row.setSpacing(8)
            nm = _label(app_name, self.tokens.fg, 11)
            nm.setFixedWidth(82)
            s_app = CapsuleSlider(app_vol, 0, 100, self.tokens, height=20)
            vl = _label(f"{app_vol}%", self.tokens.fg_muted, 10, bold=True)
            vl.setFixedWidth(30)
            vl.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
            s_app.valueChanged.connect(lambda v, p_id=pid, lbl=vl: (lbl.setText(f"{v}%"), set_app_session_volume(p_id, v)))
            row.addWidget(nm)
            row.addWidget(s_app, 1)
            row.addWidget(vl)
            self._apps_box.addLayout(row)
        self.adjustSize()


# ---------------------------------------------------------------------------
# Calendar / Clock Popup (Interactive Month Switcher & Hover Pills)
# ---------------------------------------------------------------------------
class CalendarPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, enable_blur: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=292, parent=parent, enable_blur=enable_blur)
        self._today = datetime.date.today()
        self._year = self._today.year
        self._month = self._today.month

        hdr = QHBoxLayout()
        hdr.setSpacing(6)
        self._month_lbl = _label("", tokens.fg, 13, bold=True)
        hdr.addWidget(self._month_lbl)
        hdr.addStretch()

        def _nav(ic: str, tip: str, fn) -> QPushButton:
            b = QPushButton()
            b.setIcon(render_svg_icon(ic, tokens.fg, 13))
            b.setFixedSize(24, 24)
            b.setToolTip(tip)
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            b.setStyleSheet(
                f"QPushButton {{ background: {tokens.tile_bg}; border: none; border-radius: 7px; }}"
                f"QPushButton:hover {{ background: {tokens.tile_bg_hover}; }}"
            )
            b.clicked.connect(fn)
            return b

        today_btn = QPushButton("Today")
        today_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        today_btn.setStyleSheet(
            f"QPushButton {{ background: {tokens.tile_bg}; color: {tokens.fg}; border: none;"
            f" border-radius: 7px; padding: 3px 8px; font-size: 10px; font-weight: 600; }}"
            f"QPushButton:hover {{ background: {tokens.tile_bg_hover}; }}"
        )
        today_btn.clicked.connect(self._go_today)
        hdr.addWidget(today_btn)
        hdr.addWidget(_nav("chevron_left", "Previous month", lambda: self._shift_month(-1)))
        hdr.addWidget(_nav("chevron_right", "Next month", lambda: self._shift_month(1)))
        self.body.addLayout(hdr)

        self._grid_card = GlassCard(tokens, radius=12)
        self._grid = QGridLayout(self._grid_card)
        self._grid.setContentsMargins(8, 8, 8, 8)
        self._grid.setSpacing(3)
        self.body.addWidget(self._grid_card)

        self._render_month()

        dt_btn = QPushButton("  Date && Time Settings…")
        dt_btn.setIcon(render_svg_icon("settings", tokens.fg, 14))
        dt_btn.setStyleSheet(_action_row_style(tokens))
        dt_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        dt_btn.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:dateandtime")))
        self.body.addWidget(dt_btn)

    def _go_today(self) -> None:
        self._year, self._month = self._today.year, self._today.month
        self._render_month()

    def _shift_month(self, delta: int) -> None:
        m = self._month + delta
        y = self._year
        if m < 1:
            m, y = 12, y - 1
        elif m > 12:
            m, y = 1, y + 1
        self._year, self._month = y, m
        self._render_month()

    def _render_month(self) -> None:
        while self._grid.count():
            it = self._grid.takeAt(0)
            w = it.widget()
            if w is not None and not sip.isdeleted(w):
                w.hide()
                w.deleteLater()

        dt = datetime.date(self._year, self._month, 1)
        self._month_lbl.setText(dt.strftime("%B %Y"))
        for col, dname in enumerate(("Mo", "Tu", "We", "Th", "Fr", "Sa", "Su")):
            lbl = _label(dname, self.tokens.fg_muted, 10, bold=True)
            lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
            self._grid.addWidget(lbl, 0, col)

        cal = calendar.monthcalendar(self._year, self._month)
        for r, week in enumerate(cal, start=1):
            for c, day in enumerate(week):
                if day == 0:
                    continue
                is_today = (self._year == self._today.year and self._month == self._today.month and day == self._today.day)
                is_weekend = c >= 5
                dl = QLabel(str(day))
                dl.setAlignment(Qt.AlignmentFlag.AlignCenter)
                dl.setFixedSize(32, 27)
                if is_today:
                    dl.setStyleSheet(
                        f"background: qlineargradient(x1:0,y1:0,x2:1,y2:1, stop:0 {self.tokens.accent_blue}, stop:1 {self.tokens.accent_secondary});"
                        f" color: #FFFFFF; border-radius: 9px; font-weight: 700; font-size: 12px;"
                    )
                else:
                    fg_c = self.tokens.fg_muted if is_weekend else self.tokens.fg
                    dl.setStyleSheet(
                        f"QLabel {{ color: {fg_c}; background: transparent; border-radius: 9px; font-size: 12px; }}"
                        f"QLabel:hover {{ background: {self.tokens.pill_hover}; color: {self.tokens.fg}; }}"
                    )
                self._grid.addWidget(dl, r, c)
        self.adjustSize()


# ---------------------------------------------------------------------------
# Media Popup (Album-Art Reactive Halo, Equalizer, Shimmer Search & Zero-Flash)
# ---------------------------------------------------------------------------
class _SeekBar(QWidget):
    """Sleek glowing seekable progress bar with hover thumb expansion."""

    seek_requested = pyqtSignal(float)

    def __init__(self, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._tokens = tokens
        self._accent_override: str | None = None
        self._ratio = 0.0
        self._dragging = False
        self._hovered = False
        self.setFixedHeight(16)
        self.setMouseTracking(True)
        self.setCursor(Qt.CursorShape.PointingHandCursor)

    def set_accent(self, hex_color: str | None) -> None:
        self._accent_override = hex_color
        self.update()

    def set_ratio(self, ratio: float) -> None:
        if not self._dragging:
            self._ratio = max(0.0, min(1.0, ratio))
            self.update()

    def _ratio_from_x(self, x: float) -> float:
        return 0.0 if self.width() <= 0 else max(0.0, min(1.0, x / self.width()))

    def enterEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = True
        self.update()
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = False
        self.update()
        super().leaveEvent(event)

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton:
            self._dragging = True
            self._ratio = self._ratio_from_x(event.position().x())
            self.update()

    def mouseMoveEvent(self, event) -> None:  # type: ignore[override]
        if self._dragging:
            self._ratio = self._ratio_from_x(event.position().x())
            self.update()

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        if self._dragging and event.button() == Qt.MouseButton.LeftButton:
            self._dragging = False
            self._ratio = self._ratio_from_x(event.position().x())
            self.update()
            self.seek_requested.emit(self._ratio)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        h = 5.0 if (self._hovered or self._dragging) else 4.0
        y = (self.height() - h) / 2.0
        track_c = QColor(255, 255, 255, 42) if self._tokens.is_dark else QColor(0, 0, 0, 32)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(track_c)
        p.drawRoundedRect(QRectF(0, y, self.width(), h), h / 2.0, h / 2.0)

        fw = self.width() * self._ratio
        c1 = QColor(self._accent_override or self._tokens.accent_blue)
        c2 = QColor(self._tokens.accent_secondary)
        if fw > 0:
            g = QLinearGradient(0, 0, max(1.0, fw), 0)
            g.setColorAt(0.0, c1)
            g.setColorAt(1.0, c2)
            p.setBrush(g)
            p.drawRoundedRect(QRectF(0, y, fw, h), h / 2.0, h / 2.0)
        if self._dragging or self._hovered:
            kx = max(5.5, min(self.width() - 5.5, fw))
            halo = QColor(c1)
            halo.setAlpha(75)
            p.setBrush(halo)
            p.drawEllipse(QRectF(kx - 7.5, self.height() / 2.0 - 7.5, 15.0, 15.0))
            p.setBrush(QColor("#FFFFFF"))
            p.drawEllipse(QRectF(kx - 5.0, self.height() / 2.0 - 5.0, 10.0, 10.0))
        p.end()


class MediaPopup(MacPopup):
    _search_results_ready = pyqtSignal(list)

    def __init__(
        self,
        tokens: MacThemeTokens,
        media_service=None,
        local_player=None,
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=338, parent=parent, enable_blur=enable_blur)
        self._svc = media_service
        self._local = local_player
        self._thumb_cache_key: tuple[str, str, str] | None = None
        self._thumb_cache_pm = None
        self._media_tint_hex: str | None = None
        self._search_results: list = []

        # Glassy search bar
        s_card = GlassCard(tokens, radius=10)
        s_row = QHBoxLayout(s_card)
        s_row.setContentsMargins(9, 4, 7, 4)
        s_row.setSpacing(6)
        s_icon = QLabel()
        s_icon.setPixmap(render_svg_pixmap("search", tokens.fg, 14, 2.0))
        s_icon.setStyleSheet("background: transparent;")
        self._search_inp = QLineEdit()
        self._search_inp.setPlaceholderText("Play any song (YouTube or Music folder)…")
        self._search_inp.setClearButtonEnabled(True)
        self._search_inp.setStyleSheet(
            f"QLineEdit {{ background: transparent; color: {tokens.fg}; border: none; padding: 3px 2px; font-size: 12px; }}"
        )
        self._search_inp.returnPressed.connect(self._run_search)
        s_row.addWidget(s_icon)
        s_row.addWidget(self._search_inp, 1)
        self.body.addWidget(s_card)

        self._results_box = QVBoxLayout()
        self._results_box.setSpacing(3)
        self.body.addLayout(self._results_box)

        self._content_box = QVBoxLayout()
        self._content_box.setContentsMargins(0, 0, 0, 0)
        self._content_box.setSpacing(10)
        self.body.addLayout(self._content_box)

        self._seek_bar: _SeekBar | None = None
        self._elapsed_lbl: QLabel | None = None
        self._total_lbl: QLabel | None = None
        self._play_btn: QPushButton | None = None
        self._art_lbl: QLabel | None = None
        self._app_lbl: QLabel | None = None
        self._eq_bars: EqualizerBars | None = None
        self._rendered_mode: str = ""
        self._rendered_track_key: tuple[str, str, str] | None = None
        self._rendered_has_dur: bool = False
        self._rendered_sessions: list[tuple[str, str]] = []
        self._search_results_ready.connect(self._populate_search_results)

        if self._svc is not None:
            self._svc.state_changed.connect(self._refresh_from_sources)
            self._svc.progress_changed.connect(self._on_progress_smtc)
        if self._local is not None:
            self._local.state_changed.connect(self._refresh_from_sources)
            self._local.progress_changed.connect(self._on_progress_local)
        self._refresh_from_sources()

    def _active_source(self):
        if self._local is not None and self._local.is_active:
            return self._local
        return self._svc

    def _refresh_from_sources(self, _state=None) -> None:
        if sip.isdeleted(self):
            return
        src = self._active_source()
        if src is not None and src.state.has_session:
            self._on_state(src.state)
        else:
            self.set_ambient_color(None)
            self._render_empty()

    def _on_progress_smtc(self, pos: float, dur: float) -> None:
        if self._local is not None and self._local.is_active:
            return
        self._on_progress(pos, dur)

    def _on_progress_local(self, pos: float, dur: float) -> None:
        if self._local is not None and self._local.is_active:
            return self._on_progress(pos, dur)

    def _clear_layout_box(self, lay) -> None:
        while lay.count():
            it = lay.takeAt(0)
            w = it.widget()
            if w is not None and not sip.isdeleted(w):
                # Hide before deleteLater instead of setParent(None), which flashes a centered top-level window on Windows.
                w.hide()
                w.deleteLater()
            elif it.layout() is not None:
                sub = it.layout()
                self._clear_layout_box(sub)
                sub.deleteLater()

    def _run_search(self) -> None:
        q = self._search_inp.text().strip()
        if not q:
            self._clear_layout_box(self._results_box)
            self.adjustSize()
            return
        self._clear_layout_box(self._results_box)
        self._results_box.addWidget(_label("Searching music…", self.tokens.fg_muted, 10))
        self._results_box.addWidget(ShimmerBar(self.tokens, height=8))
        self.adjustSize()

        def _worker() -> None:
            from winbar.services.local_player import search_local_music, search_youtube

            local_hits = search_local_music(q, limit=3)
            yt_hits = search_youtube(q, limit=5)
            combined = local_hits + yt_hits
            if not sip.isdeleted(self):
                self._search_results_ready.emit(combined)

        threading.Thread(target=_worker, daemon=True).start()

    def _populate_search_results(self, results: list) -> None:
        if sip.isdeleted(self):
            return
        self._clear_layout_box(self._results_box)
        self._search_results = results
        if not results:
            self._results_box.addWidget(_label("No songs found", self.tokens.fg_muted, 11))
            self.adjustSize()
            return
        from winbar.services.media_service import format_duration

        for tr in results[:6]:
            tag = "Local" if tr.source == "local" else "Stream"
            dur_txt = format_duration(tr.duration) if tr.duration > 0 else tag
            row_btn = QPushButton()
            row_btn.setFixedHeight(36)
            row_btn.setCursor(Qt.CursorShape.PointingHandCursor)
            row_btn.setToolTip(f"[{tag}] {tr.title} — {tr.artist}")
            row_btn.setStyleSheet(_action_row_style(self.tokens, radius=9))

            rl = QHBoxLayout(row_btn)
            rl.setContentsMargins(6, 4, 8, 4)
            rl.setSpacing(8)
            rl.addWidget(IconBadge("music_note" if tr.source == "local" else "media_play", self.tokens, size=24, active=False, circular=False))
            t_lbl = _label(self._elide(f"{tr.title} — {tr.artist}", 200), self.tokens.fg, 11, bold=True)
            t_lbl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            rl.addWidget(t_lbl, 1)
            d_lbl = _label(dur_txt, self.tokens.fg_muted, 9, bold=True)
            d_lbl.setStyleSheet(_chip_style(self.tokens))
            d_lbl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            rl.addWidget(d_lbl)

            def _play(_c=False, track=tr) -> None:
                if self._local is not None:
                    self._local.play_track(track, queue=self._search_results)
                    self._clear_layout_box(self._results_box)
                    self._search_inp.clear()

            row_btn.clicked.connect(_play)
            self._results_box.addWidget(row_btn)
        self.adjustSize()

    def _clear_content(self) -> None:
        self._clear_layout_box(self._content_box)
        self._seek_bar = None
        self._elapsed_lbl = None
        self._total_lbl = None
        self._play_btn = None
        self._art_lbl = None
        self._app_lbl = None
        self._eq_bars = None
        self._rendered_track_key = None
        self._rendered_has_dur = False

    def _render_empty(self) -> None:
        from winbar.services.media_service import open_music_folder, open_spotify

        if self._rendered_mode == "empty":
            return
        self._clear_content()
        self._rendered_mode = "empty"
        self._rendered_sessions = []

        hero = GlassCard(self.tokens, radius=12)
        hl = QVBoxLayout(hero)
        hl.setContentsMargins(16, 18, 16, 16)
        hl.setSpacing(8)
        badge = IconBadge("music_note", self.tokens, size=42, active=False, circular=True)
        hl.addWidget(badge, alignment=Qt.AlignmentFlag.AlignHCenter)
        hl.addSpacing(6)
        t_lbl = _label("Nothing Playing", self.tokens.fg, 13, bold=True)
        t_lbl.setMinimumHeight(20)
        t_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
        hl.addWidget(t_lbl)
        s_lbl = _label("Search above to stream instantly, or open a player.", self.tokens.fg_muted, 11)
        s_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
        s_lbl.setWordWrap(True)
        hl.addWidget(s_lbl)
        self._content_box.addWidget(hero)

        btn_row = QHBoxLayout()
        btn_row.setSpacing(8)
        for text, ic, fn in (
            ("Open Spotify", "media_play", open_spotify),
            ("Music Folder", "folder", open_music_folder),
        ):
            b = QPushButton(f"  {text}")
            b.setIcon(render_svg_icon(ic, self.tokens.fg, 14))
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            b.setStyleSheet(
                f"QPushButton {{ background: {self.tokens.tile_bg}; color: {self.tokens.fg}; border: none;"
                f" border-radius: 9px; padding: 8px 10px; font-size: 11px; font-weight: 600; }}"
                f"QPushButton:hover {{ background: {self.tokens.tile_bg_hover}; }}"
            )
            b.clicked.connect(lambda _c=False, f=fn: (self.close(), f()))
            btn_row.addWidget(b, 1)
        self._content_box.addLayout(btn_row)
        self.adjustSize()

    def _elide(self, text: str, max_px: int, bold: bool = False) -> str:
        f = QFont()
        f.setPixelSize(13 if bold else 11)
        f.setWeight(QFont.Weight.DemiBold if bold else QFont.Weight.Normal)
        return QFontMetrics(f).elidedText(text, Qt.TextElideMode.ElideRight, max_px)

    def _apply_media_tint(self, raw_bytes: bytes | None) -> None:
        if not self.tokens.ambient_glow:
            self._media_tint_hex = None
            self.set_ambient_color(None)
            return
        tint = extract_dominant_color(raw_bytes)
        self._media_tint_hex = tint
        self.set_ambient_color(tint)
        if self._seek_bar is not None and not sip.isdeleted(self._seek_bar):
            self._seek_bar.set_accent(tint)
        if self._eq_bars is not None and not sip.isdeleted(self._eq_bars):
            self._eq_bars.set_color(tint)

    def _on_state(self, state) -> None:
        if sip.isdeleted(self):
            return
        if not state.has_session:
            self.set_ambient_color(None)
            self._render_empty()
            return

        from winbar.services.media_service import format_duration

        has_dur = state.duration > 0
        # Fast in-place update when only status label, play icon, or album art changed for the same track
        if (
            self._rendered_mode == "active"
            and self._rendered_track_key == state.track_key
            and self._rendered_has_dur == has_dur
            and self._rendered_sessions == list(state.sessions)
        ):
            if self._app_lbl is not None and not sip.isdeleted(self._app_lbl):
                self._app_lbl.setText(state.app_name or "Media")
            if self._eq_bars is not None and not sip.isdeleted(self._eq_bars):
                self._eq_bars.set_playing(state.is_playing)
            if self._play_btn is not None and not sip.isdeleted(self._play_btn):
                play_icon = "media_pause" if state.is_playing else "media_play"
                self._play_btn.setIcon(render_svg_icon(play_icon, "#FFFFFF", 22))
            if state.thumbnail_bytes and self._art_lbl is not None and not sip.isdeleted(self._art_lbl):
                self._thumb_cache_key = state.track_key
                self._thumb_cache_pm = render_album_art_pixmap(state.thumbnail_bytes, self.tokens.fg, size=56, radius=11, dpr=2.0)
                self._art_lbl.setPixmap(self._thumb_cache_pm)
                self._apply_media_tint(state.thumbnail_bytes)
            if has_dur:
                self._on_progress(state.position, state.duration)
            return

        self._clear_content()
        self._rendered_mode = "active"
        self._rendered_track_key = state.track_key
        self._rendered_has_dur = has_dur
        self._rendered_sessions = list(state.sessions)

        if state.thumbnail_bytes:
            self._apply_media_tint(state.thumbnail_bytes)
        else:
            self._media_tint_hex = None
            self.set_ambient_color(None)

        # Source switcher pills (2+ SMTC sessions)
        if len(state.sessions) >= 2:
            sw_row = QHBoxLayout()
            sw_row.setSpacing(6)
            for aid, label in state.sessions[:4]:
                active = aid == state.app_id
                pill = QPushButton(label)
                pill.setCursor(Qt.CursorShape.PointingHandCursor)
                pill.setStyleSheet(
                    f"QPushButton {{ background: {self.tokens.tile_active_bg if active else self.tokens.tile_bg};"
                    f" color: {'#FFFFFF' if active else self.tokens.fg}; border: none; border-radius: 7px;"
                    f" padding: 3px 9px; font-size: 10px; font-weight: 600; }}"
                )
                pill.clicked.connect(lambda _, a=aid: self._svc.select_session(a) if self._svc else None)
                sw_row.addWidget(pill)
            sw_row.addStretch()
            self._content_box.addLayout(sw_row)

        # Hero Card: 56x56 art + title + artist + live status chip + Equalizer
        hero = GlassCard(self.tokens, radius=13, elevated=True)
        hdr = QHBoxLayout(hero)
        hdr.setContentsMargins(10, 10, 12, 10)
        hdr.setSpacing(12)

        if self._thumb_cache_key != state.track_key or self._thumb_cache_pm is None:
            self._thumb_cache_key = state.track_key
            self._thumb_cache_pm = render_album_art_pixmap(state.thumbnail_bytes, self.tokens.fg, size=56, radius=11, dpr=2.0)

        art_lbl = QLabel()
        art_lbl.setFixedSize(56, 56)
        art_lbl.setPixmap(self._thumb_cache_pm)
        art_lbl.setStyleSheet("background: transparent;")
        self._art_lbl = art_lbl
        hdr.addWidget(art_lbl)

        meta_col = QVBoxLayout()
        meta_col.setSpacing(3)
        meta_col.addWidget(_label(self._elide(state.title or "Unknown Title", 190, bold=True), self.tokens.fg, 13, bold=True))
        if state.artist:
            meta_col.addWidget(_label(self._elide(state.artist, 190), self.tokens.fg_muted, 11))
        st_row = QHBoxLayout()
        st_row.setSpacing(6)
        app_lbl = _label(state.app_name or "Media", self.tokens.fg_muted, 10, bold=True)
        app_lbl.setStyleSheet(_chip_style(self.tokens))
        self._app_lbl = app_lbl
        st_row.addWidget(app_lbl)
        eq = EqualizerBars(self.tokens, bar_count=3, width=14, height=12)
        eq.set_color(self._media_tint_hex)
        eq.set_playing(state.is_playing)
        self._eq_bars = eq
        st_row.addWidget(eq)
        st_row.addStretch()
        meta_col.addLayout(st_row)
        hdr.addLayout(meta_col, 1)
        self._content_box.addWidget(hero)

        # Seek bar + tabular timestamps
        ctrl_src = self._active_source()
        if has_dur:
            sb = _SeekBar(self.tokens)
            sb.set_accent(self._media_tint_hex)
            sb.set_ratio(state.position / state.duration)
            sb.seek_requested.connect(lambda frac, dur=state.duration: ctrl_src.seek(frac * dur) if ctrl_src else None)
            self._seek_bar = sb
            self._content_box.addWidget(sb)

            t_row = QHBoxLayout()
            el = _label(format_duration(state.position), self.tokens.fg_muted, 10)
            tot = _label(format_duration(state.duration), self.tokens.fg_muted, 10)
            self._elapsed_lbl = el
            self._total_lbl = tot
            t_row.addWidget(el)
            t_row.addStretch()
            t_row.addWidget(tot)
            self._content_box.addLayout(t_row)

        # Transport controls: Prev, glowing Play/Pause hero circle, Next
        ctrl = QHBoxLayout()
        ctrl.setSpacing(14)
        ctrl.addStretch()

        def _ctrl_btn(icon_name: str, sz: int, dim: int, on_click, hero_btn: bool = False) -> QPushButton:
            b = QPushButton()
            b.setIcon(render_svg_icon(icon_name, "#FFFFFF" if hero_btn else self.tokens.fg, sz))
            b.setIconSize(QSize(sz, sz))
            b.setFixedSize(dim, dim)
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            if hero_btn:
                c1 = self._media_tint_hex or self.tokens.accent_blue
                c2 = self.tokens.accent_secondary
                b.setStyleSheet(
                    f"QPushButton {{ background: qlineargradient(x1:0,y1:0,x2:1,y2:1, stop:0 {c1}, stop:1 {c2});"
                    f" border: none; border-radius: {dim // 2}px; }}"
                    f"QPushButton:hover {{ border: 2px solid rgba(255,255,255,0.45); }}"
                )
            else:
                b.setStyleSheet(
                    f"QPushButton {{ background: {self.tokens.tile_bg}; border: none; border-radius: {dim // 2}px; }}"
                    f"QPushButton:hover {{ background: {self.tokens.tile_bg_hover}; }}"
                )
            b.clicked.connect(on_click)
            return b

        prev_btn = _ctrl_btn("media_prev", 16, 38, lambda: ctrl_src.prev_track() if ctrl_src else send_media_key(VK_MEDIA_PREV_TRACK))
        play_icon = "media_pause" if state.is_playing else "media_play"
        play_btn = _ctrl_btn(play_icon, 22, 48, lambda: ctrl_src.toggle_play_pause() if ctrl_src else send_media_key(VK_MEDIA_PLAY_PAUSE), hero_btn=True)
        next_btn = _ctrl_btn("media_next", 16, 38, lambda: ctrl_src.next_track() if ctrl_src else send_media_key(VK_MEDIA_NEXT_TRACK))
        self._play_btn = play_btn

        ctrl.addWidget(prev_btn)
        ctrl.addWidget(play_btn)
        ctrl.addWidget(next_btn)
        ctrl.addStretch()
        self._content_box.addLayout(ctrl)
        self.adjustSize()

    def _on_progress(self, pos: float, dur: float) -> None:
        if sip.isdeleted(self):
            return
        from winbar.services.media_service import format_duration

        if self._seek_bar is not None and not sip.isdeleted(self._seek_bar) and dur > 0:
            self._seek_bar.set_ratio(pos / dur)
        if self._elapsed_lbl is not None and not sip.isdeleted(self._elapsed_lbl):
            self._elapsed_lbl.setText(format_duration(pos))
        if self._total_lbl is not None and not sip.isdeleted(self._total_lbl) and dur > 0:
            self._total_lbl.setText(format_duration(dur))

    def closeEvent(self, event) -> None:  # type: ignore[override]
        if self._svc is not None:
            try:
                self._svc.state_changed.disconnect(self._refresh_from_sources)
                self._svc.progress_changed.disconnect(self._on_progress_smtc)
            except Exception:
                pass
        if self._local is not None:
            try:
                self._local.state_changed.disconnect(self._refresh_from_sources)
                self._local.progress_changed.disconnect(self._on_progress_local)
            except Exception:
                pass
        super().closeEvent(event)


# ---------------------------------------------------------------------------
# User & Power Popup
# ---------------------------------------------------------------------------
class UserPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        on_open_settings: Callable[[], None],
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=250, parent=parent, enable_blur=enable_blur)
        hero = GlassCard(tokens, radius=12)
        hdr = QHBoxLayout(hero)
        hdr.setContentsMargins(10, 9, 10, 9)
        hdr.setSpacing(10)
        avatar = QLabel()
        avatar.setPixmap(render_avatar_pixmap(get_user_avatar_path(), tokens.fg, size=40, dpr=2.0))
        avatar.setFixedSize(40, 40)
        avatar.setStyleSheet("background: transparent;")
        hdr.addWidget(avatar)

        name_col = QVBoxLayout()
        name_col.setSpacing(1)
        name_col.addWidget(_label(get_username(), tokens.fg, 13, bold=True))
        name_col.addWidget(_label("Windows Account", tokens.fg_muted, 10))
        hdr.addLayout(name_col, 1)
        self.body.addWidget(hero)

        items = [
            ("WinBar Settings…", "settings", on_open_settings, None),
            ("Lock Screen", "lock", lock_workstation, None),
            ("Sleep", "dnd", sleep_pc, None),
            ("Restart…", "power", restart_pc, "Restart your PC now?"),
            ("Shut Down…", "power", shutdown_pc, "Shut down your PC now?"),
        ]
        for text, icon_name, fn, confirm_msg in items:
            btn = QPushButton(f"  {text}")
            btn.setIcon(render_svg_icon(icon_name, tokens.accent_red if "Shut" in text else tokens.fg, 14))
            btn.setStyleSheet(_action_row_style(tokens))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)

            def _run(_c=False, f=fn, msg=confirm_msg, title=text.rstrip("…")) -> None:
                self.close()
                if msg:
                    box = QMessageBox(QMessageBox.Icon.Question, title, msg, QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No)
                    box.setDefaultButton(QMessageBox.StandardButton.No)
                    box.setWindowFlags(box.windowFlags() | Qt.WindowType.WindowStaysOnTopHint)
                    if box.exec() != QMessageBox.StandardButton.Yes:
                        return
                f()

            btn.clicked.connect(_run)
            self.body.addWidget(btn)


# ---------------------------------------------------------------------------
# Spotlight Launcher (Alt+Space: Category Badges, Arrow-Key Nav & Math Card)
# ---------------------------------------------------------------------------
class SearchPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        on_open_settings: Callable[[], None] | None = None,
        on_reload: Callable[[], None] | None = None,
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=440, parent=parent, enable_blur=enable_blur)
        self._on_open_settings = on_open_settings
        self._on_reload = on_reload
        self._entries: list[tuple[QPushButton, Callable[[], None]]] = []
        self._sel_idx = 0

        s_card = GlassCard(tokens, radius=12, elevated=True)
        row = QHBoxLayout(s_card)
        row.setContentsMargins(12, 6, 10, 6)
        row.setSpacing(10)
        icon = QLabel()
        icon.setPixmap(render_svg_icon("search", tokens.accent_blue, 18).pixmap(18, 18))
        icon.setStyleSheet("background: transparent;")
        self._inp = QLineEdit()
        self._inp.setPlaceholderText("Search apps, math (480 * 1.18), or commands…")
        self._inp.setStyleSheet(
            f"QLineEdit {{ background: transparent; border: none; color: {tokens.fg}; font-size: 15px; padding: 4px; }}"
        )
        row.addWidget(icon)
        row.addWidget(self._inp, 1)
        hint_chip = _label("Alt+Space", tokens.fg_muted, 9, bold=True)
        hint_chip.setStyleSheet(_chip_style(tokens))
        row.addWidget(hint_chip)
        self.body.addWidget(s_card)

        self._results_box = QVBoxLayout()
        self._results_box.setSpacing(3)
        self.body.addLayout(self._results_box)

        self._footer = _label("↑↓ navigate   ·   Enter open   ·   Esc close", tokens.fg_muted, 10)
        self._footer.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.body.addWidget(self._footer)

        self._inp.textChanged.connect(self._update_results)
        self._inp.returnPressed.connect(self._run_selected)
        QTimer.singleShot(50, lambda: None if sip.isdeleted(self._inp) else self._inp.setFocus())

    def keyPressEvent(self, event) -> None:  # type: ignore[override]
        if event.key() == Qt.Key.Key_Down and self._entries:
            self._set_selected((self._sel_idx + 1) % len(self._entries))
            event.accept()
            return
        if event.key() == Qt.Key.Key_Up and self._entries:
            self._set_selected((self._sel_idx - 1) % len(self._entries))
            event.accept()
            return
        super().keyPressEvent(event)

    def _clear_results(self) -> None:
        self._entries.clear()
        self._sel_idx = 0
        while self._results_box.count():
            it = self._results_box.takeAt(0)
            w = it.widget()
            if w is not None and not sip.isdeleted(w):
                w.hide()
                w.deleteLater()

    def _set_selected(self, idx: int) -> None:
        self._sel_idx = idx
        t = self.tokens
        for i, (btn, _) in enumerate(self._entries):
            if sip.isdeleted(btn):
                continue
            if i == idx:
                btn.setStyleSheet(
                    f"QPushButton {{ background: {t.pill_active}; color: {t.fg}; border: none; border-radius: 9px; padding: 6px 8px; text-align: left; }}"
                )
            else:
                btn.setStyleSheet(
                    f"QPushButton {{ background: transparent; color: {t.fg}; border: none; border-radius: 9px; padding: 6px 8px; text-align: left; }}"
                    f"QPushButton:hover {{ background: {t.pill_hover}; }}"
                )

    def _add_result_btn(self, title: str, tag: str, icon_name: str, action: Callable[[], None], accent_tint: str | None = None) -> None:
        btn = QPushButton()
        btn.setFixedHeight(38)
        btn.setCursor(Qt.CursorShape.PointingHandCursor)
        rl = QHBoxLayout(btn)
        rl.setContentsMargins(6, 4, 10, 4)
        rl.setSpacing(10)
        badge = IconBadge(icon_name, self.tokens, size=26, active=bool(accent_tint), circular=False, tint_hex=accent_tint)
        badge.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        rl.addWidget(badge)
        tl = _label(title, self.tokens.fg, 12, bold=True)
        tl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        rl.addWidget(tl, 1)
        tg = _label(tag, self.tokens.fg_muted, 9, bold=True)
        tg.setStyleSheet(_chip_style(self.tokens))
        tg.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        rl.addWidget(tg)

        btn.clicked.connect(lambda: (self.close(), action()))
        self._results_box.addWidget(btn)
        self._entries.append((btn, action))

    def _update_results(self, text: str) -> None:
        self._clear_results()
        q = text.strip()
        if not q:
            self.adjustSize()
            return

        # 1. Inline math evaluator
        math_res = eval_math_expression(q)
        if math_res is not None:
            def _copy(val: str = math_res) -> None:
                cb = QGuiApplication.clipboard()
                if cb is not None:
                    cb.setText(val)
            self._add_result_btn(f"= {math_res}", "Copy", "sparkles", _copy, accent_tint=self.tokens.accent_blue)

        # 2. Quick commands
        cmds = {
            "lock": ("Lock Screen", "lock", lock_workstation),
            "sleep": ("Sleep", "dnd", sleep_pc),
            "restart": ("Restart PC", "power", restart_pc),
            "shutdown": ("Shut Down PC", "power", shutdown_pc),
        }
        if self._on_open_settings:
            cmds["settings"] = ("Open WinBar Settings", "settings", self._on_open_settings)
        if self._on_reload:
            cmds["reload"] = ("Refresh WinBar Status", "activity", self._on_reload)
        for key, (label, ic, fn) in cmds.items():
            if key.startswith(q.lower()):
                self._add_result_btn(label, "Command", ic, fn)

        # 3. Start Menu fuzzy app search
        for app_name, lnk_path in search_start_menu_apps(q, limit=5):
            def _open_lnk(p: str = lnk_path) -> None:
                try:
                    os.startfile(p)  # type: ignore[attr-defined]
                except Exception:
                    pass
            self._add_result_btn(app_name, "App", "app_window", _open_lnk)

        if not self._entries:
            self._add_result_btn(f'Search Web for "{q}"', "Web", "globe", lambda: webbrowser.open(f"https://www.google.com/search?q={urllib.parse.quote(q)}"))

        self._set_selected(0)
        self.adjustSize()

    def _run_selected(self) -> None:
        if self._entries and 0 <= self._sel_idx < len(self._entries):
            fn = self._entries[self._sel_idx][1]
            self.close()
            fn()
            return
        q = self._inp.text().strip()
        self.close()
        if not q:
            return
        if "." in q and " " not in q:
            url = q if q.startswith(("http://", "https://")) else f"https://{q}"
            webbrowser.open(url)
        else:
            try:
                subprocess.Popen(["cmd", "/c", "start", "", q], shell=False)
            except Exception:
                webbrowser.open(f"https://www.google.com/search?q={urllib.parse.quote(q)}")


# ---------------------------------------------------------------------------
# Overflow (•••) Popup
# ---------------------------------------------------------------------------
class OverflowPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        overflow_ids: list[str],
        catalog: dict[str, dict[str, str]],
        on_trigger: Callable[[str], None],
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=246, parent=parent, enable_blur=enable_blur)
        self.add_header("More Widgets", str(len(overflow_ids)))
        if not overflow_ids:
            self.body.addWidget(_label("No items in Overflow", tokens.fg_muted, 12))
            self.body.addWidget(_label("Drag widgets here in Settings → Layout", tokens.fg_muted, 10))
            return
        for wid in overflow_ids:
            meta = catalog.get(wid, {"label": wid, "icon": "overflow"})
            btn = QPushButton()
            btn.setFixedHeight(34)
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.setStyleSheet(_action_row_style(tokens, radius=9))
            rl = QHBoxLayout(btn)
            rl.setContentsMargins(6, 4, 8, 4)
            rl.setSpacing(8)
            ic_name = meta.get("icon", "overflow")
            if wid == "battery":
                b_lbl = QLabel()
                b_lbl.setPixmap(render_battery_pixmap(80, tokens.fg, charging=False, dpr=2.0))
                b_lbl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
                rl.addWidget(b_lbl)
            else:
                bd = IconBadge(ic_name, tokens, size=24, active=False, circular=False)
                bd.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
                rl.addWidget(bd)
            tl = _label(meta.get("label", wid), tokens.fg, 12)
            tl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            rl.addWidget(tl, 1)
            btn.clicked.connect(lambda _, w=wid: (self.close(), on_trigger(w)))
            self.body.addWidget(btn)
