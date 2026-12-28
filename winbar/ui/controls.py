"""Custom-painted Liquid Glass controls with smooth, zero-idle-CPU animations."""

from __future__ import annotations

import math

from PyQt6.QtCore import (
    QEasingCurve,
    QPointF,
    QPropertyAnimation,
    QRectF,
    Qt,
    QTimer,
    pyqtProperty,
    pyqtSignal,
)
from PyQt6.QtGui import (
    QColor,
    QFont,
    QLinearGradient,
    QPainter,
    QPainterPath,
    QPen,
)
from PyQt6.QtWidgets import QCheckBox, QFrame, QSlider, QTabBar, QWidget

from winbar.icons import render_svg_pixmap
from winbar.theme import MacThemeTokens, RADIUS_CARD, RADIUS_CONTROL, RADIUS_PILL, blend_colors, qcolor
from winbar.ui.motion import scaled_ms


def _draw_focus_ring(p: QPainter, widget: QWidget, tokens: MacThemeTokens | None, radius: float = 5.0) -> None:
    if not widget.hasFocus():
        return
    ring_color = qcolor(tokens.focus_ring) if tokens else QColor("#0A84FF")
    p.setPen(QPen(ring_color, 2.0))
    p.setBrush(Qt.BrushStyle.NoBrush)
    p.drawRoundedRect(QRectF(widget.rect()).adjusted(1.0, 1.0, -1.0, -1.0), radius, radius)


def _accent_gradient(rect: QRectF, tokens: MacThemeTokens, horizontal: bool = True) -> QLinearGradient:
    if horizontal:
        g = QLinearGradient(rect.left(), rect.center().y(), rect.right(), rect.center().y())
    else:
        g = QLinearGradient(rect.left(), rect.top(), rect.right(), rect.bottom())
    g.setColorAt(0.0, QColor(tokens.accent_blue))
    g.setColorAt(1.0, QColor(tokens.accent_secondary))
    return g


class GlassCard(QFrame):
    """Translucent card with vertical sheen, delicate border & top-edge specular rim."""

    def __init__(
        self,
        tokens: MacThemeTokens,
        radius: int = RADIUS_CARD,
        elevated: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._tokens = tokens
        self._radius = radius
        self._elevated = elevated
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        t = self._tokens
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
        path = QPainterPath()
        path.addRoundedRect(rect, self._radius, self._radius)

        fill = qcolor(t.surface_card_elevated if self._elevated else t.surface_card)
        border = qcolor(t.border_strong if self._elevated else t.border_subtle)

        p.fillPath(path, fill)
        p.setPen(QPen(border, 1.0))
        p.drawPath(path)
        _draw_focus_ring(p, self, t, radius=min(self._radius, RADIUS_CONTROL))
        p.end()


class IconBadge(QWidget):
    """Circular or rounded-square icon badge with active accent gradient fill."""

    def __init__(
        self,
        icon_name: str,
        tokens: MacThemeTokens,
        size: int = 28,
        active: bool = False,
        circular: bool = True,
        tint_hex: str | None = None,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._icon = icon_name
        self._tokens = tokens
        self._size = size
        self._active = active
        self._circular = circular
        self._tint = tint_hex
        self.setFixedSize(size, size)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)

    def set_state(self, active: bool, icon_name: str | None = None, tokens: MacThemeTokens | None = None) -> None:
        self._active = active
        if icon_name is not None:
            self._icon = icon_name
        if tokens is not None:
            self._tokens = tokens
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        t = self._tokens
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)
        rect = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
        r = rect.height() / 2.0 if self._circular else max(6.0, rect.height() * 0.28)
        path = QPainterPath()
        path.addRoundedRect(rect, r, r)

        if self._tint:
            tc = QColor(self._tint)
            if self._active:
                p.fillPath(path, tc)
                icon_col = "#FFFFFF"
            else:
                tc.setAlpha(40 if t.is_dark else 28)
                p.fillPath(path, tc)
                icon_col = self._tint
        elif self._active:
            p.fillPath(path, _accent_gradient(rect, t, horizontal=False))
            icon_col = "#FFFFFF"
        else:
            bg = QColor("#4A4A4D") if t.is_dark else QColor(0, 0, 0, 22)
            p.fillPath(path, bg)
            icon_col = "#E5E5EA" if t.is_dark else t.fg

        isz = int(round(self._size * 0.52))
        pm = render_svg_pixmap(self._icon, icon_col, isz, 2.0)
        p.drawPixmap(int((self.width() - isz) / 2), int((self.height() - isz) / 2), isz, isz, pm)
        _draw_focus_ring(p, self, t)
        p.end()


class ToggleSwitch(QCheckBox):
    """Animated macOS pill switch with spring knob glide and gradient active track."""


    def __init__(self, checked: bool = False, tokens: MacThemeTokens | None = None, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        QCheckBox.setChecked(self, bool(checked))
        self._tokens = tokens
        self._pos = 1.0 if self._checked else 0.0
        self._pressed = False
        self.setFixedSize(40, 22)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self._anim = QPropertyAnimation(self, b"knobPos", self)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.toggled.connect(lambda checked: self._animate_to(1.0 if checked else 0.0))

    def get_knob_pos(self) -> float:
        return self._pos

    def set_knob_pos(self, v: float) -> None:
        self._pos = v
        self.update()

    knobPos = pyqtProperty(float, get_knob_pos, set_knob_pos)

    @property
    def _checked(self) -> bool:
        return QCheckBox.isChecked(self)

    def hitButton(self, pos) -> bool:
        return self.rect().contains(pos)

    def setChecked(self, checked: bool, animate: bool = False) -> None:
        checked = bool(checked)
        if checked == self._checked:
            return
        blocked = self.blockSignals(True)
        QCheckBox.setChecked(self, checked)
        self.blockSignals(blocked)
        if animate:
            self._animate_to(1.0 if checked else 0.0)
        else:
            self._anim.stop()
            self._pos = 1.0 if checked else 0.0
            self.update()

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        self.update()

    def _animate_to(self, target: float) -> None:
        dur = scaled_ms(165)
        self._anim.stop()
        if dur <= 0:
            self._pos = target
            self.update()
            return
        self._anim.setDuration(dur)
        self._anim.setStartValue(self._pos)
        self._anim.setEndValue(target)
        self._anim.setEasingCurve(QEasingCurve.Type.OutBack)
        self._anim.start()

    def mousePressEvent(self, event) -> None:
        self._pressed = event.button() == Qt.MouseButton.LeftButton
        super().mousePressEvent(event)
        self.update()

    def mouseReleaseEvent(self, event) -> None:
        self._pressed = False
        super().mouseReleaseEvent(event)
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        is_dark = self._tokens.is_dark if self._tokens else True
        # Authentic macOS toggle: Apple Green (#30D158) ON, neutral grey (#48484A) OFF
        c_on = QColor(self._tokens.accent_green) if self._tokens else QColor("#30D158")
        c_off = QColor("#4A4A4C") if is_dark else QColor("#D1D1D6")
        t_clamped = max(0.0, min(1.0, self._pos))

        rect = QRectF(0.5, 0.5, self.width() - 1.0, self.height() - 1.0)
        r = rect.height() / 2.0
        track = QPainterPath()
        track.addRoundedRect(rect, r, r)
        p.fillPath(track, blend_colors(c_off, c_on, t_clamped))

        pad = 2.0
        base_d = rect.height() - pad * 2.0
        knob_w = base_d + (3.0 if self._pressed else 0.0)
        travel = rect.width() - pad * 2.0 - knob_w
        kx = rect.left() + pad + max(-1.0, min(travel + 1.0, travel * self._pos))
        ky = rect.top() + pad

        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor(0, 0, 0, 48))
        p.drawRoundedRect(QRectF(kx, ky + 1.0, knob_w, base_d), base_d / 2.0, base_d / 2.0)

        p.setBrush(QColor("#FFFFFF"))
        p.drawRoundedRect(QRectF(kx, ky, knob_w, base_d), base_d / 2.0, base_d / 2.0)
        _draw_focus_ring(p, self, self._tokens, radius=6.0)
        p.end()


class CapsuleSlider(QSlider):
    """Authentic macOS Control Center pill slider with embedded icon & zero CSS clipping."""

    icon_clicked = pyqtSignal()

    def __init__(
        self,
        value: int,
        min_v: int,
        max_v: int,
        tokens: MacThemeTokens,
        icon_name: str | None = None,
        height: int = 28,
        flat_pill: bool = False,
        clickable_icon: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(Qt.Orientation.Horizontal, parent)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self._min = min_v
        self._max = max(min_v + 1, max_v)
        self.setRange(self._min, self._max)
        QSlider.setValue(self, value)
        self.setAccessibleName("Brightness" if icon_name == "brightness" else "Volume")
        self._tokens = tokens
        self._icon = icon_name
        self._flat_pill = flat_pill
        self._clickable_icon = clickable_icon
        self._dragging = False
        self._hovered = False
        self.setFixedHeight(height)
        self.setMinimumWidth(90)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setMouseTracking(True)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)

    @property
    def _val(self) -> int:
        return QSlider.value(self)

    @_val.setter
    def _val(self, value: int) -> None:
        QSlider.setValue(self, value)

    def setValue(self, value: int) -> None:
        blocked = self.blockSignals(True)
        QSlider.setValue(self, value)
        self.blockSignals(blocked)
        self.update()

    def set_icon(self, icon_name: str | None) -> None:
        if self._icon != icon_name:
            self._icon = icon_name
            self.update()

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        self.update()

    def _val_from_x(self, x: float) -> int:
        if self.width() <= 0:
            return self._val
        r = max(0.0, min(1.0, x / self.width()))
        return int(round(self._min + r * (self._max - self._min)))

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
            if self._clickable_icon and self._icon and event.position().x() <= self.height() + 4:
                self.icon_clicked.emit()
                event.accept()
                return
            self.setFocus(Qt.FocusReason.MouseFocusReason)
            self._dragging = True
            nv = self._val_from_x(event.position().x())
            if nv != self._val:
                self._val = nv
            self.update()

    def mouseMoveEvent(self, event) -> None:  # type: ignore[override]
        if self._dragging:
            nv = self._val_from_x(event.position().x())
            if nv != self._val:
                self._val = nv
            self.update()

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        if self._dragging and event.button() == Qt.MouseButton.LeftButton:
            self._dragging = False
            self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        t = self._tokens
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)

        rect = QRectF(0.5, 0.5, self.width() - 1.0, self.height() - 1.0)
        rad = rect.height() / 2.0
        clip = QPainterPath()
        clip.addRoundedRect(rect, rad, rad)

        # Flat pill track matching Control Center reference or classic macOS slider
        track_bg = QColor(255, 255, 255, 22) if (t.is_dark and self._flat_pill) else (QColor("#4A4A4D") if t.is_dark else QColor(0, 0, 0, 30))
        p.fillPath(clip, track_bg)

        ratio = (self._val - self._min) / float(self._max - self._min)
        usable = max(1.0, rect.width() - rect.height())
        tip_cx = rect.left() + rad + usable * ratio

        p.save()
        p.setClipPath(clip)
        if ratio > 0.0 or (self._flat_pill and self._icon):
            fw = min(rect.width(), (tip_cx - rect.left()) + rad)
            if self._flat_pill and self._icon:
                fw = max(fw, rect.height())
            fill_rect = QRectF(rect.left(), rect.top(), fw, rect.height())
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor("#F2F3F7") if (t.is_dark and self._flat_pill) else (QColor("#E5E5EA") if t.is_dark else QColor("#FFFFFF")))
            p.drawRoundedRect(fill_rect, rad, rad)
        p.restore()

        p.setPen(QPen(QColor(255, 255, 255, 18) if t.is_dark else QColor(0, 0, 0, 22), 1.0))
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.drawPath(clip)

        # Classic thumb only when not flat_pill (reference Control Center uses clean pure pill bars)
        if not self._flat_pill:
            d = rect.height() - 1.0
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor(0, 0, 0, 56))
            p.drawEllipse(QRectF(tip_cx - d / 2.0 - 0.5, (self.height() - d) / 2.0 + 0.5, d, d))
            p.setPen(QPen(QColor(0, 0, 0, 28), 0.7))
            p.setBrush(QColor("#FFFFFF"))
            p.drawEllipse(QRectF(tip_cx - d / 2.0, (self.height() - d) / 2.0, d, d))

        # Embedded icon inside the left end of the pill
        if self._icon:
            isz = max(13, int(rect.height() * 0.50))
            if self._flat_pill:
                ic_color = "#1C1C22"
                ix = int(rect.left() + (rect.height() - isz) / 2.0)
            else:
                ic_color = "#6E6E73" if ratio > 0.08 else ("#FFFFFF" if t.is_dark else "#6E6E73")
                ix = int(rect.left() + 7)
            pm = render_svg_pixmap(self._icon, ic_color, isz, 2.0)
            p.drawPixmap(ix, int((self.height() - isz) / 2), isz, isz, pm)

        _draw_focus_ring(p, self, t, radius=6.0)
        p.end()


class PrecisionSlider(QSlider):
    """Sleek thin macOS Settings slider with accent gradient track & glowing hover halo."""


    def __init__(
        self,
        value: int,
        min_v: int,
        max_v: int,
        tokens: MacThemeTokens,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(Qt.Orientation.Horizontal, parent)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self._min = min_v
        self._max = max(min_v + 1, max_v)
        self.setRange(self._min, self._max)
        QSlider.setValue(self, value)
        self.setAccessibleName("Value")
        self._tokens = tokens
        self._dragging = False
        self._hovered = False
        self.setFixedHeight(22)
        self.setMinimumWidth(110)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setMouseTracking(True)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)

    @property
    def _val(self) -> int:
        return QSlider.value(self)

    @_val.setter
    def _val(self, value: int) -> None:
        QSlider.setValue(self, value)

    def setValue(self, value: int) -> None:
        blocked = self.blockSignals(True)
        QSlider.setValue(self, value)
        self.blockSignals(blocked)
        self.update()

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        self.update()

    def _val_from_x(self, x: float) -> int:
        usable = max(1.0, self.width() - 16.0)
        r = max(0.0, min(1.0, (x - 8.0) / usable))
        return int(round(self._min + r * (self._max - self._min)))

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
            if self._clickable_icon and self._icon and event.position().x() <= self.height() + 4:
                self.icon_clicked.emit()
                event.accept()
                return
            self.setFocus(Qt.FocusReason.MouseFocusReason)
            self._dragging = True
            nv = self._val_from_x(event.position().x())
            if nv != self._val:
                self._val = nv
            self.update()

    def mouseMoveEvent(self, event) -> None:  # type: ignore[override]
        if self._dragging:
            nv = self._val_from_x(event.position().x())
            if nv != self._val:
                self._val = nv
            self.update()

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        if self._dragging and event.button() == Qt.MouseButton.LeftButton:
            self._dragging = False
            self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        t = self._tokens
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        cy = self.height() / 2.0
        th = 4.0
        left = 8.0
        usable = max(1.0, self.width() - 16.0)
        ratio = (self._val - self._min) / float(self._max - self._min)
        kx = left + usable * ratio

        # Exact macOS System Settings slider: subtle dark track + solid Apple Blue fill & thumb
        track_rect = QRectF(left, cy - th / 2.0, usable, th)
        p.setPen(QPen(QColor(255, 255, 255, 26) if t.is_dark else QColor(0, 0, 0, 20), 0.7))
        p.setBrush(QColor("#3E3E40") if t.is_dark else QColor("#D1D1D6"))
        p.drawRoundedRect(track_rect, th / 2.0, th / 2.0)

        fill_rect = QRectF(left, cy - th / 2.0, max(th, usable * ratio), th)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor(t.accent_blue))
        p.drawRoundedRect(fill_rect, th / 2.0, th / 2.0)

        kr = 7.2 if self._dragging else 6.5
        p.setBrush(QColor(0, 0, 0, 48))
        p.drawEllipse(QPointF(kx, cy + 0.8), kr, kr)
        p.setBrush(QColor(t.accent_blue))
        p.drawEllipse(QPointF(kx, cy), kr, kr)
        _draw_focus_ring(p, self, t, radius=5.0)
        p.end()


class SegmentedControl(QTabBar):
    """Native accessible tabs styled as a compact segmented selector."""

    selectionChanged = pyqtSignal(str)

    def __init__(self, options: list[tuple[str, str]], selected_key: str,
                 tokens: MacThemeTokens, height: int = 28, parent=None) -> None:
        super().__init__(parent)
        self._options = list(options)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.setAccessibleName("View")
        self.setExpanding(True)
        self.setDrawBase(False)
        self.setFixedHeight(height)
        for _key, label in options:
            self.addTab(label)
        self.set_selected(selected_key)
        self.currentChanged.connect(lambda index: self.selectionChanged.emit(self.current_key()))
        self.set_tokens(tokens)

    def current_key(self) -> str:
        index = self.currentIndex()
        return self._options[index][0] if 0 <= index < len(self._options) else ""

    def set_selected(self, key: str, animate: bool = False) -> None:
        for index, (candidate, _) in enumerate(self._options):
            if candidate == key:
                blocked = self.blockSignals(True)
                self.setCurrentIndex(index)
                self.blockSignals(blocked)
                return

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        selected = "rgba(255, 255, 255, 0.22)" if tokens.is_dark else "#FFFFFF"
        self.setStyleSheet(
            f"QTabBar {{ background: {tokens.tile_bg}; border-radius: {RADIUS_CONTROL}px; padding: 2px; }}"
            f"QTabBar::tab {{ color: {tokens.fg_muted}; background: transparent; padding: 4px 10px; border-radius: {RADIUS_PILL}px; }}"
            f"QTabBar::tab:hover:!selected {{ background: {tokens.pill_hover}; color: {tokens.fg}; }}"
            f"QTabBar::tab:selected {{ background: {selected}; color: {tokens.fg}; }}"
            f"QTabBar::tab:focus {{ border: 2px solid {tokens.focus_ring}; }}"
            f"QTabBar::tab:disabled {{ color: {tokens.text_disabled}; }}"
        )



class EqualizerBars(QWidget):
    """3-bar smooth animated audio visualizer (strictly paused at 0% CPU when not playing)."""

    def __init__(self, tokens: MacThemeTokens, bar_count: int = 3, width: int = 14, height: int = 14, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._tokens = tokens
        self._bars = bar_count
        self._playing = False
        self._phase = 0.0
        self._color_override: str | None = None
        self.setFixedSize(width, height)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)

        self._timer = QTimer(self)
        self._timer.setInterval(60)  # ~16 fps subtle ambient motion
        self._timer.timeout.connect(self._tick)

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        self.update()

    def set_color(self, hex_color: str | None) -> None:
        self._color_override = hex_color
        self.update()

    def set_playing(self, playing: bool) -> None:
        if playing == self._playing:
            return
        self._playing = playing
        if playing and self.isVisible():
            self._timer.start()
        else:
            self._timer.stop()
        self.update()

    def showEvent(self, event) -> None:  # type: ignore[override]
        super().showEvent(event)
        if self._playing:
            self._timer.start()

    def hideEvent(self, event) -> None:  # type: ignore[override]
        self._timer.stop()
        super().hideEvent(event)

    def _tick(self) -> None:
        self._phase += 0.34
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        col = QColor(self._color_override) if self._color_override else QColor(self._tokens.accent_blue)
        if not self._playing:
            col.setAlpha(155)
        p.setBrush(col)
        p.setPen(Qt.PenStyle.NoPen)

        gap = 2.0
        bw = max(2.0, (self.width() - gap * (self._bars - 1)) / self._bars)
        h_max = float(self.height()) - 2.0
        for i in range(self._bars):
            if self._playing:
                wave = 0.5 + 0.5 * math.sin(self._phase + i * 1.35)
                bh = max(3.0, 3.0 + wave * (h_max - 3.0))
            else:
                bh = 3.5 + (i % 2) * 2.5
            x = i * (bw + gap)
            y = (self.height() - bh) / 2.0 if not self._playing else (self.height() - 1.0 - bh)
            p.drawRoundedRect(QRectF(x, y, bw, bh), bw / 2.0, bw / 2.0)
        _draw_focus_ring(p, self, self._tokens)
        p.end()


class RingGauge(QWidget):
    """Smooth animated circular ring gauge for CPU / RAM / Disk readouts."""

    def __init__(self, label: str, value: float, color_hex: str, tokens: MacThemeTokens, size: int = 70, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._label = label
        self._target = max(0.0, min(100.0, value))
        self._shown = 0.0
        self._color = QColor(color_hex)
        self._tokens = tokens
        self.setFixedSize(size, size + 16)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)

        self._anim = QPropertyAnimation(self, b"gaugeVal", self)
        self._anim.setDuration(scaled_ms(480) or 1)
        self._anim.setStartValue(0.0)
        self._anim.setEndValue(self._target)
        self._anim.setEasingCurve(QEasingCurve.Type.OutCubic)
        if scaled_ms(480) > 0:
            self._anim.start()
        else:
            self._shown = self._target

    def get_val(self) -> float:
        return self._shown

    def set_val(self, v: float) -> None:
        self._shown = v
        self.update()

    gaugeVal = pyqtProperty(float, get_val, set_val)

    def set_value(self, value: float) -> None:
        self._target = max(0.0, min(100.0, value))
        dur = scaled_ms(320)
        self._anim.stop()
        if dur <= 0:
            self._shown = self._target
            self.update()
            return
        self._anim.setDuration(dur)
        self._anim.setStartValue(self._shown)
        self._anim.setEndValue(self._target)
        self._anim.start()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        t = self._tokens
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        sz = float(self.width())
        ring_rect = QRectF(8.0, 6.0, sz - 16.0, sz - 16.0)
        stroke = 6.0

        track = QColor(255, 255, 255, 28) if t.is_dark else QColor(0, 0, 0, 22)
        p.setPen(QPen(track, stroke, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.drawArc(ring_rect, 0, 360 * 16)

        span = int(-round((self._shown / 100.0) * 360.0 * 16))
        if span != 0:
            p.setPen(QPen(self._color, stroke, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
            p.drawArc(ring_rect, 90 * 16, span)

        f = QFont()
        f.setPixelSize(13)
        f.setWeight(QFont.Weight.DemiBold)
        f.setHintingPreference(QFont.HintingPreference.PreferDefaultHinting)
        p.setFont(f)
        p.setPen(QColor(t.fg))
        p.drawText(ring_rect, Qt.AlignmentFlag.AlignCenter, f"{int(round(self._shown))}%")

        f2 = QFont()
        f2.setPixelSize(11)
        f2.setWeight(QFont.Weight.Medium)
        f2.setHintingPreference(QFont.HintingPreference.PreferDefaultHinting)
        p.setFont(f2)
        p.setPen(qcolor(t.fg_muted))
        p.drawText(QRectF(0, self.height() - 18, self.width(), 16), Qt.AlignmentFlag.AlignCenter, self._label)
        _draw_focus_ring(p, self, t)
        p.end()


class SparklineChart(QWidget):
    """Smooth live cubic-curve area sparkline for Network Traffic & System Stats."""

    def __init__(self, values: list[float], color_hex: str, tokens: MacThemeTokens, height: int = 44, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._values = list(values) if values else [0.0, 0.0]
        self._color = QColor(color_hex)
        self._tokens = tokens
        self.setFixedHeight(height)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)

    def push_value(self, v: float) -> None:
        self._values.append(max(0.0, float(v)))
        if len(self._values) > 28:
            self._values = self._values[-28:]
        self.update()

    def set_values(self, values: list[float]) -> None:
        self._values = list(values) if len(values) >= 2 else [0.0, 0.0]
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        if len(self._values) < 2:
            return
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        w, h = float(self.width()), float(self.height())
        pad_y = 4.0
        vmax = max(1.0, max(self._values))
        step_x = w / float(len(self._values) - 1)
        pts = [QPointF(i * step_x, h - pad_y - (v / vmax) * (h - pad_y * 2.0)) for i, v in enumerate(self._values)]

        line_path = QPainterPath(pts[0])
        for i in range(1, len(pts)):
            mid_x = (pts[i - 1].x() + pts[i].x()) / 2.0
            line_path.cubicTo(QPointF(mid_x, pts[i - 1].y()), QPointF(mid_x, pts[i].y()), pts[i])

        fill_path = QPainterPath(line_path)
        fill_path.lineTo(pts[-1].x(), h)
        fill_path.lineTo(pts[0].x(), h)
        fill_path.closeSubpath()

        grad = QLinearGradient(0, 0, 0, h)
        c_top = QColor(self._color)
        c_top.setAlpha(95 if self._tokens.is_dark else 75)
        c_bot = QColor(self._color)
        c_bot.setAlpha(4)
        grad.setColorAt(0.0, c_top)
        grad.setColorAt(1.0, c_bot)
        p.fillPath(fill_path, grad)

        p.setPen(QPen(self._color, 1.8, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap, Qt.PenJoinStyle.RoundJoin))
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.drawPath(line_path)
        _draw_focus_ring(p, self, self._tokens)
        p.end()


class ShimmerBar(QWidget):
    """Subtle animated glass loading bar that auto-stops when hidden."""

    def __init__(self, tokens: MacThemeTokens, height: int = 12, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._tokens = tokens
        self._pos = -0.35
        self.setFixedHeight(height)
        self._timer = QTimer(self)
        self._timer.setInterval(30)
        self._timer.timeout.connect(self._tick)

    def showEvent(self, event) -> None:  # type: ignore[override]
        super().showEvent(event)
        if scaled_ms(100) > 0:
            self._timer.start()

    def hideEvent(self, event) -> None:  # type: ignore[override]
        self._timer.stop()
        super().hideEvent(event)

    def _tick(self) -> None:
        self._pos += 0.045
        if self._pos > 1.35:
            self._pos = -0.35
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = QRectF(0, 0, self.width(), self.height())
        r = rect.height() / 2.0
        base = QColor(255, 255, 255, 20) if self._tokens.is_dark else QColor(0, 0, 0, 14)
        hi = QColor(255, 255, 255, 58) if self._tokens.is_dark else QColor(255, 255, 255, 190)

        g = QLinearGradient(rect.left(), 0, rect.right(), 0)
        g.setColorAt(0.0, base)
        c1 = max(0.0, min(1.0, self._pos - 0.18))
        c2 = max(0.0, min(1.0, self._pos))
        c3 = max(0.0, min(1.0, self._pos + 0.18))
        if c1 > 0.0:
            g.setColorAt(c1, base)
        g.setColorAt(c2, hi)
        if c3 < 1.0:
            g.setColorAt(c3, base)
        g.setColorAt(1.0, base)

        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(g)
        p.drawRoundedRect(rect, r, r)
        _draw_focus_ring(p, self, self._tokens)
        p.end()
