"""Base frosted macOS-style rounded glass popup with smooth hardware opacity+slide."""

from __future__ import annotations

from PyQt6.QtCore import QEasingCurve, QPoint, QPropertyAnimation, QRect, QRectF, Qt, pyqtSignal
from PyQt6.QtGui import QColor, QGuiApplication, QPainter, QPainterPath, QPen
from PyQt6.QtWidgets import QVBoxLayout, QWidget

from winbar.theme import MacThemeTokens


class MacPopup(QWidget):
    """Frameless rounded glass card using hardware-composited opacity animation."""

    closed = pyqtSignal()

    def __init__(self, theme_tokens: MacThemeTokens, width: int = 310, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.tokens = theme_tokens
        self._radius = 14
        self._anim_opacity: QPropertyAnimation | None = None
        self._anim_pos: QPropertyAnimation | None = None

        self.setWindowFlags(
            Qt.WindowType.Popup
            | Qt.WindowType.FramelessWindowHint
            | Qt.WindowType.NoDropShadowWindowHint
            | Qt.WindowType.WindowStaysOnTopHint
        )
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.setAttribute(Qt.WidgetAttribute.WA_DeleteOnClose, True)
        self.setFixedWidth(width)

        self._root_layout = QVBoxLayout(self)
        self._root_layout.setContentsMargins(14, 14, 14, 14)
        self._root_layout.setSpacing(10)

    @property
    def body(self) -> QVBoxLayout:
        return self._root_layout

    def apply_theme(self, tokens: MacThemeTokens) -> None:
        self.tokens = tokens
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = QRectF(self.rect()).adjusted(0.75, 0.75, -0.75, -0.75)

        path = QPainterPath()
        path.addRoundedRect(rect, self._radius, self._radius)

        if self.tokens.is_dark:
            bg = QColor(34, 34, 40, 238)
            border = QColor(255, 255, 255, 42)
        else:
            bg = QColor(248, 248, 252, 244)
            border = QColor(0, 0, 0, 28)

        p.fillPath(path, bg)
        p.setPen(QPen(border, 1.0))
        p.drawPath(path)
        p.end()

    def _stop_anims(self) -> None:
        for anim in (self._anim_opacity, self._anim_pos):
            if anim is not None:
                anim.stop()
                anim.deleteLater()
        self._anim_opacity = None
        self._anim_pos = None

    def show_below(self, anchor: QWidget, center: bool = False) -> None:
        """Position cleanly beneath `anchor`, clamped to screen bounds, with silky reveal."""
        self.adjustSize()
        anchor_global = anchor.mapToGlobal(QPoint(0, 0))
        screen = QGuiApplication.screenAt(anchor_global) or QGuiApplication.primaryScreen()
        geo: QRect = screen.geometry() if screen else QRect(0, 0, 1920, 1080)

        bottom_pos = anchor.mapToGlobal(QPoint(0, anchor.height()))
        if center:
            target_x = bottom_pos.x() + (anchor.width() - self.width()) // 2
        else:
            target_x = bottom_pos.x() + anchor.width() - self.width()

        target_x = max(geo.left() + 8, min(geo.right() - self.width() - 8, target_x))
        target_y = bottom_pos.y() + 6
        end_pos = QPoint(target_x, target_y)
        start_pos = QPoint(target_x, target_y - 6)

        self._stop_anims()
        self.move(start_pos)
        self.setWindowOpacity(0.0)
        self.show()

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

    def hideEvent(self, event) -> None:  # type: ignore[override]
        self._stop_anims()
        self.closed.emit()
        super().hideEvent(event)

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self._stop_anims()
        self.closed.emit()
        super().closeEvent(event)
