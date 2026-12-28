"""Motion presets & lightweight zero-idle-CPU animation helpers."""

from __future__ import annotations

from PyQt6.QtCore import QEasingCurve, QPropertyAnimation, Qt
from PyQt6.QtWidgets import QGraphicsOpacityEffect, QWidget

_MOTION_SCALE: dict[str, float] = {
    "expressive": 1.0,
    "crisp": 0.62,
    "reduced": 0.0,
}

_active_mode: str = "expressive"


def set_motion_mode(mode: str) -> None:
    global _active_mode
    _active_mode = mode if mode in _MOTION_SCALE else "expressive"


def get_motion_mode() -> str:
    return _active_mode


def scaled_ms(base_ms: int) -> int:
    """Scale animation duration by the active user motion preference."""
    scale = _MOTION_SCALE.get(_active_mode, 1.0)
    if scale <= 0.0:
        return 0
    return max(30, int(round(base_ms * scale)))


def fade_widget_in(widget: QWidget, duration_ms: int = 180) -> None:
    """Smoothly fade a widget in via QGraphicsOpacityEffect, auto-cleaning up on finish."""
    prev = getattr(widget, "_winbar_fade_anim", None)
    if prev is not None:
        try:
            prev.stop()
        except RuntimeError:
            pass
    dur = scaled_ms(duration_ms)
    if dur <= 0:
        widget.setGraphicsEffect(None)
        return
    eff = QGraphicsOpacityEffect(widget)
    eff.setOpacity(0.0)
    widget.setGraphicsEffect(eff)
    anim = QPropertyAnimation(eff, b"opacity", widget)
    anim.setDuration(dur)
    anim.setStartValue(0.0)
    anim.setEndValue(1.0)
    anim.setEasingCurve(QEasingCurve.Type.OutCubic)

    def _done() -> None:
        try:
            widget.setGraphicsEffect(None)
        except RuntimeError:
            pass

    anim.finished.connect(_done)
    widget._winbar_fade_anim = anim  # type: ignore[attr-defined]
    anim.start(QPropertyAnimation.DeletionPolicy.DeleteWhenStopped)


def animate_height(widget: QWidget, target_h: int, duration_ms: int = 150) -> None:
    """Smoothly interpolate fixed/maximum height when async content loads."""
    prev = getattr(widget, "_winbar_size_anim", None)
    if prev is not None:
        try:
            prev.stop()
        except RuntimeError:
            pass
    dur = scaled_ms(duration_ms)
    if dur <= 0:
        widget.resize(widget.width(), target_h)
        return
    anim = QPropertyAnimation(widget, b"size", widget)
    anim.setDuration(dur)
    anim.setStartValue(widget.size())
    from PyQt6.QtCore import QSize

    anim.setEndValue(QSize(widget.width(), target_h))
    anim.setEasingCurve(QEasingCurve.Type.OutCubic)
    widget._winbar_size_anim = anim  # type: ignore[attr-defined]
    anim.start(QPropertyAnimation.DeletionPolicy.DeleteWhenStopped)


def default_cursor() -> Qt.CursorShape:
    return Qt.CursorShape.PointingHandCursor

