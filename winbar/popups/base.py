"""Base Liquid Glass popup shell with DWM blur option, ambient glow & smooth open/close motion."""

from __future__ import annotations

import ctypes

from PyQt6.QtCore import QEasingCurve, QEvent, QParallelAnimationGroup, QPoint, QPointF, QPropertyAnimation, QRect, QRectF, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import (
    QColor,
    QCursor,
    QFont,
    QGuiApplication,
    QPainter,
    QPainterPath,
    QPen,
    QRadialGradient,
)
from PyQt6.QtWidgets import QFrame, QHBoxLayout, QLabel, QVBoxLayout, QWidget

from winbar.appbar import apply_acrylic_blur, set_window_rounded_region
from winbar.theme import MacThemeTokens, RADIUS_POPUP
from winbar.ui.motion import animate_height, scaled_ms

_user32 = ctypes.windll.user32
_user32.GetAsyncKeyState.argtypes = [ctypes.c_int]
_user32.GetAsyncKeyState.restype = ctypes.c_short

VK_LBUTTON = 0x01
VK_RBUTTON = 0x02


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
        self._shadow_pad = 0 if enable_blur else 12
        self._ambient_hex: str | None = None
        self._anim_group: QParallelAnimationGroup | None = None
        self._closing = False
        self._animating_out = False
        self._allow_immediate_close = False
        self._anchor_rect = QRect()
        self._prev_btn_down = False
        self._end_pos = QPoint()

        self.setWindowFlags(
            Qt.WindowType.Tool
            | Qt.WindowType.FramelessWindowHint
            | Qt.WindowType.NoDropShadowWindowHint
            | Qt.WindowType.WindowStaysOnTopHint
        )
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.setAttribute(Qt.WidgetAttribute.WA_DeleteOnClose, True)
        self.setFixedWidth(width + self._shadow_pad * 2)

        sp = self._shadow_pad
        self._root_layout = QVBoxLayout(self)
        self._root_layout.setContentsMargins(sp + 14, sp + 14, sp + 14, sp + 14)
        self._root_layout.setSpacing(10)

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

    def apply_theme(self, tokens: MacThemeTokens) -> None:
        self.tokens = tokens
        self.update()

    def add_divider(self) -> QFrame:
        line = QFrame()
        line.setFixedHeight(1)
        line.setStyleSheet(f"background: {self.tokens.divider}; border: none;")
        self._root_layout.addWidget(line)
        return line

    def add_header(self, title: str, badge_text: str | None = None) -> QHBoxLayout:
        row = QHBoxLayout()
        row.setContentsMargins(0, 0, 0, 0)
        lbl = QLabel(title)
        f = QFont()
        f.setPixelSize(13)
        f.setWeight(QFont.Weight.DemiBold)
        lbl.setFont(f)
        lbl.setStyleSheet(f"color: {self.tokens.fg}; background: transparent;")
        row.addWidget(lbl)
        row.addStretch()
        if badge_text:
            badge = QLabel(badge_text)
            bf = QFont()
            bf.setPixelSize(10)
            bf.setWeight(QFont.Weight.DemiBold)
            badge.setFont(bf)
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

        # Neutral calm macOS dark/light surface (only draw ambient glow if explicitly requested)
        r, g, b = t.popup_bg_rgb
        alpha_top = 0.78 if self._enable_blur else t.popup_alpha
        bg = QColor(r, g, b)
        bg.setAlphaF(alpha_top)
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

        # Outer crisp border + faint inner glass specular bevel (zero neon look)
        outer_border = QColor(255, 255, 255, 32) if t.is_dark else QColor(0, 0, 0, 26)
        p.setPen(QPen(outer_border, 1.0))
        p.drawPath(path)
        inner = QPainterPath()
        inner.addRoundedRect(card.adjusted(1.0, 1.0, -1.0, -1.0), max(2.0, self._radius - 1.0), max(2.0, self._radius - 1.0))
        bevel = QColor(255, 255, 255, 16) if t.is_dark else QColor(255, 255, 255, 115)
        p.setPen(QPen(bevel, 1.0))
        p.drawPath(inner)
        p.end()

    def smooth_adjust_size(self, duration_ms: int = 150) -> None:
        """Smoothly animate popup height when async content arrives (respects reduced motion)."""
        self.layout().activate() if self.layout() is not None else None
        target_h = max(self.minimumHeight(), self.sizeHint().height())
        if not self.isVisible() or abs(self.height() - target_h) < 4 or scaled_ms(duration_ms) <= 0:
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

    def _animate_open(self, start_pos: QPoint, end_pos: QPoint, open_ms: int = 220) -> None:
        """Silky macOS-style synced glide + fade open animation (OutQuint momentum, zero bounce)."""
        self._stop_anims()
        dur_p = scaled_ms(open_ms)
        dur_o = scaled_ms(int(open_ms * 0.78))
        if dur_p <= 0 or dur_o <= 0:
            self.move(end_pos)
            self.setWindowOpacity(1.0)
            return
        group = QParallelAnimationGroup(self)
        anim_o = QPropertyAnimation(self, b"windowOpacity", group)
        anim_o.setDuration(dur_o)
        anim_o.setStartValue(0.0)
        anim_o.setEndValue(1.0)
        anim_o.setEasingCurve(QEasingCurve.Type.OutCubic)

        anim_p = QPropertyAnimation(self, b"pos", group)
        anim_p.setDuration(dur_p)
        anim_p.setStartValue(start_pos)
        anim_p.setEndValue(end_pos)
        anim_p.setEasingCurve(QEasingCurve.Type.OutQuint)

        group.addAnimation(anim_o)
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
        start_pos = QPoint(target_x, target_y - 12)
        self._end_pos = end_pos

        self._stop_anims()
        self._closing = False
        self._animating_out = False
        self._allow_immediate_close = False

        dur_open = scaled_ms(220)
        self.move(start_pos if dur_open > 0 else end_pos)
        self.setWindowOpacity(0.0 if dur_open > 0 else 1.0)
        self.show()
        if self._enable_blur:
            hwnd = int(self.winId())
            dpr = float(screen.devicePixelRatio()) if screen else 1.0
            set_window_rounded_region(hwnd, self.width(), self.height(), self._radius, dpr)
            apply_acrylic_blur(hwnd, self.tokens.popup_bg_rgb, 0.56, 75)
        self.raise_()
        self.activateWindow()

        self._prev_btn_down = bool(
            (_user32.GetAsyncKeyState(VK_LBUTTON) & 0x8000) or (_user32.GetAsyncKeyState(VK_RBUTTON) & 0x8000)
        )
        self._outside_timer.start()
        self._animate_open(start_pos, end_pos, open_ms=220)

    def keyPressEvent(self, event) -> None:  # type: ignore[override]
        if event.key() == Qt.Key.Key_Escape:
            self.close()
            event.accept()
            return
        super().keyPressEvent(event)

    def resizeEvent(self, event) -> None:  # type: ignore[override]
        super().resizeEvent(event)
        if self._enable_blur and self.isVisible():
            screen = QGuiApplication.screenAt(self.pos()) or QGuiApplication.primaryScreen()
            dpr = float(screen.devicePixelRatio()) if screen else 1.0
            set_window_rounded_region(int(self.winId()), self.width(), self.height(), self._radius, dpr)

    def changeEvent(self, event) -> None:  # type: ignore[override]
        if event.type() == QEvent.Type.ActivationChange and not self.isActiveWindow() and self.isVisible() and not self._closing:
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

        dur = scaled_ms(135)
        group = QParallelAnimationGroup(self)

        anim_o = QPropertyAnimation(self, b"windowOpacity", group)
        anim_o.setDuration(dur)
        anim_o.setStartValue(self.windowOpacity())
        anim_o.setEndValue(0.0)
        anim_o.setEasingCurve(QEasingCurve.Type.OutCubic)

        anim_p = QPropertyAnimation(self, b"pos", group)
        anim_p.setDuration(dur)
        anim_p.setStartValue(self.pos())
        anim_p.setEndValue(QPoint(self.pos().x(), self.pos().y() - 8))
        anim_p.setEasingCurve(QEasingCurve.Type.OutCubic)

        group.addAnimation(anim_o)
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
