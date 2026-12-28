"""Base Liquid Glass popup shell with DWM blur option, ambient glow & smooth open/close motion."""

from __future__ import annotations

import ctypes

from PyQt6.QtCore import QEasingCurve, QEvent, QParallelAnimationGroup, QPoint, QPointF, QPropertyAnimation, QRect, QRectF, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import (
    QBrush,
    QColor,
    QCursor,
    QFont,
    QGuiApplication,
    QLinearGradient,
    QPainter,
    QPainterPath,
    QPen,
    QRadialGradient,
)
from PyQt6.QtWidgets import QFrame, QHBoxLayout, QLabel, QMenu, QVBoxLayout, QWidget

from winbar.appbar import apply_acrylic_blur, set_window_rounded_region
from winbar.theme import (
    MacThemeTokens,
    POPUP_GAP,
    POPUP_PADDING,
    RADIUS_CONTROL,
    RADIUS_POPUP,
    glass_scrim_alpha,
    qcolor,
)
from winbar.ui.motion import animate_height, scaled_ms
from winbar.ui import styles as ui_styles

_user32 = ctypes.WinDLL("user32")
_user32.GetAsyncKeyState.argtypes = [ctypes.c_int]
_user32.GetAsyncKeyState.restype = ctypes.c_short

VK_LBUTTON = 0x01
VK_RBUTTON = 0x02


def style_popup_menu(menu: QMenu, tokens: MacThemeTokens) -> None:
    """Use the popup palette for compact menus and their submenus."""
    r, g, b = tokens.popup_bg_rgb
    menu.setStyleSheet(f"""
        QMenu {{
            background: rgb({r}, {g}, {b});
            color: {tokens.fg};
            border: 1px solid {tokens.border_strong};
            padding: 4px;
        }}
        QMenu::item {{
            padding: 6px 24px;
            border-radius: {RADIUS_CONTROL}px;
        }}
        QMenu::item:selected {{ background: {tokens.pill_hover}; }}
        QMenu::item:disabled {{ color: {tokens.text_disabled}; }}
        QMenu::separator {{ background: {tokens.divider}; height: 1px; margin: 4px 8px; }}
    """)


class MacPopup(QWidget):
    """Frameless rounded Liquid Glass card with specular rim, ambient glow & single-click dismiss."""

    closed = pyqtSignal()

    def __init__(
        self,
        theme_tokens: MacThemeTokens,
        width: int = 310,
        parent: QWidget | None = None,
        enable_blur: bool = False,
    ) -> None:
        super().__init__(parent)
        self.tokens = theme_tokens
        self._radius = RADIUS_POPUP
        self._enable_blur = enable_blur
        self._glass_opacity: float | None = None
        self._glass_blur: int | None = None
        self._rounded_applied = False
        self._suspend_dismiss = False
        self._shadow_pad = 0 if enable_blur else 12
        self._ambient_hex: str | None = None
        self._anim_group: QParallelAnimationGroup | None = None
        self._closing = False
        self._animating_out = False
        self._allow_immediate_close = False
        self._anchor_rect = QRect()
        self._prev_btn_down = False
        self._end_pos = QPoint()

        flags = (
            Qt.WindowType.Tool
            | Qt.WindowType.FramelessWindowHint
            | Qt.WindowType.WindowStaysOnTopHint
        )
        if not enable_blur:
            flags |= Qt.WindowType.NoDropShadowWindowHint
        self.setWindowFlags(flags)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.setAttribute(Qt.WidgetAttribute.WA_NoSystemBackground, True)
        self.setAttribute(Qt.WidgetAttribute.WA_DeleteOnClose, True)
        self.setFixedWidth(width + self._shadow_pad * 2)

        sp = self._shadow_pad
        self._root_layout = QVBoxLayout(self)
        self._root_layout.setContentsMargins(sp + POPUP_PADDING, sp + POPUP_PADDING, sp + POPUP_PADDING, sp + POPUP_PADDING)
        self._root_layout.setSpacing(POPUP_GAP)

        self._outside_timer = QTimer(self)
        self._outside_timer.setInterval(30)
        self._outside_timer.timeout.connect(self._check_outside_click)

    @property
    def body(self) -> QVBoxLayout:
        return self._root_layout

    def set_ambient_color(self, hex_color: str | None) -> None:
        if hex_color != self._ambient_hex:
            self._ambient_hex = hex_color
            self.update()

    def set_glass_params(self, opacity: float, blur_strength: int) -> None:
        """Match popup Acrylic tint & blur dynamically to the top bar settings."""
        self._glass_opacity = max(0.05, min(1.0, float(opacity)))
        self._glass_blur = max(0, min(100, int(blur_strength)))
        if self._enable_blur and self.isVisible():
            screen = QGuiApplication.screenAt(self.pos()) or QGuiApplication.primaryScreen()
            self._apply_backdrop(screen)
        self.update()

    def apply_theme(self, tokens: MacThemeTokens) -> None:
        self.tokens = tokens
        if self._enable_blur and self.isVisible():
            screen = QGuiApplication.screenAt(self.pos()) or QGuiApplication.primaryScreen()
            self._apply_backdrop(screen)
        self.update()

    def add_divider(self) -> QFrame:
        line = QFrame()
        line.setFixedHeight(1)
        line.setStyleSheet(ui_styles.divider_style(self.tokens))
        self._root_layout.addWidget(line)
        return line

    def add_header(self, title: str, badge_text: str | None = None) -> QHBoxLayout:
        from winbar.theme import FONT_CAPTION, FONT_TITLE, make_ui_font

        row = QHBoxLayout()
        row.setContentsMargins(0, 0, 0, 0)
        lbl = QLabel(title)
        lbl.setFont(make_ui_font(None, FONT_TITLE, QFont.Weight.DemiBold))
        lbl.setStyleSheet(f"color: {self.tokens.fg}; background: transparent;")
        row.addWidget(lbl)
        row.addStretch()
        if badge_text:
            badge = QLabel(badge_text)
            badge.setFont(make_ui_font(None, FONT_CAPTION, QFont.Weight.DemiBold))
            badge.setStyleSheet(
                f"color: {self.tokens.fg_muted}; background: {self.tokens.tile_bg};"
                f" border-radius: 6px; padding: 2px 7px;"
            )
            row.addWidget(badge)
        self._root_layout.addLayout(row)
        return row

    def paintEvent(self, event) -> None:  # type: ignore[override]
        t = self.tokens
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)

        sp = self._shadow_pad
        card = QRectF(self.rect()).adjusted(sp + 0.5, sp + 0.5, -sp - 0.5, -sp - 0.5)

        # Layered floating drop shadow when not relying on DWM native shadow
        if sp > 0:
            base_a = t.shadow_alpha if t.is_dark else int(t.shadow_alpha * 0.72)
            for i in range(sp, 0, -2):
                alpha = int(base_a * (1.0 - i / (sp + 2.5)) ** 1.75)
                s_path = QPainterPath()
                s_path.addRoundedRect(
                    card.adjusted(-i * 0.85, -i * 0.4 + 2.0, i * 0.85, i * 0.9 + 3.5),
                    self._radius + i * 0.55,
                    self._radius + i * 0.55,
                )
                p.fillPath(s_path, QColor(0, 0, 0, max(1, alpha)))

        path = QPainterPath()
        path.addRoundedRect(card, self._radius, self._radius)

        # Minimal painted scrim so WCA Acrylic delivers pure deep obsidian frosted glass
        r, g, b = t.popup_bg_rgb
        blur_active = self._enable_blur and (self._glass_blur is None or self._glass_blur > 0)
        eff_op = 0.18 if self._glass_opacity is None else self._glass_opacity
        eff_blur = (100 if self._glass_blur is None else self._glass_blur) if blur_active else 0
        alpha_base = glass_scrim_alpha(eff_op, eff_blur, is_dark=t.is_dark)
        bg = QColor(r, g, b)
        bg.setAlphaF(max(0.0, min(0.96, alpha_base)))
        p.fillPath(path, bg)

        glow_hex = self._ambient_hex or t.ambient_glow
        if glow_hex:
            p.save()
            p.setClipPath(path)
            glow_col = QColor(glow_hex)
            glow_col.setAlpha(42 if t.is_dark else 24)
            rg = QRadialGradient(QPointF(card.left() + card.width() * 0.22, card.top() + 18), max(160.0, card.width() * 0.72))
            rg.setColorAt(0.0, glow_col)
            rg.setColorAt(1.0, QColor(0, 0, 0, 0))
            p.fillRect(card, rg)
            p.restore()

        # Almost-invisible edge rim matching deep obsidian frosted glass
        outer_border = QColor(255, 255, 255, 11 if blur_active else 26) if t.is_dark else QColor(0, 0, 0, 14 if blur_active else 24)
        p.setPen(QPen(outer_border, 1.0))
        p.drawPath(path)
        if not blur_active:
            inner = QPainterPath()
            inner.addRoundedRect(card.adjusted(1.0, 1.0, -1.0, -1.0), max(2.0, self._radius - 1.0), max(2.0, self._radius - 1.0))
            highlight = qcolor(t.specular_top)
            highlight.setAlpha(28 if t.is_dark else 100)
            clear = QColor(highlight)
            clear.setAlpha(0)
            rim = QLinearGradient(card.left(), card.top(), card.left(), card.bottom())
            rim.setColorAt(0.0, highlight)
            rim.setColorAt(0.55, clear)
            p.setPen(QPen(QBrush(rim), 1.0))
            p.drawPath(inner)
        p.end()

    def smooth_adjust_size(self, duration_ms: int = 150) -> None:
        """Resize cleanly when async content arrives (avoids DWM Acrylic swapchain stutter)."""
        if self.layout() is not None:
            self.layout().activate()
        target_h = max(self.minimumHeight(), self.sizeHint().height())
        if (
            self._enable_blur
            or not self.isVisible()
            or abs(self.height() - target_h) < 4
            or scaled_ms(duration_ms) <= 0
        ):
            self.adjustSize()
            return
        animate_height(self, target_h, duration_ms=duration_ms)

    def _stop_anims(self) -> None:
        if self._anim_group is not None:
            try:
                self._anim_group.finished.disconnect()
            except (TypeError, RuntimeError):
                pass
            try:
                self._anim_group.stop()
                self._anim_group.deleteLater()
            except RuntimeError:
                pass
            self._anim_group = None

    def _animate_open(self, start_pos: QPoint, end_pos: QPoint, open_ms: int = 165) -> None:
        """Crisp zero-lag open transition (OutExpo momentum, zero bounce, zero Acrylic stall)."""
        self._stop_anims()
        dur_p = scaled_ms(open_ms)
        dur_o = scaled_ms(int(open_ms * 0.80))
        if dur_p <= 0 or dur_o <= 0:
            self.move(end_pos)
            self.setWindowOpacity(1.0)
            return
        group = QParallelAnimationGroup(self)
        # On Windows 11, animating windowOpacity < 1.0 breaks DWM Acrylic (turns black).
        if not self._enable_blur:
            anim_o = QPropertyAnimation(self, b"windowOpacity", group)
            anim_o.setDuration(dur_o)
            anim_o.setStartValue(0.0)
            anim_o.setEndValue(1.0)
            anim_o.setEasingCurve(QEasingCurve.Type.OutCubic)
            group.addAnimation(anim_o)

        anim_p = QPropertyAnimation(self, b"pos", group)
        anim_p.setDuration(dur_p)
        anim_p.setStartValue(start_pos)
        anim_p.setEndValue(end_pos)
        anim_p.setEasingCurve(QEasingCurve.Type.OutExpo)
        group.addAnimation(anim_p)
        self._anim_group = group

        def _done() -> None:
            if self._anim_group is group:
                self._anim_group = None

        group.finished.connect(_done)
        group.start()

    def _check_outside_click(self) -> None:
        if self._closing or not self.isVisible():
            self._outside_timer.stop()
            return
        if self._suspend_dismiss:
            return
        down = bool((_user32.GetAsyncKeyState(VK_LBUTTON) & 0x8000) or (_user32.GetAsyncKeyState(VK_RBUTTON) & 0x8000))
        if down and not self._prev_btn_down:
            pos = QCursor.pos()
            if not self.frameGeometry().contains(pos) and not self._anchor_rect.contains(pos):
                self._prev_btn_down = down
                self.close()
                return
        self._prev_btn_down = down

    def show_below(self, anchor: QWidget, center: bool = False) -> None:
        """Position cleanly beneath `anchor`, apply optional DWM blur & animate smoothly in."""
        self.adjustSize()
        anchor_global = anchor.mapToGlobal(QPoint(0, 0))
        self._anchor_rect = QRect(anchor_global, anchor.size())

        screen = QGuiApplication.screenAt(anchor_global) or QGuiApplication.primaryScreen()
        geo: QRect = screen.availableGeometry() if screen else QRect(0, 0, 1920, 1080)

        bottom_pos = anchor.mapToGlobal(QPoint(0, anchor.height()))
        sp = self._shadow_pad
        if center:
            target_x = bottom_pos.x() + (anchor.width() - self.width()) // 2
        else:
            target_x = bottom_pos.x() + anchor.width() - self.width() + sp

        target_x = max(geo.left() + 6, min(geo.right() - self.width() - 6, target_x))
        target_y = bottom_pos.y() + 8 - sp
        max_y = geo.bottom() - self.height() - 6
        if max_y >= geo.top() + 4:
            target_y = min(target_y, max_y)
        target_y = max(geo.top() + 2 - sp, target_y)
        end_pos = QPoint(target_x, target_y)
        start_pos = QPoint(target_x, target_y - (8 if self._enable_blur else 12))
        self._end_pos = end_pos

        self._stop_anims()
        self._closing = False
        self._animating_out = False
        self._allow_immediate_close = False

        dur_open = scaled_ms(165)
        self.move(start_pos if dur_open > 0 else end_pos)
        if not self._enable_blur:
            self.setWindowOpacity(0.0 if dur_open > 0 else 1.0)
        # Apply rounded corners + Acrylic before show() so frame 1 never flashes unblurred.
        self._apply_backdrop(screen)
        self.show()
        self.raise_()
        self.activateWindow()

        self._prev_btn_down = bool(
            (_user32.GetAsyncKeyState(VK_LBUTTON) & 0x8000) or (_user32.GetAsyncKeyState(VK_RBUTTON) & 0x8000)
        )
        self._outside_timer.start()
        self._animate_open(start_pos, end_pos, open_ms=165)

    def _apply_backdrop(self, screen) -> None:
        if not self._enable_blur:
            return
        hwnd = int(self.winId())
        if not self._rounded_applied:
            dpr = float(screen.devicePixelRatio()) if screen else 1.0
            set_window_rounded_region(hwnd, self.width(), self.height(), self._radius, dpr)
            self._rounded_applied = True
        blur = 100 if self._glass_blur is None else self._glass_blur
        tint = self.tokens.popup_blur_alpha if self._glass_opacity is None else self._glass_opacity
        apply_acrylic_blur(hwnd, self.tokens.popup_bg_rgb, tint, blur)

    def keyPressEvent(self, event) -> None:  # type: ignore[override]
        if event.key() == Qt.Key.Key_Escape:
            self.close()
            event.accept()
            return
        super().keyPressEvent(event)

    def resizeEvent(self, event) -> None:  # type: ignore[override]
        super().resizeEvent(event)
        # DWM DWMWCP_ROUND tracks window resizes automatically in hardware; avoid flushing SetWindowRgn per frame.
        if self._enable_blur and self.isVisible() and not self._rounded_applied:
            screen = QGuiApplication.screenAt(self.pos()) or QGuiApplication.primaryScreen()
            dpr = float(screen.devicePixelRatio()) if screen else 1.0
            set_window_rounded_region(int(self.winId()), self.width(), self.height(), self._radius, dpr)
            self._rounded_applied = True

    def changeEvent(self, event) -> None:  # type: ignore[override]
        if (
            event.type() == QEvent.Type.ActivationChange
            and not self.isActiveWindow()
            and self.isVisible()
            and not self._closing
            and not self._suspend_dismiss
        ):
            if self._anchor_rect.contains(QCursor.pos()):
                super().changeEvent(event)
                return
            self.close()
        super().changeEvent(event)

    def hideEvent(self, event) -> None:  # type: ignore[override]
        self._outside_timer.stop()
        if not self._animating_out:
            self._stop_anims()
            if not self._closing:
                self._closing = True
                self.closed.emit()
        super().hideEvent(event)

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self._outside_timer.stop()
        if self._allow_immediate_close or scaled_ms(100) <= 0 or not self.isVisible():
            self._stop_anims()
            if not self._closing:
                self._closing = True
                self.closed.emit()
            super().closeEvent(event)
            return

        if self._animating_out:
            event.ignore()
            return

        # Smooth responsive macOS exit (instant start on frame 1, gentle glide up + dissolve)
        self._closing = True
        self._animating_out = True
        self.closed.emit()
        self._stop_anims()
        event.ignore()

        dur = scaled_ms(105)
        group = QParallelAnimationGroup(self)

        if not self._enable_blur:
            anim_o = QPropertyAnimation(self, b"windowOpacity", group)
            anim_o.setDuration(dur)
            anim_o.setStartValue(self.windowOpacity())
            anim_o.setEndValue(0.0)
            anim_o.setEasingCurve(QEasingCurve.Type.OutCubic)
            group.addAnimation(anim_o)

        anim_p = QPropertyAnimation(self, b"pos", group)
        anim_p.setDuration(dur)
        anim_p.setStartValue(self.pos())
        anim_p.setEndValue(QPoint(self.pos().x(), self.pos().y() - 6))
        anim_p.setEasingCurve(QEasingCurve.Type.OutCubic)
        group.addAnimation(anim_p)
        self._anim_group = group

        def _finish() -> None:
            if self._anim_group is group:
                self._anim_group = None
            self.hide()
            self._allow_immediate_close = True
            self._animating_out = False
            self.close()

        group.finished.connect(_finish)
        group.start()
