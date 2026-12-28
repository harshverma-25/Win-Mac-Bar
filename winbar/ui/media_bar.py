"""Dynamic, animated Now Playing menu bar widget with 4 selectable styles."""

from __future__ import annotations

from PyQt6.QtCore import QPointF, QRectF, QSize, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QFontMetrics, QPainter, QPainterPath, QPen, QPixmap
from PyQt6.QtWidgets import QHBoxLayout, QPushButton, QWidget

from winbar.icons import render_album_art_pixmap, render_svg_icon
from winbar.theme import MacThemeTokens, make_ui_font
from winbar.ui.controls import EqualizerBars


class _SpinningDisc(QWidget):
    """Compact 18x18 spinning album-art / vinyl disc badge (0% CPU when paused)."""

    def __init__(self, tokens: MacThemeTokens, size: int = 18, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._tokens = tokens
        self._size = size
        self._angle = 0.0
        self._playing = False
        self._pm: QPixmap | None = None
        self._art_key: tuple[str, str, str] | None = None
        self.setFixedSize(size, size)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self._timer = QTimer(self)
        self._timer.setInterval(45)  # ~22 fps gentle rotation
        self._timer.timeout.connect(self._tick)

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        self._art_key = None
        self.update()

    def set_media(self, raw_bytes: bytes | None, track_key: tuple[str, str, str], playing: bool, animate: bool) -> None:
        if self._art_key != track_key:
            self._art_key = track_key
            if raw_bytes:
                self._pm = render_album_art_pixmap(raw_bytes, self._tokens.fg, size=self._size, radius=self._size // 2, dpr=2.0)
            else:
                self._pm = None
        self._playing = playing and animate
        if self._playing and self.isVisible():
            if not self._timer.isActive():
                self._timer.start()
        else:
            self._timer.stop()
        self.update()

    def showEvent(self, event) -> None:  # type: ignore[override]
        super().showEvent(event)
        if self._playing and not self._timer.isActive():
            self._timer.start()

    def hideEvent(self, event) -> None:  # type: ignore[override]
        self._timer.stop()
        super().hideEvent(event)

    def _tick(self) -> None:
        self._angle = (self._angle + 3.0) % 360.0
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)
        cx, cy = self.width() / 2.0, self.height() / 2.0
        r = min(cx, cy) - 0.5

        p.save()
        p.translate(cx, cy)
        p.rotate(self._angle)

        if self._pm is not None:
            clip = QPainterPath()
            clip.addEllipse(QPointF(0, 0), r, r)
            p.setClipPath(clip)
            p.drawPixmap(QRectF(-r, -r, r * 2, r * 2), self._pm, QRectF(0, 0, self._pm.width(), self._pm.height()))
            p.setClipping(False)
            p.setPen(QPen(QColor(255, 255, 255, 60 if self._tokens.is_dark else 40), 0.8))
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.drawEllipse(QPointF(0, 0), r, r)
        else:
            # Sleek mini vinyl disc when track has no cover art
            disc_bg = QColor("#2C2C2E") if self._tokens.is_dark else QColor("#3A3A3C")
            p.setPen(QPen(QColor(255, 255, 255, 55), 0.8))
            p.setBrush(disc_bg)
            p.drawEllipse(QPointF(0, 0), r, r)
            # Subtle vinyl groove shine
            p.setPen(QPen(QColor(255, 255, 255, 75), 1.0))
            p.drawArc(QRectF(-r * 0.65, -r * 0.65, r * 1.3, r * 1.3), 25 * 16, 65 * 16)
            p.drawArc(QRectF(-r * 0.65, -r * 0.65, r * 1.3, r * 1.3), 205 * 16, 65 * 16)
            # Center label dot
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor(self._tokens.accent_blue))
            p.drawEllipse(QPointF(0, 0), 2.8, 2.8)
            p.setBrush(QColor("#FFFFFF"))
            p.drawEllipse(QPointF(0, 0), 1.0, 1.0)
        p.restore()
        p.end()


class _MarqueeTitle(QWidget):
    """Elided song title that smoothly scrolls on hover when text overflows."""

    clicked = pyqtSignal()

    def __init__(self, tokens: MacThemeTokens, max_width: int = 136, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._tokens = tokens
        self._text = ""
        self._font = make_ui_font(None, 12, QFont.Weight.Medium)
        self._max_w = max_width
        self._offset = 0.0
        self._scroll_enabled = True
        self._hovered = False
        self.setFixedHeight(20)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self._timer = QTimer(self)
        self._timer.setInterval(35)
        self._timer.timeout.connect(self._tick)

    def set_font(self, font: QFont) -> None:
        self._font = font
        self._resize_for_text()
        self.update()

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        self.update()

    def set_scroll_enabled(self, enabled: bool) -> None:
        self._scroll_enabled = enabled
        if not enabled:
            self._timer.stop()
            self._offset = 0.0
            self.update()

    def set_text(self, text: str) -> None:
        if text != self._text:
            self._text = text
            self._offset = 0.0
            self._resize_for_text()
            self.update()

    def _text_width(self) -> int:
        return QFontMetrics(self._font).horizontalAdvance(self._text)

    def _resize_for_text(self) -> None:
        w = min(self._max_w, max(10, self._text_width() + 2))
        self.setFixedWidth(w)

    def enterEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = True
        if self._scroll_enabled and self._text_width() > self.width():
            self._timer.start()
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = False
        self._timer.stop()
        self._offset = 0.0
        self.update()
        super().leaveEvent(event)

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        # Let press bubble cleanly to NowPlayingBarWidget so clicking the title opens/closes ONCE.
        event.ignore()

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        event.ignore()

    def _tick(self) -> None:
        tw = self._text_width()
        if tw <= self.width():
            self._timer.stop()
            self._offset = 0.0
            return
        self._offset += 1.15
        if self._offset > tw + 28:
            self._offset = 0.0
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        if not self._text:
            return
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        p.setFont(self._font)
        p.setPen(QColor(self._tokens.fg))
        fm = QFontMetrics(self._font)
        y = int((self.height() + fm.ascent() - fm.descent()) / 2)
        tw = fm.horizontalAdvance(self._text)
        if self._hovered and self._scroll_enabled and tw > self.width():
            p.drawText(int(-self._offset), y, self._text)
            p.drawText(int(tw + 28 - self._offset), y, self._text)
        else:
            elided = fm.elidedText(self._text, Qt.TextElideMode.ElideRight, self.width())
            p.drawText(0, y, elided)
        p.end()


class _MiniBarBtn(QPushButton):
    """Crisp inline transport button; optional circular filled accent style for Play/Pause."""

    def __init__(
        self,
        icon_name: str,
        tokens: MacThemeTokens,
        icon_px: int = 13,
        accent_filled: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._icon_name = icon_name
        self._accent_filled = accent_filled
        self.setAccessibleName({"media_prev": "Previous track", "media_next": "Next track", "transport_play": "Play", "transport_pause": "Pause", "close_x": "Hide current song", "music_note": "Open music player"}.get(icon_name, icon_name.replace("_", " ")))
        self._icon_px = icon_px
        self._tokens = tokens
        size = 20
        self.setFixedSize(size, size)
        self.setIconSize(QSize(icon_px, icon_px))
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.set_tokens(tokens)

    def _glyph_color(self, tokens: MacThemeTokens) -> str:
        if not self._accent_filled:
            return tokens.fg
        return "#09090B" if tokens.is_dark else "#FFFFFF"

    def set_icon_name(self, name: str) -> None:
        self.setAccessibleName({"media_prev": "Previous track", "media_next": "Next track", "transport_play": "Play", "transport_pause": "Pause", "close_x": "Hide current song", "music_note": "Open music player"}.get(name, name.replace("_", " ")))
        if name != self._icon_name:
            self._icon_name = name
            self.setIcon(render_svg_icon(self._icon_name, self._glyph_color(self._tokens), self._icon_px + 1))

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        self.setIcon(render_svg_icon(self._icon_name, self._glyph_color(tokens), self._icon_px + 1))
        if self._accent_filled:
            r = self.height() // 2
            bg = "#FAFAFA" if tokens.is_dark else "#1D1D1F"
            hv = "#E4E4E7" if tokens.is_dark else "#3A3A3C"
            self.setStyleSheet(
                f"QPushButton {{ background: {bg}; border: none; border-radius: {r}px; padding: 0px; }}"
                f"QPushButton:hover {{ background: {hv}; }}"
                f"QPushButton:focus {{ border: 1.5px solid {tokens.fg_muted}; }}"
            )
            return
        hv = "rgba(255,255,255,0.12)" if tokens.is_dark else "rgba(0,0,0,0.09)"
        self.setStyleSheet(
            f"QPushButton {{ background: transparent; border: none; border-radius: 6px; padding: 0px; }}"
            f"QPushButton:hover {{ background: {hv}; }}"
            f"QPushButton:focus {{ border: 1px solid {tokens.fg_muted}; }}"
        )


class NowPlayingBarWidget(QWidget):
    """Menu bar widget supporting dynamic_icon, controls, compact, and full modes."""

    popup_requested = pyqtSignal(object)
    play_pause_clicked = pyqtSignal()
    next_clicked = pyqtSignal()
    prev_clicked = pyqtSignal()
    dismiss_clicked = pyqtSignal()
    wheel_scrolled = pyqtSignal(int)

    def __init__(self, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.widget_id = "media"
        self._tokens = tokens
        self._style = "full"
        self._show_art = True
        self._show_viz = True
        self._scroll_title = True
        self._has_session = False
        self._is_playing = False
        self._hovered = False
        self._active = False
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.setCursor(Qt.CursorShape.PointingHandCursor)

        self._lay = QHBoxLayout(self)
        self._lay.setContentsMargins(6, 0, 6, 0)
        self._lay.setSpacing(5)

        self._disc = _SpinningDisc(tokens, size=18, parent=self)
        self._eq = EqualizerBars(tokens, bar_count=3, width=12, height=12, parent=self)
        self._eq.set_color("#E4E4E7" if tokens.is_dark else "#1D1D1F")
        self._title = _MarqueeTitle(tokens, max_width=142, parent=self)

        self._prev_btn = _MiniBarBtn("media_prev", tokens, icon_px=12, parent=self)
        self._play_btn = _MiniBarBtn("transport_play", tokens, icon_px=10, accent_filled=True, parent=self)
        self._next_btn = _MiniBarBtn("media_next", tokens, icon_px=12, parent=self)
        self._dismiss_btn = _MiniBarBtn("close_x", tokens, icon_px=11, parent=self)
        self._dismiss_btn.setFixedSize(18, 18)
        self._dismiss_btn.setToolTip("Hide current song from menu bar")
        self._prev_btn.clicked.connect(self.prev_clicked.emit)
        self._play_btn.clicked.connect(self.play_pause_clicked.emit)
        self._next_btn.clicked.connect(self.next_clicked.emit)
        self._dismiss_btn.clicked.connect(self.dismiss_clicked.emit)

        self._idle_btn = _MiniBarBtn("music_note", tokens, icon_px=14, parent=self)
        self._idle_btn.setFixedSize(20, 20)
        self._idle_btn.clicked.connect(lambda: self.popup_requested.emit(self))

        for w in (self._idle_btn, self._disc, self._eq, self._title, self._prev_btn, self._play_btn, self._next_btn, self._dismiss_btn):
            self._lay.addWidget(w)

        self._apply_visibility()

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        self._disc.set_tokens(tokens)
        self._eq.set_tokens(tokens)
        self._eq.set_color("#E4E4E7" if tokens.is_dark else "#1D1D1F")
        self._title.set_tokens(tokens)
        for b in (self._idle_btn, self._prev_btn, self._play_btn, self._next_btn, self._dismiss_btn):
            b.set_tokens(tokens)
        self.update()

    def set_font(self, font: QFont) -> None:
        self._title.set_font(font)

    def set_active(self, active: bool) -> None:
        if self._active != active:
            self._active = active
            self.update()

    def configure(self, bar_style: str, show_art: bool, show_viz: bool, scroll_title: bool) -> None:
        self._style = bar_style if bar_style in ("dynamic_icon", "controls", "compact", "full") else "full"
        self._show_art = bool(show_art)
        self._show_viz = bool(show_viz)
        self._scroll_title = bool(scroll_title)
        self._title.set_scroll_enabled(self._scroll_title)
        self._apply_visibility()

    def update_state(self, state) -> None:
        self._has_session = bool(state.has_session and state.title)
        self._is_playing = bool(state.is_playing)
        if self._has_session:
            self._title.set_text(state.title)
            self._disc.set_media(state.thumbnail_bytes, state.track_key, self._is_playing, animate=self._show_viz)
            self._eq.set_playing(self._is_playing and self._show_viz)
            self._play_btn.set_icon_name("transport_pause" if self._is_playing else "transport_play")
            tip = f"{state.app_name}: {state.title}" + (f" — {state.artist}" if state.artist else "")
            self.setToolTip(tip)
        else:
            self._disc.set_media(None, ("", "", ""), False, animate=False)
            self._eq.set_playing(False)
            self._play_btn.set_icon_name("transport_play")
            self.setToolTip("Now Playing — click to search or play music")
        self._apply_visibility()

    def _apply_visibility(self) -> None:
        m = self._style
        if not self._has_session:
            self._idle_btn.show()
            self._disc.hide()
            self._eq.hide()
            self._title.hide()
            # Keep manual Prev / Play / Next visible even when idle in controls & full modes
            show_ctrls = m in ("controls", "full")
            self._prev_btn.setVisible(show_ctrls)
            self._play_btn.setVisible(show_ctrls)
            self._next_btn.setVisible(show_ctrls)
            self._dismiss_btn.hide()
            self.update()
            return

        self._idle_btn.hide()
        m = self._style
        if m == "dynamic_icon":
            self._disc.show()
            self._eq.hide()
            self._title.hide()
            self._prev_btn.hide()
            self._play_btn.hide()
            self._next_btn.hide()
            self._dismiss_btn.hide()
        elif m == "controls":
            self._disc.hide()
            self._eq.hide()
            self._title.hide()
            self._prev_btn.show()
            self._play_btn.show()
            self._next_btn.show()
            self._dismiss_btn.hide()
        elif m == "compact":
            self._disc.setVisible(self._show_art)
            self._eq.setVisible(self._show_viz)
            self._title.show()
            self._prev_btn.hide()
            self._play_btn.hide()
            self._next_btn.hide()
            self._dismiss_btn.setVisible((not self._is_playing) or self._hovered)
        else:  # "full"
            self._disc.setVisible(self._show_art)
            self._eq.setVisible(self._show_viz)
            self._title.show()
            self._prev_btn.show()
            self._play_btn.show()
            self._next_btn.show()
            self._dismiss_btn.setVisible((not self._is_playing) or self._hovered)
        self._lay.activate()
        self.updateGeometry()
        self.update()

    def enterEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = True
        if self._has_session and self._style in ("compact", "full"):
            self._dismiss_btn.show()
        self.update()
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = False
        if self._has_session and self._style in ("compact", "full") and self._is_playing:
            self._dismiss_btn.hide()
        self.update()
        super().leaveEvent(event)

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.MiddleButton:
            self.play_pause_clicked.emit()
            event.accept()
            return
        if event.button() == Qt.MouseButton.LeftButton:
            self.popup_requested.emit(self)
            event.accept()
            return
        super().mousePressEvent(event)

    def wheelEvent(self, event) -> None:  # type: ignore[override]
        self.wheel_scrolled.emit(event.angleDelta().y())
        event.accept()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = QRectF(self.rect()).adjusted(1, 3, -1, -3)
        if self._tokens.is_dark:
            alpha = 40 if self._active else (26 if self._hovered else 15)
            fill = QColor(255, 255, 255, alpha)
            border = QColor(255, 255, 255, 36 if (self._hovered or self._active) else 22)
        else:
            alpha = 26 if self._active else (18 if self._hovered else 11)
            fill = QColor(0, 0, 0, alpha)
            border = QColor(0, 0, 0, 26 if (self._hovered or self._active) else 16)
        p.setPen(QPen(border, 1.0))
        p.setBrush(fill)
        r = rect.height() / 2.0
        p.drawRoundedRect(rect, r, r)
        p.end()

