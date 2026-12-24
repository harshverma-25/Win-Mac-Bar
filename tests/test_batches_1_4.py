import os
import unittest
from unittest.mock import patch

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PyQt6.QtWidgets import QApplication
from winbar.services.local_player import BuiltInMusicPlayer, TrackResult
from winbar.services.media_service import MediaState
from winbar.theme import build_tokens


class Batch1FocusStateTests(unittest.TestCase):
    def test_failed_dnd_enable_and_disable_preserve_os_state(self):
        import winbar.bar_window as bw
        from winbar.bar_window import WinBarWindow
        from winbar.config import ConfigManager

        app = QApplication.instance() or QApplication([])
        bar = WinBarWindow.__new__(WinBarWindow)
        bar._dnd_on = False
        bar._refresh_all_visuals = lambda: None

        with (
            patch.object(bw, "set_dnd_state", return_value=False),
            patch.object(bw, "get_dnd_state", return_value=False),
            patch.object(bw, "open_windows_settings") as mock_open,
        ):
            res = WinBarWindow._toggle_dnd(bar)
            self.assertFalse(res)
            self.assertFalse(bar._dnd_on)
            mock_open.assert_called_once_with("ms-settings:quiethours")

        bar._dnd_on = True
        with (
            patch.object(bw, "set_dnd_state", return_value=False),
            patch.object(bw, "get_dnd_state", return_value=True),
            patch.object(bw, "open_windows_settings") as mock_open,
        ):
            res = WinBarWindow._toggle_dnd(bar)
            self.assertTrue(res)
            self.assertTrue(bar._dnd_on)
            mock_open.assert_called_once_with("ms-settings:quiethours")

        with patch.object(bw, "set_dnd_state", return_value=True):
            res = WinBarWindow._toggle_dnd(bar)
            self.assertFalse(res)
            self.assertFalse(bar._dnd_on)
        _ = (app, ConfigManager)


class Batch2EndOfQueueTests(unittest.TestCase):
    def _make_player(self, count: int, repeat: str = "off") -> BuiltInMusicPlayer:
        p = BuiltInMusicPlayer()
        p._repeat_mode = repeat
        p._queue = [TrackResult("local", f"Track {i}", "Artist", f"C:/fake_{i}.mp3", 120.0) for i in range(count)]
        p._queue_idx = count - 1
        p._current_track = p._queue[-1]
        p._state = MediaState(has_session=True, app_id="winbar_local", title=p._current_track.title, is_playing=True)
        return p

    def test_end_of_local_queue_stops_with_repeat_off(self):
        for n in (1, 2):
            p = self._make_player(n, repeat="off")
            with patch.object(p, "play_track") as mock_play:
                p.next_track(from_end=True)
                mock_play.assert_not_called()
                self.assertFalse(p.state.is_playing)
                self.assertEqual(len(p.queue), n)

    def test_repeat_one_and_all_and_manual_next(self):
        p_one = self._make_player(2, repeat="one")
        with patch.object(p_one, "seek") as mock_seek:
            p_one.next_track(from_end=True)
            mock_seek.assert_called_once_with(0)

        p_all = self._make_player(2, repeat="all")
        with patch.object(p_all, "play_track") as mock_play:
            p_all.next_track(from_end=True)
            mock_play.assert_called_once_with(p_all.queue[0])

        p_man = self._make_player(2, repeat="off")
        with patch.object(p_man, "play_track") as mock_play:
            p_man.next_track(from_end=False)
            mock_play.assert_called_once_with(p_man.queue[0])


class Batch3SettingsContrastTests(unittest.TestCase):
    def test_btn_style_tracks_light_and_dark_themes(self):
        from winbar.settings_window import SettingsWindow

        app = QApplication.instance() or QApplication([])
        sw = SettingsWindow.__new__(SettingsWindow)
        light = build_tokens("daylight_pearl", "light", "system")
        dark = build_tokens("adaptive_glass", "dark", "system")
        css_light = SettingsWindow._btn_style(sw, light)
        css_dark = SettingsWindow._btn_style(sw, dark)
        self.assertIn(f"color: {light.fg}", css_light)
        self.assertNotIn("color: #FFFFFF", css_light)
        self.assertIn("QPushButton:focus", css_light)
        self.assertIn(f"color: {dark.fg}", css_dark)
        _ = app


if __name__ == "__main__":
    unittest.main()

