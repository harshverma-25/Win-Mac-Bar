"""Regression tests for WinRT dependency parity, unified packaging, WinDLL isolation, and COM threading."""

from __future__ import annotations

import concurrent.futures
import logging
import re
import threading
import unittest
from pathlib import Path
from unittest import mock

from winbar.config import ConfigManager, DEFAULT_CONFIG, WIDGET_CATALOG
from winbar.services import diagnostics
from winbar.services.system_info import _WmiBrightness
from winbar.ui.media_popup import MediaPopup

ROOT = Path(__file__).resolve().parent.parent


class DependencyAndPackagingTests(unittest.TestCase):
    def test_all_imported_winrt_packages_listed_in_requirements(self) -> None:
        req_text = (ROOT / "requirements.txt").read_text(encoding="utf-8").lower()
        imported: set[str] = set()
        for py in (ROOT / "winbar").rglob("*.py"):
            src = py.read_text(encoding="utf-8")
            for m in re.findall(r"winrt\.windows\.([a-z0-9_]+(?:\.[a-z0-9_]+)*)", src, re.I):
                parts = m.split(".")
                if len(parts) >= 2:
                    imported.add(f"winrt-windows.{parts[0]}.{parts[1]}".lower())
        self.assertTrue(imported, "Expected at least one WinRT import in winbar/")
        missing = sorted(pkg for pkg in imported if pkg not in req_text)
        self.assertEqual(missing, [], f"Missing WinRT packages in requirements.txt: {missing}")

    def test_release_workflow_reuses_winbar_spec_for_portable(self) -> None:
        spec = (ROOT / "WinBar.spec").read_text(encoding="utf-8")
        for mod in (
            "winbar.services.radio_service",
            "winbar.services.diagnostics",
            "winbar.ui.styles",
        ):
            self.assertIn(mod, spec)
        self.assertIn("WINBAR_PORTABLE", spec)
        self.assertIn("WinBar-Portable", spec)

        rel = (ROOT / ".github" / "workflows" / "release.yml").read_text(encoding="utf-8")
        self.assertIn("WINBAR_PORTABLE", rel)
        self.assertNotIn("--hidden-import", rel, "release.yml should reuse WinBar.spec instead of duplicating hidden imports")

    def test_no_global_ctypes_windll_in_winbar(self) -> None:
        offenders: list[str] = []
        for py in sorted((ROOT / "winbar").rglob("*.py")):
            for idx, line in enumerate(py.read_text(encoding="utf-8").splitlines(), 1):
                if line.lstrip().startswith("#"):
                    continue
                if re.search(r"\b(?:ctypes|C)\.windll\b", line):
                    offenders.append(f"{py.relative_to(ROOT).as_posix()}:{idx}")
        self.assertEqual(offenders, [], f"Found global ctypes.windll usages: {offenders}")


class DiagnosticsAndComThreadingTests(unittest.TestCase):
    def test_hresult_name_distinguishes_wrong_thread_and_changed_mode(self) -> None:
        wrong = diagnostics.hresult_name(0x8001010E)
        changed = diagnostics.hresult_name(0x80010106)
        self.assertIn("RPC_E_WRONG_THREAD", wrong)
        self.assertIn("0x8001010E", wrong)
        self.assertIn("RPC_E_CHANGED_MODE", changed)
        self.assertIn("0x80010106", changed)
        self.assertNotEqual(wrong, changed)

    def test_log_warning_ratelimited_suppresses_and_reports_count(self) -> None:
        key = "_test_rl_key"
        with diagnostics._RATE_LOCK:
            diagnostics._LAST_LOG.pop(key, None)
        with mock.patch.object(logging, "warning") as warn:
            diagnostics.log_warning_ratelimited(key, "boom %s", "a", interval_s=10.0)
            diagnostics.log_warning_ratelimited(key, "boom %s", "b", interval_s=10.0)
            diagnostics.log_warning_ratelimited(key, "boom %s", "c", interval_s=10.0)
            self.assertEqual(warn.call_count, 1)
            # Expire rate window and verify suppressed count is emitted.
            with diagnostics._RATE_LOCK:
                diagnostics._LAST_LOG[key] = (0.0, diagnostics._LAST_LOG[key][1])
            diagnostics.log_warning_ratelimited(key, "boom %s", "d", interval_s=10.0)
            self.assertEqual(warn.call_count, 2)
            self.assertIn("suppressed 2 similar", warn.call_args[0][0])

    def test_wmi_brightness_pins_all_calls_to_single_worker_thread(self) -> None:
        worker = _WmiBrightness(timeout_s=2.0)
        seen_tids: list[int] = []
        set_values: list[int] = []
        lock = threading.Lock()

        def fake_get() -> int:
            with lock:
                seen_tids.append(threading.get_ident())
            return 55

        def fake_set(val: int) -> bool:
            with lock:
                seen_tids.append(threading.get_ident())
                set_values.append(val)
            return True

        worker._get_on_worker = fake_get  # type: ignore[method-assign]
        worker._set_on_worker = fake_set  # type: ignore[method-assign]
        worker._uninit_com_on_worker = lambda: None  # type: ignore[method-assign]
        try:
            with concurrent.futures.ThreadPoolExecutor(max_workers=6) as ex:
                vals = list(ex.map(lambda _: worker.get(), range(12)))
            self.assertEqual(vals, [55] * 12)
            self.assertTrue(worker.set(72, wait=True))
            self.assertEqual(len(set(seen_tids)), 1, f"Expected single worker thread, saw {seen_tids}")
            self.assertNotEqual(seen_tids[0], threading.get_ident())
            self.assertEqual(set_values, [72])
        finally:
            worker.shutdown(timeout_s=1.0)
            self.assertTrue(worker._stopped)


class ConfigSanitizeAndMediaBadgeTests(unittest.TestCase):
    def test_sanitize_migrates_legacy_zones_and_strips_removed_widgets(self) -> None:
        cfg = ConfigManager.__new__(ConfigManager)
        sanitized = cfg._sanitize(
            {
                "layout": {
                    "left": ["active_app", "wifi", "volume"],
                    "right": ["clock", "battery"],
                    "overflow": ["weather"],
                    "hidden": ["notes"],
                },
                "bar_style": "invalid_style",
                "accent_color": "not-a-color",
                "bar_height": 999,
                "bar_opacity": 0.01,
                "font_size": 42.0,
            }
        )
        all_wids = sanitized["layout"]["left"] + sanitized["layout"]["right"] + sanitized["layout"]["disabled"]
        self.assertEqual(set(all_wids), set(WIDGET_CATALOG.keys()))
        self.assertEqual(len(all_wids), len(WIDGET_CATALOG))
        self.assertIn("weather", sanitized["layout"]["disabled"])
        self.assertIn("notes", sanitized["layout"]["disabled"])
        self.assertEqual(sanitized["bar_style"], "floating")
        self.assertEqual(sanitized["accent_color"], "system")
        self.assertEqual(sanitized["bar_height"], 40)
        self.assertEqual(sanitized["bar_opacity"], 0.15)
        self.assertEqual(sanitized["font_size"], 15.0)
        self.assertEqual(set(sanitized.keys()), set(DEFAULT_CONFIG.keys()))

    def test_media_source_badge_normalizes_youtube_loading(self) -> None:
        class _FakeState:
            def __init__(self, app_id: str, app_name: str) -> None:
                self.app_id = app_id
                self.app_name = app_name

        self.assertEqual(MediaPopup._source_badge_text(_FakeState("winbar_yt", "Loading…")), "YouTube")
        self.assertEqual(MediaPopup._source_badge_text(_FakeState("winbar_yt", "Buffering...")), "YouTube")
        self.assertEqual(MediaPopup._source_badge_text(_FakeState("spotify", "Spotify Desktop")), "Spotify")


if __name__ == "__main__":
    unittest.main()

