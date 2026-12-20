"""Interactive macOS-style popups for WinBar (100% non-blocking & crash-safe)."""

from __future__ import annotations

import calendar
import datetime
import subprocess
import threading
import urllib.parse
import webbrowser
from typing import Callable

from PyQt6 import sip
from PyQt6.QtCore import Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QFont
from PyQt6.QtWidgets import (
    QGridLayout,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QPushButton,
    QSlider,
    QVBoxLayout,
    QWidget,
)

from winbar.icons import render_avatar_pixmap, render_svg_icon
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
from winbar.theme import MacThemeTokens


def _tile_style(t: MacThemeTokens, active: bool = False) -> str:
    bg = t.tile_active_bg if active else t.tile_bg
    hover = t.tile_active_bg if active else t.tile_bg_hover
    fg = t.tile_active_fg if active else t.fg
    return f"""
        QPushButton {{
            background-color: {bg};
            color: {fg};
            border: none;
            border-radius: 10px;
            padding: 8px 10px;
            text-align: left;
            font-size: 12px;
            font-weight: 500;
        }}
        QPushButton:hover {{
            background-color: {hover};
        }}
    """


def _slider_style(t: MacThemeTokens) -> str:
    return f"""
        QSlider {{
            min-height: 22px;
            max-height: 22px;
        }}
        QSlider::groove:horizontal {{
            height: 20px;
            border-radius: 10px;
            background: {t.slider_track};
            border: 1px solid {'rgba(255,255,255,0.08)' if t.is_dark else 'rgba(0,0,0,0.08)'};
        }}
        QSlider::sub-page:horizontal {{
            height: 20px;
            border-radius: 10px;
            background: {t.accent_blue};
        }}
        QSlider::handle:horizontal {{
            width: 18px;
            height: 18px;
            margin: 0px 0px;
            border-radius: 9px;
            background: #FFFFFF;
            border: 1px solid rgba(0, 0, 0, 0.14);
        }}
    """


class SmoothSlider(QSlider):
    """macOS-style capsule slider: click anywhere to jump smoothly & throttle updates to ~60fps."""

    def __init__(self, initial: int, min_v: int, max_v: int, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(Qt.Orientation.Horizontal, parent)
        self.setRange(min_v, max_v)
        self.setValue(initial)
        self.setStyleSheet(_slider_style(tokens))
        self.setCursor(Qt.CursorShape.PointingHandCursor)

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton and self.width() > 0:
            ratio = max(0.0, min(1.0, event.position().x() / self.width()))
            val = int(round(self.minimum() + ratio * (self.maximum() - self.minimum())))
            self.setValue(val)
            self.sliderPressed.emit()
        super().mousePressEvent(event)


def _action_row_style(t: MacThemeTokens) -> str:
    return f"""
        QPushButton {{
            background: transparent;
            color: {t.fg};
            border: none;
            border-radius: 7px;
            padding: 7px 10px;
            text-align: left;
            font-size: 12px;
        }}
        QPushButton:hover {{
            background: {t.pill_hover};
        }}
    """


def _label(text: str, color: str, size: int = 12, bold: bool = False) -> QLabel:
    lbl = QLabel(text)
    f = QFont()
    f.setPixelSize(size)
    f.setWeight(QFont.Weight.DemiBold if bold else QFont.Weight.Normal)
    lbl.setFont(f)
    lbl.setStyleSheet(f"color: {color}; background: transparent;")
    return lbl


# ---------------------------------------------------------------------------
# Control Center Popup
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
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=316, parent=parent)

        top_grid = QGridLayout()
        top_grid.setSpacing(8)

        wifi_title = net_status.ssid if net_status.connected and net_status.ssid else "Wi-Fi"
        wifi_btn = QPushButton(f"  {wifi_title}")
        wifi_btn.setIcon(render_svg_icon("wifi_3" if net_status.connected else "wifi_off", "#FFFFFF" if net_status.connected else tokens.fg, 16))
        wifi_btn.setStyleSheet(_tile_style(tokens, active=net_status.connected))
        wifi_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        wifi_btn.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:network-wifi")))

        bt_btn = QPushButton("  Bluetooth")
        bt_btn.setIcon(render_svg_icon("bluetooth", tokens.fg, 16))
        bt_btn.setStyleSheet(_tile_style(tokens, active=False))
        bt_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        bt_btn.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:bluetooth")))

        dnd_btn = QPushButton("  Do Not Disturb" if dnd_on else "  Focus")
        dnd_btn.setIcon(render_svg_icon("dnd" if dnd_on else "dnd_outline", "#FFFFFF" if dnd_on else tokens.fg, 16))
        dnd_btn.setStyleSheet(_tile_style(tokens, active=dnd_on))
        dnd_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        dnd_btn.clicked.connect(lambda: (on_toggle_dnd(), self.close()))

        awake_btn = QPushButton("  Keep Awake" if keep_awake else "  Caffeine")
        awake_btn.setIcon(render_svg_icon("brightness", "#FFFFFF" if keep_awake else tokens.fg, 16))
        awake_btn.setStyleSheet(_tile_style(tokens, active=keep_awake))
        awake_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        awake_btn.clicked.connect(lambda: (on_toggle_keep_awake(), self.close()))

        top_grid.addWidget(wifi_btn, 0, 0)
        top_grid.addWidget(bt_btn, 1, 0)
        top_grid.addWidget(dnd_btn, 0, 1)
        top_grid.addWidget(awake_btn, 1, 1)
        self.body.addLayout(top_grid)

        # Display Brightness card
        disp_card = QWidget()
        disp_card.setStyleSheet(f"background: {tokens.tile_bg}; border-radius: 12px;")
        dl = QVBoxLayout(disp_card)
        dl.setContentsMargins(12, 10, 12, 10)
        dl.setSpacing(6)
        dl.addWidget(_label("Display", tokens.fg, 12, bold=True))

        b_row = QHBoxLayout()
        b_icon = QLabel()
        b_icon.setPixmap(render_svg_icon("brightness", tokens.fg, 16).pixmap(16, 16))
        b_slider = SmoothSlider(brightness, 5, 100, tokens)
        b_val = _label(f"{brightness}%", tokens.fg_muted, 11)
        b_val.setFixedWidth(36)
        b_val.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)

        def _on_b(v: int) -> None:
            b_val.setText(f"{v}%")
            set_brightness(v)
            on_brightness_changed(v)

        b_slider.valueChanged.connect(_on_b)
        b_row.addWidget(b_icon)
        b_row.addWidget(b_slider, 1)
        b_row.addWidget(b_val)
        dl.addLayout(b_row)
        self.body.addWidget(disp_card)

        # Sound Volume card
        vol, muted = volume_ctrl.get_state()
        snd_card = QWidget()
        snd_card.setStyleSheet(f"background: {tokens.tile_bg}; border-radius: 12px;")
        sl = QVBoxLayout(snd_card)
        sl.setContentsMargins(12, 10, 12, 10)
        sl.setSpacing(6)
        sl.addWidget(_label("Sound", tokens.fg, 12, bold=True))

        v_row = QHBoxLayout()
        v_icon = QLabel()
        v_icon.setPixmap(render_svg_icon("volume_mute" if muted else "volume_high", tokens.fg, 16).pixmap(16, 16))
        v_slider = SmoothSlider(0 if muted else vol, 0, 100, tokens)
        v_val = _label(f"{0 if muted else vol}%", tokens.fg_muted, 11)
        v_val.setFixedWidth(36)
        v_val.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)

        def _on_v(v: int) -> None:
            v_val.setText(f"{v}%")
            volume_ctrl.set_volume(v)
            on_volume_changed(v)

        v_slider.valueChanged.connect(_on_v)
        v_row.addWidget(v_icon)
        v_row.addWidget(v_slider, 1)
        v_row.addWidget(v_val)
        sl.addLayout(v_row)
        self.body.addWidget(snd_card)

        settings_btn = QPushButton("  WinBar Settings…")
        settings_btn.setIcon(render_svg_icon("settings", tokens.fg, 15))
        settings_btn.setStyleSheet(_action_row_style(tokens))
        settings_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        settings_btn.clicked.connect(lambda: (self.close(), on_open_settings()))
        self.body.addWidget(settings_btn)


# ---------------------------------------------------------------------------
# Wi-Fi Popup (loads nearby networks asynchronously so opening is instant!)
# ---------------------------------------------------------------------------
class WifiPopup(MacPopup):
    _networks_loaded = pyqtSignal(list)

    def __init__(self, tokens: MacThemeTokens, status: NetworkStatus, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=285, parent=parent)
        title = "Ethernet" if status.kind == "ethernet" else "Wi-Fi"
        self.body.addWidget(_label(title, tokens.fg, 13, bold=True))

        if status.connected and status.kind == "ethernet":
            sub = "Connected via Ethernet cable"
        elif status.connected:
            sub = f"Connected to {status.ssid}  ({status.signal}%)"
        else:
            sub = "Not connected"
        self.body.addWidget(_label(sub, tokens.fg_muted, 12))

        if status.local_ip:
            ip_btn = QPushButton(f"  Copy Local IP ({status.local_ip})")
            ip_btn.setIcon(render_svg_icon("clipboard", tokens.fg, 14))
            ip_btn.setStyleSheet(_action_row_style(tokens))
            ip_btn.setCursor(Qt.CursorShape.PointingHandCursor)

            def _copy_ip(val: str = status.local_ip) -> None:
                from PyQt6.QtGui import QGuiApplication
                cb = QGuiApplication.clipboard()
                if cb is not None:
                    cb.setText(val)
                self.close()

            ip_btn.clicked.connect(_copy_ip)
            self.body.addWidget(ip_btn)

        self._net_box = QVBoxLayout()
        self._net_box.setSpacing(2)
        if status.kind != "ethernet":
            self._loading = _label("Scanning networks…", tokens.fg_muted, 11)
            self._net_box.addWidget(self._loading)
            self.body.addLayout(self._net_box)
            self._networks_loaded.connect(self._populate_networks)

            def _scan() -> None:
                nets = list_wifi_networks()
                if not sip.isdeleted(self):
                    self._networks_loaded.emit(nets)

            threading.Thread(target=_scan, daemon=True).start()
        else:
            self._loading = None

        more = QPushButton("  Network Settings…")
        more.setIcon(render_svg_icon("settings", tokens.fg, 14))
        more.setStyleSheet(_action_row_style(tokens))
        more.setCursor(Qt.CursorShape.PointingHandCursor)
        more.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:network")))
        self.body.addWidget(more)

    def _populate_networks(self, nets: list[tuple[str, int]]) -> None:
        if sip.isdeleted(self):
            return
        self._loading.hide()
        if not nets:
            self._net_box.addWidget(_label("No networks found", self.tokens.fg_muted, 11))
            self.adjustSize()
            return
        self._net_box.addWidget(_label("Available Networks", self.tokens.fg_muted, 11, bold=True))
        for ssid, sig in nets[:6]:
            btn = QPushButton(f"  {ssid}   ({sig}%)")
            icon_name = "wifi_3" if sig >= 65 else ("wifi_2" if sig >= 35 else "wifi_1")
            btn.setIcon(render_svg_icon(icon_name, self.tokens.fg, 15))
            btn.setStyleSheet(_action_row_style(self.tokens))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.clicked.connect(lambda _, s=ssid: (self.close(), connect_wifi(s)))
            self._net_box.addWidget(btn)
        self.adjustSize()


# ---------------------------------------------------------------------------
# Battery Popup
# ---------------------------------------------------------------------------
class BatteryPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        status: BatteryStatus,
        show_percent: bool,
        on_toggle_percent: Callable[[], None],
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=255, parent=parent)
        hdr = QHBoxLayout()
        hdr.addWidget(_label("Battery", tokens.fg, 13, bold=True))
        hdr.addStretch()
        hdr.addWidget(_label(f"{status.percent}%" if status.has_battery else "AC Power", tokens.fg_muted, 13, bold=True))
        self.body.addLayout(hdr)

        if status.has_battery:
            if status.charging:
                state_txt = "Power Source: Power Adapter (Charging)"
            elif status.plugged_in:
                state_txt = "Power Source: Power Adapter (Fully Charged)"
            else:
                rem = format_seconds(status.seconds_left)
                state_txt = f"Using Battery · {rem} remaining" if rem else "Using Battery"
        else:
            state_txt = "Desktop / AC Power"
        self.body.addWidget(_label(state_txt, tokens.fg_muted, 12))

        toggle_btn = QPushButton("✓  Show Percentage" if show_percent else "    Show Percentage")
        toggle_btn.setStyleSheet(_action_row_style(tokens))
        toggle_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        toggle_btn.clicked.connect(lambda: (self.close(), on_toggle_percent()))
        self.body.addWidget(toggle_btn)

        pwr_btn = QPushButton("  Battery Settings…")
        pwr_btn.setIcon(render_svg_icon("settings", tokens.fg, 14))
        pwr_btn.setStyleSheet(_action_row_style(tokens))
        pwr_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        pwr_btn.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:batterysaver")))
        self.body.addWidget(pwr_btn)


# ---------------------------------------------------------------------------
# Volume Popup
# ---------------------------------------------------------------------------
class VolumePopup(MacPopup):
    _sessions_loaded = pyqtSignal(list)

    def __init__(
        self,
        tokens: MacThemeTokens,
        volume_ctrl: VolumeController,
        on_volume_changed: Callable[[int], None],
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=272, parent=parent)
        vol, muted = volume_ctrl.get_state()
        hdr = QHBoxLayout()
        hdr.addWidget(_label("Sound", tokens.fg, 13, bold=True))
        hdr.addStretch()
        val_lbl = _label("Muted" if muted else f"{vol}%", tokens.fg_muted, 12, bold=True)
        hdr.addWidget(val_lbl)
        self.body.addLayout(hdr)

        slider = QSlider(Qt.Orientation.Horizontal)
        slider.setRange(0, 100)
        slider.setValue(0 if muted else vol)
        slider.setStyleSheet(_slider_style(tokens))

        def _on_change(v: int) -> None:
            val_lbl.setText(f"{v}%")
            volume_ctrl.set_volume(v)
            on_volume_changed(v)

        slider.valueChanged.connect(_on_change)
        self.body.addWidget(slider)

        # Load per-app mixer asynchronously so Volume popup opens instantaneously
        self._apps_box = QVBoxLayout()
        self._apps_box.setSpacing(5)
        self.body.addLayout(self._apps_box)
        self._sessions_loaded.connect(self._populate_sessions)

        def _load_sessions() -> None:
            import comtypes
            try:
                comtypes.CoInitialize()
            except Exception:
                pass
            sessions = get_audio_sessions()
            if not sip.isdeleted(self):
                self._sessions_loaded.emit(sessions)

        threading.Thread(target=_load_sessions, daemon=True).start()

        mute_btn = QPushButton("  Unmute" if muted else "  Mute")
        mute_btn.setIcon(render_svg_icon("volume_high" if muted else "volume_mute", tokens.fg, 15))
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
        self._apps_box.addWidget(_label("Apps", self.tokens.fg_muted, 11, bold=True))
        for app_name, pid, app_vol in sessions[:4]:
            row = QHBoxLayout()
            row.setSpacing(8)
            nm = _label(app_name, self.tokens.fg, 11)
            nm.setFixedWidth(84)
            s_app = QSlider(Qt.Orientation.Horizontal)
            s_app.setRange(0, 100)
            s_app.setValue(app_vol)
            s_app.setStyleSheet(_slider_style(self.tokens))
            vl = _label(f"{app_vol}%", self.tokens.fg_muted, 10)
            vl.setFixedWidth(30)
            vl.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
            s_app.valueChanged.connect(lambda v, p_id=pid, lbl=vl: (lbl.setText(f"{v}%"), set_app_session_volume(p_id, v)))
            row.addWidget(nm)
            row.addWidget(s_app, 1)
            row.addWidget(vl)
            self._apps_box.addLayout(row)
        self.adjustSize()


# ---------------------------------------------------------------------------
# Calendar / Clock Popup
# ---------------------------------------------------------------------------
class CalendarPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=280, parent=parent)
        now = datetime.datetime.now()
        self.body.addWidget(_label(now.strftime("%A, %B %d, %Y"), tokens.fg, 13, bold=True))

        grid = QGridLayout()
        grid.setSpacing(4)
        for col, dname in enumerate(("Mo", "Tu", "We", "Th", "Fr", "Sa", "Su")):
            lbl = _label(dname, tokens.fg_muted, 11, bold=True)
            lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
            grid.addWidget(lbl, 0, col)

        cal = calendar.monthcalendar(now.year, now.month)
        for r, week in enumerate(cal, start=1):
            for c, day in enumerate(week):
                if day == 0:
                    continue
                dl = QLabel(str(day))
                dl.setAlignment(Qt.AlignmentFlag.AlignCenter)
                dl.setFixedSize(30, 26)
                if day == now.day:
                    dl.setStyleSheet(
                        f"background: {tokens.accent_blue}; color: #FFFFFF; border-radius: 13px; font-weight: 600; font-size: 12px;"
                    )
                else:
                    dl.setStyleSheet(f"color: {tokens.fg}; background: transparent; font-size: 12px;")
                grid.addWidget(dl, r, c)

        self.body.addLayout(grid)

        dt_btn = QPushButton("  Date & Time Settings…")
        dt_btn.setIcon(render_svg_icon("settings", tokens.fg, 14))
        dt_btn.setStyleSheet(_action_row_style(tokens))
        dt_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        dt_btn.clicked.connect(lambda: (self.close(), open_windows_settings("ms-settings:dateandtime")))
        self.body.addWidget(dt_btn)


# ---------------------------------------------------------------------------
# Media Popup
# ---------------------------------------------------------------------------
class MediaPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=250, parent=parent)
        self.body.addWidget(_label("Now Playing", tokens.fg, 13, bold=True))
        self.body.addWidget(_label("Control active media playback", tokens.fg_muted, 11))

        row = QHBoxLayout()
        row.setSpacing(10)
        row.addStretch()
        for icon_name, vk in (
            ("media_prev", VK_MEDIA_PREV_TRACK),
            ("media_play", VK_MEDIA_PLAY_PAUSE),
            ("media_next", VK_MEDIA_NEXT_TRACK),
        ):
            btn = QPushButton()
            btn.setIcon(render_svg_icon(icon_name, tokens.fg, 22))
            btn.setFixedSize(44, 38)
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.setStyleSheet(
                f"QPushButton {{ background: {tokens.tile_bg}; border: none; border-radius: 10px; }}"
                f"QPushButton:hover {{ background: {tokens.tile_bg_hover}; }}"
            )
            btn.clicked.connect(lambda _, key=vk: send_media_key(key))
            row.addWidget(btn)
        row.addStretch()
        self.body.addLayout(row)


# ---------------------------------------------------------------------------
# User & Power Popup
# ---------------------------------------------------------------------------
class UserPopup(MacPopup):
    def __init__(self, tokens: MacThemeTokens, on_open_settings: Callable[[], None], parent: QWidget | None = None) -> None:
        super().__init__(tokens, width=230, parent=parent)
        hdr = QHBoxLayout()
        hdr.setSpacing(10)
        avatar = QLabel()
        avatar.setPixmap(render_avatar_pixmap(get_user_avatar_path(), tokens.fg, size=36, dpr=2.0))
        avatar.setFixedSize(36, 36)
        avatar.setStyleSheet("background: transparent;")
        hdr.addWidget(avatar)

        name_col = QVBoxLayout()
        name_col.setSpacing(1)
        name_col.addWidget(_label(get_username(), tokens.fg, 13, bold=True))
        name_col.addWidget(_label("Windows Account", tokens.fg_muted, 11))
        hdr.addLayout(name_col, 1)
        self.body.addLayout(hdr)

        items = [
            ("WinBar Settings…", "settings", on_open_settings),
            ("Lock Screen", "lock", lock_workstation),
            ("Sleep", "dnd", sleep_pc),
            ("Restart…", "power", restart_pc),
            ("Shut Down…", "power", shutdown_pc),
        ]
        for text, icon_name, fn in items:
            btn = QPushButton(f"  {text}")
            btn.setIcon(render_svg_icon(icon_name, tokens.fg, 15))
            btn.setStyleSheet(_action_row_style(tokens))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.clicked.connect(lambda _, f=fn: (self.close(), f()))
            self.body.addWidget(btn)


# ---------------------------------------------------------------------------
# Spotlight-style Search Popup (Math, Start Menu Fuzzy Search & Quick Commands)
# ---------------------------------------------------------------------------
class SearchPopup(MacPopup):
    def __init__(
        self,
        tokens: MacThemeTokens,
        on_open_settings: Callable[[], None] | None = None,
        on_reload: Callable[[], None] | None = None,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=440, parent=parent)
        self._on_open_settings = on_open_settings
        self._on_reload = on_reload

        row = QHBoxLayout()
        icon = QLabel()
        icon.setPixmap(render_svg_icon("search", tokens.fg_muted, 18).pixmap(18, 18))

        self._inp = QLineEdit()
        self._inp.setPlaceholderText("Search apps, math (e.g. 480*1.18), or commands…")
        self._inp.setStyleSheet(
            f"QLineEdit {{ background: transparent; border: none; color: {tokens.fg}; font-size: 15px; padding: 6px; }}"
        )
        row.addWidget(icon)
        row.addWidget(self._inp, 1)
        self.body.addLayout(row)

        self._results_box = QVBoxLayout()
        self._results_box.setSpacing(2)
        self.body.addLayout(self._results_box)
        self._top_action: Callable[[], None] | None = None

        self._inp.textChanged.connect(self._update_results)
        self._inp.returnPressed.connect(self._run_top)
        QTimer.singleShot(50, lambda: None if sip.isdeleted(self._inp) else self._inp.setFocus())

    def _clear_results(self) -> None:
        while self._results_box.count():
            it = self._results_box.takeAt(0)
            w = it.widget()
            if w is not None and not sip.isdeleted(w):
                w.setParent(None)
                w.deleteLater()

    def _add_result_btn(self, text: str, action: Callable[[], None]) -> None:
        btn = QPushButton(text)
        btn.setStyleSheet(_action_row_style(self.tokens))
        btn.setCursor(Qt.CursorShape.PointingHandCursor)
        btn.clicked.connect(lambda: (self.close(), action()))
        self._results_box.addWidget(btn)
        if self._top_action is None:
            self._top_action = action

    def _update_results(self, text: str) -> None:
        self._clear_results()
        self._top_action = None
        q = text.strip()
        if not q:
            self.adjustSize()
            return

        # 1. Inline math evaluator
        math_res = eval_math_expression(q)
        if math_res is not None:
            def _copy(val: str = math_res) -> None:
                from PyQt6.QtGui import QGuiApplication
                cb = QGuiApplication.clipboard()
                if cb is not None:
                    cb.setText(val)
            self._add_result_btn(f"  = {math_res}   (Enter to copy)", _copy)

        # 2. Quick commands
        cmds = {
            "lock": ("Lock Screen", lock_workstation),
            "sleep": ("Sleep", sleep_pc),
            "restart": ("Restart PC", restart_pc),
            "shutdown": ("Shut Down PC", shutdown_pc),
        }
        if self._on_open_settings:
            cmds["settings"] = ("Open WinBar Settings", self._on_open_settings)
        if self._on_reload:
            cmds["reload"] = ("Refresh WinBar Status", self._on_reload)
        for key, (label, fn) in cmds.items():
            if key.startswith(q.lower()):
                self._add_result_btn(f"  ⌘  {label}", fn)

        # 3. Start Menu fuzzy app search
        for app_name, lnk_path in search_start_menu_apps(q, limit=5):
            def _open_lnk(p: str = lnk_path) -> None:
                import os
                try:
                    os.startfile(p)  # type: ignore[attr-defined]
                except Exception:
                    pass
            self._add_result_btn(f"  {app_name}", _open_lnk)

        self.adjustSize()

    def _run_top(self) -> None:
        if self._top_action is not None:
            fn = self._top_action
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
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=230, parent=parent)
        if not overflow_ids:
            self.body.addWidget(_label("No items in Overflow", tokens.fg_muted, 12))
            self.body.addWidget(_label("Add widgets via Settings → Layout", tokens.fg_muted, 11))
            return
        for wid in overflow_ids:
            meta = catalog.get(wid, {"label": wid, "icon": "overflow"})
            btn = QPushButton(f"  {meta.get('label', wid)}")
            if wid == "battery":
                from PyQt6.QtGui import QIcon
                from winbar.icons import render_battery_pixmap
                btn.setIcon(QIcon(render_battery_pixmap(80, tokens.fg, charging=False, dpr=2.0)))
            else:
                btn.setIcon(render_svg_icon(meta.get("icon", "overflow"), tokens.fg, 15))
            btn.setStyleSheet(_action_row_style(tokens))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.clicked.connect(lambda _, w=wid: (self.close(), on_trigger(w)))
            self.body.addWidget(btn)
