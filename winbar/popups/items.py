"""Next-level Liquid Glass popups for WinBar (100% non-blocking, animated & crash-safe)."""

from __future__ import annotations

import calendar
import datetime
import threading
from typing import Callable

from PyQt6 import sip
from PyQt6.QtCore import QRectF, QSize, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QFontMetrics, QGuiApplication, QLinearGradient, QPainter, QPainterPath, QPen
from PyQt6.QtWidgets import (
    QFrame,
    QGridLayout,
    QHBoxLayout,
    QInputDialog,
    QLabel,
    QLineEdit,
    QMessageBox,
    QPushButton,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from winbar.icons import render_album_art_pixmap, render_avatar_pixmap, render_battery_pixmap, render_svg_icon, render_svg_pixmap
from winbar.popups.base import MacPopup
from winbar.services.native_wifi import WifiConnectResult, connect_wifi_native
from winbar.services.radio_service import (
    DiscoveredBluetoothDevice,
    discover_bluetooth_devices,
    pair_bluetooth_device,
)
from winbar.services.system_info import (
    BatteryStatus,
    BluetoothStatus,
    NetworkStatus,
    RadioResult,
    VK_MEDIA_NEXT_TRACK,
    VK_MEDIA_PREV_TRACK,
    VolumeController,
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
    toggle_night_light,
    toggle_radio,
)
from winbar.theme import MacThemeTokens, RADIUS_CONTROL
from winbar.ui.controls import CapsuleSlider, GlassCard, IconBadge, ShimmerBar, ToggleSwitch
from winbar.ui import styles as ui_styles


def _label(text: str, color: str, size: int = 12, bold: bool = False) -> QLabel:
    from winbar.theme import make_ui_font

    lbl = QLabel(text)
    lbl.setFont(make_ui_font(None, size, QFont.Weight.DemiBold if bold else QFont.Weight.Normal))
    lbl.setStyleSheet(f"color: {color}; background: transparent;")
    return lbl


def _action_row_style(t: MacThemeTokens, radius: int = RADIUS_CONTROL) -> str:
    return ui_styles.row_button_style(t, radius=radius)


def _chip_style(t: MacThemeTokens, accent: bool = False) -> str:
    return ui_styles.chip_style(t, accent=accent)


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
        super().__init__(tokens, width=360, parent=parent, enable_blur=enable_blur)
        self._dnd_on = dnd_on
        self._keep_awake = keep_awake
        self._bt_status = bt_status if bt_status is not None else get_bluetooth_status()
        self.body.setSpacing(10)

        # ---- Helper: Connectivity row inside shared left GlassCard (circle badge + title/sub + chevron) ----
        def _conn_row_style() -> str:
            return (
                f"QPushButton {{ background: transparent; border: none; border-radius: 10px; }}"
                f"QPushButton:hover {{ background: {tokens.pill_hover}; }}"
                f"QPushButton:focus {{ border: 1.5px solid {tokens.focus_ring}; }}"
            )

        def _make_conn_row(icon_name: str, title: str, subtitle: str, active: bool, on_toggle, on_more) -> tuple[QWidget, callable]:
            row = QWidget()
            row.setFixedHeight(72)
            row.setStyleSheet("background: transparent;")
            hl = QHBoxLayout(row)
            hl.setContentsMargins(6, 4, 6, 4)
            hl.setSpacing(0)

            main_btn = QPushButton()
            main_btn.setFixedHeight(64)
            main_btn.setCursor(Qt.CursorShape.PointingHandCursor)
            main_btn.setAccessibleName(f"Toggle {title}")
            main_btn.setAccessibleDescription(f"{title} is {subtitle}.")
            main_btn.setStyleSheet(_conn_row_style())
            ml = QHBoxLayout(main_btn)
            ml.setContentsMargins(6, 0, 4, 0)
            ml.setSpacing(10)

            badge = QLabel()
            badge.setFixedSize(34, 34)
            badge.setAlignment(Qt.AlignmentFlag.AlignCenter)
            badge.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)

            def _apply_badge(is_on: bool, ic_name: str) -> None:
                bg = tokens.accent_blue if is_on else ("rgba(255,255,255,0.12)" if tokens.is_dark else "rgba(0,0,0,0.08)")
                ic_col = "#FFFFFF" if is_on else tokens.fg_muted
                badge.setStyleSheet(f"background: {bg}; border-radius: 17px;")
                badge.setPixmap(render_svg_pixmap(ic_name, ic_col, 16, 2.0))

            _apply_badge(active, icon_name)
            ml.addWidget(badge)

            tcol = QVBoxLayout()
            tcol.setSpacing(1)
            tcol.setContentsMargins(0, 0, 0, 0)
            t_lbl = _label(title, tokens.fg, 13, bold=True)
            t_lbl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            s_lbl = _label("", tokens.fg_muted, 11)
            s_lbl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            s_lbl.setText(QFontMetrics(s_lbl.font()).elidedText(subtitle, Qt.TextElideMode.ElideRight, 76))
            tcol.addStretch()
            tcol.addWidget(t_lbl)
            tcol.addWidget(s_lbl)
            tcol.addStretch()
            ml.addLayout(tcol, 1)
            main_btn.clicked.connect(on_toggle)
            hl.addWidget(main_btn, 1)

            arrow_btn = QPushButton()
            arrow_btn.setFixedSize(26, 48)
            arrow_btn.setIcon(render_svg_icon("chevron_right", tokens.fg_muted, 13))
            arrow_btn.setIconSize(QSize(13, 13))
            arrow_btn.setCursor(Qt.CursorShape.PointingHandCursor)
            arrow_btn.setToolTip(f"Open {title} list")
            arrow_btn.setAccessibleName(f"Open {title} list")
            arrow_btn.setStyleSheet(ui_styles.icon_button_style(tokens, radius=8))
            arrow_btn.clicked.connect(on_more)
            hl.addWidget(arrow_btn)

            def _set_state(is_on: bool, new_sub: str, new_icon: str | None = None) -> None:
                _apply_badge(is_on, new_icon or icon_name)
                s_lbl.setText(QFontMetrics(s_lbl.font()).elidedText(new_sub, Qt.TextElideMode.ElideRight, 76))
                main_btn.setAccessibleDescription(f"{title} is {new_sub}.")

            return row, _set_state

        # ---- Helper: Compact square utility tile (circle icon on top, label underneath) ----
        def _make_util_tile(
            icon_name: str,
            label: str,
            active: bool,
            accent_hex: str,
            active_icon_color: str,
            on_toggle,
        ) -> tuple[QPushButton, callable]:
            btn = QPushButton()
            btn.setFixedSize(74, 70)
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.setAccessibleName(f"Toggle {label}")
            btn.setAccessibleDescription(f"{label} is {'On' if active else 'Off'}.")

            vl = QVBoxLayout(btn)
            vl.setContentsMargins(4, 8, 4, 8)
            vl.setSpacing(5)
            vl.setAlignment(Qt.AlignmentFlag.AlignCenter)

            circle = QLabel()
            circle.setFixedSize(34, 34)
            circle.setAlignment(Qt.AlignmentFlag.AlignCenter)
            circle.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            vl.addWidget(circle, alignment=Qt.AlignmentFlag.AlignHCenter)

            txt = _label(label, tokens.fg if active else tokens.fg_muted, 11, bold=active)
            txt.setAlignment(Qt.AlignmentFlag.AlignCenter)
            txt.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            vl.addWidget(txt)

            def _set_state(is_on: bool, new_sub: str = "", new_icon: str | None = None) -> None:
                bg = tokens.surface_card_elevated if is_on else tokens.surface_card
                bd = tokens.border_strong if is_on else tokens.border_subtle
                btn.setStyleSheet(
                    f"QPushButton {{ background: {bg}; border: 1px solid {bd}; border-radius: 14px; }}"
                    f"QPushButton:hover {{ background: {tokens.tile_bg_hover}; }}"
                    f"QPushButton:focus {{ border: 1.5px solid {tokens.focus_ring}; }}"
                )
                c_bg = accent_hex if is_on else ("rgba(255,255,255,0.10)" if tokens.is_dark else "rgba(0,0,0,0.07)")
                ic_col = active_icon_color if is_on else tokens.fg_muted
                circle.setStyleSheet(f"background: {c_bg}; border-radius: 17px;")
                circle.setPixmap(render_svg_pixmap(new_icon or icon_name, ic_col, 16, 2.0))
                txt.setStyleSheet(f"color: {tokens.fg if is_on else tokens.fg_muted}; background: transparent;")
                tf = txt.font()
                tf.setWeight(QFont.Weight.DemiBold if is_on else QFont.Weight.Medium)
                txt.setFont(tf)
                btn.setAccessibleDescription(f"{label} is {new_sub or ('On' if is_on else 'Off')}.")

            _set_state(active)
            btn.clicked.connect(on_toggle)
            return btn, _set_state

        self._radio_msg_lbl = _label("", tokens.fg_muted, 11)
        self._radio_msg_lbl.setWordWrap(True)
        self._radio_msg_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self._radio_msg_lbl.hide()
        self._radio_msg_timer = QTimer(self)
        self._radio_msg_timer.setSingleShot(True)
        self._radio_msg_timer.setInterval(4000)
        self._radio_msg_timer.timeout.connect(lambda: (self._radio_msg_lbl.hide(), self.adjustSize()) if not sip.isdeleted(self) else None)

        def _show_radio_msg(msg: str) -> None:
            if not msg or sip.isdeleted(self):
                return
            self._radio_msg_lbl.setText(msg)
            self._radio_msg_lbl.show()
            self.adjustSize()
            self._radio_msg_timer.start()

        # Wi-Fi row (body = toggle on/off, › = open Wi-Fi list)
        self._wifi_on = bool(net_status.connected)
        self._wifi_busy = False
        self._bt_busy = False
        wifi_sub = (
            net_status.ssid
            if (net_status.connected and net_status.ssid)
            else ("Ethernet" if net_status.kind == "ethernet" else ("Off" if net_status.kind == "none" else "Disconnected"))
        )

        def _flip_wifi() -> None:
            if self._wifi_busy:
                return
            if net_status.kind == "ethernet":
                self.close()
                open_windows_settings("ms-settings:network-wifi")
                return
            self._wifi_busy = True
            target = not self._wifi_on
            set_wifi_tile(target, "Turning On…" if target else "Turning Off…", "wifi_3" if target else "wifi_off")

            def _worker() -> None:
                res = toggle_radio("WiFi", target)
                if not sip.isdeleted(self):
                    try:
                        self._wifi_updated.emit(res, target)
                    except RuntimeError:
                        pass

            threading.Thread(target=_worker, name="WinBar-WiFi-Toggle", daemon=True).start()

        wifi_row, set_wifi_tile = _make_conn_row(
            "wifi_3" if net_status.connected else "wifi_off",
            "Wi-Fi",
            wifi_sub,
            net_status.connected,
            _flip_wifi,
            on_more=lambda: self._show_subpage(1),
        )

        def _on_wifi_done(result: RadioResult, target: bool) -> None:
            self._wifi_busy = False
            if sip.isdeleted(self):
                return
            if result.ok:
                actual_on = result.state == "on" if result.state in ("on", "off") else target
                self._wifi_on = actual_on
                set_wifi_tile(actual_on, "On" if actual_on else "Off", "wifi_3" if actual_on else "wifi_off")
                self._radio_msg_lbl.hide()
            else:
                if result.state in ("on", "off"):
                    self._wifi_on = result.state == "on"
                label = "No adapter" if result.status == "unavailable" else ("Denied" if result.status == "denied" else wifi_sub)
                set_wifi_tile(self._wifi_on, label, "wifi_3" if self._wifi_on else "wifi_off")
                _show_radio_msg(result.message)

        self._wifi_updated.connect(_on_wifi_done)

        # Bluetooth row (body = toggle on/off, › = open BT devices & pairing)
        bt_conn = self._bt_status.connected_names
        if not self._bt_status.adapter_present:
            bt_sub = "No adapter"
        elif self._bt_status.radio_state == "unknown":
            bt_sub = "Unavailable"
        elif self._bt_status.radio_state == "disabled":
            bt_sub = "Blocked"
        elif not self._bt_status.radio_on:
            bt_sub = "Off"
        elif bt_conn:
            bt_sub = bt_conn[0]
        else:
            bt_sub = "On"

        def _flip_bt() -> None:
            if self._bt_busy:
                return
            self._bt_busy = True
            target = not self._bt_status.radio_on
            set_bt_tile(target, "Turning On…" if target else "Turning Off…", "bluetooth")

            def _worker() -> None:
                res = toggle_radio("Bluetooth", target)
                if res.status == "unavailable":
                    new_st = BluetoothStatus(radio_on=False, devices=(), adapter_present=False)
                else:
                    new_st = get_bluetooth_status()
                if not sip.isdeleted(self):
                    try:
                        self._bt_updated.emit(new_st, res)
                    except RuntimeError:
                        pass

            threading.Thread(target=_worker, name="WinBar-BT-Toggle", daemon=True).start()

        bt_row, set_bt_tile = _make_conn_row(
            "bluetooth",
            "Bluetooth",
            bt_sub,
            self._bt_status.radio_on,
            _flip_bt,
            on_more=lambda: self._show_subpage(2),
        )

        def _on_bt_done(new_st: BluetoothStatus, result: RadioResult | None) -> None:
            self._bt_busy = False
            if sip.isdeleted(self):
                return
            self._bt_status = new_st
            if result is not None and not result.ok:
                label = "No adapter" if result.status == "unavailable" else ("Denied" if result.status == "denied" else ("Off" if not new_st.radio_on else "On"))
                set_bt_tile(new_st.radio_on, label, "bluetooth")
                _show_radio_msg(result.message)
                return
            cn = new_st.connected_names
            sub = "No adapter" if not new_st.adapter_present else ("Off" if not new_st.radio_on else (cn[0] if cn else "On"))
            set_bt_tile(new_st.radio_on, sub, "bluetooth")
            if on_bluetooth_changed is not None:
                on_bluetooth_changed()

        self._bt_updated.connect(_on_bt_done)

        # Left Connectivity GlassCard (Wi-Fi + 1px hairline divider + Bluetooth)
        conn_card = GlassCard(tokens, radius=14)
        conn_card.setFixedHeight(150)
        conn_lay = QVBoxLayout(conn_card)
        conn_lay.setContentsMargins(0, 2, 0, 2)
        conn_lay.setSpacing(0)
        conn_lay.addWidget(wifi_row)
        conn_div = QFrame()
        conn_div.setFixedHeight(1)
        conn_div.setStyleSheet(ui_styles.divider_style(tokens))
        div_wrap = QWidget()
        div_wrap.setStyleSheet("background: transparent;")
        dw_lay = QHBoxLayout(div_wrap)
        dw_lay.setContentsMargins(14, 0, 14, 0)
        dw_lay.addWidget(conn_div)
        conn_lay.addWidget(div_wrap)
        conn_lay.addWidget(bt_row)

        # Right 2×2 Utility Cluster (Focus, Awake, Night, Project)
        def _flip_dnd() -> None:
            res = on_toggle_dnd()
            if isinstance(res, bool):
                self._dnd_on = res
            set_dnd_tile(self._dnd_on, "On" if self._dnd_on else "Off", "dnd" if self._dnd_on else "dnd_outline")

        dnd_tile, set_dnd_tile = _make_util_tile(
            "dnd" if dnd_on else "dnd_outline", "Focus", dnd_on, tokens.accent_purple, "#FFFFFF", _flip_dnd
        )

        def _flip_awake() -> None:
            on_toggle_keep_awake()
            self._keep_awake = not self._keep_awake
            set_awake_tile(self._keep_awake, "On" if self._keep_awake else "Off", "coffee")

        awake_tile, set_awake_tile = _make_util_tile(
            "coffee", "Awake", keep_awake, tokens.accent_blue, "#FFFFFF", _flip_awake
        )

        self._set_wifi_tile = set_wifi_tile
        self._cur_wifi_ssid = net_status.ssid if (net_status.connected and net_status.ssid) else ""

        nl_on = get_night_light_state()

        def _flip_night_light() -> None:
            new_state = toggle_night_light()
            if new_state is None:
                self.close()
                open_windows_settings("ms-settings:nightlight")
                return
            set_night_tile(bool(new_state), "On" if new_state else "Off", "sun")

        night_tile, set_night_tile = _make_util_tile(
            "sun", "Night", bool(nl_on), "#F59E0B", "#1A1000", _flip_night_light
        )
        proj_tile, _ = _make_util_tile(
            "screen_mirror", "Project", False, tokens.accent_blue, "#FFFFFF", lambda: (self.close(), launch_snip("projection"))
        )

        util_grid = QGridLayout()
        util_grid.setContentsMargins(0, 0, 0, 0)
        util_grid.setHorizontalSpacing(10)
        util_grid.setVerticalSpacing(10)
        util_grid.addWidget(dnd_tile, 0, 0)
        util_grid.addWidget(awake_tile, 0, 1)
        util_grid.addWidget(night_tile, 1, 0)
        util_grid.addWidget(proj_tile, 1, 1)

        top_row = QHBoxLayout()
        top_row.setContentsMargins(0, 0, 0, 0)
        top_row.setSpacing(10)
        top_row.addWidget(conn_card, 1)
        top_row.addLayout(util_grid)
        self.body.addLayout(top_row)
        self.body.addWidget(self._radio_msg_lbl)

        def _circle_action(icon_name: str, tip: str, fn) -> QPushButton:
            b = QPushButton()
            b.setIcon(render_svg_icon(icon_name, tokens.fg_muted, 15))
            b.setFixedSize(28, 28)
            b.setToolTip(tip)
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            b.setStyleSheet(ui_styles.icon_button_style(tokens, radius=14, filled=False))
            b.clicked.connect(fn)
            return b

        # Middle Card: Display & Sound Sliders (labeled with live % + flat white pill bars + chevrons)
        sliders_card = GlassCard(tokens, radius=14)
        sl_lay = QVBoxLayout(sliders_card)
        sl_lay.setContentsMargins(14, 12, 10, 12)
        sl_lay.setSpacing(12)

        b_block = QVBoxLayout()
        b_block.setSpacing(6)
        b_hdr = QHBoxLayout()
        b_hdr.setContentsMargins(2, 0, 4, 0)
        b_hdr.addWidget(_label("Display", tokens.fg, 12, bold=True))
        b_hdr.addStretch()
        b_pct = _label(f"{brightness}%", tokens.fg_muted, 11)
        b_hdr.addWidget(b_pct)
        b_block.addLayout(b_hdr)

        b_row = QHBoxLayout()
        b_row.setContentsMargins(0, 0, 0, 0)
        b_row.setSpacing(6)
        b_slider = CapsuleSlider(brightness, 5, 100, tokens, icon_name="brightness", height=28, flat_pill=True)
        br_timer = QTimer(self)
        br_timer.setSingleShot(True)
        br_timer.setInterval(45)
        pending_br = [brightness]
        br_timer.timeout.connect(lambda: set_brightness(pending_br[0]))

        def _on_b(v: int) -> None:
            pending_br[0] = v
            b_pct.setText(f"{v}%")
            on_brightness_changed(v)
            br_timer.start()

        b_slider.valueChanged.connect(_on_b)
        b_row.addWidget(b_slider, 1)
        b_arrow = QPushButton()
        b_arrow.setFixedSize(24, 24)
        b_arrow.setIcon(render_svg_icon("chevron_right", tokens.fg_muted, 13))
        b_arrow.setIconSize(QSize(13, 13))
        b_arrow.setCursor(Qt.CursorShape.PointingHandCursor)
        b_arrow.setToolTip("Display Settings")
        b_arrow.setStyleSheet(ui_styles.icon_button_style(tokens, radius=12))
        b_arrow.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:display")))
        b_row.addWidget(b_arrow)
        b_block.addLayout(b_row)
        sl_lay.addLayout(b_block)

        vol, muted = volume_ctrl.get_state()
        v_block = QVBoxLayout()
        v_block.setSpacing(6)
        v_hdr = QHBoxLayout()
        v_hdr.setContentsMargins(2, 0, 4, 0)
        v_hdr.addWidget(_label("Sound", tokens.fg, 12, bold=True))
        v_hdr.addStretch()
        v_pct = _label(f"{0 if muted else vol}%", tokens.fg_muted, 11)
        v_hdr.addWidget(v_pct)
        v_block.addLayout(v_hdr)

        v_row = QHBoxLayout()
        v_row.setContentsMargins(0, 0, 0, 0)
        v_row.setSpacing(6)
        start_ic = "volume_mute" if (muted or vol == 0) else ("volume_low" if vol < 35 else ("volume_mid" if vol < 70 else "volume_high"))
        v_slider = CapsuleSlider(0 if muted else vol, 0, 100, tokens, icon_name=start_ic, height=28, flat_pill=True, clickable_icon=True)

        def _on_v(v: int) -> None:
            ic = "volume_mute" if v == 0 else ("volume_low" if v < 35 else ("volume_mid" if v < 70 else "volume_high"))
            v_slider.set_icon(ic)
            v_pct.setText(f"{v}%")
            volume_ctrl.set_volume(v)
            on_volume_changed(v)

        def _toggle_mute_in_place() -> None:
            new_mute = volume_ctrl.toggle_mute()
            cur_v, _ = volume_ctrl.get_state()
            shown_v = 0 if new_mute else cur_v
            v_slider.setValue(shown_v)
            ic = "volume_mute" if (new_mute or cur_v == 0) else ("volume_low" if cur_v < 35 else ("volume_mid" if cur_v < 70 else "volume_high"))
            v_slider.set_icon(ic)
            v_pct.setText(f"{shown_v}%")
            on_volume_changed(-1)

        v_slider.valueChanged.connect(_on_v)
        v_slider.icon_clicked.connect(_toggle_mute_in_place)
        v_row.addWidget(v_slider, 1)
        mix_arrow = QPushButton()
        mix_arrow.setFixedSize(24, 24)
        mix_arrow.setIcon(render_svg_icon("chevron_right", tokens.fg_muted, 13))
        mix_arrow.setIconSize(QSize(13, 13))
        mix_arrow.setCursor(Qt.CursorShape.PointingHandCursor)
        mix_arrow.setToolTip("Open Volume Mixer")
        mix_arrow.setAccessibleName("Open Volume Mixer")
        mix_arrow.setStyleSheet(ui_styles.icon_button_style(tokens, radius=12))
        mix_arrow.clicked.connect(lambda: self._show_subpage(3))
        v_row.addWidget(mix_arrow)
        v_block.addLayout(v_row)
        sl_lay.addLayout(v_block)
        self.body.addWidget(sliders_card)

        # Compact Now Playing Card with bottom progress bar
        active_src = local_player if (local_player is not None and local_player.is_active) else media_service
        has_media = active_src is not None and active_src.state.has_session
        mc = GlassCard(tokens, radius=14)
        mc_outer = QVBoxLayout(mc)
        mc_outer.setContentsMargins(12, 10, 12, 10)
        mc_outer.setSpacing(10)
        ml = QHBoxLayout()
        ml.setContentsMargins(0, 0, 0, 0)
        ml.setSpacing(10)

        m_ratio = 0.0
        _music_grad_css = (
            "background: qlineargradient(x1:0, y1:0, x2:1, y2:1, stop:0 #FF6B35, stop:0.5 #FF2D55, stop:1 #A21CAF);"
            " border-radius: 10px;"
        )
        if has_media:
            ms = active_src.state
            art = QLabel()
            art.setFixedSize(42, 42)
            art.setAlignment(Qt.AlignmentFlag.AlignCenter)
            if ms.thumbnail_bytes:
                art.setPixmap(render_album_art_pixmap(ms.thumbnail_bytes, tokens.fg, size=42, radius=10, dpr=2.0))
                art.setStyleSheet("background: transparent;")
            else:
                art.setPixmap(render_svg_pixmap("music_note", "#FFFFFF", 18, 2.0))
                art.setStyleSheet(_music_grad_css)
            ml.addWidget(art)
            m_title = ms.title or "Playing"
            m_sub = ms.artist or ms.app_name or "Media"
            m_playing = ms.is_playing
            if ms.duration and ms.duration > 0:
                m_ratio = max(0.0, min(1.0, float(ms.position) / float(ms.duration)))
        else:
            sp_badge = QLabel()
            sp_badge.setFixedSize(42, 42)
            sp_badge.setAlignment(Qt.AlignmentFlag.AlignCenter)
            sp_badge.setPixmap(render_svg_pixmap("music_note", "#FFFFFF", 18, 2.0))
            sp_badge.setStyleSheet(_music_grad_css)
            ml.addWidget(sp_badge)
            m_title = "Not Playing"
            m_sub = "No media active"
            m_playing = False

        mcol = QVBoxLayout()
        mcol.setSpacing(1)
        m_title_lbl = _label("", tokens.fg, 13, bold=True)
        m_title_lbl.setText(QFontMetrics(m_title_lbl.font()).elidedText(m_title, Qt.TextElideMode.ElideRight, 148))
        m_sub_lbl = _label("", tokens.fg_muted, 11)
        m_sub_lbl.setText(QFontMetrics(m_sub_lbl.font()).elidedText(m_sub, Qt.TextElideMode.ElideRight, 148))
        mcol.addStretch()
        mcol.addWidget(m_title_lbl)
        mcol.addWidget(m_sub_lbl)
        mcol.addStretch()
        ml.addLayout(mcol, 1)

        def _flat_btn(ic: str, fn, circle_bg: bool = False) -> QPushButton:
            b = QPushButton()
            b.setAccessibleName({"transport_play": "Play", "transport_pause": "Pause", "media_prev": "Previous track", "media_next": "Next track"}.get(ic, ic.replace("_", " ")))
            b.setIcon(render_svg_icon(ic, tokens.fg, 14 if circle_bg else 13))
            b.setIconSize(QSize(14 if circle_bg else 13, 14 if circle_bg else 13))
            sz = 32 if circle_bg else 24
            b.setFixedSize(sz, sz)
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            if circle_bg:
                bg = "rgba(255,255,255,0.12)" if tokens.is_dark else "rgba(0,0,0,0.08)"
                hv = "rgba(255,255,255,0.18)" if tokens.is_dark else "rgba(0,0,0,0.13)"
                b.setStyleSheet(
                    f"QPushButton {{ background: {bg}; border: none; border-radius: {sz // 2}px; }}"
                    f"QPushButton:hover {{ background: {hv}; }}"
                    f"QPushButton:focus {{ border: 1.5px solid {tokens.focus_ring}; }}"
                )
            else:
                b.setStyleSheet(ui_styles.icon_button_style(tokens, radius=6))
            b.clicked.connect(fn)
            return b

        def _play_action() -> None:
            if has_media:
                active_src.toggle_play_pause()
            else:
                from winbar.services.media_service import open_spotify
                self.close()
                open_spotify()

        t_row = QHBoxLayout()
        t_row.setSpacing(4)
        t_row.addWidget(_flat_btn("media_prev", lambda: active_src.prev_track() if (has_media and hasattr(active_src, "prev_track")) else send_media_key(VK_MEDIA_PREV_TRACK)))
        t_row.addWidget(_flat_btn("transport_pause" if m_playing else "transport_play", _play_action, circle_bg=True))
        t_row.addWidget(_flat_btn("media_next", lambda: active_src.next_track() if has_media else send_media_key(VK_MEDIA_NEXT_TRACK)))
        ml.addLayout(t_row)
        mc_outer.addLayout(ml)

        # Thin horizontal progress track along bottom of Media card
        class _ThinProgress(QWidget):
            def __init__(self, ratio: float, dark: bool) -> None:
                super().__init__()
                self._ratio = ratio
                self._dark = dark
                self.setFixedHeight(3)
                self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)

            def paintEvent(self, _ev) -> None:  # type: ignore[override]
                p = QPainter(self)
                p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
                r = QRectF(self.rect())
                p.setPen(Qt.PenStyle.NoPen)
                p.setBrush(QColor(255, 255, 255, 34) if self._dark else QColor(0, 0, 0, 26))
                p.drawRoundedRect(r, 1.5, 1.5)
                if self._ratio > 0.0:
                    fw = max(6.0, r.width() * self._ratio)
                    p.setBrush(QColor("#F2F3F7") if self._dark else QColor("#1D1D1F"))
                    p.drawRoundedRect(QRectF(r.left(), r.top(), fw, r.height()), 1.5, 1.5)
                p.end()

        mc_outer.addWidget(_ThinProgress(m_ratio, tokens.is_dark))
        self.body.addWidget(mc)

        # Footer: crisp battery status + Settings gear
        from winbar.services.system_info import get_battery_status

        self.add_divider()
        bat = get_battery_status()
        foot = QHBoxLayout()
        foot.setContentsMargins(2, 0, 2, 0)
        foot.setSpacing(6)
        if bat.has_battery:
            bat_ic = QLabel()
            bat_ic.setStyleSheet("background: transparent;")
            bat_col = "#30D158" if (bat.charging or bat.plugged_in) else tokens.fg
            bat_ic.setPixmap(render_battery_pixmap(bat.percent, bat_col, charging=bat.charging or bat.plugged_in, dpr=2.0))
            foot.addWidget(bat_ic)
            foot.addWidget(_label(f"{bat.percent}%", tokens.fg, 12, bold=True))
            state_txt = "Charging" if bat.charging else ("Plugged in" if bat.plugged_in else "Battery")
            foot.addWidget(_label(f"·  {state_txt}", tokens.fg_muted, 11))
        foot.addStretch()
        foot.addWidget(_circle_action("settings", "WinBar Settings", lambda: (self.close(), on_open_settings())))
        self.body.addLayout(foot)

        # Wrap main content into page 0 of an inline QStackedWidget for flicker-free drill-in views
        self._cc_closed = False
        self._cc_seq = 0
        main_page = QWidget()
        main_page.setStyleSheet("background: transparent;")
        main_lay = QVBoxLayout(main_page)
        main_lay.setContentsMargins(0, 0, 0, 0)
        main_lay.setSpacing(10)
        while self.body.count():
            item = self.body.takeAt(0)
            if item.widget() is not None:
                main_lay.addWidget(item.widget())
            elif item.layout() is not None:
                main_lay.addLayout(item.layout())

        self._cc_stack = QStackedWidget()
        self._cc_stack.setStyleSheet("background: transparent;")
        self._cc_stack.addWidget(main_page)

        # Page 1: Inline Wi-Fi networks
        self._cc_wifi_page, self._cc_wifi_box, self._cc_wifi_status = self._make_subpage(
            "Wi-Fi", "Network Settings…", "ms-settings:network", on_refresh=lambda: self._show_subpage(1)
        )
        self._cc_stack.addWidget(self._cc_wifi_page)

        # Page 2: Inline Bluetooth devices + pairing
        self._cc_bt_page, self._cc_bt_box, self._cc_bt_status_lbl = self._make_subpage(
            "Bluetooth", "Bluetooth Settings…", "ms-settings:bluetooth", on_refresh=lambda: self._show_subpage(2)
        )
        self._cc_stack.addWidget(self._cc_bt_page)

        # Page 3: Inline Volume per-app mixer
        self._cc_mix_page, self._cc_mix_box, self._cc_mix_status = self._make_subpage(
            "Volume Mixer", "Sound Settings…", "ms-settings:sound"
        )
        self._cc_stack.addWidget(self._cc_mix_page)

        self.body.addWidget(self._cc_stack)
        self._cc_wifi_loaded.connect(self._render_cc_wifi)
        self._cc_wifi_connected.connect(self._on_cc_wifi_connected)
        self._cc_bt_loaded.connect(self._render_cc_bt)
        self._cc_bt_paired.connect(self._on_cc_bt_paired)

    _cc_wifi_loaded = pyqtSignal(int, object)
    _cc_wifi_connected = pyqtSignal(int, object)
    _cc_bt_loaded = pyqtSignal(int, object)
    _cc_bt_paired = pyqtSignal(int, object)

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self._cc_closed = True
        super().closeEvent(event)

    def _make_subpage(
        self,
        title: str,
        settings_label: str,
        settings_uri: str,
        on_refresh: Callable[[], None] | None = None,
    ) -> tuple[QWidget, QVBoxLayout, QLabel]:
        t = self.tokens
        page = QWidget()
        page.setStyleSheet("background: transparent;")
        lay = QVBoxLayout(page)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(10)

        hdr = QHBoxLayout()
        hdr.setContentsMargins(0, 0, 0, 0)
        hdr.setSpacing(8)
        back = QPushButton()
        back.setFixedSize(28, 28)
        back.setIcon(render_svg_icon("chevron_left", t.fg, 14))
        back.setIconSize(QSize(14, 14))
        back.setToolTip("Back to Control Center")
        back.setAccessibleName("Back to Control Center")
        back.setCursor(Qt.CursorShape.PointingHandCursor)
        back.setStyleSheet(ui_styles.icon_button_style(t, radius=14, filled=True))
        back.clicked.connect(lambda: (self._cc_stack.setCurrentIndex(0), self.adjustSize()))
        hdr.addWidget(back)
        hdr.addWidget(_label(title, t.fg, 14, bold=True))
        hdr.addStretch()
        if on_refresh is not None:
            ref = QPushButton()
            ref.setFixedSize(28, 28)
            ref.setIcon(render_svg_icon("search", t.fg_muted, 13))
            ref.setIconSize(QSize(13, 13))
            ref.setToolTip(f"Rescan {title}")
            ref.setAccessibleName(f"Rescan {title}")
            ref.setCursor(Qt.CursorShape.PointingHandCursor)
            ref.setStyleSheet(ui_styles.icon_button_style(t, radius=14, filled=False))
            ref.clicked.connect(on_refresh)
            hdr.addWidget(ref)
        lay.addLayout(hdr)

        box = QVBoxLayout()
        box.setContentsMargins(0, 0, 0, 0)
        box.setSpacing(8)
        lay.addLayout(box)

        status = _label("", t.fg_muted, 11)
        status.setWordWrap(True)
        status.setAlignment(Qt.AlignmentFlag.AlignCenter)
        status.hide()
        lay.addWidget(status)
        lay.addStretch()

        more = QPushButton()
        more.setFixedHeight(38)
        more.setCursor(Qt.CursorShape.PointingHandCursor)
        more.setStyleSheet(
            f"QPushButton {{ background: {t.surface_card_elevated}; color: {t.fg};"
            f" border: 1px solid {t.border_subtle}; border-radius: 11px; }}"
            f"QPushButton:hover {{ background: {t.tile_bg_hover}; border: 1px solid {t.border_strong}; }}"
            f"QPushButton:focus {{ border: 1.5px solid {t.focus_ring}; }}"
        )
        ml = QHBoxLayout(more)
        ml.setContentsMargins(12, 0, 12, 0)
        ml.setSpacing(8)
        ic_l = QLabel()
        ic_l.setPixmap(render_svg_pixmap("settings", t.fg_muted, 14, 2.0))
        ic_l.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        ml.addWidget(ic_l)
        txt_l = _label(settings_label, t.fg, 12, bold=True)
        txt_l.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        ml.addWidget(txt_l)
        ml.addStretch()
        ch_l = QLabel()
        ch_l.setPixmap(render_svg_pixmap("chevron_right", t.fg_muted, 13, 2.0))
        ch_l.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        ml.addWidget(ch_l)
        more.clicked.connect(lambda: (self.close(), open_windows_settings(settings_uri)))
        lay.addWidget(more)
        return page, box, status

    def _clear_lay(self, lay: QVBoxLayout) -> None:
        while lay.count():
            it = lay.takeAt(0)
            w = it.widget()
            if w is not None and not sip.isdeleted(w):
                w.hide()
                w.deleteLater()

    def _make_list_row(
        self,
        icon_name: str,
        title: str,
        subtitle: str,
        active: bool,
        badge_accent: bool,
        right_text: str,
        on_click,
    ) -> QPushButton:
        t = self.tokens
        btn = QPushButton()
        btn.setFixedHeight(48)
        btn.setCursor(Qt.CursorShape.PointingHandCursor)
        btn.setStyleSheet(
            f"QPushButton {{ background: transparent; border: none; border-radius: 10px; }}"
            f"QPushButton:hover {{ background: {t.pill_hover}; }}"
            f"QPushButton:focus {{ border: 1.5px solid {t.focus_ring}; }}"
        )
        hl = QHBoxLayout(btn)
        hl.setContentsMargins(10, 6, 12, 6)
        hl.setSpacing(10)

        badge = QLabel()
        badge.setFixedSize(30, 30)
        badge.setAlignment(Qt.AlignmentFlag.AlignCenter)
        badge.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        bg = t.accent_blue if (active or badge_accent) else ("rgba(255,255,255,0.10)" if t.is_dark else "rgba(0,0,0,0.07)")
        ic_col = "#FFFFFF" if (active or badge_accent) else t.fg_muted
        badge.setStyleSheet(f"background: {bg}; border-radius: 15px;")
        badge.setPixmap(render_svg_pixmap(icon_name, ic_col, 15, 2.0))
        hl.addWidget(badge)

        col = QVBoxLayout()
        col.setContentsMargins(0, 0, 0, 0)
        col.setSpacing(1)
        tl = _label("", t.fg, 12, bold=True)
        tl.setText(QFontMetrics(tl.font()).elidedText(title, Qt.TextElideMode.ElideRight, 175))
        tl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        col.addWidget(tl)
        if subtitle:
            sl_col = "#34D399" if subtitle == "Connected" else t.fg_muted
            sl = _label(subtitle, sl_col, 11)
            sl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            col.addWidget(sl)
        hl.addLayout(col, 1)

        if right_text:
            pill = _label(right_text, t.fg if right_text == "Pair" else t.fg_muted, 11, bold=(right_text == "Pair"))
            pill.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            if right_text == "Pair":
                pill.setFixedHeight(24)
                pill.setAlignment(Qt.AlignmentFlag.AlignCenter)
                pill.setStyleSheet(
                    f"color: {t.fg}; background: {t.tile_bg}; border: 1px solid {t.border_subtle};"
                    " border-radius: 12px; padding: 0px 11px;"
                )
            hl.addWidget(pill, alignment=Qt.AlignmentFlag.AlignVCenter)
        btn.clicked.connect(on_click)
        return btn

    def _add_card_divider(self, parent_lay: QVBoxLayout) -> None:
        wrap = QWidget()
        wrap.setStyleSheet("background: transparent;")
        hl = QHBoxLayout(wrap)
        hl.setContentsMargins(50, 0, 12, 0)
        div = QFrame()
        div.setFixedHeight(1)
        div.setStyleSheet(ui_styles.divider_style(self.tokens))
        hl.addWidget(div)
        parent_lay.addWidget(wrap)

    def _show_subpage(self, idx: int) -> None:
        self._cc_stack.setCurrentIndex(idx)
        self._cc_seq += 1
        seq = self._cc_seq
        if idx == 1:
            self._clear_lay(self._cc_wifi_box)
            self._cc_wifi_status.setText("Scanning nearby networks…")
            self._cc_wifi_status.show()

            def _scan_w() -> None:
                nets = list_wifi_networks()
                if not self._cc_closed and not sip.isdeleted(self):
                    try:
                        self._cc_wifi_loaded.emit(seq, nets)
                    except RuntimeError:
                        pass

            threading.Thread(target=_scan_w, name="WinBar-CC-WifiScan", daemon=True).start()
        elif idx == 2:
            self._render_cc_bt_paired()
            self._cc_bt_status_lbl.setText("Searching for nearby pairable devices…")
            self._cc_bt_status_lbl.show()

            def _scan_bt() -> None:
                found = discover_bluetooth_devices(timeout_s=12.0)
                if not self._cc_closed and not sip.isdeleted(self):
                    try:
                        self._cc_bt_loaded.emit(seq, found)
                    except RuntimeError:
                        pass

            threading.Thread(target=_scan_bt, name="WinBar-CC-BTDiscover", daemon=True).start()
        elif idx == 3:
            self._render_cc_mixer()
        self.adjustSize()

    def _render_cc_wifi(self, seq: int, nets: object) -> None:
        if self._cc_closed or sip.isdeleted(self) or seq != self._cc_seq:
            return
        self._clear_lay(self._cc_wifi_box)
        items = list(nets) if isinstance(nets, list) else []
        if not items:
            self._cc_wifi_status.setText("No networks found.")
            self._cc_wifi_status.show()
            self.adjustSize()
            return
        self._cc_wifi_status.hide()

        card = GlassCard(self.tokens, radius=14)
        cl = QVBoxLayout(card)
        cl.setContentsMargins(4, 4, 4, 4)
        cl.setSpacing(0)
        visible = items[:7]
        for idx, (ssid, sig) in enumerate(visible):
            ic = "wifi_3" if sig >= 65 else ("wifi_2" if sig >= 35 else "wifi_1")
            is_cur = bool(self._cur_wifi_ssid and ssid == self._cur_wifi_ssid)
            row = self._make_list_row(
                ic,
                ssid,
                "Connected" if is_cur else "Available",
                active=is_cur,
                badge_accent=False,
                right_text=f"{sig}%",
                on_click=lambda _c=False, s=ssid: self._cc_connect_wifi(s),
            )
            cl.addWidget(row)
            if idx < len(visible) - 1:
                self._add_card_divider(cl)
        self._cc_wifi_box.addWidget(card)
        self.adjustSize()

    def _cc_connect_wifi(self, ssid: str, password: str | None = None) -> None:
        self._cc_seq += 1
        seq = self._cc_seq
        self._cc_wifi_status.setText(f"Connecting to {ssid}…")
        self._cc_wifi_status.show()
        self.adjustSize()

        def _worker() -> None:
            res = connect_wifi_native(ssid, password=password)
            if not self._cc_closed and not sip.isdeleted(self):
                try:
                    self._cc_wifi_connected.emit(seq, res)
                except RuntimeError:
                    pass

        threading.Thread(target=_worker, name="WinBar-CC-WifiConn", daemon=True).start()

    def _show_cc_wifi_password_prompt(self, ssid: str) -> None:
        """Inline password input inside a sleek GlassCard so popup never closes itself."""
        self._clear_lay(self._cc_wifi_box)
        self._cc_wifi_status.hide()

        card = GlassCard(self.tokens, radius=14)
        cl = QVBoxLayout(card)
        cl.setContentsMargins(14, 12, 14, 12)
        cl.setSpacing(10)
        cl.addWidget(_label(f"Password for {ssid}", self.tokens.fg, 13, bold=True))

        pw_inp = QLineEdit()
        pw_inp.setEchoMode(QLineEdit.EchoMode.Password)
        pw_inp.setPlaceholderText("Enter Wi-Fi password…")
        pw_inp.setStyleSheet(ui_styles.input_style(self.tokens, radius=9))
        cl.addWidget(pw_inp)

        hl = QHBoxLayout()
        hl.setContentsMargins(0, 2, 0, 0)
        hl.setSpacing(8)
        cancel_btn = QPushButton("Cancel")
        cancel_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        cancel_btn.setFixedHeight(32)
        cancel_btn.setStyleSheet(ui_styles.chip_style(self.tokens))
        cancel_btn.clicked.connect(lambda: self._show_subpage(1))
        conn_btn = QPushButton("Connect")
        conn_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        conn_btn.setFixedHeight(32)
        conn_btn.setStyleSheet(ui_styles.chip_style(self.tokens, accent=True))

        def _submit() -> None:
            pw = pw_inp.text()
            if pw:
                self._cc_connect_wifi(ssid, password=pw)

        conn_btn.clicked.connect(_submit)
        pw_inp.returnPressed.connect(_submit)
        hl.addWidget(cancel_btn)
        hl.addStretch()
        hl.addWidget(conn_btn)
        cl.addLayout(hl)
        self._cc_wifi_box.addWidget(card)
        self.adjustSize()
        QTimer.singleShot(20, lambda: None if sip.isdeleted(pw_inp) else pw_inp.setFocus())

    def _on_cc_wifi_connected(self, seq: int, res: object) -> None:
        if self._cc_closed or sip.isdeleted(self) or sip.isdeleted(self._cc_wifi_status) or seq != self._cc_seq:
            return
        if isinstance(res, WifiConnectResult):
            if res.status == "needs_password":
                self._show_cc_wifi_password_prompt(res.ssid)
                return
            if res.ok:
                self._cur_wifi_ssid = res.ssid
                self._wifi_on = True
                self._set_wifi_tile(True, res.ssid, "wifi_3")
            self._cc_wifi_status.setText(res.message)
            self._cc_wifi_status.show()
            self.adjustSize()

    def _render_cc_bt_paired(self) -> None:
        self._clear_lay(self._cc_bt_box)
        if not self._bt_status.devices:
            return
        hdr = _label("PAIRED DEVICES", self.tokens.fg_muted, 11, bold=True)
        hdr.setContentsMargins(4, 0, 0, 0)
        self._cc_bt_box.addWidget(hdr)
        card = GlassCard(self.tokens, radius=14)
        cl = QVBoxLayout(card)
        cl.setContentsMargins(4, 4, 4, 4)
        cl.setSpacing(0)
        devs = list(self._bt_status.devices[:5])
        for idx, dev in enumerate(devs):
            row = self._make_list_row(
                "bluetooth",
                dev.name,
                "Connected" if dev.connected else "Paired",
                active=bool(dev.connected),
                badge_accent=False,
                right_text="",
                on_click=lambda: (self.close(), open_windows_settings("ms-settings:bluetooth")),
            )
            cl.addWidget(row)
            if idx < len(devs) - 1:
                self._add_card_divider(cl)
        self._cc_bt_box.addWidget(card)

    def _render_cc_bt(self, seq: int, found: object) -> None:
        if self._cc_closed or sip.isdeleted(self) or seq != self._cc_seq:
            return
        items = list(found) if isinstance(found, list) else []
        if not items:
            self._cc_bt_status_lbl.setText("No new pairable devices found nearby.")
            self.adjustSize()
            return
        self._cc_bt_status_lbl.hide()
        hdr = _label("NEARBY TO PAIR", self.tokens.fg_muted, 11, bold=True)
        hdr.setContentsMargins(4, 4, 0, 0)
        self._cc_bt_box.addWidget(hdr)
        card = GlassCard(self.tokens, radius=14)
        cl = QVBoxLayout(card)
        cl.setContentsMargins(4, 4, 4, 4)
        cl.setSpacing(0)
        devs = items[:4]
        for idx, dev in enumerate(devs):
            row = self._make_list_row(
                "bluetooth",
                dev.name,
                "Available nearby",
                active=False,
                badge_accent=True,
                right_text="Pair",
                on_click=lambda _c=False, d=dev: self._cc_pair_bt(d),
            )
            cl.addWidget(row)
            if idx < len(devs) - 1:
                self._add_card_divider(cl)
        self._cc_bt_box.addWidget(card)
        self.adjustSize()

    def _cc_pair_bt(self, dev: DiscoveredBluetoothDevice) -> None:
        self._cc_seq += 1
        seq = self._cc_seq
        # Keep popup open while Windows displays the pairing PIN/consent dialog.
        self._suspend_dismiss = True
        self._cc_bt_status_lbl.setText(f"Pairing with {dev.name}… Confirm any Windows prompt.")
        self._cc_bt_status_lbl.show()
        self.adjustSize()

        def _worker() -> None:
            res = pair_bluetooth_device(dev.device_id, timeout_s=25.0)
            st = get_bluetooth_status() if res.ok else None
            if not self._cc_closed and not sip.isdeleted(self):
                try:
                    self._cc_bt_paired.emit(seq, (dev.name, res, st))
                except RuntimeError:
                    pass

        threading.Thread(target=_worker, name="WinBar-CC-BTPair", daemon=True).start()

    def _on_cc_bt_paired(self, seq: int, payload: object) -> None:
        self._suspend_dismiss = False
        if self._cc_closed or sip.isdeleted(self) or sip.isdeleted(self._cc_bt_status_lbl) or seq != self._cc_seq:
            return
        name, res, st = payload  # type: ignore[misc]
        if res.ok and st is not None:
            self._bt_status = st
            self._render_cc_bt_paired()
            self._cc_bt_status_lbl.setText(f"Paired with {name}.")
        else:
            self._cc_bt_status_lbl.setText(res.message or f"Could not pair with {name}.")
        self._cc_bt_status_lbl.show()
        self.adjustSize()

    def _render_cc_mixer(self) -> None:
        self._clear_lay(self._cc_mix_box)
        sessions = get_audio_sessions()
        if not sessions:
            self._cc_mix_status.setText("No active audio apps right now.")
            self._cc_mix_status.show()
            return
        self._cc_mix_status.hide()
        for sess in sessions[:5]:
            card = GlassCard(self.tokens, radius=8)
            row = QVBoxLayout(card)
            row.setContentsMargins(10, 6, 10, 7)
            row.setSpacing(4)
            pct = int(round(sess.volume * 100)) if hasattr(sess, "volume") else 100
            nm = getattr(sess, "name", "App")
            pid = getattr(sess, "pid", 0)
            row.addWidget(_label(f"{nm}  ·  {pct}%", self.tokens.fg, 11, bold=True))
            sl = CapsuleSlider(pct, 0, 100, self.tokens, height=18)
            sl.valueChanged.connect(lambda v, p=pid: set_app_session_volume(p, v / 100.0))
            row.addWidget(sl)
            self._cc_mix_box.addWidget(card)


# ---------------------------------------------------------------------------
# Bluetooth Popup (Live Radio Toggle + Paired & Connected Devices)
# ---------------------------------------------------------------------------
class BluetoothPopup(MacPopup):
    _status_ready = pyqtSignal(int, object)
    _discovered_ready = pyqtSignal(int, object)
    _pair_done = pyqtSignal(int, object)

    def __init__(
        self,
        tokens: MacThemeTokens,
        status: BluetoothStatus | None = None,
        on_status_changed: Callable[[BluetoothStatus], None] | None = None,
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=292, parent=parent, enable_blur=enable_blur)
        self._closed = False
        self._req_seq = 0
        self._bt_busy = False
        self._discover_busy = False
        self._pair_busy = False
        self._discovered: list[DiscoveredBluetoothDevice] = []
        # Never block the Qt UI thread waiting on radio status during popup creation.
        self._status = status if status is not None else BluetoothStatus(
            radio_on=False, devices=(), adapter_present=True, radio_state="unknown"
        )
        self._on_status_changed = on_status_changed
        self._status_ready.connect(self._apply_status)
        self._discovered_ready.connect(self._apply_discovered)
        self._pair_done.connect(self._on_pair_done)

        hdr = QHBoxLayout()
        hdr.setContentsMargins(0, 0, 0, 0)
        hdr.addWidget(_label("Bluetooth", tokens.fg, 13, bold=True))
        hdr.addStretch()
        initial_label = (
            "Checking…"
            if status is None
            else (
                "No adapter"
                if not self._status.adapter_present
                else (
                    "Status unavailable"
                    if self._status.radio_state == "unknown"
                    else (
                        "Blocked by Windows"
                        if self._status.radio_state == "disabled"
                        else ("On" if self._status.radio_on else "Off")
                    )
                )
            )
        )
        self._badge = _label(initial_label, tokens.fg_muted, 10, bold=True)
        self._badge.setStyleSheet(_chip_style(tokens, accent=bool(self._status.connected_names)))
        hdr.addWidget(self._badge)
        hdr.addSpacing(8)
        self._sw = ToggleSwitch(self._status.radio_on, tokens)
        self._sw.setAccessibleName("Bluetooth radio")
        self._sw.setAccessibleDescription(f"Bluetooth radio state: {initial_label}.")
        self._sw.toggled.connect(self._on_toggle_radio)
        hdr.addWidget(self._sw)
        self.body.addLayout(hdr)

        self._devices_box = QVBoxLayout()
        self._devices_box.setSpacing(4)
        self.body.addLayout(self._devices_box)
        self._render_devices()

        self._bt_action_lbl = _label("", tokens.fg_muted, 10)
        self._bt_action_lbl.setWordWrap(True)
        self._bt_action_lbl.hide()
        self.body.addWidget(self._bt_action_lbl)

        self._discover_box = QVBoxLayout()
        self._discover_box.setSpacing(3)
        self.body.addLayout(self._discover_box)

        self.add_divider()
        self._discover_btn = QPushButton("  Find & pair nearby device…")
        self._discover_btn.setIcon(render_svg_icon("bluetooth", tokens.fg, 14))
        self._discover_btn.setStyleSheet(_action_row_style(tokens))
        self._discover_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self._discover_btn.clicked.connect(self._start_discover)
        self.body.addWidget(self._discover_btn)

        more = QPushButton("  Bluetooth Settings…")
        more.setIcon(render_svg_icon("settings", tokens.fg, 14))
        more.setStyleSheet(_action_row_style(tokens))
        more.setCursor(Qt.CursorShape.PointingHandCursor)
        more.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:bluetooth")))
        self.body.addWidget(more)

        self._req_seq += 1
        seq = self._req_seq

        def _refresh_bg() -> None:
            st = get_bluetooth_status()
            if not self._closed and not sip.isdeleted(self):
                try:
                    self._status_ready.emit(seq, st)
                except RuntimeError:
                    pass

        threading.Thread(target=_refresh_bg, name="WinBar-BT-Refresh", daemon=True).start()

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self._closed = True
        super().closeEvent(event)

    def _start_discover(self) -> None:
        if self._discover_busy or self._pair_busy:
            return
        self._discover_busy = True
        self._req_seq += 1
        seq = self._req_seq
        self._bt_action_lbl.setText("Searching for nearby Bluetooth devices…")
        self._bt_action_lbl.show()
        self._discover_btn.setEnabled(False)
        self.smooth_adjust_size(120)

        def _worker() -> None:
            found = discover_bluetooth_devices(timeout_s=8.0)
            if not self._closed and not sip.isdeleted(self):
                try:
                    self._discovered_ready.emit(seq, found)
                except RuntimeError:
                    pass

        threading.Thread(target=_worker, name="WinBar-BT-Discover", daemon=True).start()

    def _apply_discovered(self, seq: int, found: object) -> None:
        if self._closed or sip.isdeleted(self) or seq != self._req_seq:
            return
        self._discover_busy = False
        self._discover_btn.setEnabled(True)
        self._discovered = list(found) if isinstance(found, list) else []
        while self._discover_box.count():
            w = self._discover_box.takeAt(0).widget()
            if w is not None and not sip.isdeleted(w):
                w.hide()
                w.deleteLater()
        if not self._discovered:
            self._bt_action_lbl.setText("No new pairable devices found. Put your device in pairing mode and try again.")
            self._bt_action_lbl.show()
            self.smooth_adjust_size(120)
            return
        self._bt_action_lbl.setText(f"Found {len(self._discovered)} device(s). Click to pair:")
        self._bt_action_lbl.show()
        t = self.tokens
        self._discover_box.addWidget(_label("NEARBY DEVICES", t.fg_muted, 9, bold=True))
        for dev in self._discovered[:5]:
            btn = QPushButton(f"  Pair · {dev.name}")
            btn.setIcon(render_svg_icon("bluetooth", t.accent_blue, 13))
            btn.setStyleSheet(_action_row_style(t, radius=9))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.clicked.connect(lambda _c=False, d=dev: self._start_pair(d))
            self._discover_box.addWidget(btn)
        self.smooth_adjust_size(140)

    def _start_pair(self, dev: DiscoveredBluetoothDevice) -> None:
        if self._pair_busy:
            return
        self._pair_busy = True
        self._suspend_dismiss = True
        self._req_seq += 1
        seq = self._req_seq
        self._bt_action_lbl.setText(f"Pairing with {dev.name}… Confirm any Windows prompt.")
        self._bt_action_lbl.show()
        self.smooth_adjust_size(120)

        def _worker() -> None:
            res = pair_bluetooth_device(dev.device_id, timeout_s=25.0)
            st = get_bluetooth_status() if res.ok else None
            if not self._closed and not sip.isdeleted(self):
                try:
                    self._pair_done.emit(seq, (dev.name, res, st))
                except RuntimeError:
                    pass

        threading.Thread(target=_worker, name="WinBar-BT-Pair", daemon=True).start()

    def _on_pair_done(self, seq: int, payload: object) -> None:
        self._suspend_dismiss = False
        if self._closed or sip.isdeleted(self) or seq != self._req_seq:
            return
        self._pair_busy = False
        name, res, st = payload  # type: ignore[misc]
        if res.ok:
            self._bt_action_lbl.setText(f"Paired with {name}.")
            if st is not None:
                self._status = st
                self._render_devices()
                if self._on_status_changed is not None:
                    self._on_status_changed(st)
        else:
            self._bt_action_lbl.setText(res.message or f"Could not pair with {name}.")
        self._bt_action_lbl.show()
        self.smooth_adjust_size(140)

    def _on_toggle_radio(self, target: bool) -> None:
        if self._bt_busy:
            return
        self._bt_busy = True
        self._req_seq += 1
        seq = self._req_seq
        self._badge.setText("Turning On…" if target else "Turning Off…")
        self._badge.setToolTip("")
        self._sw.setEnabled(False)

        def _worker() -> None:
            res = toggle_radio("Bluetooth", target)
            if res.status == "unavailable":
                st = BluetoothStatus(radio_on=False, devices=(), adapter_present=False)
            else:
                st = get_bluetooth_status()
            if not self._closed and not sip.isdeleted(self):
                try:
                    self._status_ready.emit(seq, (st, res))
                except RuntimeError:
                    pass

        threading.Thread(target=_worker, name="WinBar-BT-Toggle", daemon=True).start()

    def _apply_status(self, seq: int, payload: object) -> None:
        if self._closed or sip.isdeleted(self) or seq != self._req_seq:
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
            self._sw.setAccessibleDescription("No Bluetooth adapter is available.")
        elif st.radio_state == "unknown":
            self._badge.setText("Status unavailable")
            self._badge.setToolTip("Windows did not return the Bluetooth radio state.")
            self._badge.setStyleSheet(_chip_style(self.tokens, accent=False))
            self._sw.setAccessibleDescription("Windows did not return the Bluetooth radio state.")
        elif st.radio_state == "disabled":
            self._badge.setText("Blocked by Windows")
            self._badge.setToolTip("Bluetooth is disabled by Windows, hardware, or policy.")
            self._badge.setStyleSheet(_chip_style(self.tokens, accent=False))
            self._sw.setAccessibleDescription("Bluetooth is disabled by Windows, hardware, or policy.")
        elif res is not None and not res.ok:
            lbl = "Denied" if res.status == "denied" else ("Off" if not st.radio_on else "On")
            self._badge.setText(lbl)
            self._badge.setToolTip(res.message)
            self._badge.setStyleSheet(_chip_style(self.tokens, accent=False))
            self._sw.setAccessibleDescription(f"Bluetooth is {lbl}. {res.message}")
        elif not st.radio_on:
            self._badge.setText("Off")
            self._badge.setToolTip("")
            self._badge.setStyleSheet(_chip_style(self.tokens, accent=False))
            self._sw.setAccessibleDescription("Bluetooth radio is off.")
        elif conn:
            self._badge.setText(f"{len(conn)} Connected")
            self._badge.setToolTip("")
            self._badge.setStyleSheet(_chip_style(self.tokens, accent=True))
            self._sw.setAccessibleDescription(f"Bluetooth radio is on. {len(conn)} device(s) connected.")
        else:
            self._badge.setText("On")
            self._badge.setToolTip("")
            self._badge.setStyleSheet(_chip_style(self.tokens, accent=False))
            self._sw.setAccessibleDescription("Bluetooth radio is on.")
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
    _networks_loaded = pyqtSignal(int, object)
    _connect_done = pyqtSignal(int, object)

    def __init__(self, tokens: MacThemeTokens, status: NetworkStatus, enable_blur: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=292, parent=parent, enable_blur=enable_blur)
        self._closed = False
        self._req_seq = 0
        self._scan_running = False
        title = "Ethernet" if status.kind == "ethernet" else "Wi-Fi"
        self.add_header(title, f"{status.signal}%" if status.connected else "Offline")

        hero = GlassCard(tokens, radius=12)
        hl = QHBoxLayout(hero)
        hl.setContentsMargins(10, 9, 10, 9)
        hl.setSpacing(10)
        hl.addWidget(IconBadge("ethernet" if status.kind == "ethernet" else ("wifi_3" if status.connected else "wifi_off"), tokens, size=32, active=status.connected))
        col = QVBoxLayout()
        col.setSpacing(1)
        self._hero_title = _label(
            "Ethernet Connected" if (status.connected and status.kind == "ethernet") else (status.ssid or "Connected" if status.connected else "Not Connected"),
            tokens.fg,
            12,
            bold=True,
        )
        self._hero_sub = _label(
            "Wired gigabit connection"
            if (status.connected and status.kind == "ethernet")
            else (f"Signal {status.signal}% · Secured" if status.connected else (getattr(status, "detail", "") or "Select a network below")),
            tokens.fg_muted,
            10,
        )
        col.addWidget(self._hero_title)
        col.addWidget(self._hero_sub)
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

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self._closed = True
        super().closeEvent(event)

    def _refresh_networks(self):
        if self._scan_running:
            return
        self._scan_running = True
        self._req_seq += 1
        seq = self._req_seq

        def worker():
            nets = list_wifi_networks()
            if not self._closed and not sip.isdeleted(self):
                try:
                    self._networks_loaded.emit(seq, nets)
                except RuntimeError:
                    pass

        threading.Thread(target=worker, name="WinBar-WifiScan", daemon=True).start()

    def _populate_networks(self, seq: int, nets: list[tuple[str, int]]) -> None:
        if self._closed or sip.isdeleted(self) or seq != self._req_seq:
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

    def _start_connect(self, ssid: str, password: str | None = None) -> None:
        if self._connecting:
            return
        self._connecting = True
        self._req_seq += 1
        seq = self._req_seq
        self._status_lbl.setText(f"Connecting to {ssid}…")
        self._status_lbl.show()
        self.smooth_adjust_size(120)

        def _worker() -> None:
            res = connect_wifi_native(ssid, password=password)
            if not self._closed and not sip.isdeleted(self):
                try:
                    self._connect_done.emit(seq, res)
                except RuntimeError:
                    pass

        threading.Thread(target=_worker, name="WinBar-WifiConnect", daemon=True).start()

    def _on_connect_done(self, seq: int, res: object) -> None:
        if self._closed or sip.isdeleted(self) or seq != self._req_seq:
            return
        self._connecting = False
        if isinstance(res, WifiConnectResult):
            if res.ok:
                self._hero_title.setText(res.ssid)
                self._hero_sub.setText("Connected · Verified")
                self._status_lbl.setText(res.message or f"Connected to {res.ssid}.")
                self._status_lbl.show()
                self.smooth_adjust_size(120)
                return
            if res.status == "needs_password":
                self._suspend_dismiss = True
                try:
                    pw, ok = QInputDialog.getText(
                        self,
                        "Connect to Wi-Fi",
                        f"Password for {res.ssid}:",
                        QLineEdit.EchoMode.Password,
                    )
                finally:
                    self._suspend_dismiss = False
                if self._closed or sip.isdeleted(self) or sip.isdeleted(self._status_lbl):
                    return
                if ok and pw:
                    self._start_connect(res.ssid, password=pw)
                    return
                self._status_lbl.setText(f"Cancelled connecting to {res.ssid}.")
                self._status_lbl.show()
                self.smooth_adjust_size(120)
                return
            self._status_lbl.setText(res.message)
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
    """Refined Bento Calendar popover (live clock, inline month/year picker, circular Today badge)."""

    def __init__(self, tokens: MacThemeTokens, enable_blur: bool = False, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=320, parent=parent, enable_blur=enable_blur)
        self._closed = False
        self._today = datetime.date.today()
        self._year = self._today.year
        self._month = self._today.month
        self._selected = self._today
        self._picker_open = False
        self.body.setSpacing(10)

        # ---- Top Live Clock Strip ----
        clock_wrap = QWidget()
        clock_wrap.setFixedHeight(44)
        clock_wrap.setStyleSheet("background: transparent;")
        clock_row = QHBoxLayout(clock_wrap)
        clock_row.setContentsMargins(2, 0, 2, 2)
        clock_row.setSpacing(8)
        clock_col = QVBoxLayout()
        clock_col.setContentsMargins(0, 0, 0, 0)
        clock_col.setSpacing(1)
        self._clock_lbl = _label("", tokens.fg, 18, bold=True)
        self._clock_lbl.setFixedHeight(24)
        self._today_sub_lbl = _label(self._today.strftime("%A, %b %d"), tokens.fg_muted, 11)
        self._today_sub_lbl.setFixedHeight(16)
        clock_col.addWidget(self._clock_lbl)
        clock_col.addWidget(self._today_sub_lbl)
        clock_row.addLayout(clock_col, 1)

        iso_wk = self._today.isocalendar()[1]
        tz_raw = datetime.datetime.now().astimezone().tzname() or ""
        tz_short = "".join(w[0] for w in tz_raw.split() if w)[:4].upper() if len(tz_raw) > 5 else tz_raw.upper()
        badge_txt = f"W{iso_wk} · {tz_short}" if tz_short else f"W{iso_wk}"
        self._wk_badge = _label(badge_txt, tokens.fg_muted, 11)
        self._wk_badge.setStyleSheet(
            f"color: {tokens.fg_muted}; background: {tokens.surface_card};"
            f" border: 1px solid {tokens.border_subtle}; border-radius: 9px; padding: 2px 8px;"
        )
        clock_row.addWidget(self._wk_badge, alignment=Qt.AlignmentFlag.AlignVCenter)
        self.body.addWidget(clock_wrap)

        div = QFrame()
        div.setFixedHeight(1)
        div.setStyleSheet(ui_styles.divider_style(tokens))
        self.body.addWidget(div)

        # ---- Month Navigation Header ----
        hdr = QHBoxLayout()
        hdr.setContentsMargins(0, 0, 0, 0)
        hdr.setSpacing(4)

        self._month_btn = QPushButton()
        self._month_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self._month_btn.setToolTip("Open month/year picker")
        self._month_btn.setStyleSheet(
            f"QPushButton {{ background: transparent; color: {tokens.fg}; border: none; border-radius: 8px;"
            f" padding: 4px 6px; font-size: 14px; font-weight: 600; }}"
            f"QPushButton:hover {{ background: {tokens.pill_hover}; }}"
        )
        self._month_btn.clicked.connect(self._toggle_picker)
        hdr.addWidget(self._month_btn)
        hdr.addStretch()

        def _nav(ic: str, tip: str, fn) -> QPushButton:
            b = QPushButton()
            b.setIcon(render_svg_icon(ic, tokens.fg_muted, 14))
            b.setIconSize(QSize(14, 14))
            b.setFixedSize(28, 28)
            b.setToolTip(tip)
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            b.setStyleSheet(ui_styles.icon_button_style(tokens, radius=8))
            b.clicked.connect(fn)
            return b

        self._today_btn = QPushButton("Today")
        self._today_btn.setFixedHeight(26)
        self._today_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self._today_btn.clicked.connect(self._go_today)
        hdr.addWidget(_nav("chevron_left", "Previous month", lambda: self._shift_month(-1)))
        hdr.addWidget(self._today_btn)
        hdr.addWidget(_nav("chevron_right", "Next month", lambda: self._shift_month(1)))
        self.body.addLayout(hdr)

        # ---- Recessed Bento Grid Card ----
        self._grid_card = GlassCard(tokens, radius=12)
        self._card_lay = QVBoxLayout(self._grid_card)
        self._card_lay.setContentsMargins(10, 10, 10, 10)
        self._card_lay.setSpacing(6)
        self.body.addWidget(self._grid_card)

        # ---- Selected Date Readout + Copy Date Button ----
        sel_row = QHBoxLayout()
        sel_row.setContentsMargins(4, 0, 2, 0)
        sel_row.setSpacing(6)
        self._readout_lbl = _label("", tokens.fg_muted, 11)
        sel_row.addWidget(self._readout_lbl, 1)
        copy_btn = QPushButton()
        copy_btn.setFixedSize(26, 26)
        copy_btn.setIcon(render_svg_icon("clipboard", tokens.fg_muted, 13))
        copy_btn.setIconSize(QSize(13, 13))
        copy_btn.setToolTip("Copy selected date (YYYY-MM-DD)")
        copy_btn.setAccessibleName("Copy selected date")
        copy_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        copy_btn.setStyleSheet(ui_styles.icon_button_style(tokens, radius=6))
        copy_btn.clicked.connect(self._copy_selected_date)
        sel_row.addWidget(copy_btn)
        self.body.addLayout(sel_row)

        # ---- Elevated Footer Button ----
        dt_btn = QPushButton()
        dt_btn.setFixedHeight(38)
        dt_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        dt_btn.setAccessibleName("Date and Time Settings")
        dt_btn.setStyleSheet(
            f"QPushButton {{ background: {tokens.surface_card_elevated}; color: {tokens.fg};"
            f" border: 1px solid {tokens.border_subtle}; border-radius: 10px; }}"
            f"QPushButton:hover {{ background: {tokens.tile_bg_hover}; border: 1px solid {tokens.border_strong}; }}"
            f"QPushButton:focus {{ border: 1.5px solid {tokens.focus_ring}; }}"
        )
        dtl = QHBoxLayout(dt_btn)
        dtl.setContentsMargins(12, 0, 12, 0)
        dtl.setSpacing(8)
        ic_g = QLabel()
        ic_g.setPixmap(render_svg_pixmap("settings", tokens.fg_muted, 14, 2.0))
        ic_g.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        dtl.addWidget(ic_g)
        txt_g = _label("Date & Time Settings", tokens.fg, 12, bold=True)
        txt_g.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        dtl.addWidget(txt_g)
        dtl.addStretch()
        ch_g = QLabel()
        ch_g.setPixmap(render_svg_pixmap("chevron_right", tokens.fg_muted, 13, 2.0))
        ch_g.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        dtl.addWidget(ch_g)
        dt_btn.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:dateandtime")))
        self.body.addWidget(dt_btn)

        # Live 1s clock ticker (stops on close)
        self._copy_reset_timer = QTimer(self)
        self._copy_reset_timer.setSingleShot(True)
        self._copy_reset_timer.setInterval(1800)
        self._copy_reset_timer.timeout.connect(self._update_readout)

        self._clock_timer = QTimer(self)
        self._clock_timer.setInterval(1000)
        self._clock_timer.timeout.connect(self._tick_clock)
        self._tick_clock()
        self._clock_timer.start()

        self._render_body()

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self._closed = True
        self._clock_timer.stop()
        self._copy_reset_timer.stop()
        super().closeEvent(event)

    def _tick_clock(self) -> None:
        if self._closed or sip.isdeleted(self):
            return
        now = datetime.datetime.now()
        self._clock_lbl.setText(now.strftime("%I:%M:%S %p").lstrip("0"))
        if now.date() != self._today:
            self._today = now.date()
            self._today_sub_lbl.setText(self._today.strftime("%A, %b %d"))
            self._render_body()

    def _toggle_picker(self) -> None:
        self._picker_open = not self._picker_open
        self._render_body()

    def _go_today(self) -> None:
        self._year, self._month = self._today.year, self._today.month
        self._selected = self._today
        self._picker_open = False
        self._render_body()

    def _shift_month(self, delta: int) -> None:
        m = self._month + delta
        y = self._year
        if m < 1:
            m, y = 12, y - 1
        elif m > 12:
            m, y = 1, y + 1
        self._year, self._month = y, m
        self._render_body()

    def _select_date(self, dt: datetime.date, is_overflow: bool) -> None:
        self._selected = dt
        if is_overflow:
            self._year, self._month = dt.year, dt.month
        self._render_body()

    def _format_readout(self) -> str:
        sel = self._selected
        diff = (sel - self._today).days
        if diff == 0:
            doy = sel.timetuple().tm_yday
            return f"Today · Day {doy} of {sel.year}"
        if diff == 1:
            return "Tomorrow · In 1 day"
        if diff == -1:
            return "Yesterday · 1 day ago"
        if diff > 1:
            return f"{sel.strftime('%a, %b %d')} · In {diff} days"
        return f"{sel.strftime('%a, %b %d')} · {abs(diff)} days ago"

    def _update_readout(self) -> None:
        if not self._closed and not sip.isdeleted(self._readout_lbl):
            self._readout_lbl.setText(self._format_readout())

    def _copy_selected_date(self) -> None:
        iso = self._selected.isoformat()
        cb = QGuiApplication.clipboard()
        if cb is not None:
            cb.setText(iso)
        self._readout_lbl.setText(f"Copied {iso}")
        self._copy_reset_timer.start()

    def _clear_card_lay(self) -> None:
        while self._card_lay.count():
            it = self._card_lay.takeAt(0)
            w = it.widget()
            if w is not None and not sip.isdeleted(w):
                w.hide()
                w.deleteLater()
            elif it.layout() is not None:
                sub = it.layout()
                while sub.count():
                    si = sub.takeAt(0)
                    sw = si.widget()
                    if sw is not None and not sip.isdeleted(sw):
                        sw.hide()
                        sw.deleteLater()
                sub.deleteLater()

    def _render_body(self) -> None:
        t = self.tokens
        self._clear_card_lay()

        dt = datetime.date(self._year, self._month, 1)
        caret = " ▴" if self._picker_open else " ▾"
        self._month_btn.setText(dt.strftime("%B %Y") + caret)

        away = (self._year != self._today.year) or (self._month != self._today.month)
        if away:
            self._today_btn.setStyleSheet(
                f"QPushButton {{ background: rgba(10, 132, 255, 0.16); color: {t.accent_blue};"
                f" border: 1px solid rgba(10, 132, 255, 0.42); border-radius: 7px;"
                f" padding: 0px 9px; font-size: 11px; font-weight: 600; }}"
                f"QPushButton:hover {{ background: rgba(10, 132, 255, 0.25); }}"
            )
        else:
            self._today_btn.setStyleSheet(
                f"QPushButton {{ background: {t.tile_bg}; color: {t.fg_muted};"
                f" border: 1px solid {t.border_subtle}; border-radius: 7px;"
                f" padding: 0px 9px; font-size: 11px; font-weight: 500; }}"
                f"QPushButton:hover {{ background: {t.tile_bg_hover}; color: {t.fg}; }}"
            )

        if self._picker_open:
            y_row = QHBoxLayout()
            y_row.setContentsMargins(2, 0, 2, 4)
            for ic, d in (("chevron_left", -1), ("chevron_right", 1)):
                if d == 1:
                    y_row.addStretch()
                    y_row.addWidget(_label(str(self._year), t.fg, 13, bold=True))
                    y_row.addStretch()
                yb = QPushButton()
                yb.setFixedSize(26, 26)
                yb.setIcon(render_svg_icon(ic, t.fg_muted, 13))
                yb.setIconSize(QSize(13, 13))
                yb.setCursor(Qt.CursorShape.PointingHandCursor)
                yb.setStyleSheet(ui_styles.icon_button_style(t, radius=7))
                yb.clicked.connect(lambda _c=False, delta=d: (setattr(self, "_year", self._year + delta), self._render_body()))
                y_row.addWidget(yb)
            self._card_lay.addLayout(y_row)

            m_grid = QGridLayout()
            m_grid.setSpacing(6)
            for idx in range(12):
                m_num = idx + 1
                is_cur = m_num == self._month
                mb = QPushButton(calendar.month_abbr[m_num])
                mb.setFixedHeight(32)
                mb.setCursor(Qt.CursorShape.PointingHandCursor)
                if is_cur:
                    mb.setStyleSheet(
                        f"QPushButton {{ background: {t.accent_blue}; color: #FFFFFF; border: none;"
                        f" border-radius: 8px; font-size: 12px; font-weight: 600; }}"
                    )
                else:
                    mb.setStyleSheet(
                        f"QPushButton {{ background: transparent; color: {t.fg}; border: none;"
                        f" border-radius: 8px; font-size: 12px; }}"
                        f"QPushButton:hover {{ background: {t.pill_hover}; }}"
                    )
                mb.clicked.connect(lambda _c=False, mn=m_num: (setattr(self, "_month", mn), setattr(self, "_picker_open", False), self._render_body()))
                m_grid.addWidget(mb, idx // 4, idx % 4)
            self._card_lay.addLayout(m_grid)
        else:
            grid = QGridLayout()
            grid.setContentsMargins(0, 0, 0, 0)
            grid.setHorizontalSpacing(2)
            grid.setVerticalSpacing(2)
            for col, dname in enumerate(("Mo", "Tu", "We", "Th", "Fr", "Sa", "Su")):
                wl = _label(dname, t.fg_muted, 11, bold=False)
                wl.setAlignment(Qt.AlignmentFlag.AlignCenter)
                wl.setFixedHeight(20)
                grid.addWidget(wl, 0, col)

            # Build full 6x7 Monday-first matrix including prev/next month overflow days
            cal_obj = calendar.Calendar(firstweekday=0)
            dates = list(cal_obj.itermonthdates(self._year, self._month))
            while len(dates) < 42:
                dates.append(dates[-1] + datetime.timedelta(days=1))
            dates = dates[:42]

            for i, d_obj in enumerate(dates):
                r, c = divmod(i, 7)
                is_overflow = d_obj.month != self._month
                is_today = d_obj == self._today
                is_sel = d_obj == self._selected
                is_weekend = c >= 5

                db = QPushButton(str(d_obj.day))
                db.setFixedSize(32, 32)
                db.setCursor(Qt.CursorShape.PointingHandCursor)
                if is_today:
                    ring = f" border: 2px solid {'rgba(255,255,255,0.42)' if t.is_dark else 'rgba(0,0,0,0.28)'};" if is_sel else " border: none;"
                    db.setStyleSheet(
                        f"QPushButton {{ background: {t.accent_blue}; color: #FFFFFF;{ring}"
                        f" border-radius: 16px; font-size: 12px; font-weight: 600; }}"
                    )
                elif is_sel:
                    ring_col = "rgba(255,255,255,0.48)" if t.is_dark else "rgba(0,0,0,0.36)"
                    db.setStyleSheet(
                        f"QPushButton {{ background: {t.pill_active}; color: {t.fg};"
                        f" border: 1.5px solid {ring_col}; border-radius: 16px; font-size: 12px; font-weight: 600; }}"
                    )
                else:
                    if is_overflow:
                        fg_c = t.text_disabled
                    elif is_weekend:
                        fg_c = t.fg_muted
                    else:
                        fg_c = t.fg
                    db.setStyleSheet(
                        f"QPushButton {{ background: transparent; color: {fg_c}; border: none;"
                        f" border-radius: 16px; font-size: 12px; font-weight: 500; }}"
                        f"QPushButton:hover {{ background: {t.pill_hover}; color: {t.fg}; }}"
                    )
                db.clicked.connect(lambda _c=False, dd=d_obj, ov=is_overflow: self._select_date(dd, ov))
                grid.addWidget(db, r + 1, c, alignment=Qt.AlignmentFlag.AlignCenter)
            self._card_lay.addLayout(grid)

        self._update_readout()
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
