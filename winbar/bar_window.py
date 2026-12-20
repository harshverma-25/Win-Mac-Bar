"""Main frameless macOS-style top menu bar window — Docked, Floating, & Islands modes."""

from __future__ import annotations

import datetime
import threading
from typing import Any, Callable

from PyQt6 import sip
from PyQt6.QtCore import QRectF, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QGuiApplication, QPainter, QPainterPath, QPen, QPixmap
from PyQt6.QtWidgets import (
    QApplication,
    QHBoxLayout,
    QLabel,
    QMenu,
    QWidget,
)

from winbar.appbar import (
    AppBarController,
    apply_acrylic_blur,
    is_foreground_fullscreen,
    make_tool_window,
    set_window_rounded_region,
)
from winbar.config import ConfigManager, WIDGET_CATALOG
from winbar.icons import (
    render_avatar_pixmap,
    render_battery_pixmap,
    render_language_badge,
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
    get_system_stats_text,
    get_user_avatar_path,
    open_windows_settings,
)
from winbar.settings_window import SettingsWindow
from winbar.theme import (
    DARK_TOKENS,
    LIGHT_TOKENS,
    MacThemeTokens,
    ThemeWatcher,
    make_bar_font,
    resolve_ui_font_family,
)


class BarItem(QWidget):
    """Individual macOS menu bar item with crisp hover/active rounded pill."""

    clicked = pyqtSignal(object)  # emits self

    def __init__(self, widget_id: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.widget_id = widget_id
        self._hovered = False
        self._active = False
        self._tokens: MacThemeTokens | None = None
        self._on_wheel: Callable[[int], None] | None = None

        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.setCursor(Qt.CursorShape.PointingHandCursor)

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

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        if self._tokens is tokens:
            return
        self._tokens = tokens
        self.text_label.setStyleSheet(f"color: {tokens.fg}; background: transparent;")
        self.update()

    def set_active(self, active: bool) -> None:
        if self._active != active:
            self._active = active
            self.update()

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
        self.update()
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = False
        self.update()
        super().leaveEvent(event)

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton:
            self.clicked.emit(self)
        super().mousePressEvent(event)

    def wheelEvent(self, event) -> None:  # type: ignore[override]
        if self._on_wheel is not None:
            self._on_wheel(event.angleDelta().y())
            event.accept()
            return
        super().wheelEvent(event)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        if (self._hovered or self._active) and self._tokens is not None:
            p = QPainter(self)
            p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
            if self._tokens.is_dark:
                fill = QColor(255, 255, 255, 58 if self._active else 32)
            else:
                fill = QColor(0, 0, 0, 38 if self._active else 20)
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(fill)
            p.drawRoundedRect(QRectF(self.rect()).adjusted(1, 3, -1, -3), 6.0, 6.0)
            p.end()
        super().paintEvent(event)


class WinBarWindow(QWidget):
    """Main top-edge macOS menu bar clone supporting Docked, Floating, and Islands styles."""

    _async_state_ready = pyqtSignal(object, object)  # (NetworkStatus, int | None)

    def __init__(self, config: ConfigManager) -> None:
        super().__init__()
        self.config = config
        self.theme_watcher = ThemeWatcher(self)
        self.tokens = self.theme_watcher.tokens
        self.volume_ctrl = VolumeController()

        # Cached system states
        self._battery = BatteryStatus()
        self._network = NetworkStatus()
        self._volume = 50
        self._muted = False
        self._brightness = 75
        self._dnd_on = False
        self._lang = "A"
        self._active_app = "Desktop"
        self._sys_stats = ""
        self._hidden_by_fullscreen = False
        self._poll_in_flight = False

        # Safe popup / window references
        self._active_popup: QWidget | None = None
        self._active_popup_wid: str | None = None
        self._settings_win: SettingsWindow | None = None
        self._appbar: AppBarController | None = None
        self._items: dict[str, BarItem] = {}
        self._render_cache: dict[str, Any] = {}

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

        self._rebuild_widgets()
        self._poll_fast()
        self._poll_slow_async()

        # Timers
        self._clock_timer = QTimer(self)
        self._clock_timer.setInterval(1000)
        self._clock_timer.timeout.connect(self._update_clock)
        self._clock_timer.start()

        self._app_timer = QTimer(self)
        self._app_timer.setInterval(450)
        self._app_timer.timeout.connect(self._update_active_app)
        self._app_timer.start()

        self._fast_timer = QTimer(self)
        self._fast_timer.setInterval(2000)
        self._fast_timer.timeout.connect(self._poll_fast)
        self._fast_timer.start()

        self._slow_timer = QTimer(self)
        self._slow_timer.setInterval(6000)
        self._slow_timer.timeout.connect(self._poll_slow_async)
        self._slow_timer.start()

        self._fs_timer = QTimer(self)
        self._fs_timer.setInterval(800)
        self._fs_timer.timeout.connect(self._check_fullscreen)
        self._fs_timer.start()

        self._contrast_timer = QTimer(self)
        self._contrast_timer.setInterval(2500)
        self._contrast_timer.timeout.connect(self._check_adaptive_contrast)
        self._contrast_timer.start()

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
        self._reposition_and_blur()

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
            # Islands draw their own crisp frosted pills; don't blur the empty middle gap.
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

    def _paint_glass_rect(self, p: QPainter, rect: QRectF, radius: float, is_island: bool = False) -> None:
        r, g, b = self.tokens.bar_bg_rgb
        base_opacity = float(self.config.get("bar_opacity", 0.48))
        # When Acrylic blur is active on Docked/Floating, paint a lighter glass tint so real
        # wallpaper blur shines through instead of turning into a flat dark charcoal bar.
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

        # Delicate 1px inner hairline border (~8-12% white in dark mode, subtle black in light)
        if self.tokens.is_dark:
            hairline = QColor(255, 255, 255, 26)
        else:
            hairline = QColor(0, 0, 0, 22)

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
                if wid == "active_app":
                    item.text_label.setFont(self._bar_font_bold)
                elif wid == "sys_stats":
                    item.text_label.setFont(self._stats_font)
                else:
                    item.text_label.setFont(self._bar_font)
                item.set_tokens(self.tokens)
                item.clicked.connect(self._on_item_clicked)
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

            elif wid == "sys_stats":
                item.hide_icon()
                item.set_text(self._sys_stats or "CPU --%  RAM --%")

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
                    else:
                        item.set_pixmap(render_battery_pixmap(100, fg, charging=True, dpr=dpr))
                        item.set_text("")

            elif wid == "wifi":
                if not self._network.connected:
                    icon_name = "wifi_off"
                elif self._network.signal >= 65:
                    icon_name = "wifi_3"
                elif self._network.signal >= 35:
                    icon_name = "wifi_2"
                else:
                    icon_name = "wifi_1"
                key = (icon_name, fg, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    item.set_pixmap(render_svg_pixmap(icon_name, fg, 17, dpr))
                    item.set_text("")

            elif wid == "volume":
                if self._muted or self._volume == 0:
                    icon_name = "volume_mute"
                elif self._volume < 35:
                    icon_name = "volume_low"
                elif self._volume < 70:
                    icon_name = "volume_mid"
                else:
                    icon_name = "volume_high"
                key = (icon_name, fg, dpr)
                if self._render_cache.get(wid) != key:
                    self._render_cache[wid] = key
                    item.set_pixmap(render_svg_pixmap(icon_name, fg, 17, dpr))
                    item.set_text("")

            elif wid == "dnd":
                icon_name = "dnd" if self._dnd_on else "dnd_outline"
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

            elif wid in ("bluetooth", "media", "search", "control_center", "overflow"):
                size_map = {
                    "bluetooth": 16,
                    "media": 17,
                    "search": 16,
                    "control_center": 17,
                    "overflow": 17,
                }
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

    def _update_active_app(self) -> None:
        if "active_app" not in self._items:
            return
        name = get_active_app_name()
        if name != self._active_app:
            self._active_app = name
            item = self._items.get("active_app")
            if item is not None and not sip.isdeleted(item):
                item.set_text(name)
                self.update()

    def _poll_fast(self) -> None:
        self._battery = get_battery_status()
        self._volume, self._muted = self.volume_ctrl.get_state()
        self._lang = get_input_language()
        if "sys_stats" in self._items:
            self._sys_stats = get_system_stats_text()
        self._refresh_all_visuals()

    def _poll_slow_async(self) -> None:
        if self._poll_in_flight:
            return
        self._poll_in_flight = True

        def _worker() -> None:
            try:
                net = get_network_status()
                br = get_brightness()
                if not sip.isdeleted(self):
                    self._async_state_ready.emit(net, br)
            finally:
                self._poll_in_flight = False

        threading.Thread(target=_worker, daemon=True).start()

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
                lum = 0.2126 * c.red() + 0.7152 * c.green() + 0.0722 * c.blue()
                total += lum
                count += 1
            avg_lum = total / max(1, count)
            want_dark = avg_lum < 138.0
            target = DARK_TOKENS if want_dark else LIGHT_TOKENS
            if target is not self.tokens:
                self._on_theme_changed(target)
        except Exception:
            pass

    def _check_fullscreen(self) -> None:
        if not bool(self.config.get("auto_hide_fullscreen", True)):
            if self._hidden_by_fullscreen:
                self._hidden_by_fullscreen = False
                self.show()
                self._reposition_and_blur()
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
            self.hide()
        elif not fs and self._hidden_by_fullscreen:
            self._hidden_by_fullscreen = False
            self.show()
            self._reposition_and_blur()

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
        self.update()

    def _on_config_changed(self, _data: dict) -> None:
        self._rebuild_widgets()
        self._reposition_and_blur()
        self.update()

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
            popup = ControlCenterPopup(
                self.tokens,
                self.volume_ctrl,
                self._network,
                self._brightness,
                self._dnd_on,
                on_toggle_dnd=lambda: (setattr(self, "_dnd_on", not self._dnd_on), self._refresh_all_visuals()),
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
            popup = SearchPopup(self.tokens)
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
            self.cleanup()
            QApplication.quit()

    def cleanup(self) -> None:
        self._close_active_popup()
        if self._appbar is not None:
            self._appbar.unregister()

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self.cleanup()
        super().closeEvent(event)
