import os
import time
import unittest
from unittest.mock import MagicMock, patch

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PyQt6.QtWidgets import QApplication
import winbar.services.local_player as lp
from winbar.services.local_player import BuiltInMusicPlayer, TrackResult
from winbar.services.media_service import MediaState


class MusicPhase1Tests(unittest.TestCase):
    def setUp(self):
        self.app = QApplication.instance() or QApplication([])
        self.track = TrackResult(
            source="youtube",
            title="Test Song",
            artist="Test Artist",
            ref="https://www.youtube.com/watch?v=abcdefghijk",
            duration=200.0,
        )

    def _active_player(self) -> BuiltInMusicPlayer:
        p = BuiltInMusicPlayer()
        p._active = True
        p._play_gen = 1
        p._current_ref = self.track.ref
        p._current_track = self.track
        p._queue = [self.track, TrackResult("youtube", "Next", "A", "https://www.youtube.com/watch?v=nexttrack12")]
        p._queue_idx = 0
        p._state = MediaState(has_session=True, app_id="winbar_yt", title=self.track.title, is_playing=True, duration=200.0)
        return p

    def test_stream_ttl_is_30_minutes(self):
        self.assertEqual(lp._STREAM_TTL, 1800.0)

    def test_midsong_reconnect_works_even_after_3_startup_retries(self):
        p = self._active_player()
        # Simulate 3 startup retries already consumed
        p._retry_counts[self.track.ref] = lp.MAX_AUTO_RETRIES
        # Track played stably for >20s, now at 125s (62.5%)
        p._stream_ok_since = time.monotonic() - 60.0
        p._on_position(125_000)
        # Even if Qt emits positionChanged(0) right before errorOccurred, _last_good_pos survives!
        p._on_position(0)

        with patch.object(lp.QTimer, "singleShot") as mock_shot:
            p._schedule_retry_or_skip(self.track, 1, reason="Playback Error")
            mock_shot.assert_called_once()
            self.assertEqual(p._midsong_retries[self.track.ref], 1)
            self.assertAlmostEqual(p._resume_pos, 125.0, places=1)
            self.assertEqual(p._state.app_name, "Reconnecting at 2:05…")

        # Second mid-song drop after playing stably again -> reconnects 2/2
        p._stream_ok_since = time.monotonic() - 25.0
        with patch.object(lp.QTimer, "singleShot") as mock_shot:
            p._schedule_retry_or_skip(self.track, 1, reason="Playback Error")
            mock_shot.assert_called_once()
            self.assertEqual(p._midsong_retries[self.track.ref], 2)

        # Third mid-song drop -> exhausts budget and skips cleanly (no infinite loop!)
        p._stream_ok_since = time.monotonic() - 25.0
        with patch.object(lp.QTimer, "singleShot") as mock_shot:
            p._schedule_retry_or_skip(self.track, 1, reason="Playback Error")
            self.assertEqual(p._state.app_name, "Skipping to next…")
            mock_shot.assert_called_once()

    def test_stall_watchdog_triggers_only_when_playing_and_frozen(self):
        from PyQt6.QtMultimedia import QMediaPlayer

        p = self._active_player()
        mock_media = MagicMock()
        mock_media.playbackState.return_value = QMediaPlayer.PlaybackState.PlayingState
        p._player = mock_media
        p._last_good_pos = 72.0
        p._last_pos_change_at = time.monotonic() - (lp.STALL_TIMEOUT_SEC + 1.0)

        with patch.object(p, "_schedule_retry_or_skip") as mock_retry:
            p._check_stream_stall()
            mock_retry.assert_called_once_with(self.track, 1, reason="Stream Stalled")

        # When paused, watchdog must NOT trigger
        p._state.is_playing = False
        p._last_pos_change_at = time.monotonic() - 60.0
        with patch.object(p, "_schedule_retry_or_skip") as mock_retry:
            p._check_stream_stall()
            mock_retry.assert_not_called()

    def test_phase2_queue_actions_and_smart_preload(self):
        p = self._active_player()
        t_next = TrackResult("youtube", "Play Next", "B", "https://www.youtube.com/watch?v=playnext123")
        t_end = TrackResult("youtube", "End Song", "C", "https://www.youtube.com/watch?v=endsong1234")
        p.play_next(t_next)
        self.assertEqual(p.queue[1].ref, t_next.ref)
        p.add_to_queue(t_end)
        self.assertEqual(p.queue[-1].ref, t_end.ref)
        # Deduplication
        p.add_to_queue(t_end)
        self.assertEqual(sum(1 for t in p.queue if t.ref == t_end.ref), 1)

        # Smart preload only triggers at >=75% or <=30s left (not early)
        with patch.object(lp, "preload_youtube_stream") as mock_pre:
            p._on_position(50_000)  # 25%
            mock_pre.assert_not_called()
            p._on_position(160_000)  # 80%
            mock_pre.assert_called_once_with(t_next.ref)
            # Does not fire twice for the same track
            p._on_position(175_000)
            self.assertEqual(mock_pre.call_count, 1)

    def test_phase3_speed_sleep_timer_and_hover_dismiss(self):
        from winbar.theme import build_tokens
        from winbar.ui.media_bar import NowPlayingBarWidget

        p = self._active_player()
        p.set_playback_rate(1.5)
        self.assertEqual(p.playback_rate, 1.5)
        p.set_sleep_timer("end")
        self.assertEqual(p.sleep_timer_label, "End of track")
        with patch.object(p, "play_track") as mock_play:
            p.next_track(from_end=True)
            mock_play.assert_not_called()
            self.assertFalse(p.state.is_playing)
        self.assertEqual(p.sleep_timer_label, "Off")

        tok = build_tokens("adaptive_glass", "dark", "system")
        mb = NowPlayingBarWidget(tok)
        mb.configure("full", True, True, True)
        mb.update_state(MediaState(has_session=True, app_id="winbar_yt", title="Song", is_playing=True))
        self.assertTrue(mb._dismiss_btn.isHidden(), "dismiss btn should tuck away while playing unhovered")
        mb.update_state(MediaState(has_session=True, app_id="winbar_yt", title="Song", is_playing=False))
        self.assertFalse(mb._dismiss_btn.isHidden(), "dismiss btn should show when paused")


if __name__ == "__main__":
    unittest.main()

