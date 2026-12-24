"""WB-11–20 regressions, with native APIs and network traffic isolated."""
import ctypes as C
from ctypes import wintypes as W
from dataclasses import replace
import hashlib
import io
import json
import os
from pathlib import Path
import struct
import tempfile
import threading
import time
from types import SimpleNamespace
import unittest
from unittest.mock import MagicMock, Mock, patch

os.environ["QT_QPA_PLATFORM"] = "offscreen"
from PyQt6 import sip
from PyQt6.QtCore import QMimeData, QTimer
from PyQt6.QtTest import QTest
from PyQt6.QtWidgets import QApplication, QLineEdit, QPushButton
from support import pe_image
from winbar.bar_window import WinBarWindow
from winbar.popups.extras import ClipboardPopup
from winbar.services import local_player as music, spotlight_service as spotlight, update_service as updates
from winbar.services import native_lifecycle as lifecycle, native_wifi as wifi, system_info, taskbar_service as taskbar
from winbar.services.clipboard_history import capture, MAX_ENTRY_BYTES
from winbar.services.clip_gate import ClipGate
from winbar.services.update_job import UpdateJob
from winbar.theme import DARK_TOKENS
from winbar.ui.media_popup import MediaPopup
from winbar.ui.spotlight_popup import SpotlightPopup
from winbar.ui.update_dialog import UpdateDialog

APP = QApplication.instance() or QApplication([])


def wait_until(predicate, timeout=3):
    deadline = time.monotonic() + timeout
    while not predicate() and time.monotonic() < deadline:
        QTest.qWait(10)
    if not predicate():
        raise AssertionError("Timed out waiting for background result")


def update_info(**kwargs):
    info = updates.UpdateInfo("9", "v9", "https://example.test/release", "", "https://example.test/setup.exe", "Setup.exe", "https://example.test/portable.exe", "Portable.exe")
    return replace(info, **kwargs)


class MusicTests(unittest.TestCase):
    def test_full_index_and_search_include_tracks_after_300(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(music, "_LOCAL_CACHE", None), patch.object(music, "_MUSIC_FOLDERS", ()):
            root = Path(directory)
            for n in range(350):
                (root / f"Artist - Track {n:03}.mp3").touch()
            with patch("winbar.services.known_folders.music_folder", return_value=root):
                self.assertEqual(len(music.scan_local_music(limit=60)), 60)
                self.assertEqual(len(music.scan_local_music()), 350)
                self.assertEqual(music.search_local_music("Track 349")[0].title, "Track 349")

    def test_additional_and_redirected_folders(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(music, "_LOCAL_CACHE", None):
            root = Path(directory)
            redirected, extra = root / "Redirected", root / "Other"
            redirected.mkdir(); extra.mkdir()
            (redirected / "one.flac").touch(); (extra / "two.mp3").touch()
            with patch("winbar.services.known_folders.music_folder", return_value=redirected), patch.object(music, "_MUSIC_FOLDERS", (str(extra), str(redirected))):
                self.assertEqual(len(music.scan_local_music(force=True)), 2)

    def test_index_worker_keeps_gui_responsive_and_coalesces_refresh(self):
        entered, release = threading.Event(), threading.Event()
        def scan(**kwargs):
            entered.set(); release.wait(2)
            return [music.TrackResult("local", "Song", "Artist", "song.mp3")]
        library = music.MusicLibrary()
        with patch.object(music, "scan_local_music", side_effect=scan) as scanner:
            library.refresh()
            self.assertTrue(entered.wait(1))
            library.refresh()
            heartbeat = []
            QTimer.singleShot(0, lambda: heartbeat.append(True))
            QTest.qWait(20)
            self.assertEqual(heartbeat, [True])
            self.assertTrue(library.scanning)
            release.set()
            wait_until(lambda: not library.scanning)
            self.assertEqual(len(library.tracks), 1)
            scanner.assert_called_once()
        library.deleteLater()

    def test_local_tab_can_show_every_page_without_scanning_on_gui(self):
        library = music.MusicLibrary()
        library.tracks = [music.TrackResult("local", f"Track {n}", "A", f"{n}.mp3") for n in range(125)]
        with patch.object(music, "music_library", return_value=library), patch.object(library, "refresh"), patch.object(music, "scan_local_music", side_effect=AssertionError("GUI scan")):
            popup = MediaPopup(DARK_TOKENS)
            popup._populate_local_tab()
            self.assertTrue(any(b.text() == "Show 60 more" for b in popup.findChildren(QPushButton)))
            popup._show_more_local(); popup._show_more_local()
            self.assertEqual(popup._local_page[1].count(), 128)  # refresh, header, 125 tracks, stretch
            sip.delete(popup)
        library.deleteLater()


class CurrencyTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.patches = [patch.object(spotlight, key, value) for key, value in {
            "_fx_rates": None, "_fx_ts": 0.0, "_fx_error": "", "_fx_fetching": False,
            "_fx_last_attempt": 0.0, "FX_CACHE_FILE": Path(self.temporary.name) / "fx.json",
        }.items()]
        for context in self.patches:
            context.start()

    def tearDown(self):
        wait_until(lambda: not spotlight._fx_fetching)
        for context in reversed(self.patches):
            context.stop()
        self.temporary.cleanup()

    def test_fetch_completion_emits_and_updates_unchanged_query(self):
        response = io.BytesIO(json.dumps({"rates": {"USD": 1, "EUR": 2}}).encode())
        with patch.object(spotlight.urllib.request, "urlopen", return_value=response), patch.object(spotlight, "search_apps", return_value=[]):
            popup = SpotlightPopup(DARK_TOKENS, enable_files=False, enable_recents=False)
            popup._inp.setText("10 usd to eur")
            wait_until(lambda: any(item.kind == "currency" for _, item in popup._rows))
            result = next(item for _, item in popup._rows if item.kind == "currency")
            self.assertEqual(result.target, "20.00 EUR")
            sip.delete(popup)

    def test_loading_and_error_cannot_be_copied(self):
        with patch.object(spotlight, "_refresh_fx_async"):
            self.assertEqual(spotlight.eval_currency_conversion("10 usd to eur").state, "loading")
            spotlight._fx_error = "Offline"
            self.assertEqual(spotlight.eval_currency_conversion("10 usd to eur").state, "error")
        state = SimpleNamespace(close=Mock())
        with patch("winbar.ui.spotlight_popup.QGuiApplication.clipboard") as clipboard:
            SpotlightPopup._execute_item(state, spotlight.SpotlightResult("status", "Fetching rates…"))
            state.close.assert_not_called(); clipboard.assert_not_called()

    def test_stale_rates_show_age_and_remain_usable(self):
        spotlight._fx_rates = {"usd": 1, "eur": 2}
        spotlight._fx_ts = time.time() - spotlight.FX_TTL_SEC - 120
        with patch.object(spotlight, "_refresh_fx_async"):
            result = spotlight.eval_currency_conversion("10 usd to eur")
        self.assertEqual(result.state, "stale")
        self.assertIn("min old", result.subtitle)
        self.assertEqual(result.value, "20.00 EUR")

    def test_failed_or_empty_response_not_left_loading(self):
        with patch.object(spotlight.urllib.request, "urlopen", return_value=io.BytesIO(b'{"rates":{}}')):
            spotlight.eval_currency_conversion("10 usd to eur")
            wait_until(lambda: not spotlight._fx_fetching)
        self.assertEqual(spotlight.eval_currency_conversion("10 usd to eur").state, "error")


class ClipboardTests(unittest.TestCase):
    def mime(self, text):
        mime = QMimeData(); mime.setText(text)
        return mime

    def test_preserves_exact_text_and_bounds_history(self):
        history = []
        text = "  first\n\tsecond  \n"
        capture(history, self.mime(text), True)
        self.assertEqual(history, [text])
        for n in range(25):
            capture(history, self.mime(str(n)), True)
        self.assertEqual(len(history), 20)
        capture(history, self.mime("24"), True)
        self.assertEqual(history.count("24"), 1)

    def test_capture_off_clears_and_never_retains(self):
        history = ["old"]
        self.assertFalse(capture(history, self.mime("new"), False))
        self.assertEqual(history, [])

    def test_oversized_unicode_and_exclusion_metadata_are_rejected(self):
        for text in ("x" * (MAX_ENTRY_BYTES + 1), "漢" * 30000):
            self.assertFalse(capture([], self.mime(text), True))
        for name, value in [("ExcludeClipboardContentFromMonitorProcessing", b"1"), ("CanIncludeInClipboardHistory", b"\0" * 4)]:
            mime = self.mime("sensitive")
            mime.setData(f'application/x-qt-windows-mime;value="{name}"', value)
            self.assertFalse(capture([], mime, True))

    def test_popup_exposes_all_entries_and_search(self):
        history = [f"entry {n}" for n in range(20)]
        popup = ClipboardPopup(DARK_TOKENS, history, Mock())
        buttons = [b for b in popup.findChildren(QPushButton) if b.text().strip() in history]
        self.assertEqual(len(buttons), 20)
        popup.findChild(QLineEdit).setText("entry 19")
        self.assertEqual([b.text().strip() for b in buttons if not b.isHidden()], ["entry 19"])
        sip.delete(popup)


class DownloadValidationTests(unittest.TestCase):
    def download(self, data, info=None, content_length=None, cancel=lambda: False):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            job = root / "job"
            job.mkdir()
            response = io.BytesIO(data)
            response.headers = {"Content-Length": str(len(data) if content_length is None else content_length)}
            with patch.object(updates.tempfile, "mkdtemp", return_value=str(job)), patch.object(updates.urllib.request, "urlopen", return_value=response):
                result = updates.download_update_asset(info or update_info(), "portable", is_cancelled=cancel)
            if result is None:
                self.assertFalse(list(root.rglob("*.part")))
                self.assertFalse(list(root.rglob("*.exe")))
            else:
                self.assertEqual(result.path.read_bytes(), data)
                self.assertFalse(list(root.rglob("*.part")))
            return result is not None

    def test_metadata_size_and_digest_match(self):
        data = pe_image()
        self.assertTrue(self.download(data, update_info(portable_size=len(data), portable_digest="sha256:" + hashlib.sha256(data).hexdigest())))

    def test_size_digest_and_wrong_content_are_rejected(self):
        data = pe_image()
        self.assertFalse(self.download(data, update_info(portable_size=len(data) + 1)))
        self.assertFalse(self.download(data, update_info(portable_digest="sha256:" + "0" * 64)))
        self.assertFalse(self.download(b"<html>" + b"x" * 100003))
        self.assertFalse(self.download(b""))

    def test_cancel_cleans_partial_download(self):
        self.assertFalse(self.download(pe_image(), cancel=lambda: True))

    def test_invalid_pe_section_bounds_rejected(self):
        data = bytearray(pe_image())
        struct.pack_into("<II", data, 408, 200000, 512)
        self.assertFalse(self.download(bytes(data)))


class UpdateJobTests(unittest.TestCase):
    def test_single_job_survives_deleted_view_and_reopened_view(self):
        release = threading.Event()
        calls = []
        def download(*args, **kwargs):
            calls.append(True)
            release.wait(2)
            kwargs["on_progress"](50, 100)
            return None
        job = UpdateJob(downloader=download)
        with patch("winbar.services.update_job.update_job", return_value=job), patch("winbar.ui.update_dialog.detect_install_mode", return_value="portable"):
            first = UpdateDialog(update_info(), DARK_TOKENS)
            first._start_update()
            self.assertFalse(job.start(update_info(), "portable"))
            sip.delete(first)
            second = UpdateDialog(update_info(), DARK_TOKENS)
            self.assertFalse(second._skip_btn.isEnabled())
            self.assertFalse(second._update_btn.isEnabled())
            release.set()
            wait_until(lambda: not job.active)
            self.assertEqual(len(calls), 1)
            self.assertTrue(second._update_btn.isEnabled())
            sip.delete(second)
        job.deleteLater()

    def test_cancel_and_worker_exception_leave_recoverable_state(self):
        release = threading.Event()
        job = UpdateJob(downloader=lambda *a, **k: release.wait(1) and None)
        job.start(update_info(), "portable")
        job.cancel()
        self.assertEqual(job.state, "cancelling")
        release.set(); wait_until(lambda: not job.active)
        self.assertEqual(job.state, "cancelled")
        job._downloader = Mock(side_effect=OSError("offline"))
        job.start(update_info(), "portable")
        wait_until(lambda: not job.active)
        self.assertEqual(job.state, "failed")
        job.deleteLater()

    def test_install_happens_once_in_application_owner(self):
        artifact = updates.DownloadedUpdate(Path("fake.exe"), "portable")
        job = UpdateJob(downloader=lambda *a, **k: artifact)
        job.apply_update = Mock(return_value=True)
        job.start(update_info(), "portable")
        wait_until(lambda: job.state == "installing")
        self.assertFalse(job.start(update_info(), "portable"))
        job.apply_update.assert_called_once_with(artifact, "portable")
        job.deleteLater()


class ClipGateTests(unittest.TestCase):
    def test_delayed_measurement_cannot_commit_after_restore(self):
        gate = ClipGate(); token = gate.token(); commit = Mock(return_value=True)
        restore = Mock(return_value=True)
        self.assertTrue(gate.restore(restore))
        self.assertFalse(gate.commit(token, commit))
        self.assertFalse(gate.commit(gate.token(), commit))
        commit.assert_not_called()
        gate.enable()
        self.assertFalse(gate.commit(token, commit))
        self.assertTrue(gate.commit(gate.token(), commit))

    def test_inflight_commit_bounds_wait_and_restore_is_last(self):
        gate = ClipGate(); entered = threading.Event(); release = threading.Event(); operations = []
        def commit():
            entered.set(); release.wait(1); operations.append("clip"); return True
        token = gate.token()
        worker = threading.Thread(target=lambda: gate.commit(token, commit))
        worker.start(); self.assertTrue(entered.wait(1))
        start = time.monotonic()
        self.assertFalse(gate.restore(lambda: operations.append("restore"), timeout=0.01))
        self.assertLess(time.monotonic() - start, 0.2)
        release.set(); worker.join(1)
        self.assertTrue(gate.restore(lambda: operations.append("restore")))
        self.assertEqual(operations, ["clip", "restore"])

    def test_recovery_flag_not_cleared_when_restore_incomplete(self):
        bar = SimpleNamespace(_tb_clip_stop=True, _tb_clip_gate=Mock(), _set_clip_flag=Mock())
        bar._tb_clip_gate.restore.return_value = False
        with patch.object(taskbar, "restore_clip_region"):
            WinBarWindow._finish_clip_restore(bar)
        bar._set_clip_flag.assert_not_called()


class LifecycleTests(unittest.TestCase):
    def test_duplicate_mutex_handle_closed_and_creation_error_distinct(self):
        kernel = Mock(); kernel.CreateMutexW.return_value = 0x123456789abc
        self.assertIsNone(lifecycle.acquire_single_instance(kernel, lambda: 183))
        kernel.CloseHandle.assert_called_once_with(0x123456789abc)
        kernel.CreateMutexW.return_value = 0
        with self.assertRaises(OSError):
            lifecycle.acquire_single_instance(kernel, lambda: 5)

    def watchdog(self, open_handle=0x123456789abc, error=0, wait=0, owner="123"):
        with tempfile.TemporaryDirectory() as directory:
            flag = Path(directory) / "clip.flag"; flag.write_text(owner)
            kernel = Mock(); user = Mock()
            kernel.OpenProcess.return_value = open_handle
            kernel.WaitForSingleObject.return_value = wait
            user.FindWindowW.return_value = 10
            user.FindWindowExW.side_effect = [20, 0]
            user.SetWindowRgn.return_value = 1
            result = lifecycle.restore_watchdog(123, flag, kernel, user, lambda: error)
            return result, flag.exists(), kernel, user

    def test_watchdog_waits_with_full_handle_and_restores_all_trays(self):
        result, exists, kernel, user = self.watchdog()
        self.assertEqual(result, 0); self.assertFalse(exists)
        kernel.WaitForSingleObject.assert_called_once_with(0x123456789abc, 0xFFFFFFFF)
        kernel.CloseHandle.assert_called_once_with(0x123456789abc)
        self.assertEqual(user.SetWindowRgn.call_count, 2)

    def test_denied_or_failed_wait_preserves_recovery_flag(self):
        for args in ({"open_handle": 0, "error": 5}, {"wait": 0xFFFFFFFF, "error": 6}):
            result, exists, _, user = self.watchdog(**args)
            self.assertEqual(result, 1); self.assertTrue(exists)
            user.SetWindowRgn.assert_not_called()

    def test_exited_parent_and_newer_instance_ownership(self):
        result, exists, _, _ = self.watchdog(open_handle=0, error=87)
        self.assertEqual(result, 0); self.assertFalse(exists)
        result, exists, _, user = self.watchdog(owner="456")
        self.assertTrue(exists); user.SetWindowRgn.assert_not_called()


class TaskbarPreferencesTests(unittest.TestCase):
    def test_clock_applies_both_transitions(self):
        bar = SimpleNamespace(config={"taskbar_hide_clock": True}, _clock_hide_applied=False,
                              _taskbar_clip_mode=lambda: "none", _tb_clip_event=threading.Event(),
                              _tb_clip_timer=Mock(), _tb_clip_gate=ClipGate(), _finish_clip_restore=Mock())
        with patch.object(taskbar, "set_clock_visible", return_value=True) as setter:
            WinBarWindow._apply_taskbar_overrides(bar)
            bar.config["taskbar_hide_clock"] = False
            WinBarWindow._apply_taskbar_overrides(bar)
        self.assertEqual([call.args for call in setter.call_args_list], [(False,), (True,)])

    def test_exact_previous_values_and_missing_values_restored(self):
        registry = MagicMock()
        registry.QueryValueEx.side_effect = [FileNotFoundError(), *[(7, 4)] * 7]
        with patch.object(taskbar, "winreg", registry), patch.object(taskbar, "get_auto_hide", return_value=True), patch.object(taskbar, "set_auto_hide", return_value=True) as hide, patch.object(taskbar, "_broadcast_setting_change"):
            snapshot = taskbar.capture_preferences()
            self.assertTrue(taskbar.restore_preferences(snapshot))
            registry.DeleteValue.assert_called_once()
            self.assertEqual(registry.SetValueEx.call_count, 7)
            for call in registry.SetValueEx.call_args_list:
                self.assertEqual(call.args[-2:], (4, 7))
            hide.assert_called_once_with(True)


class FakeWlan:
    def __init__(self, open_error=0, query_error=0, scan_error=0, empty=False):
        self.open_error, self.query_error, self.scan_error = open_error, query_error, scan_error
        self.empty = empty; self.buffers = []; self.freed = []; self.closed = []

    def allocate(self, data, out):
        buffer = C.create_string_buffer(data); self.buffers.append(buffer)
        C.cast(out, C.POINTER(C.c_void_p))[0] = C.addressof(buffer)

    def WlanOpenHandle(self, version, reserved, negotiated, handle):
        C.cast(handle, C.POINTER(W.HANDLE))[0] = 0x123456789abc
        return self.open_error

    def WlanEnumInterfaces(self, handle, reserved, out):
        interface = wifi.Interface(); interface.state = 1; interface.description = "无线网络"
        self.allocate(struct.pack("<II", 0 if self.empty else 1, 0) + (b"" if self.empty else bytes(interface)), out)
        return 0

    def ssid(self, target, value):
        data = value.encode(); target.length = len(data)
        target.data[:len(data)] = data

    def WlanQueryInterface(self, handle, guid, opcode, reserved, size, data, kind):
        if self.query_error: return self.query_error
        connection = wifi.Connection(); connection.state = 1
        self.ssid(connection.association.ssid, "家のWiFi")
        connection.association.signal = 72
        self.allocate(bytes(connection), data)
        C.cast(size, C.POINTER(W.DWORD))[0] = C.sizeof(connection)
        return 0

    def WlanScan(self, *args): return self.scan_error

    def WlanGetAvailableNetworkList(self, handle, guid, flags, reserved, out):
        if self.scan_error: return self.scan_error
        records = []
        for title, signal in (("家のWiFi", 50), ("家のWiFi", 80), ("Café", 35)):
            network = wifi.AvailableNetwork(); self.ssid(network.ssid, title); network.signal = signal
            records.append(bytes(network))
        self.allocate(struct.pack("<II", len(records), 0) + b"".join(records), out)
        return 0

    def WlanFreeMemory(self, pointer): self.freed.append(pointer.value)
    def WlanCloseHandle(self, handle, reserved): self.closed.append(handle.value); return 0


class WifiTests(unittest.TestCase):
    def test_native_struct_layout_matches_windows_abi(self):
        self.assertEqual(C.sizeof(wifi.Interface), 532)
        self.assertEqual(C.sizeof(wifi.Connection), 604)
        self.assertEqual(C.sizeof(wifi.AvailableNetwork), 628)

    def test_unicode_status_network_deduplication_and_memory_cleanup(self):
        api = FakeWlan()
        result = wifi.query_wifi(True, api)
        self.assertTrue(result.connected); self.assertEqual(result.ssid, "家のWiFi")
        self.assertEqual(result.networks, [("家のWiFi", 80), ("Café", 35)])
        self.assertEqual(len(api.freed), 3)
        self.assertEqual(api.closed, [0x123456789abc])

    def test_denied_missing_adapter_and_service_off_are_explicit(self):
        self.assertEqual(wifi.query_wifi(api=FakeWlan(open_error=5)).status, "permission")
        self.assertIn("Location", wifi.query_wifi(api=FakeWlan(query_error=5)).message)
        self.assertIn("No Wi-Fi adapter", wifi.query_wifi(api=FakeWlan(empty=True)).message)
        self.assertIn("not running", wifi.query_wifi(api=FakeWlan(open_error=1062)).message)

    def test_permission_failure_does_not_invent_ethernet(self):
        denied = wifi.WifiSnapshot(status="permission", message="Location access denied")
        with patch.object(wifi, "query_wifi", return_value=denied), patch.object(wifi, "ethernet_ip", return_value=""):
            result = system_info.get_network_status()
            self.assertEqual(result.kind, "none"); self.assertIn("denied", result.detail)
        with patch.object(wifi, "query_wifi", return_value=denied), patch.object(wifi, "ethernet_ip", return_value="192.0.2.2"):
            self.assertEqual(system_info.get_network_status().kind, "ethernet")


if __name__ == "__main__":
    unittest.main()
