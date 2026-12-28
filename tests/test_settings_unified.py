"""Tests for the redesigned two-panel Settings window and custom drag-and-drop widget board."""

from __future__ import annotations

import os
import unittest

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PyQt6.QtWidgets import QApplication

from winbar.config import ConfigManager, LAYOUT_ZONES, WIDGET_CATALOG
from winbar.settings_window import SettingsWindow, _build_palette
from winbar.theme import DARK_TOKENS, LIGHT_TOKENS, ThemeWatcher, qcolor

_APP = QApplication.instance() or QApplication([])


def _make_settings_window(layout: dict[str, list[str]] | None = None) -> tuple[SettingsWindow, ConfigManager]:
    cfg = ConfigManager()
    # Keep unit tests isolated from the user's real ~/.winbar/config.json
    cfg.save = lambda: True  # type: ignore[method-assign]
    if layout is not None:
        cfg.set_layout(
            layout.get("left", []),
            layout.get("right", []),
            layout.get("disabled", []),
        )
    tw = ThemeWatcher()
    sw = SettingsWindow(cfg, tw)
    return sw, cfg


class UnifiedSettingsTests(unittest.TestCase):
    def test_palette_colors_are_all_valid(self) -> None:
        for tokens in (DARK_TOKENS, LIGHT_TOKENS):
            pal = _build_palette(tokens)
            for field in (
                pal.bg,
                pal.sidebar,
                pal.card,
                pal.card_hover,
                pal.card_selected,
                pal.control_bg,
                pal.pill_active,
                pal.border,
                pal.border_strong,
                pal.divider,
                pal.fg,
                pal.fg_muted,
                pal.fg_dim,
                pal.nav_text,
                pal.nav_hover,
                pal.nav_selected,
                pal.accent,
                pal.toggle_off,
            ):
                self.assertTrue(qcolor(field).isValid(), f"Invalid color: {field}")

    def test_overflow_removed_and_legacy_config_migrates_to_disabled(self) -> None:
        self.assertNotIn("overflow", LAYOUT_ZONES)
        self.assertNotIn("overflow", WIDGET_CATALOG)
        cfg = ConfigManager()
        sanitized = cfg._sanitize({
            "layout": {
                "left": ["active_app"],
                "right": ["overflow", "clock"],
                "overflow": ["timer", "notes"],
                "disabled": [],
            }
        })
        lo = sanitized["layout"]
        self.assertNotIn("overflow", lo)
        self.assertNotIn("overflow", lo["right"])
        self.assertIn("timer", lo["disabled"])
        self.assertIn("notes", lo["disabled"])

    def test_all_catalog_widgets_present_once_no_duplicates(self) -> None:
        sw, _cfg = _make_settings_window()
        try:
            ids = sw._unified_list.widget_ids()
            self.assertEqual(len(ids), len(WIDGET_CATALOG))
            self.assertEqual(set(ids), set(WIDGET_CATALOG.keys()))
        finally:
            sw.close()

    def test_disable_and_reenable_restores_prior_side_without_rebuilding_rows(self) -> None:
        sw, cfg = _make_settings_window()
        try:
            self.assertIn("active_app", cfg.get("layout")["left"])
            row_before = sw._unified_rows["active_app"]
            sibling_before = sw._unified_rows["clock"]

            sw._on_unified_toggled("active_app", False)
            self.assertNotIn("active_app", cfg.get("layout")["left"])
            self.assertIn("active_app", cfg.get("layout")["disabled"])
            # Row widgets MUST be reused in-place (prevents toggle lag & shake!)
            self.assertIs(sw._unified_rows["active_app"], row_before)
            self.assertIs(sw._unified_rows["clock"], sibling_before)
            self.assertFalse(row_before.side_seg.isEnabled())

            sw._on_unified_toggled("active_app", True)
            self.assertIn("active_app", cfg.get("layout")["left"])
            self.assertNotIn("active_app", cfg.get("layout")["disabled"])
            self.assertIs(sw._unified_rows["active_app"], row_before)
            self.assertTrue(row_before.side_seg.isEnabled())
        finally:
            sw.close()

    def test_widget_search_filters_without_mutating_layout_and_disables_drag(self) -> None:
        sw, cfg = _make_settings_window()
        try:
            original = {k: list(v) for k, v in cfg.get("layout").items()}

            sw._filter_inp.setText("pomodoro")
            self.assertFalse(sw._unified_list._drag_allowed)
            visible = [wid for wid, row in sw._unified_rows.items() if not row.isHidden()]
            self.assertIn("timer", visible)
            self.assertEqual(cfg.get("layout"), original)

            sw._filter_inp.setText("zzzz_no_such_widget_xyz")
            self.assertFalse(sw._widget_empty_lbl.isHidden())
            self.assertTrue(sw._unified_list.isHidden())
            self.assertEqual(cfg.get("layout"), original)

            sw._filter_inp.setText("")
            self.assertTrue(sw._unified_list._drag_allowed)
            self.assertTrue(sw._widget_empty_lbl.isHidden())
        finally:
            sw.close()

    def test_cross_section_drag_drop_and_undo(self) -> None:
        sw, cfg = _make_settings_window()
        try:
            row_before = sw._unified_rows["clock"]
            sw._on_board_row_dropped("clock", "left", 0)
            self.assertEqual(cfg.get("layout")["left"][0], "clock")
            self.assertNotIn("clock", cfg.get("layout")["right"])
            self.assertIs(sw._unified_rows["clock"], row_before)

            sw._on_board_row_dropped("active_app", "disabled", 0)
            self.assertIn("active_app", cfg.get("layout")["disabled"])
            self.assertNotIn("active_app", cfg.get("layout")["left"])

            sw._undo_quick_layout()
            self.assertIn("active_app", cfg.get("layout")["left"])
            lo = cfg.get("layout")
            all_ids = lo["left"] + lo["right"] + lo["disabled"]
            self.assertEqual(len(all_ids), len(set(all_ids)))
        finally:
            sw.close()

    def test_side_switch_and_reorder_and_tabs(self) -> None:
        sw, cfg = _make_settings_window()
        try:
            ids_before = list(sw._unified_order)
            row_before = sw._unified_rows["clock"]
            sw._on_unified_side_changed("clock", "left")
            lo = cfg.get("layout")
            self.assertIn("clock", lo["left"])
            self.assertNotIn("clock", lo["right"])
            self.assertIs(sw._unified_rows["clock"], row_before)
            all_ids = lo["left"] + lo["right"] + lo["disabled"]
            self.assertEqual(len(all_ids), len(set(all_ids)))

            self.assertTrue(sw._unified_list.move_row(0, 1))
            self.assertEqual(sw._unified_order[0], ids_before[1])
            self.assertEqual(sw._unified_order[1], ids_before[0])

            snapshot = {k: list(v) for k, v in cfg.get("layout").items()}
            sw._on_zone_tab_changed("left")
            self.assertEqual(cfg.get("layout"), snapshot)
            self.assertTrue(sw._unified_rows[lo["right"][0]].isHidden())
            sw._on_zone_tab_changed("all")
            self.assertFalse(sw._unified_rows[lo["right"][0]].isHidden())
        finally:
            sw.close()

    def test_preset_highlight_and_sidebar_search(self) -> None:
        sw, _cfg = _make_settings_window()
        try:
            compact_btn, _ = sw._preset_buttons["Compact"]
            compact_btn.click()
            self.assertTrue(compact_btn.isChecked())
            self.assertFalse(sw._preset_buttons["Minimal"][0].isChecked())

            sw._settings_search.setText("update")
            visible_pages = [i for i in range(sw._nav.count()) if not sw._nav.item(i).isHidden()]
            self.assertIn(6, visible_pages)
            sw._settings_search.setText("no_matching_page_999")
            self.assertFalse(sw._nav_empty_lbl.isHidden())
            sw._settings_search.setText("")
            self.assertTrue(sw._nav_empty_lbl.isHidden())
        finally:
            sw.close()

    def test_consecutive_layout_toggles_keep_bar_visible(self) -> None:
        from winbar.bar_window import WinBarWindow

        cfg = ConfigManager()
        cfg.save = lambda: True  # type: ignore[method-assign]
        bar = WinBarWindow(cfg)
        try:
            bar.show()
            _APP.processEvents()
            for wid, add in (("weather", True), ("notes", True), ("weather", False), ("notes", False)):
                cfg.move_widget(wid, "right" if add else "disabled")
                _APP.processEvents()
                self.assertFalse(bar.left_island.isHidden(), f"left_island hid on {(wid, add)}")
                self.assertFalse(bar.right_island.isHidden(), f"right_island hid on {(wid, add)}")
                for key, item in bar._items.items():
                    self.assertFalse(item.isHidden(), f"item {key} hid on {(wid, add)}")
        finally:
            bar.close()
            _APP.processEvents()

    def test_clock_is_always_dead_center_and_hides_when_disabled(self) -> None:
        from winbar.bar_window import WinBarWindow, _render_battery_pill_pixmap, _render_sys_stats_pixmap
        from PyQt6.QtGui import QFont

        cfg = ConfigManager()
        cfg.save = lambda: True  # type: ignore[method-assign]
        # Make left side intentionally much heavier than right side
        cfg.set_layout(["user", "active_app", "media", "timer", "weather", "notes"], ["clock", "control_center"], [])
        bar = WinBarWindow(cfg)
        try:
            bar.resize(1440, 34)
            bar.show()
            _APP.processEvents()
            bar._position_islands()
            self.assertFalse(bar.center_island.isHidden())
            center_mid = bar.center_island.x() + bar.center_island.width() / 2.0
            bar_mid = bar.width() / 2.0
            self.assertLessEqual(abs(center_mid - bar_mid), 2.0)

            # Moving clock from right -> left keeps it dead-center
            cfg.move_widget("clock", "left")
            _APP.processEvents()
            bar._position_islands()
            center_mid2 = bar.center_island.x() + bar.center_island.width() / 2.0
            self.assertLessEqual(abs(center_mid2 - bar_mid), 2.0)

            # Disabling clock hides center island cleanly
            cfg.move_widget("clock", "disabled")
            _APP.processEvents()
            self.assertTrue(bar.center_island.isHidden())

            # Smoke-check Blood Moon ring gauges and battery pill pixmaps in dark + light
            f = QFont()
            for is_dark in (True, False):
                sr = _render_sys_stats_pixmap(38, 84, "#FFFFFF" if is_dark else "#1B1B1B", is_dark, f, 2.0)
                bp_chg = _render_battery_pill_pixmap(80, True, True, "#FFFFFF" if is_dark else "#1B1B1B", is_dark, f, 2.0)
                bp_low = _render_battery_pill_pixmap(12, False, True, "#FFFFFF" if is_dark else "#1B1B1B", is_dark, f, 2.0)
                self.assertFalse(sr.isNull())
                self.assertFalse(bp_chg.isNull())
                self.assertFalse(bp_low.isNull())
        finally:
            bar.close()
            _APP.processEvents()


if __name__ == "__main__":
    unittest.main()
