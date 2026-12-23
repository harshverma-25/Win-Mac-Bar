"""Authentic macOS System Settings window for WinBar (clean neutral charcoal & Inter typography)."""

from __future__ import annotations

import datetime
import os
import sys
from pathlib import Path

from PyQt6 import sip
from PyQt6.QtCore import QEasingCurve, QPropertyAnimation, QRectF, QSize, Qt, QTimer, pyqtProperty, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QGuiApplication, QIcon, QPainter, QPainterPath, QPen
from PyQt6.QtWidgets import (
    QAbstractItemView,
    QComboBox,
    QFileDialog,
    QFrame,
    QGridLayout,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QListWidget,
    QListWidgetItem,
    QMessageBox,
    QPushButton,
    QScrollArea,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from winbar import __version__
from winbar.appbar import apply_window_chrome
from winbar.config import CONFIG_DIR, ConfigManager, LAYOUT_ZONES, WIDGET_CATALOG
from winbar.icons import app_logo_icon, render_battery_pixmap, render_svg_icon, render_svg_pixmap
from winbar.theme import (
    MacThemeTokens,
    PRESET_ORDER,
    THEME_PRESETS,
    ThemeWatcher,
    qcolor,
    read_windows_accent_color,
)
from winbar.ui.controls import PrecisionSlider, ToggleSwitch
from winbar.ui.media_bar import NowPlayingBarWidget
from winbar.ui.motion import fade_widget_in, scaled_ms


def _hex_to_rgb(h: str) -> tuple[int, int, int]:
    c = QColor(h)
    return (c.red(), c.green(), c.blue())


def _lbl(text: str, size: int = 13, bold: bool = False, muted: bool = False) -> QLabel:
    lbl = QLabel(text)
    f = QFont()
    f.setPixelSize(int(size))
    f.setWeight(QFont.Weight.DemiBold if bold else QFont.Weight.Normal)
    lbl.setFont(f)
    if muted:
        lbl.setObjectName("muted")
    lbl.setStyleSheet("background: transparent;")
    return lbl


class _GroupedCard(QFrame):
    """Authentic macOS System Settings grouped container (#262626 dark / #FFFFFF light)."""

    def __init__(self, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._tokens = tokens
        self.setObjectName("groupCard")
        self._v = QVBoxLayout(self)
        self._v.setContentsMargins(0, 0, 0, 0)
        self._v.setSpacing(0)
        self._row_count = 0

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        self.update()

    def add_row(self, widget: QWidget, with_divider: bool = True) -> None:
        if self._row_count > 0 and with_divider:
            div = QFrame()
            div.setObjectName("rowDivider")
            div.setFixedHeight(1)
            wrap = QHBoxLayout()
            wrap.setContentsMargins(16, 0, 16, 0)
            wrap.addWidget(div)
            self._v.addLayout(wrap)
        self._v.addWidget(widget)
        self._row_count += 1


class _SidebarNav(QListWidget):
    """Keyboard- and screen-reader-accessible settings navigation."""
    pageChanged = pyqtSignal(int)

    def __init__(self, items, tokens, parent=None):
        super().__init__(parent)
        self._items = items
        self._badge_indices = set()
        self.setAccessibleName("Settings pages")
        self.setFixedHeight(len(items) * 34 + 8)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.setVerticalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        for label, icon in items:
            self.addItem(label)
            self.item(self.count() - 1).setSizeHint(QSize(160, 32))
        self.setCurrentRow(0)
        self.currentRowChanged.connect(self.pageChanged.emit)
        self.set_tokens(tokens)

    def set_tokens(self, tokens):
        self._tokens = tokens
        for index, (label, icon) in enumerate(self._items):
            self.item(index).setIcon(render_svg_icon(icon, tokens.accent_blue, 15))
        self.setStyleSheet(
            f"QListWidget {{ border: none; background: transparent; color: {tokens.fg}; }}"
            "QListWidget::item { padding: 4px 6px; border-radius: 6px; font-size: 13px; }"
            f"QListWidget::item:selected {{ background: {tokens.tile_bg_hover}; color: {tokens.fg}; }}"
            f"QListWidget::item:focus {{ border: 1px solid {tokens.accent_blue}; }}"
        )

    def set_current(self, index):
        blocked = self.blockSignals(True)
        self.setCurrentRow(index)
        self.blockSignals(blocked)

    def set_badge(self, index, visible):
        label = self._items[index][0]
        self.item(index).setText(label + (" •" if visible else ""))
        self.item(index).setToolTip("Update available" if visible else label)



class _ColorSwatch(QPushButton):
    """Minimal macOS circular accent dot swatch."""

    def __init__(self, key: str, color_hex: str, label: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.accent_key = key
        self._color_hex = color_hex
        self.setCheckable(True)
        self.setToolTip(label)
        self.setAccessibleName(label)
        self.setFixedSize(22, 22)
        self.setCursor(Qt.CursorShape.PointingHandCursor)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        cx, cy = self.width() / 2.0, self.height() / 2.0
        col = QColor(self._color_hex)
        p.setPen(QPen(QColor(255, 255, 255, 140) if self.isChecked() else QColor(0, 0, 0, 40), 1.5 if self.isChecked() else 0.7))
        p.setBrush(col)
        p.drawEllipse(QRectF(cx - 8, cy - 8, 16, 16))
        if self.isChecked():
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor("#FFFFFF"))
            p.drawEllipse(QRectF(cx - 2.8, cy - 2.8, 5.6, 5.6))
        p.end()


class _MiniBarPreview(QWidget):
    """Calm neutral macOS miniature preview of the user's menu bar."""

    def __init__(self, config: ConfigManager, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.config = config
        self.tokens = tokens
        self.setFixedHeight(56)

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self.tokens = tokens
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        t = self.tokens
        outer = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
        outer_path = QPainterPath()
        outer_path.addRoundedRect(outer, 9, 9)

        p.fillPath(outer_path, QColor("#141416") if t.is_dark else QColor("#D8DDE6"))
        p.save()
        p.setClipPath(outer_path)

        style = str(self.config.get("bar_style", "floating"))
        radius = 0.0 if style == "docked" else float(min(12, int(self.config.get("corner_radius", 10))))
        bar_bg = QColor(*t.bar_bg_rgb)
        bar_bg.setAlpha(235)
        hair = QColor(255, 255, 255, 34) if t.is_dark else QColor(0, 0, 0, 26)
        bar_h = 28.0
        y = 14.0 if style != "docked" else 0.0

        layout_cfg = self.config.get("layout", {})
        left_ids = layout_cfg.get("left", [])
        right_ids = layout_cfg.get("right", [])

        if style == "docked":
            p.fillRect(QRectF(0, 0, self.width(), bar_h), bar_bg)
            p.setPen(QPen(hair, 1))
            p.drawLine(0, int(bar_h), self.width(), int(bar_h))
        elif style == "floating":
            r = QRectF(10, y, self.width() - 20, bar_h)
            p.setBrush(bar_bg)
            p.setPen(QPen(hair, 1))
            p.drawRoundedRect(r, min(radius, bar_h / 2.0), min(radius, bar_h / 2.0))
        else:
            if left_ids:
                lw = min(self.width() * 0.42, max(54, len(left_ids) * 28 + 24))
                p.setBrush(bar_bg)
                p.setPen(QPen(hair, 1))
                p.drawRoundedRect(QRectF(10, y, lw, bar_h), min(radius, bar_h / 2.0), min(radius, bar_h / 2.0))
            if right_ids:
                rw = min(self.width() * 0.78, max(64, len(right_ids) * 24 + 34))
                p.setBrush(bar_bg)
                p.setPen(QPen(hair, 1))
                p.drawRoundedRect(QRectF(self.width() - rw - 10, y, rw, bar_h), min(radius, bar_h / 2.0), min(radius, bar_h / 2.0))

        cy = y + bar_h / 2.0
        x = 22.0
        p.setPen(QColor(t.fg))
        f = QFont()
        f.setPixelSize(11)
        f.setWeight(QFont.Weight.DemiBold)
        p.setFont(f)
        for wid in left_ids:
            if wid == "active_app":
                p.drawText(QRectF(x, y, 56, bar_h), Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft, "WinBar")
                x += 46
            else:
                pm = render_battery_pixmap(84, t.fg, charging=False, dpr=2.0) if wid == "battery" else render_svg_pixmap(WIDGET_CATALOG.get(wid, {}).get("icon", "overflow"), t.fg, 14, 2.0)
                p.drawPixmap(int(x), int(cy - 7), 14, 14, pm)
                x += 22

        rx = self.width() - 20.0
        f.setWeight(QFont.Weight.Medium)
        p.setFont(f)
        for wid in reversed(right_ids):
            if wid == "clock":
                tw = 54.0
                rx -= tw
                p.setPen(QColor(t.fg))
                p.drawText(QRectF(rx, y, tw, bar_h), Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignRight, "9:41 AM")
                rx -= 8
            elif wid == "battery":
                pm = render_battery_pixmap(84, t.fg, charging=False, dpr=2.0)
                rx -= 20
                p.drawPixmap(int(rx), int(cy - 8), 20, 16, pm)
                rx -= 7
            else:
                pm = render_svg_pixmap(WIDGET_CATALOG.get(wid, {}).get("icon", "overflow"), t.fg, 14, 2.0)
                rx -= 15
                p.drawPixmap(int(rx), int(cy - 7), 14, 14, pm)
                rx -= 8

        p.restore()
        p.setPen(QPen(QColor(255, 255, 255, 26) if t.is_dark else QColor(0, 0, 0, 20), 1.0))
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.drawPath(outer_path)
        p.end()


class _ZoneList(QListWidget):
    dropped = pyqtSignal()

    def __init__(self, zone_name: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.zone_name = zone_name
        self.setDragEnabled(True)
        self.setAcceptDrops(True)
        self.setDropIndicatorShown(True)
        self.setDragDropMode(QAbstractItemView.DragDropMode.DragDrop)
        self.setDefaultDropAction(Qt.DropAction.MoveAction)
        self.setSelectionMode(QAbstractItemView.SelectionMode.SingleSelection)
        self.setVerticalScrollMode(QAbstractItemView.ScrollMode.ScrollPerPixel)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.setTextElideMode(Qt.TextElideMode.ElideRight)
        self.setIconSize(QSize(14, 14))
        self.setSpacing(2)

    def dropEvent(self, event) -> None:  # type: ignore[override]
        super().dropEvent(event)
        QTimer.singleShot(0, self.dropped.emit)

    def widget_ids(self) -> list[str]:
        return [
            self.item(i).data(Qt.ItemDataRole.UserRole)
            for i in range(self.count())
            if self.item(i) is not None
        ]


class SettingsWindow(QWidget):
    """Authentic macOS System Settings window for WinBar."""

    _index_rebuilt = pyqtSignal(int)
    _dl_progress = pyqtSignal(int, int)
    _dl_finished = pyqtSignal(object, str)

    def __init__(
        self,
        config: ConfigManager,
        theme_watcher: ThemeWatcher,
        hotkey_status_fn=None,
        available_update=None,
        on_check_update=None,
        on_apply_update=None,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self.config = config
        self.theme_watcher = theme_watcher
        self._hotkey_status_fn = hotkey_status_fn
        self._available_update = available_update
        self._on_check_update = on_check_update
        self._on_apply_update = on_apply_update
        from winbar.services.update_job import update_job
        self._update_job = update_job()
        self.tokens = theme_watcher.tokens
        self._index_rebuilt.connect(self._on_index_rebuilt)
        self._dl_progress.connect(self._on_dl_progress)
        self._dl_finished.connect(self._on_dl_finished)
        self._syncing_lists = False
        self._zone_lists: dict[str, _ZoneList] = {}
        self._zone_hdr_labels: dict[str, QLabel] = {}
        self._zone_titles: dict[str, str] = {
            "left": "Left",
            "right": "Right",
            "overflow": "Overflow (•••)",
            "disabled": "Off",
        }
        self._switches: list[ToggleSwitch] = []
        self._sliders: list[PrecisionSlider] = []
        self._cards: list[_GroupedCard] = []
        self._themed_buttons: list[QPushButton] = []
        self._prev_layout: dict[str, list[str]] | None = None

        self.setWindowTitle("WinBar Settings")
        self.setWindowIcon(app_logo_icon(self.tokens.fg, 24))
        self.resize(910, 640)
        self.setMinimumSize(680, 480)
        self.setWindowFlags(self.windowFlags() | Qt.WindowType.WindowStaysOnTopHint)

        outer = QHBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        outer.setSpacing(0)

        # Left macOS System Settings Sidebar (#262626)
        self._sidebar = QWidget()
        self._sidebar.setObjectName("sidebar")
        self._sidebar.setFixedWidth(206)
        sb = QVBoxLayout(self._sidebar)
        sb.setContentsMargins(14, 14, 14, 14)
        sb.setSpacing(10)

        sb.addSpacing(2)
        sec_hdr = _lbl("Settings", 11, bold=True, muted=True)
        sec_hdr.setContentsMargins(8, 0, 0, 0)
        sb.addWidget(sec_hdr)

        nav_items = [
            ("Menu Bar", "control_center"),
            ("Taskbar", "app_window"),
            ("Appearance", "palette"),
            ("Date & Time", "clock"),
            ("Widgets", "widgets_icon"),
            ("General", "settings"),
        ]
        self._nav = _SidebarNav(nav_items, self.tokens)
        self._nav.set_badge(5, available_update is not None)
        self._nav.pageChanged.connect(self._switch_page)
        sb.addWidget(self._nav)
        sb.addStretch()

        ver_lbl = _lbl(f"WinBar  v{__version__}", 11, muted=True)
        ver_lbl.setContentsMargins(8, 0, 0, 0)
        sb.addWidget(ver_lbl)
        outer.addWidget(self._sidebar)

        # Right pane (#1E1E1E clean flat neutral canvas — zero neon glow!)
        self._right = QWidget()
        self._right.setObjectName("rightPane")
        rl = QVBoxLayout(self._right)
        rl.setContentsMargins(24, 18, 24, 16)
        rl.setSpacing(10)

        self._save_error = QLabel()
        self._save_error.setWordWrap(True)
        self._save_error.setStyleSheet("color: #FF453A;")
        self._save_error.hide()
        rl.addWidget(self._save_error)
        self.config.save_failed.connect(self._show_save_error)
        self.config.saved.connect(self._save_error.hide)

        self._stack = QStackedWidget()
        self._stack.setStyleSheet("background: transparent;")
        self._stack.addWidget(self._build_menubar_page())
        self._stack.addWidget(self._build_taskbar_page())
        self._stack.addWidget(self._build_appearance_page())
        self._stack.addWidget(self._build_datetime_page())
        self._stack.addWidget(self._build_widgets_page())
        self._stack.addWidget(self._build_general_page())
        rl.addWidget(self._stack, 1)

        outer.addWidget(self._right, 1)

        self._apply_style(self.tokens)
        self.theme_watcher.theme_changed.connect(self._on_theme_changed)
        self.config.keys_changed.connect(self._on_config_keys_changed)
        self._update_job.changed.connect(self._sync_update_job)
        self._sync_update_job()

        self._clock_timer = QTimer(self)
        self._clock_timer.setInterval(1000)
        self._clock_timer.timeout.connect(self._update_clock_preview)
        self._clock_timer.start()
        self._update_clock_preview()

    def _show_save_error(self, message: str) -> None:
        self._save_error.setText(message + " Changes are not saved; retry after resolving the problem.")
        self._save_error.show()

    def showEvent(self, event) -> None:  # type: ignore[override]
        super().showEvent(event)
        apply_window_chrome(int(self.winId()), self.tokens.is_dark, _hex_to_rgb(self.tokens.window_bg), backdrop="none")
        self._refresh_ram()

    def select_page(self, idx: int) -> None:
        self._nav.set_current(idx)
        self._switch_page(idx)

    def _switch_page(self, idx: int) -> None:
        self._stack.setCurrentIndex(idx)
        cur = self._stack.currentWidget()
        if cur is not None:
            fade_widget_in(cur, 140)
        if idx == 5:
            self._refresh_ram()

    # ------------------------------------------------------------------
    # macOS Settings Row Builders
    # ------------------------------------------------------------------
    def _page_shell(self, title: str) -> tuple[QScrollArea, QVBoxLayout]:
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QScrollArea.Shape.NoFrame)
        scroll.setStyleSheet("background: transparent;")
        inner = QWidget()
        inner.setStyleSheet("background: transparent;")
        v = QVBoxLayout(inner)
        v.setContentsMargins(0, 0, 8, 8)
        v.setSpacing(10)
        v.addWidget(_lbl(title, 20, bold=True))
        v.addSpacing(2)
        scroll.setWidget(inner)
        return scroll, v

    def _section_title(self, text: str) -> QLabel:
        l = _lbl(text.upper(), 11, bold=True, muted=True)
        l.setContentsMargins(10, 6, 0, 0)
        return l

    def _new_card(self) -> _GroupedCard:
        c = _GroupedCard(self.tokens)
        self._cards.append(c)
        return c

    def _toggle_row(self, title: str, subtitle: str, checked: bool, on_toggle) -> tuple[QWidget, ToggleSwitch]:
        w = QWidget()
        w.setStyleSheet("background: transparent;")
        h = QHBoxLayout(w)
        h.setContentsMargins(16, 11, 16, 11)
        h.setSpacing(14)
        col = QVBoxLayout()
        col.setSpacing(2)
        col.addWidget(_lbl(title, 13))
        if subtitle:
            sub = _lbl(subtitle, 11, muted=True)
            sub.setWordWrap(True)
            col.addWidget(sub)
        h.addLayout(col, 1)
        sw = ToggleSwitch(checked, self.tokens)
        sw.setAccessibleName(title)
        sw.setAccessibleDescription(subtitle)
        sw.toggled.connect(on_toggle)
        self._switches.append(sw)
        h.addWidget(sw, alignment=Qt.AlignmentFlag.AlignVCenter)
        return w, sw

    def _slider_row(self, title: str, left_lbl: str, right_lbl: str, min_v: int, max_v: int, val: int, on_change) -> tuple[QWidget, PrecisionSlider]:
        w = QWidget()
        w.setStyleSheet("background: transparent;")
        h = QHBoxLayout(w)
        h.setContentsMargins(16, 11, 16, 11)
        h.setSpacing(10)
        t_lbl = _lbl(title, 13)
        t_lbl.setFixedWidth(180)
        h.addWidget(t_lbl)
        h.addStretch(1)
        ll = _lbl(left_lbl, 11, muted=True)
        sl = PrecisionSlider(val, min_v, max_v, self.tokens)
        sl.setAccessibleName(title)
        t_lbl.setBuddy(sl)
        sl.setFixedWidth(195)
        self._sliders.append(sl)
        rl = _lbl(right_lbl, 11, muted=True)
        rl.setFixedWidth(48)
        sl._winbar_right_lbl = rl  # type: ignore[attr-defined]
        sl.valueChanged.connect(on_change)
        h.addWidget(ll)
        h.addWidget(sl)
        h.addWidget(rl)
        return w, sl

    def _combo_row(self, title: str, options: list[tuple[str, str]], selected_key: str, on_change) -> tuple[QWidget, QComboBox]:
        w = QWidget()
        w.setStyleSheet("background: transparent;")
        h = QHBoxLayout(w)
        h.setContentsMargins(16, 10, 16, 10)
        h.setSpacing(12)
        h.addWidget(_lbl(title, 13), 1)
        cb = QComboBox()
        cb.setMinimumWidth(148)
        cb.setCursor(Qt.CursorShape.PointingHandCursor)
        sel_idx = 0
        for i, (k, label) in enumerate(options):
            cb.addItem(label, k)
            if k == selected_key:
                sel_idx = i
        cb.setCurrentIndex(sel_idx)
        cb.currentIndexChanged.connect(lambda idx: on_change(cb.itemData(idx)))
        h.addWidget(cb)
        return w, cb

    # ------------------------------------------------------------------
    # Page 1: Menu Bar (Layout + Live Preview)
    # ------------------------------------------------------------------
    def _build_menubar_page(self) -> QWidget:
        scroll, v = self._page_shell("Menu Bar")

        v.addWidget(self._section_title("LIVE PREVIEW"))
        c_top = self._new_card()
        prev_wrap = QWidget()
        prev_wrap.setStyleSheet("background: transparent;")
        pl = QVBoxLayout(prev_wrap)
        pl.setContentsMargins(16, 12, 16, 12)
        self._preview = _MiniBarPreview(self.config, self.tokens)
        pl.addWidget(self._preview)
        c_top.add_row(prev_wrap)
        v.addWidget(c_top)

        v.addWidget(self._section_title("ICONS & ORDER"))
        c_lay = self._new_card()
        lay_wrap = QWidget()
        lay_wrap.setStyleSheet("background: transparent;")
        lw = QVBoxLayout(lay_wrap)
        lw.setContentsMargins(16, 12, 16, 12)
        lw.setSpacing(10)

        self._filter_inp = QLineEdit()
        self._filter_inp.setPlaceholderText("Filter widgets…")
        self._filter_inp.setClearButtonEnabled(True)
        self._filter_inp.textChanged.connect(self._apply_filter)
        lw.addWidget(self._filter_inp)

        grid = QGridLayout()
        grid.setHorizontalSpacing(12)
        grid.setVerticalSpacing(10)
        zone_positions = (
            ("left", 0, 0),
            ("right", 0, 1),
            ("overflow", 1, 0),
            ("disabled", 1, 1),
        )
        for z_key, r, c in zone_positions:
            col = QVBoxLayout()
            col.setSpacing(4)
            hdr = _lbl(self._zone_titles[z_key], 11, bold=True, muted=True)
            self._zone_hdr_labels[z_key] = hdr
            col.addWidget(hdr)
            lst = _ZoneList(z_key)
            lst.setMinimumHeight(165)
            lst.setMaximumHeight(230)
            lst.dropped.connect(self._commit_lists)
            lst.itemClicked.connect(lambda it, cur=lst: (self._clear_other_selections(cur), self._show_widget_hint(it)))
            self._zone_lists[z_key] = lst
            col.addWidget(lst)
            grid.addLayout(col, r, c)
        grid.setColumnStretch(0, 1)
        grid.setColumnStretch(1, 1)
        lw.addLayout(grid)

        self._widget_hint_lbl = _lbl("Select a widget to view its full name and description.", 11, muted=True)
        self._widget_hint_lbl.setWordWrap(True)
        lw.addWidget(self._widget_hint_lbl)

        preset_row = QHBoxLayout()
        preset_row.setSpacing(6)
        preset_row.addWidget(_lbl("Quick layouts:", 11, muted=True))
        undo_btn = QPushButton("Undo")
        undo_btn.setObjectName("miniBtn")
        undo_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        undo_btn.setEnabled(False)
        undo_btn.setToolTip("Restore the previous 4-zone widget layout")

        def _apply_quick_layout(lo: dict[str, list[str]]) -> None:
            cur = self.config.get("layout", {})
            self._prev_layout = {k: list(v) for k, v in cur.items()} if isinstance(cur, dict) else None
            undo_btn.setEnabled(self._prev_layout is not None)
            self.config.update(layout={k: list(v) for k, v in lo.items()})
            self._populate_lists()
            self._preview.update()

        def _undo_quick_layout() -> None:
            if not self._prev_layout:
                return
            restore = self._prev_layout
            self._prev_layout = None
            undo_btn.setEnabled(False)
            self.config.update(layout=restore)
            self._populate_lists()
            self._preview.update()

        undo_btn.clicked.connect(_undo_quick_layout)
        for p_name, p_layout in (
            ("Compact", {"left": ["active_app"], "right": ["volume", "battery", "overflow", "control_center", "clock"], "overflow": ["user", "media", "sys_stats", "dnd", "bluetooth", "wifi", "search", "display", "keep_awake", "screenshot", "clipboard", "timer", "notes", "weather"], "disabled": ["language", "net_traffic", "power_plan", "recycle_bin", "capslock"]}),
            ("Minimal", {"left": ["active_app"], "right": ["battery", "wifi", "control_center", "clock"], "overflow": ["volume", "bluetooth", "dnd", "search", "display", "keep_awake", "screenshot", "clipboard", "timer", "notes", "weather"], "disabled": ["user", "media", "sys_stats", "language", "net_traffic", "power_plan", "recycle_bin", "capslock"]}),
            ("Work", {"left": ["active_app", "user"], "right": ["sys_stats", "dnd", "volume", "battery", "wifi", "search", "overflow", "control_center", "clock"], "overflow": ["bluetooth", "display", "keep_awake", "screenshot", "clipboard", "timer", "notes", "weather"], "disabled": ["media", "language", "net_traffic", "power_plan", "recycle_bin", "capslock"]}),
            ("Media", {"left": ["active_app", "media"], "right": ["volume", "bluetooth", "battery", "wifi", "search", "overflow", "control_center", "clock"], "overflow": ["user", "sys_stats", "dnd", "display", "keep_awake", "screenshot", "clipboard", "timer", "notes", "weather"], "disabled": ["language", "net_traffic", "power_plan", "recycle_bin", "capslock"]}),
        ):
            pb = QPushButton(p_name)
            pb.setObjectName("miniBtn")
            pb.setCursor(Qt.CursorShape.PointingHandCursor)
            pb.setToolTip(f"Apply the {p_name} starting layout")
            pb.clicked.connect(lambda _c=False, lo=p_layout: _apply_quick_layout(lo))
            preset_row.addWidget(pb)
        preset_row.addWidget(undo_btn)
        preset_row.addStretch()
        lw.addLayout(preset_row)

        foot = QHBoxLayout()
        foot.setSpacing(6)
        foot.addWidget(_lbl("Move selected:", 11, muted=True))
        for label, action in (
            ("↑", lambda: self._reorder_selected(-1)),
            ("↓", lambda: self._reorder_selected(1)),
            ("Left", lambda: self._move_selected("left")),
            ("Right", lambda: self._move_selected("right")),
            ("•••", lambda: self._move_selected("overflow")),
            ("Off", lambda: self._move_selected("disabled")),
        ):
            b = QPushButton(label)
            b.setObjectName("miniBtn")
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            b.clicked.connect(action)
            foot.addWidget(b)
        foot.addStretch()
        rst = QPushButton("Restore Defaults")
        rst.setCursor(Qt.CursorShape.PointingHandCursor)
        rst.clicked.connect(self._on_reset)
        foot.addWidget(rst)
        lw.addLayout(foot)

        c_lay.add_row(lay_wrap)
        v.addWidget(c_lay)
        v.addStretch()

        self._populate_lists()
        return scroll

    # ------------------------------------------------------------------
    # Page 2: Windows 11 Taskbar
    # ------------------------------------------------------------------
    def _build_taskbar_page(self) -> QWidget:
        from winbar.services import taskbar_service as tb

        scroll, v = self._page_shell("Taskbar")
        scope = _lbl("Windows layout, visibility and auto-hide settings persist after WinBar exits. Floating/clipped regions are temporary and restored on exit.", 11, muted=True)
        scope.setWordWrap(True)
        v.addWidget(scope)
        restore_row, self.sw_tb_restore = self._toggle_row(
            "Restore previous Windows settings on exit",
            "On normal exit, restore the taskbar preferences captured when WinBar started. This differs from Restore Windows Defaults. Force-kill restores clipping only.",
            bool(self.config.get("taskbar_restore_on_exit", False)), lambda value: self.config.update(taskbar_restore_on_exit=value))
        v.addWidget(restore_row)

        state = tb.get_taskbar_state(
            hide_tray_pref=bool(self.config.get("taskbar_hide_tray", False)),
            pill_mode_pref=bool(self.config.get("taskbar_pill_mode", False)),
        )

        v.addWidget(self._section_title("LAYOUT & BEHAVIOR (PERSISTENT WINDOWS SETTINGS)"))
        c1 = self._new_card()
        r_al, self.cb_tb_align = self._combo_row(
            "Alignment",
            [("center", "Center"), ("left", "Left")],
            state.alignment,
            lambda k: self._apply_tb(lambda: tb.set_alignment(k), f"Aligned {k}"),
        )
        c1.add_row(r_al)
        r_sz, self.cb_tb_size = self._combo_row(
            "Taskbar size",
            [("small", "Small"), ("normal", "Normal")],
            state.size,
            lambda k: self._apply_tb(
                lambda: tb.set_taskbar_size(k),
                f"Size set to {k.title()} (requires supported Win11 build + Restart Explorer)",
            ),
        )
        c1.add_row(r_sz)
        r_ah, self.sw_tb_autohide = self._toggle_row(
            "Auto-hide taskbar",
            "Slide the Windows taskbar away until you move to the bottom edge.",
            state.auto_hide,
            lambda ch: self._apply_tb(lambda: tb.set_auto_hide(ch), "Auto-hide updated"),
        )
        c1.add_row(r_ah)
        r_sb, self.cb_tb_search = self._combo_row(
            "Search bar",
            [("hidden", "Hidden"), ("icon", "Icon only"), ("pill", "Search pill"), ("box", "Full box")],
            state.search_mode,
            lambda k: self._apply_tb(lambda: tb.set_search_mode(k), "Search bar updated"),
        )
        c1.add_row(r_sb)
        r_cm, self.cb_tb_combine = self._combo_row(
            "Combine taskbar buttons",
            [("always", "Always"), ("full", "When taskbar is full"), ("never", "Never")],
            state.combine_mode,
            lambda k: self._apply_tb(lambda: tb.set_combine_mode(k), "Button grouping updated"),
        )
        c1.add_row(r_cm)
        v.addWidget(c1)

        v.addWidget(self._section_title("TASKBAR TRIM (TEMPORARY UIA CLIPPING)"))
        c_clip = self._new_card()
        cur_clip = "pill" if state.pill_mode else ("hide_tray" if not state.show_tray else "none")
        r_cl, self.cb_tb_clip = self._combo_row(
            "Trim mode",
            [
                ("none", "Full width (Default)"),
                ("hide_tray", "Hide right-side tray"),
                ("pill", "Floating pill (Apps only)"),
            ],
            cur_clip,
            lambda k: (
                self.config.update(taskbar_pill_mode=(k == "pill"), taskbar_hide_tray=(k == "hide_tray")),
                self._apply_tb(lambda: True, f"Trim: {k.replace('_', ' ')}"),
            ),
        )
        c_clip.add_row(r_cl)
        r_pr, self.sl_tb_rad = self._slider_row(
            "Pill corner radius",
            "0px",
            f"{int(self.config.get('taskbar_pill_radius', 10))}px",
            0,
            18,
            int(self.config.get("taskbar_pill_radius", 10)),
            lambda val: (
                self.config.update(taskbar_pill_radius=int(val)),
                self.sl_tb_rad._winbar_right_lbl.setText(f"{int(val)}px"),
            ),
        )
        c_clip.add_row(r_pr)
        r_pp, self.sl_tb_pad = self._slider_row(
            "Pill side padding",
            "0px",
            f"{int(self.config.get('taskbar_pill_padding', 10))}px",
            0,
            24,
            int(self.config.get("taskbar_pill_padding", 10)),
            lambda val: (
                self.config.update(taskbar_pill_padding=int(val)),
                self.sl_tb_pad._winbar_right_lbl.setText(f"{int(val)}px"),
            ),
        )
        c_clip.add_row(r_pp)
        v.addWidget(c_clip)

        v.addWidget(self._section_title("VISIBLE ITEMS"))
        c2 = self._new_card()
        r_tv, self.sw_tb_tv = self._toggle_row(
            "Task View button",
            "Show or hide the virtual desktops switcher icon.",
            state.show_task_view,
            lambda ch: self._apply_tb(lambda: tb.set_task_view_visible(ch), "Task View updated"),
        )
        c2.add_row(r_tv)
        r_wg, self.sw_tb_wg = self._toggle_row(
            "Widgets button",
            "Show or hide the Windows Widgets / Weather button (may be blocked by Windows UCPD).",
            state.show_widgets,
            lambda ch: self._apply_tb(
                lambda: tb.set_widgets_visible(ch),
                "Widgets button updated",
                revert_sw=self.sw_tb_wg,
                revert_val=not ch,
            ),
        )
        c2.add_row(r_wg)
        r_ch, self.sw_tb_ch = self._toggle_row(
            "Chat button",
            "Show or hide the Microsoft Teams Chat icon.",
            state.show_chat,
            lambda ch: self._apply_tb(lambda: tb.set_chat_visible(ch), "Chat button updated"),
        )
        c2.add_row(r_ch)
        r_ck, self.sw_tb_ck = self._toggle_row(
            "Show clock & date",
            "Hide the taskbar clock when using WinBar's top menu bar clock (Win11 23H2+).",
            state.show_clock and not bool(self.config.get("taskbar_hide_clock", False)),
            lambda ch: (
                self.config.update(taskbar_hide_clock=not ch),
                self._apply_tb(lambda: tb.set_clock_visible(ch), "Taskbar clock updated"),
            ),
        )
        c2.add_row(r_ck)
        v.addWidget(c2)

        v.addWidget(self._section_title("RESET"))
        c3 = self._new_card()
        rw = QWidget()
        rw.setStyleSheet("background: transparent;")
        rl = QHBoxLayout(rw)
        rl.setContentsMargins(16, 12, 16, 12)
        rl.setSpacing(8)
        self._tb_status_lbl = _lbl("Clips Shell_TrayWnd via UIA — zero DLL injection.", 12, muted=True)
        rl.addWidget(self._tb_status_lbl, 1)
        ex_btn = QPushButton("Restart Explorer")
        ex_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        ex_btn.setStyleSheet(self._btn_style())
        self._themed_buttons.append(ex_btn)

        def _confirm_explorer() -> None:
            box = QMessageBox(
                QMessageBox.Icon.Question,
                "Restart Windows Explorer",
                "Restart explorer.exe now? Open folder windows will briefly close.",
                QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            )
            box.setDefaultButton(QMessageBox.StandardButton.No)
            box.setWindowFlags(box.windowFlags() | Qt.WindowType.WindowStaysOnTopHint)
            if box.exec() == QMessageBox.StandardButton.Yes:
                tb.restart_explorer()
                self._apply_tb(lambda: True, "Restarting Explorer…")

        ex_btn.clicked.connect(_confirm_explorer)
        rs_btn = QPushButton("Restore Windows Defaults")
        rs_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        rs_btn.setStyleSheet(self._btn_style())
        self._themed_buttons.append(rs_btn)
        rs_btn.clicked.connect(self._restore_taskbar_defaults)
        rl.addWidget(ex_btn)
        rl.addWidget(rs_btn)
        c3.add_row(rw)
        v.addWidget(c3)
        v.addStretch()
        return scroll

    def _apply_tb(self, fn, msg: str, revert_sw: ToggleSwitch | None = None, revert_val: bool | None = None) -> None:
        try:
            res = fn()
            if res is False:
                if revert_sw is not None and revert_val is not None and not sip.isdeleted(revert_sw):
                    revert_sw.setChecked(revert_val, animate=True)
                if hasattr(self, "_tb_status_lbl") and not sip.isdeleted(self._tb_status_lbl):
                    self._tb_status_lbl.setText("▲  Blocked by Windows (Access denied / UCPD). Use Windows Taskbar Settings.")
                    self._tb_status_lbl.setStyleSheet("color: #FF9F0A; background: transparent; font-size: 12px;")
                return
            if hasattr(self, "_tb_status_lbl") and not sip.isdeleted(self._tb_status_lbl):
                self._tb_status_lbl.setText(f"●  {msg}")
                self._tb_status_lbl.setStyleSheet("color: #30D158; background: transparent; font-size: 12px;")
        except Exception:
            if revert_sw is not None and revert_val is not None and not sip.isdeleted(revert_sw):
                revert_sw.setChecked(revert_val, animate=True)
            if hasattr(self, "_tb_status_lbl") and not sip.isdeleted(self._tb_status_lbl):
                self._tb_status_lbl.setText("Could not apply taskbar change.")
                self._tb_status_lbl.setStyleSheet("color: #FF453A; background: transparent; font-size: 12px;")

    def _restore_taskbar_defaults(self) -> None:
        from winbar.services import taskbar_service as tb

        tb.restore_windows_defaults()
        self.config.update(taskbar_hide_tray=False, taskbar_hide_clock=False, taskbar_pill_mode=False)
        for sw, val in (
            (getattr(self, "sw_tb_autohide", None), False),
            (getattr(self, "sw_tb_tv", None), True),
            (getattr(self, "sw_tb_wg", None), True),
            (getattr(self, "sw_tb_ch", None), False),
            (getattr(self, "sw_tb_ck", None), True),
        ):
            if sw is not None and not sip.isdeleted(sw):
                sw.setChecked(val)
        if hasattr(self, "cb_tb_align") and not sip.isdeleted(self.cb_tb_align):
            self._set_combo_key(self.cb_tb_align, "center")
        if hasattr(self, "cb_tb_search") and not sip.isdeleted(self.cb_tb_search):
            self._set_combo_key(self.cb_tb_search, "pill")
        if hasattr(self, "cb_tb_combine") and not sip.isdeleted(self.cb_tb_combine):
            self._set_combo_key(self.cb_tb_combine, "always")
        if hasattr(self, "cb_tb_clip") and not sip.isdeleted(self.cb_tb_clip):
            self._set_combo_key(self.cb_tb_clip, "none")
        if hasattr(self, "cb_tb_size") and not sip.isdeleted(self.cb_tb_size):
            self._set_combo_key(self.cb_tb_size, "normal")
        if hasattr(self, "sl_tb_rad") and not sip.isdeleted(self.sl_tb_rad):
            self.sl_tb_rad.setValue(int(self.config.get("taskbar_pill_radius", 11)))
            self.sl_tb_rad._winbar_right_lbl.setText(f"{self.sl_tb_rad.value()}px")
        if hasattr(self, "sl_tb_pad") and not sip.isdeleted(self.sl_tb_pad):
            self.sl_tb_pad.setValue(int(self.config.get("taskbar_pill_padding", 10)))
            self.sl_tb_pad._winbar_right_lbl.setText(f"{self.sl_tb_pad.value()}px")
        if hasattr(self, "_tb_status_lbl") and not sip.isdeleted(self._tb_status_lbl):
            self._tb_status_lbl.setText("●  Restored Windows 11 taskbar defaults.")
            self._tb_status_lbl.setStyleSheet("color: #30D158; background: transparent; font-size: 12px;")

    # ------------------------------------------------------------------
    # Page 3: Appearance
    # ------------------------------------------------------------------
    def _build_appearance_page(self) -> QWidget:
        scroll, v = self._page_shell("Appearance")

        v.addWidget(self._section_title("THEME"))
        c_theme = self._new_card()
        r_m, self.cb_mode = self._combo_row(
            "Appearance",
            [("auto", "Auto"), ("dark", "Dark"), ("light", "Light")],
            str(self.config.get("theme_mode", "auto")),
            lambda k: self.config.update(theme_mode=k),
        )
        c_theme.add_row(r_m)

        r_p, self.cb_preset = self._combo_row(
            "Surface style",
            [(pid, str(THEME_PRESETS[pid]["name"])) for pid in PRESET_ORDER],
            str(self.config.get("preset", "adaptive_glass")),
            lambda k: self.config.update(preset=k),
        )
        c_theme.add_row(r_p)

        acc_w = QWidget()
        acc_w.setStyleSheet("background: transparent;")
        ah = QHBoxLayout(acc_w)
        ah.setContentsMargins(16, 11, 16, 11)
        ah.addWidget(_lbl("Accent color", 13), 1)
        self._acc_swatches: dict[str, _ColorSwatch] = {}
        sys_hex = read_windows_accent_color() or "#0A84FF"
        cur_acc = str(self.config.get("accent_color", "system")).lower()
        for key, hex_c, lbl in (
            ("system", sys_hex, "System Accent"),
            ("#0A84FF", "#0A84FF", "Blue"),
            ("#5E5CE6", "#5E5CE6", "Indigo"),
            ("#BF5AF2", "#BF5AF2", "Purple"),
            ("#FF375F", "#FF375F", "Pink"),
            ("#FF9F0A", "#FF9F0A", "Orange"),
            ("#30D158", "#30D158", "Green"),
        ):
            sw = _ColorSwatch(key, hex_c, lbl)
            sw.setChecked(key.lower() == cur_acc)
            sw.clicked.connect(lambda _c, k=key: self._pick_accent(k))
            self._acc_swatches[key] = sw
            ah.addWidget(sw)
            ah.addSpacing(4)
        c_theme.add_row(acc_w)
        v.addWidget(c_theme)

        v.addWidget(self._section_title("BAR LAYOUT"))
        c_bar = self._new_card()
        r_h, self.height_slider = self._slider_row(
            "Size", "Small", "Large", 24, 40, int(self.config.get("bar_height", 29)),
            lambda val: self.config.update(bar_height=val),
        )
        c_bar.add_row(r_h)
        r_sp, self.space_slider = self._slider_row(
            "Item spacing", "Tight", "Wide", 0, 12, int(self.config.get("item_spacing", 2)),
            lambda val: self.config.update(item_spacing=val),
        )
        c_bar.add_row(r_sp)
        r_st, self.cb_bar_style = self._combo_row(
            "Bar style",
            [("docked", "Docked (Edge-to-Edge)"), ("floating", "Floating Strip"), ("islands", "Split Islands")],
            str(self.config.get("bar_style", "floating")),
            lambda k: (self.config.update(bar_style=k), self._preview.update()),
        )
        c_bar.add_row(r_st)
        screen_opts = [("primary", "Primary Monitor")] + [
            (s.name(), f"{s.name()} ({s.geometry().width()}×{s.geometry().height()})")
            for s in QGuiApplication.screens()
        ]
        r_mon, self.cb_display_target = self._combo_row(
            "Display monitor",
            screen_opts,
            str(self.config.get("display_target", "primary")),
            lambda k: self.config.update(display_target=k),
        )
        c_bar.add_row(r_mon)
        v.addWidget(c_bar)

        v.addWidget(self._section_title("TRANSLUCENCY & MOTION"))
        c_g = self._new_card()
        r_op, self.opacity_slider = self._slider_row(
            "Opacity", "Clear", "Solid", 15, 100, int(round(float(self.config.get("bar_opacity", 0.48)) * 100)),
            lambda val: self.config.update(bar_opacity=val / 100.0),
        )
        c_g.add_row(r_op)
        r_bl, self.blur_slider = self._slider_row(
            "Blur strength", "None", "Max", 0, 100, int(self.config.get("blur_strength", 78)),
            lambda val: self.config.update(blur_strength=val),
        )
        c_g.add_row(r_bl)
        r_rad, self.radius_slider = self._slider_row(
            "Corner radius", "0 px", f"{int(self.config.get('corner_radius', 10))} px", 0, 16, int(self.config.get("corner_radius", 10)),
            lambda val: (self.config.update(corner_radius=val), self.radius_slider._winbar_right_lbl.setText(f"{val} px")),
        )
        c_g.add_row(r_rad)
        r_fn, self.font_slider = self._slider_row(
            "Font size", "11 px", f"{int(round(float(self.config.get('font_size', 12.5))))} px", 11, 15, int(round(float(self.config.get("font_size", 12.5)))),
            lambda val: (self.config.update(font_size=float(val)), self.font_slider._winbar_right_lbl.setText(f"{val} px")),
        )
        c_g.add_row(r_fn)
        r_ff, self.cb_font_family = self._combo_row(
            "Font family",
            [
                ("SF Pro Text", "SF Pro Text"),
                ("Inter", "Inter"),
                ("Segoe UI Variable Text", "Segoe UI Variable"),
                ("Segoe UI", "Segoe UI"),
            ],
            str(self.config.get("font_family", "SF Pro Text")),
            lambda k: self.config.update(font_family=k),
        )
        c_g.add_row(r_ff)

        r_ad, self.sw_adaptive = self._toggle_row(
            "Smart adaptive contrast",
            "Automatically flip menu bar text between white and dark on bright wallpapers.",
            bool(self.config.get("adaptive_contrast", False)),
            lambda c: self.config.update(adaptive_contrast=c),
        )
        c_g.add_row(r_ad)
        r_pb, self.sw_popup_blur = self._toggle_row(
            "Popup backdrop blur",
            "Apply native Windows 11 Acrylic blur behind Control Center and popups.",
            bool(self.config.get("popup_blur", False)),
            lambda c: self.config.update(popup_blur=c),
        )
        c_g.add_row(r_pb)
        r_rt, self.sw_reactive = self._toggle_row(
            "Album-art ambient tint",
            "Subtly tint the bar and Media popup from the playing track's cover art.",
            bool(self.config.get("reactive_media_tint", False)),
            lambda c: self.config.update(reactive_media_tint=c),
        )
        c_g.add_row(r_rt)
        r_rm, self.sw_reduced = self._toggle_row(
            "Reduce motion",
            "Skip slide and fade window animations across WinBar.",
            str(self.config.get("motion_mode", "expressive")) == "reduced",
            lambda c: self.config.update(motion_mode="reduced" if c else "expressive"),
        )
        c_g.add_row(r_rm)
        v.addWidget(c_g)
        v.addStretch()
        return scroll

    def _pick_accent(self, key: str) -> None:
        for k, sw in self._acc_swatches.items():
            sw.setChecked(k == key)
        self.config.update(accent_color=key)

    # ------------------------------------------------------------------
    # Page 3: Date & Time
    # ------------------------------------------------------------------
    def _build_datetime_page(self) -> QWidget:
        scroll, v = self._page_shell("Date & Time")
        v.addWidget(self._section_title("CLOCK FORMAT"))
        c = self._new_card()

        pw = QWidget()
        pw.setStyleSheet("background: transparent;")
        ph = QHBoxLayout(pw)
        ph.setContentsMargins(16, 12, 16, 12)
        ph.addWidget(_lbl("Menu bar preview", 13), 1)
        self._clock_preview = _lbl("", 12, bold=True)
        self._clock_preview.setObjectName("pillPreview")
        ph.addWidget(self._clock_preview)
        c.add_row(pw)

        for attr, title, sub, key, default in (
            ("sw_24h", "24-hour time", "Display time as 14:30 instead of 2:30 PM.", "clock_24h", False),
            ("sw_weekday", "Show the day of the week", "Include weekday abbreviation before the date (e.g. Mon).", "clock_show_weekday", True),
            ("sw_date", "Show date", "Include month and day (e.g. Dec 21).", "clock_show_date", True),
            ("sw_sec", "Display the time with seconds", "Update the menu bar clock every second.", "clock_show_seconds", False),
        ):
            rw, sw = self._toggle_row(title, sub, bool(self.config.get(key, default)), lambda ch, k=key: self.config.update(**{k: ch}))
            setattr(self, attr, sw)
            c.add_row(rw)
        v.addWidget(c)
        v.addStretch()
        return scroll

    # ------------------------------------------------------------------
    # Page 4: Widgets
    # ------------------------------------------------------------------
    def _build_widgets_page(self) -> QWidget:
        from winbar.services.media_service import MediaState

        scroll, v = self._page_shell("Widgets")

        v.addWidget(self._section_title("NOW PLAYING"))
        cm = self._new_card()

        prev_row = QWidget()
        prev_row.setStyleSheet("background: transparent;")
        prl = QHBoxLayout(prev_row)
        prl.setContentsMargins(16, 10, 16, 10)
        prl.addWidget(_lbl("Menu bar preview", 13), 1)
        prev_frame = QFrame()
        prev_frame.setObjectName("pillPreview")
        pfl = QHBoxLayout(prev_frame)
        pfl.setContentsMargins(6, 2, 6, 2)
        self._media_preview = NowPlayingBarWidget(self.tokens)
        self._media_preview.setFixedHeight(24)
        self._media_preview_state = MediaState(
            has_session=True,
            app_id="winbar_yt",
            app_name="YouTube",
            title="Tose Naina",
            artist="Arijit Singh",
            is_playing=True,
        )
        self._refresh_media_preview()
        pfl.addWidget(self._media_preview)
        prl.addWidget(prev_frame)
        cm.add_row(prev_row)

        r_ms, self.cb_media_style = self._combo_row(
            "Menu bar style",
            [
                ("full", "Full Mini-Player (Art + Song + Controls)"),
                ("compact", "Song + Visualizer"),
                ("controls", "Controls Only (Prev / Play / Next)"),
                ("dynamic_icon", "Dynamic Spinning Icon"),
            ],
            str(self.config.get("media_bar_style", "full")),
            lambda k: (self.config.update(media_bar_style=k), self._refresh_media_preview()),
        )
        cm.add_row(r_ms)

        r_ma, self.sw_media_art = self._toggle_row(
            "Show album art in menu bar",
            "Display a small circular cover art / vinyl disc next to the song title.",
            bool(self.config.get("media_show_art", True)),
            lambda ch: (self.config.update(media_show_art=ch), self._refresh_media_preview()),
        )
        cm.add_row(r_ma)

        r_vz, self.sw_viz = self._toggle_row(
            "Animate equalizer & spinning icon",
            "Smoothly animate while music plays (pauses at 0% CPU when paused).",
            bool(self.config.get("show_visualizer", True)),
            lambda ch: (self.config.update(show_visualizer=ch), self._refresh_media_preview()),
        )
        cm.add_row(r_vz)

        r_sc, self.sw_media_scroll = self._toggle_row(
            "Scroll long song titles on hover",
            "Gently pan long song names when you hover over the menu bar widget.",
            bool(self.config.get("media_scroll_title", True)),
            lambda ch: (self.config.update(media_scroll_title=ch), self._refresh_media_preview()),
        )
        cm.add_row(r_sc)

        r_mw, self.cb_media_wheel = self._combo_row(
            "Scroll wheel action",
            [("volume", "Adjust Player Volume"), ("skip", "Skip Next / Previous")],
            str(self.config.get("media_wheel_action", "volume")),
            lambda k: self.config.update(media_wheel_action=k),
        )
        cm.add_row(r_mw)
        v.addWidget(cm)

        v.addWidget(self._section_title("STATUS MODULES"))
        c = self._new_card()

        r_bp, self.sw_bat_pct = self._toggle_row(
            "Show battery percentage",
            "Display remaining charge percentage to the left of the battery icon.",
            bool(self.config.get("show_battery_percent", True)),
            lambda ch: self.config.update(show_battery_percent=ch),
        )
        c.add_row(r_bp)

        r_wu, self.cb_wunit = self._combo_row(
            "Weather temperature unit",
            [("C", "Celsius (°C)"), ("F", "Fahrenheit (°F)")],
            str(self.config.get("weather_unit", "C")),
            lambda k: self.config.update(weather_unit=k),
        )
        c.add_row(r_wu)
        v.addWidget(c)

        v.addWidget(self._section_title("MUSIC LIBRARY"))
        music = self._new_card()
        self._music_paths = _lbl("Windows Music folder plus: " + (", ".join(self.config.get("music_folders", [])) or "no additional folders"), 11, muted=True)
        self._music_paths.setWordWrap(True)
        music.add_row(self._music_paths)
        add_folder = QPushButton("Add music folder…")
        add_folder.clicked.connect(self._add_music_folder)
        music.add_row(add_folder)
        reset_folders = QPushButton("Use only Windows Music folder")
        reset_folders.clicked.connect(lambda: self._set_music_folders([]))
        music.add_row(reset_folders)
        v.addWidget(music)

        v.addWidget(self._section_title("CLIPBOARD PRIVACY"))
        clipboard = self._new_card()
        capture_row, self.sw_clip_capture = self._toggle_row(
            "Capture clipboard history", "In memory only: last 20 text items, up to 64 KB each. Turning off clears history. Independent of widget visibility.",
            bool(self.config.get("clipboard_capture", True)), lambda value: self.config.update(clipboard_capture=value))
        clipboard.add_row(capture_row)
        v.addWidget(clipboard)

        v.addWidget(self._section_title("SPOTLIGHT SEARCH"))
        c2 = self._new_card()
        r_hk, self.cb_sp_hotkey = self._combo_row(
            "Global shortcut",
            [("alt_space", "Alt + Space"), ("ctrl_space", "Ctrl + Space")],
            str(self.config.get("spotlight_hotkey", "alt_space")),
            lambda k: self.config.update(spotlight_hotkey=k),
        )
        c2.add_row(r_hk)
        self._hk_status_lbl = _lbl("", 11, muted=True)
        self._hk_status_lbl.setContentsMargins(16, 4, 16, 8)
        c2.add_row(self._hk_status_lbl)
        self.refresh_hotkey_status()
        r_sf, self.sw_sp_files = self._toggle_row(
            "File & folder search",
            "Search Desktop, Downloads, Documents, Music & Pictures.",
            bool(self.config.get("spotlight_files", True)),
            lambda ch: self.config.update(spotlight_files=ch),
        )
        c2.add_row(r_sf)
        r_sc, self.sw_sp_conv = self._toggle_row(
            "Unit & currency conversions",
            "Try '10 km to mi', '100 f to c', or '100 usd to inr'.",
            bool(self.config.get("spotlight_conversions", True)),
            lambda ch: self.config.update(spotlight_conversions=ch),
        )
        c2.add_row(r_sc)
        r_scb, self.sw_sp_clip = self._toggle_row(
            "Clipboard history search",
            "Type 'cb' or 'clip <text>' to search copied items.",
            bool(self.config.get("spotlight_clipboard", True)),
            lambda ch: self.config.update(spotlight_clipboard=ch),
        )
        c2.add_row(r_scb)
        r_sr, self.sw_sp_recents = self._toggle_row(
            "Show recent launches",
            "Display your last 4 launched items when Spotlight is empty.",
            bool(self.config.get("spotlight_recents", True)),
            lambda ch: self.config.update(spotlight_recents=ch),
        )
        c2.add_row(r_sr)

        act_w = QWidget()
        act_w.setStyleSheet("background: transparent;")
        al = QHBoxLayout(act_w)
        al.setContentsMargins(16, 10, 16, 10)
        al.setSpacing(8)
        self._sp_status_lbl = _lbl("Search index & history", 12, muted=True)
        al.addWidget(self._sp_status_lbl, 1)
        rb_btn = QPushButton("Rebuild Index")
        rb_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        rb_btn.setStyleSheet(self._btn_style())
        self._themed_buttons.append(rb_btn)
        rb_btn.clicked.connect(self._rebuild_spotlight_index)
        cl_btn = QPushButton("Clear Recents")
        cl_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        cl_btn.setStyleSheet(self._btn_style())
        self._themed_buttons.append(cl_btn)
        cl_btn.clicked.connect(self._clear_spotlight_history)
        al.addWidget(rb_btn)
        al.addWidget(cl_btn)
        c2.add_row(act_w)
        v.addWidget(c2)
        v.addStretch()
        return scroll

    def _set_music_folders(self, folders):
        self.config.update(music_folders=folders)
        self._music_paths.setText("Windows Music folder plus: " + (", ".join(folders) or "no additional folders"))

    def _add_music_folder(self):
        folder = QFileDialog.getExistingDirectory(self, "Add music folder")
        if folder:
            self._set_music_folders(list(dict.fromkeys([*self.config.get("music_folders", []), folder])))

    def refresh_hotkey_status(self) -> None:
        if not hasattr(self, "_hk_status_lbl") or sip.isdeleted(self._hk_status_lbl):
            return
        if self._hotkey_status_fn is None:
            self._hk_status_lbl.hide()
            return
        ok = bool(self._hotkey_status_fn())
        hk = "Ctrl + Space" if str(self.config.get("spotlight_hotkey", "alt_space")) == "ctrl_space" else "Alt + Space"
        if ok:
            self._hk_status_lbl.setText(f"●  {hk} is active and ready.")
            self._hk_status_lbl.setStyleSheet("color: #30D158; background: transparent; font-size: 11px;")
        else:
            other = "Alt + Space" if hk == "Ctrl + Space" else "Ctrl + Space"
            self._hk_status_lbl.setText(f"▲  {hk} is already grabbed by another app. Try {other}.")
            self._hk_status_lbl.setStyleSheet("color: #FF9F0A; background: transparent; font-size: 11px;")
        self._hk_status_lbl.show()

    def _btn_style(self, tokens: MacThemeTokens | None = None) -> str:
        t = tokens or self.tokens
        bg = "rgba(255,255,255,0.09)" if t.is_dark else "rgba(0,0,0,0.06)"
        hv = "rgba(255,255,255,0.15)" if t.is_dark else "rgba(0,0,0,0.11)"
        border = "rgba(255,255,255,0.12)" if t.is_dark else "rgba(0,0,0,0.14)"
        return (
            f"QPushButton {{ background: {bg}; color: {t.fg}; border: 1px solid {border};"
            f" border-radius: 7px; padding: 5px 11px; font-size: 11px; font-weight: 500; }}"
            f"QPushButton:hover {{ background: {hv}; }}"
            f"QPushButton:focus {{ border: 1px solid {t.accent_blue}; }}"
            f"QPushButton:disabled {{ color: {t.fg_muted}; background: transparent; }}"
        )

    def _rebuild_spotlight_index(self) -> None:
        from winbar.services.spotlight_service import rebuild_app_index_async

        if hasattr(self, "_sp_status_lbl") and not sip.isdeleted(self._sp_status_lbl):
            self._sp_status_lbl.setText("Rebuilding app index…")
        rebuild_app_index_async(on_done=lambda n: self._index_rebuilt.emit(n))

    def _on_index_rebuilt(self, count: int) -> None:
        if hasattr(self, "_sp_status_lbl") and not sip.isdeleted(self._sp_status_lbl):
            self._sp_status_lbl.setText(f"Indexed {count} apps.")
            QTimer.singleShot(2500, lambda: None if sip.isdeleted(self._sp_status_lbl) else self._sp_status_lbl.setText("Search index & history"))

    def _clear_spotlight_history(self) -> None:
        from winbar.services.spotlight_service import clear_history

        clear_history()
        if hasattr(self, "_sp_status_lbl") and not sip.isdeleted(self._sp_status_lbl):
            self._sp_status_lbl.setText("Recent history cleared.")
            QTimer.singleShot(2500, lambda: None if sip.isdeleted(self._sp_status_lbl) else self._sp_status_lbl.setText("Search index & history"))

    def _refresh_media_preview(self) -> None:
        if not hasattr(self, "_media_preview") or sip.isdeleted(self._media_preview):
            return
        self._media_preview.configure(
            str(self.config.get("media_bar_style", "full")),
            bool(self.config.get("media_show_art", True)),
            bool(self.config.get("show_visualizer", True)),
            bool(self.config.get("media_scroll_title", True)),
        )
        self._media_preview.update_state(self._media_preview_state)

    # ------------------------------------------------------------------
    # Page 5: General
    # ------------------------------------------------------------------
    def _build_general_page(self) -> QWidget:
        scroll, v = self._page_shell("General")

        v.addWidget(self._section_title("SOFTWARE UPDATE"))
        cu = self._new_card()
        uw = QWidget()
        uw.setStyleSheet("background: transparent;")
        ul = QVBoxLayout(uw)
        ul.setContentsMargins(16, 12, 16, 12)
        ul.setSpacing(8)
        u_top = QHBoxLayout()
        u_col = QVBoxLayout()
        u_col.setSpacing(2)
        self._upd_title = _lbl(f"WinBar  v{__version__}", 13, bold=True)
        self._upd_sub = _lbl("Check GitHub Releases for in-place updates.", 11, muted=True)
        self._upd_sub.setWordWrap(True)
        u_col.addWidget(self._upd_title)
        u_col.addWidget(self._upd_sub)
        u_top.addLayout(u_col, 1)

        self._upd_check_btn = QPushButton("Check for Updates")
        self._upd_check_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self._upd_check_btn.setStyleSheet(self._btn_style())
        self._themed_buttons.append(self._upd_check_btn)
        self._upd_check_btn.clicked.connect(self._trigger_update_check)
        u_top.addWidget(self._upd_check_btn)

        self._upd_install_btn = QPushButton("Update Now")
        self._upd_install_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self._upd_install_btn.setStyleSheet(
            "QPushButton { background: #0A84FF; color: #FFFFFF; border: none;"
            " border-radius: 7px; padding: 6px 13px; font-size: 11px; font-weight: 600; }"
            "QPushButton:hover { background: #2693FF; }"
        )
        self._upd_install_btn.clicked.connect(self._start_update_install)
        self._upd_install_btn.hide()
        u_top.addWidget(self._upd_install_btn)
        ul.addLayout(u_top)
        cu.add_row(uw)

        r_au, self.sw_auto_upd = self._toggle_row(
            "Automatically check for updates",
            "Notify when a new WinBar release is published on GitHub.",
            bool(self.config.get("auto_check_updates", True)),
            lambda ch: self.config.update(auto_check_updates=ch),
        )
        cu.add_row(r_au)
        v.addWidget(cu)
        if self._available_update is not None:
            self.on_update_result(self._available_update, f"Update available: {self._available_update.tag}")

        v.addWidget(self._section_title("SYSTEM"))
        c = self._new_card()

        r_ab, self.sw_appbar = self._toggle_row(
            "Reserve top screen space",
            "Prevent maximized windows from sliding underneath WinBar.",
            bool(self.config.get("reserve_screen_space", True)),
            lambda ch: self.config.update(reserve_screen_space=ch),
        )
        c.add_row(r_ab)

        r_ah, self.sw_autohide = self._toggle_row(
            "Auto-hide in full screen",
            "Slides WinBar away automatically during fullscreen apps and games.",
            bool(self.config.get("auto_hide_fullscreen", True)),
            lambda ch: self.config.update(auto_hide_fullscreen=ch),
        )
        c.add_row(r_ah)

        r_st, self.sw_startup = self._toggle_row(
            "Launch at login",
            "Start WinBar automatically in the background when Windows starts.",
            ConfigManager.is_startup_enabled(),
            ConfigManager.set_startup_enabled,
        )
        c.add_row(r_st)
        v.addWidget(c)

        v.addWidget(self._section_title("CONFIGURATION & INFO"))
        c2 = self._new_card()
        hw = QWidget()
        hw.setStyleSheet("background: transparent;")
        hl = QHBoxLayout(hw)
        hl.setContentsMargins(16, 11, 16, 11)
        hl.addWidget(_lbl("Runtime memory", 13), 1)
        self._ram_lbl = _lbl("-- MB", 12, bold=True, muted=True)
        hl.addWidget(self._ram_lbl)
        c2.add_row(hw)

        bw = QWidget()
        bw.setStyleSheet("background: transparent;")
        bl = QHBoxLayout(bw)
        bl.setContentsMargins(16, 11, 16, 11)
        bl.setSpacing(8)
        for text, fn in (
            ("Config Folder", lambda: self._open_path(CONFIG_DIR)),
            ("Crash Log", lambda: self._open_path(CONFIG_DIR / "winbar.log")),
            ("Export…", self._export_config),
            ("Import…", self._import_config),
        ):
            b = QPushButton(text)
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            b.clicked.connect(fn)
            bl.addWidget(b)
        bl.addStretch()
        c2.add_row(bw)
        v.addWidget(c2)

        self._sys_status = _lbl("", 11, muted=True)
        self._sys_status.setContentsMargins(10, 0, 0, 0)
        v.addWidget(self._sys_status)
        v.addStretch()
        return scroll

    # ------------------------------------------------------------------
    # Helpers & Live Sync
    # ------------------------------------------------------------------
    def _widget_icon(self, wid: str) -> QIcon:
        fg = self.tokens.fg
        if wid == "battery":
            return QIcon(render_battery_pixmap(80, fg, charging=False, dpr=2.0))
        return render_svg_icon(WIDGET_CATALOG.get(wid, {}).get("icon", "overflow"), fg, 14, 2.0)

    def _clear_other_selections(self, keep: _ZoneList) -> None:
        for lst in self._zone_lists.values():
            if lst is not keep:
                lst.clearSelection()

    def _selected_wid(self) -> str | None:
        for lst in self._zone_lists.values():
            it = lst.currentItem()
            if it is not None and it.isSelected():
                return it.data(Qt.ItemDataRole.UserRole)
        return None

    def _move_selected(self, target_zone: str) -> None:
        wid = self._selected_wid()
        if wid:
            self.config.move_widget(wid, target_zone)
            self._select_wid(wid)

    def _reorder_selected(self, delta: int) -> None:
        wid = self._selected_wid()
        if wid:
            self.config.reorder_widget(wid, delta)
            self._select_wid(wid)

    def _select_wid(self, wid: str) -> None:
        for lst in self._zone_lists.values():
            for i in range(lst.count()):
                it = lst.item(i)
                if it is not None and it.data(Qt.ItemDataRole.UserRole) == wid:
                    lst.setCurrentItem(it)
                    it.setSelected(True)
                    return

    def _populate_lists(self) -> None:
        self._syncing_lists = True
        try:
            layout = self.config.get("layout", {})
            for zone in LAYOUT_ZONES:
                lst = self._zone_lists[zone]
                lst.clear()
                for wid in layout.get(zone, []):
                    meta = WIDGET_CATALOG.get(wid, {"label": wid, "desc": ""})
                    item = QListWidgetItem(self._widget_icon(wid), meta["label"])
                    item.setToolTip(meta.get("desc", ""))
                    item.setData(Qt.ItemDataRole.UserRole, wid)
                    lst.addItem(item)
                hdr = self._zone_hdr_labels.get(zone)
                if hdr is not None:
                    hdr.setText(f"{self._zone_titles.get(zone, zone)} ({lst.count()})")
            self._apply_filter(self._filter_inp.text())
        finally:
            self._syncing_lists = False

    def _apply_filter(self, text: str) -> None:
        q = text.strip().lower()
        for lst in self._zone_lists.values():
            for i in range(lst.count()):
                it = lst.item(i)
                if it is not None:
                    it.setHidden(bool(q) and q not in it.text().lower())

    def _commit_lists(self) -> None:
        if self._syncing_lists:
            return
        self.config.set_layout(
            self._zone_lists["left"].widget_ids(),
            self._zone_lists["right"].widget_ids(),
            self._zone_lists["overflow"].widget_ids(),
            self._zone_lists["disabled"].widget_ids(),
        )

    def _update_clock_preview(self) -> None:
        if sip.isdeleted(self._clock_preview):
            return
        now = datetime.datetime.now()
        parts: list[str] = []
        if bool(self.config.get("clock_show_weekday", True)):
            parts.append(now.strftime("%a"))
        if bool(self.config.get("clock_show_date", True)):
            parts.append(f"{now.strftime('%b')} {now.day}")
        use_24 = bool(self.config.get("clock_24h", False))
        show_sec = bool(self.config.get("clock_show_seconds", False))
        t_str = now.strftime("%H:%M:%S" if show_sec else "%H:%M") if use_24 else now.strftime("%I:%M:%S %p" if show_sec else "%I:%M %p").lstrip("0")
        date_part = " ".join(parts)
        self._clock_preview.setText(f"{date_part}  {t_str}" if date_part else t_str)

    def _refresh_ram(self) -> None:
        if sip.isdeleted(self._ram_lbl):
            return
        try:
            import psutil

            mb = psutil.Process(os.getpid()).memory_info().rss / (1024 * 1024)
            self._ram_lbl.setText(f"{mb:.0f} MB  ·  Python {sys.version_info.major}.{sys.version_info.minor}")
        except Exception:
            self._ram_lbl.setText("-- MB")

    def _open_path(self, path: Path) -> None:
        try:
            if path.exists():
                os.startfile(str(path))  # type: ignore[attr-defined]
            else:
                self._sys_status.setText(f"Not created yet: {path.name}")
        except Exception as exc:
            self._sys_status.setText(f"Could not open: {exc}")

    def _export_config(self) -> None:
        dest, _ = QFileDialog.getSaveFileName(self, "Export WinBar Config", "winbar-config.json", "JSON Files (*.json)")
        if dest:
            self._sys_status.setText("Exported configuration." if self.config.export_to(Path(dest)) else "Export failed.")

    def _import_config(self) -> None:
        src, _ = QFileDialog.getOpenFileName(self, "Import WinBar Config", "", "JSON Files (*.json)")
        if src:
            ok = self.config.import_from(Path(src))
            self._sys_status.setText("Imported configuration." if ok else "Could not import or save configuration. Check the JSON file and folder permissions.")
            if ok:
                self._sync_all_controls()

    def _on_config_keys_changed(self, _data: dict, dirty: set) -> None:
        if sip.isdeleted(self):
            return
        if "layout" in dirty:
            self._populate_lists()
            self._preview.update()
        if dirty & {"bar_style", "corner_radius", "bar_opacity", "preset"}:
            self._preview.update()
        if dirty & {"clock_24h", "clock_show_weekday", "clock_show_date", "clock_show_seconds"}:
            self._update_clock_preview()

    def _on_theme_changed(self, tokens: MacThemeTokens) -> None:
        if sip.isdeleted(self):
            return
        self.tokens = tokens
        self._apply_style(tokens)
        self._populate_lists()
        if self.isVisible():
            apply_window_chrome(int(self.winId()), tokens.is_dark, _hex_to_rgb(tokens.window_bg), backdrop="none")

    def _set_combo_key(self, cb: QComboBox, key: str) -> None:
        for i in range(cb.count()):
            if cb.itemData(i) == key:
                cb.blockSignals(True)
                cb.setCurrentIndex(i)
                cb.blockSignals(False)
                return

    def _sync_all_controls(self) -> None:
        self._populate_lists()
        self._set_combo_key(self.cb_bar_style, str(self.config.get("bar_style", "floating")))
        self._set_combo_key(self.cb_mode, str(self.config.get("theme_mode", "auto")))
        self._set_combo_key(self.cb_preset, str(self.config.get("preset", "adaptive_glass")))
        self._set_combo_key(self.cb_wunit, str(self.config.get("weather_unit", "C")))
        cur_acc = str(self.config.get("accent_color", "system")).lower()
        for k, sw in self._acc_swatches.items():
            sw.setChecked(k.lower() == cur_acc)
        self.height_slider.setValue(int(self.config.get("bar_height", 29)))
        self.space_slider.setValue(int(self.config.get("item_spacing", 2)))
        self.opacity_slider.setValue(int(round(float(self.config.get("bar_opacity", 0.48)) * 100)))
        self.blur_slider.setValue(int(self.config.get("blur_strength", 78)))
        self.radius_slider.setValue(int(self.config.get("corner_radius", 10)))
        self.font_slider.setValue(int(round(float(self.config.get("font_size", 12.5)))))
        self.sw_adaptive.setChecked(bool(self.config.get("adaptive_contrast", False)))
        self.sw_popup_blur.setChecked(bool(self.config.get("popup_blur", False)))
        self.sw_reactive.setChecked(bool(self.config.get("reactive_media_tint", False)))
        self.sw_reduced.setChecked(str(self.config.get("motion_mode", "expressive")) == "reduced")
        self.sw_24h.setChecked(bool(self.config.get("clock_24h", False)))
        self.sw_weekday.setChecked(bool(self.config.get("clock_show_weekday", True)))
        self.sw_date.setChecked(bool(self.config.get("clock_show_date", True)))
        self.sw_sec.setChecked(bool(self.config.get("clock_show_seconds", False)))
        self.sw_bat_pct.setChecked(bool(self.config.get("show_battery_percent", True)))
        self.sw_viz.setChecked(bool(self.config.get("show_visualizer", True)))
        self.sw_media_art.setChecked(bool(self.config.get("media_show_art", True)))
        self.sw_media_scroll.setChecked(bool(self.config.get("media_scroll_title", True)))
        self._set_combo_key(self.cb_media_style, str(self.config.get("media_bar_style", "full")))
        self._set_combo_key(self.cb_media_wheel, str(self.config.get("media_wheel_action", "volume")))
        self._refresh_media_preview()
        self.sw_appbar.setChecked(bool(self.config.get("reserve_screen_space", True)))
        self.sw_autohide.setChecked(bool(self.config.get("auto_hide_fullscreen", True)))
        self.sw_startup.setChecked(ConfigManager.is_startup_enabled())
        # Sync Taskbar & Spotlight controls
        if hasattr(self, "cb_tb_clip"):
            cur_clip = "pill" if bool(self.config.get("taskbar_pill_mode", False)) else ("hide_tray" if bool(self.config.get("taskbar_hide_tray", False)) else "none")
            self._set_combo_key(self.cb_tb_clip, cur_clip)
        if hasattr(self, "sl_tb_rad"):
            rv = int(self.config.get("taskbar_pill_radius", 11))
            self.sl_tb_rad.setValue(rv)
            self.sl_tb_rad._winbar_right_lbl.setText(f"{rv}px")
        if hasattr(self, "sl_tb_pad"):
            pv = int(self.config.get("taskbar_pill_padding", 10))
            self.sl_tb_pad.setValue(pv)
            self.sl_tb_pad._winbar_right_lbl.setText(f"{pv}px")
        if hasattr(self, "sw_tb_ck"):
            self.sw_tb_ck.setChecked(not bool(self.config.get("taskbar_hide_clock", False)))
        if hasattr(self, "cb_sp_hotkey"):
            self._set_combo_key(self.cb_sp_hotkey, str(self.config.get("spotlight_hotkey", "alt_space")))
        for attr, key in (
            ("sw_tb_restore", "taskbar_restore_on_exit"),
            ("sw_clip_capture", "clipboard_capture"),
            ("sw_sp_files", "spotlight_files"),
            ("sw_sp_conv", "spotlight_conversions"),
            ("sw_sp_clip", "spotlight_clipboard"),
            ("sw_sp_recents", "spotlight_recents"),
        ):
            sw = getattr(self, attr, None)
            if sw is not None and not sip.isdeleted(sw):
                sw.setChecked(bool(self.config.get(key, False if key == "taskbar_restore_on_exit" else True)))
        if hasattr(self, "radius_slider"):
            self.radius_slider._winbar_right_lbl.setText(f"{self.radius_slider.value()} px")
        if hasattr(self, "font_slider"):
            self.font_slider._winbar_right_lbl.setText(f"{self.font_slider.value()} px")
        self._preview.update()
        self._update_clock_preview()

    def _trigger_update_check(self) -> None:
        if hasattr(self, "_upd_sub") and not sip.isdeleted(self._upd_sub):
            self._upd_sub.setText("Checking GitHub Releases…")
            self._upd_sub.setStyleSheet("color: #98989D; background: transparent;")
        if self._on_check_update is not None:
            self._on_check_update()

    def on_update_result(self, info, msg: str) -> None:
        if not hasattr(self, "_upd_sub") or sip.isdeleted(self._upd_sub):
            return
        self._available_update = info
        if hasattr(self, "_nav") and not sip.isdeleted(self._nav):
            self._nav.set_badge(5, info is not None)
        if info is not None:
            from winbar.services.update_service import detect_install_mode

            mode = detect_install_mode()
            self._upd_title.setText(f"WinBar  {info.tag} Available  (current v{__version__})")
            self._upd_sub.setText(msg if not info.notes else info.notes.splitlines()[0][:95])
            self._upd_sub.setStyleSheet("color: #30D158; background: transparent;")
            self._upd_install_btn.setText("View Release" if mode == "source" else "Update & Restart")
            self._upd_install_btn.show()
        else:
            self._upd_title.setText(f"WinBar  v{__version__}")
            self._upd_sub.setText(msg)
            self._upd_sub.setStyleSheet("color: #98989D; background: transparent;")
            self._upd_install_btn.hide()

    def _start_update_install(self) -> None:
        if self._available_update is None:
            return
        import threading
        import webbrowser
        from winbar.services.update_service import detect_install_mode, download_update_asset, has_matching_asset

        mode = detect_install_mode()
        if mode == "source" or not has_matching_asset(self._available_update, mode):
            if mode != "source":
                self._upd_sub.setText("No matching build for your edition. Opening the release download options.")
            webbrowser.open(self._available_update.html_url)
            return

        self._update_job.start(self._available_update, mode)

    def _sync_update_job(self):
        job = self._update_job
        if job.state == "idle" or not hasattr(self, "_upd_sub"):
            return
        self._upd_sub.setText(job.message)
        self._upd_sub.setWordWrap(True)
        self._upd_install_btn.setEnabled(not job.active)
        self._upd_check_btn.setEnabled(not job.active)

    def _on_dl_progress(self, done: int, total: int) -> None:
        if hasattr(self, "_upd_sub") and not sip.isdeleted(self._upd_sub):
            if total > 0:
                pct = int(round(done * 100 / total))
                self._upd_sub.setText(f"Downloading update…  {pct}%  ({done // (1024*1024)} / {max(1, total // (1024*1024))} MB)")
            else:
                self._upd_sub.setText(f"Downloading update…  {done // 1024} KB")

    def _on_dl_finished(self, path, mode: str) -> None:
        if sip.isdeleted(self):
            return
        if path is None:
            self._upd_install_btn.setEnabled(True)
            self._upd_check_btn.setEnabled(True)
            self._upd_sub.setText("Download failed. Check your connection or download from GitHub.")
            self._upd_sub.setStyleSheet("color: #FF453A; background: transparent;")
            return
        self._upd_sub.setText("Installing update & restarting…")
        if self._on_apply_update is not None:
            if not self._on_apply_update(path, mode):
                self._upd_sub.setText("Could not start the update. WinBar is still running; retry or download from GitHub.")
                self._upd_install_btn.setEnabled(True)
                self._upd_check_btn.setEnabled(True)

    def _show_widget_hint(self, item) -> None:
        if item is None or not hasattr(self, "_widget_hint_lbl"):
            return
        wid = item.data(Qt.ItemDataRole.UserRole)
        meta = WIDGET_CATALOG.get(wid, {})
        label = meta.get("label", str(wid))
        desc = meta.get("desc", "")
        self._widget_hint_lbl.setText(f"{label} — {desc}" if desc else label)

    def _on_reset(self) -> None:
        res = QMessageBox.question(
            self,
            "Restore WinBar Defaults",
            "Reset all WinBar menu bar, theme, and widget settings to defaults?\n\n"
            "Your Windows taskbar registry preferences will NOT be changed, and a backup "
            "will be saved to ~/.winbar/config.previous.json.",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.Cancel,
            QMessageBox.StandardButton.Cancel,
        )
        if res != QMessageBox.StandardButton.Yes:
            return
        try:
            import shutil

            src = CONFIG_DIR / "config.json"
            if src.exists():
                shutil.copy2(src, CONFIG_DIR / "config.previous.json")
        except Exception:
            pass
        self.config.reset_defaults()
        self._sync_all_controls()

    def _apply_style(self, t: MacThemeTokens) -> None:
        border = "#343436" if t.is_dark else "#D8D8DC"
        divider = "#323234" if t.is_dark else "#E5E5EA"
        btn_bg = "#353538" if t.is_dark else "#FFFFFF"
        btn_hover = "#404044" if t.is_dark else "#F2F2F7"
        list_bg = "#1E1E20" if t.is_dark else "#F5F5F7"
        sb_handle = "rgba(255, 255, 255, 0.22)" if t.is_dark else "rgba(0, 0, 0, 0.20)"
        muted_col = "#98989D" if t.is_dark else "#6E6E73"
        arrow_col = "#E5E5EA" if t.is_dark else "#3A3A3C"
        arrow_path = ""
        try:
            CONFIG_DIR.mkdir(parents=True, exist_ok=True)
            ap = CONFIG_DIR / f"chev_{'d' if t.is_dark else 'l'}.svg"
            ap.write_text(
                f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" fill="none">'
                f'<path d="M2.5 4.2L6 7.8L9.5 4.2" stroke="{arrow_col}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>',
                encoding="utf-8",
            )
            arrow_path = ap.as_posix()
        except Exception:
            pass
        down_arrow_css = f"image: url({arrow_path}); width: 10px; height: 10px;" if arrow_path else ""

        self.setWindowIcon(app_logo_icon(t.fg, 24))
        self._nav.set_tokens(t)
        self._preview.set_tokens(t)
        if hasattr(self, "_media_preview") and not sip.isdeleted(self._media_preview):
            self._media_preview.set_tokens(t)
        for sw in self._switches:
            if not sip.isdeleted(sw):
                sw.set_tokens(t)
        for sl in self._sliders:
            if not sip.isdeleted(sl):
                sl.set_tokens(t)
        btn_css = self._btn_style(t)
        for btn in self._themed_buttons:
            if not sip.isdeleted(btn):
                btn.setStyleSheet(btn_css)

        self.setStyleSheet(
            f"""
            QWidget {{
                color: {t.fg};
                font-size: 13px;
            }}
            SettingsWindow, QWidget#rightPane {{
                background-color: {t.window_bg};
            }}
            QWidget#sidebar {{
                background-color: {t.sidebar_bg};
                border-right: 1px solid {border};
            }}
            QFrame#groupCard {{
                background-color: {t.card_bg_hex};
                border: 1px solid {border};
                border-radius: 10px;
            }}
            QFrame#rowDivider {{
                background-color: {divider};
                border: none;
            }}
            QLabel {{
                background: transparent;
            }}
            QLabel#muted {{
                color: {muted_col};
            }}
            QLabel#pillPreview {{
                background-color: {btn_bg};
                border: 1px solid {border};
                border-radius: 6px;
                padding: 3px 10px;
                font-size: 12px;
            }}
            QScrollArea {{
                background: transparent;
                border: none;
            }}
            QComboBox {{
                background-color: {btn_bg};
                border: 1px solid {border};
                border-radius: 6px;
                padding: 4px 10px;
                font-size: 12.5px;
                color: {t.fg};
            }}
            QComboBox:hover {{
                background-color: {btn_hover};
            }}
            QComboBox::drop-down {{
                border: none;
                width: 22px;
                subcontrol-position: center right;
            }}
            QComboBox::down-arrow {{
                {down_arrow_css}
            }}
            QComboBox QAbstractItemView {{
                background-color: {btn_bg};
                color: {t.fg};
                border: 1px solid {border};
                selection-background-color: {t.accent_blue};
                selection-color: #FFFFFF;
                outline: none;
            }}
            QLineEdit {{
                background-color: {list_bg};
                border: 1px solid {border};
                border-radius: 7px;
                padding: 5px 10px;
                color: {t.fg};
                font-size: 12px;
            }}
            QLineEdit:focus {{
                border: 1px solid {t.accent_blue};
            }}
            QListWidget {{
                background-color: {list_bg};
                border: 1px solid {border};
                border-radius: 8px;
                padding: 4px;
                outline: none;
            }}
            QListWidget::item {{
                padding: 4px 6px;
                border-radius: 5px;
                margin-bottom: 1px;
                font-size: 12px;
            }}
            QListWidget::item:hover {{
                background-color: {btn_hover};
            }}
            QListWidget::item:selected {{
                background-color: {t.accent_blue};
                color: #FFFFFF;
            }}
            QPushButton {{
                background-color: {btn_bg};
                color: {t.fg};
                border: 1px solid {border};
                border-radius: 6px;
                padding: 4px 12px;
                font-size: 12px;
            }}
            QPushButton:hover {{
                background-color: {btn_hover};
            }}
            QPushButton#miniBtn {{
                padding: 3px 9px;
                font-size: 11.5px;
            }}
            QScrollBar:vertical {{
                background: transparent;
                width: 6px;
                margin: 4px 1px;
                border: none;
            }}
            QScrollBar::handle:vertical {{
                background: {sb_handle};
                min-height: 28px;
                border-radius: 3px;
            }}
            QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical,
            QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical {{
                background: transparent;
                height: 0px;
                border: none;
            }}
            """
        )
