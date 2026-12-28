"""Unit tests verifying the unified Fluent 2 design tokens and ui/styles.py module."""

from __future__ import annotations

import re
import unittest
from pathlib import Path

from winbar.theme import (
    POPUP_GAP,
    POPUP_PADDING,
    PRESET_ORDER,
    RADIUS_CARD,
    RADIUS_CONTROL,
    RADIUS_POPUP,
    RADIUS_SHELL,
    ROW_HEIGHT,
    build_tokens,
    tokens_with_accent,
)
from winbar.ui import styles


class UiStylesTests(unittest.TestCase):
    def test_unified_fluent_geometry_constants(self) -> None:
        self.assertEqual(RADIUS_SHELL, 16)
        self.assertEqual(RADIUS_POPUP, 16)
        self.assertEqual(RADIUS_CARD, 8)
        self.assertEqual(RADIUS_CONTROL, 6)
        self.assertEqual(POPUP_PADDING, 12)
        self.assertEqual(POPUP_GAP, 8)
        self.assertEqual(ROW_HEIGHT, 36)

    def test_styles_module_contains_no_hardcoded_hex_colors(self) -> None:
        source = Path(styles.__file__).read_text(encoding="utf-8")
        self.assertEqual(re.findall(r"#[0-9A-Fa-f]{6}\b", source), [])

    def test_all_style_helpers_work_across_all_presets_and_custom_accent(self) -> None:
        for preset_id in PRESET_ORDER:
            for mode in ("dark", "light"):
                t = tokens_with_accent(build_tokens(preset_id, mode, "system"), "#0067C0")
                self.assertIn(t.focus_ring, styles.row_button_style(t))
                self.assertIn(t.focus_ring, styles.input_style(t))
                self.assertIn(t.focus_ring, styles.icon_button_style(t))
                self.assertIn(t.border_subtle, styles.card_style(t, elevated=False))
                self.assertIn(t.border_strong, styles.card_style(t, elevated=True))
                self.assertIn(t.tile_active_bg, styles.chip_style(t, accent=True))
                self.assertIn(t.divider, styles.divider_style(t))


if __name__ == "__main__":
    unittest.main()

