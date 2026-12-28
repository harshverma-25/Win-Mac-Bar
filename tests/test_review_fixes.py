"""Offscreen regressions: no real updates, registry writes, or clipboard changes."""
import io
import os
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch
from support import pe_image

os.environ["QT_QPA_PLATFORM"] = "offscreen"
from PyQt6.QtCore import Qt
from PyQt6.QtGui import QCloseEvent
from PyQt6.QtTest import QTest
from PyQt6.QtWidgets import QApplication, QCheckBox, QLineEdit, QPushButton, QSlider

from winbar import config
from winbar.bar_window import BarItem, WinBarWindow
from winbar.popups import extras, items
from winbar.services import update_service as updates
from winbar.services.countdown import Countdown
from winbar.services.spotlight_service import eval_math
from winbar.settings_window import _SidebarNav
from winbar.storage import atomic_write_text
from winbar.theme import DARK_TOKENS
from winbar.ui.controls import CapsuleSlider, PrecisionSlider, SegmentedControl, ToggleSwitch
from winbar.ui.media_popup import MediaPopup, _SeekBar
from winbar.ui.update_dialog import UpdateDialog

APP = QApplication.instance() or QApplication([])


class CopyTests(unittest.TestCase):
    def test_clipboard_buttons_copy_their_own_text(self):
        clipboard = Mock()
        with patch.object(extras.QGuiApplication, "clipboard", return_value=clipboard):
            popup = extras.ClipboardPopup(DARK_TOKENS, ["first", "second"], Mock())
            with patch.object(popup, "close"):
                buttons = [b for b in popup.findChildren(QPushButton) if b.text().strip() in ("first", "second")]
                for button in buttons:
                    button.click()
                    clipboard.setText.assert_called_with(button.text().strip())
            self.assertEqual(len(buttons), 2)
            popup.deleteLater()

    def test_copy_ip_ignores_checked_argument(self):
        clipboard = Mock()
        status = SimpleNamespace(connected=False, kind="none", ssid="", signal=0, local_ip="192.0.2.1")
        with patch.object(items.QGuiApplication, "clipboard", return_value=clipboard), patch.object(items, "list_wifi_networks", return_value=[]):
            popup = items.WifiPopup(DARK_TOKENS, status)
            with patch.object(popup, "close"):
                next(b for b in popup.findChildren(QPushButton) if "Copy Local IP" in b.text()).click()
            clipboard.setText.assert_called_once_with("192.0.2.1")
            popup.deleteLater()


class UpdateTests(unittest.TestCase):
    def info(self, portable=True, installer=True):
        return updates.UpdateInfo("9.0", "v9.0", "https://example.test", "",
                                  "https://example.test/setup" if installer else "", "Setup.exe",
                                  "https://example.test/portable" if portable else "", "Portable.exe")

    def test_artifact_selection_never_crosses_editions(self):
        with patch.object(updates.urllib.request, "urlopen") as network:
            self.assertIsNone(updates.download_update_asset(self.info(portable=False), "portable"))
            self.assertIsNone(updates.download_update_asset(self.info(installer=False), "installed"))
            self.assertIsNone(updates.download_update_asset(self.info(), "source"))
            network.assert_not_called()

    def test_download_carries_matching_artifact_type(self):
        with tempfile.TemporaryDirectory() as directory:
            for mode in ("portable", "installed"):
                response = io.BytesIO(pe_image())
                response.headers = {"Content-Length": "100003"}
                with patch.object(updates.tempfile, "mkdtemp", return_value=directory), patch.object(updates.urllib.request, "urlopen", return_value=response):
                    artifact = updates.download_update_asset(self.info(), mode)
                    self.assertEqual(artifact.mode, mode)
                    self.assertEqual(artifact.path.stat().st_size, 100003)

    def test_truncated_download_not_returned(self):
        with tempfile.TemporaryDirectory() as directory:
            response = io.BytesIO(b"x" * 100_001)
            response.headers = {"Content-Length": "200000"}
            with patch.object(updates.tempfile, "mkdtemp", return_value=directory), patch.object(updates.urllib.request, "urlopen", return_value=response):
                self.assertIsNone(updates.download_update_asset(self.info(), "portable"))
            self.assertFalse(list(Path(directory).glob("*.exe")))

    def test_launch_rejects_mismatched_metadata(self):
        with patch.object(updates.subprocess, "Popen") as launch:
            self.assertFalse(updates.launch_in_place_update(updates.DownloadedUpdate(Path("missing.exe"), "installed"), "portable"))
            launch.assert_not_called()

    def test_missing_asset_opens_manual_release_without_download(self):
        with patch("winbar.ui.update_dialog.detect_install_mode", return_value="portable"):
            dialog = UpdateDialog(self.info(portable=False), DARK_TOKENS)
        self.assertEqual(dialog._update_btn.text(), "View Release")
        with patch("winbar.ui.update_dialog.webbrowser.open") as browser, patch("winbar.ui.update_dialog.download_update_asset") as download, patch.object(dialog, "close"):
            dialog._start_update()
            browser.assert_called_once()
            download.assert_not_called()
        dialog.deleteLater()

    def test_launch_failure_restores_dialog_retry_controls(self):
        with patch("winbar.ui.update_dialog.detect_install_mode", return_value="installed"):
            dialog = UpdateDialog(self.info(), DARK_TOKENS, on_apply_update=lambda *_: False)
        dialog._update_btn.setEnabled(False)
        dialog._later_btn.setEnabled(False)
        dialog._on_finished(object(), "installed")
        self.assertTrue(dialog._update_btn.isEnabled())
        self.assertTrue(dialog._later_btn.isEnabled())
        self.assertIn("still running", dialog._status.text())
        dialog.deleteLater()

    def test_download_directory_failure_returns_clean_failure(self):
        with patch.object(updates.tempfile, "mkdtemp", side_effect=PermissionError):
            self.assertIsNone(updates.download_update_asset(self.info(), "portable"))

    def test_failed_installer_launch_returns_failure(self):
        with tempfile.TemporaryDirectory() as directory:
            exe = Path(directory) / "Setup.exe"
            exe.write_bytes(b"test")
            with patch.object(updates.subprocess, "Popen", side_effect=PermissionError):
                self.assertFalse(updates.launch_in_place_update(updates.DownloadedUpdate(exe, "installed"), "installed"))

    def test_launch_failure_keeps_app_services_running(self):
        bar = SimpleNamespace(cleanup=Mock(), _save_pending_notes=Mock(return_value=True))
        with patch.object(updates, "launch_in_place_update", return_value=False), patch.object(QApplication, "quit") as quit_app:
            self.assertFalse(WinBarWindow._apply_downloaded_update(bar, None, "portable"))
            bar.cleanup.assert_not_called()
            quit_app.assert_not_called()

    def test_success_launches_before_cleanup_and_quit(self):
        sequence = []
        bar = SimpleNamespace(cleanup=lambda: sequence.append("cleanup"), _save_pending_notes=lambda: True)
        with patch.object(updates, "launch_in_place_update", side_effect=lambda *_: sequence.append("launch") or True), patch.object(QApplication, "quit", side_effect=lambda: sequence.append("quit")):
            self.assertTrue(WinBarWindow._apply_downloaded_update(bar, None, "installed"))
        self.assertEqual(sequence, ["launch", "cleanup", "quit"])


class PersistenceTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.directory = Path(self.temporary.name)

    def tearDown(self):
        self.temporary.cleanup()

    def test_atomic_save_preserves_previous_version(self):
        target = self.directory / "config.json"
        atomic_write_text(target, "old")
        atomic_write_text(target, "new")
        self.assertEqual(target.read_text(), "new")
        self.assertEqual(target.with_name("config.json.bak").read_text(), "old")

    def test_failed_replace_keeps_live_file_and_cleans_temp(self):
        target = self.directory / "notes.txt"
        target.write_text("original")
        with patch("winbar.storage.os.replace", side_effect=PermissionError):
            with self.assertRaises(PermissionError):
                atomic_write_text(target, "replacement")
        self.assertEqual(target.read_text(), "original")
        self.assertEqual(list(self.directory.iterdir()), [target])

    def test_import_failure_does_not_commit_or_emit_success(self):
        target = self.directory / "config.json"
        imported = self.directory / "import.json"
        imported.write_text('{"font_size": 15}')
        with patch.object(config, "CONFIG_FILE", target):
            manager = config.ConfigManager()
            before = manager.data.copy()
            changed, failures = Mock(), Mock()
            manager.changed.connect(changed)
            manager.save_failed.connect(failures)
            with patch.object(config, "atomic_write_text", side_effect=PermissionError):
                self.assertFalse(manager.import_from(imported))
            self.assertEqual(manager.data, before)
            changed.assert_not_called()
            failures.assert_called_once()

    def test_notes_debounce_flush_and_failed_close(self):
        target = self.directory / "notes.txt"
        with patch.object(extras, "NOTES_FILE", target):
            popup = extras.NotesPopup(DARK_TOKENS)
            popup._editor.setPlainText("first")
            self.assertFalse(target.exists())
            self.assertEqual(popup._save_status.text(), "Saving…")
            self.assertTrue(popup._save_notes())
            popup._editor.setPlainText("second")
            with patch.object(extras, "atomic_write_text", side_effect=PermissionError):
                event = QCloseEvent()
                popup.closeEvent(event)
                self.assertFalse(event.isAccepted())
                self.assertTrue(popup._dirty)
                self.assertIn("failed", popup._save_status.text())
            self.assertEqual(target.read_text(), "first")
            self.assertTrue(popup._save_notes())
            self.assertEqual(target.read_text(), "second")
            popup.deleteLater()


class ConfigApplicationTests(unittest.TestCase):
    def test_layout_does_not_skip_other_dirty_keys(self):
        names = ("_rebuild_widgets", "_refresh_all_visuals", "_poll_weather_async", "_register_spotlight_hotkey", "_apply_taskbar_overrides", "update")
        bar = SimpleNamespace(**{name: Mock() for name in names}, _reposition_and_blur=Mock(), config={"weather_unit": "F"},
                              theme_watcher=SimpleNamespace(tokens=DARK_TOKENS), winId=lambda: 1,
                              _settings_is_alive=lambda: False)
        with patch("winbar.bar_window.load_cached_weather", return_value=("70°", "Clear")):
            WinBarWindow._on_keys_changed(bar, {}, {"layout", "weather_unit", "spotlight_hotkey", "taskbar_pill_mode"})
        for name in names:
            getattr(bar, name).assert_called_once()
        bar._reposition_and_blur.assert_not_called()
        self.assertEqual(bar._weather_temp, "70°")


class CalculatorTests(unittest.TestCase):
    def test_ordinary_calculations(self):
        for expression, expected in [("2^8", "256"), ("sqrt(81)", "9"), ("round(2.345, 2)", "2.35"), ("15% of 240", "36"), ("500 + 18%", "590")]:
            self.assertEqual(eval_math(expression)[0], expected)

    def test_literal_and_computed_limits(self):
        for expression in ("2^101", "2^(50+51)", "10^(50*3)", "(10^100)^2", "round(1.5, 101)", "2^(-101)", "sqrt(-1)", "1e101+0"):
            with self.subTest(expression=expression):
                self.assertIsNone(eval_math(expression))

    def test_limits_are_checked_before_power(self):
        with patch("winbar.services.spotlight_service.operator.pow") as power:
            self.assertIsNone(eval_math("2^(50+51)"))
            power.assert_not_called()


class KeyboardTests(unittest.TestCase):
    def test_seek_keyboard_does_not_seek_during_progress_sync(self):
        seek = _SeekBar(DARK_TOKENS)
        seek.set_duration(100)
        changed = Mock()
        seek.seek_requested.connect(changed)
        seek.set_ratio(0.5)
        changed.assert_not_called()
        QTest.keyClick(seek, Qt.Key.Key_Right)
        self.assertAlmostEqual(seek._ratio, 0.55)
        changed.assert_called_once_with(0.55)

    def test_switch_keyboard_state_and_disabled_control(self):
        switch = ToggleSwitch(False, DARK_TOKENS)
        self.assertIsInstance(switch, QCheckBox)
        changes = Mock()
        switch.toggled.connect(changes)
        QTest.keyClick(switch, Qt.Key.Key_Space)
        self.assertTrue(switch.isChecked())
        changes.assert_called_once_with(True)
        switch.setEnabled(False)
        QTest.keyClick(switch, Qt.Key.Key_Space)
        self.assertTrue(switch.isChecked())

    def test_sliders_keyboard_range_and_silent_programmatic_sync(self):
        for kind in (PrecisionSlider, CapsuleSlider):
            slider = kind(50, 0, 100, DARK_TOKENS)
            self.assertIsInstance(slider, QSlider)
            changes = Mock()
            slider.valueChanged.connect(changes)
            QTest.keyClick(slider, Qt.Key.Key_Right)
            self.assertEqual(slider.value(), 51)
            QTest.keyClick(slider, Qt.Key.Key_End)
            self.assertEqual(slider.value(), 100)
            changes.reset_mock()
            slider.setValue(40)
            self.assertEqual(slider.value(), 40)
            changes.assert_not_called()

    def test_segmented_and_sidebar_navigation(self):
        tabs = SegmentedControl([("a", "A"), ("b", "B")], "a", DARK_TOKENS)
        QTest.keyClick(tabs, Qt.Key.Key_Right)
        self.assertEqual(tabs.current_key(), "b")
        nav = _SidebarNav([("One", "clock"), ("Two", "search")], DARK_TOKENS)
        QTest.keyClick(nav, Qt.Key.Key_Down)
        self.assertEqual(nav.currentRow(), 1)

    def test_bar_and_control_center_keyboard_activation(self):
        bar_item = BarItem("clock")
        activated = Mock()
        bar_item.activated.connect(activated)
        QTest.keyClick(bar_item, Qt.Key.Key_Space)
        activated.assert_called_once_with(bar_item)
        for button in (items._CCSquareButton("sun", "Night Light", DARK_TOKENS), items._CCRowButton("wifi_3", "Wi-Fi", "Open settings", DARK_TOKENS)):
            clicked = Mock()
            button.clicked.connect(clicked)
            QTest.keyClick(button, Qt.Key.Key_Space)
            clicked.assert_called_once()
            self.assertTrue(button.accessibleName())


class TimerTests(unittest.TestCase):
    def test_delayed_ticks_and_sleep_count_as_elapsed_time(self):
        now = [0.0]
        timer = Countdown(lambda: now[0])
        timer.reset(60)
        timer.resume()
        now[0] = 23.5
        self.assertEqual(timer.remaining, 37)
        now[0] = 1000
        self.assertTrue(timer.poll())
        self.assertTrue(timer.finished)
        self.assertFalse(timer.poll())

    def test_pause_preserves_fraction_and_reset_clears_finish(self):
        now = [0.0]
        timer = Countdown(lambda: now[0])
        timer.reset(10)
        timer.resume()
        now[0] = 1.5
        timer.pause()
        now[0] = 100
        timer.resume()
        now[0] = 108.5
        self.assertTrue(timer.poll())
        timer.reset()
        self.assertFalse(timer.finished)
        self.assertFalse(timer.running)

    def test_popup_refreshes_without_reopening(self):
        state = [61, True, False]
        popup = extras.TimerPopup(DARK_TOKENS, 61, True, Mock(), Mock(), Mock(), state_provider=lambda: tuple(state))
        self.assertEqual(popup._countdown_label.text(), "01:01")
        state[:] = [0, False, True]
        popup._refresh_timer.timeout.emit()
        self.assertEqual(popup._countdown_label.text(), "00:00")
        self.assertEqual(popup._timer_status.text(), "Finished")
        self.assertFalse(popup._pause_btn.isEnabled())
        popup._refresh_timer.stop()
        popup.deleteLater()


class MediaSearchTests(unittest.TestCase):
    def test_every_edit_invalidates_previous_request(self):
        state = SimpleNamespace(_search_seq=1, _local_search_timer=Mock())
        MediaPopup._on_search_text_changed(state, "new query")
        self.assertEqual(state._search_seq, 2)

    def test_gui_slot_rejects_stale_sequence_and_query(self):
        state = SimpleNamespace(_search_seq=2, _search_inp=QLineEdit("new query"), _populate_search_results=Mock())
        MediaPopup._accept_search_results(state, 1, "old query", ["old"])
        MediaPopup._accept_search_results(state, 2, "old query", ["old"])
        state._populate_search_results.assert_not_called()
        MediaPopup._accept_search_results(state, 2, "new query", ["new"])
        state._populate_search_results.assert_called_once_with(["new"], is_local_only=False)


if __name__ == "__main__":
    unittest.main()
