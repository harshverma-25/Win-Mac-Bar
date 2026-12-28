"""WinBar Settings window — refined studio charcoal & alabaster design with smooth widget drag-and-drop."""

from __future__ import annotations

import datetime
import os
import sys
from dataclasses import dataclass
from pathlib import Path

from PyQt6 import sip
from PyQt6.QtCore import QEvent, QModelIndex, QPoint, QRectF, QSize, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import (
    QColor,
    QFont,
    QFontMetrics,
    QGuiApplication,
    QIcon,
    QLinearGradient,
    QPainter,
    QPainterPath,
    QPen,
    QRadialGradient,
)
from PyQt6.QtWidgets import (
    QApplication,
    QComboBox,
    QFileDialog,
    QFrame,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QListWidget,
    QMenu,
    QMessageBox,
    QPushButton,
    QScrollArea,
    QSizePolicy,
    QStackedWidget,
    QStyle,
    QStyledItemDelegate,
    QStyleOptionViewItem,
    QVBoxLayout,
    QWidget,
)

from winbar import __version__
from winbar.appbar import apply_window_chrome
from winbar.config import CONFIG_DIR, ConfigManager, WIDGET_CATALOG
from winbar.icons import app_logo_icon, render_battery_pixmap, render_svg_icon, render_svg_pixmap
from winbar.theme import (
    MacThemeTokens,
    PRESET_ORDER,
    THEME_PRESETS,
    ThemeWatcher,
    blend_colors,
    qcolor,
    read_windows_accent_color,
)
from winbar.ui.controls import PrecisionSlider, ToggleSwitch
from winbar.ui.media_bar import NowPlayingBarWidget


# ---------------------------------------------------------------------------
# Dedicated Settings Palette (never passes rgba(...) strings to raw QColor)
# ---------------------------------------------------------------------------
@dataclass(frozen=True)
class _SettingsPalette:
    is_dark: bool
    bg: str
    sidebar: str
    card: str
    card_hover: str
    card_selected: str
    control_bg: str
    pill_active: str
    border: str
    border_strong: str
    divider: str
    fg: str
    fg_muted: str
    fg_dim: str
    nav_text: str
    nav_hover: str
    nav_selected: str
    accent: str
    accent_text: str
    toggle_off: str
    status_ok: str
    status_warn: str
    status_err: str


_NAV_ICON_COLORS_DARK: dict[str, str] = {
    "control_center": "#38BDF8",
    "app_window": "#60A5FA",
    "palette": "#C084FC",
    "clock": "#FBBF24",
    "widgets_icon": "#34D399",
    "settings": "#94A3B8",
    "repeat": "#22D3EE",
    "info": "#A1A1AA",
}

_NAV_ICON_COLORS_LIGHT: dict[str, str] = {
    "control_center": "#0284C7",
    "app_window": "#2563EB",
    "palette": "#9333EA",
    "clock": "#D97706",
    "widgets_icon": "#059669",
    "settings": "#475569",
    "repeat": "#0891B2",
    "info": "#52525B",
}


def _hex_to_rgb(h: str) -> tuple[int, int, int]:
    c = qcolor(h)
    return (c.red(), c.green(), c.blue())


def _safe_accent(raw_hex: str, is_dark: bool) -> str:
    """Ensure the accent color reads clearly on studio charcoal / alabaster surfaces."""
    c = qcolor(raw_hex)
    if not c.isValid():
        return "#38BDF8" if is_dark else "#0067C0"
    h, s, l, _ = c.getHslF()
    if is_dark:
        if l < 0.50:
            l = 0.58
        if s < 0.35:
            s = 0.65
    else:
        if l > 0.55:
            l = 0.42
    return QColor.fromHslF(max(0.0, h), max(0.0, min(1.0, s)), max(0.0, min(1.0, l))).name()


def _build_palette(tokens: MacThemeTokens) -> _SettingsPalette:
    accent = _safe_accent(tokens.accent_blue, tokens.is_dark)
    if tokens.is_dark:
        return _SettingsPalette(
            is_dark=True,
            bg="#1D1E22",
            sidebar="#16171B",
            card="#25262C",
            card_hover="#2B2D35",
            card_selected="#30323C",
            control_bg="#1A1B1F",
            pill_active="#353844",
            border="rgba(255, 255, 255, 0.065)",
            border_strong="rgba(255, 255, 255, 0.13)",
            divider="rgba(255, 255, 255, 0.055)",
            fg="#F2F3F6",
            fg_muted="#9BA1AE",
            fg_dim="#747B8A",
            nav_text="#C8CCD6",
            nav_hover="rgba(255, 255, 255, 0.05)",
            nav_selected="rgba(255, 255, 255, 0.095)",
            accent=accent,
            accent_text="#FFFFFF",
            toggle_off="#464955",
            status_ok="#34D399",
            status_warn="#FBBF24",
            status_err="#F87171",
        )
    return _SettingsPalette(
        is_dark=False,
        bg="#F4F5F8",
        sidebar="#EAECEF",
        card="#FFFFFF",
        card_hover="#F7F8FA",
        card_selected="#EEF0F5",
        control_bg="#E4E7EC",
        pill_active="#FFFFFF",
        border="rgba(0, 0, 0, 0.075)",
        border_strong="rgba(0, 0, 0, 0.15)",
        divider="rgba(0, 0, 0, 0.06)",
        fg="#181A20",
        fg_muted="#5C6370",
        fg_dim="#88909E",
        nav_text="#393F4A",
        nav_hover="rgba(0, 0, 0, 0.045)",
        nav_selected="rgba(0, 0, 0, 0.075)",
        accent=accent,
        accent_text="#FFFFFF",
        toggle_off="#C8CDD6",
        status_ok="#059669",
        status_warn="#D97706",
        status_err="#DC2626",
    )


def _lbl(text: str, size: int = 13, bold: bool = False, muted: bool = False, dim: bool = False) -> QLabel:
    from winbar.theme import make_ui_font

    lbl = QLabel(text)
    lbl.setFont(make_ui_font(None, size, QFont.Weight.DemiBold if bold else QFont.Weight.Normal))
    if dim:
        lbl.setObjectName("dim")
    elif muted:
        lbl.setObjectName("muted")
    lbl.setStyleSheet("background: transparent;")
    return lbl


class _ElidedLabel(QLabel):
    """Single-line label that elides with '...' so right-side controls are never pushed off-screen."""

    def __init__(self, text: str, size: int = 12, bold: bool = False, color: str = "#F2F3F6", parent: QWidget | None = None) -> None:
        from winbar.theme import make_ui_font

        super().__init__(parent)
        self._full_text = text
        self._color = color
        self.setFont(make_ui_font(None, size, QFont.Weight.DemiBold if bold else QFont.Weight.Normal))
        self.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Preferred)
        self.setStyleSheet(f"color: {color}; background: transparent;")
        self.setMinimumWidth(40)
        self._update_elide()

    def set_full_text(self, text: str) -> None:
        self._full_text = text
        self._update_elide()

    def set_color(self, color: str) -> None:
        self._color = color
        self.setStyleSheet(f"color: {color}; background: transparent;")

    def resizeEvent(self, event) -> None:  # type: ignore[override]
        super().resizeEvent(event)
        self._update_elide()

    def _update_elide(self) -> None:
        w = max(20, self.width() - 2)
        fm = QFontMetrics(self.font())
        self.setText(fm.elidedText(self._full_text, Qt.TextElideMode.ElideRight, w))


class _SettingsSwitch(ToggleSwitch):
    """Accent-matched pill toggle for Settings so switches harmonize with segmented pills."""

    def __init__(self, checked: bool, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(checked, tokens, parent)
        self._pal = _build_palette(tokens)
        self.setFixedSize(40, 22)

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._pal = _build_palette(tokens)
        super().set_tokens(tokens)

    def set_palette_obj(self, pal: _SettingsPalette) -> None:
        self._pal = pal
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        pal = self._pal
        c_on = qcolor(pal.accent)
        c_off = qcolor(pal.toggle_off)
        t_clamped = max(0.0, min(1.0, self._pos))

        rect = QRectF(0.5, 0.5, self.width() - 1.0, self.height() - 1.0)
        r = rect.height() / 2.0
        track = QPainterPath()
        track.addRoundedRect(rect, r, r)
        p.fillPath(track, blend_colors(c_off, c_on, t_clamped))

        if not self.isEnabled():
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor(0, 0, 0, 60) if pal.is_dark else QColor(255, 255, 255, 110))
            p.drawPath(track)

        pad = 2.5
        base_d = rect.height() - pad * 2.0
        knob_w = base_d + (2.5 if self._pressed else 0.0)
        travel = rect.width() - pad * 2.0 - knob_w
        kx = rect.left() + pad + max(0.0, min(travel, travel * t_clamped))
        ky = rect.top() + pad

        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor(0, 0, 0, 56))
        p.drawRoundedRect(QRectF(kx, ky + 1.0, knob_w, base_d), base_d / 2.0, base_d / 2.0)
        p.setBrush(QColor("#FFFFFF"))
        p.drawRoundedRect(QRectF(kx, ky, knob_w, base_d), base_d / 2.0, base_d / 2.0)

        if self.hasFocus():
            p.setPen(QPen(qcolor(pal.accent), 1.5))
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.drawRoundedRect(rect.adjusted(-0.5, -0.5, 0.5, 0.5), r + 0.5, r + 0.5)
        p.end()


class _UnderlineSegment(QWidget):
    """PixelPerch-style segmented pill with raised active pill + crisp 2px accent underline."""

    valueChanged = pyqtSignal(str)

    def __init__(
        self,
        options: list[tuple[str, str]],
        selected_key: str,
        pal: _SettingsPalette,
        compact: bool = False,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._options = options
        self._selected = selected_key
        self._pal = pal
        self._compact = compact
        self._hover_idx = -1
        self._neutral = False
        self._rects: list[QRectF] = []
        self.setMouseTracking(True)
        self.setFocusPolicy(Qt.FocusPolicy.TabFocus)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setFixedHeight(28 if compact else 30)
        self._compute_min_width()

    def _compute_min_width(self) -> None:
        f = QFont()
        f.setPixelSize(11 if self._compact else 12)
        f.setWeight(QFont.Weight.DemiBold)
        fm = QFontMetrics(f)
        if len(self._options) == 2 and self._compact:
            self.setFixedWidth(104)
            return
        total = 6 + sum(max(36, fm.horizontalAdvance(label) + (14 if self._compact else 16)) for _k, label in self._options)
        self.setFixedWidth(total)

    def set_value(self, key: str, neutral: bool = False) -> None:
        self._selected = key
        self._neutral = neutral
        self.update()

    def set_palette_obj(self, pal: _SettingsPalette) -> None:
        self._pal = pal
        self.update()

    def set_tooltips(self, tips: dict[str, str]) -> None:
        self._tips = tips

    def mouseMoveEvent(self, event) -> None:  # type: ignore[override]
        pos = event.position()
        idx = -1
        for i, r in enumerate(self._rects):
            if r.contains(pos):
                idx = i
                break
        if idx != self._hover_idx:
            self._hover_idx = idx
            tips = getattr(self, "_tips", {})
            if 0 <= idx < len(self._options):
                k = self._options[idx][0]
                if k in tips:
                    self.setToolTip(tips[k])
            self.update()

    def leaveEvent(self, event) -> None:  # type: ignore[override]
        if self._hover_idx != -1:
            self._hover_idx = -1
            self.update()
        super().leaveEvent(event)

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        if not self.isEnabled() or event.button() != Qt.MouseButton.LeftButton:
            return
        pos = event.position()
        for i, r in enumerate(self._rects):
            if r.contains(pos):
                key = self._options[i][0]
                if self._neutral or key != self._selected:
                    self._selected = key
                    self._neutral = False
                    self.update()
                    self.valueChanged.emit(key)
                return

    def keyPressEvent(self, event) -> None:  # type: ignore[override]
        if not self.isEnabled():
            return
        keys = [k for k, _ in self._options]
        if not keys:
            return
        cur = keys.index(self._selected) if self._selected in keys else 0
        if event.key() in (Qt.Key.Key_Left, Qt.Key.Key_Up):
            nxt = keys[(cur - 1) % len(keys)]
            self.set_value(nxt)
            self.valueChanged.emit(nxt)
            event.accept()
            return
        if event.key() in (Qt.Key.Key_Right, Qt.Key.Key_Down):
            nxt = keys[(cur + 1) % len(keys)]
            self.set_value(nxt)
            self.valueChanged.emit(nxt)
            event.accept()
            return
        super().keyPressEvent(event)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        pal = self._pal
        enabled = self.isEnabled()

        outer = QRectF(0.5, 0.5, self.width() - 1.0, self.height() - 1.0)
        p.setPen(QPen(qcolor(pal.border), 1.0))
        p.setBrush(qcolor(pal.control_bg))
        p.drawRoundedRect(outer, 7.0, 7.0)

        n = len(self._options)
        if n == 0:
            p.end()
            return

        inner = outer.adjusted(2.5, 2.5, -2.5, -2.5)
        f = QFont()
        f.setPixelSize(11 if self._compact else 12)
        fm = QFontMetrics(f)
        if n == 2 and self._compact:
            widths = [inner.width() / 2.0, inner.width() / 2.0]
        else:
            pad_x = 16 if self._compact else 20
            raw_w = [max(40.0, float(fm.horizontalAdvance(lbl) + pad_x)) for _k, lbl in self._options]
            scale = inner.width() / sum(raw_w)
            widths = [w * scale for w in raw_w]

        self._rects = []
        x = inner.left()
        for i, ((key, label), w) in enumerate(zip(self._options, widths, strict=True)):
            r = QRectF(x, inner.top(), w, inner.height())
            self._rects.append(r)
            active = (not self._neutral) and (key == self._selected)
            hovered = enabled and (i == self._hover_idx) and not active

            if active:
                p.setPen(QPen(qcolor(pal.border_strong if enabled else pal.border), 1.0))
                fill = qcolor(pal.pill_active)
                if not enabled:
                    fill.setAlpha(140)
                p.setBrush(fill)
                p.drawRoundedRect(r, 5.0, 5.0)
                # Crisp 2px accent underline indicator (signature PixelPerch look)
                bar_col = qcolor(pal.accent if enabled else pal.fg_dim)
                bar_w = min(20.0, r.width() * 0.42)
                p.setPen(Qt.PenStyle.NoPen)
                p.setBrush(bar_col)
                p.drawRoundedRect(QRectF(r.center().x() - bar_w / 2.0, r.bottom() - 2.6, bar_w, 2.1), 1.0, 1.0)
            elif hovered:
                p.setPen(Qt.PenStyle.NoPen)
                p.setBrush(QColor(255, 255, 255, 16) if pal.is_dark else QColor(0, 0, 0, 12))
                p.drawRoundedRect(r, 5.0, 5.0)

            f.setWeight(QFont.Weight.DemiBold if active else QFont.Weight.Medium)
            p.setFont(f)
            if not enabled:
                tc = qcolor(pal.fg_dim)
            elif active:
                tc = qcolor(pal.fg)
            elif hovered:
                tc = qcolor(pal.fg)
            else:
                tc = qcolor(pal.fg_muted)
            p.setPen(tc)
            p.drawText(r.adjusted(0, -1, 0, -1 if active else 0), Qt.AlignmentFlag.AlignCenter, label)
            x += w

        if self.hasFocus():
            p.setPen(QPen(qcolor(pal.accent), 1.2))
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.drawRoundedRect(outer, 7.0, 7.0)
        p.end()


class _SideSegmented(_UnderlineSegment):
    """Compact Left | Right segmented position selector for Menu Bar widgets."""

    sideChanged = pyqtSignal(str)

    def __init__(self, side: str, enabled: bool, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        pal = _build_palette(tokens)
        super().__init__([("left", "Left"), ("right", "Right")], side, pal, compact=True, parent=parent)
        self.valueChanged.connect(self.sideChanged.emit)
        self.set_state(side, enabled)

    def set_state(self, side: str, enabled: bool) -> None:
        self.setEnabled(enabled)
        self.set_value(side, neutral=False)
        if not enabled:
            tip = "Enable this widget to change its menu bar side"
            self.set_tooltips({"left": tip, "right": tip})
        else:
            self.set_tooltips({
                "left": "Show on the left side of the menu bar",
                "right": "Show on the right side of the menu bar",
            })

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self.set_palette_obj(_build_palette(tokens))


class _GroupedCard(QFrame):
    """Studio charcoal / alabaster rounded card container."""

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


class _SidebarNavDelegate(QStyledItemDelegate):
    """Paints crisp high-contrast sidebar rows, semantic outline icons & group headers."""

    _HDR_H = 24
    _ITEM_H = 34

    def __init__(self, nav: _SidebarNav) -> None:
        super().__init__(nav)
        self._nav = nav

    def _header_for_row(self, row: int) -> str | None:
        return self._nav.visible_group_header(row)

    def sizeHint(self, option: QStyleOptionViewItem, index: QModelIndex) -> QSize:  # type: ignore[override]
        hdr = self._header_for_row(index.row())
        return QSize(192, self._ITEM_H + (self._HDR_H if hdr else 0))

    def paint(self, painter: QPainter, option: QStyleOptionViewItem, index: QModelIndex) -> None:  # type: ignore[override]
        hdr = self._header_for_row(index.row())
        pal = self._nav._pal
        painter.save()
        painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        painter.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)

        rect = QRectF(option.rect)
        if hdr:
            hdr_rect = QRectF(rect.left() + 12.0, rect.top() + 8.0, rect.width() - 18.0, 14.0)
            hf = QFont(option.font)
            hf.setPixelSize(11)
            hf.setWeight(QFont.Weight.DemiBold)
            hf.setLetterSpacing(QFont.SpacingType.AbsoluteSpacing, 0.7)
            painter.setFont(hf)
            painter.setPen(qcolor(pal.fg_dim))
            painter.drawText(hdr_rect, Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignVCenter, hdr)
            rect.setTop(rect.top() + self._HDR_H)

        pill = rect.adjusted(2.0, 2.0, -2.0, -2.0)
        selected = bool(option.state & QStyle.StateFlag.State_Selected)
        hovered = bool(option.state & QStyle.StateFlag.State_MouseOver)
        focused = bool(option.state & QStyle.StateFlag.State_HasFocus)

        if selected:
            painter.setPen(Qt.PenStyle.NoPen)
            painter.setBrush(qcolor(pal.nav_selected))
            painter.drawRoundedRect(pill, 7.0, 7.0)
            # Clean left accent indicator bar
            painter.setBrush(qcolor(pal.accent))
            painter.drawRoundedRect(QRectF(pill.left() + 2.0, pill.center().y() - 7.5, 3.0, 15.0), 1.5, 1.5)
        elif hovered:
            painter.setPen(Qt.PenStyle.NoPen)
            painter.setBrush(qcolor(pal.nav_hover))
            painter.drawRoundedRect(pill, 7.0, 7.0)

        if focused and not selected:
            painter.setPen(QPen(qcolor(pal.accent), 1.2))
            painter.setBrush(Qt.BrushStyle.NoBrush)
            painter.drawRoundedRect(pill.adjusted(0.5, 0.5, -0.5, -0.5), 7.0, 7.0)

        icon_name = self._nav._items[index.row()][1]
        icon_map = _NAV_ICON_COLORS_DARK if pal.is_dark else _NAV_ICON_COLORS_LIGHT
        icon_col = icon_map.get(icon_name, pal.accent if selected else pal.nav_text)
        pm = render_svg_pixmap(icon_name, icon_col, 15, 2.0)
        painter.drawPixmap(int(pill.left() + 13.0), int(pill.center().y() - 7.5), 15, 15, pm)

        text = str(index.data(Qt.ItemDataRole.DisplayRole) or "")
        badge_visible = index.row() in self._nav._badge_indices
        if text.endswith(" •"):
            text = text[:-2]
        tf = QFont(option.font)
        tf.setPixelSize(13)
        tf.setWeight(QFont.Weight.DemiBold if selected else QFont.Weight.Medium)
        painter.setFont(tf)
        painter.setPen(qcolor(pal.fg if (selected or hovered) else pal.nav_text))
        text_rect = QRectF(
            pill.left() + 36.0,
            pill.top(),
            pill.width() - (54.0 if badge_visible else 44.0),
            pill.height(),
        )
        painter.drawText(text_rect, Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignVCenter, text)

        if badge_visible:
            painter.setPen(Qt.PenStyle.NoPen)
            painter.setBrush(qcolor(pal.accent))
            painter.drawEllipse(QRectF(pill.right() - 16.0, pill.center().y() - 3.5, 7.0, 7.0))

        painter.restore()


class _SidebarNav(QListWidget):
    """Keyboard- and screen-reader-accessible grouped settings navigation."""

    pageChanged = pyqtSignal(int)

    def __init__(
        self,
        items: list[tuple[str, str]],
        tokens: MacThemeTokens,
        group_headers: dict[int, str] | None = None,
        keywords: dict[int, str] | None = None,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._items = items
        self._tokens = tokens
        self._pal = _build_palette(tokens)
        self._badge_indices: set[int] = set()
        self._group_headers: dict[int, str] = dict(group_headers or {})
        self._keywords: dict[int, str] = {k: v.lower() for k, v in (keywords or {}).items()}
        self._visible_hdr_cache: dict[int, str] = {}

        self.setAccessibleName("Settings pages")
        self.setMouseTracking(True)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.setVerticalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.setFrameShape(QListWidget.Shape.NoFrame)
        self.setItemDelegate(_SidebarNavDelegate(self))
        for label, _icon in items:
            self.addItem(label)
        self._recompute_headers_and_height()
        self.setCurrentRow(0)
        self.currentRowChanged.connect(self.pageChanged.emit)
        self.set_tokens(tokens)

    def _row_group(self, row: int) -> str | None:
        grp: str | None = None
        for start in sorted(self._group_headers):
            if start <= row:
                grp = self._group_headers[start]
        return grp

    def _recompute_headers_and_height(self) -> None:
        self._visible_hdr_cache.clear()
        seen_groups: set[str] = set()
        total_h = 8
        for i in range(self.count()):
            it = self.item(i)
            if it is None or it.isHidden():
                continue
            grp = self._row_group(i)
            add_hdr = False
            if grp and grp not in seen_groups:
                seen_groups.add(grp)
                self._visible_hdr_cache[i] = grp
                add_hdr = True
            h = _SidebarNavDelegate._ITEM_H + (_SidebarNavDelegate._HDR_H if add_hdr else 0)
            it.setSizeHint(QSize(192, h))
            total_h += h
        self.setFixedHeight(max(32, total_h))
        self.doItemsLayout()

    def visible_group_header(self, row: int) -> str | None:
        return self._visible_hdr_cache.get(row)

    def filter_items(self, query: str) -> int:
        q = query.strip().lower()
        visible = 0
        for i, (label, _icon) in enumerate(self._items):
            it = self.item(i)
            if it is None:
                continue
            hay = f"{label.lower()} {self._keywords.get(i, '')}"
            match = (not q) or (q in hay)
            it.setHidden(not match)
            if match:
                visible += 1
        self._recompute_headers_and_height()
        self.viewport().update()
        return visible

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self._tokens = tokens
        self._pal = _build_palette(tokens)
        self.setStyleSheet(
            "QListWidget { border: none; background: transparent; outline: none; padding: 0px; }"
            "QListWidget::item { background: transparent; border: none; }"
        )
        self.viewport().update()

    def set_current(self, index: int) -> None:
        blocked = self.blockSignals(True)
        self.setCurrentRow(index)
        self.blockSignals(blocked)
        self.viewport().update()

    def set_badge(self, index: int, visible: bool) -> None:
        if visible:
            self._badge_indices.add(index)
        else:
            self._badge_indices.discard(index)
        label = self._items[index][0]
        self.item(index).setText(label + (" •" if visible else ""))
        self.item(index).setToolTip("Update available" if visible else label)
        self.viewport().update()


class _ColorSwatch(QPushButton):
    """Minimal circular accent dot swatch."""

    def __init__(self, key: str, color_hex: str, label: str, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.accent_key = key
        self._color_hex = color_hex
        self.setCheckable(True)
        self.setToolTip(label)
        self.setAccessibleName(label)
        self.setFixedSize(24, 24)
        self.setCursor(Qt.CursorShape.PointingHandCursor)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        cx, cy = self.width() / 2.0, self.height() / 2.0
        col = qcolor(self._color_hex)
        if self.isChecked():
            p.setPen(QPen(QColor(255, 255, 255, 190), 2.0))
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.drawEllipse(QRectF(cx - 10, cy - 10, 20, 20))
        p.setPen(QPen(QColor(0, 0, 0, 48), 0.7))
        p.setBrush(col)
        p.drawEllipse(QRectF(cx - 7.5, cy - 7.5, 15, 15))
        if self.isChecked():
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor("#FFFFFF"))
            p.drawEllipse(QRectF(cx - 2.4, cy - 2.4, 4.8, 4.8))
        p.end()


class _MiniBarPreview(QWidget):
    """Realistic miniature desktop edge preview showing the exact bar layout."""

    def __init__(self, config: ConfigManager, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.config = config
        self.tokens = tokens
        self.setFixedHeight(84)

    def set_tokens(self, tokens: MacThemeTokens) -> None:
        self.tokens = tokens
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)
        t = self.tokens
        outer = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
        outer_path = QPainterPath()
        outer_path.addRoundedRect(outer, 10, 10)

        wallpaper = str(self.config.get("preview_wallpaper", "daylight"))
        wallpaper_colors = {
            "aurora": ("#0F2942", "#4B3F72", "#1B6B7A"),
            "midnight": ("#0A1020", "#1E2F4F", "#3B2660"),
            "sunset": ("#4A2C40", "#8C4A54", "#D0885B"),
            "ocean": ("#0A3E52", "#18647A", "#4C8FA6"),
            "daylight": ("#30475E", "#5A7D9A", "#9EB3C8"),
        }
        c0, c1, c2 = wallpaper_colors.get(wallpaper, wallpaper_colors["midnight"])
        backdrop = QLinearGradient(outer.topLeft(), outer.bottomRight())
        backdrop.setColorAt(0.0, QColor(c0))
        backdrop.setColorAt(0.55, QColor(c1))
        backdrop.setColorAt(1.0, QColor(c2))
        p.fillPath(outer_path, backdrop)

        p.save()
        p.setClipPath(outer_path)

        # Soft ambient glow to give realistic depth behind translucent bar
        glow = QRadialGradient(outer.width() * 0.72, outer.height() * 0.9, outer.width() * 0.45)
        gc = qcolor(t.accent_blue)
        gc.setAlpha(62 if t.is_dark else 42)
        glow.setColorAt(0.0, gc)
        glow.setColorAt(1.0, QColor(0, 0, 0, 0))
        p.fillRect(outer, glow)

        # Subtle mock app window at the bottom so docked vs floating reads instantly
        win_rect = QRectF(24, 42, self.width() - 48, 52)
        p.setPen(QPen(QColor(255, 255, 255, 34) if t.is_dark else QColor(0, 0, 0, 22), 1.0))
        p.setBrush(QColor(18, 20, 28, 175) if t.is_dark else QColor(255, 255, 255, 195))
        p.drawRoundedRect(win_rect, 8, 8)
        for i, dc in enumerate(("#FF5F57", "#FEBC2E", "#28C840")):
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor(dc))
            p.drawEllipse(QRectF(win_rect.left() + 12 + i * 11, win_rect.top() + 9, 6.5, 6.5))

        style = str(self.config.get("bar_style", "floating"))
        radius = 0.0 if style == "docked" else float(min(13, int(self.config.get("corner_radius", 10))))
        bar_bg = QColor(*t.bar_bg_rgb)
        bar_bg.setAlpha(224 if t.is_dark else 232)
        hair = QColor(255, 255, 255, 36) if t.is_dark else QColor(0, 0, 0, 24)
        ac = qcolor(t.accent_blue)
        bar_h = 28.0
        y = 0.0 if style == "docked" else 7.0

        layout_cfg = self.config.get("layout", {})
        left_raw = list(layout_cfg.get("left", []))
        right_raw = list(layout_cfg.get("right", []))
        has_clock = ("clock" in left_raw) or ("clock" in right_raw)
        left_ids = [w for w in left_raw if w != "clock"]
        right_ids = [w for w in right_raw if w != "clock"]

        # Center clock pill geometry (always dead-center!)
        cw = 112.0 if has_clock else 0.0
        cx = (self.width() - cw) / 2.0

        if style == "docked":
            p.fillRect(QRectF(0, 0, self.width(), bar_h), bar_bg)
            lg = QLinearGradient(0, bar_h, self.width(), bar_h)
            lg.setColorAt(0.0, QColor(ac.red(), ac.green(), ac.blue(), 0))
            lg.setColorAt(0.5, QColor(ac.red(), ac.green(), ac.blue(), 200))
            lg.setColorAt(1.0, QColor(ac.red(), ac.green(), ac.blue(), 0))
            p.setPen(QPen(lg, 1.4))
            p.drawLine(0, int(bar_h), self.width(), int(bar_h))
        elif style == "floating":
            r = QRectF(10, y, self.width() - 20, bar_h)
            p.setBrush(bar_bg)
            p.setPen(QPen(hair, 1))
            p.drawRoundedRect(r, min(radius, bar_h / 2.0), min(radius, bar_h / 2.0))
        else:
            if left_ids:
                lw = min(cx - 22.0, max(54.0, len(left_ids) * 28.0 + 34.0))
                p.setBrush(bar_bg)
                p.setPen(QPen(hair, 1))
                p.drawRoundedRect(QRectF(10, y, lw, bar_h), bar_h / 2.0, bar_h / 2.0)
            if has_clock:
                cbg = QColor(max(0, bar_bg.red() - 4), max(0, bar_bg.green() - 4), max(0, bar_bg.blue() - 2), 238 if t.is_dark else 242)
                cborder = QColor(ac.red(), ac.green(), ac.blue(), 110)
                p.setBrush(cbg)
                p.setPen(QPen(cborder, 1.0))
                p.drawRoundedRect(QRectF(cx, y, cw, bar_h), bar_h / 2.0, bar_h / 2.0)
            if right_ids:
                est_rw = 24.0
                for wid in right_ids:
                    est_rw += 44.0 if wid == "sys_stats" else (48.0 if wid == "control_center" else (36.0 if wid == "battery" else 22.0))
                rw = min(self.width() - (cx + cw) - 22.0, est_rw)
                p.setBrush(bar_bg)
                p.setPen(QPen(hair, 1))
                p.drawRoundedRect(QRectF(self.width() - rw - 10, y, rw, bar_h), bar_h / 2.0, bar_h / 2.0)

        cy = y + bar_h / 2.0
        f = QFont()
        f.setPixelSize(11)
        f.setWeight(QFont.Weight.DemiBold)
        p.setFont(f)

        # Left widgets
        x = 20.0
        if not left_ids:
            p.setPen(qcolor(t.fg_muted))
            p.drawText(QRectF(x, y, 70, bar_h), Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft, "Left empty")
        else:
            for wid in left_ids:
                if has_clock and x > cx - 22.0:
                    break
                if wid == "active_app":
                    p.setPen(Qt.PenStyle.NoPen)
                    p.setBrush(ac)
                    p.drawEllipse(QRectF(x, cy - 3.5, 7.0, 7.0))
                    x += 12
                    p.setPen(qcolor(t.fg))
                    p.drawText(QRectF(x, y, 42, bar_h), Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft, "Brave")
                    x += 38
                elif wid == "media":
                    p.setPen(Qt.PenStyle.NoPen)
                    p.setBrush(ac)
                    for i, bh in enumerate((5, 10, 7, 4)):
                        p.drawRoundedRect(QRectF(x + i * 3.5, cy + 5 - bh, 2.2, bh), 1, 1)
                    x += 18
                    p.drawEllipse(QRectF(x, cy - 5.5, 11.0, 11.0))
                    x += 18
                elif wid == "battery":
                    pm = render_battery_pixmap(84, t.fg, charging=True, dpr=2.0)
                    p.drawPixmap(int(x), int(cy - 8), 20, 16, pm)
                    x += 25
                else:
                    pm = render_svg_pixmap(WIDGET_CATALOG.get(wid, {}).get("icon", "overflow"), t.fg, 13, 2.0)
                    p.drawPixmap(int(x), int(cy - 6.5), 13, 13, pm)
                    x += 21

        # Always-centered Date & Time
        if has_clock:
            tf = QFont(f)
            tf.setPixelSize(11)
            tf.setWeight(QFont.Weight.DemiBold)
            p.setFont(tf)
            p.setPen(qcolor(t.fg))
            p.drawText(QRectF(cx + 6, y, 48, bar_h), Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignRight, "9:41")
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(ac)
            p.drawEllipse(QRectF(cx + 58, cy - 1.8, 3.6, 3.6))
            df = QFont(f)
            df.setPixelSize(11)
            df.setWeight(QFont.Weight.Normal)
            p.setFont(df)
            p.setPen(QColor("#B9BFDB" if t.is_dark else t.fg_muted))
            p.drawText(QRectF(cx + 65, y, 44, bar_h), Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft, "Sun 27")

        # Right widgets
        rx = self.width() - 20.0
        p.setFont(f)
        if not right_ids:
            p.setPen(qcolor(t.fg_muted))
            p.drawText(QRectF(rx - 76, y, 76, bar_h), Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignRight, "Right empty")
        else:
            for wid in reversed(right_ids):
                if has_clock and rx < cx + cw + 22.0:
                    break
                if wid == "battery":
                    rx -= 32
                    p.setPen(QPen(QColor(75, 214, 138, 90), 0.9))
                    p.setBrush(QColor(75, 214, 138, 42))
                    p.drawRoundedRect(QRectF(rx, cy - 8, 32, 16), 8, 8)
                    p.setPen(QColor("#8CF0B8" if t.is_dark else "#059669"))
                    bf = QFont(f)
                    bf.setPixelSize(10)
                    p.setFont(bf)
                    p.drawText(QRectF(rx, y, 32, bar_h), Qt.AlignmentFlag.AlignCenter, "80%")
                    p.setFont(f)
                    rx -= 8
                elif wid == "sys_stats":
                    for col_hex, span in (("#FFB45C", -260), ("#7FB4FF", -130)):
                        rx -= 12
                        rr = QRectF(rx, cy - 5.5, 11, 11)
                        p.setPen(QPen(QColor("#2C355F"), 1.8))
                        p.setBrush(Qt.BrushStyle.NoBrush)
                        p.drawEllipse(rr)
                        p.setPen(QPen(QColor(col_hex), 1.8, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
                        p.drawArc(rr, 90 * 16, span * 16)
                        rx -= 6
                    rx -= 4
                else:
                    pm = render_svg_pixmap(WIDGET_CATALOG.get(wid, {}).get("icon", "overflow"), t.fg, 13, 2.0)
                    rx -= 14
                    p.drawPixmap(int(rx), int(cy - 6.5), 13, 13, pm)
                    rx -= 9

        p.restore()
        p.setPen(QPen(QColor(255, 255, 255, 28) if t.is_dark else QColor(0, 0, 0, 22), 1.0))
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.drawPath(outer_path)
        p.end()


# ---------------------------------------------------------------------------
# Smooth Custom Drag-and-Drop Widget Organizer (NO QListWidget glitches!)
# ---------------------------------------------------------------------------
class _DragGrip(QWidget):
    """Crisp 6-dot drag handle using valid parsed colors."""

    def __init__(self, pal: _SettingsPalette, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._pal = pal
        self._enabled = True
        self._hovered = False
        self.setFixedSize(18, 32)
        self.setCursor(Qt.CursorShape.OpenHandCursor)
        self.setToolTip("Drag to reorder or move between Left, Right & Off")

    def set_drag_allowed(self, allowed: bool) -> None:
        self._enabled = allowed
        self.setCursor(Qt.CursorShape.OpenHandCursor if allowed else Qt.CursorShape.ArrowCursor)
        self.setToolTip(
            "Drag to reorder or move between Left, Right & Off"
            if allowed
            else "Clear search to reorder widgets"
        )
        self.update()

    def set_hovered(self, hovered: bool) -> None:
        if self._hovered != hovered:
            self._hovered = hovered
            self.update()

    def set_palette_obj(self, pal: _SettingsPalette) -> None:
        self._pal = pal
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        if not self._enabled:
            col = qcolor(self._pal.fg_dim)
            col.setAlpha(70)
        elif self._hovered:
            col = qcolor(self._pal.fg)
        else:
            col = qcolor(self._pal.fg_dim)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(col)
        cx, cy = self.width() / 2.0, self.height() / 2.0
        for dx in (-2.6, 2.6):
            for dy in (-5.0, 0.0, 5.0):
                p.drawEllipse(QRectF(cx + dx - 1.35, cy + dy - 1.35, 2.7, 2.7))
        p.end()


class _UnifiedWidgetRow(QFrame):
    """Elevated card row for a single Menu Bar widget — always visible, never clipped."""

    sideChanged = pyqtSignal(str, str)
    toggled = pyqtSignal(str, bool)
    dragStartRequested = pyqtSignal(str, QPoint, QPoint)  # wid, local_pos, global_pos
    contextRequested = pyqtSignal(str, QPoint)
    moveKeyRequested = pyqtSignal(str, int)

    def __init__(
        self,
        wid: str,
        side: str,
        enabled: bool,
        icon: QIcon,
        tokens: MacThemeTokens,
        pal: _SettingsPalette,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self.wid = wid
        self._side = side
        self._enabled = enabled
        self._tokens = tokens
        self._pal = pal
        self._hovered = False
        self._drag_ghost_source = False
        self._drag_allowed = True
        self._press_pos: QPoint | None = None
        self._press_global: QPoint | None = None

        self.setObjectName("widgetCard")
        self.setFixedHeight(58)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.setMouseTracking(True)
        self.setContextMenuPolicy(Qt.ContextMenuPolicy.CustomContextMenu)
        self.customContextMenuRequested.connect(
            lambda pos: self.contextRequested.emit(self.wid, self.mapToGlobal(pos))
        )

        meta = WIDGET_CATALOG.get(wid, {"label": wid, "desc": ""})
        h = QHBoxLayout(self)
        h.setContentsMargins(10, 8, 16, 8)
        h.setSpacing(10)

        self.grip = _DragGrip(pal)
        h.addWidget(self.grip)

        self.icon_lbl = QLabel()
        self.icon_lbl.setFixedSize(32, 32)
        self.icon_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.icon_lbl.setPixmap(icon.pixmap(15, 15))
        h.addWidget(self.icon_lbl)

        text_col = QVBoxLayout()
        text_col.setSpacing(1)
        text_col.setContentsMargins(2, 0, 4, 0)

        self.name_lbl = _lbl(meta.get("label", wid), 13, bold=True)
        self.name_lbl.setObjectName("widgetName")
        text_col.addWidget(self.name_lbl)

        self.desc_lbl = _ElidedLabel(meta.get("desc", ""), 11, bold=False, color=pal.fg_muted)
        self.desc_lbl.setToolTip(meta.get("desc", ""))
        text_col.addWidget(self.desc_lbl)
        h.addLayout(text_col, 1)

        self.side_seg = _SideSegmented(side, enabled, tokens)
        self.side_seg.sideChanged.connect(lambda s: self.sideChanged.emit(self.wid, s))
        if wid == "clock":
            self.side_seg.hide()
            self.center_badge = QLabel("Center")
            self.center_badge.setFixedSize(104, 28)
            self.center_badge.setAlignment(Qt.AlignmentFlag.AlignCenter)
            self.center_badge.setToolTip("Date & Time is always displayed dead-center on the top bar")
            h.addWidget(self.center_badge)
        else:
            self.center_badge = None
            h.addWidget(self.side_seg)

        state_wrap = QHBoxLayout()
        state_wrap.setSpacing(8)
        state_wrap.setContentsMargins(4, 0, 0, 0)
        self.state_lbl = QLabel("On" if enabled else "Off")
        self.state_lbl.setFixedWidth(22)
        self.state_lbl.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
        state_wrap.addWidget(self.state_lbl)

        self.toggle = _SettingsSwitch(enabled, tokens)
        self.toggle.set_palette_obj(pal)
        self.toggle.setAccessibleName(f"Enable {meta.get('label', wid)}")
        self.toggle.setToolTip("Show or hide this widget in the menu bar")
        self.toggle.toggled.connect(lambda ch: self.toggled.emit(self.wid, ch))
        state_wrap.addWidget(self.toggle)
        h.addLayout(state_wrap)

        self._apply_visuals()

    def set_state(self, side: str, enabled: bool) -> None:
        self._side = side
        self._enabled = enabled
        self.side_seg.set_state(side, enabled)
        self.state_lbl.setText("On" if enabled else "Off")
        if self.toggle.isChecked() != enabled:
            self.toggle.blockSignals(True)
            self.toggle.setChecked(enabled, animate=True)
            self.toggle.blockSignals(False)
        self._apply_visuals()

    def set_drag_allowed(self, allowed: bool) -> None:
        self._drag_allowed = allowed
        self.grip.set_drag_allowed(allowed)

    def set_drag_ghost_source(self, active: bool) -> None:
        self._drag_ghost_source = active
        self.update()

    def set_tokens(self, tokens: MacThemeTokens, icon: QIcon) -> None:
        self._tokens = tokens
        self._pal = _build_palette(tokens)
        self.grip.set_palette_obj(self._pal)
        self.icon_lbl.setPixmap(icon.pixmap(15, 15))
        self.side_seg.set_palette_obj(self._pal)
        self.toggle.set_palette_obj(self._pal)
        self._apply_visuals()

    def _apply_visuals(self) -> None:
        pal = self._pal
        self.name_lbl.setStyleSheet(f"color: {pal.fg if self._enabled else pal.fg_muted}; background: transparent;")
        self.desc_lbl.set_color(pal.fg_muted if self._enabled else pal.fg_dim)
        self.state_lbl.setStyleSheet(
            f"color: {pal.fg_muted if self._enabled else pal.fg_dim}; "
            "font-size: 12px; font-weight: 500; background: transparent;"
        )
        icon_bg = pal.card_selected if self._enabled else pal.control_bg
        self.icon_lbl.setStyleSheet(
            f"background: {icon_bg}; border-radius: 8px; border: 1px solid {pal.border};"
        )
        if getattr(self, "center_badge", None) is not None:
            col = pal.accent if self._enabled else pal.fg_dim
            self.center_badge.setStyleSheet(
                f"background: {pal.control_bg}; color: {col}; border: 1px solid {pal.border_strong}; "
                "border-radius: 7px; font-size: 11px; font-weight: 600;"
            )
        self.update()

    def enterEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = True
        self.grip.set_hovered(True)
        self.update()
        super().enterEvent(event)

    def leaveEvent(self, event) -> None:  # type: ignore[override]
        self._hovered = False
        self.grip.set_hovered(False)
        self.update()
        super().leaveEvent(event)

    def mousePressEvent(self, event) -> None:  # type: ignore[override]
        if event.button() == Qt.MouseButton.LeftButton and self._drag_allowed:
            child = self.childAt(event.position().toPoint())
            # Do not steal clicks from the segmented control or toggle switch
            if child is None or (
                child is not self.side_seg
                and not self.side_seg.isAncestorOf(child)
                and child is not self.toggle
            ):
                self._press_pos = event.position().toPoint()
                self._press_global = event.globalPosition().toPoint()
                self.setFocus(Qt.FocusReason.MouseFocusReason)
        super().mousePressEvent(event)

    def mouseMoveEvent(self, event) -> None:  # type: ignore[override]
        if (
            self._press_pos is not None
            and self._press_global is not None
            and self._drag_allowed
            and (event.buttons() & Qt.MouseButton.LeftButton)
        ):
            delta = event.position().toPoint() - self._press_pos
            if delta.manhattanLength() >= 6:
                local_pt, global_pt = self._press_pos, self._press_global
                self._press_pos = None
                self._press_global = None
                self.dragStartRequested.emit(self.wid, local_pt, global_pt)
                return
        super().mouseMoveEvent(event)

    def mouseReleaseEvent(self, event) -> None:  # type: ignore[override]
        self._press_pos = None
        self._press_global = None
        super().mouseReleaseEvent(event)

    def keyPressEvent(self, event) -> None:  # type: ignore[override]
        if event.modifiers() & Qt.KeyboardModifier.AltModifier:
            if event.key() == Qt.Key.Key_Up:
                self.moveKeyRequested.emit(self.wid, -1)
                event.accept()
                return
            if event.key() == Qt.Key.Key_Down:
                self.moveKeyRequested.emit(self.wid, 1)
                event.accept()
                return
        super().keyPressEvent(event)

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        pal = self._pal
        r = QRectF(0.5, 0.5, self.width() - 1.0, self.height() - 1.0)
        if self._drag_ghost_source:
            pen = QPen(qcolor(pal.accent), 1.4, Qt.PenStyle.DashLine)
            p.setPen(pen)
            bg = qcolor(pal.control_bg)
            bg.setAlpha(120)
            p.setBrush(bg)
            p.drawRoundedRect(r, 10.0, 10.0)
            p.end()
            return

        fill = qcolor(pal.card_hover if self._hovered else pal.card)
        if not self._enabled and not self._hovered:
            fill = blend_colors(qcolor(pal.bg), qcolor(pal.card), 0.72)
        border = qcolor(pal.accent if self.hasFocus() else (pal.border_strong if self._hovered else pal.border))
        p.setPen(QPen(border, 1.0))
        p.setBrush(fill)
        p.drawRoundedRect(r, 10.0, 10.0)
        p.end()


class _DropLineOverlay(QWidget):
    """Crisp glowing 2.5px insertion line with circular end-caps drawn over the widget board."""

    def __init__(self, pal: _SettingsPalette, parent: QWidget) -> None:
        super().__init__(parent)
        self._pal = pal
        self._y = -1
        self.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground, True)
        self.hide()

    def set_palette_obj(self, pal: _SettingsPalette) -> None:
        self._pal = pal
        self.update()

    def show_at(self, y: int) -> None:
        self._y = y
        self.setGeometry(0, 0, self.parentWidget().width(), self.parentWidget().height())
        self.raise_()
        self.show()
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        if self._y < 0:
            return
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        ac = qcolor(self._pal.accent)
        glow = QColor(ac)
        glow.setAlpha(65)
        y = float(self._y)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(glow)
        p.drawRoundedRect(QRectF(8, y - 3.5, self.width() - 16, 7.0), 3.5, 3.5)
        p.setBrush(ac)
        p.drawRoundedRect(QRectF(12, y - 1.25, self.width() - 24, 2.5), 1.25, 1.25)
        p.drawEllipse(QRectF(6, y - 4.0, 8.0, 8.0))
        p.drawEllipse(QRectF(self.width() - 14, y - 4.0, 8.0, 8.0))
        p.end()


class _SectionDropSlot(QFrame):
    """Subtle dashed drop hint rendered when a section has zero widgets."""

    def __init__(self, zone: str, text: str, pal: _SettingsPalette, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.zone = zone
        self._text = text
        self._pal = pal
        self.setFixedHeight(46)

    def set_palette_obj(self, pal: _SettingsPalette) -> None:
        self._pal = pal
        self.update()

    def paintEvent(self, event) -> None:  # type: ignore[override]
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        r = QRectF(0.5, 0.5, self.width() - 1.0, self.height() - 1.0)
        p.setPen(QPen(qcolor(self._pal.border_strong), 1.1, Qt.PenStyle.DashLine))
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.drawRoundedRect(r, 10.0, 10.0)
        f = QFont()
        f.setPixelSize(11)
        p.setFont(f)
        p.setPen(qcolor(self._pal.fg_dim))
        p.drawText(r, Qt.AlignmentFlag.AlignCenter, self._text)
        p.end()


class _WidgetBoard(QWidget):
    """Pure-Qt drag-and-drop board with Left / Right / Off sections & zero-rebuild updates."""

    rowDropped = pyqtSignal(str, str, int)  # wid, target_zone, index_within_zone
    rowReordered = pyqtSignal(list)  # full flat wid order (used by Alt+Up/Down)

    _ZONE_META: tuple[tuple[str, str, str], ...] = (
        ("left", "LEFT SIDE", "Drop a widget here for the Left side"),
        ("right", "RIGHT SIDE", "Drop a widget here for the Right side"),
        ("disabled", "OFF", "Drop a widget here to hide it from the menu bar"),
    )

    def __init__(self, pal: _SettingsPalette, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._pal = pal
        self._scroll_area: QScrollArea | None = None
        self._drag_allowed = True
        self._zone_rows: dict[str, list[_UnifiedWidgetRow]] = {z: [] for z, _, _ in self._ZONE_META}
        self._section_headers: dict[str, QWidget] = {}
        self._section_counts: dict[str, QLabel] = {}
        self._section_slots: dict[str, _SectionDropSlot] = {}
        self._all_rows: dict[str, _UnifiedWidgetRow] = {}
        self._active_tab = "all"
        self._search_text = ""

        # Active drag state
        self._dragging_wid: str | None = None
        self._drag_grab_offset = QPoint(0, 0)
        self._drag_ghost: QLabel | None = None
        self._drop_target: tuple[str, int, int] | None = None  # (zone, idx_in_zone, line_y)
        self._drop_line = _DropLineOverlay(pal, self)
        self._auto_scroll_timer = QTimer(self)
        self._auto_scroll_timer.setInterval(16)
        self._auto_scroll_timer.timeout.connect(self._auto_scroll_step)
        self._auto_scroll_delta = 0

        self._v = QVBoxLayout(self)
        self._v.setContentsMargins(0, 0, 0, 0)
        self._v.setSpacing(6)

    def set_scroll_area(self, area: QScrollArea) -> None:
        self._scroll_area = area

    def set_palette_obj(self, pal: _SettingsPalette) -> None:
        self._pal = pal
        self._drop_line.set_palette_obj(pal)
        for lbl in self._section_counts.values():
            lbl.setStyleSheet(
                f"background: {pal.control_bg}; color: {pal.fg_muted}; "
                f"border: 1px solid {pal.border}; border-radius: 8px; padding: 1px 7px; font-size: 11px; font-weight: 600;"
            )
        for slot in self._section_slots.values():
            slot.set_palette_obj(pal)
        for hdr in self._section_headers.values():
            title_lbl = hdr.findChild(QLabel, "zoneTitle")
            if title_lbl is not None:
                title_lbl.setStyleSheet(
                    f"color: {pal.fg_dim}; font-size: 11px; font-weight: 700; letter-spacing: 0.6px; background: transparent;"
                )

    def widget_ids(self) -> list[str]:
        out: list[str] = []
        for z, _, _ in self._ZONE_META:
            for r in self._zone_rows[z]:
                out.append(r.wid)
        return out

    def count(self) -> int:
        return len(self._all_rows)

    def set_drag_allowed(self, allowed: bool) -> None:
        self._drag_allowed = allowed
        for r in self._all_rows.values():
            r.set_drag_allowed(allowed)

    def set_tab(self, tab: str) -> None:
        self._active_tab = tab
        self._apply_visibility()

    def set_search(self, query: str) -> int:
        self._search_text = query.strip().lower()
        self.set_drag_allowed(not self._search_text)
        return self._apply_visibility()

    def rebuild(self, grouped_rows: dict[str, list[_UnifiedWidgetRow]]) -> None:
        self._cancel_drag()
        while self._v.count():
            item = self._v.takeAt(0)
            w = item.widget()
            if w is not None and w is not self._drop_line:
                w.setParent(None)
                w.deleteLater()

        self._zone_rows = {z: [] for z, _, _ in self._ZONE_META}
        self._section_headers.clear()
        self._section_counts.clear()
        self._section_slots.clear()
        self._all_rows.clear()

        for z, title, empty_text in self._ZONE_META:
            rows = grouped_rows.get(z, [])
            hdr = QWidget()
            hdr.setStyleSheet("background: transparent;")
            hl = QHBoxLayout(hdr)
            hl.setContentsMargins(6, 12 if self._v.count() > 0 else 4, 6, 2)
            hl.setSpacing(8)
            tl = QLabel(title)
            tl.setObjectName("zoneTitle")
            tl.setStyleSheet(
                f"color: {self._pal.fg_dim}; font-size: 11px; font-weight: 700; "
                "letter-spacing: 0.6px; background: transparent;"
            )
            hl.addWidget(tl)
            cnt = QLabel(str(len(rows)))
            cnt.setStyleSheet(
                f"background: {self._pal.control_bg}; color: {self._pal.fg_muted}; "
                f"border: 1px solid {self._pal.border}; border-radius: 8px; padding: 1px 7px; font-size: 11px; font-weight: 600;"
            )
            hl.addWidget(cnt)
            hl.addStretch(1)

            self._section_headers[z] = hdr
            self._section_counts[z] = cnt
            self._v.addWidget(hdr)

            for r in rows:
                r.set_drag_allowed(self._drag_allowed)
                r.dragStartRequested.connect(self._begin_drag)
                self._zone_rows[z].append(r)
                self._all_rows[r.wid] = r
                self._v.addWidget(r)

            slot = _SectionDropSlot(z, empty_text, self._pal)
            self._section_slots[z] = slot
            self._v.addWidget(slot)

        self._apply_visibility()

    def sync_layout_in_place(self, grouped_ids: dict[str, list[str]]) -> bool:
        """Reorder existing row widgets atomically without destroying them (zero shake / lag!)."""
        if not self._section_headers:
            return False
        wanted = {wid for z, _, _ in self._ZONE_META for wid in grouped_ids.get(z, [])}
        if wanted != set(self._all_rows.keys()):
            return False

        # Preserve outer scroll offset so toggling never jumps or shakes the page
        sb = self._scroll_area.verticalScrollBar() if self._scroll_area is not None else None
        scroll_val = sb.value() if sb is not None else 0

        self.setUpdatesEnabled(False)
        try:
            self._zone_rows = {z: [] for z, _, _ in self._ZONE_META}
            desired_widgets: list[QWidget] = []
            for z, _, _ in self._ZONE_META:
                desired_widgets.append(self._section_headers[z])
                for wid in grouped_ids.get(z, []):
                    row = self._all_rows[wid]
                    self._zone_rows[z].append(row)
                    desired_widgets.append(row)
                desired_widgets.append(self._section_slots[z])

            # Check if layout order already matches
            current_widgets = [self._v.itemAt(i).widget() for i in range(self._v.count())]
            if current_widgets != desired_widgets:
                while self._v.count():
                    self._v.takeAt(0)
                for w in desired_widgets:
                    self._v.addWidget(w)

            self._apply_visibility()
        finally:
            self.setUpdatesEnabled(True)
            if sb is not None and sb.value() != scroll_val:
                sb.setValue(scroll_val)
        return True

    def _apply_visibility(self) -> int:
        q = self._search_text
        total_visible = 0
        for z, _, _ in self._ZONE_META:
            rows = self._zone_rows[z]
            tab_ok = (self._active_tab == "all") or (self._active_tab == z)
            vis_count = 0
            for r in rows:
                meta = WIDGET_CATALOG.get(r.wid, {"label": r.wid, "desc": ""})
                hay = f"{meta.get('label', '').lower()} {meta.get('desc', '').lower()}"
                match = tab_ok and ((not q) or (q in hay))
                if (not r.isHidden()) != match:
                    r.setVisible(match)
                if match:
                    vis_count += 1
                    total_visible += 1

            show_hdr = tab_ok and (vis_count > 0 or not q)
            if (not self._section_headers[z].isHidden()) != show_hdr:
                self._section_headers[z].setVisible(show_hdr)
            self._section_counts[z].setText(str(vis_count if q else len(rows)))
            show_slot = show_hdr and (vis_count == 0) and (not q)
            if (not self._section_slots[z].isHidden()) != show_slot:
                self._section_slots[z].setVisible(show_slot)
        return total_visible

    def move_row(self, row_idx: int, delta: int) -> bool:
        ids = self.widget_ids()
        target = row_idx + delta
        if row_idx < 0 or row_idx >= len(ids) or target < 0 or target >= len(ids):
            return False
        ids[row_idx], ids[target] = ids[target], ids[row_idx]
        self.rowReordered.emit(ids)
        return True

    def move_wid_delta(self, wid: str, delta: int) -> bool:
        if not self._drag_allowed:
            return False
        ids = self.widget_ids()
        if wid not in ids:
            return False
        return self.move_row(ids.index(wid), delta)

    # ---- Smooth pointer drag-and-drop with floating card ghost ----
    def _begin_drag(self, wid: str, local_pos: QPoint, global_pos: QPoint) -> None:
        if not self._drag_allowed or wid not in self._all_rows:
            return
        row = self._all_rows[wid]
        self._dragging_wid = wid
        self._drag_grab_offset = local_pos

        # Floating crisp snapshot of the dragged card
        pm = row.grab()
        ghost = QLabel(self.window())
        ghost.setPixmap(pm)
        ghost.setFixedSize(row.size())
        ghost.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents, True)
        ghost.setStyleSheet(
            f"border: 1.5px solid {self._pal.accent}; border-radius: 10px; background: {self._pal.card_hover};"
        )
        ghost_pos = self.window().mapFromGlobal(global_pos) - self._drag_grab_offset
        ghost.move(ghost_pos)
        ghost.show()
        ghost.raise_()
        self._drag_ghost = ghost

        row.set_drag_ghost_source(True)
        QApplication.setOverrideCursor(Qt.CursorShape.ClosedHandCursor)
        QApplication.instance().installEventFilter(self)
        self._update_drop_target(global_pos)

    def _compute_drop_target(self, board_y: int) -> tuple[str, int, int] | None:
        visible_zones = [
            z for z, _, _ in self._ZONE_META if self._section_headers[z].isVisible()
        ]
        if not visible_zones:
            return None

        best: tuple[str, int, int] | None = None
        for z in visible_zones:
            hdr = self._section_headers[z]
            rows = [r for r in self._zone_rows[z] if r.isVisible()]
            hdr_bottom = hdr.y() + hdr.height()
            if not rows:
                slot = self._section_slots[z]
                zone_bottom = slot.y() + slot.height() + 8
                if board_y <= zone_bottom or z == visible_zones[-1]:
                    best = (z, 0, slot.y() + slot.height() // 2)
                    break
                continue

            zone_bottom = rows[-1].y() + rows[-1].height() + 10
            if board_y < hdr_bottom:
                best = (z, 0, rows[0].y() - 3)
                break
            if board_y <= zone_bottom or z == visible_zones[-1]:
                idx = len(rows)
                line_y = rows[-1].y() + rows[-1].height() + 3
                for i, r in enumerate(rows):
                    if board_y < r.y() + r.height() / 2.0:
                        idx = i
                        line_y = r.y() - 3
                        break
                best = (z, idx, line_y)
                break
        return best

    def _update_drop_target(self, global_pos: QPoint) -> None:
        if self._drag_ghost is not None:
            gpos = self.window().mapFromGlobal(global_pos) - self._drag_grab_offset
            # Lock horizontal drift slightly so dragging feels anchored & crisp
            board_x = self.mapTo(self.window(), QPoint(0, 0)).x()
            self._drag_ghost.move(board_x, gpos.y())

        board_y = self.mapFromGlobal(global_pos).y()
        target = self._compute_drop_target(board_y)
        self._drop_target = target
        if target is not None:
            self._drop_line.show_at(target[2])
        else:
            self._drop_line.hide()

        # Edge auto-scroll in outer QScrollArea
        self._auto_scroll_delta = 0
        if self._scroll_area is not None:
            vp = self._scroll_area.viewport()
            vy = vp.mapFromGlobal(global_pos).y()
            margin = 44
            if vy < margin:
                self._auto_scroll_delta = -max(4, int((margin - vy) * 0.35))
            elif vy > vp.height() - margin:
                self._auto_scroll_delta = max(4, int((vy - (vp.height() - margin)) * 0.35))
        if self._auto_scroll_delta != 0:
            if not self._auto_scroll_timer.isActive():
                self._auto_scroll_timer.start()
        else:
            self._auto_scroll_timer.stop()

    def _auto_scroll_step(self) -> None:
        if self._scroll_area is None or self._auto_scroll_delta == 0:
            self._auto_scroll_timer.stop()
            return
        sb = self._scroll_area.verticalScrollBar()
        sb.setValue(sb.value() + self._auto_scroll_delta)

    def _finish_drag(self) -> None:
        wid = self._dragging_wid
        target = self._drop_target
        self._cancel_drag()
        if wid and target is not None:
            zone, idx, _y = target
            self.rowDropped.emit(wid, zone, idx)

    def _cancel_drag(self) -> None:
        self._auto_scroll_timer.stop()
        self._auto_scroll_delta = 0
        if self._dragging_wid is not None:
            QApplication.instance().removeEventFilter(self)
            QApplication.restoreOverrideCursor()
            row = self._all_rows.get(self._dragging_wid)
            if row is not None and not sip.isdeleted(row):
                row.set_drag_ghost_source(False)
        self._dragging_wid = None
        self._drop_target = None
        self._drop_line.hide()
        if self._drag_ghost is not None:
            self._drag_ghost.hide()
            self._drag_ghost.deleteLater()
            self._drag_ghost = None

    def eventFilter(self, obj, event) -> bool:  # type: ignore[override]
        if self._dragging_wid is not None:
            et = event.type()
            if et == QEvent.Type.MouseMove:
                self._update_drop_target(event.globalPosition().toPoint())
                return True
            if et == QEvent.Type.MouseButtonRelease:
                self._finish_drag()
                return True
            if et == QEvent.Type.KeyPress and event.key() == Qt.Key.Key_Escape:
                self._cancel_drag()
                return True
        return super().eventFilter(obj, event)


# ---------------------------------------------------------------------------
# Main Settings Window
# ---------------------------------------------------------------------------
class SettingsWindow(QWidget):
    """Refined two-panel Settings window for WinBar."""

    _index_rebuilt = pyqtSignal(int)
    _dl_progress = pyqtSignal(int, int)
    _dl_finished = pyqtSignal(object, str)

    _PRESETS: tuple[tuple[str, str, dict[str, list[str]]], ...] = (
        (
            "Win11 Tray",
            "Balanced tray & status",
            {
                "left": ["user", "active_app", "media"],
                "right": ["sys_stats", "search", "control_center", "clock"],
                "disabled": ["timer", "notes", "clipboard", "screenshot", "weather"],
            },
        ),
        (
            "Compact",
            "Essential status icons",
            {
                "left": ["active_app"],
                "right": ["control_center", "clock"],
                "disabled": ["user", "media", "sys_stats", "search", "screenshot", "clipboard", "timer", "notes", "weather"],
            },
        ),
        (
            "Minimal",
            "Clean & distraction-free",
            {
                "left": ["active_app"],
                "right": ["clock"],
                "disabled": ["control_center", "search", "screenshot", "clipboard", "timer", "notes", "weather", "user", "media", "sys_stats"],
            },
        ),
        (
            "Work",
            "Focus & system stats",
            {
                "left": ["active_app", "user"],
                "right": ["sys_stats", "search", "control_center", "clock"],
                "disabled": ["screenshot", "clipboard", "timer", "notes", "weather", "media"],
            },
        ),
        (
            "Media",
            "Now Playing front & center",
            {
                "left": ["active_app", "media"],
                "right": ["search", "control_center", "clock"],
                "disabled": ["user", "sys_stats", "screenshot", "clipboard", "timer", "notes", "weather"],
            },
        ),
    )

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
        self._pal = _build_palette(self.tokens)
        self._index_rebuilt.connect(self._on_index_rebuilt)
        self._dl_progress.connect(self._on_dl_progress)
        self._dl_finished.connect(self._on_dl_finished)
        self._syncing_lists = False
        self._unified_order: list[str] = []
        self._widget_zone: dict[str, str] = {}
        self._widget_enabled: dict[str, bool] = {}
        self._unified_rows: dict[str, _UnifiedWidgetRow] = {}
        self._preset_buttons: dict[str, tuple[QPushButton, dict[str, list[str]]]] = {}
        self._switches: list[ToggleSwitch] = []
        self._state_labels: list[tuple[ToggleSwitch, QLabel]] = []
        self._sliders: list[PrecisionSlider] = []
        self._cards: list[_GroupedCard] = []
        self._themed_buttons: list[QPushButton] = []
        self._seg_controls: list[_UnderlineSegment] = []
        self._prev_layout: dict[str, list[str]] | None = None
        self._drag_hint_lbl: _ElidedLabel | None = None

        self.setWindowTitle("WinBar Settings")
        self.setWindowIcon(app_logo_icon(self._pal.fg, 24))
        self.resize(980, 700)
        self.setMinimumSize(780, 520)
        self.setWindowFlags(self.windowFlags() | Qt.WindowType.WindowStaysOnTopHint)

        outer = QHBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        outer.setSpacing(0)

        # Left sidebar (224px): Branding, Search, Grouped Nav, Version
        self._sidebar = QWidget()
        self._sidebar.setObjectName("sidebar")
        self._sidebar.setFixedWidth(224)
        sb = QVBoxLayout(self._sidebar)
        sb.setContentsMargins(14, 18, 14, 14)
        sb.setSpacing(12)

        brand_row = QHBoxLayout()
        brand_row.setContentsMargins(6, 0, 4, 2)
        brand_row.setSpacing(10)
        self._brand_icon = QLabel()
        self._brand_icon.setFixedSize(28, 28)
        self._brand_icon.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self._brand_icon.setPixmap(app_logo_icon(self._pal.fg, 24).pixmap(24, 24))
        brand_row.addWidget(self._brand_icon)
        brand_col = QVBoxLayout()
        brand_col.setSpacing(1)
        brand_col.setContentsMargins(0, 0, 0, 0)
        brand_col.addWidget(_lbl("WinBar", 14, bold=True))
        brand_col.addWidget(_lbl("Settings", 11, muted=True))
        brand_row.addLayout(brand_col, 1)
        sb.addLayout(brand_row)

        self._settings_search = QLineEdit()
        self._settings_search.setObjectName("sidebarSearch")
        self._settings_search.setPlaceholderText("Search settings…")
        self._settings_search.setClearButtonEnabled(True)
        self._settings_search.setAccessibleName("Search settings pages")
        self._settings_search.textChanged.connect(self._on_settings_search)
        sb.addWidget(self._settings_search)

        nav_items = [
            ("Menu Bar", "control_center"),
            ("Taskbar", "app_window"),
            ("Appearance", "palette"),
            ("Date & Time", "clock"),
            ("Widgets", "widgets_icon"),
            ("General", "settings"),
            ("Updates", "repeat"),
            ("About", "info"),
        ]
        nav_groups = {0: "PERSONALIZATION", 5: "SYSTEM"}
        nav_keywords = {
            0: "widgets icons layout order left right preset bar tray drag",
            1: "windows alignment size auto-hide search trim pill clock task view chat",
            2: "theme dark light accent color blur glass opacity radius font motion monitor wallpaper",
            3: "clock 24h weekday date seconds format time",
            4: "media now playing music battery weather clipboard spotlight hotkey search",
            5: "startup login fullscreen reserve space config export import backup",
            6: "release github check download install version auto",
            7: "version memory ram python diagnostics info log",
        }
        self._nav = _SidebarNav(nav_items, self.tokens, group_headers=nav_groups, keywords=nav_keywords)
        self._nav.set_badge(6, available_update is not None)
        self._nav.pageChanged.connect(self._switch_page)
        sb.addWidget(self._nav)

        self._nav_empty_lbl = _lbl("No matching pages", 11, muted=True)
        self._nav_empty_lbl.setContentsMargins(10, 4, 0, 0)
        self._nav_empty_lbl.hide()
        sb.addWidget(self._nav_empty_lbl)

        sb.addStretch()

        sb_div = QFrame()
        sb_div.setObjectName("rowDivider")
        sb_div.setFixedHeight(1)
        sb.addWidget(sb_div)
        ver_lbl = _lbl(f"WinBar  v{__version__}", 11, dim=True)
        ver_lbl.setContentsMargins(6, 2, 0, 0)
        sb.addWidget(ver_lbl)
        outer.addWidget(self._sidebar)

        # Right main content pane
        self._right = QWidget()
        self._right.setObjectName("rightPane")
        rl = QVBoxLayout(self._right)
        rl.setContentsMargins(32, 24, 24, 16)
        rl.setSpacing(10)

        self._save_error = QLabel()
        self._save_error.setWordWrap(True)
        self._save_error.setStyleSheet(f"color: {self._pal.status_err}; background: transparent;")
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
        self._stack.addWidget(self._build_updates_page())
        self._stack.addWidget(self._build_about_page())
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
        self._nav.setFocus()

    def _show_save_error(self, message: str) -> None:
        self._save_error.setText(message + " Changes are not saved; retry after resolving the problem.")
        self._save_error.show()

    def showEvent(self, event) -> None:  # type: ignore[override]
        super().showEvent(event)
        apply_window_chrome(int(self.winId()), self._pal.is_dark, _hex_to_rgb(self._pal.bg), backdrop="none")
        self._refresh_ram()

    def select_page(self, idx: int) -> None:
        self._nav.set_current(idx)
        self._switch_page(idx)

    def _on_settings_search(self, text: str) -> None:
        count = self._nav.filter_items(text)
        self._nav_empty_lbl.setVisible(count == 0)

    def _switch_page(self, idx: int) -> None:
        self._stack.setCurrentIndex(idx)
        if idx == 7:
            self._refresh_ram()

    # ------------------------------------------------------------------
    # Row & Page Builders (clean PixelPerch card rhythm)
    # ------------------------------------------------------------------
    def _page_shell(self, title: str, subtitle: str = "") -> tuple[QScrollArea, QVBoxLayout]:
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        scroll.setFrameShape(QScrollArea.Shape.NoFrame)
        scroll.setStyleSheet("background: transparent;")
        inner = QWidget()
        inner.setStyleSheet("background: transparent;")
        v = QVBoxLayout(inner)
        v.setContentsMargins(0, 0, 12, 20)
        v.setSpacing(10)
        hdr_col = QVBoxLayout()
        hdr_col.setSpacing(4)
        hdr_col.setContentsMargins(2, 0, 0, 6)
        t_lbl = _lbl(title, 26, bold=True)
        t_lbl.setObjectName("pageTitle")
        hdr_col.addWidget(t_lbl)
        if subtitle:
            sub = _lbl(subtitle, 12, muted=True)
            sub.setObjectName("pageSubtitle")
            sub.setWordWrap(True)
            hdr_col.addWidget(sub)
        v.addLayout(hdr_col)
        scroll.setWidget(inner)
        return scroll, v

    def _section_title(self, text: str) -> QLabel:
        lbl = _lbl(text.upper(), 10, bold=True, dim=True)
        lbl.setObjectName("sectionTitle")
        lbl.setContentsMargins(4, 10, 0, 0)
        return lbl

    def _new_card(self) -> _GroupedCard:
        c = _GroupedCard(self.tokens)
        self._cards.append(c)
        return c

    def _toggle_row(self, title: str, subtitle: str, checked: bool, on_toggle) -> tuple[QWidget, ToggleSwitch]:
        w = QWidget()
        w.setStyleSheet("background: transparent;")
        h = QHBoxLayout(w)
        h.setContentsMargins(18, 13, 18, 13)
        h.setSpacing(14)
        col = QVBoxLayout()
        col.setSpacing(2)
        col.addWidget(_lbl(title, 13, bold=True))
        if subtitle:
            sub = _lbl(subtitle, 11, muted=True)
            sub.setWordWrap(True)
            col.addWidget(sub)
        h.addLayout(col, 1)

        state_lbl = QLabel("On" if checked else "Off")
        state_lbl.setObjectName("muted")
        state_lbl.setFixedWidth(22)
        state_lbl.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
        h.addWidget(state_lbl, alignment=Qt.AlignmentFlag.AlignVCenter)

        sw = _SettingsSwitch(checked, self.tokens)
        sw.set_palette_obj(self._pal)
        sw.setAccessibleName(title)
        sw.setAccessibleDescription(subtitle)
        sw.toggled.connect(lambda val, lbl=state_lbl: lbl.setText("On" if val else "Off"))
        sw.toggled.connect(on_toggle)
        self._switches.append(sw)
        self._state_labels.append((sw, state_lbl))
        h.addWidget(sw, alignment=Qt.AlignmentFlag.AlignVCenter)
        return w, sw

    def _slider_row(
        self, title: str, left_lbl: str, right_lbl: str, min_v: int, max_v: int, val: int, on_change
    ) -> tuple[QWidget, PrecisionSlider]:
        w = QWidget()
        w.setStyleSheet("background: transparent;")
        h = QHBoxLayout(w)
        h.setContentsMargins(18, 13, 18, 13)
        h.setSpacing(10)
        t_lbl = _lbl(title, 13, bold=True)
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
        h.setContentsMargins(18, 11, 18, 11)
        h.setSpacing(12)
        h.addWidget(_lbl(title, 13, bold=True), 1)
        cb = QComboBox()
        cb.setMinimumWidth(164)
        cb.setCursor(Qt.CursorShape.PointingHandCursor)
        cb.setAccessibleName(title)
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
    # Page 1: Menu Bar (Live Preview + Presets + Smooth Drag Widget Board)
    # ------------------------------------------------------------------
    def _build_menubar_page(self) -> QWidget:
        scroll, v = self._page_shell(
            "Menu Bar",
            "Arrange, toggle, and drag items smoothly between Left, Right, and Off.",
        )

        # Live preview card
        c_prev = self._new_card()
        prev_wrap = QWidget()
        prev_wrap.setStyleSheet("background: transparent;")
        pl = QVBoxLayout(prev_wrap)
        pl.setContentsMargins(10, 10, 10, 10)
        pl.setSpacing(0)
        self._preview = _MiniBarPreview(self.config, self.tokens)
        pl.addWidget(self._preview)
        c_prev.add_row(prev_wrap)
        v.addWidget(c_prev)

        # Layout presets
        v.addWidget(self._section_title("LAYOUT PRESETS"))
        preset_row = QHBoxLayout()
        preset_row.setSpacing(8)
        self._preset_buttons.clear()
        for p_name, p_desc, p_layout in self._PRESETS:
            pb = QPushButton(p_name)
            pb.setObjectName("presetCard")
            pb.setCheckable(True)
            pb.setMinimumWidth(0)
            pb.setCursor(Qt.CursorShape.PointingHandCursor)
            pb.setToolTip(f"{p_name} — {p_desc}")
            pb.setAccessibleName(f"Layout preset {p_name}")
            pb.setMinimumHeight(34)
            pb.clicked.connect(lambda _c=False, lo=p_layout: self._apply_quick_layout(lo))
            self._preset_buttons[p_name] = (pb, p_layout)
            preset_row.addWidget(pb, 1)
        v.addLayout(preset_row)

        # Widget management header + enabled count
        hdr_row = QHBoxLayout()
        hdr_row.setContentsMargins(4, 14, 4, 0)
        hdr_row.setSpacing(8)
        w_hdr = _lbl("WIDGETS", 10, bold=True, dim=True)
        w_hdr.setObjectName("sectionTitle")
        hdr_row.addWidget(w_hdr)
        self._enabled_count_lbl = QLabel("")
        self._enabled_count_lbl.setObjectName("countBadge")
        hdr_row.addWidget(self._enabled_count_lbl)
        hdr_row.addStretch(1)
        self._drag_hint_lbl = _ElidedLabel("Drag between sections · Alt+↑/↓", 11, bold=False, color=self._pal.fg_dim)
        self._drag_hint_lbl.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
        hdr_row.addWidget(self._drag_hint_lbl, 1)
        v.addLayout(hdr_row)

        # Filter tabs + search bar
        filter_row = QHBoxLayout()
        filter_row.setSpacing(10)
        self._zone_tab_seg = _UnderlineSegment(
            [("all", "All"), ("left", "Left"), ("right", "Right"), ("disabled", "Off")],
            "all",
            self._pal,
            compact=False,
        )
        self._zone_tab_seg.valueChanged.connect(self._on_zone_tab_changed)
        self._seg_controls.append(self._zone_tab_seg)
        filter_row.addWidget(self._zone_tab_seg)

        self._filter_inp = QLineEdit()
        self._filter_inp.setPlaceholderText("Search widgets…")
        self._filter_inp.setClearButtonEnabled(True)
        self._filter_inp.setMinimumWidth(90)
        self._filter_inp.setAccessibleName("Search widgets")
        self._filter_inp.textChanged.connect(self._apply_filter)
        filter_row.addWidget(self._filter_inp, 1)
        v.addLayout(filter_row)

        # Smooth custom drag-and-drop widget board (no QListWidget!)
        self._unified_list = _WidgetBoard(self._pal)
        self._unified_list.set_scroll_area(scroll)
        self._unified_list.rowDropped.connect(self._on_board_row_dropped)
        self._unified_list.rowReordered.connect(self._on_unified_reordered)
        v.addWidget(self._unified_list)

        self._widget_empty_lbl = _lbl("No widgets match your search.", 12, muted=True)
        self._widget_empty_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self._widget_empty_lbl.setContentsMargins(0, 28, 0, 28)
        self._widget_empty_lbl.hide()
        v.addWidget(self._widget_empty_lbl)

        # Footer: Undo & Restore Defaults
        foot = QHBoxLayout()
        foot.setContentsMargins(2, 10, 2, 0)
        foot.setSpacing(8)
        self._undo_btn = QPushButton("Undo Last Change")
        self._undo_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self._undo_btn.setEnabled(False)
        self._undo_btn.setToolTip("Restore the previous menu bar widget layout")
        self._undo_btn.clicked.connect(self._undo_quick_layout)
        self._themed_buttons.append(self._undo_btn)
        foot.addWidget(self._undo_btn)
        foot.addStretch(1)
        rst = QPushButton("Restore Defaults")
        rst.setCursor(Qt.CursorShape.PointingHandCursor)
        rst.clicked.connect(self._on_reset)
        self._themed_buttons.append(rst)
        foot.addWidget(rst)
        v.addLayout(foot)

        v.addStretch()
        self._populate_lists(reset_order=True)
        return scroll

    def _on_zone_tab_changed(self, tab: str) -> None:
        self._unified_list.set_tab(tab)
        self._apply_filter(self._filter_inp.text())

    # ------------------------------------------------------------------
    # Page 2: Windows 11 Taskbar
    # ------------------------------------------------------------------
    def _build_taskbar_page(self) -> QWidget:
        from winbar.services import taskbar_service as tb

        scroll, v = self._page_shell(
            "Taskbar",
            "Windows layout, visibility, and auto-hide persist after exit. Clipping is temporary.",
        )
        c_scope = self._new_card()
        restore_row, self.sw_tb_restore = self._toggle_row(
            "Restore previous Windows settings on exit",
            "On normal exit, restore the taskbar preferences captured when WinBar started. Force-kill restores clipping only.",
            bool(self.config.get("taskbar_restore_on_exit", False)),
            lambda value: self.config.update(taskbar_restore_on_exit=value),
        )
        c_scope.add_row(restore_row)
        v.addWidget(c_scope)

        state = tb.get_taskbar_state(
            hide_tray_pref=bool(self.config.get("taskbar_hide_tray", False)),
            pill_mode_pref=bool(self.config.get("taskbar_pill_mode", False)),
        )

        v.addWidget(self._section_title("LAYOUT & BEHAVIOR"))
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

        v.addWidget(self._section_title("TASKBAR TRIM (TEMPORARY)"))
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
        rl.setContentsMargins(18, 13, 18, 13)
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
                    self._tb_status_lbl.setStyleSheet(f"color: {self._pal.status_warn}; background: transparent; font-size: 12px;")
                return
            if hasattr(self, "_tb_status_lbl") and not sip.isdeleted(self._tb_status_lbl):
                self._tb_status_lbl.setText(f"●  {msg}")
                self._tb_status_lbl.setStyleSheet(f"color: {self._pal.status_ok}; background: transparent; font-size: 12px;")
        except Exception:
            if revert_sw is not None and revert_val is not None and not sip.isdeleted(revert_sw):
                revert_sw.setChecked(revert_val, animate=True)
            if hasattr(self, "_tb_status_lbl") and not sip.isdeleted(self._tb_status_lbl):
                self._tb_status_lbl.setText("Could not apply taskbar change.")
                self._tb_status_lbl.setStyleSheet(f"color: {self._pal.status_err}; background: transparent; font-size: 12px;")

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
            self._tb_status_lbl.setStyleSheet(f"color: {self._pal.status_ok}; background: transparent; font-size: 12px;")

    # ------------------------------------------------------------------
    # Page 3: Appearance
    # ------------------------------------------------------------------
    def _build_appearance_page(self) -> QWidget:
        scroll, v = self._page_shell(
            "Appearance",
            "Customize theme mode, accent color, bar layout, translucency, and motion.",
        )

        v.addWidget(self._section_title("THEME"))
        c_theme = self._new_card()
        r_m, self.cb_mode = self._combo_row(
            "Color mode",
            [("auto", "Follow Windows"), ("dark", "Dark"), ("light", "Light")],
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
        advanced = self._new_card()
        advanced.add_row(r_p)

        r_wallpaper, self.cb_preview_wallpaper = self._combo_row(
            "Preview wallpaper",
            [
                ("aurora", "Aurora"),
                ("midnight", "Midnight"),
                ("sunset", "Sunset"),
                ("ocean", "Ocean"),
                ("daylight", "Daylight"),
            ],
            str(self.config.get("preview_wallpaper", "daylight")),
            lambda key: self.config.update(preview_wallpaper=key),
        )
        self.cb_preview_wallpaper.setToolTip("Changes the wallpaper shown behind the menu bar preview only.")
        advanced.add_row(r_wallpaper)

        acc_w = QWidget()
        acc_w.setStyleSheet("background: transparent;")
        ah = QHBoxLayout(acc_w)
        ah.setContentsMargins(18, 12, 18, 12)
        ah.addWidget(_lbl("Accent color", 13, bold=True), 1)
        self._acc_swatches: dict[str, _ColorSwatch] = {}
        sys_hex = read_windows_accent_color() or "#0A84FF"
        cur_acc = str(self.config.get("accent_color", "system")).lower()
        for key, hex_c, lbl in (
            ("system", sys_hex, "System Accent"),
            ("#0A84FF", "#0A84FF", "Blue"),
            ("#22D3EE", "#22D3EE", "Cyan"),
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
        advanced.add_row(r_sp)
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
        advanced.add_row(r_op)
        r_bl, self.blur_slider = self._slider_row(
            "Blur strength", "None", "Max", 0, 100, int(self.config.get("blur_strength", 78)),
            lambda val: self.config.update(blur_strength=val),
        )
        advanced.add_row(r_bl)
        r_rad, self.radius_slider = self._slider_row(
            "Corner radius", "0 px", f"{int(self.config.get('corner_radius', 10))} px", 0, 16, int(self.config.get("corner_radius", 10)),
            lambda val: (self.config.update(corner_radius=val), self.radius_slider._winbar_right_lbl.setText(f"{val} px")),
        )
        advanced.add_row(r_rad)
        r_fn, self.font_slider = self._slider_row(
            "Font size", "11 px", f"{int(round(float(self.config.get('font_size', 12.5))))} px", 11, 15, int(round(float(self.config.get("font_size", 12.5)))),
            lambda val: (self.config.update(font_size=float(val)), self.font_slider._winbar_right_lbl.setText(f"{val} px")),
        )
        advanced.add_row(r_fn)
        r_ff, self.cb_font_family = self._combo_row(
            "Font family",
            [
                ("Segoe UI Variable Text", "Segoe UI Variable (Windows 11)"),
                ("Inter", "Inter"),
                ("SF Pro Text", "SF Pro Text"),
                ("Segoe UI", "Segoe UI"),
            ],
            str(self.config.get("font_family", "Segoe UI Variable Text")),
            lambda k: self.config.update(font_family=k),
        )
        advanced.add_row(r_ff)
        r_ad, self.sw_adaptive = self._toggle_row(
            "Smart adaptive contrast",
            "Automatically flip menu bar text between white and dark on bright wallpapers.",
            bool(self.config.get("adaptive_contrast", False)),
            lambda c: self.config.update(adaptive_contrast=c),
        )
        advanced.add_row(r_ad)
        r_pb, self.sw_popup_blur = self._toggle_row(
            "Popup backdrop blur",
            "Apply native Windows 11 Acrylic blur behind Control Center and popups.",
            bool(self.config.get("popup_blur", True)),
            lambda c: self.config.update(popup_blur=c),
        )
        c_g.add_row(r_pb)
        r_rt, self.sw_reactive = self._toggle_row(
            "Album-art ambient tint",
            "Subtly tint the bar and Media popup from the playing track's cover art.",
            bool(self.config.get("reactive_media_tint", False)),
            lambda c: self.config.update(reactive_media_tint=c),
        )
        advanced.add_row(r_rt)
        r_rm, self.sw_reduced = self._toggle_row(
            "Reduce motion",
            "Skip slide and fade window animations across WinBar.",
            str(self.config.get("motion_mode", "expressive")) == "reduced",
            lambda c: self.config.update(motion_mode="reduced" if c else "expressive"),
        )
        c_g.add_row(r_rm)
        v.addWidget(c_g)

        more = QPushButton("Show advanced appearance settings")
        more.setCheckable(True)
        more.setCursor(Qt.CursorShape.PointingHandCursor)
        self._themed_buttons.append(more)
        advanced.hide()

        def show_advanced(expanded: bool) -> None:
            advanced.setVisible(expanded)
            more.setText(
                "Hide advanced appearance settings" if expanded else "Show advanced appearance settings"
            )

        more.toggled.connect(show_advanced)
        v.addWidget(more, alignment=Qt.AlignmentFlag.AlignLeft)
        v.addWidget(advanced)
        v.addStretch()
        return scroll

    def _pick_accent(self, key: str) -> None:
        for k, sw in self._acc_swatches.items():
            sw.setChecked(k == key)
        self.config.update(accent_color=key)

    # ------------------------------------------------------------------
    # Page 4: Date & Time
    # ------------------------------------------------------------------
    def _build_datetime_page(self) -> QWidget:
        scroll, v = self._page_shell(
            "Date & Time",
            "Configure how the clock, weekday, date, and seconds display in the menu bar.",
        )
        v.addWidget(self._section_title("CLOCK FORMAT"))
        c = self._new_card()

        pw = QWidget()
        pw.setStyleSheet("background: transparent;")
        ph = QHBoxLayout(pw)
        ph.setContentsMargins(18, 13, 18, 13)
        ph.addWidget(_lbl("Menu bar preview", 13, bold=True), 1)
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
    # Page 5: Widgets
    # ------------------------------------------------------------------
    def _build_widgets_page(self) -> QWidget:
        from winbar.services.media_service import MediaState

        scroll, v = self._page_shell(
            "Widgets",
            "Customize Now Playing, status modules, music folders, clipboard, and Spotlight.",
        )

        v.addWidget(self._section_title("NOW PLAYING"))
        cm = self._new_card()

        prev_row = QWidget()
        prev_row.setStyleSheet("background: transparent;")
        prl = QHBoxLayout(prev_row)
        prl.setContentsMargins(18, 11, 18, 11)
        prl.addWidget(_lbl("Menu bar preview", 13, bold=True), 1)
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
        m_wrap = QWidget()
        m_wrap.setStyleSheet("background: transparent;")
        ml = QHBoxLayout(m_wrap)
        ml.setContentsMargins(18, 13, 18, 13)
        ml.setSpacing(10)
        self._music_paths = _lbl("Windows Music folder plus: " + (", ".join(self.config.get("music_folders", [])) or "no additional folders"), 11, muted=True)
        self._music_paths.setWordWrap(True)
        ml.addWidget(self._music_paths, 1)
        add_folder = QPushButton("Add Folder…")
        add_folder.setCursor(Qt.CursorShape.PointingHandCursor)
        add_folder.clicked.connect(self._add_music_folder)
        self._themed_buttons.append(add_folder)
        ml.addWidget(add_folder)
        reset_folders = QPushButton("Reset")
        reset_folders.setCursor(Qt.CursorShape.PointingHandCursor)
        reset_folders.setToolTip("Use only the Windows Music folder")
        reset_folders.clicked.connect(lambda: self._set_music_folders([]))
        self._themed_buttons.append(reset_folders)
        ml.addWidget(reset_folders)
        music.add_row(m_wrap)
        v.addWidget(music)

        v.addWidget(self._section_title("CLIPBOARD PRIVACY"))
        clipboard = self._new_card()
        capture_row, self.sw_clip_capture = self._toggle_row(
            "Capture clipboard history",
            "In memory only: last 20 text items, up to 64 KB each. Turning off clears history.",
            bool(self.config.get("clipboard_capture", True)),
            lambda value: self.config.update(clipboard_capture=value),
        )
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
        self._hk_status_lbl.setContentsMargins(18, 4, 18, 8)
        c2.add_row(self._hk_status_lbl, with_divider=False)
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
        al.setContentsMargins(18, 12, 18, 12)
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
            self._hk_status_lbl.setStyleSheet(f"color: {self._pal.status_ok}; background: transparent; font-size: 11px;")
        else:
            other = "Alt + Space" if hk == "Ctrl + Space" else "Ctrl + Space"
            self._hk_status_lbl.setText(f"▲  {hk} is already grabbed by another app. Try {other}.")
            self._hk_status_lbl.setStyleSheet(f"color: {self._pal.status_warn}; background: transparent; font-size: 11px;")
        self._hk_status_lbl.show()

    def _btn_style(self, tokens: MacThemeTokens | None = None) -> str:
        t = tokens or self.tokens
        bg = "rgba(255,255,255,0.08)" if t.is_dark else "rgba(0,0,0,0.05)"
        hv = "rgba(255,255,255,0.14)" if t.is_dark else "rgba(0,0,0,0.10)"
        border = "rgba(255,255,255,0.10)" if t.is_dark else "rgba(0,0,0,0.13)"
        return (
            f"QPushButton {{ background: {bg}; color: {t.fg}; border: 1px solid {border};"
            f" border-radius: 7px; padding: 6px 12px; font-size: 12px; font-weight: 500; }}"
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
    # Page 6: General
    # ------------------------------------------------------------------
    def _build_general_page(self) -> QWidget:
        scroll, v = self._page_shell(
            "General",
            "Startup behavior, screen reservation, and configuration backup.",
        )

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

        v.addWidget(self._section_title("CONFIGURATION"))
        c2 = self._new_card()
        bw = QWidget()
        bw.setStyleSheet("background: transparent;")
        bl = QHBoxLayout(bw)
        bl.setContentsMargins(18, 13, 18, 13)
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
            self._themed_buttons.append(b)
            bl.addWidget(b)
        bl.addStretch()
        c2.add_row(bw)
        v.addWidget(c2)

        self._sys_status = _lbl("", 11, muted=True)
        self._sys_status.setContentsMargins(6, 0, 0, 0)
        v.addWidget(self._sys_status)
        v.addStretch()
        return scroll

    # ------------------------------------------------------------------
    # Page 7: Updates
    # ------------------------------------------------------------------
    def _build_updates_page(self) -> QWidget:
        scroll, v = self._page_shell(
            "Updates",
            "Check GitHub Releases for new versions and manage automatic updates.",
        )

        v.addWidget(self._section_title("SOFTWARE UPDATE"))
        cu = self._new_card()
        uw = QWidget()
        uw.setStyleSheet("background: transparent;")
        ul = QVBoxLayout(uw)
        ul.setContentsMargins(18, 15, 18, 15)
        ul.setSpacing(8)
        u_top = QHBoxLayout()
        u_col = QVBoxLayout()
        u_col.setSpacing(2)
        self._upd_title = _lbl(f"WinBar  v{__version__}", 14, bold=True)
        self._upd_sub = _lbl("Check GitHub Releases for in-place updates.", 12, muted=True)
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
        self._upd_install_btn.setObjectName("accentBtn")
        self._upd_install_btn.setCursor(Qt.CursorShape.PointingHandCursor)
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
        v.addStretch()
        return scroll

    # ------------------------------------------------------------------
    # Page 8: About
    # ------------------------------------------------------------------
    def _build_about_page(self) -> QWidget:
        scroll, v = self._page_shell(
            "About",
            "Application version, runtime diagnostics, and quick links.",
        )

        c_hero = self._new_card()
        hw = QWidget()
        hw.setStyleSheet("background: transparent;")
        hl = QHBoxLayout(hw)
        hl.setContentsMargins(20, 18, 20, 18)
        hl.setSpacing(14)
        self._about_icon = QLabel()
        self._about_icon.setFixedSize(44, 44)
        self._about_icon.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self._about_icon.setPixmap(app_logo_icon(self._pal.fg, 40).pixmap(38, 38))
        hl.addWidget(self._about_icon)
        meta_col = QVBoxLayout()
        meta_col.setSpacing(2)
        meta_col.addWidget(_lbl("WinBar", 18, bold=True))
        meta_col.addWidget(_lbl(f"Version {__version__}", 12, bold=True, muted=True))
        meta_col.addWidget(_lbl("macOS-inspired menu bar crafted for Windows 11.", 12, muted=True))
        hl.addLayout(meta_col, 1)
        c_hero.add_row(hw)
        v.addWidget(c_hero)

        v.addWidget(self._section_title("DIAGNOSTICS"))
        c_diag = self._new_card()
        rw = QWidget()
        rw.setStyleSheet("background: transparent;")
        rl = QHBoxLayout(rw)
        rl.setContentsMargins(18, 13, 18, 13)
        rl.addWidget(_lbl("Runtime memory", 13, bold=True), 1)
        self._ram_lbl = _lbl("-- MB", 12, bold=True, muted=True)
        rl.addWidget(self._ram_lbl)
        c_diag.add_row(rw)

        abw = QWidget()
        abw.setStyleSheet("background: transparent;")
        abl = QHBoxLayout(abw)
        abl.setContentsMargins(18, 13, 18, 13)
        abl.setSpacing(8)
        for text, fn in (
            ("Open Config Folder", lambda: self._open_path(CONFIG_DIR)),
            ("View Crash Log", lambda: self._open_path(CONFIG_DIR / "winbar.log")),
            ("Restore Defaults", self._on_reset),
        ):
            b = QPushButton(text)
            b.setCursor(Qt.CursorShape.PointingHandCursor)
            b.clicked.connect(fn)
            self._themed_buttons.append(b)
            abl.addWidget(b)
        abl.addStretch()
        c_diag.add_row(abw)
        v.addWidget(c_diag)
        v.addStretch()
        return scroll

    # ------------------------------------------------------------------
    # Unified Widget Board Logic (zero-shake in-place updates!)
    # ------------------------------------------------------------------
    def _widget_icon(self, wid: str) -> QIcon:
        fg = self._pal.fg
        if wid == "battery":
            return QIcon(render_battery_pixmap(80, fg, charging=False, dpr=2.0))
        return render_svg_icon(WIDGET_CATALOG.get(wid, {}).get("icon", "overflow"), fg, 15, 2.0)

    def _snapshot_prev_layout(self) -> None:
        cur = self.config.get("layout", {})
        if isinstance(cur, dict):
            self._prev_layout = {k: list(v) for k, v in cur.items()}
            if hasattr(self, "_undo_btn") and not sip.isdeleted(self._undo_btn):
                self._undo_btn.setEnabled(True)

    def _apply_quick_layout(self, lo: dict[str, list[str]]) -> None:
        self._snapshot_prev_layout()
        self.config.update(layout={k: list(v) for k, v in lo.items()})
        self._populate_lists(reset_order=True)
        self._preview.update()

    def _undo_quick_layout(self) -> None:
        if not self._prev_layout:
            return
        restore = self._prev_layout
        self._prev_layout = None
        if hasattr(self, "_undo_btn") and not sip.isdeleted(self._undo_btn):
            self._undo_btn.setEnabled(False)
        self.config.update(layout=restore)
        self._populate_lists(reset_order=True)
        self._preview.update()

    def _sync_order_from_layout(self, layout: dict[str, list[str]], reset_order: bool = False) -> None:
        left = list(layout.get("left", []))
        right = list(layout.get("right", []))
        disabled = list(layout.get("disabled", []))

        if reset_order or not self._unified_order:
            ordered: list[str] = []
            seen: set[str] = set()
            for group in (left, right, disabled, list(WIDGET_CATALOG.keys())):
                for wid in group:
                    if wid in WIDGET_CATALOG and wid not in seen:
                        ordered.append(wid)
                        seen.add(wid)
            self._unified_order = ordered
        else:
            existing = [wid for wid in self._unified_order if wid in WIDGET_CATALOG]
            seen = set(existing)
            for wid in WIDGET_CATALOG:
                if wid not in seen:
                    existing.append(wid)
                    seen.add(wid)
            self._unified_order = existing

        left_s, right_s = set(left), set(right)
        for wid in self._unified_order:
            if wid in left_s:
                self._widget_enabled[wid] = True
                self._widget_zone[wid] = "left"
            elif wid in right_s:
                self._widget_enabled[wid] = True
                self._widget_zone[wid] = "right"
            else:
                self._widget_enabled[wid] = False
                self._widget_zone.setdefault(wid, "right")

    def _build_layout_from_state(self) -> dict[str, list[str]]:
        out: dict[str, list[str]] = {"left": [], "right": [], "disabled": []}
        seen: set[str] = set()
        for wid in self._unified_order:
            if wid not in WIDGET_CATALOG or wid in seen:
                continue
            seen.add(wid)
            if not self._widget_enabled.get(wid, False):
                out["disabled"].append(wid)
            else:
                zone = self._widget_zone.get(wid, "right")
                if zone not in ("left", "right"):
                    zone = "right"
                out[zone].append(wid)
        return out

    def _commit_unified_layout(self) -> None:
        if self._syncing_lists:
            return
        new_layout = self._build_layout_from_state()
        self._syncing_lists = True
        try:
            self.config.set_layout(
                new_layout["left"],
                new_layout["right"],
                new_layout["disabled"],
            )
        finally:
            self._syncing_lists = False
        self._refresh_enabled_count()
        self._refresh_preset_highlight()
        self._preview.update()

    def _sync_board_in_place(self, changed_wid: str | None = None) -> None:
        """Update single row state and reorder existing cards with zero widget rebuild or shake."""
        new_layout = self._build_layout_from_state()
        if changed_wid is not None:
            row = self._unified_rows.get(changed_wid)
            if row is not None and not sip.isdeleted(row):
                row.set_state(
                    self._widget_zone.get(changed_wid, "right"),
                    self._widget_enabled.get(changed_wid, False),
                )
        if not self._unified_list.sync_layout_in_place(new_layout):
            self._populate_lists(reset_order=False)
            return
        self._apply_filter(self._filter_inp.text())
        self._refresh_enabled_count()
        self._refresh_preset_highlight()

    def _on_unified_side_changed(self, wid: str, side: str) -> None:
        if self._syncing_lists or side not in ("left", "right"):
            return
        self._snapshot_prev_layout()
        self._widget_zone[wid] = side
        self._widget_enabled[wid] = True
        self._commit_unified_layout()
        self._sync_board_in_place(wid)

    def _on_unified_toggled(self, wid: str, enabled: bool) -> None:
        if self._syncing_lists:
            return
        self._snapshot_prev_layout()
        self._widget_enabled[wid] = enabled
        self._commit_unified_layout()
        self._sync_board_in_place(wid)

    def _on_board_row_dropped(self, wid: str, target_zone: str, idx_in_zone: int) -> None:
        if self._syncing_lists or wid not in WIDGET_CATALOG or target_zone not in ("left", "right", "disabled"):
            return
        self._snapshot_prev_layout()

        cur_layout = self._build_layout_from_state()
        for z in ("left", "right", "disabled"):
            if wid in cur_layout[z]:
                cur_layout[z].remove(wid)

        target_list = cur_layout[target_zone]
        insert_at = max(0, min(len(target_list), idx_in_zone))
        target_list.insert(insert_at, wid)

        if target_zone == "disabled":
            self._widget_enabled[wid] = False
        else:
            self._widget_enabled[wid] = True
            self._widget_zone[wid] = target_zone

        new_order: list[str] = []
        seen: set[str] = set()
        for z in ("left", "right", "disabled"):
            for w in cur_layout[z]:
                if w not in seen:
                    new_order.append(w)
                    seen.add(w)
        self._unified_order = new_order

        self._commit_unified_layout()
        self._sync_board_in_place(wid)

    def _on_unified_reordered(self, new_order: list[str]) -> None:
        if self._syncing_lists:
            return
        valid: list[str] = []
        seen: set[str] = set()
        for wid in new_order:
            if isinstance(wid, str) and wid in WIDGET_CATALOG and wid not in seen:
                valid.append(wid)
                seen.add(wid)
        for wid in self._unified_order:
            if wid not in seen and wid in WIDGET_CATALOG:
                valid.append(wid)
                seen.add(wid)
        if valid == self._unified_order:
            return
        self._snapshot_prev_layout()
        self._unified_order = valid
        self._commit_unified_layout()
        self._sync_board_in_place()

    def _on_unified_context_menu(self, wid: str, global_pos: QPoint) -> None:
        menu = QMenu(self)
        pal = self._pal
        menu.setStyleSheet(
            f"QMenu {{ background: {pal.card}; color: {pal.fg}; border: 1px solid {pal.border_strong}; border-radius: 8px; padding: 4px; }}"
            f"QMenu::item {{ padding: 6px 14px; border-radius: 5px; font-size: 12px; }}"
            f"QMenu::item:selected {{ background: {pal.accent}; color: #FFFFFF; }}"
            f"QMenu::item:disabled {{ color: {pal.fg_dim}; }}"
        )
        zone = self._widget_zone.get(wid, "right")
        enabled = self._widget_enabled.get(wid, False)

        act_left = menu.addAction("Move to Left")
        act_left.setCheckable(True)
        act_left.setChecked(enabled and zone == "left")
        act_left.triggered.connect(lambda: self._on_unified_side_changed(wid, "left"))

        act_right = menu.addAction("Move to Right")
        act_right.setCheckable(True)
        act_right.setChecked(enabled and zone == "right")
        act_right.triggered.connect(lambda: self._on_unified_side_changed(wid, "right"))

        act_hide = menu.addAction("Hide (Off)")
        act_hide.setCheckable(True)
        act_hide.setChecked(not enabled)
        act_hide.triggered.connect(lambda: self._on_unified_toggled(wid, False))

        menu.addSeparator()
        filtered = bool(self._filter_inp.text().strip())
        act_up = menu.addAction("Move Up (Alt+↑)")
        act_up.setEnabled(not filtered)
        act_up.triggered.connect(lambda: self._unified_list.move_wid_delta(wid, -1))
        act_dn = menu.addAction("Move Down (Alt+↓)")
        act_dn.setEnabled(not filtered)
        act_dn.triggered.connect(lambda: self._unified_list.move_wid_delta(wid, 1))
        menu.exec(global_pos)

    def _populate_lists(self, reset_order: bool = False) -> None:
        if not hasattr(self, "_unified_list") or sip.isdeleted(self._unified_list):
            return
        self._syncing_lists = True
        try:
            layout = self.config.get("layout", {})
            self._sync_order_from_layout(layout, reset_order=reset_order)

            # Fast path: reuse existing rows whenever the board is already populated
            if self._unified_list.sync_layout_in_place(self._build_layout_from_state()):
                for wid, row in self._unified_rows.items():
                    if not sip.isdeleted(row):
                        row.set_state(
                            self._widget_zone.get(wid, "right"),
                            self._widget_enabled.get(wid, False),
                        )
                self._apply_filter(self._filter_inp.text())
                self._refresh_enabled_count()
                self._refresh_preset_highlight()
                return

            grouped: dict[str, list[_UnifiedWidgetRow]] = {
                "left": [],
                "right": [],
                "disabled": [],
            }
            self._unified_rows.clear()
            for wid in self._unified_order:
                enabled = self._widget_enabled.get(wid, False)
                side = self._widget_zone.get(wid, "right")
                row = _UnifiedWidgetRow(
                    wid, side, enabled, self._widget_icon(wid), self.tokens, self._pal
                )
                row.sideChanged.connect(self._on_unified_side_changed)
                row.toggled.connect(self._on_unified_toggled)
                row.contextRequested.connect(self._on_unified_context_menu)
                row.moveKeyRequested.connect(self._unified_list.move_wid_delta)
                target_group = "disabled" if not enabled else side
                grouped[target_group].append(row)
                self._unified_rows[wid] = row

            self._unified_list.rebuild(grouped)
            self._apply_filter(self._filter_inp.text())
            self._refresh_enabled_count()
            self._refresh_preset_highlight()
        finally:
            self._syncing_lists = False

    def _apply_filter(self, text: str) -> None:
        if not hasattr(self, "_unified_list") or sip.isdeleted(self._unified_list):
            return
        visible = self._unified_list.set_search(text)
        if hasattr(self, "_widget_empty_lbl") and not sip.isdeleted(self._widget_empty_lbl):
            self._widget_empty_lbl.setVisible(visible == 0)
            self._unified_list.setVisible(visible > 0)

    def _refresh_enabled_count(self) -> None:
        if not hasattr(self, "_enabled_count_lbl") or sip.isdeleted(self._enabled_count_lbl):
            return
        total = len(self._unified_order)
        enabled = sum(1 for wid in self._unified_order if self._widget_enabled.get(wid, False))
        self._enabled_count_lbl.setText(f"{enabled} of {total} enabled")

    def _refresh_preset_highlight(self) -> None:
        cur = self.config.get("layout", {})
        cur_norm = {k: list(cur.get(k, [])) for k in ("left", "right", "disabled")}
        for _name, (btn, p_layout) in self._preset_buttons.items():
            if sip.isdeleted(btn):
                continue
            p_norm = {k: list(p_layout.get(k, [])) for k in ("left", "right", "disabled")}
            matched = cur_norm == p_norm
            btn.blockSignals(True)
            btn.setChecked(matched)
            btn.blockSignals(False)

    # ------------------------------------------------------------------
    # Helpers & Live Sync
    # ------------------------------------------------------------------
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
        t_str = (
            now.strftime("%H:%M:%S" if show_sec else "%H:%M")
            if use_24
            else now.strftime("%I:%M:%S %p" if show_sec else "%I:%M %p").lstrip("0")
        )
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
            self._sys_status.setText(
                "Imported configuration."
                if ok
                else "Could not import or save configuration. Check the JSON file and folder permissions."
            )
            if ok:
                self._sync_all_controls()

    def _on_config_keys_changed(self, _data: dict, dirty: set) -> None:
        if sip.isdeleted(self):
            return
        if "layout" in dirty:
            if not self._syncing_lists:
                self._populate_lists(reset_order=False)
            self._refresh_preset_highlight()
            self._preview.update()
        if dirty & {"bar_style", "corner_radius", "bar_opacity", "preset", "preview_wallpaper"}:
            self._preview.update()
        if dirty & {"clock_24h", "clock_show_weekday", "clock_show_date", "clock_show_seconds"}:
            self._update_clock_preview()

    def _on_theme_changed(self, tokens: MacThemeTokens) -> None:
        if sip.isdeleted(self):
            return
        self.tokens = tokens
        self._pal = _build_palette(tokens)
        self._apply_style(tokens)
        self._populate_lists(reset_order=False)
        if self.isVisible():
            apply_window_chrome(int(self.winId()), self._pal.is_dark, _hex_to_rgb(self._pal.bg), backdrop="none")

    def _set_combo_key(self, cb: QComboBox, key: str) -> None:
        for i in range(cb.count()):
            if cb.itemData(i) == key:
                cb.blockSignals(True)
                cb.setCurrentIndex(i)
                cb.blockSignals(False)
                return

    def _sync_all_controls(self) -> None:
        self._populate_lists(reset_order=True)
        self._set_combo_key(self.cb_bar_style, str(self.config.get("bar_style", "floating")))
        self._set_combo_key(self.cb_mode, str(self.config.get("theme_mode", "auto")))
        self._set_combo_key(self.cb_preset, str(self.config.get("preset", "adaptive_glass")))
        self._set_combo_key(self.cb_preview_wallpaper, str(self.config.get("preview_wallpaper", "daylight")))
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
        self.sw_popup_blur.setChecked(bool(self.config.get("popup_blur", True)))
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
        for sw, lbl in self._state_labels:
            if not sip.isdeleted(sw) and not sip.isdeleted(lbl):
                lbl.setText("On" if sw.isChecked() else "Off")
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
            self._upd_sub.setStyleSheet(f"color: {self._pal.fg_muted}; background: transparent;")
        if self._on_check_update is not None:
            self._on_check_update()

    def on_update_result(self, info, msg: str) -> None:
        if not hasattr(self, "_upd_sub") or sip.isdeleted(self._upd_sub):
            return
        self._available_update = info
        if hasattr(self, "_nav") and not sip.isdeleted(self._nav):
            self._nav.set_badge(6, info is not None)
        if info is not None:
            from winbar.services.update_service import detect_install_mode

            mode = detect_install_mode()
            self._upd_title.setText(f"WinBar  {info.tag} Available  (current v{__version__})")
            self._upd_sub.setText(msg if not info.notes else info.notes.splitlines()[0][:95])
            self._upd_sub.setStyleSheet(f"color: {self._pal.status_ok}; background: transparent;")
            self._upd_install_btn.setText("View Release" if mode == "source" else "Update & Restart")
            self._upd_install_btn.show()
        else:
            self._upd_title.setText(f"WinBar  v{__version__}")
            self._upd_sub.setText(msg)
            self._upd_sub.setStyleSheet(f"color: {self._pal.fg_muted}; background: transparent;")
            self._upd_install_btn.hide()

    def _start_update_install(self) -> None:
        if self._available_update is None:
            return
        import webbrowser
        from winbar.services.update_service import detect_install_mode, has_matching_asset

        mode = detect_install_mode()
        if mode == "source" or not has_matching_asset(self._available_update, mode):
            if mode != "source":
                self._upd_sub.setText("No matching build for your edition. Opening the release download options.")
            webbrowser.open(self._available_update.html_url)
            return

        self._update_job.start(self._available_update, mode)

    def _sync_update_job(self) -> None:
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
                self._upd_sub.setText(f"Downloading update…  {pct}%  ({done // (1024 * 1024)} / {max(1, total // (1024 * 1024))} MB)")
            else:
                self._upd_sub.setText(f"Downloading update…  {done // 1024} KB")

    def _on_dl_finished(self, path, mode: str) -> None:
        if sip.isdeleted(self):
            return
        if path is None:
            self._upd_install_btn.setEnabled(True)
            self._upd_check_btn.setEnabled(True)
            self._upd_sub.setText("Download failed. Check your connection or download from GitHub.")
            self._upd_sub.setStyleSheet(f"color: {self._pal.status_err}; background: transparent;")
            return
        self._upd_sub.setText("Installing update & restarting…")
        if self._on_apply_update is not None:
            if not self._on_apply_update(path, mode):
                self._upd_sub.setText("Could not start the update. WinBar is still running; retry or download from GitHub.")
                self._upd_install_btn.setEnabled(True)
                self._upd_check_btn.setEnabled(True)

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
        pal = _build_palette(t)
        self._pal = pal
        arrow_path = ""
        try:
            CONFIG_DIR.mkdir(parents=True, exist_ok=True)
            ap = CONFIG_DIR / f"chev_{'d' if pal.is_dark else 'l'}.svg"
            ap.write_text(
                f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" fill="none">'
                f'<path d="M2.5 4.2L6 7.8L9.5 4.2" stroke="{pal.fg_muted}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>',
                encoding="utf-8",
            )
            arrow_path = ap.as_posix()
        except Exception:
            pass
        down_arrow_css = f"image: url({arrow_path}); width: 10px; height: 10px;" if arrow_path else ""

        self.setWindowIcon(app_logo_icon(pal.fg, 24))
        if hasattr(self, "_brand_icon") and not sip.isdeleted(self._brand_icon):
            self._brand_icon.setPixmap(app_logo_icon(pal.fg, 24).pixmap(24, 24))
        if hasattr(self, "_about_icon") and not sip.isdeleted(self._about_icon):
            self._about_icon.setPixmap(app_logo_icon(pal.fg, 40).pixmap(38, 38))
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
        for seg in self._seg_controls:
            if not sip.isdeleted(seg):
                seg.set_palette_obj(pal)
        if getattr(self, "_drag_hint_lbl", None) is not None and not sip.isdeleted(self._drag_hint_lbl):
            self._drag_hint_lbl.set_color(pal.fg_dim)
        if hasattr(self, "_unified_list") and not sip.isdeleted(self._unified_list):
            self._unified_list.set_palette_obj(pal)
        for wid, row in self._unified_rows.items():
            if not sip.isdeleted(row):
                row.set_tokens(t, self._widget_icon(wid))
        btn_css = self._btn_style(t)
        for btn in self._themed_buttons:
            if not sip.isdeleted(btn):
                btn.setStyleSheet(btn_css)

        sb_handle = "rgba(255, 255, 255, 0.16)" if pal.is_dark else "rgba(0, 0, 0, 0.20)"
        self.setStyleSheet(
            f"""
            QWidget {{
                color: {pal.fg};
                font-size: 13px;
            }}
            SettingsWindow, QWidget#rightPane {{
                background-color: {pal.bg};
            }}
            QWidget#sidebar {{
                background-color: {pal.sidebar};
                border-right: 1px solid {pal.border};
            }}
            QFrame#groupCard {{
                background-color: {pal.card};
                border: 1px solid {pal.border};
                border-radius: 10px;
            }}
            QFrame#rowDivider {{
                background-color: {pal.divider};
                border: none;
            }}
            QLabel {{
                background: transparent;
                color: {pal.fg};
            }}
            QLabel#muted {{
                color: {pal.fg_muted};
            }}
            QLabel#dim {{
                color: {pal.fg_dim};
            }}
            QLabel#pageTitle {{
                color: {pal.fg};
                font-size: 26px;
                font-weight: 700;
            }}
            QLabel#pageSubtitle {{
                color: {pal.fg_muted};
                font-size: 13px;
                font-weight: 400;
            }}
            QLabel#sectionTitle {{
                color: {pal.fg_dim};
                font-size: 11px;
                font-weight: 700;
                letter-spacing: 0.7px;
            }}
            QLabel#widgetName {{
                font-size: 13px;
                font-weight: 600;
            }}
            QLabel#pillPreview {{
                background-color: {pal.control_bg};
                border: 1px solid {pal.border_strong};
                border-radius: 7px;
                padding: 4px 10px;
                font-size: 12px;
                color: {pal.fg};
            }}
            QLabel#countBadge {{
                background-color: {pal.card};
                color: {pal.fg_muted};
                border: 1px solid {pal.border};
                border-radius: 9px;
                padding: 1px 8px;
                font-size: 11px;
                font-weight: 600;
            }}
            QPushButton#presetCard {{
                background-color: {pal.card};
                color: {pal.nav_text};
                border: 1px solid {pal.border};
                border-radius: 8px;
                padding: 6px 6px;
                font-size: 12px;
                font-weight: 500;
            }}
            QPushButton#presetCard:hover {{
                background-color: {pal.card_hover};
                color: {pal.fg};
                border: 1px solid {pal.border_strong};
            }}
            QPushButton#presetCard:checked {{
                background-color: {pal.pill_active};
                color: {pal.fg};
                border: 1px solid {pal.border_strong};
                border-bottom: 2px solid {pal.accent};
                font-weight: 600;
            }}
            QPushButton#accentBtn {{
                background-color: {pal.accent};
                color: #FFFFFF;
                border: none;
                border-radius: 7px;
                padding: 6px 14px;
                font-size: 12px;
                font-weight: 600;
            }}
            QPushButton#accentBtn:hover {{
                background-color: {pal.accent};
            }}
            QScrollArea {{
                background: transparent;
                border: none;
            }}
            QComboBox {{
                background-color: {pal.control_bg};
                border: 1px solid {pal.border_strong};
                border-radius: 7px;
                padding: 5px 10px;
                font-size: 12px;
                color: {pal.fg};
            }}
            QComboBox:hover {{
                background-color: {pal.card_hover};
            }}
            QComboBox::drop-down {{
                border: none;
                width: 24px;
                subcontrol-position: center right;
            }}
            QComboBox::down-arrow {{
                {down_arrow_css}
            }}
            QComboBox QAbstractItemView {{
                background-color: {pal.card};
                color: {pal.fg};
                border: 1px solid {pal.border_strong};
                border-radius: 6px;
                selection-background-color: {pal.accent};
                selection-color: #FFFFFF;
                outline: none;
                padding: 4px;
            }}
            QLineEdit {{
                background-color: {pal.control_bg};
                border: 1px solid {pal.border};
                border-radius: 7px;
                padding: 6px 11px;
                color: {pal.fg};
                font-size: 12px;
            }}
            QLineEdit:focus {{
                border: 1px solid {pal.accent};
            }}
            QLineEdit#sidebarSearch {{
                background-color: {pal.control_bg};
                border: 1px solid {pal.border};
                border-radius: 7px;
                padding: 5px 10px;
                color: {pal.fg};
                font-size: 12px;
            }}
            QLineEdit#sidebarSearch:focus {{
                border: 1px solid {pal.accent};
            }}
            QPushButton {{
                background-color: {pal.card};
                color: {pal.fg};
                border: 1px solid {pal.border_strong};
                border-radius: 7px;
                padding: 6px 12px;
                font-size: 12px;
            }}
            QPushButton:hover {{
                background-color: {pal.card_hover};
            }}
            QPushButton:disabled {{
                color: {pal.fg_dim};
                background-color: transparent;
                border-color: {pal.border};
            }}
            QScrollBar:vertical {{
                background: transparent;
                width: 6px;
                margin: 4px 1px;
                border: none;
            }}
            QScrollBar::handle:vertical {{
                background: {sb_handle};
                min-height: 32px;
                border-radius: 3px;
            }}
            QScrollBar::handle:vertical:hover {{
                background: {pal.fg_dim};
            }}
            QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical,
            QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical {{
                background: transparent;
                height: 0px;
                border: none;
            }}
            """
        )
