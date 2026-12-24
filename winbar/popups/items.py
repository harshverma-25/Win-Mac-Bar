"""Next-level Liquid Glass popups for WinBar (100% non-blocking, animated & crash-safe)."""

from __future__ import annotations

import calendar
import datetime
import threading
from typing import Callable

from PyQt6 import sip
from PyQt6.QtCore import QRectF, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QFontMetrics, QGuiApplication, QLinearGradient, QPainter, QPainterPath, QPen
from PyQt6.QtWidgets import (
    QGridLayout,
    QHBoxLayout,
    QLabel,
    QMessageBox,
    QPushButton,
    QVBoxLayout,
    QWidget,
)

from winbar.icons import render_album_art_pixmap, render_avatar_pixmap, render_battery_pixmap, render_svg_icon, render_svg_pixmap
from winbar.popups.base import MacPopup
from winbar.services.system_info import (
    BatteryStatus,
    BluetoothStatus,
    NetworkStatus,
    RadioResult,
    VK_MEDIA_NEXT_TRACK,
    VolumeController,
    connect_wifi,
    format_seconds,
    get_audio_sessions,
    get_bluetooth_status,
    get_night_light_state,
    get_user_avatar_path,
    get_username,
    launch_snip,
    list_audio_output_devices,
    list_wifi_networks,
    lock_workstation,
    open_windows_settings,
    restart_pc,
    send_media_key,
    set_app_session_volume,
    set_brightness,
    shutdown_pc,
    sleep_pc,
    toggle_radio,
)
from winbar.theme import MacThemeTokens
from winbar.ui.controls import CapsuleSlider, GlassCard, IconBadge, ShimmerBar, ToggleSwitch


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


class _CCRowButton(QPushButton):
    """Flat connectivity row inside Control Center's left stacked module card."""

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
        self.setAccessibleName(title)
        self.setAccessibleDescription(subtitle)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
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
        self.setAccessibleDescription(subtitle)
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
        super().mouseReleaseEvent(event)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        if self._hovered or self.hasFocus():
            p = QPainter(self)
            p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor(255, 255, 255, 16) if self._tokens.is_dark else QColor(0, 0, 0, 12))
            p.drawRoundedRect(QRectF(self.rect()), 9.0, 9.0)
            if self.hasFocus():
                p.setPen(QPen(QColor(self._tokens.accent_blue), 2))
                p.setBrush(Qt.BrushStyle.NoBrush)
                p.drawRoundedRect(QRectF(self.rect()).adjusted(1, 1, -1, -1), 8, 8)
            p.end()


class _CCSquareButton(QPushButton):
    """Compact centered square tile matching macOS Control Center (Keyboard / Mirroring)."""

    def __init__(
        self,
        icon_name: str,
        label: str,
        tokens: MacThemeTokens,
        active: bool = False,
        tint_hex: str | None = None,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self.setAccessibleName(label)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self._tokens = tokens
        self._hovered = False
        self.setFixedHeight(78)
        self.setCursor(Qt.CursorShape.PointingHandCursor)

        col = QVBoxLayout(self)
        col.setContentsMargins(6, 10, 6, 8)
        col.setSpacing(6)
        col.setAlignment(Qt.AlignmentFlag.AlignCenter)
        badge = IconBadge(icon_name, tokens, size=28, active=active, tint_hex=tint_hex, circular=True)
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
        super().mouseReleaseEvent(event)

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
        if self.hasFocus():
            p.setPen(QPen(QColor(t.accent_blue), 2))
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.drawRoundedRect(rect.adjusted(1, 1, -1, -1), 10, 10)
        p.end()


# ---------------------------------------------------------------------------
# Control Center Popup (Authentic macOS Reference Layout)
# ---------------------------------------------------------------------------
class ControlCenterPopup(MacPopup):
    _bt_updated = pyqtSignal(object, object)  # (BluetoothStatus, RadioResult | None)
    _wifi_updated = pyqtSignal(object, bool)  # (RadioResult, target_on)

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
        bt_status: BluetoothStatus | None = None,
        on_bluetooth_changed: Callable[[], None] | None = None,
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=348, parent=parent, enable_blur=enable_blur)
        self._dnd_on = dnd_on
        self._keep_awake = keep_awake
        self._bt_status = bt_status if bt_status is not None else get_bluetooth_status()
        self.body.setSpacing(10)

        # Exact asymmetric 2-column top layout
        top_row = QHBoxLayout()
        top_row.setSpacing(10)

        # Left tall card: Wi-Fi / Bluetooth / Keep Awake
        conn_card = GlassCard(tokens, radius=13)
        cl = QVBoxLayout(conn_card)
        cl.setContentsMargins(6, 7, 6, 7)
        cl.setSpacing(2)

        self._wifi_on = bool(net_status.connected)
        self._wifi_busy = False
        self._bt_busy = False
        wifi_sub = net_status.ssid if (net_status.connected and net_status.ssid) else ("Ethernet" if net_status.kind == "ethernet" else ("Off" if net_status.kind == "none" else "Disconnected"))
        wifi_sub = QFontMetrics(QFont()).elidedText(wifi_sub, Qt.TextElideMode.ElideRight, 86)
        wifi_row = _CCRowButton("wifi_3" if net_status.connected else "wifi_off", "Wi-Fi", wifi_sub, tokens, active=net_status.connected)
        wifi_row.setAccessibleName("Toggle Wi-Fi")

        self._radio_msg_lbl = _label("", tokens.fg_muted, 10)
        self._radio_msg_lbl.setWordWrap(True)
        self._radio_msg_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self._radio_msg_lbl.hide()
        self._radio_msg_timer = QTimer(self)
        self._radio_msg_timer.setSingleShot(True)
        self._radio_msg_timer.setInterval(4000)
        self._radio_msg_timer.timeout.connect(lambda: (self._radio_msg_lbl.hide(), self.smooth_adjust_size(120)) if not sip.isdeleted(self) else None)

        def _show_radio_msg(msg: str) -> None:
            if not msg or sip.isdeleted(self):
                return
            self._radio_msg_lbl.setText(msg)
            self._radio_msg_lbl.show()
            self.smooth_adjust_size(120)
            self._radio_msg_timer.start()

        def _on_wifi_done(result: RadioResult, target: bool) -> None:
            self._wifi_busy = False
            if sip.isdeleted(self):
                return
            if result.ok:
                actual_on = result.state == "on" if result.state in ("on", "off") else target
                self._wifi_on = actual_on
                wifi_row.set_state(actual_on, "On" if actual_on else "Off", "wifi_3" if actual_on else "wifi_off")
                wifi_row.setToolTip("")
                self._radio_msg_lbl.hide()
            else:
                if result.state in ("on", "off"):
                    self._wifi_on = result.state == "on"
                label = "No adapter" if result.status == "unavailable" else ("Denied" if result.status == "denied" else wifi_sub)
                wifi_row.set_state(self._wifi_on, label, "wifi_3" if self._wifi_on else "wifi_off")
                wifi_row.setToolTip(result.message)
                _show_radio_msg(result.message)

        self._wifi_updated.connect(_on_wifi_done)

        def _flip_wifi() -> None:
            if self._wifi_busy:
                return
            if net_status.kind == "ethernet":
                self.close()
                open_windows_settings("ms-settings:network-wifi")
                return
            self._wifi_busy = True
            target = not self._wifi_on
            wifi_row.set_state(target, "Turning On…" if target else "Turning Off…", "wifi_3" if target else "wifi_off")

            def _worker() -> None:
                res = toggle_radio("WiFi", target)
                if not sip.isdeleted(self):
                    try:
                        self._wifi_updated.emit(res, target)
                    except RuntimeError:
                        pass

            threading.Thread(target=_worker, name="WinBar-WiFi-Toggle", daemon=True).start()

        wifi_row.clicked.connect(_flip_wifi)

        bt_conn = self._bt_status.connected_names
        if not self._bt_status.adapter_present:
            bt_sub = "No adapter"
        elif not self._bt_status.radio_on:
            bt_sub = "Off"
        elif bt_conn:
            bt_sub = QFontMetrics(QFont()).elidedText(bt_conn[0], Qt.TextElideMode.ElideRight, 86)
        else:
            bt_sub = "On"
        bt_row = _CCRowButton("bluetooth", "Bluetooth", bt_sub, tokens, active=self._bt_status.radio_on)
        bt_row.setAccessibleName("Toggle Bluetooth")

        def _on_bt_done(new_st: BluetoothStatus, result: RadioResult | None) -> None:
            self._bt_busy = False
            if sip.isdeleted(self):
                return
            self._bt_status = new_st
            if result is not None and not result.ok:
                label = "No adapter" if result.status == "unavailable" else ("Denied" if result.status == "denied" else ("Off" if not new_st.radio_on else "On"))
                bt_row.set_state(new_st.radio_on, label, "bluetooth")
                bt_row.setToolTip(result.message)
                _show_radio_msg(result.message)
                return
            cn = new_st.connected_names
            sub = "No adapter" if not new_st.adapter_present else ("Off" if not new_st.radio_on else (QFontMetrics(QFont()).elidedText(cn[0], Qt.TextElideMode.ElideRight, 86) if cn else "On"))
            bt_row.set_state(new_st.radio_on, sub, "bluetooth")
            bt_row.setToolTip("")
            if on_bluetooth_changed is not None:
                on_bluetooth_changed()

        self._bt_updated.connect(_on_bt_done)

        def _flip_bt() -> None:
            if self._bt_busy:
                return
            self._bt_busy = True
            target = not self._bt_status.radio_on
            bt_row.set_state(target, "Turning On…" if target else "Turning Off…", "bluetooth")

            def _worker() -> None:
                res = toggle_radio("Bluetooth", target)
                if res.ok:
                    new_st = get_bluetooth_status()
                elif res.status == "unavailable":
                    new_st = BluetoothStatus(radio_on=False, devices=(), adapter_present=False)
                else:
                    new_st = get_bluetooth_status()
                if not sip.isdeleted(self):
                    try:
                        self._bt_updated.emit(new_st, res)
                    except RuntimeError:
                        pass

            threading.Thread(target=_worker, name="WinBar-BT-Toggle", daemon=True).start()

        bt_row.clicked.connect(_flip_bt)

        awake_row = _CCRowButton("coffee", "Keep Awake", "On" if keep_awake else "Off", tokens, active=keep_awake)
        awake_row.setAccessibleName("Toggle Keep Awake")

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
        dnd_row.setAccessibleName("Toggle Do Not Disturb")

        def _flip_dnd() -> None:
            res = on_toggle_dnd()
            if isinstance(res, bool):
                self._dnd_on = res
            dnd_row.set_state(self._dnd_on, "On" if self._dnd_on else "Off", "dnd" if self._dnd_on else "dnd_outline")

        dnd_row.clicked.connect(_flip_dnd)
        dl_dnd.addWidget(dnd_row)
        right_col.addWidget(dnd_card)

        sq_row = QHBoxLayout()
        sq_row.setSpacing(10)
        nl_on = get_night_light_state()
        sq_night = _CCSquareButton(
            "sun",
            "Night\nLight",
            tokens,
            active=bool(nl_on),
            tint_hex="#FF9F0A" if nl_on else None,
        )
        nl_tip = (
            "Night Light is On — click to open Windows settings"
            if nl_on is True
            else ("Night Light is Off — click to open Windows settings" if nl_on is False else "Open Windows Night Light settings")
        )
        sq_night.setToolTip(nl_tip)
        sq_night.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:nightlight")))
        sq_mirror = _CCSquareButton("screen_mirror", "Screen\nMirroring", tokens)
        sq_mirror.setToolTip("Open Windows Projection options (Win+P)")
        sq_mirror.clicked.connect(lambda: (self.close(), launch_snip("projection")))
        sq_row.addWidget(sq_night, 1)
        sq_row.addWidget(sq_mirror, 1)
        right_col.addLayout(sq_row)
        top_row.addLayout(right_col, 11)
        self.body.addLayout(top_row)
        self.body.addWidget(self._radio_msg_lbl)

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
        br_timer = QTimer(self)
        br_timer.setSingleShot(True)
        br_timer.setInterval(45)
        pending_br = [brightness]
        br_timer.timeout.connect(lambda: set_brightness(pending_br[0]))

        def _on_b(v: int) -> None:
            pending_br[0] = v
            on_brightness_changed(v)
            br_timer.start()

        b_slider.valueChanged.connect(_on_b)
        b_row.addWidget(b_slider, 1)
        b_row.addWidget(_circle_action("settings", "Display Settings", lambda: (self.close(), open_windows_settings("ms-settings:display"))))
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

        def _toggle_mute_in_place() -> None:
            new_mute = volume_ctrl.toggle_mute()
            cur_v, _ = volume_ctrl.get_state()
            v_slider.setValue(0 if new_mute else cur_v)
            ic = "volume_mute" if (new_mute or cur_v == 0) else ("volume_low" if cur_v < 35 else ("volume_mid" if cur_v < 70 else "volume_high"))
            v_slider.set_icon(ic)
            on_volume_changed(-1)

        mute_btn = _circle_action("volume_mute", "Mute / Unmute", _toggle_mute_in_place)
        mute_btn.setAccessibleName("Mute or unmute audio")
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
            sp_pm = render_svg_pixmap("music_note", tokens.fg, 20, 2.0)
            sp_badge.setAlignment(Qt.AlignmentFlag.AlignCenter)
            sp_badge.setPixmap(sp_pm)
            sp_badge.setStyleSheet(f"background: {tokens.tile_bg}; border-radius: 10px;")
            ml.addWidget(sp_badge)
            m_title = "Not Playing"
            m_sub = "No media active"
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
            b.setAccessibleName({"transport_play": "Play", "transport_pause": "Pause", "media_next": "Next track"}.get(ic, ic.replace("_", " ")))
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
# Bluetooth Popup (Live Radio Toggle + Paired & Connected Devices)
# ---------------------------------------------------------------------------
class BluetoothPopup(MacPopup):
    _status_ready = pyqtSignal(object)

    def __init__(
        self,
        tokens: MacThemeTokens,
        status: BluetoothStatus | None = None,
        on_status_changed: Callable[[BluetoothStatus], None] | None = None,
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=292, parent=parent, enable_blur=enable_blur)
        self._status = status if status is not None else get_bluetooth_status()
        self._on_status_changed = on_status_changed
        self._status_ready.connect(self._apply_status)

        hdr = QHBoxLayout()
        hdr.setContentsMargins(0, 0, 0, 0)
        hdr.addWidget(_label("Bluetooth", tokens.fg, 13, bold=True))
        hdr.addStretch()
        self._badge = _label("On" if self._status.radio_on else "Off", tokens.fg_muted, 10, bold=True)
        self._badge.setStyleSheet(_chip_style(tokens, accent=bool(self._status.connected_names)))
        hdr.addWidget(self._badge)
        hdr.addSpacing(8)
        self._sw = ToggleSwitch(self._status.radio_on, tokens)
        self._sw.setAccessibleName("Bluetooth radio")
        self._sw.toggled.connect(self._on_toggle_radio)
        hdr.addWidget(self._sw)
        self.body.addLayout(hdr)

        self._devices_box = QVBoxLayout()
        self._devices_box.setSpacing(4)
        self.body.addLayout(self._devices_box)
        self._render_devices()

        self.add_divider()
        more = QPushButton("  Bluetooth Settings…")
        more.setIcon(render_svg_icon("settings", tokens.fg, 14))
        more.setStyleSheet(_action_row_style(tokens))
        more.setCursor(Qt.CursorShape.PointingHandCursor)
        more.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:bluetooth")))
        self.body.addWidget(more)

        # Refresh live status in background on open
        def _refresh_bg() -> None:
            st = get_bluetooth_status()
            if not sip.isdeleted(self):
                try:
                    self._status_ready.emit(st)
                except RuntimeError:
                    pass

        threading.Thread(target=_refresh_bg, name="WinBar-BT-Refresh", daemon=True).start()

    def _on_toggle_radio(self, target: bool) -> None:
        if getattr(self, "_bt_busy", False):
            return
        self._bt_busy = True
        self._badge.setText("Turning On…" if target else "Turning Off…")
        self._badge.setToolTip("")
        self._sw.setEnabled(False)

        def _worker() -> None:
            res = toggle_radio("Bluetooth", target)
            if res.status == "unavailable":
                st = BluetoothStatus(radio_on=False, devices=(), adapter_present=False)
            else:
                st = get_bluetooth_status()
            if not sip.isdeleted(self):
                try:
                    self._status_ready.emit((st, res))
                except RuntimeError:
                    pass

        threading.Thread(target=_worker, name="WinBar-BT-Toggle", daemon=True).start()

    def _apply_status(self, payload: object) -> None:
        if sip.isdeleted(self):
            return
        self._bt_busy = False
        res: RadioResult | None = None
        if isinstance(payload, tuple) and len(payload) == 2:
            st, res = payload
        else:
            st = payload  # type: ignore[assignment]
        self._status = st
        self._sw.setEnabled(st.adapter_present)
        self._sw.setChecked(st.radio_on, animate=True)
        conn = st.connected_names
        if not st.adapter_present:
            self._badge.setText("No adapter")
            self._badge.setStyleSheet(_chip_style(self.tokens, accent=False))
        elif res is not None and not res.ok:
            lbl = "Denied" if res.status == "denied" else ("Off" if not st.radio_on else "On")
            self._badge.setText(lbl)
            self._badge.setToolTip(res.message)
            self._badge.setStyleSheet(_chip_style(self.tokens, accent=False))
        elif not st.radio_on:
            self._badge.setText("Off")
            self._badge.setToolTip("")
            self._badge.setStyleSheet(_chip_style(self.tokens, accent=False))
        elif conn:
            self._badge.setText(f"{len(conn)} Connected")
            self._badge.setToolTip("")
            self._badge.setStyleSheet(_chip_style(self.tokens, accent=True))
        else:
            self._badge.setText("On")
            self._badge.setToolTip("")
            self._badge.setStyleSheet(_chip_style(self.tokens, accent=False))
        if self._on_status_changed is not None:
            self._on_status_changed(st)
        self._render_devices()
        self.smooth_adjust_size(140)

    def _render_devices(self) -> None:
        while self._devices_box.count():
            it = self._devices_box.takeAt(0)
            w = it.widget()
            if w is not None and not sip.isdeleted(w):
                w.hide()
                w.deleteLater()

        t = self.tokens
        if not self._status.radio_on:
            card = GlassCard(t, radius=12)
            cl = QVBoxLayout(card)
            cl.setContentsMargins(14, 14, 14, 14)
            cl.addWidget(_label("Bluetooth is turned off", t.fg_muted, 11), alignment=Qt.AlignmentFlag.AlignCenter)
            self._devices_box.addWidget(card)
            return

        if not self._status.devices:
            card = GlassCard(t, radius=12)
            cl = QVBoxLayout(card)
            cl.setContentsMargins(14, 14, 14, 14)
            cl.addWidget(_label("No paired devices found", t.fg_muted, 11), alignment=Qt.AlignmentFlag.AlignCenter)
            self._devices_box.addWidget(card)
            return

        self._devices_box.addWidget(_label("DEVICES", t.fg_muted, 9, bold=True))
        for dev in self._status.devices[:8]:
            row_btn = QPushButton()
            row_btn.setFixedHeight(42)
            row_btn.setCursor(Qt.CursorShape.PointingHandCursor)
            row_btn.setToolTip("Open Windows Bluetooth Settings to connect or disconnect")
            row_btn.setStyleSheet(_action_row_style(t, radius=10))
            rl = QHBoxLayout(row_btn)
            rl.setContentsMargins(6, 4, 8, 4)
            rl.setSpacing(10)

            badge = IconBadge("bluetooth", t, size=28, active=dev.connected, circular=True)
            badge.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            rl.addWidget(badge)

            col = QVBoxLayout()
            col.setSpacing(0)
            nm = QFontMetrics(QFont()).elidedText(dev.name, Qt.TextElideMode.ElideRight, 165)
            tl = _label(nm, t.fg, 12, bold=dev.connected)
            tl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            sub_txt = "Connected" if dev.connected else "Paired"
            sl = _label(sub_txt, t.accent_blue if dev.connected else t.fg_muted, 10, bold=dev.connected)
            sl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            col.addWidget(tl)
            col.addWidget(sl)
            rl.addLayout(col, 1)

            row_btn.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:bluetooth")))
            self._devices_box.addWidget(row_btn)


# ---------------------------------------------------------------------------
# Wi-Fi Popup
# ---------------------------------------------------------------------------
class WifiPopup(MacPopup):
    _networks_loaded = pyqtSignal(object)
    _connect_done = pyqtSignal(bool, str)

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
            col.addWidget(_label(getattr(status, "detail", "") or "Select a network below", tokens.fg_muted, 10))
        hl.addLayout(col, 1)
        self.body.addWidget(hero)

        if status.local_ip:
            ip_btn = QPushButton(f"  Copy Local IP  ·  {status.local_ip}")
            ip_btn.setIcon(render_svg_icon("clipboard", tokens.fg, 13))
            ip_btn.setStyleSheet(_action_row_style(tokens))
            ip_btn.setCursor(Qt.CursorShape.PointingHandCursor)

            def _copy_ip(_checked: bool = False, val: str = status.local_ip) -> None:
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

            self._scan_running = False
            self._refresh_networks()
        else:
            self._loading = None
            self.body.addLayout(self._net_box)
            self._networks_loaded.connect(self._populate_networks)

        self._status_lbl = _label("", tokens.fg_muted, 10)
        self._status_lbl.setWordWrap(True)
        self._status_lbl.hide()
        self.body.addWidget(self._status_lbl)
        self._connecting = False
        self._connect_done.connect(self._on_connect_done)

        self.add_divider()
        refresh = QPushButton("  Refresh nearby networks")
        refresh.setIcon(render_svg_icon("activity", tokens.fg, 14))
        refresh.setStyleSheet(_action_row_style(tokens))
        refresh.setCursor(Qt.CursorShape.PointingHandCursor)
        refresh.clicked.connect(lambda: self._refresh_networks())
        self.body.addWidget(refresh)
        more = QPushButton("  Network Settings…")
        more.setIcon(render_svg_icon("settings", tokens.fg, 14))
        more.setStyleSheet(_action_row_style(tokens))
        more.setCursor(Qt.CursorShape.PointingHandCursor)
        more.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:network")))
        self.body.addWidget(more)

    def _refresh_networks(self):
        if getattr(self, "_scan_running", False):
            return
        self._scan_running = True
        def worker():
            nets = list_wifi_networks()
            try:
                self._networks_loaded.emit(nets)
            except RuntimeError:
                pass
        threading.Thread(target=worker, name="WinBar-WifiScan", daemon=True).start()

    def _populate_networks(self, nets: list[tuple[str, int]]) -> None:
        if sip.isdeleted(self):
            return
        self._scan_running = False
        while self._net_box.count():
            row = self._net_box.takeAt(0).widget()
            if row is not None:
                row.hide()
                row.deleteLater()
        if self._loading is not None and not sip.isdeleted(self._loading):
            self._loading.hide()
        if self._shimmer is not None and not sip.isdeleted(self._shimmer):
            self._shimmer.hide()
        if not nets:
            self._net_box.addWidget(_label(getattr(nets, "message", "") or "No networks found. Try again after the wireless scan finishes.", self.tokens.fg_muted, 11))
            self.smooth_adjust_size(140)
            return
        self._net_box.addWidget(_label("AVAILABLE NETWORKS", self.tokens.fg_muted, 9, bold=True))
        for ssid, sig in nets[:6]:
            btn = QPushButton(f"  {ssid}   ·   {sig}%")
            icon_name = "wifi_3" if sig >= 65 else ("wifi_2" if sig >= 35 else "wifi_1")
            btn.setIcon(render_svg_icon(icon_name, self.tokens.fg, 14))
            btn.setStyleSheet(_action_row_style(self.tokens))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.clicked.connect(lambda _, s=ssid: self._start_connect(s))
            self._net_box.addWidget(btn)
        self.smooth_adjust_size(140)

    def _start_connect(self, ssid: str) -> None:
        if self._connecting:
            return
        self._connecting = True
        self._status_lbl.setText(f"Connecting to {ssid}…")
        self._status_lbl.show()
        self.smooth_adjust_size(120)

        def _worker() -> None:
            ok, msg = connect_wifi(ssid)
            if not sip.isdeleted(self):
                try:
                    self._connect_done.emit(ok, msg)
                except RuntimeError:
                    pass

        threading.Thread(target=_worker, name="WinBar-WifiConnect", daemon=True).start()

    def _on_connect_done(self, ok: bool, msg: str) -> None:
        if sip.isdeleted(self):
            return
        self._connecting = False
        if ok:
            self.close()
            return
        self._status_lbl.setText(msg)
        self._status_lbl.show()
        self.smooth_adjust_size(120)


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

        out_devs = list_audio_output_devices()
        if out_devs:
            self.body.addWidget(_label("OUTPUT DEVICE", tokens.fg_muted, 9, bold=True))
            for d_name, is_def in out_devs[:4]:
                d_lbl = QPushButton(f"  {d_name}")
                d_lbl.setIcon(render_svg_icon("volume_high" if is_def else "volume_low", tokens.accent_blue if is_def else tokens.fg, 12))
                d_lbl.setCursor(Qt.CursorShape.PointingHandCursor)
                d_lbl.setToolTip("Active output device — click to open Sound settings" if is_def else "Open Windows Sound settings to switch output")
                d_lbl.setStyleSheet(_action_row_style(tokens))
                d_lbl.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:sound")))
                self.body.addWidget(d_lbl)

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
        self.smooth_adjust_size(140)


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
        self.smooth_adjust_size(140)


# ---------------------------------------------------------------------------
# User & Power Popup
# ---------------------------------------------------------------------------
class UserPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        on_open_settings: Callable[[], None],
        enable_blur: bool = False,
        update_tag: str = "",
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
        if update_tag:
            items.insert(0, (f"Update Available ({update_tag})…", "settings", on_open_settings, None))
        for text, icon_name, fn, confirm_msg in items:
            btn = QPushButton(f"  {text}")
            ic_col = tokens.accent_red if "Shut" in text else (tokens.accent_blue if text.startswith("Update Available") else tokens.fg)
            btn.setIcon(render_svg_icon(icon_name, ic_col, 14))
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
