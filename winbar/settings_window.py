"""macOS-style GUI Preferences window with live drag-and-drop, modern controls, and custom icon."""

from __future__ import annotations

from pathlib import Path

from PyQt6.QtCore import QSize, Qt, pyqtSignal
from PyQt6.QtGui import QFont, QIcon
from PyQt6.QtWidgets import (
    QAbstractItemView,
    QButtonGroup,
    QCheckBox,
    QFormLayout,
    QHBoxLayout,
    QLabel,
    QListWidget,
    QListWidgetItem,
    QPushButton,
    QScrollArea,
    QSlider,
    QTabWidget,
    QVBoxLayout,
    QWidget,
)

from winbar.config import CONFIG_DIR, ConfigManager, WIDGET_CATALOG
from winbar.icons import render_battery_pixmap, render_svg_icon, render_svg_pixmap
from winbar.theme import MacThemeTokens

_CHECK_SVG = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none">
  <path d="M3.5 8.2L6.6 11.3L12.5 4.8" stroke="#FFFFFF" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>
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


class _ZoneList(QListWidget):
    """Drag-and-drop list supporting cross-zone moves and rank reordering."""

    layout_changed = pyqtSignal()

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
        self.setIconSize(QSize(15, 15))
        self.setMinimumWidth(205)
        self.setMinimumHeight(330)
        self.setSpacing(2)

    def dropEvent(self, event) -> None:  # type: ignore[override]
        super().dropEvent(event)
        self.layout_changed.emit()

    def widget_ids(self) -> list[str]:
        return [self.item(i).data(Qt.ItemDataRole.UserRole) for i in range(self.count())]


class SettingsWindow(QWidget):
    """Clean Preferences window for live WinBar customization."""

    def __init__(self, config: ConfigManager, tokens: MacThemeTokens, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.config = config
        self.tokens = tokens
        self.setWindowTitle("WinBar Settings")
        self.setWindowIcon(render_svg_icon("control_center", "#FFFFFF" if tokens.is_dark else "#1D1D1F", 24))
        self.resize(740, 610)
        self.setWindowFlags(self.windowFlags() | Qt.WindowType.WindowStaysOnTopHint)

        root = QVBoxLayout(self)
        root.setContentsMargins(20, 18, 20, 18)
        root.setSpacing(12)

        hdr = QHBoxLayout()
        hdr.setSpacing(10)
        logo = QLabel()
        logo.setPixmap(render_svg_pixmap("control_center", tokens.fg, 22, 2.0))
        hdr.addWidget(logo)

        title = QLabel("WinBar Preferences")
        tf = QFont()
        tf.setPixelSize(19)
        tf.setWeight(QFont.Weight.DemiBold)
        title.setFont(tf)
        hdr.addWidget(title)
        hdr.addStretch()
        root.addLayout(hdr)

        sub = QLabel("Drag icons between Left Side, Right Side, and Hidden (•••). Drag up/down to reorder. Changes apply live.")
        sub.setStyleSheet(f"color: {tokens.fg_muted}; font-size: 12px; background: transparent;")
        root.addWidget(sub)

        self.tabs = QTabWidget()
        self.tabs.addTab(self._build_layout_tab(), "Layout && Order")
        self.tabs.addTab(self._build_general_tab(), "Appearance && Clock")
        root.addWidget(self.tabs, 1)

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
        root.addLayout(footer)

        self._apply_style(tokens)

    def _widget_icon(self, wid: str) -> QIcon:
        fg = self.tokens.fg
        if wid == "battery":
            return QIcon(render_battery_pixmap(80, fg, charging=False, dpr=2.0))
        if wid == "clock":
            return render_svg_icon("dnd_outline", fg, 15, 2.0)
        meta = WIDGET_CATALOG.get(wid, {})
        icon_name = meta.get("icon", "overflow")
        return render_svg_icon(icon_name, fg, 15, 2.0)

    def _build_layout_tab(self) -> QWidget:
        page = QWidget()
        row = QHBoxLayout(page)
        row.setContentsMargins(12, 12, 12, 12)
        row.setSpacing(12)

        self.left_list = _ZoneList("left")
        self.right_list = _ZoneList("right")
        self.hidden_list = _ZoneList("hidden")

        for lst in (self.left_list, self.right_list, self.hidden_list):
            lst.layout_changed.connect(self._commit_layout)

        for heading, lst in (
            ("Left Side", self.left_list),
            ("Right Side", self.right_list),
            ("Hidden (•••)", self.hidden_list),
        ):
            col = QVBoxLayout()
            col.setSpacing(6)
            lbl = QLabel(heading)
            f = QFont()
            f.setPixelSize(12)
            f.setWeight(QFont.Weight.DemiBold)
            lbl.setFont(f)
            lbl.setStyleSheet("background: transparent;")
            col.addWidget(lbl)
            col.addWidget(lst, 1)
            row.addLayout(col, 1)

        self._populate_lists()
        return page

    def _populate_lists(self) -> None:
        layout = self.config.get("layout", {})
        for zone, lst in (
            ("left", self.left_list),
            ("right", self.right_list),
            ("hidden", self.hidden_list),
        ):
            lst.clear()
            for wid in layout.get(zone, []):
                meta = WIDGET_CATALOG.get(wid, {"label": wid, "desc": ""})
                # Crisp drag handle cue + icon preview
                item = QListWidgetItem(self._widget_icon(wid), f"⋮⋮  {meta['label']}")
                item.setToolTip(meta.get("desc", ""))
                item.setData(Qt.ItemDataRole.UserRole, wid)
                lst.addItem(item)

    def _commit_layout(self) -> None:
        self.config.set_layout(
            self.left_list.widget_ids(),
            self.right_list.widget_ids(),
            self.hidden_list.widget_ids(),
        )

    def _build_general_tab(self) -> QWidget:
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QScrollArea.Shape.NoFrame)

        page = QWidget()
        form = QFormLayout(page)
        form.setContentsMargins(18, 16, 18, 16)
        form.setSpacing(12)

        # Built-in one-click Theme Presets
        preset_row = QHBoxLayout()
        preset_row.setSpacing(6)
        presets = {
            "Classic macOS": dict(bar_style="docked", bar_height=28, corner_radius=0, blur_strength=70, bar_opacity=0.52),
            "Floating Pill": dict(bar_style="floating", bar_height=30, corner_radius=10, blur_strength=75, bar_opacity=0.46),
            "Minimal Islands": dict(bar_style="islands", bar_height=30, corner_radius=12, blur_strength=80, bar_opacity=0.55),
        }
        for p_name, p_vals in presets.items():
            pb = QPushButton(p_name)
            pb.setCursor(Qt.CursorShape.PointingHandCursor)
            pb.clicked.connect(lambda _c, vals=p_vals: self._apply_preset(vals))
            preset_row.addWidget(pb)
        preset_row.addStretch()
        form.addRow("Presets", preset_row)

        # Bar Style segmented toggle (Docked / Floating / Islands)
        style_row = QHBoxLayout()
        style_row.setSpacing(6)
        self._style_group = QButtonGroup(self)
        self._style_group.setExclusive(True)
        self._style_btns: dict[str, QPushButton] = {}
        current_style = str(self.config.get("bar_style", "floating"))
        for key, label in (("docked", "Docked"), ("floating", "Floating"), ("islands", "Islands")):
            btn = QPushButton(label)
            btn.setCheckable(True)
            btn.setChecked(key == current_style)
            btn.setObjectName("segBtn")
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.clicked.connect(lambda _c, k=key: self.config.update(bar_style=k))
            self._style_group.addButton(btn)
            self._style_btns[key] = btn
            style_row.addWidget(btn)
        style_row.addStretch()
        form.addRow("Bar Style", style_row)

        def _add_slider(label: str, min_v: int, max_v: int, val: int, suffix: str, on_change) -> QSlider:
            r = QHBoxLayout()
            sl = QSlider(Qt.Orientation.Horizontal)
            sl.setRange(min_v, max_v)
            sl.setValue(val)
            vl = QLabel(f"{val}{suffix}")
            vl.setFixedWidth(50)
            vl.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
            vl.setStyleSheet("background: transparent;")
            sl.valueChanged.connect(lambda v: (vl.setText(f"{v}{suffix}"), on_change(v)))
            r.addWidget(sl, 1)
            r.addWidget(vl)
            form.addRow(label, r)
            return sl

        self.height_slider = _add_slider(
            "Bar Height", 24, 40, int(self.config.get("bar_height", 30)), " px",
            lambda v: self.config.update(bar_height=v),
        )
        self.radius_slider = _add_slider(
            "Corner Radius", 0, 18, int(self.config.get("corner_radius", 10)), " px",
            lambda v: self.config.update(corner_radius=v),
        )
        self.blur_slider = _add_slider(
            "Blur Strength", 0, 100, int(self.config.get("blur_strength", 75)), "%",
            lambda v: self.config.update(blur_strength=v),
        )
        self.space_slider = _add_slider(
            "Icon Spacing", 0, 14, int(self.config.get("item_spacing", 2)), " px",
            lambda v: self.config.update(item_spacing=v),
        )
        self.opacity_slider = _add_slider(
            "Glass Opacity", 15, 100, int(round(float(self.config.get("bar_opacity", 0.48)) * 100)), "%",
            lambda v: self.config.update(bar_opacity=v / 100.0),
        )

        # Smart adaptive contrast
        self.cb_adaptive = QCheckBox("Smart adaptive contrast (auto-flip text on light wallpapers)")
        self.cb_adaptive.setChecked(bool(self.config.get("adaptive_contrast", False)))
        self.cb_adaptive.toggled.connect(lambda c: self.config.update(adaptive_contrast=c))
        form.addRow("Theme", self.cb_adaptive)

        # Accent color selector (Windows DWM AccentColor or manual macOS override)
        acc_row = QHBoxLayout()
        acc_row.setSpacing(6)
        self._acc_group = QButtonGroup(self)
        self._acc_group.setExclusive(True)
        self._acc_btns: dict[str, QPushButton] = {}
        current_acc = str(self.config.get("accent_color", "system"))
        for key, label in (
            ("system", "Windows"),
            ("#0A84FF", "Blue"),
            ("#BF5AF2", "Purple"),
            ("#30D158", "Green"),
            ("#FF375F", "Rose"),
        ):
            btn = QPushButton(label)
            btn.setCheckable(True)
            btn.setChecked(key.lower() == current_acc.lower())
            btn.setObjectName("segBtn")
            btn.setCursor(Qt.CursorShape.PointingHandCursor)
            btn.clicked.connect(lambda _c, k=key: self.config.update(accent_color=k))
            self._acc_group.addButton(btn)
            self._acc_btns[key] = btn
            acc_row.addWidget(btn)
        acc_row.addStretch()
        form.addRow("Accent Color", acc_row)

        # Battery
        self.cb_bat_pct = QCheckBox("Show battery percentage next to icon")
        self.cb_bat_pct.setChecked(bool(self.config.get("show_battery_percent", True)))
        self.cb_bat_pct.toggled.connect(lambda c: self.config.update(show_battery_percent=c))
        form.addRow("Battery", self.cb_bat_pct)

        # Clock (notice escaped && so ampersands always render!)
        self.cb_24h = QCheckBox("Use 24-hour clock format")
        self.cb_24h.setChecked(bool(self.config.get("clock_24h", False)))
        self.cb_24h.toggled.connect(lambda c: self.config.update(clock_24h=c))
        form.addRow("Clock", self.cb_24h)

        self.cb_weekday = QCheckBox("Show weekday (e.g. Thu)")
        self.cb_weekday.setChecked(bool(self.config.get("clock_show_weekday", True)))
        self.cb_weekday.toggled.connect(lambda c: self.config.update(clock_show_weekday=c))
        form.addRow("", self.cb_weekday)

        self.cb_date = QCheckBox("Show month && day (e.g. Oct 19)")
        self.cb_date.setChecked(bool(self.config.get("clock_show_date", True)))
        self.cb_date.toggled.connect(lambda c: self.config.update(clock_show_date=c))
        form.addRow("", self.cb_date)

        self.cb_sec = QCheckBox("Show seconds")
        self.cb_sec.setChecked(bool(self.config.get("clock_show_seconds", False)))
        self.cb_sec.toggled.connect(lambda c: self.config.update(clock_show_seconds=c))
        form.addRow("", self.cb_sec)

        # Behavior
        self.cb_appbar = QCheckBox("Reserve top screen space (maximized windows sit below WinBar)")
        self.cb_appbar.setChecked(bool(self.config.get("reserve_screen_space", True)))
        self.cb_appbar.toggled.connect(lambda c: self.config.update(reserve_screen_space=c))
        form.addRow("Behavior", self.cb_appbar)

        self.cb_autohide = QCheckBox("Auto-hide in fullscreen apps && games")
        self.cb_autohide.setChecked(bool(self.config.get("auto_hide_fullscreen", True)))
        self.cb_autohide.toggled.connect(lambda c: self.config.update(auto_hide_fullscreen=c))
        form.addRow("", self.cb_autohide)

        self.cb_startup = QCheckBox("Launch WinBar automatically when Windows starts")
        self.cb_startup.setChecked(ConfigManager.is_startup_enabled())
        self.cb_startup.toggled.connect(ConfigManager.set_startup_enabled)
        form.addRow("", self.cb_startup)

        scroll.setWidget(page)
        return scroll

    def _apply_preset(self, vals: dict) -> None:
        self.config.update(**vals)
        style = str(self.config.get("bar_style", "floating"))
        if style in self._style_btns:
            self._style_btns[style].setChecked(True)
        self.height_slider.setValue(int(self.config.get("bar_height", 30)))
        self.radius_slider.setValue(int(self.config.get("corner_radius", 10)))
        self.blur_slider.setValue(int(self.config.get("blur_strength", 75)))
        self.opacity_slider.setValue(int(round(float(self.config.get("bar_opacity", 0.48)) * 100)))

    def _on_reset(self) -> None:
        self.config.reset_defaults()
        self._populate_lists()
        style = str(self.config.get("bar_style", "floating"))
        if style in self._style_btns:
            self._style_btns[style].setChecked(True)
        self.height_slider.setValue(int(self.config.get("bar_height", 30)))
        self.radius_slider.setValue(int(self.config.get("corner_radius", 10)))
        self.blur_slider.setValue(int(self.config.get("blur_strength", 75)))
        self.space_slider.setValue(int(self.config.get("item_spacing", 2)))
        self.opacity_slider.setValue(int(round(float(self.config.get("bar_opacity", 0.48)) * 100)))
        self.cb_adaptive.setChecked(bool(self.config.get("adaptive_contrast", False)))
        acc = str(self.config.get("accent_color", "system"))
        for k, b in self._acc_btns.items():
            b.setChecked(k.lower() == acc.lower())
        self.cb_bat_pct.setChecked(bool(self.config.get("show_battery_percent", True)))
        self.cb_24h.setChecked(bool(self.config.get("clock_24h", False)))
        self.cb_weekday.setChecked(bool(self.config.get("clock_show_weekday", True)))
        self.cb_date.setChecked(bool(self.config.get("clock_show_date", True)))
        self.cb_sec.setChecked(bool(self.config.get("clock_show_seconds", False)))
        self.cb_appbar.setChecked(bool(self.config.get("reserve_screen_space", True)))
        self.cb_autohide.setChecked(bool(self.config.get("auto_hide_fullscreen", True)))

    def _apply_style(self, t: MacThemeTokens) -> None:
        bg = "#1C1C20" if t.is_dark else "#F5F5F7"
        card = "#25252B" if t.is_dark else "#FFFFFF"
        border = "rgba(255, 255, 255, 0.10)" if t.is_dark else "rgba(0, 0, 0, 0.10)"
        cb_border = "rgba(255, 255, 255, 0.30)" if t.is_dark else "rgba(0, 0, 0, 0.28)"
        sb_handle = "rgba(255, 255, 255, 0.22)" if t.is_dark else "rgba(0, 0, 0, 0.22)"
        sb_hover = "rgba(255, 255, 255, 0.36)" if t.is_dark else "rgba(0, 0, 0, 0.36)"
        accent = t.accent_blue
        check_path = _ensure_check_icon_path()
        check_img = f"image: url({check_path});" if check_path else ""

        self.setStyleSheet(
            f"""
            QWidget {{
                background-color: {bg};
                color: {t.fg};
                font-size: 13px;
            }}
            QScrollArea {{
                background: transparent;
                border: none;
            }}
            QListWidget {{
                background-color: {card};
                border: 1px solid {border};
                border-radius: 10px;
                padding: 5px;
                outline: none;
            }}
            QListWidget::item {{
                padding: 5px 8px;
                border-radius: 7px;
                margin-bottom: 1px;
                font-size: 12.5px;
            }}
            QListWidget::item:hover {{
                background-color: {t.pill_hover};
            }}
            QListWidget::item:selected {{
                background-color: {accent};
                color: #FFFFFF;
            }}
            QTabWidget::pane {{
                border: 1px solid {border};
                border-radius: 12px;
                background-color: {card};
            }}
            QTabBar::tab {{
                padding: 6px 14px;
                border-radius: 7px;
                margin-right: 4px;
                background: transparent;
                color: {t.fg_muted};
            }}
            QTabBar::tab:selected {{
                background: {t.tile_bg};
                color: {t.fg};
                font-weight: 600;
            }}
            QPushButton {{
                background-color: {t.tile_bg};
                color: {t.fg};
                border: 1px solid {border};
                border-radius: 7px;
                padding: 6px 14px;
            }}
            QPushButton:hover {{
                background-color: {t.tile_bg_hover};
            }}
            QPushButton#primaryBtn {{
                background-color: {accent};
                color: #FFFFFF;
                border: none;
                font-weight: 600;
            }}
            QPushButton#segBtn {{
                padding: 5px 14px;
                border-radius: 7px;
                background-color: {t.tile_bg};
                border: 1px solid {border};
            }}
            QPushButton#segBtn:checked {{
                background-color: {accent};
                color: #FFFFFF;
                border: 1px solid {accent};
                font-weight: 600;
            }}
            /* Consistent modern rounded checkboxes */
            QCheckBox {{
                spacing: 9px;
                background: transparent;
            }}
            QCheckBox::indicator {{
                width: 17px;
                height: 17px;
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
            /* Sleek matching sliders */
            QSlider::groove:horizontal {{
                height: 6px;
                border-radius: 3px;
                background: {t.slider_track};
            }}
            QSlider::sub-page:horizontal {{
                height: 6px;
                border-radius: 3px;
                background: {accent};
            }}
            QSlider::handle:horizontal {{
                width: 16px;
                height: 16px;
                margin: -5px 0;
                border-radius: 8px;
                background: #FFFFFF;
                border: 1px solid rgba(0, 0, 0, 0.18);
            }}
            /* Slim rounded translucent scrollbar (no boxy arrows or patterned track) */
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
