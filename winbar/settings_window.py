"""macOS-style GUI Preferences window with live drag-and-drop Left/Right/Hidden ranking."""

from __future__ import annotations

from PyQt6.QtCore import Qt, pyqtSignal
from PyQt6.QtGui import QFont
from PyQt6.QtWidgets import (
    QAbstractItemView,
    QCheckBox,
    QFormLayout,
    QHBoxLayout,
    QLabel,
    QListWidget,
    QListWidgetItem,
    QPushButton,
    QSlider,
    QTabWidget,
    QVBoxLayout,
    QWidget,
)

from winbar.config import ConfigManager, WIDGET_CATALOG
from winbar.theme import MacThemeTokens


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
        self.setMinimumWidth(190)
        self.setMinimumHeight(290)
        self.setSpacing(3)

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
        self.resize(700, 540)
        self.setWindowFlags(self.windowFlags() | Qt.WindowType.WindowStaysOnTopHint)

        root = QVBoxLayout(self)
        root.setContentsMargins(18, 16, 18, 16)
        root.setSpacing(12)

        title = QLabel("WinBar Preferences")
        tf = QFont()
        tf.setPixelSize(18)
        tf.setWeight(QFont.Weight.DemiBold)
        title.setFont(tf)
        root.addWidget(title)

        sub = QLabel("Drag icons between Left Side, Right Side, and Hidden (•••). Drag up/down to change rank. Changes apply live.")
        sub.setStyleSheet(f"color: {tokens.fg_muted}; font-size: 12px;")
        root.addWidget(sub)

        self.tabs = QTabWidget()
        self.tabs.addTab(self._build_layout_tab(), "Layout && Order")
        self.tabs.addTab(self._build_general_tab(), "Appearance && Clock")
        root.addWidget(self.tabs, 1)

        footer = QHBoxLayout()
        reset_btn = QPushButton("Reset to macOS Defaults")
        reset_btn.clicked.connect(self._on_reset)
        footer.addWidget(reset_btn)
        footer.addStretch()
        done_btn = QPushButton("Done")
        done_btn.setDefault(True)
        done_btn.clicked.connect(self.close)
        footer.addWidget(done_btn)
        root.addLayout(footer)

        self._apply_style(tokens)

    def _build_layout_tab(self) -> QWidget:
        page = QWidget()
        row = QHBoxLayout(page)
        row.setContentsMargins(10, 12, 10, 10)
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
                item = QListWidgetItem(f"{meta['label']}")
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
        page = QWidget()
        form = QFormLayout(page)
        form.setContentsMargins(16, 16, 16, 16)
        form.setSpacing(14)

        # Bar Height
        h_row = QHBoxLayout()
        self.height_slider = QSlider(Qt.Orientation.Horizontal)
        self.height_slider.setRange(24, 36)
        self.height_slider.setValue(int(self.config.get("bar_height", 28)))
        h_lbl = QLabel(f"{self.height_slider.value()} px")
        h_lbl.setFixedWidth(48)
        self.height_slider.valueChanged.connect(lambda v: (h_lbl.setText(f"{v} px"), self.config.update(bar_height=v)))
        h_row.addWidget(self.height_slider, 1)
        h_row.addWidget(h_lbl)
        form.addRow("Bar Height", h_row)

        # Icon Spacing
        s_row = QHBoxLayout()
        self.space_slider = QSlider(Qt.Orientation.Horizontal)
        self.space_slider.setRange(0, 14)
        self.space_slider.setValue(int(self.config.get("item_spacing", 2)))
        s_lbl = QLabel(f"{self.space_slider.value()} px")
        s_lbl.setFixedWidth(48)
        self.space_slider.valueChanged.connect(lambda v: (s_lbl.setText(f"{v} px"), self.config.update(item_spacing=v)))
        s_row.addWidget(self.space_slider, 1)
        s_row.addWidget(s_lbl)
        form.addRow("Icon Spacing", s_row)

        # Glass Opacity
        o_row = QHBoxLayout()
        self.opacity_slider = QSlider(Qt.Orientation.Horizontal)
        self.opacity_slider.setRange(30, 100)
        self.opacity_slider.setValue(int(round(float(self.config.get("bar_opacity", 0.72)) * 100)))
        o_lbl = QLabel(f"{self.opacity_slider.value()}%")
        o_lbl.setFixedWidth(48)
        self.opacity_slider.valueChanged.connect(
            lambda v: (o_lbl.setText(f"{v}%"), self.config.update(bar_opacity=v / 100.0))
        )
        o_row.addWidget(self.opacity_slider, 1)
        o_row.addWidget(o_lbl)
        form.addRow("Glass Opacity", o_row)

        # Toggles
        self.cb_bat_pct = QCheckBox("Show battery percentage next to icon")
        self.cb_bat_pct.setChecked(bool(self.config.get("show_battery_percent", True)))
        self.cb_bat_pct.toggled.connect(lambda c: self.config.update(show_battery_percent=c))
        form.addRow("Battery", self.cb_bat_pct)

        self.cb_24h = QCheckBox("Use 24-hour clock format")
        self.cb_24h.setChecked(bool(self.config.get("clock_24h", False)))
        self.cb_24h.toggled.connect(lambda c: self.config.update(clock_24h=c))
        form.addRow("Clock", self.cb_24h)

        self.cb_weekday = QCheckBox("Show weekday (e.g. Thu)")
        self.cb_weekday.setChecked(bool(self.config.get("clock_show_weekday", True)))
        self.cb_weekday.toggled.connect(lambda c: self.config.update(clock_show_weekday=c))
        form.addRow("", self.cb_weekday)

        self.cb_date = QCheckBox("Show month & day (e.g. Oct 19)")
        self.cb_date.setChecked(bool(self.config.get("clock_show_date", True)))
        self.cb_date.toggled.connect(lambda c: self.config.update(clock_show_date=c))
        form.addRow("", self.cb_date)

        self.cb_sec = QCheckBox("Show seconds")
        self.cb_sec.setChecked(bool(self.config.get("clock_show_seconds", False)))
        self.cb_sec.toggled.connect(lambda c: self.config.update(clock_show_seconds=c))
        form.addRow("", self.cb_sec)

        self.cb_appbar = QCheckBox("Reserve top screen space (maximized windows sit below WinBar)")
        self.cb_appbar.setChecked(bool(self.config.get("reserve_screen_space", True)))
        self.cb_appbar.toggled.connect(lambda c: self.config.update(reserve_screen_space=c))
        form.addRow("Behavior", self.cb_appbar)

        self.cb_autohide = QCheckBox("Auto-hide in fullscreen apps & games")
        self.cb_autohide.setChecked(bool(self.config.get("auto_hide_fullscreen", True)))
        self.cb_autohide.toggled.connect(lambda c: self.config.update(auto_hide_fullscreen=c))
        form.addRow("", self.cb_autohide)

        self.cb_startup = QCheckBox("Launch WinBar automatically when Windows starts")
        self.cb_startup.setChecked(ConfigManager.is_startup_enabled())
        self.cb_startup.toggled.connect(ConfigManager.set_startup_enabled)
        form.addRow("", self.cb_startup)

        return page

    def _on_reset(self) -> None:
        self.config.reset_defaults()
        self._populate_lists()
        self.height_slider.setValue(int(self.config.get("bar_height", 28)))
        self.space_slider.setValue(int(self.config.get("item_spacing", 2)))
        self.opacity_slider.setValue(int(round(float(self.config.get("bar_opacity", 0.72)) * 100)))
        self.cb_bat_pct.setChecked(bool(self.config.get("show_battery_percent", True)))
        self.cb_24h.setChecked(bool(self.config.get("clock_24h", False)))
        self.cb_weekday.setChecked(bool(self.config.get("clock_show_weekday", True)))
        self.cb_date.setChecked(bool(self.config.get("clock_show_date", True)))
        self.cb_sec.setChecked(bool(self.config.get("clock_show_seconds", False)))
        self.cb_appbar.setChecked(bool(self.config.get("reserve_screen_space", True)))
        self.cb_autohide.setChecked(bool(self.config.get("auto_hide_fullscreen", True)))

    def _apply_style(self, t: MacThemeTokens) -> None:
        bg = "#1E1E22" if t.is_dark else "#F5F5F7"
        card = "#2A2A30" if t.is_dark else "#FFFFFF"
        border = "rgba(255,255,255,0.12)" if t.is_dark else "rgba(0,0,0,0.10)"
        self.setStyleSheet(
            f"""
            QWidget {{
                background-color: {bg};
                color: {t.fg};
                font-size: 13px;
            }}
            QListWidget {{
                background-color: {card};
                border: 1px solid {border};
                border-radius: 10px;
                padding: 6px;
                outline: none;
            }}
            QListWidget::item {{
                padding: 5px 10px;
                border-radius: 7px;
                margin-bottom: 1px;
            }}
            QListWidget::item:selected {{
                background-color: {t.accent_blue};
                color: #FFFFFF;
            }}
            QTabWidget::pane {{
                border: 1px solid {border};
                border-radius: 10px;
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
            QCheckBox {{
                spacing: 8px;
                background: transparent;
            }}
            """
        )
