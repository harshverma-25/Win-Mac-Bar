"""Non-blocking Windows SMTC (GlobalSystemMediaTransportControls) media service.

Runs its own asyncio event loop on a daemon thread, subscribes to SMTC events for
instant updates, supports multi-app session switching, and falls back gracefully
to `keybd_event` media keys when no SMTC session exists or winrt is unavailable.
"""

from __future__ import annotations

import asyncio
import logging
import os
import threading
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from PyQt6.QtCore import QObject, QTimer, pyqtSignal

from winbar.services.system_info import (
    VK_MEDIA_NEXT_TRACK,
    VK_MEDIA_PLAY_PAUSE,
    VK_MEDIA_PREV_TRACK,
    send_media_key,
)

# Clean friendly display names for common source_app_user_model_id values
_APP_DISPLAY_MAP: dict[str, str] = {
    "spotify": "Spotify",
    "brave": "Brave",
    "chrome": "Chrome",
    "msedge": "Edge",
    "firefox": "Firefox",
    "opera": "Opera",
    "zunemusic": "Media Player",
    "microsoft.media": "Media Player",
    "foobar2000": "Foobar2000",
    "vlc": "VLC",
    "applemusic": "Apple Music",
    "itunes": "iTunes",
    "tidal": "TIDAL",
    "musicbee": "MusicBee",
    "ytmusic": "YouTube Music",
}


def format_app_name(app_id: str) -> str:
    """Map source_app_user_model_id to a clean short label."""
    if not app_id:
        return "Media"
    low = app_id.lower()
    for key, label in _APP_DISPLAY_MAP.items():
        if key in low:
            return label
    stem = app_id.split("!")[0].split(".")[-1].replace(".exe", "").strip()
    return stem[:16].title() or "Media"


def format_duration(seconds: float) -> str:
    """Format seconds as M:SS or H:MM:SS."""
    total = max(0, int(round(seconds)))
    h, rem = divmod(total, 3600)
    m, s = divmod(rem, 60)
    if h > 0:
        return f"{h}:{m:02d}:{s:02d}"
    return f"{m}:{s:02d}"


def open_spotify() -> None:
    try:
        os.startfile("spotify:")  # type: ignore[attr-defined]
    except Exception as exc:
        logging.warning("Failed to open Spotify: %s", exc)


def open_music_folder() -> None:
    try:
        from winbar.services.known_folders import music_folder
        music = music_folder()
        music.mkdir(parents=True, exist_ok=True)
        os.startfile(str(music))  # type: ignore[attr-defined]
    except Exception as exc:
        logging.warning("Failed to open Music folder: %s", exc)


@dataclass
class MediaState:
    has_session: bool = False
    app_id: str = ""
    app_name: str = ""
    title: str = ""
    artist: str = ""
    album: str = ""
    is_playing: bool = False
    position: float = 0.0
    duration: float = 0.0
    thumbnail_bytes: bytes | None = None
    sessions: list[tuple[str, str]] = field(default_factory=list)  # [(app_id, display_name)]

    @property
    def track_key(self) -> tuple[str, str, str]:
        return (self.app_id, self.title, self.artist)


class MediaService(QObject):
    """Qt-friendly SMTC controller with multi-app session support and lazy startup."""

    state_changed = pyqtSignal(object)  # MediaState
    progress_changed = pyqtSignal(float, float)  # (position_sec, duration_sec)
    _internal_state = pyqtSignal(object)  # thread-safe handoff from asyncio worker

    def __init__(self, parent: QObject | None = None) -> None:
        super().__init__(parent)
        self._state = MediaState()
        self._selected_app_id: str | None = None
        self._started = False
        self._stopping = False
        self._loop: asyncio.AbstractEventLoop | None = None
        self._thread: threading.Thread | None = None
        self._manager: Any = None
        self._active_session: Any = None
        self._session_tokens: list[tuple[str, Any]] = []
        self._mgr_tokens: list[tuple[str, Any]] = []
        self._last_thumb_key: tuple[str, str, str] | None = None
        self._last_thumb_bytes: bytes | None = None
        self._last_pos_tick: float = 0.0
        self._winrt_available = False

        self._internal_state.connect(self._apply_state_on_ui)

        # Lightweight 1s local UI timer running ONLY while is_playing is True
        self._progress_timer = QTimer(self)
        self._progress_timer.setInterval(1000)
        self._progress_timer.timeout.connect(self._tick_progress)

    @property
    def state(self) -> MediaState:
        return self._state

    def start(self) -> None:
        """Start the background SMTC asyncio thread (idempotent, non-blocking)."""
        if self._started or self._stopping:
            return
        self._started = True
        self._thread = threading.Thread(target=self._thread_main, name="WinBar-SMTC", daemon=True)
        self._thread.start()

    def stop(self) -> None:
        """Cleanly unsubscribe SMTC handlers, stop loop, and stop progress timer."""
        self._stopping = True
        self._progress_timer.stop()
        loop = self._loop
        if loop is not None and loop.is_running():
            try:
                fut = asyncio.run_coroutine_threadsafe(self._async_cleanup(), loop)
                fut.result(timeout=1.5)
            except Exception:
                pass
            try:
                loop.call_soon_threadsafe(loop.stop)
            except Exception:
                pass
        self._loop = None

    def _tick_progress(self) -> None:
        if not self._state.is_playing or not self._state.has_session:
            self._progress_timer.stop()
            return
        now = time.monotonic()
        elapsed = max(0.0, now - self._last_pos_tick)
        self._last_pos_tick = now
        if self._state.duration > 0:
            self._state.position = min(self._state.duration, self._state.position + elapsed)
        else:
            self._state.position += elapsed
        self.progress_changed.emit(self._state.position, self._state.duration)

    def _apply_state_on_ui(self, new_state: MediaState) -> None:
        self._state = new_state
        self._last_pos_tick = time.monotonic()
        if new_state.has_session and new_state.is_playing:
            if not self._progress_timer.isActive():
                self._progress_timer.start()
        else:
            if self._progress_timer.isActive():
                self._progress_timer.stop()
        self.state_changed.emit(new_state)

    # ------------------------------------------------------------------
    # Public Commands (thread-safe, fallback to keybd_event)
    # ------------------------------------------------------------------
    def select_session(self, app_id: str) -> None:
        self._selected_app_id = app_id
        self._dispatch(self._refresh_async())

    def toggle_play_pause(self) -> None:
        if self._winrt_available and self._active_session is not None:
            self._dispatch(self._cmd_async("toggle"))
        else:
            send_media_key(VK_MEDIA_PLAY_PAUSE)

    def pause(self) -> None:
        if self._winrt_available and self._active_session is not None:
            self._dispatch(self._cmd_async("pause"))
        elif self._state.is_playing:
            send_media_key(VK_MEDIA_PLAY_PAUSE)

    def next_track(self) -> None:
        if self._winrt_available and self._active_session is not None:
            self._dispatch(self._cmd_async("next"))
        else:
            send_media_key(VK_MEDIA_NEXT_TRACK)

    def prev_track(self) -> None:
        if self._winrt_available and self._active_session is not None:
            self._dispatch(self._cmd_async("prev"))
        else:
            send_media_key(VK_MEDIA_PREV_TRACK)

    def seek(self, seconds: float) -> None:
        target = max(0.0, float(seconds))
        if self._state.duration > 0:
            target = min(self._state.duration, target)
        self._state.position = target
        self._last_pos_tick = time.monotonic()
        self.progress_changed.emit(self._state.position, self._state.duration)
        if self._winrt_available and self._active_session is not None:
            self._dispatch(self._seek_async(target))

    def _dispatch(self, coro) -> None:
        loop = self._loop
        if loop is not None and loop.is_running() and not self._stopping:
            asyncio.run_coroutine_threadsafe(coro, loop)
        else:
            coro.close()

    # ------------------------------------------------------------------
    # Background asyncio worker thread
    # ------------------------------------------------------------------
    def _thread_main(self) -> None:
        try:
            import winrt.windows.media.control  # noqa: F401
            import winrt.windows.storage.streams  # noqa: F401
        except Exception as exc:
            logging.warning("WinRT media packages unavailable; falling back to media keys: %s", exc)
            self._winrt_available = False
            return

        loop = asyncio.new_event_loop()
        asyncio.set_event_loop(loop)
        self._loop = loop
        try:
            loop.create_task(self._async_init())
            loop.run_forever()
        except Exception as exc:
            logging.warning("SMTC worker loop error: %s", exc)
        finally:
            try:
                pending = asyncio.all_tasks(loop)
                for task in pending:
                    task.cancel()
                if pending:
                    loop.run_until_complete(asyncio.gather(*pending, return_exceptions=True))
            except Exception:
                pass
            loop.close()

    async def _async_init(self) -> None:
        try:
            from winrt.windows.media.control import (
                GlobalSystemMediaTransportControlsSessionManager as SMTCManager,
            )

            self._manager = await SMTCManager.request_async()
            self._winrt_available = True

            def _on_mgr_change(_sender, _args) -> None:
                if self._loop and self._loop.is_running() and not self._stopping:
                    try:
                        self._loop.call_soon_threadsafe(lambda: asyncio.create_task(self._refresh_async()))
                    except RuntimeError:
                        pass

            tok_cur = self._manager.add_current_session_changed(_on_mgr_change)
            tok_ses = self._manager.add_sessions_changed(_on_mgr_change)
            self._mgr_tokens = [("current", tok_cur), ("sessions", tok_ses)]

            await self._refresh_async()
        except Exception as exc:
            logging.warning("SMTC initialization failed; using keybd_event fallback: %s", exc)
            self._winrt_available = False

    def _clear_session_handlers(self) -> None:
        s = self._active_session
        if s is not None:
            for kind, tok in self._session_tokens:
                try:
                    if kind == "media":
                        s.remove_media_properties_changed(tok)
                    elif kind == "playback":
                        s.remove_playback_info_changed(tok)
                    elif kind == "timeline":
                        s.remove_timeline_properties_changed(tok)
                except Exception:
                    pass
        self._session_tokens.clear()

    def _bind_session_handlers(self, session: Any) -> None:
        def _on_session_event(_sender, _args) -> None:
            if self._loop and self._loop.is_running() and not self._stopping:
                try:
                    self._loop.call_soon_threadsafe(lambda: asyncio.create_task(self._refresh_async()))
                except RuntimeError:
                    pass

        try:
            self._session_tokens = [
                ("media", session.add_media_properties_changed(_on_session_event)),
                ("playback", session.add_playback_info_changed(_on_session_event)),
                ("timeline", session.add_timeline_properties_changed(_on_session_event)),
            ]
        except Exception as exc:
            logging.debug("Failed to subscribe SMTC session events: %s", exc)

    async def _read_thumbnail_bytes(self, thumb_ref: Any) -> bytes | None:
        if thumb_ref is None:
            return None
        try:
            from winrt.windows.storage.streams import Buffer, InputStreamOptions

            stream = await thumb_ref.open_read_async()
            size = int(stream.size)
            if size <= 0 or size > 4 * 1024 * 1024:
                return None
            buf = Buffer(size)
            await stream.read_async(buf, size, InputStreamOptions.NONE)
            return bytes(buf)
        except Exception as exc:
            logging.debug("Failed reading SMTC album art: %s", exc)
            return None

    async def _refresh_async(self) -> None:
        if self._stopping or self._manager is None:
            return
        try:
            from winrt.windows.media.control import (
                GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
            )

            sessions = list(self._manager.get_sessions() or [])
            session_list: list[tuple[str, str]] = []
            seen_ids: set[str] = set()
            for s in sessions:
                aid = str(s.source_app_user_model_id or "")
                if aid and aid not in seen_ids:
                    seen_ids.add(aid)
                    session_list.append((aid, format_app_name(aid)))

            # Choose user-selected session if still alive, else current session, else first session
            chosen = None
            if self._selected_app_id:
                for s in sessions:
                    if str(s.source_app_user_model_id or "") == self._selected_app_id:
                        chosen = s
                        break
            if chosen is None:
                chosen = self._manager.get_current_session()
            if chosen is None and sessions:
                chosen = sessions[0]

            if chosen is None:
                self._clear_session_handlers()
                self._active_session = None
                self._selected_app_id = None
                self._last_thumb_key = None
                self._last_thumb_bytes = None
                self._emit_ui_state(MediaState(has_session=False, sessions=session_list))
                return

            chosen_id = str(chosen.source_app_user_model_id or "")
            old_id = str(self._active_session.source_app_user_model_id or "") if self._active_session is not None else None
            if old_id != chosen_id:
                self._clear_session_handlers()
                self._active_session = chosen
                self._bind_session_handlers(chosen)

            pb = chosen.get_playback_info()
            is_playing = bool(pb and pb.playback_status == PlaybackStatus.PLAYING)

            tl = chosen.get_timeline_properties()
            pos = 0.0
            dur = 0.0
            if tl is not None:
                try:
                    pos = max(0.0, float(tl.position.total_seconds()))
                except Exception:
                    pos = 0.0
                try:
                    dur = max(0.0, float(tl.end_time.total_seconds()))
                except Exception:
                    dur = 0.0

            props = await chosen.try_get_media_properties_async()
            title = (props.title or "").strip() if props is not None else ""
            artist = (props.artist or "").strip() if props is not None else ""
            album = (props.album_title or "").strip() if props is not None else ""

            track_key = (chosen_id, title, artist)
            thumb_ref = props.thumbnail if props is not None else None
            if track_key != self._last_thumb_key or (self._last_thumb_bytes is None and thumb_ref is not None):
                self._last_thumb_key = track_key
                self._last_thumb_bytes = await self._read_thumbnail_bytes(thumb_ref)

            new_state = MediaState(
                has_session=bool(title or artist or is_playing),
                app_id=chosen_id,
                app_name=format_app_name(chosen_id),
                title=title or "Unknown Title",
                artist=artist,
                album=album,
                is_playing=is_playing,
                position=pos,
                duration=dur,
                thumbnail_bytes=self._last_thumb_bytes,
                sessions=session_list,
            )
            self._emit_ui_state(new_state)
        except Exception as exc:
            logging.debug("SMTC refresh error: %s", exc)

    def _emit_ui_state(self, state: MediaState) -> None:
        if not self._stopping:
            self._internal_state.emit(state)

    async def _cmd_async(self, action: str) -> None:
        s = self._active_session
        if s is None:
            return
        try:
            if action == "toggle":
                await s.try_toggle_play_pause_async()
            elif action == "pause":
                await s.try_pause_async()
            elif action == "next":
                await s.try_skip_next_async()
            elif action == "prev":
                await s.try_skip_previous_async()
            await asyncio.sleep(0.08)
            await self._refresh_async()
        except Exception as exc:
            logging.warning("SMTC command '%s' failed: %s", action, exc)

    async def _seek_async(self, seconds: float) -> None:
        s = self._active_session
        if s is None:
            return
        try:
            ticks = int(seconds * 10_000_000)
            await s.try_change_playback_position_async(ticks)
        except Exception as exc:
            logging.warning("SMTC seek failed: %s", exc)

    async def _async_cleanup(self) -> None:
        self._clear_session_handlers()
        if self._manager is not None:
            for kind, tok in self._mgr_tokens:
                try:
                    if kind == "current":
                        self._manager.remove_current_session_changed(tok)
                    elif kind == "sessions":
                        self._manager.remove_sessions_changed(tok)
                except Exception:
                    pass
        self._mgr_tokens.clear()
        self._active_session = None
        self._manager = None
