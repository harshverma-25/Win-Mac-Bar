"""Base frosted macOS-style rounded glass popup with layered drop shadow & instant dismiss."""

from __future__ import annotations

import ctypes

from PyQt6.QtCore import QEasingCurve, QEvent, QPoint, QPropertyAnimation, QRect, QRectF, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QBrush, QColor, QCursor, QGuiApplication, QPainter, QPainterPath, QPen
from PyQt6.QtWidgets import QVBoxLayout, QWidget

from winbar.theme import MacThemeTokens, RADIUS_POPUP, get_vibrancy_noise_tile

_user32 = ctypes.windll.user32
_user32.GetAsyncKeyState.argtypes = [ctypes.c_int]
_user32.GetAsyncKeyState.restype = ctypes.c_short

VK_LBUTTON = 0x01
VK_RBUTTON = 0x02


class MacPopup(QWidget):
    """Frameless rounded glass card with soft layered shadow, vibrancy grain & single-click dismiss."""

    closed = pyqtSignal()

    def __init__(self, theme_tokens: MacThemeTokens, width: int = 310, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.tokens = theme_tokens
        self._radius = RADIUS_POPUP
        self._shadow_pad = 10
        self._anim_opacity: QPropertyAnimation | None = None
        self._anim_pos: QPropertyAnimation | None = None
        self._closing = False
        self._anchor_rect = QRect()
        self._prev_btn_down = False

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

        # Lightweight 30ms watcher active ONLY while the popup is visible.
        self._outside_timer = QTimer(self)
        self._outside_timer.setInterval(30)
        self._outside_timer.timeout.connect(self._check_outside_click)

    @property
    def body(self) -> QVBoxLayout:
        return self._root_layout

    def apply_theme(self, tokens: MacThemeTokens) -> None:
        self.tokens = tokens
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)

        sp = self._shadow_pad
        card = QRectF(self.rect()).adjusted(sp, sp, -sp, -sp)

        # Soft layered floating drop shadow (no QGraphicsDropShadowEffect glitches)
        for i in range(sp, 0, -2):
            alpha = int(14 * (1.0 - i / (sp + 2)) ** 1.6)
            if self.tokens.is_dark:
                alpha = int(alpha * 1.45)
            s_path = QPainterPath()
            s_path.addRoundedRect(card.adjusted(-i, -i + 2, i, i + 3), self._radius + i * 0.55, self._radius + i * 0.55)
            p.fillPath(s_path, QColor(0, 0, 0, max(1, alpha)))

        # Rounded frosted glass body
        path = QPainterPath()
        path.addRoundedRect(card, self._radius, self._radius)

        if self.tokens.is_dark:
            bg = QColor(32, 32, 38, 236)
            border = QColor(255, 255, 255, 36)
            inner_glow = QColor(255, 255, 255, 16)
        else:
            bg = QColor(248, 248, 252, 244)
            border = QColor(0, 0, 0, 24)
            inner_glow = QColor(255, 255, 255, 120)

        p.fillPath(path, bg)

        # Subtle vibrancy grain overlay clipped to card
        p.save()
        p.setClipPath(path)
        p.fillRect(card, QBrush(get_vibrancy_noise_tile()))
        p.restore()

        # Crisp outer border + delicate 1px inner hairline highlight
        p.setPen(QPen(border, 1.0))
        p.drawPath(path)
        inner_path = QPainterPath()
        inner_path.addRoundedRect(card.adjusted(1.0, 1.0, -1.0, -1.0), self._radius - 1, self._radius - 1)
        p.setPen(QPen(inner_glow, 1.0))
        p.drawPath(inner_path)

        p.end()

    def _stop_anims(self) -> None:
        for anim in (self._anim_opacity, self._anim_pos):
            if anim is not None:
                anim.stop()
                anim.deleteLater()
        self._anim_opacity = None
        self._anim_pos = None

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
        """Position cleanly beneath `anchor`, activate, and enable instant outside-click dismiss."""
        self.adjustSize()
        anchor_global = anchor.mapToGlobal(QPoint(0, 0))
        self._anchor_rect = QRect(anchor_global, anchor.size())

        screen = QGuiApplication.screenAt(anchor_global) or QGuiApplication.primaryScreen()
        geo: QRect = screen.geometry() if screen else QRect(0, 0, 1920, 1080)

        bottom_pos = anchor.mapToGlobal(QPoint(0, anchor.height()))
        sp = self._shadow_pad
        if center:
            target_x = bottom_pos.x() + (anchor.width() - self.width()) // 2
        else:
            target_x = bottom_pos.x() + anchor.width() - self.width() + sp

        target_x = max(geo.left() + 4, min(geo.right() - self.width() - 4, target_x))
        target_y = bottom_pos.y() + 6 - sp
        end_pos = QPoint(target_x, target_y)
        start_pos = QPoint(target_x, target_y - 6)

        self._stop_anims()
        self._closing = False
        self.move(start_pos)
        self.setWindowOpacity(0.0)
        self.show()
        self.raise_()
        self.activateWindow()

        self._prev_btn_down = bool(
            (_user32.GetAsyncKeyState(VK_LBUTTON) & 0x8000) or (_user32.GetAsyncKeyState(VK_RBUTTON) & 0x8000)
        )
        self._outside_timer.start()

        self._anim_opacity = QPropertyAnimation(self, b"windowOpacity", self)
        self._anim_opacity.setDuration(130)
        self._anim_opacity.setStartValue(0.0)
        self._anim_opacity.setEndValue(1.0)
        self._anim_opacity.setEasingCurve(QEasingCurve.Type.OutCubic)

        self._anim_pos = QPropertyAnimation(self, b"pos", self)
        self._anim_pos.setDuration(150)
        self._anim_pos.setStartValue(start_pos)
        self._anim_pos.setEndValue(end_pos)
        self._anim_pos.setEasingCurve(QEasingCurve.Type.OutCubic)

        self._anim_opacity.start()
        self._anim_pos.start()

    def keyPressEvent(self, event) -> None:  # type: ignore[override]
        if event.key() == Qt.Key.Key_Escape:
            self.close()
            event.accept()
            return
        super().keyPressEvent(event)

    def changeEvent(self, event) -> None:  # type: ignore[override]
        if event.type() == QEvent.Type.ActivationChange and not self.isActiveWindow() and self.isVisible() and not self._closing:
            # If user clicked the same bar icon to toggle it closed, let BarItem.mousePressEvent handle it
            # so it never closes and immediately reopens.
            if self._anchor_rect.contains(QCursor.pos()):
                super().changeEvent(event)
                return
            self.close()
        super().changeEvent(event)

    def hideEvent(self, event) -> None:  # type: ignore[override]
        self._outside_timer.stop()
        self._stop_anims()
        if not self._closing:
            self._closing = True
            self.closed.emit()
        super().hideEvent(event)

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self._outside_timer.stop()
        self._stop_anims()
        if not self._closing:
            self._closing = True
            self.closed.emit()
        super().closeEvent(event)
