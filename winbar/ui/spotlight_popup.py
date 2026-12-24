"""Upgraded macOS-style Spotlight floating launcher with real app icons, ghost completion & preview pane."""

from __future__ import annotations

import os
import subprocess
import threading
import webbrowser
from pathlib import Path
from typing import Callable

from PyQt6 import sip
from PyQt6.QtCore import QFileInfo, QPoint, QRect, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QFontMetrics, QGuiApplication, QIcon, QImage, QPixmap
from PyQt6.QtWidgets import (
    QFileIconProvider,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QPushButton,
    QScrollArea,
    QVBoxLayout,
    QWidget,
)

from winbar.appbar import apply_acrylic_blur, set_window_rounded_region
from winbar.icons import render_svg_pixmap
from winbar.popups.base import MacPopup, VK_LBUTTON, VK_RBUTTON, _user32
from winbar.ui.motion import scaled_ms
from winbar.services.spotlight_service import (
    SpotlightResult,
    eval_currency_conversion,
    eval_math,
    eval_unit_conversion,
    get_recent_launches,
    parse_web_bang,
    record_launch,
    search_apps,
    search_user_files,
)
from winbar.theme import MacThemeTokens
from winbar.ui.controls import IconBadge

_ICON_CACHE: dict[str, QIcon] = {}
_ICON_PROVIDER: QFileIconProvider | None = None
_IMG_EXTS = {".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif"}


def _get_native_icon(path: str) -> QIcon | None:
    if not path:
        return None
    cached = _ICON_CACHE.get(path)
    if cached is not None:
        return cached
    global _ICON_PROVIDER
    try:
        if _ICON_PROVIDER is None:
            _ICON_PROVIDER = QFileIconProvider()
        info = QFileInfo(path)
        if not info.exists():
            return None
        ic = _ICON_PROVIDER.icon(info)
        if not ic.isNull():
            if len(_ICON_CACHE) > 200:
                _ICON_CACHE.pop(next(iter(_ICON_CACHE)))
            _ICON_CACHE[path] = ic
            return ic
    except Exception:
        pass
    return None


def _lbl(text: str, color: str, size: int = 12, bold: bool = False) -> QLabel:
    l = QLabel(text)
    f = QFont()
    f.setPixelSize(int(size))
    f.setWeight(QFont.Weight.DemiBold if bold else QFont.Weight.Normal)
    l.setFont(f)
    l.setStyleSheet(f"color: {color}; background: transparent;")
    return l


def _elide(text: str, max_px: int, size: int = 12, bold: bool = False) -> str:
    f = QFont()
    f.setPixelSize(size)
    f.setWeight(QFont.Weight.DemiBold if bold else QFont.Weight.Normal)
    return QFontMetrics(f).elidedText(text, Qt.TextElideMode.ElideRight, max_px)


def _clear_lay(lay) -> None:
    while lay.count():
        it = lay.takeAt(0)
        w = it.widget()
        if w is not None and not sip.isdeleted(w):
            # Never setParent(None) on visible widgets (prevents centered flash windows)
            w.hide()
            w.deleteLater()
        elif it.layout() is not None:
            sub = it.layout()
            _clear_lay(sub)
            sub.deleteLater()


def _reveal_in_explorer(path: str) -> None:
    try:
        p = Path(path)
        if p.exists():
            subprocess.Popen(["explorer", "/select,", str(p)], shell=False)
    except Exception:
        pass


class _SpotlightInput(QLineEdit):
    """QLineEdit with subtle ghost prefix completion overlay like macOS Spotlight."""

    def __init__(self, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._tokens = tokens
        self._ghost = ""
        self.setStyleSheet(
            f"QLineEdit {{ background: transparent; border: none; color: {tokens.fg};"
            f" font-size: 22px; font-weight: 400; padding: 4px 0; }}"
        )

    def set_ghost(self, full_text: str) -> None:
        cur = self.text()
        if cur and full_text.lower().startswith(cur.lower()) and len(full_text) > len(cur):
            self._ghost = cur + full_text[len(cur):]
        else:
            self._ghost = ""
        self.update()

    def ghost_text(self) -> str:
        return self._ghost

    def paintEvent(self, event) -> None:  # type: ignore[override]
        super().paintEvent(event)
        if not self._ghost or not self.text():
            return
        from PyQt6.QtGui import QPainter

        p = QPainter(self)
        p.setFont(self.font())
        fm = self.fontMetrics()
        cur = self.text()
        suffix = self._ghost[len(cur):]
        cur_w = fm.horizontalAdvance(cur)
        cr = self.contentsRect()
        x = cr.left() + cur_w + 2
        y = cr.top() + (cr.height() + fm.ascent() - fm.descent()) // 2
        p.setPen(QColor(235, 235, 245, 85) if self._tokens.is_dark else QColor(0, 0, 0, 75))
        p.drawText(x, y, suffix)
        p.end()


class SpotlightPopup(MacPopup):
    _files_ready = pyqtSignal(int, list)  # (seq, list[SpotlightResult])

    def __init__(
        self,
        tokens: MacThemeTokens,
        commands: list[tuple[str, str, str, str, Callable[[], None]]] | None = None,
        clipboard_history: list[str] | None = None,
        on_play_music: Callable[[str], None] | None = None,
        enable_files: bool = True,
        enable_conversions: bool = True,
        enable_clipboard: bool = True,
        enable_recents: bool = True,
        hotkey_hint: str = "Alt+Space",
        enable_blur: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(tokens, width=680, parent=parent, enable_blur=enable_blur)
        self._commands = commands or []  # (key, title, subtitle, icon_name, fn)
        self._cmd_map: dict[str, Callable[[], None]] = {k: fn for k, _, _, _, fn in self._commands}
        self._clipboard = list(clipboard_history or [])
        self._on_play_music = on_play_music
        self._enable_files = enable_files
        self._enable_conversions = enable_conversions
        self._enable_clipboard = enable_clipboard
        self._enable_recents = enable_recents

        self._rows: list[tuple[QPushButton, SpotlightResult]] = []
        self._sel_idx = 0
        self._file_hits: list[SpotlightResult] = []
        self._search_seq = 0

        self._file_timer = QTimer(self)
        self._file_timer.setSingleShot(True)
        self._file_timer.setInterval(80)
        self._file_timer.timeout.connect(self._run_file_search)
        self._files_ready.connect(self._on_files_ready)
        from winbar.services.spotlight_service import currency_events
        currency_events().changed.connect(self._on_currency_changed)

        # ---- Top Search Bar ----
        s_row = QHBoxLayout()
        s_row.setContentsMargins(8, 8, 8, 8)
        s_row.setSpacing(14)
        ic_lbl = QLabel()
        ic_lbl.setPixmap(render_svg_pixmap("search", "#98989D" if tokens.is_dark else "#6E6E73", 23, dpr=2.0))
        ic_lbl.setFixedSize(26, 26)
        ic_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
        ic_lbl.setStyleSheet("background: transparent;")
        s_row.addWidget(ic_lbl)

        self._inp = _SpotlightInput(tokens)
        self._inp.setPlaceholderText("Spotlight Search")
        self._inp.setClearButtonEnabled(True)
        self._inp.textChanged.connect(self._on_text_changed)
        self._inp.returnPressed.connect(lambda: self._execute_selected(reveal=False))
        s_row.addWidget(self._inp, 1)

        hint_col = "#8E8E93" if tokens.is_dark else "#6E6E73"
        hint_bg = "rgba(255,255,255,0.08)" if tokens.is_dark else "rgba(0,0,0,0.06)"
        self._hk_lbl = _lbl(hotkey_hint, hint_col, 10, bold=True)
        self._hk_lbl.setStyleSheet(
            f"color: {hint_col}; background: {hint_bg}; border-radius: 6px; padding: 3px 8px;"
        )
        s_row.addWidget(self._hk_lbl)
        self.body.addLayout(s_row)

        # ---- Divider (hidden when compact idle with no recents) ----
        self._divider = QWidget()
        self._divider.setFixedHeight(1)
        self._divider.setStyleSheet(f"background: {tokens.divider};")
        self.body.addWidget(self._divider)

        # ---- Split Two-Column Results + Preview Pane ----
        self._split_wrap = QWidget()
        self._split_wrap.setStyleSheet("background: transparent;")
        split = QHBoxLayout(self._split_wrap)
        split.setContentsMargins(0, 4, 0, 2)
        split.setSpacing(10)

        # Left column: roomy scrollable categorized list
        self._list_scroll = QScrollArea()
        self._list_scroll.setWidgetResizable(True)
        self._list_scroll.setFrameShape(QScrollArea.Shape.NoFrame)
        self._list_scroll.setFixedWidth(286)
        self._list_scroll.setMinimumHeight(240)
        self._list_scroll.setMaximumHeight(420)
        sb_c = "rgba(255,255,255,0.22)" if tokens.is_dark else "rgba(0,0,0,0.20)"
        self._list_scroll.setStyleSheet(
            f"QScrollArea {{ background: transparent; border: none; }}"
            f"QScrollBar:vertical {{ background: transparent; width: 6px; }}"
            f"QScrollBar::handle:vertical {{ background: {sb_c}; border-radius: 3px; min-height: 28px; }}"
            f"QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical {{ height: 0; }}"
        )
        list_inner = QWidget()
        list_inner.setStyleSheet("background: transparent;")
        self._list_lay = QVBoxLayout(list_inner)
        self._list_lay.setContentsMargins(0, 4, 6, 8)
        self._list_lay.setSpacing(3)
        self._list_scroll.setWidget(list_inner)
        split.addWidget(self._list_scroll)

        # Vertical hairline separator
        v_div = QWidget()
        v_div.setFixedWidth(1)
        v_div.setStyleSheet(f"background: {tokens.divider};")
        split.addWidget(v_div)

        # Right column: wide, airy macOS Preview Pane
        self._preview_card = QWidget()
        self._preview_card.setFixedWidth(346)
        self._preview_card.setMinimumHeight(240)
        self._preview_card.setStyleSheet("background: transparent;")
        self._preview_lay = QVBoxLayout(self._preview_card)
        self._preview_lay.setContentsMargins(16, 16, 16, 16)
        self._preview_lay.setSpacing(8)
        split.addWidget(self._preview_card, 1)

        self.body.addWidget(self._split_wrap)

        # ---- Footer micro-hints ----
        f_div = QWidget()
        f_div.setFixedHeight(1)
        f_div.setStyleSheet(f"background: {tokens.divider};")
        self.body.addWidget(f_div)
        self._footer = _lbl("↑↓ Navigate   ·   ↵ Open   ·   Ctrl+↵ Reveal   ·   Tab Complete   ·   Esc Clear", tokens.fg_muted, 10)
        self._footer.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.body.addWidget(self._footer)

        self._render_results()
        QTimer.singleShot(40, lambda: None if sip.isdeleted(self._inp) else self._inp.setFocus())

    def clear_clipboard_history(self) -> None:
        """Immediately erase in-memory clipboard snapshot when capture is disabled or cleared."""
        self._clipboard.clear()
        self._enable_clipboard = False
        self._render_results()

    def show_spotlight_centered(self, anchor: QWidget | None = None) -> None:
        """Show centered in the upper ~20% of the active monitor, matching macOS Spotlight."""
        from PyQt6.QtGui import QCursor

        if anchor is not None and not sip.isdeleted(anchor):
            self._anchor_rect = QRect(anchor.mapToGlobal(QPoint(0, 0)), anchor.size())
        else:
            self._anchor_rect = QRect()

        screen = QGuiApplication.screenAt(QCursor.pos()) or QGuiApplication.primaryScreen()
        if screen is not None:
            geo = screen.availableGeometry()
            target_w = max(360, min(680 + self._shadow_pad * 2, geo.width() - 24))
            self.setFixedWidth(target_w)
            show_preview = (target_w - self._shadow_pad * 2) >= 560
            self._preview_card.setVisible(show_preview)
        self.adjustSize()
        end_pos = self.pos()
        if screen is not None:
            geo = screen.availableGeometry()
            x = geo.left() + (geo.width() - self.width()) // 2
            y = geo.top() + int(geo.height() * 0.20)
            end_pos = QPoint(x, y)
        start_pos = QPoint(end_pos.x(), end_pos.y() - 14)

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
            dpr = float(screen.devicePixelRatio()) if screen is not None else 1.0
            set_window_rounded_region(hwnd, self.width(), self.height(), self._radius, dpr)
            apply_acrylic_blur(hwnd, self.tokens.popup_bg_rgb, 0.56, 75)
        self.raise_()
        self.activateWindow()
        self._prev_btn_down = bool(
            (_user32.GetAsyncKeyState(VK_LBUTTON) & 0x8000) or (_user32.GetAsyncKeyState(VK_RBUTTON) & 0x8000)
        )
        self._outside_timer.start()
        self._animate_open(start_pos, end_pos, open_ms=220)
        QTimer.singleShot(30, lambda: None if sip.isdeleted(self._inp) else self._inp.setFocus())

    # ------------------------------------------------------------------
    # Keyboard Handling
    # ------------------------------------------------------------------
    def keyPressEvent(self, event) -> None:  # type: ignore[override]
        key = event.key()
        mods = event.modifiers()
        if key == Qt.Key.Key_Escape:
            if self._inp.text().strip():
                self._inp.clear()
                event.accept()
                return
            self.close()
            event.accept()
            return
        if key == Qt.Key.Key_Down and self._rows:
            self._set_selected((self._sel_idx + 1) % len(self._rows))
            event.accept()
            return
        if key == Qt.Key.Key_Up and self._rows:
            self._set_selected((self._sel_idx - 1) % len(self._rows))
            event.accept()
            return
        if key == Qt.Key.Key_Tab:
            gt = self._inp.ghost_text()
            if gt:
                self._inp.setText(gt)
                self._inp.setCursorPosition(len(gt))
                event.accept()
                return
            if self._rows:
                self._set_selected((self._sel_idx + 1) % len(self._rows))
                event.accept()
                return
        if key in (Qt.Key.Key_Return, Qt.Key.Key_Enter) and (mods & Qt.KeyboardModifier.ControlModifier):
            self._execute_selected(reveal=True)
            event.accept()
            return
        super().keyPressEvent(event)

    # ------------------------------------------------------------------
    # Search Pipeline
    # ------------------------------------------------------------------
    def _on_text_changed(self, text: str) -> None:
        self._search_seq += 1
        self._file_hits = []
        q = text.strip()
        if self._enable_files and len(q) >= 2 and not q.lower().startswith(("play ", "music ", "cb ", "clip ")):
            self._file_timer.start()
        else:
            self._file_timer.stop()
        self._render_results()

    def _run_file_search(self) -> None:
        seq = self._search_seq
        q = self._inp.text().strip()
        if len(q) < 2:
            return

        def _worker() -> None:
            hits = search_user_files(q, limit=5, is_cancelled=lambda: seq != self._search_seq)
            if not sip.isdeleted(self) and seq == self._search_seq:
                self._files_ready.emit(seq, hits)

        threading.Thread(target=_worker, name="WinBar-FileSearch", daemon=True).start()

    def _on_currency_changed(self):
        if not self._closing and self._enable_conversions:
            self._render_results()

    def _on_files_ready(self, seq: int, hits: list) -> None:
        if sip.isdeleted(self) or seq != self._search_seq:
            return
        self._file_hits = hits
        self._render_results()

    def _gather_sections(self, q: str) -> list[tuple[str, list[SpotlightResult]]]:
        if not q:
            if self._enable_recents:
                recents = get_recent_launches(limit=4)
                if recents:
                    return [("RECENT LAUNCHES", recents)]
            return []

        sections: list[tuple[str, list[SpotlightResult]]] = []
        ql = q.lower()

        # 1. Play music command ("play <song>" / "music <song>")
        if self._on_play_music is not None:
            for prefix in ("play ", "music "):
                if ql.startswith(prefix) and q[len(prefix):].strip():
                    song = q[len(prefix):].strip()
                    sections.append((
                        "MUSIC PLAYER",
                        [
                            SpotlightResult(
                                kind="music",
                                title=f'Play "{song}"',
                                subtitle="Search & stream in WinBar Music Player",
                                tag="Play",
                                icon_name="media_play",
                                target=song,
                                score=130.0,
                                accent_tint="#30D158",
                            )
                        ],
                    ))
                    return sections

        # 2. Clipboard search ("cb" / "clip <query>")
        if self._enable_clipboard and self._clipboard and (ql in ("cb", "clip", "clipboard") or ql.startswith(("cb ", "clip "))):
            cq = ""
            if " " in ql:
                cq = q.split(None, 1)[1].strip().lower()
            cb_hits = [
                SpotlightResult(
                    kind="clipboard",
                    title=item.replace("\n", " ").strip()[:80],
                    subtitle="Press Enter to copy to clipboard",
                    tag="Copy",
                    icon_name="clipboard",
                    target=item,
                    score=100.0,
                )
                for item in self._clipboard
                if (not cq or cq in item.lower())
            ][:6]
            if cb_hits:
                sections.append(("CLIPBOARD HISTORY", cb_hits))
                return sections

        # 3. Calculator & Instant Conversions
        calc_hits: list[SpotlightResult] = []
        m_res = eval_math(q)
        if m_res is not None:
            calc_hits.append(
                SpotlightResult(
                    kind="math",
                    title=f"= {m_res[0]}",
                    subtitle=m_res[1],
                    tag="Copy",
                    icon_name="sparkles",
                    target=m_res[0].replace(",", ""),
                    score=140.0,
                    accent_tint=self.tokens.accent_blue,
                )
            )
        if self._enable_conversions:
            u_res = eval_unit_conversion(q)
            if u_res is not None:
                calc_hits.append(
                    SpotlightResult(
                        kind="unit",
                        title=u_res[0],
                        subtitle=u_res[1],
                        tag="Copy",
                        icon_name="sparkles",
                        target=u_res[0],
                        score=138.0,
                        accent_tint=self.tokens.accent_blue,
                    )
                )
            fx_res = eval_currency_conversion(q)
            if fx_res is not None:
                calc_hits.append(
                    SpotlightResult(
                        kind="currency" if fx_res.value else "status",
                        title=fx_res.title,
                        subtitle=fx_res.subtitle,
                        tag="Copy" if fx_res.value else fx_res.state.title(),
                        icon_name="sparkles",
                        target=fx_res.value,
                        score=138.0,
                        accent_tint=self.tokens.accent_green,
                    )
                )
        if calc_hits:
            sections.append(("CALCULATOR", calc_hits))

        # 4. Web Bangs / Direct URLs
        bang = parse_web_bang(q)
        if bang is not None and (len(q.split()) >= 2 and q.split()[0].lower() in ("g", "yt", "gh", "w") or bang.tag == "URL"):
            sections.append(("WEB", [bang]))

        # 5. Applications (fuzzy + acronym + frecency)
        apps = search_apps(q, limit=6)
        if apps:
            sections.append(("APPLICATIONS", apps))

        # 6. System & WinBar Commands
        cmd_hits: list[SpotlightResult] = []
        for key, title, sub, ic, _fn in self._commands:
            if ql in key or ql in title.lower():
                score = 105.0 if key.startswith(ql) or title.lower().startswith(ql) else 75.0
                cmd_hits.append(
                    SpotlightResult(
                        kind="command",
                        title=title,
                        subtitle=sub,
                        tag="Action",
                        icon_name=ic,
                        target=key,
                        score=score,
                    )
                )
        cmd_hits.sort(key=lambda r: -r.score)
        if cmd_hits:
            sections.append(("COMMANDS", cmd_hits[:5]))

        # 7. Files & Folders (populated asynchronously)
        if self._file_hits:
            sections.append(("FILES & FOLDERS", self._file_hits[:5]))

        # 8. Web fallback if nothing else matched
        if not sections:
            import urllib.parse

            sections.append((
                "WEB SEARCH",
                [
                    SpotlightResult(
                        kind="web",
                        title=f'Search Google for "{q}"',
                        subtitle="Open in default browser",
                        tag="Web",
                        icon_name="globe",
                        target=f"https://www.google.com/search?q={urllib.parse.quote(q)}",
                        score=10.0,
                    )
                ],
            ))
        return sections

    def _render_results(self) -> None:
        if sip.isdeleted(self):
            return
        prev_target = self._rows[self._sel_idx][1].target if (self._rows and 0 <= self._sel_idx < len(self._rows)) else None
        self._rows.clear()
        _clear_lay(self._list_lay)

        q = self._inp.text().strip()
        sections = self._gather_sections(q)
        if not sections:
            self._inp.set_ghost("")
            self._hk_lbl.show()
            self._divider.hide()
            self._split_wrap.hide()
            self._footer.hide()
            self.adjustSize()
            return

        self._hk_lbl.setVisible(not bool(q))
        self._divider.show()
        self._split_wrap.show()
        self._footer.show()

        # Promote the #1 result into a dedicated "Top Hit" section (just like macOS Spotlight)
        if q and len(sections) >= 1 and len(sections[0][1]) >= 1:
            first_sec_title, first_items = sections[0]
            top_item = first_items[0]
            rem = first_items[1:]
            new_sections: list[tuple[str, list[SpotlightResult]]] = [("Top Hit", [top_item])]
            if rem:
                new_sections.append((first_sec_title.title(), rem))
            for st, sits in sections[1:]:
                new_sections.append((st.title(), sits))
            sections = new_sections
        else:
            sections = [(st.title(), sits) for st, sits in sections]

        # Ghost autocomplete from top hit
        first_item = sections[0][1][0]
        if first_item.kind in ("app", "command") and first_item.title.lower().startswith(q.lower()):
            self._inp.set_ghost(first_item.title)
        else:
            self._inp.set_ghost("")

        new_sel = 0
        for s_i, (sec_title, items) in enumerate(sections):
            if s_i > 0:
                self._list_lay.addSpacing(8)
            hl = _lbl(sec_title, "#98989D" if self.tokens.is_dark else "#6E6E73", 11, bold=True)
            hl.setMinimumHeight(20)
            hl.setContentsMargins(8, 2, 0, 2)
            self._list_lay.addWidget(hl)
            for item in items:
                btn = self._make_row_btn(item)
                self._list_lay.addWidget(btn)
                idx = len(self._rows)
                self._rows.append((btn, item))
                if prev_target and item.target == prev_target:
                    new_sel = idx
        self._list_lay.addStretch()
        self._set_selected(new_sel)
        self.adjustSize()

    def _make_row_btn(self, item: SpotlightResult) -> QPushButton:
        has_sub = bool(item.subtitle and item.kind in ("math", "unit", "currency", "music"))
        btn = QPushButton()
        btn.setEnabled(item.kind != "status")
        btn.setFixedHeight(44 if has_sub else 34)
        btn.setCursor(Qt.CursorShape.PointingHandCursor)
        rl = QHBoxLayout(btn)
        rl.setContentsMargins(8, 3, 8, 3)
        rl.setSpacing(10)

        native_ic = _get_native_icon(item.target) if item.kind in ("app", "file") else None
        if native_ic is not None:
            ic_lbl = QLabel()
            ic_lbl.setFixedSize(20, 20)
            ic_lbl.setPixmap(native_ic.pixmap(20, 20))
            ic_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
            ic_lbl.setStyleSheet("background: transparent;")
            ic_lbl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            rl.addWidget(ic_lbl)
        else:
            badge = IconBadge(
                item.icon_name,
                self.tokens,
                size=21,
                active=bool(item.accent_tint),
                circular=False,
                tint_hex=item.accent_tint,
            )
            badge.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            rl.addWidget(badge)

        col = QVBoxLayout()
        col.setSpacing(0)
        tl = _lbl(_elide(item.title, 220, 14, bold=False), self.tokens.fg, 14, bold=False)
        tl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        col.addWidget(tl)
        sl = None
        if item.subtitle and item.kind in ("math", "unit", "currency", "music"):
            sl = _lbl(_elide(item.subtitle, 220, 11), self.tokens.fg_muted, 11)
            sl.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            col.addWidget(sl)
        rl.addLayout(col, 1)

        tg = None
        if item.kind in ("math", "unit", "currency", "music", "web"):
            tg = _lbl(item.tag, self.tokens.fg_muted, 10, bold=True)
            tg.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
            rl.addWidget(tg)

        btn.setProperty("_sub_lbl", sl)
        btn.setProperty("_tag_lbl", tg)
        btn.clicked.connect(lambda _c=False, it=item: self._execute_item(it, reveal=False))
        return btn

    def _set_selected(self, idx: int) -> None:
        if not self._rows:
            return
        self._sel_idx = max(0, min(len(self._rows) - 1, idx))
        t = self.tokens
        sel_bg = t.accent_blue if t.is_dark else "rgba(10, 132, 255, 0.16)"
        sel_muted = "rgba(255, 255, 255, 0.84)" if t.is_dark else t.fg_muted
        for i, (btn, _item) in enumerate(self._rows):
            if sip.isdeleted(btn):
                continue
            active = i == self._sel_idx
            if active:
                btn.setStyleSheet(
                    f"QPushButton {{ background: {sel_bg}; border: none; border-radius: 8px; text-align: left; }}"
                )
            else:
                btn.setStyleSheet(
                    f"QPushButton {{ background: transparent; border: none; border-radius: 8px; text-align: left; }}"
                    f"QPushButton:hover {{ background: {t.pill_hover}; }}"
                )
            sl = btn.property("_sub_lbl")
            if sl is not None and not sip.isdeleted(sl):
                sl.setStyleSheet(f"color: {sel_muted if active else t.fg_muted}; background: transparent;")
            tg = btn.property("_tag_lbl")
            if tg is not None and not sip.isdeleted(tg):
                tg.setStyleSheet(f"color: {sel_muted if active else t.fg_muted}; background: transparent;")
        self._list_scroll.ensureWidgetVisible(self._rows[self._sel_idx][0], 0, 12)
        self._update_preview(self._rows[self._sel_idx][1])

    # ------------------------------------------------------------------
    # Right-Side Context Preview Pane
    # ------------------------------------------------------------------
    def _update_preview(self, item: SpotlightResult) -> None:
        _clear_lay(self._preview_lay)
        t = self.tokens

        if item.kind in ("math", "unit", "currency"):
            self._preview_lay.addStretch()
            val_txt = item.title.lstrip("= ").strip()
            big = _lbl(_elide(val_txt, 300, 42, bold=True), t.fg, 42, bold=True)
            big.setAlignment(Qt.AlignmentFlag.AlignCenter)
            big.setWordWrap(True)
            self._preview_lay.addWidget(big)
            sub = _lbl(item.subtitle, t.fg_muted, 14)
            sub.setAlignment(Qt.AlignmentFlag.AlignCenter)
            sub.setWordWrap(True)
            self._preview_lay.addWidget(sub)
            self._preview_lay.addSpacing(14)
            cp = QPushButton("Press Return to copy")
            cp.setCursor(Qt.CursorShape.PointingHandCursor)
            cp.setStyleSheet(
                f"QPushButton {{ background: transparent; color: {t.fg_muted}; border: none;"
                f" font-size: 12px; padding: 4px 8px; }}"
                f"QPushButton:hover {{ color: {t.fg}; }}"
            )
            cp.clicked.connect(lambda: self._execute_item(item, reveal=False))
            self._preview_lay.addWidget(cp, alignment=Qt.AlignmentFlag.AlignHCenter)
            self._preview_lay.addStretch()
            return

        # Hero icon / image thumbnail (authentic macOS 96x96 size)
        self._preview_lay.addStretch()
        art = QLabel()
        art.setAlignment(Qt.AlignmentFlag.AlignCenter)
        art.setStyleSheet("background: transparent;")
        shown_img = False
        if item.kind == "file" and Path(item.target).suffix.lower() in _IMG_EXTS and Path(item.target).is_file():
            img = QImage(item.target)
            if not img.isNull():
                pm = QPixmap.fromImage(img.scaled(240, 150, Qt.AspectRatioMode.KeepAspectRatio, Qt.TransformationMode.SmoothTransformation))
                art.setPixmap(pm)
                shown_img = True
        if not shown_img:
            native_ic = _get_native_icon(item.target) if item.kind in ("app", "file") else None
            if native_ic is not None:
                art.setPixmap(native_ic.pixmap(96, 96))
            else:
                bd = IconBadge(item.icon_name, t, size=88, active=bool(item.accent_tint), circular=False, tint_hex=item.accent_tint)
                self._preview_lay.addWidget(bd, alignment=Qt.AlignmentFlag.AlignHCenter)
                art = None  # type: ignore[assignment]
        if art is not None:
            self._preview_lay.addWidget(art, alignment=Qt.AlignmentFlag.AlignHCenter)

        self._preview_lay.addSpacing(8)
        name = _lbl(_elide(item.title, 300, 20, bold=True), t.fg, 20, bold=True)
        name.setAlignment(Qt.AlignmentFlag.AlignCenter)
        name.setWordWrap(True)
        self._preview_lay.addWidget(name)

        meta_lines = []
        if item.kind == "app":
            meta_lines.append("Application")
        elif item.kind == "file":
            meta_lines.append("Folder" if item.extra.get("is_dir") == "1" else "Document")
            if item.extra.get("size"):
                meta_lines.append(f"{item.extra['size']}  ·  {item.extra.get('modified', '')}")
        elif item.subtitle:
            meta_lines.append(item.subtitle)

        if meta_lines:
            ml = _lbl("\n".join(meta_lines), t.fg_muted, 13)
            ml.setAlignment(Qt.AlignmentFlag.AlignCenter)
            ml.setWordWrap(True)
            self._preview_lay.addWidget(ml)

        self._preview_lay.addSpacing(12)
        hint_lbl = _lbl("Press Return to copy" if item.kind == "clipboard" else "Press Return to open", t.fg_muted, 12)
        hint_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self._preview_lay.addWidget(hint_lbl)

        if item.kind in ("app", "file"):
            act_row = QHBoxLayout()
            act_row.setSpacing(6)
            act_row.addStretch()
            rv_b = QPushButton("Reveal in Explorer")
            rv_b.setCursor(Qt.CursorShape.PointingHandCursor)
            rv_b.setStyleSheet(
                f"QPushButton {{ background: transparent; color: {t.fg_muted}; border: 1px solid {t.divider};"
                f" border-radius: 7px; padding: 4px 12px; font-size: 11px; }}"
                f"QPushButton:hover {{ background: {t.pill_hover}; color: {t.fg}; }}"
            )
            rv_b.clicked.connect(lambda: self._execute_item(item, reveal=True))
            act_row.addWidget(rv_b)
            act_row.addStretch()
            self._preview_lay.addSpacing(4)
            self._preview_lay.addLayout(act_row)
        self._preview_lay.addStretch()

    # ------------------------------------------------------------------
    # Execution
    # ------------------------------------------------------------------
    def _execute_selected(self, reveal: bool = False) -> None:
        if self._rows and 0 <= self._sel_idx < len(self._rows):
            self._execute_item(self._rows[self._sel_idx][1], reveal=reveal)
            return
        q = self._inp.text().strip()
        if q:
            import urllib.parse

            self.close()
            webbrowser.open(f"https://www.google.com/search?q={urllib.parse.quote(q)}")

    def _execute_item(self, item: SpotlightResult, reveal: bool = False) -> None:
        if item.kind == "status":
            return
        record_launch(item)
        self.close()
        if reveal and item.kind in ("app", "file"):
            _reveal_in_explorer(item.target)
            return
        if item.kind in ("math", "unit", "currency", "clipboard"):
            cb = QGuiApplication.clipboard()
            if cb is not None:
                cb.setText(item.target)
            return
        if item.kind == "music":
            if self._on_play_music is not None:
                self._on_play_music(item.target)
            return
        if item.kind == "web":
            webbrowser.open(item.target)
            return
        if item.kind == "command":
            fn = self._cmd_map.get(item.target)
            if fn is not None:
                fn()
            return
        if item.kind in ("app", "file"):
            try:
                os.startfile(item.target)  # type: ignore[attr-defined]
            except Exception:
                pass
