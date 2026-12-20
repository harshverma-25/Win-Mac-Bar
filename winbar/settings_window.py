"""macOS System Settings–style Preferences window for WinBar."""

from __future__ import annotations

import datetime
import os
from pathlib import Path

from PyQt6 import sip
from PyQt6.QtCore import QRectF, QSize, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QIcon, QPainter, QPainterPath, QPen
from PyQt6.QtWidgets import (
    QAbstractItemView,
    QButtonGroup,
    QCheckBox,
    QFileDialog,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QListWidget,
    QListWidgetItem,
    QPushButton,
    QScrollArea,
    QSlider,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from winbar import __version__
from winbar.config import CONFIG_DIR, ConfigManager, LAYOUT_ZONES, WIDGET_CATALOG
from winbar.icons import render_battery_pixmap, render_svg_icon, render_svg_pixmap
from winbar.theme import MacThemeTokens, ThemeWatcher, read_windows_accent_color

_CHECK_SVG = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none">
  <path d="M3.5 8.2L6.6 11.3L12.5 4.8" stroke="#FFFFFF" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"/>
</svg>"""


def _ensure_check_icon_path() -> str:
    try:
        CONFIG_DIR.mkdir(parents=True, exist_ok=True)
        path = CONFIG_DIR / "check_white.svg"
        if not path.exists():
            path.write_text(_CHECK_SVG, encoding="utf-8")
        return path.as_posix()
    except Exception:
        return ""


class _MiniBarPreview(QWidget):
    """Live miniature preview of the user's Left and Right menu bar zones."""

    def __init__(self, config: ConfigManager, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.config = config
        self.tokens = tokens
        self.setFixedHeight(54)

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self.tokens = tokens
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        t = self.tokens
        outer = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)

        # Mini desktop wallpaper strip backdrop
        bg_top = QColor("#162033") if t.is_dark else QColor("#CBDDF3")
        bg_bot = QColor("#253047") if t.is_dark else QColor("#E2ECF7")
        p.setPen(Qt.PenStyle.NoPen)
        outer_path = QPainterPath()
        outer_path.addRoundedRect(outer, 10, 10)
        p.fillPath(outer_path, bg_top)
        p.fillRect(QRectF(outer.left(), outer.center().y(), outer.width(), outer.height() / 2), bg_bot)

        # Clip nicely
        p.setClipPath(outer_path)

        style = str(self.config.get("bar_style", "floating"))
        bar_bg = QColor(*t.bar_bg_rgb)
        bar_bg.setAlpha(205 if t.is_dark else 215)
        hair = QColor(255, 255, 255, 42) if t.is_dark else QColor(0, 0, 0, 32)
        bar_h = 28.0
        y = 13.0 if style != "docked" else 0.0

        layout_cfg = self.config.get("layout", {})
        left_ids = layout_cfg.get("left", [])
        right_ids = layout_cfg.get("right", [])

        if style == "docked":
            r = QRectF(0, 0, self.width(), bar_h)
            p.fillRect(r, bar_bg)
            p.setPen(QPen(hair, 1))
            p.drawLine(0, int(bar_h), self.width(), int(bar_h))
        elif style == "floating":
            r = QRectF(10, y, self.width() - 20, bar_h)
            p.setBrush(bar_bg)
            p.setPen(QPen(hair, 1))
            p.drawRoundedRect(r, 8, 8)
        else:
            # Islands preview
            if left_ids:
                lw = min(self.width() * 0.45, max(44, len(left_ids) * 28 + 20))
                lr = QRectF(10, y, lw, bar_h)
                p.setBrush(bar_bg)
                p.setPen(QPen(hair, 1))
                p.drawRoundedRect(lr, 10, 10)
            if right_ids:
                rw = min(self.width() * 0.78, max(54, len(right_ids) * 24 + 26))
                rr = QRectF(self.width() - rw - 10, y, rw, bar_h)
                p.setBrush(bar_bg)
                p.setPen(QPen(hair, 1))
                p.drawRoundedRect(rr, 10, 10)

        cy = y + bar_h / 2.0
        # Draw left items
        x = 20.0
        p.setPen(QColor(t.fg))
        f = QFont()
        f.setPixelSize(11)
        f.setWeight(QFont.Weight.DemiBold)
        p.setFont(f)
        for wid in left_ids:
            if wid == "active_app":
                p.drawText(QRectF(x, y, 52, bar_h), Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft, "App")
                x += 30
            else:
                pm = self._mini_pm(wid, t.fg)
                p.drawPixmap(int(x), int(cy - 7), 14, 14, pm)
                x += 22

        # Draw right items (right-to-left)
        rx = self.width() - 18.0
        f.setWeight(QFont.Weight.Medium)
        p.setFont(f)
        for wid in reversed(right_ids):
            if wid == "clock":
                tw = 52.0
                rx -= tw
                p.setPen(QColor(t.fg))
                p.drawText(QRectF(rx, y, tw, bar_h), Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignRight, "9:41 AM")
                rx -= 8
            elif wid == "battery":
                pm = render_battery_pixmap(80, t.fg, charging=False, dpr=2.0)
                rx -= 20
                p.drawPixmap(int(rx), int(cy - 8), 20, 16, pm)
                rx -= 6
            else:
                pm = self._mini_pm(wid, t.fg)
                rx -= 15
                p.drawPixmap(int(rx), int(cy - 7), 14, 14, pm)
                rx -= 8

        p.end()

    def _mini_pm(self, wid: str, fg: str):
        meta = WIDGET_CATALOG.get(wid, {})
        icon_name = meta.get("icon", "overflow")
        if icon_name == "battery":
            return render_battery_pixmap(80, fg, charging=False, dpr=2.0)
        return render_svg_pixmap(icon_name, fg, 14, 2.0)


class _StyleCard(QPushButton):
    """Visual mini-schematic selector card for Docked / Floating / Islands."""

    def __init__(self, key: str, label: str, desc: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.style_key = key
        self._label = label
        self._desc = desc
        self._tokens: MacThemeTokens | None = None
        self.setCheckable(True)
        self.setFixedHeight(78)
        self.setCursor(Qt.CursorShape.PointingHandCursor)

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        t = self._tokens
        if t is None:
            return
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = QRectF(self.rect()).adjusted(1, 1, -1, -1)
        checked = self.isChecked()
        hovered = self.underMouse()

        bg = QColor(t.accent_blue) if checked else QColor(255, 255, 255, 16 if t.is_dark else 160)
        if checked:
            bg.setAlpha(38 if t.is_dark else 26)
        elif hovered:
            bg = QColor(255, 255, 255, 24 if t.is_dark else 210)
        border = QColor(t.accent_blue) if checked else QColor(255, 255, 255, 28 if t.is_dark else 220)
        if not checked and not t.is_dark:
            border = QColor(0, 0, 0, 24)

        p.setBrush(bg)
        p.setPen(QPen(border, 1.8 if checked else 1.0))
        p.drawRoundedRect(rect, 10, 10)

        # Mini screen schematic
        scr = QRectF(rect.left() + 12, rect.top() + 10, rect.width() - 24, 30)
        p.setBrush(QColor("#171E2C") if t.is_dark else QColor("#D2E2F5"))
        p.setPen(Qt.PenStyle.NoPen)
        p.drawRoundedRect(scr, 5, 5)

        bar_c = QColor(t.accent_blue) if checked else QColor(245, 245, 247, 190 if t.is_dark else 220)
        if not checked and not t.is_dark:
            bar_c = QColor(40, 40, 48, 180)
        p.setBrush(bar_c)
        if self.style_key == "docked":
            p.drawRoundedRect(QRectF(scr.left(), scr.top(), scr.width(), 8), 3, 3)
        elif self.style_key == "floating":
            p.drawRoundedRect(QRectF(scr.left() + 4, scr.top() + 3, scr.width() - 8, 7), 3.5, 3.5)
        else:
            p.drawRoundedRect(QRectF(scr.left() + 4, scr.top() + 3, 28, 7), 3.5, 3.5)
            p.drawRoundedRect(QRectF(scr.right() - 52, scr.top() + 3, 48, 7), 3.5, 3.5)

        # Label + short description
        f = QFont()
        f.setPixelSize(12)
        f.setWeight(QFont.Weight.DemiBold)
        p.setFont(f)
        p.setPen(QColor(t.fg))
        p.drawText(QRectF(rect.left() + 8, scr.bottom() + 4, rect.width() - 16, 16), Qt.AlignmentFlag.AlignCenter, self._label)

        f2 = QFont()
        f2.setPixelSize(10)
        p.setFont(f2)
        p.setPen(QColor(t.fg_muted))
        p.drawText(QRectF(rect.left() + 4, scr.bottom() + 19, rect.width() - 8, 14), Qt.AlignmentFlag.AlignCenter, self._desc)
        p.end()


class _ColorSwatch(QPushButton):
    """Circular color dot swatch button for Accent Color selection."""

    def __init__(self, key: str, color_hex: str, label: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.accent_key = key
        self._color_hex = color_hex
        self._label = label
        self.setCheckable(True)
        self.setToolTip(label)
        self.setFixedSize(30, 30)
        self.setCursor(Qt.CursorShape.PointingHandCursor)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        cx, cy = self.width() / 2.0, self.height() / 2.0
        col = QColor(self._color_hex)

        if self.isChecked():
            ring = QColor(col)
            ring.setAlpha(190)
            p.setPen(QPen(ring, 2.0))
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.drawEllipse(QRectF(cx - 12, cy - 12, 24, 24))

        p.setPen(QPen(QColor(0, 0, 0, 40), 0.8))
        p.setBrush(col)
        p.drawEllipse(QRectF(cx - 8.5, cy - 8.5, 17, 17))
        if self.isChecked():
            p.setPen(QPen(QColor("#FFFFFF"), 1.9))
            p.drawLine(int(cx - 3), int(cy), int(cx - 1), int(cy + 2))
            p.drawLine(int(cx - 1), int(cy + 2), int(cx + 4), int(cy - 3))
        p.end()


class _ZoneList(QListWidget):
    """Drag-and-drop list that defers commit until Qt finishes removing the source row."""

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
        self.setIconSize(QSize(15, 15))
        self.setSpacing(2)

    def dropEvent(self, event) -> None:  # type: ignore[override]
        super().dropEvent(event)
        # Defer until Qt's internal MoveAction finishes deleting the dragged row from the source list
        QTimer.singleShot(0, self.dropped.emit)

    def widget_ids(self) -> list[str]:
        return [
            self.item(i).data(Qt.ItemDataRole.UserRole)
            for i in range(self.count())
            if self.item(i) is not None
        ]


class SettingsWindow(QWidget):
    """Spacious macOS System Settings–style sidebar Preferences window."""

    def __init__(
        self,
        config: ConfigManager,
        theme_watcher: ThemeWatcher,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self.config = config
        self.theme_watcher = theme_watcher
        self.tokens = theme_watcher.tokens
        self._syncing_lists = False
        self._zone_lists: dict[str, _ZoneList] = {}

        self.setWindowTitle("WinBar Settings")
        self.setWindowIcon(render_svg_icon("control_center", self.tokens.fg, 24))
        self.resize(920, 640)
        self.setMinimumSize(820, 580)
        self.setWindowFlags(self.windowFlags() | Qt.WindowType.WindowStaysOnTopHint)

        outer = QHBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        outer.setSpacing(0)

        # Left Sidebar
        self._sidebar = QWidget()
        self._sidebar.setObjectName("sidebar")
        self._sidebar.setFixedWidth(182)
        sb_layout = QVBoxLayout(self._sidebar)
        sb_layout.setContentsMargins(12, 16, 12, 14)
        sb_layout.setSpacing(4)

        brand_row = QHBoxLayout()
        brand_row.setContentsMargins(6, 0, 0, 10)
        brand_row.setSpacing(8)
        self._logo = QLabel()
        self._logo.setPixmap(render_svg_pixmap("control_center", self.tokens.fg, 20, 2.0))
        brand_col = QVBoxLayout()
        brand_col.setSpacing(0)
        b_name = QLabel("WinBar")
        bf = QFont()
        bf.setPixelSize(15)
        bf.setWeight(QFont.Weight.DemiBold)
        b_name.setFont(bf)
        b_ver = QLabel(f"v{__version__}")
        b_ver.setObjectName("muted")
        brand_col.addWidget(b_name)
        brand_col.addWidget(b_ver)
        brand_row.addWidget(self._logo)
        brand_row.addLayout(brand_col)
        brand_row.addStretch()
        sb_layout.addLayout(brand_row)

        self._nav_group = QButtonGroup(self)
        self._nav_group.setExclusive(True)
        self._nav_btns: list[tuple[QPushButton, str]] = []
        nav_items = [
            ("Layout", "layout_icon"),
            ("Appearance", "palette"),
            ("Widgets", "widgets_icon"),
            ("System", "settings"),
        ]
        for idx, (label, icon_name) in enumerate(nav_items):
            nb = QPushButton(f"  {label}")
            nb.setCheckable(True)
            nb.setObjectName("navBtn")
            nb.setIconSize(QSize(15, 15))
            nb.setCursor(Qt.CursorShape.PointingHandCursor)
            nb.clicked.connect(lambda _c, i=idx: self._stack.setCurrentIndex(i))
            self._nav_group.addButton(nb, idx)
            self._nav_btns.append((nb, icon_name))
            sb_layout.addWidget(nb)
        sb_layout.addStretch()
        outer.addWidget(self._sidebar)

        # Right pane (Stack + Footer)
        right_pane = QWidget()
        right_layout = QVBoxLayout(right_pane)
        right_layout.setContentsMargins(20, 16, 20, 14)
        right_layout.setSpacing(12)

        self._stack = QStackedWidget()
        self._stack.addWidget(self._build_layout_page())
        self._stack.addWidget(self._build_appearance_page())
        self._stack.addWidget(self._build_widgets_page())
        self._stack.addWidget(self._build_system_page())
        right_layout.addWidget(self._stack, 1)

        footer = QHBoxLayout()
        reset_btn = QPushButton("Restore defaults")
        reset_btn.clicked.connect(self._on_reset)
        footer.addWidget(reset_btn)
        footer.addStretch()
        done_btn = QPushButton("Done")
        done_btn.setObjectName("primaryBtn")
        done_btn.setDefault(True)
        done_btn.clicked.connect(self.close)
        footer.addWidget(done_btn)
        right_layout.addLayout(footer)
        outer.addWidget(right_pane, 1)

        self._nav_btns[0][0].setChecked(True)
        self._apply_style(self.tokens)

        # Live sync with Windows Dark/Light & Accent Color changes!
        self.theme_watcher.theme_changed.connect(self._on_theme_changed)
        self.config.keys_changed.connect(self._on_config_keys_changed)

        # Live clock preview updater
        self._clock_timer = QTimer(self)
        self._clock_timer.setInterval(1000)
        self._clock_timer.timeout.connect(self._update_clock_preview)
        self._clock_timer.start()
        self._update_clock_preview()

    def _page_header(self, title: str, subtitle: str) -> QVBoxLayout:
        v = QVBoxLayout()
        v.setSpacing(2)
        t = QLabel(title)
        f = QFont()
        f.setPixelSize(18)
        f.setWeight(QFont.Weight.DemiBold)
        t.setFont(f)
        s = QLabel(subtitle)
        s.setObjectName("muted")
        v.addWidget(t)
        v.addWidget(s)
        return v

    def _card(self) -> tuple[QWidget, QVBoxLayout]:
        w = QWidget()
        w.setObjectName("card")
        l = QVBoxLayout(w)
        l.setContentsMargins(14, 12, 14, 12)
        l.setSpacing(10)
        return w, l

    def _widget_icon(self, wid: str) -> QIcon:
        fg = self.tokens.fg
        if wid == "battery":
            return QIcon(render_battery_pixmap(80, fg, charging=False, dpr=2.0))
        meta = WIDGET_CATALOG.get(wid, {})
        return render_svg_icon(meta.get("icon", "overflow"), fg, 15, 2.0)

    # ------------------------------------------------------------------
    # Page 1: Layout (Live mini-bar preview + 4 zones + move buttons)
    # ------------------------------------------------------------------
    def _build_layout_page(self) -> QWidget:
        page = QWidget()
        v = QVBoxLayout(page)
        v.setContentsMargins(0, 0, 0, 0)
        v.setSpacing(10)
        v.addLayout(self._page_header("Layout", "Drag widgets between zones or select one and use the quick buttons below."))

        self._preview = _MiniBarPreview(self.config, self.tokens)
        v.addWidget(self._preview)

        self._filter_inp = QLineEdit()
        self._filter_inp.setPlaceholderText("Filter widgets…")
        self._filter_inp.setClearButtonEnabled(True)
        self._filter_inp.textChanged.connect(self._apply_filter)
        v.addWidget(self._filter_inp)

        cols = QHBoxLayout()
        cols.setSpacing(8)
        zone_labels = (
            ("left", "Left Side"),
            ("right", "Right Side"),
            ("overflow", "Overflow (•••)"),
            ("disabled", "Off"),
        )
        for z_key, z_title in zone_labels:
            col = QVBoxLayout()
            col.setSpacing(4)
            lbl = QLabel(z_title)
            f = QFont()
            f.setPixelSize(11)
            f.setWeight(QFont.Weight.DemiBold)
            lbl.setFont(f)
            lbl.setObjectName("muted")
            lst = _ZoneList(z_key)
            lst.dropped.connect(self._commit_lists)
            lst.itemClicked.connect(lambda _it, cur=lst: self._clear_other_selections(cur))
            self._zone_lists[z_key] = lst
            col.addWidget(lbl)
            col.addWidget(lst, 1)
            cols.addLayout(col, 1)
        v.addLayout(cols, 1)

        # Quick move/reorder toolbar (fast alternative to dragging)
        bar = QHBoxLayout()
        bar.setSpacing(6)
        hint = QLabel("Move selected:")
        hint.setObjectName("muted")
        bar.addWidget(hint)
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
            bar.addWidget(b)
        bar.addStretch()
        v.addLayout(bar)

        self._populate_lists()
        return page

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

    # ------------------------------------------------------------------
    # Page 2: Appearance
    # ------------------------------------------------------------------
    def _build_appearance_page(self) -> QWidget:
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QScrollArea.Shape.NoFrame)

        page = QWidget()
        v = QVBoxLayout(page)
        v.setContentsMargins(0, 0, 6, 0)
        v.setSpacing(12)
        v.addLayout(self._page_header("Appearance", "Style, translucency, theme mode, and accent color."))

        # Style Cards
        c_style, cl_style = self._card()
        cl_style.addWidget(self._section_lbl("Bar Style"))
        cards_row = QHBoxLayout()
        cards_row.setSpacing(10)
        self._style_group = QButtonGroup(self)
        self._style_group.setExclusive(True)
        self._style_cards: dict[str, _StyleCard] = {}
        cur_style = str(self.config.get("bar_style", "floating"))
        for key, title, desc in (
            ("docked", "Docked", "Edge-to-edge macOS bar"),
            ("floating", "Floating", "Rounded frosted strip"),
            ("islands", "Islands", "Left & right glass pills"),
        ):
            sc = _StyleCard(key, title, desc)
            sc.setChecked(key == cur_style)
            sc.clicked.connect(lambda _c, k=key: self._set_bar_style(k))
            self._style_group.addButton(sc)
            self._style_cards[key] = sc
            cards_row.addWidget(sc, 1)
        cl_style.addLayout(cards_row)
        v.addWidget(c_style)

        # Theme & Accent Card
        c_theme, cl_theme = self._card()
        cl_theme.addWidget(self._section_lbl("Theme & Accent"))

        t_row = QHBoxLayout()
        t_row.addWidget(QLabel("Theme Mode"))
        t_row.addStretch()
        self._mode_group = QButtonGroup(self)
        self._mode_group.setExclusive(True)
        self._mode_btns: dict[str, QPushButton] = {}
        cur_mode = str(self.config.get("theme_mode", "auto"))
        for key, lbl in (("auto", "Auto"), ("dark", "Dark"), ("light", "Light")):
            b = QPushButton(lbl)
            b.setCheckable(True)
            b.setChecked(key == cur_mode)
            b.setObjectName("segBtn")
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            b.clicked.connect(lambda _c, k=key: self.config.update(theme_mode=k))
            self._mode_group.addButton(b)
            self._mode_btns[key] = b
            t_row.addWidget(b)
        cl_theme.addLayout(t_row)

        a_row = QHBoxLayout()
        a_row.addWidget(QLabel("Accent Color"))
        a_row.addStretch()
        self._acc_group = QButtonGroup(self)
        self._acc_group.setExclusive(True)
        self._acc_swatches: dict[str, _ColorSwatch] = {}
        sys_hex = read_windows_accent_color() or "#0A84FF"
        cur_acc = str(self.config.get("accent_color", "system")).lower()
        for key, hex_c, lbl in (
            ("system", sys_hex, "Windows Accent"),
            ("#0A84FF", "#0A84FF", "Blue"),
            ("#BF5AF2", "#BF5AF2", "Purple"),
            ("#30D158", "#30D158", "Green"),
            ("#FF375F", "#FF375F", "Rose"),
            ("#8E8E93", "#8E8E93", "Graphite"),
        ):
            sw = _ColorSwatch(key, hex_c, lbl)
            sw.setChecked(key.lower() == cur_acc)
            sw.clicked.connect(lambda _c, k=key: self.config.update(accent_color=k))
            self._acc_group.addButton(sw)
            self._acc_swatches[key] = sw
            a_row.addWidget(sw)
        cl_theme.addLayout(a_row)

        self.cb_adaptive = QCheckBox("Smart adaptive contrast (auto-flip on bright wallpapers)")
        self.cb_adaptive.setChecked(bool(self.config.get("adaptive_contrast", False)))
        self.cb_adaptive.setEnabled(cur_mode == "auto")
        self.cb_adaptive.toggled.connect(lambda c: self.config.update(adaptive_contrast=c))
        cl_theme.addWidget(self.cb_adaptive)
        v.addWidget(c_theme)

        # Geometry & Glass Card
        c_geo, cl_geo = self._card()
        cl_geo.addWidget(self._section_lbl("Geometry & Glass"))

        self._corner_row_widget = QWidget()
        self._corner_row_widget.setStyleSheet("background: transparent;")
        cor_row = QHBoxLayout(self._corner_row_widget)
        cor_row.setContentsMargins(0, 0, 0, 0)
        cor_row.addWidget(QLabel("Corner Style"))
        cor_row.addStretch()
        self._corner_group = QButtonGroup(self)
        self._corner_group.setExclusive(True)
        self._corner_btns: dict[str, QPushButton] = {}
        cur_cor = str(self.config.get("corner_style", "rounded"))
        for key, lbl in (("sharp", "Sharp"), ("soft", "Soft"), ("rounded", "Rounded")):
            b = QPushButton(lbl)
            b.setCheckable(True)
            b.setChecked(key == cur_cor)
            b.setObjectName("segBtn")
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            b.clicked.connect(lambda _c, k=key: self.config.update(corner_style=k))
            self._corner_group.addButton(b)
            self._corner_btns[key] = b
            cor_row.addWidget(b)
        self._corner_row_widget.setEnabled(cur_style != "docked")
        cl_geo.addWidget(self._corner_row_widget)

        self.height_slider, self._h_val = self._slider_row(
            cl_geo, "Bar Height", 24, 40, int(self.config.get("bar_height", 29)), " px",
            lambda val: self.config.update(bar_height=val),
        )
        self.space_slider, self._s_val = self._slider_row(
            cl_geo, "Icon Spacing", 0, 12, int(self.config.get("item_spacing", 2)), " px",
            lambda val: self.config.update(item_spacing=val),
        )
        self.opacity_slider, self._o_val = self._slider_row(
            cl_geo, "Glass Opacity", 15, 100, int(round(float(self.config.get("bar_opacity", 0.48)) * 100)), "%",
            lambda val: self.config.update(bar_opacity=val / 100.0),
        )
        self.font_slider, self._f_val = self._slider_row(
            cl_geo, "Font Size", 11, 15, int(round(float(self.config.get("font_size", 12.5)))), " px",
            lambda val: self.config.update(font_size=float(val)),
        )
        v.addWidget(c_geo)
        v.addStretch()

        scroll.setWidget(page)
        return scroll

    def _set_bar_style(self, key: str) -> None:
        self.config.update(bar_style=key)
        self._corner_row_widget.setEnabled(key != "docked")

    # ------------------------------------------------------------------
    # Page 3: Widgets
    # ------------------------------------------------------------------
    def _build_widgets_page(self) -> QWidget:
        page = QWidget()
        v = QVBoxLayout(page)
        v.setContentsMargins(0, 0, 0, 0)
        v.setSpacing(12)
        v.addLayout(self._page_header("Widgets", "Customize how your status widgets format and display information."))

        c_clock, cl_clock = self._card()
        hdr = QHBoxLayout()
        hdr.addWidget(self._section_lbl("Date & Time"))
        hdr.addStretch()
        self._clock_preview = QLabel("")
        self._clock_preview.setObjectName("pillPreview")
        hdr.addWidget(self._clock_preview)
        cl_clock.addLayout(hdr)

        self.cb_24h = QCheckBox("Use 24-hour clock format")
        self.cb_24h.setChecked(bool(self.config.get("clock_24h", False)))
        self.cb_24h.toggled.connect(lambda c: self.config.update(clock_24h=c))
        self.cb_weekday = QCheckBox("Show weekday (e.g. Sun)")
        self.cb_weekday.setChecked(bool(self.config.get("clock_show_weekday", True)))
        self.cb_weekday.toggled.connect(lambda c: self.config.update(clock_show_weekday=c))
        self.cb_date = QCheckBox("Show month && day (e.g. Dec 20)")
        self.cb_date.setChecked(bool(self.config.get("clock_show_date", True)))
        self.cb_date.toggled.connect(lambda c: self.config.update(clock_show_date=c))
        self.cb_sec = QCheckBox("Show seconds")
        self.cb_sec.setChecked(bool(self.config.get("clock_show_seconds", False)))
        self.cb_sec.toggled.connect(lambda c: self.config.update(clock_show_seconds=c))
        for cb in (self.cb_24h, self.cb_weekday, self.cb_date, self.cb_sec):
            cl_clock.addWidget(cb)
        v.addWidget(c_clock)

        c_bat, cl_bat = self._card()
        cl_bat.addWidget(self._section_lbl("Battery"))
        self.cb_bat_pct = QCheckBox("Show percentage on the left of the battery icon")
        self.cb_bat_pct.setChecked(bool(self.config.get("show_battery_percent", True)))
        self.cb_bat_pct.toggled.connect(lambda c: self.config.update(show_battery_percent=c))
        cl_bat.addWidget(self.cb_bat_pct)
        v.addWidget(c_bat)

        c_w, cl_w = self._card()
        w_row = QHBoxLayout()
        w_row.addWidget(self._section_lbl("Weather Temperature Unit"))
        w_row.addStretch()
        self._wunit_group = QButtonGroup(self)
        self._wunit_group.setExclusive(True)
        self._wunit_btns: dict[str, QPushButton] = {}
        cur_u = str(self.config.get("weather_unit", "C"))
        for key, lbl in (("C", "Celsius (°C)"), ("F", "Fahrenheit (°F)")):
            b = QPushButton(lbl)
            b.setCheckable(True)
            b.setChecked(key == cur_u)
            b.setObjectName("segBtn")
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            b.clicked.connect(lambda _c, k=key: self.config.update(weather_unit=k))
            self._wunit_group.addButton(b)
            self._wunit_btns[key] = b
            w_row.addWidget(b)
        cl_w.addLayout(w_row)
        v.addWidget(c_w)

        c_sp, cl_sp = self._card()
        cl_sp.addWidget(self._section_lbl("Spotlight Search"))
        sp_lbl = QLabel("Press  Alt + Space  anywhere to search apps, run math (e.g. 480 * 1.18), or run commands (lock, sleep, settings, reload).")
        sp_lbl.setWordWrap(True)
        sp_lbl.setObjectName("muted")
        cl_sp.addWidget(sp_lbl)
        v.addWidget(c_sp)
        v.addStretch()
        return page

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

    # ------------------------------------------------------------------
    # Page 4: System
    # ------------------------------------------------------------------
    def _build_system_page(self) -> QWidget:
        page = QWidget()
        v = QVBoxLayout(page)
        v.setContentsMargins(0, 0, 0, 0)
        v.setSpacing(12)
        v.addLayout(self._page_header("System", "Startup behavior, screen space reservation, and config backup."))

        c_beh, cl_beh = self._card()
        cl_beh.addWidget(self._section_lbl("Behavior"))
        self.cb_appbar = QCheckBox("Reserve top screen space (maximized windows sit below WinBar)")
        self.cb_appbar.setChecked(bool(self.config.get("reserve_screen_space", True)))
        self.cb_appbar.toggled.connect(lambda c: self.config.update(reserve_screen_space=c))
        self.cb_autohide = QCheckBox("Auto-hide in fullscreen apps && games")
        self.cb_autohide.setChecked(bool(self.config.get("auto_hide_fullscreen", True)))
        self.cb_autohide.toggled.connect(lambda c: self.config.update(auto_hide_fullscreen=c))
        self.cb_startup = QCheckBox("Launch WinBar automatically when Windows starts")
        self.cb_startup.setChecked(ConfigManager.is_startup_enabled())
        self.cb_startup.toggled.connect(ConfigManager.set_startup_enabled)
        for cb in (self.cb_appbar, self.cb_autohide, self.cb_startup):
            cl_beh.addWidget(cb)
        v.addWidget(c_beh)

        c_cfg, cl_cfg = self._card()
        cl_cfg.addWidget(self._section_lbl("Configuration & Logs"))
        btn_row = QHBoxLayout()
        btn_row.setSpacing(8)
        b_dir = QPushButton("Open Config Folder")
        b_dir.clicked.connect(lambda: self._open_path(CONFIG_DIR))
        b_log = QPushButton("Open Crash Log")
        b_log.clicked.connect(lambda: self._open_path(CONFIG_DIR / "winbar.log"))
        b_exp = QPushButton("Export…")
        b_exp.clicked.connect(self._export_config)
        b_imp = QPushButton("Import…")
        b_imp.clicked.connect(self._import_config)
        for b in (b_dir, b_log, b_exp, b_imp):
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            btn_row.addWidget(b)
        btn_row.addStretch()
        cl_cfg.addLayout(btn_row)
        self._sys_status = QLabel("")
        self._sys_status.setObjectName("muted")
        cl_cfg.addWidget(self._sys_status)
        v.addWidget(c_cfg)
        v.addStretch()
        return page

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
            ok = self.config.export_to(Path(dest))
            self._sys_status.setText("Exported configuration." if ok else "Export failed.")

    def _import_config(self) -> None:
        src, _ = QFileDialog.getOpenFileName(self, "Import WinBar Config", "", "JSON Files (*.json)")
        if src:
            ok = self.config.import_from(Path(src))
            self._sys_status.setText("Imported configuration." if ok else "Invalid config JSON.")
            if ok:
                self._sync_all_controls()

    # ------------------------------------------------------------------
    # Shared Helpers & Live Sync
    # ------------------------------------------------------------------
    def _section_lbl(self, text: str) -> QLabel:
        lbl = QLabel(text)
        f = QFont()
        f.setPixelSize(12)
        f.setWeight(QFont.Weight.DemiBold)
        lbl.setFont(f)
        lbl.setStyleSheet("background: transparent;")
        return lbl

    def _slider_row(self, parent_layout: QVBoxLayout, label: str, min_v: int, max_v: int, val: int, suffix: str, on_change):
        r = QHBoxLayout()
        r.setSpacing(10)
        lbl = QLabel(label)
        lbl.setFixedWidth(104)
        sl = QSlider(Qt.Orientation.Horizontal)
        sl.setRange(min_v, max_v)
        sl.setValue(val)
        vl = QLabel(f"{val}{suffix}")
        vl.setFixedWidth(48)
        vl.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
        sl.valueChanged.connect(lambda v: (vl.setText(f"{v}{suffix}"), on_change(v)))
        r.addWidget(lbl)
        r.addWidget(sl, 1)
        r.addWidget(vl)
        parent_layout.addLayout(r)
        return sl, vl

    def _on_config_keys_changed(self, _data: dict, dirty: set) -> None:
        if sip.isdeleted(self):
            return
        if "layout" in dirty:
            self._populate_lists()
            self._preview.update()
        if dirty & {"bar_style", "corner_style"}:
            self._preview.update()
        if "theme_mode" in dirty:
            self.cb_adaptive.setEnabled(str(self.config.get("theme_mode", "auto")) == "auto")
        if dirty & {"clock_24h", "clock_show_weekday", "clock_show_date", "clock_show_seconds"}:
            self._update_clock_preview()

    def _on_theme_changed(self, tokens: MacThemeTokens) -> None:
        if sip.isdeleted(self):
            return
        self.tokens = tokens
        self._apply_style(tokens)
        self._populate_lists()

    def _sync_all_controls(self) -> None:
        self._populate_lists()
        cur_style = str(self.config.get("bar_style", "floating"))
        for k, sc in self._style_cards.items():
            sc.setChecked(k == cur_style)
        self._corner_row_widget.setEnabled(cur_style != "docked")
        cur_mode = str(self.config.get("theme_mode", "auto"))
        for k, b in self._mode_btns.items():
            b.setChecked(k == cur_mode)
        self.cb_adaptive.setEnabled(cur_mode == "auto")
        self.cb_adaptive.setChecked(bool(self.config.get("adaptive_contrast", False)))
        cur_acc = str(self.config.get("accent_color", "system")).lower()
        for k, sw in self._acc_swatches.items():
            sw.setChecked(k.lower() == cur_acc)
        cur_cor = str(self.config.get("corner_style", "rounded"))
        for k, b in self._corner_btns.items():
            b.setChecked(k == cur_cor)
        self.height_slider.setValue(int(self.config.get("bar_height", 29)))
        self.space_slider.setValue(int(self.config.get("item_spacing", 2)))
        self.opacity_slider.setValue(int(round(float(self.config.get("bar_opacity", 0.48)) * 100)))
        self.font_slider.setValue(int(round(float(self.config.get("font_size", 12.5)))))
        self.cb_bat_pct.setChecked(bool(self.config.get("show_battery_percent", True)))
        cur_u = str(self.config.get("weather_unit", "C"))
        for k, b in self._wunit_btns.items():
            b.setChecked(k == cur_u)
        self.cb_24h.setChecked(bool(self.config.get("clock_24h", False)))
        self.cb_weekday.setChecked(bool(self.config.get("clock_show_weekday", True)))
        self.cb_date.setChecked(bool(self.config.get("clock_show_date", True)))
        self.cb_sec.setChecked(bool(self.config.get("clock_show_seconds", False)))
        self.cb_appbar.setChecked(bool(self.config.get("reserve_screen_space", True)))
        self.cb_autohide.setChecked(bool(self.config.get("auto_hide_fullscreen", True)))
        self.cb_startup.setChecked(ConfigManager.is_startup_enabled())
        self._preview.update()
        self._update_clock_preview()

    def _on_reset(self) -> None:
        self.config.reset_defaults()
        self._sync_all_controls()

    def _apply_style(self, t: MacThemeTokens) -> None:
        bg = "#19191D" if t.is_dark else "#F2F2F7"
        sidebar_bg = "#1F1F24" if t.is_dark else "#E9E9EF"
        card = "#24242A" if t.is_dark else "#FFFFFF"
        border = "rgba(255, 255, 255, 0.09)" if t.is_dark else "rgba(0, 0, 0, 0.09)"
        cb_border = "rgba(255, 255, 255, 0.30)" if t.is_dark else "rgba(0, 0, 0, 0.28)"
        sb_handle = "rgba(255, 255, 255, 0.22)" if t.is_dark else "rgba(0, 0, 0, 0.22)"
        sb_hover = "rgba(255, 255, 255, 0.36)" if t.is_dark else "rgba(0, 0, 0, 0.36)"
        accent = t.accent_blue
        check_path = _ensure_check_icon_path()
        check_img = f"image: url({check_path});" if check_path else ""

        self.setWindowIcon(render_svg_icon("control_center", t.fg, 24))
        self._logo.setPixmap(render_svg_pixmap("control_center", t.fg, 20, 2.0))
        self._preview.set_tokens(t)
        for sc in self._style_cards.values():
            sc.set_tokens(t)
        for nb, icon_name in self._nav_btns:
            nb.setIcon(render_svg_icon(icon_name, "#FFFFFF" if nb.isChecked() else t.fg, 15))
            # Re-bind live icon color update on toggle
            if not nb.property("_icon_hooked"):
                nb.setProperty("_icon_hooked", True)
                nb.toggled.connect(lambda _c: self._refresh_nav_icons())

        self.setStyleSheet(
            f"""
            QWidget {{
                background-color: {bg};
                color: {t.fg};
                font-size: 12.5px;
            }}
            QWidget#sidebar {{
                background-color: {sidebar_bg};
                border-right: 1px solid {border};
            }}
            QWidget#card {{
                background-color: {card};
                border: 1px solid {border};
                border-radius: 11px;
            }}
            QLabel {{
                background: transparent;
            }}
            QLabel#muted {{
                color: {t.fg_muted};
                font-size: 11.5px;
            }}
            QLabel#pillPreview {{
                background-color: {t.tile_bg};
                border: 1px solid {border};
                border-radius: 6px;
                padding: 3px 9px;
                font-size: 11.5px;
                font-weight: 600;
            }}
            QScrollArea {{
                background: transparent;
                border: none;
            }}
            QLineEdit {{
                background-color: {card};
                border: 1px solid {border};
                border-radius: 8px;
                padding: 5px 10px;
                color: {t.fg};
            }}
            QLineEdit:focus {{
                border: 1px solid {accent};
            }}
            QListWidget {{
                background-color: {card};
                border: 1px solid {border};
                border-radius: 10px;
                padding: 4px;
                outline: none;
            }}
            QListWidget::item {{
                padding: 4px 6px;
                border-radius: 6px;
                margin-bottom: 1px;
                font-size: 12px;
            }}
            QListWidget::item:hover {{
                background-color: {t.pill_hover};
            }}
            QListWidget::item:selected {{
                background-color: {accent};
                color: #FFFFFF;
            }}
            QPushButton {{
                background-color: {t.tile_bg};
                color: {t.fg};
                border: 1px solid {border};
                border-radius: 7px;
                padding: 5px 12px;
            }}
            QPushButton:hover {{
                background-color: {t.tile_bg_hover};
            }}
            QPushButton#miniBtn {{
                padding: 4px 10px;
                font-size: 11.5px;
                border-radius: 6px;
            }}
            QPushButton#primaryBtn {{
                background-color: {accent};
                color: #FFFFFF;
                border: none;
                font-weight: 600;
                padding: 6px 18px;
            }}
            QPushButton#navBtn {{
                text-align: left;
                background: transparent;
                border: none;
                border-radius: 7px;
                padding: 7px 10px;
                font-size: 12.5px;
                color: {t.fg};
            }}
            QPushButton#navBtn:hover {{
                background-color: {t.pill_hover};
            }}
            QPushButton#navBtn:checked {{
                background-color: {accent};
                color: #FFFFFF;
                font-weight: 600;
            }}
            QPushButton#segBtn {{
                padding: 4px 12px;
                border-radius: 7px;
                background-color: {t.tile_bg};
                border: 1px solid {border};
                font-size: 12px;
            }}
            QPushButton#segBtn:checked {{
                background-color: {accent};
                color: #FFFFFF;
                border: 1px solid {accent};
                font-weight: 600;
            }}
            QPushButton#segBtn:disabled {{
                color: {t.fg_muted};
                background-color: transparent;
                border: 1px solid {border};
            }}
            QLabel:disabled {{
                color: {t.fg_muted};
            }}
            QCheckBox {{
                spacing: 9px;
                background: transparent;
            }}
            QCheckBox:disabled {{
                color: {t.fg_muted};
            }}
            QCheckBox::indicator {{
                width: 16px;
                height: 16px;
                border-radius: 5px;
                border: 1.5px solid {cb_border};
                background-color: transparent;
            }}
            QCheckBox::indicator:hover {{
                border-color: {accent};
            }}
            QCheckBox::indicator:checked {{
                background-color: {accent};
                border: 1.5px solid {accent};
                {check_img}
            }}
            QSlider::groove:horizontal {{
                height: 5px;
                border-radius: 2.5px;
                background: {t.slider_track};
            }}
            QSlider::sub-page:horizontal {{
                height: 5px;
                border-radius: 2.5px;
                background: {accent};
            }}
            QSlider::handle:horizontal {{
                width: 15px;
                height: 15px;
                margin: -5px 0;
                border-radius: 7.5px;
                background: #FFFFFF;
                border: 1px solid rgba(0, 0, 0, 0.18);
            }}
            QScrollBar:vertical {{
                background: transparent;
                width: 7px;
                margin: 4px 1px;
                border: none;
            }}
            QScrollBar::handle:vertical {{
                background: {sb_handle};
                min-height: 28px;
                border-radius: 3px;
            }}
            QScrollBar::handle:vertical:hover {{
                background: {sb_hover};
            }}
            QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical,
            QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical {{
                background: transparent;
                height: 0px;
                border: none;
            }}
            """
        )

    def _refresh_nav_icons(self) -> None:
        if sip.isdeleted(self):
            return
        for nb, icon_name in self._nav_btns:
            nb.setIcon(render_svg_icon(icon_name, "#FFFFFF" if nb.isChecked() else self.tokens.fg, 15))
