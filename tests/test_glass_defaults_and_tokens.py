"""Regression tests for v2 Phase 1 (glass defaults/migration) and Phase 2 (shared tokens)."""

from __future__ import annotations

import unittest

from winbar.config import DEFAULT_CONFIG, ConfigManager
from winbar.theme import (
    PRESET_ORDER,
    acrylic_tint_alpha,
    build_tokens,
    glass_scrim_alpha,
    qcolor,
    tokens_with_accent,
)


class GlassDefaultsAndTokensTests(unittest.TestCase):
    def test_fresh_defaults_enable_popup_blur_and_reconcile_bar_opacity(self) -> None:
        self.assertTrue(DEFAULT_CONFIG["popup_blur"])
        self.assertAlmostEqual(DEFAULT_CONFIG["bar_opacity"], 0.48)

    def test_adaptive_dark_popup_matches_bar_dynamic_glass_tint(self) -> None:
        tokens = build_tokens(preset_id="adaptive_glass", theme_mode="dark", accent_pref="system")
        self.assertEqual(tokens.popup_bg_rgb, tokens.bar_bg_rgb)
        self.assertLess(tokens.popup_surface_alpha_blur, 0.70)

    def test_saved_user_values_survive_sanitize(self) -> None:
        mgr = ConfigManager.__new__(ConfigManager)
        sanitized = mgr._sanitize({"popup_blur": False, "bar_opacity": 1.0})
        self.assertFalse(sanitized["popup_blur"])
        self.assertAlmostEqual(sanitized["bar_opacity"], 1.0)

    def test_all_seven_presets_expose_valid_material_and_focus_tokens(self) -> None:
        self.assertEqual(len(PRESET_ORDER), 7)
        for preset_id in PRESET_ORDER:
            t = build_tokens(preset_id=preset_id, theme_mode="auto", accent_pref="system")
            self.assertGreater(t.popup_blur_alpha, 0.0)
            self.assertLessEqual(t.popup_blur_alpha, 1.0)
            self.assertGreater(t.popup_surface_alpha_blur, 0.0)
            self.assertLessEqual(t.popup_surface_alpha_blur, 1.0)
            self.assertTrue(qcolor(t.surface_card).isValid())
            self.assertTrue(qcolor(t.surface_card_elevated).isValid())
            self.assertTrue(qcolor(t.border_subtle).isValid())
            self.assertTrue(qcolor(t.border_strong).isValid())
            self.assertTrue(qcolor(t.focus_ring).isValid())
            self.assertTrue(qcolor(t.text_disabled).isValid())

    def test_custom_accent_updates_focus_ring_token(self) -> None:
        base = build_tokens(preset_id="liquid_obsidian", theme_mode="dark", accent_pref="system")
        custom = tokens_with_accent(base, "#FF9F0A")
        self.assertEqual(custom.focus_ring.upper(), "#FF9F0A")

    def test_unified_glass_formulas_scale_and_fallback_cleanly(self) -> None:
        self.assertEqual(acrylic_tint_alpha(0.5, 0, is_dark=True), 0.0)
        low_dark = acrylic_tint_alpha(0.15, 100, is_dark=True)
        high_dark = acrylic_tint_alpha(0.90, 100, is_dark=True)
        self.assertGreater(high_dark, low_dark)
        self.assertGreaterEqual(low_dark, 0.28)
        self.assertLessEqual(high_dark, 0.62)
        self.assertGreater(glass_scrim_alpha(0.15, 0, is_dark=True), 0.80)
        self.assertLess(glass_scrim_alpha(0.15, 100, is_dark=True), 0.15)
        self.assertGreater(glass_scrim_alpha(0.15, 100, is_dark=False), glass_scrim_alpha(0.15, 100, is_dark=True))


if __name__ == "__main__":
    unittest.main()

