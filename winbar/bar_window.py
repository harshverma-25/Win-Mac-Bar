"""Main frameless macOS-style top menu bar — Docked, Floating, & Islands with micro-animations."""

from __future__ import annotations

import ctypes
import datetime
import os
import subprocess
import sys
from ctypes import wintypes
from typing import Any, Callable

from PyQt6 import sip
from PyQt6.QtCore import (
    QEasingCurve,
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
    QBrush,
    QColor,
    QFont,
    QGuiApplication,
    QPainter,
    QPainterPath,
    QPen,
    QPixmap,
)
from PyQt6.QtWidgets import (
    QApplication,
    QHBoxLayout,
    QLabel,
    QMenu,
    QSystemTrayIcon,
    QWidget,
)

from winbar.appbar import (
    AppBarController,
    apply_acrylic_blur,
    is_foreground_fullscreen,
    make_tool_window,
    set_window_rounded_region,
)
from winbar.config import CONFIG_DIR, ConfigManager, WIDGET_CATALOG
from winbar.icons import (
    render_avatar_pixmap,
    render_battery_pixmap,
    render_language_badge,
    render_svg_icon,
    render_svg_pixmap,
)
from winbar.popups.items import (
    BatteryPopup,
    CalendarPopup,
    ControlCenterPopup,
    MediaPopup,
    OverflowPopup,
    SearchPopup,
    UserPopup,
    VolumePopup,
    WifiPopup,
)
from winbar.services.system_info import (
    BatteryStatus,
    NetworkStatus,
    VolumeController,
    cycle_input_language,
    get_active_app_name,
    get_battery_status,
    get_brightness,
    get_input_language,
    get_network_status,
    get_privacy_indicators,
    get_system_stats_text,
    get_user_avatar_path,
    open_windows_settings,
    set_keep_awake,
)
from winbar.theme import (
    DARK_TOKENS,
    LIGHT_TOKENS,
    MacThemeTokens,
    RADIUS_PILL,
    ThemeWatcher,
    get_vibrancy_noise_tile,
    make_bar_font,
    resolve_ui_font_family,
)

# Register Windows TaskbarCreated message so Explorer restarts restore AppBar + blur
_user32 = ctypes.windll.user32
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
MOD_NOREPEAT = 0x4000
VK_SPACE = 0x20


class _AsyncPollTask(QRunnable):
    """QThreadPool task for non-blocking Wi-Fi & brightness polling."""

    def __init__(self, on_done: Callable[[NetworkStatus, int | None], None]) -> None:
        super().__init__()
        self._on_done = on_done

    def run(self) -> None:
        net = get_network_status()
        br = get_brightness()
        self._on_done(net, br)


class BarItem(QWidget):
    """Menu bar item with smooth ~100ms hover fade-in and subtle 0.92 press feedback."""

    clicked = pyqtSignal(object)
    hovered_signal = pyqtSignal(object)

    def __init__(self, widget_id: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.widget_id = widget_id
        self._hovered = False
        self._pressed = False
        self._active = False
        self._hover_alpha = 0.0
        self._tokens: MacThemeTokens | None = None
        self._on_wheel: Callable[[int], None] | None = None

        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.setCursor(Qt.CursorShape.PointingHandCursor)

        self._hover_anim = QPropertyAnimation(self, b"hoverAlpha", self)
        self._hover_anim.setDuration(105)
        self._hover_anim.setEasingCurve(QEasingCurve.Type.OutCubic)

        self._layout = QHBoxLayout(self)
        self._layout.setContentsMargins(8, 0, 8, 0)
        self._layout.setSpacing(5)

        self.icon_label = QLabel()
        self.icon_label.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.icon_label.setStyleSheet("background: transparent;")

        self.text_label = QLabel()
        self.text_label.setAlignment(Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft)
        self.text_label.setStyleSheet("background: transparent;")
        self.text_label.hide()

        self._layout.addWidget(self.icon_label)
        self._layout.addWidget(self.text_label)
        if widget_id == "battery":
            self._layout.setDirection(QHBoxLayout.Direction.RightToLeft)

    def get_hover_alpha(self) -> float:
        return self._hover_alpha

    def set_hover_alpha(self, val: float) -> None:
        self._hover_alpha = max(0.0, min(1.0, val))
        self.update()

    hoverAlpha = pyqtProperty(float, get_hover_alpha, set_hover_alpha)

    def _animate_hover(self) -> None:
        target = 1.0 if (self._active or self._hovered) else 0.0
        self._hover_anim.stop()
        self._hover_anim.setStartValue(self._hover_alpha)
        self._hover_anim.setEndValue(target)
        self._hover_anim.start()

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        if self._tokens is tokens:
            return
        self._tokens = tokens
        self.text_label.setStyleSheet(f"color: {tokens.fg}; background: transparent;")
        self.update()

    def set_active(self, active: bool) -> None:
        if self._active != active:
            self._active = active
            self._animate_hover()

    def set_pixmap(self, pm: QPixmap) -> None:
        self.icon_label.setPixmap(pm)
        if not self.icon_label.isVisible():
            self.icon_label.show()

    def hide_icon(self) -> None:
        if self.icon_label.isVisible():
            self.icon_label.hide()

    def set_text(self, text: str) -> None:
        if text:
            if self.text_label.text() != text:
                self.text_label.setText(text)
            if not self.text_label.isVisible():
                self.text_label.show()
        else:
            if self.text_label.isVisible():
                self.text_label.hide()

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
        self._layout.setContentsMargins(8, 0, 8, 0)
        self._animate_hover()
        super().leaveEvent(event)

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton:
            self._pressed = True
            # Subtle physical press-down feedback
            self._layout.setContentsMargins(8, 1, 8, 0)
            self.update()
            self.clicked.emit(self)
        super().mousePressEvent(event)

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        if self._pressed:
            self._pressed = False
            self._layout.setContentsMargins(8, 0, 8, 0)
            self.update()
        super().mouseReleaseEvent(event)

    def wheelEvent(self, event) -> None:  # type: ignore[override]
        if self._on_wheel is not None:
            self._on_wheel(event.angleDelta().y())
            event.accept()
            return
        super().wheelEvent(event)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        if self._hover_alpha > 0.01 and self._tokens is not None:
            p = QPainter(self)
            p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
            max_a = (58 if self._active else 32) if self._tokens.is_dark else (38 if self._active else 20)
            alpha = int(round(max_a * self._hover_alpha))
            fill = QColor(255, 255, 255, alpha) if self._tokens.is_dark else QColor(0, 0, 0, alpha)
            inset = 2.0 if self._pressed else 0.0
            rect = QRectF(self.rect()).adjusted(1 + inset, 3 + inset * 0.4, -1 - inset, -3 - inset * 0.4)
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(fill)
            p.drawRoundedRect(rect, RADIUS_PILL, RADIUS_PILL)
            p.end()
        super().paintEvent(event)


class WinBarWindow(QWidget):
    """Main top-edge macOS menu bar supporting Docked, Floating, & Islands styles."""

    _async_state_ready = pyqtSignal(object, object)

    def __init__(self, config: ConfigManager) -> None:
        super().__init__()
        self.config = config
        self.theme_watcher = ThemeWatcher(str(config.get("accent_color", "system")), self)
        self.tokens = self.theme_watcher.tokens
        self.volume_ctrl = VolumeController()
        self._pool = QThreadPool.globalInstance()

        # Cached system states
        self._battery = BatteryStatus()
        self._network = NetworkStatus()
        self._volume = 50
        self._muted = False
        self._brightness = 75
        self._dnd_on = False
        self._keep_awake = False
        self._mic_active = False
        self._cam_active = False
        self._lang = "A"
        self._active_app = "Desktop"
        self._sys_stats = ""
        self._hidden_by_fullscreen = False
        self._poll_in_flight = False
        self._tick_count = 0
        self._hotkey_registered = False
        self._fs_anim: QPropertyAnimation | None = None

        # Safe references
        self._active_popup: QWidget | None = None
        self._active_popup_wid: str | None = None
        self._settings_win: QWidget | None = None
        self._appbar: AppBarController | None = None
        self._items: dict[str, BarItem] = {}
        self._render_cache: dict[str, Any] = {}
        self._tray: QSystemTrayIcon | None = None

        self.setWindowFlags(
            Qt.WindowType.FramelessWindowHint
            | Qt.WindowType.WindowStaysOnTopHint
            | Qt.WindowType.Tool
        )
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.setAttribute(Qt.WidgetAttribute.WA_NoSystemBackground, True)

        self._font_family = resolve_ui_font_family(str(config.get("font_family", "SF Pro Text")))
        self._bar_font = make_bar_font(self._font_family, int(config.get("font_size", 13)))
        self._bar_font_bold = make_bar_font(
            self._font_family, int(config.get("font_size", 13)), QFont.Weight.DemiBold
        )
        self._stats_font = make_bar_font(
            self._font_family, max(11, int(config.get("font_size", 13)) - 1), QFont.Weight.Medium
        )

        root = QHBoxLayout(self)
        root.setContentsMargins(10, 0, 10, 0)
        root.setSpacing(0)

        self.left_island = QWidget(self)
        self.left_island.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.left_box = QHBoxLayout(self.left_island)
        self.left_box.setContentsMargins(4, 0, 4, 0)

        self.right_island = QWidget(self)
        self.right_island.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.right_box = QHBoxLayout(self.right_island)
        self.right_box.setContentsMargins(4, 0, 4, 0)

        root.addWidget(self.left_island)
        root.addStretch(1)
        root.addWidget(self.right_island)

        self.theme_watcher.theme_changed.connect(self._on_theme_changed)
        self.config.changed.connect(self._on_config_changed)
        self._async_state_ready.connect(self._apply_async_state)

        # Monitor hot-plug & DPI changes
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

        # Single coalesced scheduler (500ms base tick) instead of 6 separate timers
        self._scheduler = QTimer(self)
        self._scheduler.setInterval(500)
        self._scheduler.timeout.connect(self._on_tick)
        self._scheduler.start()

    def _on_tick(self) -> None:
        self._tick_count += 1
        t = self._tick_count

        # Every 500ms: active app name
        self._update_active_app()
        # Every 1s: clock & fullscreen check
        if t % 2 == 0:
            self._update_clock()
            self._check_fullscreen()
        # Every 2s: fast local sensors (battery, volume, lang, stats)
        if t % 4 == 0:
            self._poll_fast()
        # Every 3s: optional smart adaptive contrast
        if t % 6 == 0:
            self._check_adaptive_contrast()
        # Every 6s: async Wi-Fi & brightness
        if t % 12 == 0:
            self._poll_slow_async()

    def _setup_tray_icon(self) -> None:
        if not QSystemTrayIcon.isSystemTrayAvailable():
            return
        tray = QSystemTrayIcon(self)
        tray.setIcon(render_svg_icon("control_center", "#FFFFFF" if self.tokens.is_dark else "#1D1D1F", 24))
        tray.setToolTip("WinBar")

        menu = QMenu()
        act_settings = menu.addAction("WinBar Settings…")
        act_refresh = menu.addAction("Refresh Status")
        act_log = menu.addAction("Open Crash Log")
        menu.addSeparator()
        act_restart = menu.addAction("Restart WinBar")
        act_quit = menu.addAction("Quit WinBar")

        act_settings.triggered.connect(self.open_settings)
        act_refresh.triggered.connect(lambda: (self._poll_fast(), self._poll_slow_async()))
        act_log.triggered.connect(self._open_log)
        act_restart.triggered.connect(self._restart_app)
        act_quit.triggered.connect(self._quit_app)

        tray.setContextMenu(menu)
        tray.activated.connect(
            lambda reason: self.open_settings() if reason == QSystemTrayIcon.ActivationReason.DoubleClick else None
        )
        tray.show()
        self._tray = tray

    def _open_log(self) -> None:
        log_path = CONFIG_DIR / "winbar.log"
        if log_path.exists():
            try:
                os.startfile(str(log_path))  # type: ignore[attr-defined]
            except Exception:
                pass

    def _restart_app(self) -> None:
        self.cleanup()
        subprocess.Popen([sys.executable, str(os.path.abspath(sys.argv[0]))])
        QApplication.quit()

    def _quit_app(self) -> None:
        self.cleanup()
        QApplication.quit()

    def nativeEvent(self, eventType, message):  # type: ignore[override]
        # Re-apply AppBar reservation & Acrylic blur if Windows Explorer restarts + handle Alt+Space Spotlight hotkey
        try:
            if eventType == b"windows_generic_MSG" and message is not None:
                addr = int(message)
                if addr:
                    msg = wintypes.MSG.from_address(addr)
                    if msg.message == WM_TASKBAR_CREATED:
                        QTimer.singleShot(600, self._reposition_and_blur)
                    elif msg.message == WM_HOTKEY and msg.wParam == HOTKEY_SPOTLIGHT_ID:
                        QTimer.singleShot(0, lambda: self._open_popup_for("search", self._items.get("search")))
        except Exception:
            pass
        return False, 0

    def _on_dpi_changed(self) -> None:
        self._render_cache.clear()
        self._reposition_and_blur()
        self._refresh_all_visuals()

    def _dpr(self) -> float:
        screen = QGuiApplication.primaryScreen()
        return float(screen.devicePixelRatio()) if screen else 1.0

    def _close_active_popup(self) -> None:
        popup = self._active_popup
        self._active_popup = None
        self._active_popup_wid = None
        if popup is not None and not sip.isdeleted(popup):
            try:
                popup.close()
            except RuntimeError:
                pass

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
            try:
                self._hotkey_registered = bool(
                    _user32.RegisterHotKey(wintypes.HWND(hwnd), HOTKEY_SPOTLIGHT_ID, MOD_ALT | MOD_NOREPEAT, VK_SPACE)
                )
            except Exception:
                self._hotkey_registered = False
        self._reposition_and_blur()

    def resizeEvent(self, event) -> None:  # type: ignore[override]
        super().resizeEvent(event)
        if self.isVisible() and str(self.config.get("bar_style", "floating")) == "floating":
            set_window_rounded_region(
                int(self.winId()),
                self.width(),
                self.height(),
                int(self.config.get("corner_radius", 10)),
                self._dpr(),
            )

    def _reposition_and_blur(self) -> None:
        screen = QGuiApplication.primaryScreen()
        if not screen:
            return
        geo = screen.geometry()
        height = int(self.config.get("bar_height", 30))
        style = str(self.config.get("bar_style", "floating"))
        radius = int(self.config.get("corner_radius", 10))
        blur = int(self.config.get("blur_strength", 75))
        opacity = float(self.config.get("bar_opacity", 0.48))

        top_margin = 5 if style in ("floating", "islands") else 0
        side_margin = 10 if style in ("floating", "islands") else 0
        w = max(200, geo.width() - side_margin * 2)
        x = geo.x() + side_margin
        y = geo.y() + top_margin

        self.setGeometry(x, y, w, height)

        hwnd = int(self.winId())
        dpr = self._dpr()
        if style == "islands":
            apply_acrylic_blur(hwnd, self.tokens.bar_bg_rgb, 0.0, 0)
            set_window_rounded_region(hwnd, w, height, 0, dpr)
        elif style == "floating":
            set_window_rounded_region(hwnd, w, height, radius, dpr)
            apply_acrylic_blur(hwnd, self.tokens.bar_bg_rgb, opacity, blur)
        else:
            set_window_rounded_region(hwnd, w, height, 0, dpr)
            apply_acrylic_blur(hwnd, self.tokens.bar_bg_rgb, opacity, blur)

        if self._appbar is not None:
            if bool(self.config.get("reserve_screen_space", True)) and not self._hidden_by_fullscreen:
                self._appbar.register(geo.x(), geo.y(), geo.width(), height + top_margin * 2)
            else:
                self._appbar.unregister()

        self.update()

    def _paint_glass_rect(self, p: QPainter, rect: QRectF, radius: float, is_island: bool = False) -> None:
        r, g, b = self.tokens.bar_bg_rgb
        base_opacity = float(self.config.get("bar_opacity", 0.48))
        blur_active = int(self.config.get("blur_strength", 75)) > 0 and not is_island
        alpha = base_opacity * 0.45 if blur_active else max(0.58, base_opacity)

        bg = QColor(r, g, b)
        bg.setAlphaF(max(0.08, min(0.95, alpha)))

        path = QPainterPath()
        if radius > 0:
            path.addRoundedRect(rect, radius, radius)
        else:
            path.addRect(rect)
        p.fillPath(path, bg)

        # Subtle vibrancy grain texture clipped inside bar/island
        p.save()
        p.setClipPath(path)
        p.fillRect(rect, QBrush(get_vibrancy_noise_tile()))
        p.restore()

        hairline = QColor(255, 255, 255, 26) if self.tokens.is_dark else QColor(0, 0, 0, 22)
        p.setPen(QPen(hairline, 1.0))
        if radius > 0:
            p.drawPath(path)
        else:
            p.drawLine(int(rect.left()), int(rect.bottom()), int(rect.right()), int(rect.bottom()))

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        style = str(self.config.get("bar_style", "floating"))
        radius = float(self.config.get("corner_radius", 10))

        if style == "islands":
            for island in (self.left_island, self.right_island):
                if island.isVisible() and island.width() > 10:
                    rect = QRectF(island.geometry()).adjusted(0.5, 0.5, -0.5, -0.5)
                    self._paint_glass_rect(p, rect, min(radius, rect.height() / 2.0), is_island=True)
        elif style == "floating":
            rect = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
            self._paint_glass_rect(p, rect, min(radius, rect.height() / 2.0))
        else:
            rect = QRectF(self.rect()).adjusted(0, 0, 0, -0.5)
            self._paint_glass_rect(p, rect, 0.0)

        # macOS-style Privacy Dots (Orange = Mic, Green = Camera) drawn right next to Control Center
        if self._mic_active or self._cam_active:
            cc = self._items.get("control_center")
            if cc is not None and not sip.isdeleted(cc) and cc.isVisible():
                pos = cc.mapTo(self, cc.rect().topRight())
                dot_y = pos.y() + 5.0
                dot_x = pos.x() - 6.0
                p.setPen(Qt.PenStyle.NoPen)
                if self._mic_active:
                    p.setBrush(QColor("#FF9500"))
                    p.drawEllipse(QRectF(dot_x, dot_y, 5.5, 5.5))
                    dot_x -= 8.0
                if self._cam_active:
                    p.setBrush(QColor("#30D158"))
                    p.drawEllipse(QRectF(dot_x, dot_y, 5.5, 5.5))

        p.end()

    def _clear_box(self, box: QHBoxLayout) -> None:
        while box.count():
            item = box.takeAt(0)
            w = item.widget()
            if w is not None and not sip.isdeleted(w):
                w.setParent(None)
                w.deleteLater()

    def _rebuild_widgets(self) -> None:
        self._close_active_popup()
        self._clear_box(self.left_box)
        self._clear_box(self.right_box)
        self._items.clear()
        self._render_cache.clear()

        spacing = int(self.config.get("item_spacing", 2))
        self.left_box.setSpacing(spacing)
        self.right_box.setSpacing(spacing)

        height = int(self.config.get("bar_height", 30))
        fsz = int(self.config.get("font_size", 13))
        self._bar_font = make_bar_font(self._font_family, fsz)
        self._bar_font_bold = make_bar_font(self._font_family, fsz, QFont.Weight.DemiBold)
        self._stats_font = make_bar_font(self._font_family, max(11, fsz - 1), QFont.Weight.Medium)
        layout_cfg = self.config.get("layout", {})

        for zone, box in (("left", self.left_box), ("right", self.right_box)):
            for wid in layout_cfg.get(zone, []):
                if wid not in WIDGET_CATALOG:
                    continue
                item = BarItem(wid, self.left_island if zone == "left" else self.right_island)
                item.setFixedHeight(height)
                item.setToolTip(WIDGET_CATALOG[wid].get("label", wid))
                if wid == "active_app":
                    item.text_label.setFont(self._bar_font_bold)
                elif wid == "sys_stats":
                    item.text_label.setFont(self._stats_font)
                else:
                    item.text_label.setFont(self._bar_font)
                item.set_tokens(self.tokens)
                item.clicked.connect(self._on_item_clicked)
                item.hovered_signal.connect(self._on_item_hovered)
                if wid == "volume":
                    item.set_wheel_handler(self._on_volume_wheel)
                box.addWidget(item)
                self._items[wid] = item

        self.left_island.setVisible(self.left_box.count() > 0)
        self.right_island.setVisible(self.right_box.count() > 0)
        self._refresh_all_visuals()

    def _refresh_all_visuals(self) -> None:
        dpr = self._dpr()
        fg = self.tokens.fg

        for wid, item in self._items.items():
            if sip.isdeleted(item):
                continue
            item.set_tokens(self.tokens)

            if wid == "active_app":
                item.hide_icon()
                item.set_text(self._active_app)
                item.setToolTip(f"Active app: {self._active_app}")

            elif wid == "sys_stats":
                item.hide_icon()
                item.set_text(self._sys_stats or "CPU --%  RAM --%")
                item.setToolTip("Live CPU, RAM, and network download speed")

            elif wid == "battery":
                show_pct = bool(self.config.get("show_battery_percent", True))
                key = (self._battery.has_battery, self._battery.percent, self._battery.charging, show_pct, fg, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    if self._battery.has_battery:
                        item.set_pixmap(
                            render_battery_pixmap(
                                self._battery.percent,
                                fg,
                                charging=self._battery.charging,
                                dpr=dpr,
                            )
                        )
                        item.set_text(f"{self._battery.percent}%" if show_pct else "")
                        state = "Charging" if self._battery.charging else ("Plugged in" if self._battery.plugged_in else "On battery")
                        item.setToolTip(f"Battery: {self._battery.percent}% ({state})")
                    else:
                        item.set_pixmap(render_battery_pixmap(100, fg, charging=True, dpr=dpr))
                        item.set_text("")
                        item.setToolTip("Power: AC Adapter")

            elif wid == "wifi":
                if not self._network.connected:
                    icon_name = "wifi_off"
                    item.setToolTip("Wi-Fi: Disconnected")
                else:
                    icon_name = "wifi_3" if self._network.signal >= 65 else ("wifi_2" if self._network.signal >= 35 else "wifi_1")
                    item.setToolTip(f"Wi-Fi: {self._network.ssid} ({self._network.signal}%)")
                key = (icon_name, fg, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    item.set_pixmap(render_svg_pixmap(icon_name, fg, 17, dpr))
                    item.set_text("")

            elif wid == "volume":
                if self._muted or self._volume == 0:
                    icon_name = "volume_mute"
                    item.setToolTip("Sound: Muted (scroll to adjust)")
                else:
                    icon_name = "volume_low" if self._volume < 35 else ("volume_mid" if self._volume < 70 else "volume_high")
                    item.setToolTip(f"Sound: {self._volume}% (scroll to adjust)")
                key = (icon_name, fg, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    item.set_pixmap(render_svg_pixmap(icon_name, fg, 17, dpr))
                    item.set_text("")

            elif wid == "dnd":
                icon_name = "dnd" if self._dnd_on else "dnd_outline"
                item.setToolTip("Focus: On" if self._dnd_on else "Focus: Off")
                key = (icon_name, fg, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    item.set_pixmap(render_svg_pixmap(icon_name, fg, 16, dpr))
                    item.set_text("")

            elif wid == "user":
                avatar_path = get_user_avatar_path()
                key = ("user", avatar_path, fg, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    item.set_pixmap(render_avatar_pixmap(avatar_path, fg, size=18, dpr=dpr))
                    item.set_text("")
                    item.setToolTip("Windows Account & Power")

            elif wid in ("bluetooth", "media", "search", "control_center", "overflow"):
                size_map = {"bluetooth": 16, "media": 17, "search": 16, "control_center": 17, "overflow": 17}
                icon_map = {
                    "bluetooth": "bluetooth",
                    "media": "media_play",
                    "search": "search",
                    "control_center": "control_center",
                    "overflow": "overflow",
                }
                key = (wid, fg, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    item.set_pixmap(render_svg_pixmap(icon_map[wid], fg, size_map[wid], dpr))
                    item.set_text("")

            elif wid == "language":
                key = (self._lang, fg, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    item.set_pixmap(render_language_badge(self._lang, fg, dpr))
                    item.set_text("")
                    item.setToolTip(f"Input Source: {self._lang} (click to switch)")

            elif wid == "clock":
                item.hide_icon()
                self._update_clock()

    def _update_clock(self) -> None:
        item = self._items.get("clock")
        if item is None or sip.isdeleted(item):
            return
        now = datetime.datetime.now()
        parts: list[str] = []
        if bool(self.config.get("clock_show_weekday", True)):
            parts.append(now.strftime("%a"))
        if bool(self.config.get("clock_show_date", True)):
            parts.append(f"{now.strftime('%b')} {now.day}")
        use_24 = bool(self.config.get("clock_24h", False))
        show_sec = bool(self.config.get("clock_show_seconds", False))
        if use_24:
            t_str = now.strftime("%H:%M:%S" if show_sec else "%H:%M")
        else:
            t_str = now.strftime("%I:%M:%S %p" if show_sec else "%I:%M %p").lstrip("0")
        date_part = " ".join(parts)
        item.set_text(f"{date_part}  {t_str}" if date_part else t_str)
        item.setToolTip(now.strftime("%A, %B %d, %Y"))

    def _update_active_app(self) -> None:
        if "active_app" not in self._items:
            return
        name = get_active_app_name()
        if name != self._active_app:
            self._active_app = name
            item = self._items.get("active_app")
            if item is not None and not sip.isdeleted(item):
                item.set_text(name)
                item.setToolTip(f"Active app: {name}")
                self.update()

    def _poll_fast(self) -> None:
        self._battery = get_battery_status()
        if "volume" in self._items or self._popup_is_alive():
            self._volume, self._muted = self.volume_ctrl.get_state()
        self._lang = get_input_language()
        if "sys_stats" in self._items:
            self._sys_stats = get_system_stats_text()
        mic, cam = get_privacy_indicators()
        if mic != self._mic_active or cam != self._cam_active:
            self._mic_active, self._cam_active = mic, cam
            self.update()
        self._refresh_all_visuals()

    def _poll_slow_async(self) -> None:
        if self._poll_in_flight:
            return
        self._poll_in_flight = True

        def _done(net: NetworkStatus, br: int | None) -> None:
            self._poll_in_flight = False
            if not sip.isdeleted(self):
                self._async_state_ready.emit(net, br)

        self._pool.start(_AsyncPollTask(_done))

    def _apply_async_state(self, net: NetworkStatus, br: int | None) -> None:
        self._network = net
        if br is not None:
            self._brightness = br
        self._refresh_all_visuals()

    def _check_adaptive_contrast(self) -> None:
        if not bool(self.config.get("adaptive_contrast", False)) or self._hidden_by_fullscreen:
            return
        try:
            screen = QGuiApplication.primaryScreen()
            if not screen:
                return
            sample_y = self.geometry().bottom() + 4
            pm = screen.grabWindow(0, 0, sample_y, min(640, screen.geometry().width()), 4)
            img = pm.toImage()
            if img.isNull():
                return
            w, h = img.width(), img.height()
            step = max(1, w // 24)
            total = 0.0
            count = 0
            for x in range(0, w, step):
                c = img.pixelColor(x, h // 2)
                total += 0.2126 * c.red() + 0.7152 * c.green() + 0.0722 * c.blue()
                count += 1
            want_dark = (total / max(1, count)) < 138.0
            target = DARK_TOKENS if want_dark else LIGHT_TOKENS
            if target.is_dark != self.tokens.is_dark:
                self._on_theme_changed(target)
        except Exception:
            pass

    def _animate_bar_visibility(self, show: bool) -> None:
        if self._fs_anim is not None:
            self._fs_anim.stop()
            self._fs_anim.deleteLater()
        self._fs_anim = QPropertyAnimation(self, b"windowOpacity", self)
        self._fs_anim.setDuration(180)
        self._fs_anim.setEasingCurve(QEasingCurve.Type.OutCubic)
        if show:
            self.setWindowOpacity(0.0)
            self.show()
            self._reposition_and_blur()
            self._fs_anim.setStartValue(0.0)
            self._fs_anim.setEndValue(1.0)
        else:
            self._fs_anim.setStartValue(self.windowOpacity())
            self._fs_anim.setEndValue(0.0)
            self._fs_anim.finished.connect(self.hide)
        self._fs_anim.start()

    def _check_fullscreen(self) -> None:
        if not bool(self.config.get("auto_hide_fullscreen", True)):
            if self._hidden_by_fullscreen:
                self._hidden_by_fullscreen = False
                self._animate_bar_visibility(True)
            return

        ignore = {int(self.winId())}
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

        fs = is_foreground_fullscreen(ignore)
        if fs and not self._hidden_by_fullscreen:
            self._close_active_popup()
            self._hidden_by_fullscreen = True
            self._animate_bar_visibility(False)
        elif not fs and self._hidden_by_fullscreen:
            self._hidden_by_fullscreen = False
            self._animate_bar_visibility(True)

    def _on_volume_wheel(self, delta_y: int) -> None:
        step = 4 if delta_y > 0 else -4
        new_vol = max(0, min(100, self._volume + step))
        self.volume_ctrl.set_volume(new_vol)
        self._volume = new_vol
        self._muted = False
        self._refresh_all_visuals()

    def _on_theme_changed(self, tokens: MacThemeTokens) -> None:
        self.tokens = tokens
        self._render_cache.clear()
        self._reposition_and_blur()
        self._refresh_all_visuals()
        if self._tray is not None:
            self._tray.setIcon(render_svg_icon("control_center", "#FFFFFF" if tokens.is_dark else "#1D1D1F", 24))
        self.update()

    def _on_config_changed(self, _data: dict) -> None:
        self.theme_watcher.set_accent_pref(str(self.config.get("accent_color", "system")))
        self.tokens = self.theme_watcher.tokens
        self._rebuild_widgets()
        self._reposition_and_blur()
        self.update()

    def _on_item_hovered(self, item: BarItem) -> None:
        # macOS hover-scrubbing: when a popup is already open, sliding onto another icon switches instantly
        if not self._popup_is_alive() or sip.isdeleted(item):
            return
        wid = item.widget_id
        if wid == self._active_popup_wid:
            return
        if wid in ("control_center", "wifi", "battery", "volume", "clock", "media", "user", "overflow", "search"):
            self._open_popup_for(wid, anchor=item)

    def _on_item_clicked(self, item: BarItem) -> None:
        if sip.isdeleted(item):
            return
        wid = item.widget_id
        if self._popup_is_alive() and self._active_popup_wid == wid:
            self._close_active_popup()
            return
        self._open_popup_for(wid, anchor=item)

    def _open_popup_for(self, wid: str, anchor: BarItem | None = None) -> None:
        self._close_active_popup()

        anchor_widget: QWidget = (
            anchor if (anchor is not None and not sip.isdeleted(anchor)) else self._items.get("overflow") or self
        )

        if wid == "dnd":
            self._dnd_on = not self._dnd_on
            self._refresh_all_visuals()
            return
        if wid == "language":
            cycle_input_language()
            QTimer.singleShot(150, self._poll_fast)
            return
        if wid == "bluetooth":
            open_windows_settings("ms-settings:bluetooth")
            return
        if wid == "active_app":
            self.open_settings()
            return

        popup: QWidget | None = None
        if wid == "control_center":
            def _toggle_awake() -> None:
                self._keep_awake = not self._keep_awake
                set_keep_awake(self._keep_awake)

            popup = ControlCenterPopup(
                self.tokens,
                self.volume_ctrl,
                self._network,
                self._brightness,
                self._dnd_on,
                self._keep_awake,
                on_toggle_dnd=lambda: (setattr(self, "_dnd_on", not self._dnd_on), self._refresh_all_visuals()),
                on_toggle_keep_awake=_toggle_awake,
                on_brightness_changed=lambda v: setattr(self, "_brightness", v),
                on_volume_changed=lambda _v: self._poll_fast(),
                on_open_settings=self.open_settings,
            )
        elif wid == "wifi":
            popup = WifiPopup(self.tokens, self._network)
        elif wid == "battery":
            popup = BatteryPopup(
                self.tokens,
                self._battery,
                bool(self.config.get("show_battery_percent", True)),
                on_toggle_percent=lambda: self.config.update(
                    show_battery_percent=not bool(self.config.get("show_battery_percent", True))
                ),
            )
        elif wid == "volume":
            popup = VolumePopup(self.tokens, self.volume_ctrl, on_volume_changed=lambda _v: self._poll_fast())
        elif wid == "clock":
            popup = CalendarPopup(self.tokens)
        elif wid == "media":
            popup = MediaPopup(self.tokens)
        elif wid == "user":
            popup = UserPopup(self.tokens, on_open_settings=self.open_settings)
        elif wid == "search":
            popup = SearchPopup(
                self.tokens,
                on_open_settings=self.open_settings,
                on_reload=lambda: (self._poll_fast(), self._poll_slow_async()),
            )
        elif wid == "overflow":
            hidden_ids = list(self.config.get("layout", {}).get("hidden", []))
            labels = {k: v["label"] for k, v in WIDGET_CATALOG.items()}
            popup = OverflowPopup(self.tokens, hidden_ids, labels, on_trigger=self._open_popup_for)

        if popup is not None:
            self._active_popup = popup
            self._active_popup_wid = wid

            if anchor is not None and not sip.isdeleted(anchor):
                anchor.set_active(True)

            def _cleanup() -> None:
                if self._active_popup is popup:
                    self._active_popup = None
                    self._active_popup_wid = None
                if anchor is not None and not sip.isdeleted(anchor):
                    anchor.set_active(False)

            popup.destroyed.connect(_cleanup)
            if hasattr(popup, "closed"):
                popup.closed.connect(_cleanup)  # type: ignore[attr-defined]

            if wid == "search":
                popup.show_below(anchor_widget, center=True)  # type: ignore[attr-defined]
            else:
                popup.show_below(anchor_widget)  # type: ignore[attr-defined]

    def open_settings(self) -> None:
        if self._settings_is_alive() and self._settings_win is not None and self._settings_win.isVisible():
            self._settings_win.raise_()
            self._settings_win.activateWindow()
            return
        # Lazy import trims startup RAM & load time
        from winbar.settings_window import SettingsWindow

        self._settings_win = SettingsWindow(self.config, self.tokens)
        self._settings_win.setAttribute(Qt.WidgetAttribute.WA_DeleteOnClose, True)
        self._settings_win.destroyed.connect(lambda: setattr(self, "_settings_win", None))
        self._settings_win.show()
        self._settings_win.raise_()
        self._settings_win.activateWindow()

    def contextMenuEvent(self, event) -> None:  # type: ignore[override]
        menu = QMenu(self)
        act_settings = menu.addAction("WinBar Settings…")
        act_reload = menu.addAction("Refresh Status")
        menu.addSeparator()
        act_quit = menu.addAction("Quit WinBar")

        chosen = menu.exec(event.globalPos())
        if chosen == act_settings:
            self.open_settings()
        elif chosen == act_reload:
            self._poll_fast()
            self._poll_slow_async()
        elif chosen == act_quit:
            self._quit_app()

    def cleanup(self) -> None:
        self._close_active_popup()
        if self._keep_awake:
            self._keep_awake = False
            set_keep_awake(False)
        if self._hotkey_registered:
            try:
                _user32.UnregisterHotKey(wintypes.HWND(int(self.winId())), HOTKEY_SPOTLIGHT_ID)
            except Exception:
                pass
            self._hotkey_registered = False
        if self._tray is not None:
            self._tray.hide()
        if self._appbar is not None:
            self._appbar.unregister()

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self.cleanup()
        super().closeEvent(event)
