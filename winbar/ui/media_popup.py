"""Upgraded macOS-style Music Player popup (Player, Up Next Queue, Local Library & Search)."""

from __future__ import annotations

import threading
import urllib.request
import webbrowser

from PyQt6 import sip
from PyQt6.QtCore import QRectF, QSize, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QFontMetrics, QPainter, QPen, QPixmap
from PyQt6.QtWidgets import (
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QPushButton,
    QScrollArea,
    QSlider,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from winbar.icons import render_album_art_pixmap, render_svg_icon, render_svg_pixmap
from winbar.popups.base import MacPopup, style_popup_menu
from winbar.services.media_service import format_duration, open_music_folder, open_spotify
from winbar.services.system_info import (
    VK_MEDIA_NEXT_TRACK,
    VK_MEDIA_PLAY_PAUSE,
    VK_MEDIA_PREV_TRACK,
    send_media_key,
)
from winbar.theme import MacThemeTokens, RADIUS_CONTROL, RADIUS_PILL, extract_dominant_color
from winbar.ui.controls import CapsuleSlider, EqualizerBars, GlassCard, IconBadge, SegmentedControl, ShimmerBar
from winbar.ui.motion import fade_widget_in

_THUMB_CACHE: dict[str, bytes] = {}
_THUMB_LOCK = threading.Lock()


def _lbl(text: str, color: str, size: int = 12, bold: bool = False) -> QLabel:
    from winbar.theme import make_ui_font

    l = QLabel(text)
    l.setFont(make_ui_font(None, size, QFont.Weight.DemiBold if bold else QFont.Weight.Normal))
    l.setStyleSheet(f"color: {color}; background: transparent;")
    return l


def _elide(text: str, max_px: int, size: int = 12, bold: bool = False) -> str:
    from winbar.theme import make_ui_font

    return QFontMetrics(make_ui_font(None, size, QFont.Weight.DemiBold if bold else QFont.Weight.Normal)).elidedText(
        text, Qt.TextElideMode.ElideRight, max_px
    )


def _clear_box(lay) -> None:
    while lay.count():
        it = lay.takeAt(0)
        w = it.widget()
        if w is not None and not sip.isdeleted(w):
            # Hide before deleteLater instead of setParent(None) to prevent centered window flashes.
            w.hide()
            w.deleteLater()
        elif it.layout() is not None:
            sub = it.layout()
            _clear_box(sub)
            sub.deleteLater()


def _download_thumb(url: str) -> bytes | None:
    if not url:
        return None
    with _THUMB_LOCK:
        if url in _THUMB_CACHE:
            return _THUMB_CACHE[url]
    try:
        req = urllib.request.Request(url, headers={"User-Agent": "WinBar/1.0"})
        with urllib.request.urlopen(req, timeout=3.5) as resp:
            data = resp.read(512 * 1024)
            if data:
                with _THUMB_LOCK:
                    if len(_THUMB_CACHE) > 60:
                        _THUMB_CACHE.pop(next(iter(_THUMB_CACHE)))
                    _THUMB_CACHE[url] = data
                return data
    except Exception:
        pass
    return None


class _SeekBar(QSlider):
    """Thin macOS seek bar with live hover timestamp preview."""

    seek_requested = pyqtSignal(float)
    hover_time_changed = pyqtSignal(str)  # "" when not hovering

    def __init__(self, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(Qt.Orientation.Horizontal, parent)
        self.setRange(0, 1000)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.setAccessibleName("Playback position")
        self.setAccessibleDescription("Arrow keys seek within the track; Home and End jump to its ends.")
        self._tokens = tokens
        self._ratio = 0.0
        self._duration = 0.0
        self._dragging = False
        self._hovered = False
        self._hover_ratio = 0.0
        self.setFixedHeight(16)
        self.setMouseTracking(True)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.valueChanged.connect(lambda _value: self.seek_requested.emit(self._ratio) if not self._dragging and self._duration > 0 else None)

    @property
    def _ratio(self) -> float:
        return self.value() / 1000.0

    @_ratio.setter
    def _ratio(self, ratio: float) -> None:
        blocked = self.blockSignals(True)
        self.setValue(round(max(0.0, min(1.0, ratio)) * 1000))
        self.blockSignals(blocked)

    def set_duration(self, dur: float) -> None:
        self._duration = max(0.0, dur)
        self.setSingleStep(max(1, round(5000 / dur)) if dur > 0 else 1)
        self.setPageStep(max(1, round(30000 / dur)) if dur > 0 else 10)

    def set_ratio(self, ratio: float) -> None:
        if not self._dragging:
            self._ratio = max(0.0, min(1.0, ratio))
            self.update()

    def _ratio_from_x(self, x: float) -> float:
        return 0.0 if self.width() <= 0 else max(0.0, min(1.0, x / self.width()))

    def enterEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = True
        self.update()
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = False
        self.hover_time_changed.emit("")
        self.update()
        super().leaveEvent(event)

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton:
            self.setFocus(Qt.FocusReason.MouseFocusReason)
            self._dragging = True
            self._ratio = self._ratio_from_x(event.position().x())
            if self._duration > 0:
                self.hover_time_changed.emit(format_duration(self._ratio * self._duration))
            self.update()

    def mouseMoveEvent(self, event) -> None:  # type: ignore[override]
        r = self._ratio_from_x(event.position().x())
        self._hover_ratio = r
        if self._duration > 0:
            self.hover_time_changed.emit(format_duration(r * self._duration))
        if self._dragging:
            self._ratio = r
        self.update()

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        if self._dragging and event.button() == Qt.MouseButton.LeftButton:
            self._dragging = False
            self._ratio = self._ratio_from_x(event.position().x())
            self.update()
            self.seek_requested.emit(self._ratio)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        h = 5.0 if (self._hovered or self._dragging or self.hasFocus()) else 3.0
        y = (self.height() - h) / 2.0
        track = QColor(255, 255, 255, 34) if self._tokens.is_dark else QColor(0, 0, 0, 26)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(track)
        p.drawRoundedRect(QRectF(0, y, self.width(), h), h / 2.0, h / 2.0)

        fw = self.width() * self._ratio
        if fw > 0:
            fill = QColor(255, 255, 255, 212) if self._tokens.is_dark else QColor("#1D1D1F")
            p.setBrush(fill)
            p.drawRoundedRect(QRectF(0, y, fw, h), h / 2.0, h / 2.0)
        if self._hovered and not self._dragging:
            hx = self.width() * self._hover_ratio
            p.setBrush(QColor(255, 255, 255, 65) if self._tokens.is_dark else QColor(0, 0, 0, 45))
            p.drawRoundedRect(QRectF(hx - 1, y - 1, 2, h + 2), 1, 1)
        if self._dragging or self._hovered or self.hasFocus():
            kx = max(5.0, min(self.width() - 5.0, fw))
            p.setBrush(QColor("#FFFFFF") if self._tokens.is_dark else QColor("#1D1D1F"))
            p.drawEllipse(QRectF(kx - 4.5, self.height() / 2.0 - 4.5, 9.0, 9.0))
        if self.hasFocus():
            p.setPen(QPen(QColor(self._tokens.focus_ring), 1.5))
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.drawRoundedRect(QRectF(self.rect()).adjusted(1, 1, -1, -1), 3, 3)
        p.end()


class MediaPopup(MacPopup):
    _search_results_ready = pyqtSignal(int, str, list)  # request, query, results
    _local_hits_ready = pyqtSignal(int, str, list)
    _thumb_loaded = pyqtSignal(str, object)  # (thumb_url, bytes)

    def __init__(
        self,
        tokens: MacThemeTokens,
        media_service=None,
        local_player=None,
        enable_blur: bool = False,
        on_dismiss=None,
        parent: QWidget | None = None,
        *,
        reactive_tint: bool = False,
    ) -> None:
        super().__init__(tokens, width=360, parent=parent, enable_blur=enable_blur)
        self._svc = media_service
        self._local = local_player
        self._on_dismiss = on_dismiss
        self._reactive_tint = reactive_tint
        self._thumb_cache_key: tuple[str, str, str] | None = None
        self._thumb_cache_pm: QPixmap | None = None
        self._search_results: list = []
        self._result_thumb_labels: dict[str, list[QLabel]] = {}
        self._search_seq = 0
        self._last_yt_search_ok = True
        self._cur_duration = 0.0
        self._cur_position = 0.0

        # Search input pill (softer borderless surface to reduce stacked-box density)
        s_card = QWidget()
        s_card.setStyleSheet(
            f"QWidget {{ background: {tokens.tile_bg}; border-radius: {RADIUS_CONTROL + 2}px; }}"
        )
        s_row = QHBoxLayout(s_card)
        s_row.setContentsMargins(10, 4, 5, 4)
        s_row.setSpacing(6)
        self._search_inp = QLineEdit()
        self._search_inp.setPlaceholderText("Search YouTube or your Music folder…")
        self._search_inp.setClearButtonEnabled(True)
        self._search_inp.setStyleSheet(
            f"QLineEdit {{ background: transparent; color: {tokens.fg}; border: none; padding: 3px 2px; font-size: 12px; }}"
        )
        self._search_inp.textChanged.connect(self._on_search_text_changed)
        self._search_inp.returnPressed.connect(self._run_youtube_search)
        s_btn = QPushButton()
        s_btn.setIcon(render_svg_icon("search", tokens.fg, 14))
        s_btn.setIconSize(QSize(14, 14))
        s_btn.setFixedSize(26, 26)
        s_btn.setToolTip("Search YouTube")
        s_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        s_btn.setStyleSheet(
            f"QPushButton {{ background: transparent; border: none; border-radius: {RADIUS_PILL}px; }}"
            f"QPushButton:hover {{ background: {tokens.pill_hover}; }}"
            f"QPushButton:focus {{ border: 2px solid {tokens.focus_ring}; }}"
        )
        s_btn.clicked.connect(self._run_youtube_search)
        s_row.addWidget(self._search_inp, 1)
        s_row.addWidget(s_btn)
        self.body.addWidget(s_card)

        # Search results area (overlays cleanly above tabs when active)
        self._results_box = QVBoxLayout()
        self._results_box.setSpacing(2)
        self.body.addLayout(self._results_box)

        # Compact tab switcher: Player | Up Next | Local
        self._tabs = SegmentedControl(
            [("player", "Player"), ("queue", "Up Next"), ("local", "Local")],
            "player",
            tokens,
            height=26,
        )
        self._tabs.selectionChanged.connect(self._on_tab_changed)
        self.body.addWidget(self._tabs)

        self._stack = QStackedWidget()
        self._stack.setStyleSheet("background: transparent;")

        # Page 0: Player
        self._player_page = QWidget()
        self._player_page.setStyleSheet("background: transparent;")
        self._player_box = QVBoxLayout(self._player_page)
        self._player_box.setContentsMargins(0, 0, 0, 0)
        self._player_box.setSpacing(9)
        self._stack.addWidget(self._player_page)

        # Page 1: Up Next Queue
        self._queue_page = self._make_scroll_page()
        self._stack.addWidget(self._queue_page[0])

        # Page 2: Local ~/Music Library
        self._local_page = self._make_scroll_page()
        self._stack.addWidget(self._local_page[0])

        self.body.addWidget(self._stack)

        # Dynamic element refs for zero-flash in-place updates
        self._seek_bar: _SeekBar | None = None
        self._elapsed_lbl: QLabel | None = None
        self._total_lbl: QLabel | None = None
        self._hover_time_lbl: QLabel | None = None
        self._play_btn: QPushButton | None = None
        self._art_lbl: QLabel | None = None
        self._sub_lbl: QLabel | None = None
        self._src_badge: QLabel | None = None
        self._eq_bars: EqualizerBars | None = None
        self._error_box: QWidget | None = None
        self._rendered_mode = ""
        self._rendered_track_key: tuple[str, str, str] | None = None
        self._rendered_has_dur = False
        self._rendered_sessions: list[tuple[str, str]] = []
        self._rendered_err = False
        self._rendered_ext_history = False

        from winbar.services.local_player import music_library
        self._library = music_library()
        self._library.changed.connect(self._on_library_changed)
        self._local_limit = 60
        self._library.refresh()
        self._local_hits_ready.connect(self._accept_local_results)
        self._search_results_ready.connect(self._accept_search_results)
        self._thumb_loaded.connect(self._apply_result_thumb)
        self._local_search_timer = QTimer(self)
        self._local_search_timer.setSingleShot(True)
        self._local_search_timer.setInterval(120)
        self._local_search_timer.timeout.connect(self._run_local_preview_search)

        if self._svc is not None:
            self._svc.state_changed.connect(self._refresh_from_sources)
            self._svc.progress_changed.connect(self._on_progress_smtc)
        if self._local is not None:
            self._local.state_changed.connect(self._refresh_from_sources)
            self._local.progress_changed.connect(self._on_progress_local)
            self._local.queue_changed.connect(self._on_queue_changed)

        self._refresh_from_sources()

    def _make_scroll_page(self) -> tuple[QScrollArea, QVBoxLayout]:
        sc = QScrollArea()
        sc.setWidgetResizable(True)
        sc.setFrameShape(QScrollArea.Shape.NoFrame)
        sc.setMaximumHeight(245)
        sb_c = "rgba(255,255,255,0.22)" if self.tokens.is_dark else "rgba(0,0,0,0.20)"
        sc.setStyleSheet(
            f"QScrollArea {{ background: transparent; border: none; }}"
            f"QScrollBar:vertical {{ background: transparent; width: 5px; }}"
            f"QScrollBar::handle:vertical {{ background: {sb_c}; border-radius: 2px; min-height: 20px; }}"
            f"QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical {{ height: 0; }}"
        )
        inner = QWidget()
        inner.setStyleSheet("background: transparent;")
        lay = QVBoxLayout(inner)
        lay.setContentsMargins(0, 2, 4, 2)
        lay.setSpacing(3)
        sc.setWidget(inner)
        return sc, lay

    def _active_source(self):
        if self._local is not None and self._local.is_active:
            return self._local
        return self._svc

    def _sync_popup_height(self) -> None:
        """Snap popup and QStackedWidget height strictly to the active page's current content."""
        if sip.isdeleted(self):
            return
        self._results_box.invalidate()
        self._results_box.activate()
        cur_w = self._stack.currentWidget()
        if cur_w is not None:
            if isinstance(cur_w, QScrollArea):
                inner = cur_w.widget()
                if inner is not None:
                    il = inner.layout()
                    if il is not None:
                        il.invalidate()
                        il.activate()
                    target_h = min(245, max(80, inner.sizeHint().height() + 6))
                else:
                    target_h = 160
            else:
                cur_lay = cur_w.layout()
                if cur_lay is not None:
                    cur_lay.invalidate()
                    cur_lay.activate()
                cur_w.updateGeometry()
                target_h = cur_w.sizeHint().height()
            self._stack.setFixedHeight(max(0, target_h))
        self._stack.updateGeometry()
        self.body.invalidate()
        self.body.activate()
        hint_h = max(self.body.sizeHint().height(), self.minimumSizeHint().height())
        if hint_h > 0:
            self.resize(self.width(), hint_h)

    def _play_music_track(self, track, queue: list | None = None) -> None:
        """Pause any active external SMTC media (e.g. browser video) and start local/YT music."""
        if self._local is None:
            return
        if self._svc is not None and self._svc.state.is_playing:
            self._svc.pause()
        # Clear search & return to Player tab BEFORE play_track emits synchronous state_changed.
        self._local_search_timer.stop()
        self._search_inp.clear()
        _clear_box(self._results_box)
        self._result_thumb_labels.clear()
        self._tabs.set_selected("player", animate=False)
        self._stack.setCurrentIndex(0)
        self._local.play_track(track, queue=queue if queue is not None else [track])
        self._sync_popup_height()
        QTimer.singleShot(0, self._sync_popup_height)

    def _add_recently_played(
        self,
        max_items: int = 3,
        header_text: str = "RECENTLY PLAYED",
        external_playing: bool = False,
        external_app: str = "",
    ) -> None:
        history = self._local.history if self._local is not None else []
        if not history:
            return
        hdr = QHBoxLayout()
        hdr.setContentsMargins(2, 2, 2, 0)
        hdr.addWidget(_lbl(header_text, self.tokens.fg_muted, 11, bold=True))
        hdr.addStretch()
        if external_playing and self._svc is not None:
            stop_lbl = f"Pause {external_app}" if external_app else "Pause"
            stop_btn = QPushButton(stop_lbl)
            stop_btn.setCursor(Qt.CursorShape.PointingHandCursor)
            stop_btn.setStyleSheet(
                f"QPushButton {{ background: {self.tokens.tile_bg}; color: {self.tokens.fg}; border: none;"
                f" border-radius: 6px; padding: 2px 8px; font-size: 11px; font-weight: 600; }}"
                f"QPushButton:hover {{ background: {self.tokens.tile_bg_hover}; }}"
            )
            stop_btn.clicked.connect(self._svc.pause)
            hdr.addWidget(stop_btn)
        self._player_box.addLayout(hdr)

        for tr in history[:max_items]:
            btn = QPushButton()
            btn.setFixedHeight(38)
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            tip = f"{tr.title} — {tr.artist}"
            if external_playing:
                tip = f"Pause {external_app or 'current media'} and play {tr.title}"
            btn.setToolTip(tip)
            btn.setStyleSheet(
                f"QPushButton {{ background: transparent; border: none; border-radius: 8px; }}"
                f"QPushButton:hover {{ background: {self.tokens.pill_hover}; }}"
                f"QPushButton:focus {{ border: 1px solid {self.tokens.accent_blue}; }}"
            )
            rl = QHBoxLayout(btn)
            rl.setContentsMargins(6, 4, 8, 4)
            rl.setSpacing(8)

            art = QLabel()
            art.setFixedSize(28, 28)
            art.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            with _THUMB_LOCK:
                cached = _THUMB_CACHE.get(tr.thumb_url) if getattr(tr, "thumb_url", "") else None
            art.setPixmap(render_album_art_pixmap(cached, self.tokens.fg, size=28, radius=6, dpr=2.0))
            rl.addWidget(art)
            if getattr(tr, "thumb_url", "") and cached is None:
                self._result_thumb_labels.setdefault(tr.thumb_url, []).append(art)

                def _bg_thumb(u: str = tr.thumb_url) -> None:
                    d = _download_thumb(u)
                    if d and not sip.isdeleted(self):
                        try:
                            self._thumb_loaded.emit(u, d)
                        except RuntimeError:
                            pass

                threading.Thread(target=_bg_thumb, daemon=True).start()

            col = QVBoxLayout()
            col.setSpacing(0)
            tl = _lbl(_elide(tr.title, 215, 11, bold=True), self.tokens.fg, 11, bold=True)
            tl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            sub = tr.artist or ("Local" if tr.source == "local" else "YouTube")
            sl = _lbl(_elide(sub, 215, 10), self.tokens.fg_muted, 10)
            sl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            col.addWidget(tl)
            col.addWidget(sl)
            rl.addLayout(col, 1)

            play_ic = QLabel()
            play_col = "#AEAEB2" if self.tokens.is_dark else "#6E6E73"
            play_ic.setPixmap(render_svg_pixmap("media_play", play_col, 11, dpr=2.0))
            play_ic.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            rl.addWidget(play_ic)

            btn.clicked.connect(lambda _c=False, track=tr: self._play_music_track(track, queue=[track]))
            self._player_box.addWidget(btn)

    def _on_tab_changed(self, key: str) -> None:
        if key == "player":
            self._stack.setCurrentIndex(0)
        elif key == "queue":
            self._populate_queue_tab()
            self._stack.setCurrentIndex(1)
        else:
            self._populate_local_tab()
            self._stack.setCurrentIndex(2)
        self._sync_popup_height()
        QTimer.singleShot(0, self._sync_popup_height)

    def _on_queue_changed(self) -> None:
        if sip.isdeleted(self):
            return
        if self._stack.currentIndex() == 1:
            self._populate_queue_tab()

    # ------------------------------------------------------------------
    # Keyboard Shortcuts (Esc clears search first; Space/Arrows/N/P)
    # ------------------------------------------------------------------
    def keyPressEvent(self, event) -> None:  # type: ignore[override]
        if event.key() == Qt.Key.Key_Escape and (self._results_box.count() > 0 or self._search_inp.text().strip()):
            self._search_inp.clear()
            _clear_box(self._results_box)
            self._result_thumb_labels.clear()
            self._sync_popup_height()
            event.accept()
            return
        if not self._search_inp.hasFocus():
            src = self._active_source()
            if src is not None:
                if event.key() == Qt.Key.Key_Space:
                    src.toggle_play_pause()
                    event.accept()
                    return
                if event.key() == Qt.Key.Key_Right:
                    src.seek(self._cur_position + 5.0)
                    event.accept()
                    return
                if event.key() == Qt.Key.Key_Left:
                    src.seek(max(0.0, self._cur_position - 5.0))
                    event.accept()
                    return
                if event.key() == Qt.Key.Key_N:
                    src.next_track()
                    event.accept()
                    return
                if event.key() == Qt.Key.Key_P:
                    src.prev_track()
                    event.accept()
                    return
        super().keyPressEvent(event)

    # ------------------------------------------------------------------
    # Search (Live Local + YouTube with Thumbnails)
    # ------------------------------------------------------------------
    def _on_search_text_changed(self, text: str) -> None:
        self._search_seq += 1
        q = text.strip()
        if not q:
            self._local_search_timer.stop()
            _clear_box(self._results_box)
            self._result_thumb_labels.clear()
            self._sync_popup_height()
            return
        # Debounced local match preview while typing (YouTube runs on Enter)
        self._local_search_timer.start()

    def _run_local_preview_search(self) -> None:
        q = self._search_inp.text().strip()
        if not q or sip.isdeleted(self):
            return

        seq = self._search_seq
        tracks = self._library.tracks
        def worker():
            hits = [t for t in tracks if q.casefold() in t.title.casefold() or q.casefold() in t.artist.casefold()][:4]
            try:
                self._local_hits_ready.emit(seq, q, hits)
            except RuntimeError:
                pass
        threading.Thread(target=worker, name="WinBar-LocalSearch", daemon=True).start()

    def _run_youtube_search(self) -> None:
        self._local_search_timer.stop()
        q = self._search_inp.text().strip()
        if not q:
            return
        self._search_seq += 1
        seq = self._search_seq
        _clear_box(self._results_box)
        self._result_thumb_labels.clear()
        self._results_box.addWidget(_lbl("Searching YouTube…", self.tokens.fg_muted, 10))
        self._results_box.addWidget(ShimmerBar(self.tokens, height=8))
        self.adjustSize()

        def _worker() -> None:
            from winbar.services.local_player import search_local_music, search_youtube_checked

            local_hits = search_local_music(q, limit=3)
            yt_hits, yt_ok = search_youtube_checked(q, limit=5)
            if not sip.isdeleted(self) and seq == self._search_seq:
                self._last_yt_search_ok = yt_ok
                self._search_results_ready.emit(seq, q, local_hits + yt_hits)

        threading.Thread(target=_worker, daemon=True).start()

    def _accept_local_results(self, seq, query, results):
        if seq == self._search_seq and query == self._search_inp.text().strip():
            self._populate_search_results(results, is_local_only=True)

    def _on_library_changed(self):
        if hasattr(self, "_local_search_timer") and not self._library.scanning:
            self._run_local_preview_search()
        if self._tabs.current_key() == "local":
            self._populate_local_tab()

    def _accept_search_results(self, seq: int, query: str, results: list) -> None:
        if seq == self._search_seq and query == self._search_inp.text().strip():
            self._populate_search_results(results, is_local_only=False)

    def _populate_search_results(self, results: list, is_local_only: bool) -> None:
        if sip.isdeleted(self):
            return
        _clear_box(self._results_box)
        self._result_thumb_labels.clear()
        self._search_results = results
        if not results:
            if not is_local_only:
                msg = (
                    "Could not search YouTube — check your connection."
                    if not self._last_yt_search_ok
                    else "No songs found"
                )
                self._results_box.addWidget(_lbl(msg, "#FF453A" if not self._last_yt_search_ok else self.tokens.fg_muted, 11))
            self.adjustSize()
            return

        local_hits = [r for r in results if r.source == "local"]
        yt_hits = [r for r in results if r.source != "local"]
        cur_ref = self._local.current_track.ref if (self._local is not None and self._local.current_track) else ""

        def _add_group(header: str, items: list) -> None:
            if not items:
                return
            self._results_box.addWidget(_lbl(header, self.tokens.fg_muted, 9, bold=True))
            for tr in items[:5]:
                is_cur = tr.ref == cur_ref
                btn = QPushButton()
                btn.setFixedHeight(40)
                btn.setCursor(Qt.CursorShape.PointingHandCursor)
                btn.setToolTip(f"{tr.title} — {tr.artist}")
                hv = self.tokens.pill_hover
                bg = "rgba(10, 132, 255, 0.16)" if is_cur else "transparent"
                btn.setStyleSheet(
                    f"QPushButton {{ background: {bg}; border: none; border-radius: 8px; }}"
                    f"QPushButton:hover {{ background: {hv}; }}"
                )
                rl = QHBoxLayout(btn)
                rl.setContentsMargins(6, 4, 8, 4)
                rl.setSpacing(8)

                art = QLabel()
                art.setFixedSize(30, 30)
                art.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
                with _THUMB_LOCK:
                    cached = _THUMB_CACHE.get(tr.thumb_url) if tr.thumb_url else None
                art.setPixmap(render_album_art_pixmap(cached, self.tokens.fg, size=30, radius=6, dpr=2.0))
                rl.addWidget(art)
                if tr.thumb_url and cached is None:
                    self._result_thumb_labels.setdefault(tr.thumb_url, []).append(art)

                    def _bg_res_thumb(u: str = tr.thumb_url) -> None:
                        d = _download_thumb(u)
                        if d and not sip.isdeleted(self):
                            try:
                                self._thumb_loaded.emit(u, d)
                            except RuntimeError:
                                pass

                    threading.Thread(target=_bg_res_thumb, daemon=True).start()

                col = QVBoxLayout()
                col.setSpacing(0)
                tl = _lbl(_elide(tr.title, 210, 11, bold=True), self.tokens.accent_blue if is_cur else self.tokens.fg, 11, bold=True)
                tl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
                sl = _lbl(_elide(tr.artist, 210, 10), self.tokens.fg_muted, 10)
                sl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
                col.addWidget(tl)
                col.addWidget(sl)
                rl.addLayout(col, 1)

                dur_txt = format_duration(tr.duration) if tr.duration > 0 else ("Local" if tr.source == "local" else "")
                if dur_txt:
                    dl = _lbl(dur_txt, self.tokens.fg_muted, 10)
                    dl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
                    rl.addWidget(dl)

                def _play(_c=False, track=tr) -> None:
                    self._play_music_track(track, queue=self._search_results)

                btn.clicked.connect(_play)
                row_wrap = QHBoxLayout()
                row_wrap.setContentsMargins(0, 0, 0, 0)
                row_wrap.setSpacing(2)
                row_wrap.addWidget(btn, 1)
                if self._local is not None:
                    add_q = QPushButton("+")
                    add_q.setFixedSize(22, 32)
                    add_q.setToolTip("Add to Up Next queue")
                    add_q.setCursor(Qt.CursorShape.PointingHandCursor)
                    add_q.setStyleSheet(
                        f"QPushButton {{ background: transparent; color: {'#AEAEB2' if self.tokens.is_dark else '#6E6E73'};"
                        f" border: none; border-radius: 6px; font-size: 13px; font-weight: 600; }}"
                        f"QPushButton:hover {{ background: {hv}; color: {self.tokens.fg}; }}"
                    )
                    add_q.clicked.connect(lambda _c=False, track=tr: self._local.add_to_queue(track))
                    row_wrap.addWidget(add_q)
                self._results_box.addLayout(row_wrap)

        _add_group("LOCAL LIBRARY", local_hits)
        _add_group("YOUTUBE", yt_hits)
        self.adjustSize()

    def _apply_result_thumb(self, url: str, data: bytes) -> None:
        if sip.isdeleted(self):
            return
        pm = render_album_art_pixmap(data, self.tokens.fg, size=30, radius=6, dpr=2.0)
        for lbl in self._result_thumb_labels.get(url, []):
            if not sip.isdeleted(lbl):
                lbl.setPixmap(pm)

    # ------------------------------------------------------------------
    # Player View
    # ------------------------------------------------------------------
    def _refresh_from_sources(self, _state=None) -> None:
        if sip.isdeleted(self):
            return
        src = self._active_source()
        if src is not None and src.state.has_session:
            self._on_state(src.state)
        else:
            self._render_empty()

    def _on_progress_smtc(self, pos: float, dur: float) -> None:
        if self._local is not None and self._local.is_active:
            return
        self._on_progress(pos, dur)

    def _on_progress_local(self, pos: float, dur: float) -> None:
        if self._local is not None and self._local.is_active:
            self._on_progress(pos, dur)

    def _reset_player_refs(self) -> None:
        _clear_box(self._player_box)
        self._seek_bar = None
        self._elapsed_lbl = None
        self._total_lbl = None
        self._hover_time_lbl = None
        self._play_btn = None
        self._art_lbl = None
        self._sub_lbl = None
        self._src_badge = None
        self._eq_bars = None
        self._error_box = None
        self._rendered_track_key = None
        self._rendered_has_dur = False
        self._rendered_err = False
        self._rendered_ext_history = False

    def _render_empty(self) -> None:
        if self._rendered_mode == "empty":
            return
        self._reset_player_refs()
        self._rendered_mode = "empty"
        self._rendered_sessions = []

        hero = GlassCard(self.tokens, radius=12)
        hl = QVBoxLayout(hero)
        hl.setContentsMargins(16, 16, 16, 14)
        hl.setSpacing(6)
        badge = IconBadge("music_note", self.tokens, size=42, active=False, circular=True)
        hl.addWidget(badge, alignment=Qt.AlignmentFlag.AlignHCenter)
        hl.addSpacing(2)
        t_lbl = _lbl("Nothing Playing", self.tokens.fg, 13, bold=True)
        t_lbl.setMinimumHeight(18)
        t_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
        hl.addWidget(t_lbl)
        s_lbl = _lbl("Search above to stream instantly or pick a song below.", self.tokens.fg_muted, 11)
        s_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
        hl.addWidget(s_lbl)
        self._player_box.addWidget(hero)

        # Quick action buttons
        br = QHBoxLayout()
        br.setSpacing(8)
        for text, ic, fn in (
            ("Open Spotify", "spotify", lambda: (self.close(), open_spotify())),
            ("Music Folder", "folder", lambda: (self.close(), open_music_folder())),
        ):
            b = QPushButton(f"  {text}")
            b.setIcon(render_svg_icon(ic, self.tokens.fg, 14))
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            b.setStyleSheet(
                f"QPushButton {{ background: {self.tokens.tile_bg}; color: {self.tokens.fg}; border: none;"
                f" border-radius: 9px; padding: 8px 10px; font-size: 11px; font-weight: 600; }}"
                f"QPushButton:hover {{ background: {self.tokens.tile_bg_hover}; }}"
            )
            b.clicked.connect(fn)
            br.addWidget(b, 1)
        self._player_box.addLayout(br)

        # Recently Played quick resume
        self._add_recently_played(max_items=4, header_text="RECENTLY PLAYED")
        self._sync_popup_height()
        QTimer.singleShot(0, self._sync_popup_height)

    @staticmethod
    def _source_badge_text(state) -> str:
        raw_src = state.app_name or ""
        if state.app_id == "winbar_yt" and ("loading" in raw_src.lower() or "buffering" in raw_src.lower()):
            return "YouTube"
        return raw_src.split()[0][:12] if raw_src else ""

    def _patch_active_state(self, state, has_dur: bool) -> None:
        if self._sub_lbl is not None and not sip.isdeleted(self._sub_lbl):
            sub_txt = state.artist or state.app_name or "Media"
            self._sub_lbl.setText(_elide(sub_txt, 146, 11))
            self._sub_lbl.setToolTip(f"{state.artist} · {state.app_name}" if state.artist else sub_txt)
        if self._src_badge is not None and not sip.isdeleted(self._src_badge):
            src_txt = self._source_badge_text(state)
            self._src_badge.setText(src_txt)
            self._src_badge.setVisible(bool(src_txt))
        if self._eq_bars is not None and not sip.isdeleted(self._eq_bars):
            self._eq_bars.set_playing(state.is_playing)
        if self._play_btn is not None and not sip.isdeleted(self._play_btn):
            play_fg = "#09090B" if self.tokens.is_dark else "#FFFFFF"
            self._play_btn.setIcon(render_svg_icon("transport_pause" if state.is_playing else "transport_play", play_fg, 20))
        if state.thumbnail_bytes and self._art_lbl is not None and not sip.isdeleted(self._art_lbl):
            art_changed = self._thumb_cache_key != state.track_key
            self._thumb_cache_key = state.track_key
            self._thumb_cache_pm = render_album_art_pixmap(state.thumbnail_bytes, self.tokens.fg, size=60, radius=10, dpr=2.0)
            self._art_lbl.setPixmap(self._thumb_cache_pm)
            if art_changed:
                fade_widget_in(self._art_lbl, 160)
            if art_changed and self._reactive_tint:
                self.set_ambient_color(extract_dominant_color(state.thumbnail_bytes))
        if has_dur:
            self._on_progress(state.position, state.duration)
        self._sync_popup_height()

    def _on_state(self, state) -> None:
        if sip.isdeleted(self):
            return
        if not state.has_session:
            self.set_ambient_color(None)
            self._render_empty()
            return

        has_dur = state.duration > 0
        is_err = state.app_name in ("Playback Error", "Stream Error", "File Not Found")
        self._cur_duration = state.duration
        self._cur_position = state.position

        is_local = self._local is not None and self._local.is_active
        has_ext_history = (not is_local) and bool(self._local is not None and self._local.history)

        # Fast in-place patch when only status/play/art changed for the same track
        if (
            self._rendered_mode == "active"
            and self._rendered_track_key == state.track_key
            and self._rendered_has_dur == has_dur
            and self._rendered_sessions == list(state.sessions)
            and self._rendered_err == is_err
            and self._rendered_ext_history == has_ext_history
        ):
            self._patch_active_state(state, has_dur)
            return

        self._reset_player_refs()
        self._rendered_mode = "active"
        self._rendered_track_key = state.track_key
        self._rendered_has_dur = has_dur
        self._rendered_sessions = list(state.sessions)
        self._rendered_err = is_err
        self._rendered_ext_history = has_ext_history

        # Multi-app SMTC session switcher
        if len(state.sessions) >= 2:
            sw = QHBoxLayout()
            sw.setSpacing(6)
            for aid, label in state.sessions[:4]:
                active = aid == state.app_id
                pill = QPushButton(label)
                pill.setCursor(Qt.CursorShape.PointingHandCursor)
                pill.setStyleSheet(
                    f"QPushButton {{ background: {'#3E3E41' if active else self.tokens.tile_bg};"
                    f" color: {self.tokens.fg}; border: none; border-radius: 6px;"
                    f" padding: 3px 9px; font-size: 11px; font-weight: {'600' if active else '400'}; }}"
                )
                pill.clicked.connect(lambda _, a=aid: self._svc.select_session(a) if self._svc else None)
                sw.addWidget(pill)
            sw.addStretch()
            self._player_box.addLayout(sw)

        # Elevated Hero Card: fixed compact height so it never stretches after empty/search views
        hero = GlassCard(self.tokens, radius=14, elevated=True)
        hero.setFixedHeight(86)
        hdr = QHBoxLayout(hero)
        hdr.setContentsMargins(12, 12, 10, 12)
        hdr.setSpacing(12)

        if self._thumb_cache_key != state.track_key or self._thumb_cache_pm is None:
            self._thumb_cache_key = state.track_key
            self._thumb_cache_pm = render_album_art_pixmap(state.thumbnail_bytes, self.tokens.fg, size=60, radius=10, dpr=2.0)
            self.set_ambient_color(
                extract_dominant_color(state.thumbnail_bytes)
                if self._reactive_tint and state.thumbnail_bytes else None
            )

        art_lbl = QLabel()
        art_lbl.setFixedSize(60, 60)
        art_lbl.setPixmap(self._thumb_cache_pm)
        art_lbl.setStyleSheet("background: transparent;")
        self._art_lbl = art_lbl
        hdr.addWidget(art_lbl)

        meta = QVBoxLayout()
        meta.setSpacing(4)
        meta.addStretch()
        full_title = state.title or "Unknown Title"
        title_lbl = _lbl(_elide(full_title, 206, 13, bold=True), self.tokens.fg, 13, bold=True)
        title_lbl.setToolTip(full_title)
        meta.addWidget(title_lbl)

        src_row = QHBoxLayout()
        src_row.setContentsMargins(0, 0, 0, 0)
        src_row.setSpacing(6)
        sub_txt = state.artist or state.app_name or "Media"
        sub_lbl = _lbl(_elide(sub_txt, 146, 11), self.tokens.fg_muted, 11)
        sub_lbl.setToolTip(f"{state.artist} · {state.app_name}" if state.artist else sub_txt)
        self._sub_lbl = sub_lbl
        src_row.addWidget(sub_lbl)
        if state.app_name:
            raw_src = state.app_name
            if state.app_id == "winbar_yt" and ("loading" in raw_src.lower() or "buffering" in raw_src.lower()):
                src_txt = "YouTube"
            else:
                src_txt = raw_src.split()[0][:12]
            src_badge = _lbl(src_txt, self.tokens.fg_muted, 11)
            src_badge.setStyleSheet(
                f"color: {self.tokens.fg_muted}; background: {self.tokens.tile_bg};"
                " border-radius: 5px; padding: 1px 6px;"
            )
            self._src_badge = src_badge
            src_row.addWidget(src_badge)
        src_row.addStretch()
        meta.addLayout(src_row)

        status_row = QHBoxLayout()
        status_row.setSpacing(8)
        eq = EqualizerBars(self.tokens, bar_count=3, width=12, height=11)
        eq.set_color("#E4E4E7" if self.tokens.is_dark else "#1D1D1F")
        eq.set_playing(state.is_playing)
        self._eq_bars = eq
        status_row.addWidget(eq)
        if state.app_id == "winbar_yt" and self._local is not None and self._local.current_track:
            yt_url = self._local.current_track.ref
            ext_btn = QPushButton()
            ext_btn.setIcon(render_svg_icon("open_external", self.tokens.fg, 12))
            ext_btn.setFixedSize(20, 20)
            ext_btn.setToolTip("Open on YouTube")
            ext_btn.setCursor(Qt.CursorShape.PointingHandCursor)
            ext_btn.setStyleSheet(
                f"QPushButton {{ background: transparent; border: none; border-radius: 5px; }}"
                f"QPushButton:hover {{ background: {self.tokens.pill_hover}; }}"
            )
            ext_btn.clicked.connect(lambda _c=False, u=yt_url: webbrowser.open(u))
            status_row.addWidget(ext_btn)
        status_row.addStretch()
        meta.addLayout(status_row)
        meta.addStretch()
        hdr.addLayout(meta, 1)

        # Dismiss (×) button: clears current song from bar without touching Recently Played
        dismiss_col = QVBoxLayout()
        dismiss_col.setContentsMargins(0, 0, 0, 0)
        dismiss_col.setSpacing(6)
        dismiss_btn = QPushButton()
        dismiss_col_hex = "#AEAEB2" if self.tokens.is_dark else "#6E6E73"
        dismiss_btn.setIcon(render_svg_icon("close_x", dismiss_col_hex, 12))
        dismiss_btn.setIconSize(QSize(12, 12))
        dismiss_btn.setFixedSize(22, 22)
        dismiss_btn.setToolTip("Remove from menu bar (keeps Recently Played)")
        dismiss_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        dismiss_btn.setStyleSheet(
            f"QPushButton {{ background: transparent; border: none; border-radius: 6px; }}"
            f"QPushButton:hover {{ background: {self.tokens.pill_hover}; }}"
        )

        def _do_dismiss() -> None:
            if callable(self._on_dismiss):
                self._on_dismiss()
            elif self._local is not None and self._local.is_active:
                self._local.stop()
            self._reset_player_refs()
            self._rendered_mode = ""
            self._render_empty()
            self._sync_popup_height()

        dismiss_btn.clicked.connect(_do_dismiss)
        dismiss_col.addWidget(dismiss_btn)
        if self._local is not None and self._local.is_active:
            more_btn = QPushButton("⋯")
            more_btn.setFixedSize(22, 22)
            more_btn.setToolTip("Output device, speed & sleep timer")
            more_btn.setCursor(Qt.CursorShape.PointingHandCursor)
            more_btn.setStyleSheet(
                f"QPushButton {{ background: transparent; color: {'#AEAEB2' if self.tokens.is_dark else '#6E6E73'};"
                f" border: none; border-radius: 6px; font-size: 13px; padding: 0px; }}"
                f"QPushButton:hover {{ background: {self.tokens.pill_hover}; }}"
            )

            def _open_more() -> None:
                from PyQt6.QtWidgets import QMenu

                menu = QMenu(more_btn)
                out_act = menu.addAction(f"Output: {self._local.output_device_name()}")
                out_act.setEnabled(False)
                menu.addSeparator()
                spd_menu = menu.addMenu(f"Speed ({self._local.playback_rate:g}×)")
                for rate in (0.75, 1.0, 1.25, 1.5, 2.0):
                    a = spd_menu.addAction(f"{rate:g}×")
                    a.setCheckable(True)
                    a.setChecked(abs(self._local.playback_rate - rate) < 0.01)
                    a.triggered.connect(lambda _c=False, r=rate: self._local.set_playback_rate(r))
                slp_menu = menu.addMenu(f"Sleep Timer ({self._local.sleep_timer_label})")
                for label, val in (("Off", 0), ("15 min", 15), ("30 min", 30), ("60 min", 60), ("End of track", "end")):
                    slp_menu.addAction(label, lambda v=val: self._local.set_sleep_timer(v))
                for popup_menu in (menu, spd_menu, slp_menu):
                    style_popup_menu(popup_menu, self.tokens)
                menu.exec(more_btn.mapToGlobal(more_btn.rect().bottomLeft()))

            more_btn.clicked.connect(_open_more)
            dismiss_col.addWidget(more_btn)
        dismiss_col.addStretch()
        hdr.addLayout(dismiss_col)
        self._player_box.addWidget(hero)

        # Inline status bar: calm amber pill for reconnecting, red card for terminal error
        ctrl_src = self._active_source()
        is_reconnecting = state.app_name.startswith(("Reconnecting", "Retrying", "Skipping"))
        if is_reconnecting and self._local is not None and self._local.is_active:
            rec_card = GlassCard(self.tokens, radius=9)
            rl_row = QHBoxLayout(rec_card)
            rl_row.setContentsMargins(10, 5, 10, 5)
            rl_row.addWidget(_lbl(state.app_name, "#FF9F0A", 11, bold=True), 1)
            self._error_box = rec_card
            self._player_box.addWidget(rec_card)
        elif is_err and self._local is not None and self._local.is_active:
            err_card = GlassCard(self.tokens, radius=9)
            el_row = QHBoxLayout(err_card)
            el_row.setContentsMargins(10, 6, 8, 6)
            el_row.setSpacing(6)
            el_row.addWidget(_lbl(state.app_name, "#FF453A", 11, bold=True), 1)
            for label, fn in (("Retry", self._local.retry_current), ("Skip", self._local.next_track)):
                eb = QPushButton(label)
                eb.setCursor(Qt.CursorShape.PointingHandCursor)
                eb.setStyleSheet(
                    f"QPushButton {{ background: {self.tokens.tile_bg}; color: {self.tokens.fg}; border: none;"
                    f" border-radius: 6px; padding: 3px 9px; font-size: 11px; font-weight: 600; }}"
                    f"QPushButton:hover {{ background: {self.tokens.tile_bg_hover}; }}"
                )
                eb.clicked.connect(fn)
                el_row.addWidget(eb)
            self._error_box = err_card
            self._player_box.addWidget(err_card)

        # Seek bar + tabular timestamps + live hover timestamp preview
        if has_dur:
            sb = _SeekBar(self.tokens)
            sb.set_duration(state.duration)
            sb.set_ratio(state.position / state.duration)
            sb.seek_requested.connect(lambda frac: ctrl_src.seek(frac * self._cur_duration) if (ctrl_src and self._cur_duration > 0) else None)
            self._seek_bar = sb
            self._player_box.addWidget(sb)

            tr = QHBoxLayout()
            el = _lbl(format_duration(state.position), self.tokens.fg_muted, 11)
            hv_lbl = _lbl("", self.tokens.fg, 11, bold=True)
            hv_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
            tot = _lbl(format_duration(state.duration), self.tokens.fg_muted, 11)
            sb.hover_time_changed.connect(hv_lbl.setText)
            self._elapsed_lbl = el
            self._hover_time_lbl = hv_lbl
            self._total_lbl = tot
            tr.addWidget(el)
            tr.addStretch()
            tr.addWidget(hv_lbl)
            tr.addStretch()
            tr.addWidget(tot)
            self._player_box.addLayout(tr)

        # Monochrome Transport Bar: Shuffle · Prev · Play/Pause · Next · Repeat
        ctrl = QHBoxLayout()
        ctrl.setSpacing(10)
        ctrl.addStretch()

        def _icon_btn(icon_name: str, sz: int, dim: int, on_click, active: bool = False, tip: str = "") -> QPushButton:
            b = QPushButton()
            b.setAccessibleName(tip or icon_name.replace("_", " "))
            ic_col = self.tokens.accent_blue if active else self.tokens.fg
            b.setIcon(render_svg_icon(icon_name, ic_col, sz))
            b.setIconSize(QSize(sz, sz))
            b.setFixedSize(dim, dim)
            b.setToolTip(tip)
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            b.setStyleSheet(
                f"QPushButton {{ background: transparent; border: none; border-radius: {dim // 2}px; }}"
                f"QPushButton:hover {{ background: {self.tokens.pill_hover}; }}"
                f"QPushButton:focus {{ border: 2px solid {self.tokens.focus_ring}; }}"
            )
            b.clicked.connect(on_click)
            return b

        is_local = self._local is not None and self._local.is_active
        shuf_on = self._local.is_shuffle if is_local else False
        rep_mode = self._local.repeat_mode if is_local else "off"

        shuf_btn = _icon_btn("shuffle", 15, 32, lambda: self._toggle_shuffle(shuf_btn), active=shuf_on, tip="Shuffle")
        prev_btn = _icon_btn("media_prev", 20, 36, lambda: ctrl_src.prev_track() if ctrl_src else send_media_key(VK_MEDIA_PREV_TRACK), tip="Previous")
        play_fg = "#09090B" if self.tokens.is_dark else "#FFFFFF"
        play_bg = "#FAFAFA" if self.tokens.is_dark else "#1D1D1F"
        play_hv = "#E4E4E7" if self.tokens.is_dark else "#3A3A3C"
        play_btn = _icon_btn("transport_pause" if state.is_playing else "transport_play", 20, 44, lambda: ctrl_src.toggle_play_pause() if ctrl_src else send_media_key(VK_MEDIA_PLAY_PAUSE), tip="Play / Pause")
        play_btn.setIcon(render_svg_icon("transport_pause" if state.is_playing else "transport_play", play_fg, 20))
        play_btn.setStyleSheet(
            f"QPushButton {{ background: {play_bg}; border: none; border-radius: 22px; }}"
            f"QPushButton:hover {{ background: {play_hv}; }}"
            f"QPushButton:focus {{ border: 1.5px solid {self.tokens.fg_muted}; }}"
        )
        next_btn = _icon_btn("media_next", 20, 36, lambda: ctrl_src.next_track() if ctrl_src else send_media_key(VK_MEDIA_NEXT_TRACK), tip="Next")
        rep_ic = "repeat_one" if rep_mode == "one" else "repeat"
        rep_btn = _icon_btn(rep_ic, 15, 32, lambda: self._cycle_repeat(rep_btn), active=(rep_mode != "off"), tip=f"Repeat: {rep_mode.title()}")
        self._play_btn = play_btn

        if is_local:
            ctrl.addWidget(shuf_btn)
        ctrl.addWidget(prev_btn)
        ctrl.addWidget(play_btn)
        ctrl.addWidget(next_btn)
        if is_local:
            ctrl.addWidget(rep_btn)
        ctrl.addStretch()
        self._player_box.addLayout(ctrl)

        # Sleek 26px Bento Volume Pill (only for BuiltInMusicPlayer)
        if is_local and self._local is not None:
            v_row = QHBoxLayout()
            v_row.setSpacing(8)
            cur_v = self._local.get_volume()
            mute_btn = QPushButton()
            mute_btn.setFixedSize(28, 28)
            mute_btn.setIcon(render_svg_icon("volume_mute" if cur_v == 0 else "volume_high", self.tokens.fg_muted, 14))
            mute_btn.setIconSize(QSize(14, 14))
            mute_btn.setCursor(Qt.CursorShape.PointingHandCursor)
            mute_btn.setStyleSheet(
                f"QPushButton {{ background: {self.tokens.surface_card}; border: 1px solid {self.tokens.border_subtle}; border-radius: 14px; }}"
                f"QPushButton:hover {{ background: {self.tokens.tile_bg_hover}; }}"
            )
            v_sl = CapsuleSlider(cur_v, 0, 100, self.tokens, icon_name=None, height=26, flat_pill=True)
            v_lbl = _lbl(f"{cur_v}%", self.tokens.fg_muted, 11)
            v_lbl.setFixedWidth(34)
            v_lbl.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)

            def _apply_vol(v: int) -> None:
                self._local.set_volume(v)
                v_lbl.setText(f"{v}%")
                mute_btn.setIcon(render_svg_icon("volume_mute" if v == 0 else "volume_high", self.tokens.fg_muted, 14))

            v_sl.valueChanged.connect(_apply_vol)
            mute_btn.clicked.connect(lambda: v_sl.setValue(0 if self._local.get_volume() > 0 else 80))
            v_row.addWidget(mute_btn)
            v_row.addWidget(v_sl, 1)
            v_row.addWidget(v_lbl)
            self._player_box.addLayout(v_row)
        elif has_ext_history:
            div = QWidget()
            div.setFixedHeight(1)
            div.setStyleSheet(f"background: {self.tokens.divider};")
            self._player_box.addWidget(div)
            self._add_recently_played(
                max_items=3,
                header_text="SWITCH TO RECENT MUSIC",
                external_playing=state.is_playing,
                external_app=state.app_name or "",
            )

        self._sync_popup_height()
        QTimer.singleShot(0, self._sync_popup_height)

    def _toggle_shuffle(self, btn: QPushButton) -> None:
        if self._local is None:
            return
        on = self._local.toggle_shuffle()
        btn.setIcon(render_svg_icon("shuffle", self.tokens.accent_blue if on else self.tokens.fg, 16))

    def _cycle_repeat(self, btn: QPushButton) -> None:
        if self._local is None:
            return
        mode = self._local.cycle_repeat()
        ic = "repeat_one" if mode == "one" else "repeat"
        btn.setIcon(render_svg_icon(ic, self.tokens.accent_blue if mode != "off" else self.tokens.fg, 16))
        btn.setToolTip(f"Repeat: {mode.title()}")

    # ------------------------------------------------------------------
    # Up Next Queue Tab
    # ------------------------------------------------------------------
    def _populate_queue_tab(self) -> None:
        lay = self._queue_page[1]
        _clear_box(lay)
        if self._local is None or not self._local.queue:
            lay.addWidget(_lbl("Queue is empty — play a song to build Up Next.", self.tokens.fg_muted, 11))
            lay.addStretch()
            return

        hdr = QHBoxLayout()
        hdr.addWidget(_lbl(f"UP NEXT  ({len(self._local.queue)})", self.tokens.fg_muted, 11, bold=True))
        hdr.addStretch()
        clr = QPushButton("Clear")
        clr.setCursor(Qt.CursorShape.PointingHandCursor)
        clr.setStyleSheet(
            f"QPushButton {{ background: transparent; color: {self.tokens.accent_red}; border: none; font-size: 11px; font-weight: 600; }}"
        )
        clr.clicked.connect(lambda: (self._local.clear_queue(), self._populate_queue_tab()))
        hdr.addWidget(clr)
        lay.addLayout(hdr)

        cur_idx = self._local.queue_index
        cur_playing = bool(self._local.is_active and self._local.state.is_playing)
        for i, tr in enumerate(self._local.queue):
            is_cur = i == cur_idx
            row = QHBoxLayout()
            row.setSpacing(4)
            cur_ic = ("transport_pause" if cur_playing else "transport_play") if is_cur else "music_note"
            dur_sfx = f"   {format_duration(tr.duration)}" if tr.duration > 0 else ""
            btn = QPushButton(f"  {_elide(tr.title, 200, 11)}{dur_sfx}")
            btn.setIcon(render_svg_icon(cur_ic, self.tokens.accent_blue if is_cur else self.tokens.fg, 12))
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            bg = "rgba(10, 132, 255, 0.16)" if is_cur else "transparent"
            btn.setStyleSheet(
                f"QPushButton {{ background: {bg}; color: {self.tokens.accent_blue if is_cur else self.tokens.fg};"
                f" border: none; border-radius: 7px; padding: 6px 8px; text-align: left; font-size: 11px; font-weight: {'600' if is_cur else '400'}; }}"
                f"QPushButton:hover {{ background: {self.tokens.pill_hover}; }}"
            )
            btn.clicked.connect(lambda _c=False, idx=i: (self._local.play_queue_index(idx), self._populate_queue_tab()))
            row.addWidget(btn, 1)
            if not is_cur:
                rm = QPushButton()
                rm.setIcon(render_svg_icon("close_x", self.tokens.fg, 10))
                rm.setFixedSize(22, 22)
                rm.setCursor(Qt.CursorShape.PointingHandCursor)
                rm.setStyleSheet(
                    f"QPushButton {{ background: transparent; border: none; border-radius: 6px; }}"
                    f"QPushButton:hover {{ background: {self.tokens.pill_hover}; }}"
                )
                rm.clicked.connect(lambda _c=False, idx=i: (self._local.remove_queue_item(idx), self._populate_queue_tab()))
                row.addWidget(rm)
            lay.addLayout(row)
        lay.addStretch()

    # ------------------------------------------------------------------
    # Local ~/Music Library Tab
    # ------------------------------------------------------------------
    def _populate_local_tab(self) -> None:
        lay = self._local_page[1]
        _clear_box(lay)
        all_tracks = self._library.tracks
        tracks = all_tracks[:self._local_limit]
        if self._library.scanning:
            lay.addWidget(_lbl("Indexing music folders…", self.tokens.fg_muted, 11))
        if self._library.error:
            lay.addWidget(_lbl("Could not index music. Check your folders and retry.", self.tokens.fg_muted, 11))
        refresh = QPushButton("Refresh library")
        refresh.clicked.connect(lambda: self._library.refresh(force=True))
        lay.addWidget(refresh)
        if not tracks:
            lay.addWidget(_lbl("No audio files found. Add folders in Settings → Widgets.", self.tokens.fg_muted, 11))
            lay.addStretch()
            return

        hdr = QHBoxLayout()
        hdr.addWidget(_lbl(f"LIBRARY  ({len(tracks)} of {len(all_tracks)})", self.tokens.fg_muted, 11, bold=True))
        hdr.addStretch()
        shuf = QPushButton("  Shuffle All")
        shuf.setIcon(render_svg_icon("shuffle", self.tokens.fg, 11))
        shuf.setCursor(Qt.CursorShape.PointingHandCursor)
        shuf.setStyleSheet(
            f"QPushButton {{ background: {self.tokens.tile_bg}; color: {self.tokens.fg}; border: none;"
            f" border-radius: 6px; padding: 3px 8px; font-size: 11px; font-weight: 600; }}"
            f"QPushButton:hover {{ background: {self.tokens.tile_bg_hover}; }}"
        )
        shuf.clicked.connect(lambda: (self._svc.pause() if (self._svc is not None and self._svc.state.is_playing) else None, self._local.shuffle_play_list(all_tracks) if self._local else None, self._tabs.set_selected("player", animate=True), self._stack.setCurrentIndex(0)))
        hdr.addWidget(shuf)
        lay.addLayout(hdr)

        cur_ref = self._local.current_track.ref if (self._local is not None and self._local.current_track) else ""
        for tr in tracks:
            is_cur = tr.ref == cur_ref
            b = QPushButton(f"  {_elide(tr.title, 250, 11)}")
            b.setIcon(render_svg_icon("music_note", self.tokens.accent_blue if is_cur else self.tokens.fg, 12))
            b.setToolTip(f"{tr.title} — {tr.artist}")
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            bg = "rgba(10, 132, 255, 0.16)" if is_cur else "transparent"
            b.setStyleSheet(
                f"QPushButton {{ background: {bg}; color: {self.tokens.accent_blue if is_cur else self.tokens.fg};"
                f" border: none; border-radius: 7px; padding: 5px 8px; text-align: left; font-size: 11px;"
                f" font-weight: {'600' if is_cur else '400'}; }}"
                f"QPushButton:hover {{ background: {self.tokens.pill_hover}; }}"
            )
            b.clicked.connect(lambda _c=False, track=tr: self._play_music_track(track, queue=all_tracks))
            lay.addWidget(b)
        if len(tracks) < len(all_tracks):
            more = QPushButton("Show 60 more")
            more.clicked.connect(self._show_more_local)
            lay.addWidget(more)
        lay.addStretch()

    def _show_more_local(self):
        self._local_limit += 60
        self._populate_local_tab()

    def _on_progress(self, pos: float, dur: float) -> None:
        if sip.isdeleted(self):
            return
        self._cur_position = pos
        self._cur_duration = dur
        if self._seek_bar is not None and not sip.isdeleted(self._seek_bar) and dur > 0:
            self._seek_bar.set_duration(dur)
            self._seek_bar.set_ratio(pos / dur)
        if self._elapsed_lbl is not None and not sip.isdeleted(self._elapsed_lbl):
            self._elapsed_lbl.setText(format_duration(pos))
        if self._total_lbl is not None and not sip.isdeleted(self._total_lbl) and dur > 0:
            self._total_lbl.setText(format_duration(dur))

    def closeEvent(self, event) -> None:  # type: ignore[override]
        self._search_seq += 1
        self._local_search_timer.stop()
        if self._svc is not None:
            try:
                self._svc.state_changed.disconnect(self._refresh_from_sources)
                self._svc.progress_changed.disconnect(self._on_progress_smtc)
            except Exception:
                pass
        if self._local is not None:
            try:
                self._local.state_changed.disconnect(self._refresh_from_sources)
                self._local.progress_changed.disconnect(self._on_progress_local)
                self._local.queue_changed.disconnect(self._on_queue_changed)
            except Exception:
                pass
        super().closeEvent(event)

