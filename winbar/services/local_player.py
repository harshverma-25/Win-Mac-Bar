"""Built-in WinBar music player: Local ~/Music files + YouTube/YT Music audio streaming.

Uses PyQt6 QtMultimedia (QMediaPlayer + QAudioOutput) lazy-created only on first playback,
so idle startup RAM stays untouched. Emits MediaState compatible with MediaPopup.
"""

from __future__ import annotations

import json
import logging
import os
import random
import re
import threading
import time
import urllib.request
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any

from PyQt6.QtCore import QCoreApplication, QObject, QTimer, QUrl, pyqtSignal

from winbar.services.media_service import MediaState

AUDIO_EXTS = {".mp3", ".m4a", ".wav", ".flac", ".ogg", ".aac", ".wma"}
HISTORY_FILE = Path.home() / ".winbar" / "music_history.json"
MAX_HISTORY = 20
MAX_AUTO_RETRIES = 3
MAX_MIDSONG_RECONNECTS = 2
MAX_CONSECUTIVE_SKIPS = 5
MIDSONG_STABLE_SEC = 20.0
STALL_TIMEOUT_SEC = 6.0

# Persistent warm caches & YoutubeDL instances (huge speedup vs recreating every call)
_SEARCH_CACHE: dict[str, list["TrackResult"]] = {}
_STREAM_CACHE: dict[str, tuple[str, str, float, float]] = {}  # url -> (stream_url, thumb, dur, ts)
_INFLIGHT_PRELOADS: set[str] = set()
_MAX_SEARCH_CACHE = 30
_MAX_STREAM_CACHE = 40
_STREAM_TTL = 1800.0  # 30 minutes (avoids stale signed googlevideo URLs)
_LOCAL_CACHE: tuple[float, list["TrackResult"]] | None = None
_LOCAL_CACHE_TTL = 30.0
_LOCAL_CACHE_LOCK = threading.Lock()
_SEARCH_YDL: Any = None
_STREAM_YDL: Any = None
_SEARCH_LOCK = threading.Lock()
_STREAM_LOCK = threading.Lock()
_CACHE_LOCK = threading.Lock()


_AUDIO_FORMAT = (
    "bestaudio[ext=m4a][protocol=https]/"
    "bestaudio[acodec^=mp4a][protocol=https]/"
    "bestaudio[protocol=https]/"
    "bestaudio[ext=m4a]/"
    "bestaudio"
)
_AUDIO_FORMAT_FALLBACK = (
    "bestaudio[ext=webm][protocol=https]/"
    "bestaudio[acodec=opus][protocol=https]/"
    "bestaudio[protocol=https]/"
    "bestaudio"
)
_AUDIO_FORMAT_LOW = (
    "worstaudio[ext=m4a][protocol=https]/"
    "worstaudio[protocol=https]/"
    "bestaudio"
)


def _get_search_ydl():
    global _SEARCH_YDL
    if _SEARCH_YDL is None:
        import yt_dlp

        _SEARCH_YDL = yt_dlp.YoutubeDL(
            {
                "quiet": True,
                "no_warnings": True,
                "extract_flat": True,
                "skip_download": True,
                "noplaylist": True,
                "socket_timeout": 10,
            }
        )
    return _SEARCH_YDL


def _get_stream_ydl():
    global _STREAM_YDL
    if _STREAM_YDL is None:
        import yt_dlp

        _STREAM_YDL = yt_dlp.YoutubeDL(
            {
                "quiet": True,
                "no_warnings": True,
                "skip_download": True,
                "noplaylist": True,
                "socket_timeout": 10,
                "format": _AUDIO_FORMAT,
            }
        )
    return _STREAM_YDL


@dataclass(frozen=True)
class TrackResult:
    source: str  # "local" | "youtube"
    title: str
    artist: str
    ref: str  # file path for local, video URL for youtube
    duration: float = 0.0
    thumb_url: str = ""


_MUSIC_FOLDERS: tuple[str, ...] = ()
_LOCAL_CACHE_ROOTS: tuple[str, ...] = ()
_LOCAL_SCAN_ERROR = ""


def set_music_folders(folders) -> None:
    global _MUSIC_FOLDERS, _LOCAL_CACHE
    roots = tuple(folders)
    with _LOCAL_CACHE_LOCK:
        if roots != _MUSIC_FOLDERS:
            _MUSIC_FOLDERS = roots
            _LOCAL_CACHE = None
    if _LIBRARY is not None:
        _LIBRARY.refresh(force=True)


def scan_local_music(limit: int | None = None, force: bool = False) -> list[TrackResult]:
    """Worker-only full-library scan; a UI page limit never limits the index."""
    global _LOCAL_CACHE, _LOCAL_CACHE_ROOTS, _LOCAL_SCAN_ERROR
    from winbar.services.known_folders import music_folder
    roots = tuple(dict.fromkeys((str(music_folder()), *_MUSIC_FOLDERS)))
    now = time.monotonic()
    with _LOCAL_CACHE_LOCK:
        if not force and _LOCAL_CACHE is not None and roots == _LOCAL_CACHE_ROOTS and now - _LOCAL_CACHE[0] < _LOCAL_CACHE_TTL:
            return _LOCAL_CACHE[1][:limit]
    results = []
    errors = []
    seen = set()
    for root in roots:
        music_dir = Path(root)
        def report_error(error):
            errors.append(str(error))
            logging.warning("Music folder scan: %s", error)
        for directory, dirs, names in os.walk(music_dir, followlinks=False, onerror=report_error):
            dirs[:] = [d for d in dirs if not Path(directory, d).is_symlink() and not Path(directory, d).is_junction()]
            for name in names:
                p = Path(directory, name)
                if p.suffix.lower() not in AUDIO_EXTS or str(p).casefold() in seen:
                    continue
                seen.add(str(p).casefold())
                stem = p.stem.replace("_", " ").strip()
                artist = p.parent.name if p.parent != music_dir else "Local Library"
                if " - " in stem:
                    artist, title = (part.strip() for part in stem.split(" - ", 1))
                else:
                    title = stem
                results.append(TrackResult(source="local", title=title, artist=artist, ref=str(p)))
    results.sort(key=lambda track: (track.title.casefold(), track.ref.casefold()))
    _LOCAL_SCAN_ERROR = "Some music folders could not be read. Check folder paths and permissions." if errors else ""
    with _LOCAL_CACHE_LOCK:
        _LOCAL_CACHE_ROOTS = roots
        _LOCAL_CACHE = (time.monotonic(), results)
    return results[:limit]


class MusicLibrary(QObject):
    changed = pyqtSignal()
    _ready = pyqtSignal(list, str)

    def __init__(self, parent=None):
        super().__init__(parent)
        self.tracks = []
        self.scanning = False
        self.error = ""
        self._again = False
        self._ready.connect(self._publish)

    def refresh(self, force=False):
        if self.scanning:
            self._again |= force
            return
        self.scanning = True
        self.changed.emit()
        def worker():
            try:
                tracks = scan_local_music(force=force)
                error = _LOCAL_SCAN_ERROR
            except Exception as exc:
                tracks, error = [], str(exc)
            try:
                self._ready.emit(tracks, error)
            except RuntimeError:
                pass  # Application has exited; no window owns this worker.
        threading.Thread(target=worker, name="WinBar-MusicIndex", daemon=True).start()

    def _publish(self, tracks, error):
        self.scanning = False
        if self._again:
            self._again = False
            self.refresh(force=True)
            return
        self.tracks, self.error = tracks, error
        self.changed.emit()


_LIBRARY = None


def music_library():
    global _LIBRARY
    if _LIBRARY is None:
        _LIBRARY = MusicLibrary(QCoreApplication.instance())
    return _LIBRARY


def search_local_music(query: str, limit: int = 5) -> list[TrackResult]:
    q = query.strip().lower()
    tracks = scan_local_music()
    if not q:
        return tracks[:limit]
    hits = [t for t in tracks if q in t.title.lower() or q in t.artist.lower()]
    return hits[:limit]


def search_youtube_checked(query: str, limit: int = 6) -> tuple[list[TrackResult], bool]:
    """Return (results, succeeded) so UI can distinguish empty results from network errors."""
    q = query.strip()
    if not q:
        return [], True
    cache_key = f"{q.lower()}:{limit}"
    with _CACHE_LOCK:
        cached = _SEARCH_CACHE.get(cache_key)
    if cached is not None:
        return cached, True
    try:
        with _SEARCH_LOCK:
            ydl = _get_search_ydl()
            info = ydl.extract_info(f"ytsearch{limit}:{q}", download=False)
        entries = (info or {}).get("entries") or []
        results: list[TrackResult] = []
        for e in entries:
            if not e:
                continue
            vid_url = e.get("url") or (f"https://www.youtube.com/watch?v={e['id']}" if e.get("id") else "")
            if not vid_url:
                continue
            title = (e.get("title") or "Untitled").strip()
            artist = (e.get("uploader") or e.get("channel") or "YouTube").strip()
            dur = float(e.get("duration") or 0.0)
            thumbs = e.get("thumbnails") or []
            thumb_url = thumbs[-1].get("url", "") if thumbs else ""
            results.append(
                TrackResult(
                    source="youtube",
                    title=title,
                    artist=artist,
                    ref=vid_url,
                    duration=dur,
                    thumb_url=thumb_url,
                )
            )
        with _CACHE_LOCK:
            if len(_SEARCH_CACHE) >= _MAX_SEARCH_CACHE:
                _SEARCH_CACHE.pop(next(iter(_SEARCH_CACHE)))
            _SEARCH_CACHE[cache_key] = results
        return results, True
    except Exception as exc:
        logging.warning("YouTube search failed: %s", exc)
        return [], False


def search_youtube(query: str, limit: int = 6) -> list[TrackResult]:
    """Search YouTube via warm yt-dlp extract_flat with in-memory caching."""
    results, _ok = search_youtube_checked(query, limit=limit)
    return results


def preload_youtube_stream(video_url: str) -> None:
    """Resolve a YouTube stream URL in the background (deduplicated per URL)."""
    if not video_url:
        return
    with _CACHE_LOCK:
        cached = _STREAM_CACHE.get(video_url)
        if cached and (time.monotonic() - cached[3]) < _STREAM_TTL:
            return
        if video_url in _INFLIGHT_PRELOADS:
            return
        _INFLIGHT_PRELOADS.add(video_url)

    def _bg() -> None:
        try:
            _resolve_youtube_audio_url(video_url)
        finally:
            with _CACHE_LOCK:
                _INFLIGHT_PRELOADS.discard(video_url)

    threading.Thread(target=_bg, daemon=True).start()


def _resolve_youtube_audio_url(
    video_url: str,
    force_refresh: bool = False,
    fallback_format: bool = False,
    fallback_tier: int = 0,
) -> tuple[str | None, str, float]:
    """Resolve direct HTTPS audio-only stream URL without blocking behind background pre-warms."""
    if force_refresh:
        with _CACHE_LOCK:
            _STREAM_CACHE.pop(video_url, None)
    else:
        with _CACHE_LOCK:
            cached = _STREAM_CACHE.get(video_url)
        if cached and (time.monotonic() - cached[3]) < _STREAM_TTL:
            return cached[0], cached[1], cached[2]
    try:
        import yt_dlp

        if fallback_tier >= 2:
            fmt = _AUDIO_FORMAT_LOW
            use_temp = True
        elif fallback_format or fallback_tier == 1:
            fmt = _AUDIO_FORMAT_FALLBACK
            use_temp = True
        else:
            fmt = _AUDIO_FORMAT
            use_temp = False

        acquired = (not use_temp) and _STREAM_LOCK.acquire(blocking=False)
        try:
            if acquired:
                ydl = _get_stream_ydl()
                info = ydl.extract_info(video_url, download=False)
            else:
                # Never block the user's Play click waiting on a background pre-warm,
                # and use a fresh YoutubeDL when retrying with alternate formats.
                with yt_dlp.YoutubeDL(
                    {
                        "quiet": True,
                        "no_warnings": True,
                        "skip_download": True,
                        "noplaylist": True,
                        "socket_timeout": 10,
                        "format": fmt,
                    }
                ) as temp_ydl:
                    info = temp_ydl.extract_info(video_url, download=False)
        finally:
            if acquired:
                _STREAM_LOCK.release()
        if not info:
            return None, "", 0.0
        stream_url = info.get("url") or ""
        if not stream_url.startswith(("http://", "https://")):
            logging.warning("Ignoring non-HTTP stream URL for %s: %r", video_url, stream_url[:80])
            return None, "", 0.0
        thumb = info.get("thumbnail") or ""
        dur = float(info.get("duration") or 0.0)
        with _CACHE_LOCK:
            if len(_STREAM_CACHE) >= _MAX_STREAM_CACHE:
                _STREAM_CACHE.pop(next(iter(_STREAM_CACHE)))
            _STREAM_CACHE[video_url] = (stream_url, thumb, dur, time.monotonic())
        return stream_url, thumb, dur
    except Exception as exc:
        logging.warning("Failed resolving YouTube stream: %s", exc)
        return None, "", 0.0


def _extract_video_id(url: str) -> str | None:
    m = re.search(r"(?:v=|youtu\.be/|/shorts/)([A-Za-z0-9_-]{11})", url)
    return m.group(1) if m else None


def fetch_related_youtube(video_url: str, exclude_urls: set[str] | None = None, limit: int = 12) -> list[TrackResult]:
    """Fetch similar songs using YouTube's RD<VIDEO_ID> Radio Mix (fast, ~1.5-2s with playlistend)."""
    vid = _extract_video_id(video_url)
    if not vid:
        return []
    exclude = exclude_urls or set()
    try:
        import yt_dlp

        opts = {
            "quiet": True,
            "no_warnings": True,
            "extract_flat": True,
            "skip_download": True,
            "playlistend": limit + 3,
        }
        with yt_dlp.YoutubeDL(opts) as ydl:
            mix = ydl.extract_info(f"https://www.youtube.com/watch?v={vid}&list=RD{vid}", download=False)
        entries = (mix or {}).get("entries") or []
        results: list[TrackResult] = []
        for e in entries:
            if not e:
                continue
            eid = e.get("id") or ""
            url = e.get("url") or (f"https://www.youtube.com/watch?v={eid}" if eid else "")
            if not url or url in exclude or (eid and any(eid in x for x in exclude)):
                continue
            title = (e.get("title") or "Untitled").strip()
            artist = (e.get("uploader") or e.get("channel") or "YouTube").strip()
            dur = float(e.get("duration") or 0.0)
            thumbs = e.get("thumbnails") or []
            thumb_url = thumbs[-1].get("url", "") if thumbs else ""
            results.append(TrackResult(source="youtube", title=title, artist=artist, ref=url, duration=dur, thumb_url=thumb_url))
            if len(results) >= limit:
                break
        return results
    except Exception as exc:
        logging.debug("Related YouTube radio fetch failed: %s", exc)
        return []


def _fetch_bytes(url: str) -> bytes | None:
    if not url:
        return None
    try:
        req = urllib.request.Request(url, headers={"User-Agent": "WinBar/1.0"})
        with urllib.request.urlopen(req, timeout=4.0) as resp:
            data = resp.read(2 * 1024 * 1024)
            return data if data else None
    except Exception:
        return None


class BuiltInMusicPlayer(QObject):
    """Lazy-initialized QtMultimedia audio player for local files & YouTube streams."""

    state_changed = pyqtSignal(object)  # MediaState
    progress_changed = pyqtSignal(float, float)  # (pos_sec, dur_sec)
    queue_changed = pyqtSignal()
    _stream_ready = pyqtSignal(object, str, str, int)  # (TrackResult, stream_url, thumb_url, gen)
    _thumb_ready = pyqtSignal(str, object, int)  # (video_ref, thumb_bytes, gen)
    _radio_ready = pyqtSignal(list, bool)  # (related_tracks, play_next)

    def _on_library_config(self, data, dirty):
        if "music_folders" in dirty:
            set_music_folders(data.get("music_folders", []))

    def __init__(self, config=None, parent: QObject | None = None) -> None:
        super().__init__(parent)
        self._config = config
        if config is not None:
            set_music_folders(config.get("music_folders", []))
            config.keys_changed.connect(self._on_library_config)
        self._player: Any = None
        self._audio: Any = None
        self._state = MediaState()
        self._queue: list[TrackResult] = []
        self._queue_idx: int = -1
        self._played_refs: set[str] = set()
        self._retry_counts: dict[str, int] = {}
        self._midsong_retries: dict[str, int] = {}
        self._stream_ok_since: float = 0.0
        self._last_good_pos: float = 0.0
        self._last_pos_change_at: float = 0.0
        self._last_watchdog_pos: int = -1
        self._consecutive_skips: int = 0
        self._current_ref: str = ""
        self._current_track: TrackResult | None = None
        self._play_gen: int = 0
        self._resume_pos: float = 0.0
        self._handling_error: bool = False
        self._autoplay_related = True
        self._radio_fetching = False
        self._play_next_on_radio = False
        self._active = False
        self._shuffle = bool(config.get("media_shuffle", False)) if config is not None else False
        rep = str(config.get("media_repeat", "off")) if config is not None else "off"
        self._repeat_mode = rep if rep in ("off", "all", "one") else "off"
        self._volume = int(config.get("media_volume", 85)) if config is not None else 85  # 0..100 independent player volume
        self._vol_save_timer = QTimer(self)
        self._vol_save_timer.setSingleShot(True)
        self._vol_save_timer.setInterval(150)
        self._vol_save_timer.timeout.connect(self._flush_volume_config)
        self._stall_timer = QTimer(self)
        self._stall_timer.setInterval(2000)
        self._stall_timer.timeout.connect(self._check_stream_stall)
        self._playback_rate: float = 1.0
        self._sleep_deadline: float = 0.0
        self._sleep_end_of_track: bool = False
        self._sleep_timer = QTimer(self)
        self._sleep_timer.setSingleShot(True)
        self._sleep_timer.timeout.connect(self._on_sleep_timeout)
        self._next_preloaded_for: str = ""
        self._history: list[TrackResult] = self._load_history()
        self._stream_ready.connect(self._on_stream_ready)
        self._thumb_ready.connect(self._on_thumb_ready)
        self._radio_ready.connect(self._on_radio_ready)

    @property
    def is_active(self) -> bool:
        return self._active and self._state.has_session

    @property
    def state(self) -> MediaState:
        return self._state

    @property
    def current_track(self) -> TrackResult | None:
        return self._current_track

    @property
    def queue(self) -> list[TrackResult]:
        return list(self._queue)

    @property
    def queue_index(self) -> int:
        return self._queue_idx

    @property
    def history(self) -> list[TrackResult]:
        return list(self._history)

    @property
    def is_shuffle(self) -> bool:
        return self._shuffle

    @property
    def repeat_mode(self) -> str:
        return self._repeat_mode

    def get_volume(self) -> int:
        return self._volume

    def set_volume(self, pct: int) -> None:
        self._volume = max(0, min(100, int(pct)))
        if self._audio is not None:
            try:
                self._audio.setVolume(self._volume / 100.0)
            except Exception:
                pass
        if self._config is not None:
            self._vol_save_timer.start()

    def _flush_volume_config(self) -> None:
        if self._config is not None:
            self._config.update(media_volume=self._volume)

    def toggle_shuffle(self) -> bool:
        self._shuffle = not self._shuffle
        if self._config is not None:
            self._config.update(media_shuffle=self._shuffle)
        self.queue_changed.emit()
        return self._shuffle

    def cycle_repeat(self) -> str:
        order = ("off", "all", "one")
        idx = (order.index(self._repeat_mode) + 1) % len(order) if self._repeat_mode in order else 0
        self._repeat_mode = order[idx]
        if self._config is not None:
            self._config.update(media_repeat=self._repeat_mode)
        self.queue_changed.emit()
        return self._repeat_mode

    def _load_history(self) -> list[TrackResult]:
        try:
            if HISTORY_FILE.exists():
                raw = json.loads(HISTORY_FILE.read_text(encoding="utf-8"))
                if isinstance(raw, list):
                    out: list[TrackResult] = []
                    for item in raw[:MAX_HISTORY]:
                        if isinstance(item, dict) and item.get("ref") and item.get("title"):
                            out.append(
                                TrackResult(
                                    source=str(item.get("source", "youtube")),
                                    title=str(item.get("title", "")),
                                    artist=str(item.get("artist", "")),
                                    ref=str(item.get("ref", "")),
                                    duration=float(item.get("duration") or 0.0),
                                    thumb_url=str(item.get("thumb_url") or ""),
                                )
                            )
                    return out
        except Exception:
            pass
        return []

    def _record_history(self, track: TrackResult) -> None:
        self._history = [t for t in self._history if t.ref != track.ref]
        self._history.insert(0, track)
        self._history = self._history[:MAX_HISTORY]
        try:
            HISTORY_FILE.parent.mkdir(parents=True, exist_ok=True)
            HISTORY_FILE.write_text(json.dumps([asdict(t) for t in self._history], indent=2), encoding="utf-8")
        except Exception:
            pass

    def play_queue_index(self, idx: int) -> None:
        if 0 <= idx < len(self._queue):
            self._queue_idx = idx
            self.play_track(self._queue[idx])
            self.queue_changed.emit()

    def remove_queue_item(self, idx: int) -> None:
        if 0 <= idx < len(self._queue) and idx != self._queue_idx:
            self._queue.pop(idx)
            if idx < self._queue_idx:
                self._queue_idx -= 1
            self.queue_changed.emit()

    def clear_queue(self) -> None:
        if self._current_track is not None:
            self._queue = [self._current_track]
            self._queue_idx = 0
        else:
            self._queue = []
            self._queue_idx = -1
        self.queue_changed.emit()

    def play_next(self, track: TrackResult) -> None:
        """Insert `track` immediately after the current track (or start playing if idle)."""
        if not self._queue or not self._active:
            self.play_track(track, queue=[track])
            return
        # Remove duplicate later/earlier if not currently playing
        for i in range(len(self._queue) - 1, -1, -1):
            if self._queue[i].ref == track.ref and i != self._queue_idx:
                self._queue.pop(i)
                if i < self._queue_idx:
                    self._queue_idx -= 1
        insert_at = min(len(self._queue), max(0, self._queue_idx + 1))
        self._queue.insert(insert_at, track)
        self.queue_changed.emit()

    def add_to_queue(self, track: TrackResult) -> None:
        """Append `track` to the end of Up Next (deduplicated)."""
        if not self._queue or not self._active:
            self.play_track(track, queue=[track])
            return
        if any(t.ref == track.ref for t in self._queue):
            return
        self._queue.append(track)
        self.queue_changed.emit()

    @property
    def playback_rate(self) -> float:
        return self._playback_rate

    def set_playback_rate(self, rate: float) -> None:
        self._playback_rate = max(0.5, min(2.0, float(rate)))
        if self._player is not None:
            try:
                self._player.setPlaybackRate(self._playback_rate)
            except Exception:
                pass

    @property
    def sleep_timer_label(self) -> str:
        if self._sleep_end_of_track:
            return "End of track"
        if self._sleep_deadline > 0.0:
            rem = max(0, int(round((self._sleep_deadline - time.monotonic()) / 60.0)))
            return f"{max(1, rem)}m"
        return "Off"

    def set_sleep_timer(self, mode: int | str) -> None:
        """Set sleep timer: 0/'off', minutes (15/30/60), or 'end' (end of track)."""
        self._sleep_timer.stop()
        self._sleep_deadline = 0.0
        self._sleep_end_of_track = False
        if mode == "end":
            self._sleep_end_of_track = True
        elif isinstance(mode, int) and mode > 0:
            self._sleep_deadline = time.monotonic() + mode * 60.0
            self._sleep_timer.start(mode * 60 * 1000)

    def _on_sleep_timeout(self) -> None:
        self._sleep_deadline = 0.0
        self._sleep_end_of_track = False
        self.pause()

    def output_device_name(self) -> str:
        if self._audio is not None:
            try:
                dev = self._audio.device()
                if not dev.isNull():
                    return dev.description() or "Default Output"
            except Exception:
                pass
        return "System Default"

    def retry_current(self) -> None:
        if self._current_track is None:
            return
        self._retry_counts.pop(self._current_track.ref, None)
        self._midsong_retries.pop(self._current_track.ref, None)
        self._consecutive_skips = 0
        with _CACHE_LOCK:
            _STREAM_CACHE.pop(self._current_track.ref, None)
        tr = self._current_track
        self._current_ref = ""
        self.play_track(tr)

    def shuffle_play_list(self, tracks: list[TrackResult]) -> None:
        if not tracks:
            return
        pool = list(tracks)
        random.shuffle(pool)
        self._shuffle = True
        self._queue = pool
        self._queue_idx = 0
        self._retry_counts.clear()
        self._consecutive_skips = 0
        self.play_track(pool[0])
        self.queue_changed.emit()

    def _ensure_player(self) -> bool:
        if self._player is not None:
            return True
        try:
            from PyQt6.QtMultimedia import QAudioOutput, QMediaDevices, QMediaPlayer

            self._media_devices = QMediaDevices(self)
            self._audio = QAudioOutput(QMediaDevices.defaultAudioOutput(), self)
            self._audio.setVolume(self._volume / 100.0)
            self._media_devices.audioOutputsChanged.connect(self._on_audio_outputs_changed)
            self._player = QMediaPlayer(self)
            self._player.setAudioOutput(self._audio)
            self._player.positionChanged.connect(self._on_position)
            self._player.durationChanged.connect(self._on_duration)
            self._player.playbackStateChanged.connect(self._on_playback_state)
            self._player.mediaStatusChanged.connect(self._on_media_status)
            self._player.errorOccurred.connect(self._on_error)
            return True
        except Exception as exc:
            logging.warning("QtMultimedia unavailable: %s", exc)
            return False

    def _on_audio_outputs_changed(self) -> None:
        self._sync_audio_output_device()
        # Bluetooth A2DP devices often become Windows default ~150-350ms after appearing
        QTimer.singleShot(350, self._sync_audio_output_device)
        QTimer.singleShot(1000, self._sync_audio_output_device)

    def _sync_audio_output_device(self) -> None:
        if self._audio is None:
            return
        try:
            from PyQt6.QtMultimedia import QMediaDevices

            default_dev = QMediaDevices.defaultAudioOutput()
            if default_dev.isNull():
                return
            cur_dev = self._audio.device()
            if cur_dev.isNull() or cur_dev.id() != default_dev.id():
                self._audio.setDevice(default_dev)
                logging.info("BuiltInMusicPlayer switched audio output to: %s", default_dev.description())
        except Exception as exc:
            logging.debug("Failed syncing audio output device: %s", exc)

    def _stop_player_silently(self) -> None:
        if self._player is None:
            return
        try:
            self._player.blockSignals(True)
            self._player.stop()
            self._player.setSource(QUrl())
        except Exception:
            pass
        finally:
            try:
                self._player.blockSignals(False)
            except Exception:
                pass

    def play_track(self, track: TrackResult, queue: list[TrackResult] | None = None) -> None:
        # Avoid resetting an already-playing/loading identical track
        if track.ref == self._current_ref and self._active and queue is None:
            return
        self._play_gen += 1
        gen = self._play_gen
        self._current_ref = track.ref
        self._current_track = track
        self._resume_pos = 0.0
        self._last_good_pos = 0.0
        self._last_pos_change_at = 0.0
        self._last_watchdog_pos = -1
        self._next_preloaded_for = ""
        self._play_next_on_radio = False
        self._stream_ok_since = 0.0
        self._retry_counts.pop(track.ref, None)
        self._midsong_retries.pop(track.ref, None)
        self._played_refs.add(track.ref)
        self._record_history(track)
        if queue is not None:
            self._retry_counts.clear()
            self._midsong_retries.clear()
            self._consecutive_skips = 0
            if track.source == "local" and len(queue) > 1:
                self._queue = list(queue)
                self._queue_idx = next((i for i, t in enumerate(self._queue) if t.ref == track.ref), 0)
            else:
                # For YouTube tracks, start from the selected track so Radio Mix appends similar songs
                self._queue = [track]
                self._queue_idx = 0
            self.queue_changed.emit()
        else:
            if not self._queue:
                self._queue = [track]
                self._queue_idx = 0
            else:
                idx = next((i for i, t in enumerate(self._queue) if t.ref == track.ref), -1)
                if idx >= 0:
                    self._queue_idx = idx
            self.queue_changed.emit()

        # Stop any previous stream immediately so stale packets/errors never leak into the new track
        self._stop_player_silently()
        self._sync_audio_output_device()

        if track.source == "local":
            if not Path(track.ref).is_file():
                self._active = True
                self._state = MediaState(
                    has_session=True,
                    app_id="winbar_local",
                    app_name="File Not Found",
                    title=track.title,
                    artist=track.artist,
                    is_playing=False,
                    position=0.0,
                    duration=track.duration,
                    thumbnail_bytes=None,
                )
                self.state_changed.emit(self._state)
                return
            if not self._ensure_player():
                return
            self._active = True
            self._state = MediaState(
                has_session=True,
                app_id="winbar_local",
                app_name="WinBar Local",
                title=track.title,
                artist=track.artist,
                is_playing=True,
                position=0.0,
                duration=track.duration,
                thumbnail_bytes=None,
            )
            self._player.setSource(QUrl.fromLocalFile(track.ref))
            self._player.play()
            self.state_changed.emit(self._state)
        else:
            # Resolve YouTube audio stream URL in background thread
            self._active = True
            self._state = MediaState(
                has_session=True,
                app_id="winbar_yt",
                app_name="Loading…",
                title=track.title,
                artist=track.artist,
                is_playing=False,
                position=0.0,
                duration=track.duration,
                thumbnail_bytes=None,
            )
            self.state_changed.emit(self._state)

            def _resolve() -> None:
                stream_url, thumb_url, dur = _resolve_youtube_audio_url(track.ref)
                t_updated = TrackResult(
                    source="youtube",
                    title=track.title,
                    artist=track.artist,
                    ref=track.ref,
                    duration=dur or track.duration,
                    thumb_url=thumb_url or track.thumb_url,
                )
                # Start audio playback IMMEDIATELY without waiting for thumbnail download!
                self._stream_ready.emit(t_updated, stream_url or "", thumb_url or track.thumb_url, gen)

            with _CACHE_LOCK:
                cached = _STREAM_CACHE.get(track.ref)
            if cached and (time.monotonic() - cached[3]) < _STREAM_TTL:
                # Instant 0ms cache hit!
                t_updated = TrackResult(
                    source="youtube",
                    title=track.title,
                    artist=track.artist,
                    ref=track.ref,
                    duration=cached[2] or track.duration,
                    thumb_url=cached[1] or track.thumb_url,
                )
                self._on_stream_ready(t_updated, cached[0], cached[1] or track.thumb_url, gen)
            else:
                threading.Thread(target=_resolve, daemon=True).start()

    def _on_stream_ready(self, track: TrackResult, stream_url: str, thumb_url: str, gen: int) -> None:
        if gen != self._play_gen or track.ref != self._current_ref or not self._active:
            return
        if not stream_url or not stream_url.startswith(("http://", "https://")):
            self._schedule_retry_or_skip(track, gen, reason="Stream Error")
            return
        if not self._ensure_player():
            return
        self._state = MediaState(
            has_session=True,
            app_id="winbar_yt",
            app_name="YouTube",
            title=track.title,
            artist=track.artist,
            is_playing=True,
            position=self._resume_pos,
            duration=track.duration,
            thumbnail_bytes=self._state.thumbnail_bytes if self._resume_pos > 0 else None,
        )
        self._player.setSource(QUrl(stream_url))
        self._player.play()
        self.state_changed.emit(self._state)

        # Fetch album art separately so it never delays playback!
        if thumb_url and not self._state.thumbnail_bytes:
            def _fetch_art(ref: str = track.ref, url: str = thumb_url, g: int = gen) -> None:
                data = _fetch_bytes(url)
                if data:
                    self._thumb_ready.emit(ref, data, g)
            threading.Thread(target=_fetch_art, daemon=True).start()

        # Pre-resolve next queued track so Next/Autoplay is instant!
        if self._queue_idx + 1 < len(self._queue):
            nxt = self._queue[self._queue_idx + 1]
            if nxt.source == "youtube":
                preload_youtube_stream(nxt.ref)

        # Prefetch similar songs in the background so playback continues seamlessly
        if self._autoplay_related and len(self._queue) - self._queue_idx <= 3:
            self._prefetch_radio(track.ref)

    def _on_thumb_ready(self, ref: str, data: bytes, gen: int) -> None:
        if gen == self._play_gen and ref == self._current_ref and self._active:
            self._state.thumbnail_bytes = data
            self.state_changed.emit(self._state)

    def _prefetch_radio(self, seed_url: str, play_next_when_ready: bool = False) -> None:
        if play_next_when_ready:
            self._play_next_on_radio = True
        if self._radio_fetching:
            return
        self._radio_fetching = True
        exclude = set(self._played_refs) | {t.ref for t in self._queue}

        def _worker() -> None:
            try:
                related = fetch_related_youtube(seed_url, exclude_urls=exclude, limit=10)
                self._radio_ready.emit(related, play_next_when_ready)
            finally:
                self._radio_fetching = False

        threading.Thread(target=_worker, daemon=True).start()

    def _on_radio_ready(self, related: list[TrackResult], play_next: bool) -> None:
        should_advance = play_next or self._play_next_on_radio
        self._play_next_on_radio = False
        if related:
            self._queue.extend(related)
            self.queue_changed.emit()
            # Pre-resolve the very next radio song so autoplay & Next are instant!
            if self._queue_idx + 1 < len(self._queue):
                nxt = self._queue[self._queue_idx + 1]
                if nxt.source == "youtube":
                    preload_youtube_stream(nxt.ref)
            if should_advance and self._active and self._queue_idx + 1 < len(self._queue):
                self._queue_idx += 1
                self.play_track(self._queue[self._queue_idx])

    def toggle_play_pause(self) -> None:
        if self._player is None:
            return
        from PyQt6.QtMultimedia import QMediaPlayer

        if self._player.playbackState() == QMediaPlayer.PlaybackState.PlayingState:
            self._player.pause()
        else:
            self._sync_audio_output_device()
            self._player.play()

    def pause(self) -> None:
        if self._player is not None:
            self._player.pause()

    def next_track(self, from_end: bool = False) -> None:
        if not self._queue:
            return
        if from_end and self._sleep_end_of_track:
            self._sleep_end_of_track = False
            self._stop_player_silently()
            self._state.is_playing = False
            self._state.position = 0.0
            self.state_changed.emit(self._state)
            self.progress_changed.emit(0.0, self._state.duration)
            return
        if from_end and self._repeat_mode == "one" and self._current_track is not None:
            self.seek(0)
            if self._player is not None:
                self._player.play()
            return
        if self._shuffle and len(self._queue) > 1:
            candidates = [i for i in range(len(self._queue)) if i != self._queue_idx]
            self._queue_idx = random.choice(candidates)
            self.play_track(self._queue[self._queue_idx])
            return
        if self._queue_idx + 1 < len(self._queue):
            self._queue_idx += 1
            self.play_track(self._queue[self._queue_idx])
            return
        if self._repeat_mode == "all":
            self._queue_idx = 0
            self.play_track(self._queue[0])
            return
        # End of queue — fetch more similar songs from the last YouTube track automatically!
        cur = self._queue[self._queue_idx]
        if self._autoplay_related and cur.source == "youtube":
            self._prefetch_radio(cur.ref, play_next_when_ready=True)
            return
        if from_end:
            # Natural completion with repeat off: stop cleanly and keep queue ready for replay.
            self._stop_player_silently()
            self._state.is_playing = False
            self._state.position = 0.0
            self.state_changed.emit(self._state)
            self.progress_changed.emit(0.0, self._state.duration)
            return
        self._queue_idx = (self._queue_idx + 1) % len(self._queue)
        self.play_track(self._queue[self._queue_idx])

    def prev_track(self) -> None:
        if not self._queue:
            return
        if self._player is not None and self._player.position() > 4000:
            self._player.setPosition(0)
            return
        self._queue_idx = (self._queue_idx - 1) % len(self._queue)
        self.play_track(self._queue[self._queue_idx])

    def seek(self, seconds: float) -> None:
        target = max(0.0, float(seconds))
        if self._state.duration > 0:
            target = min(self._state.duration, target)
        self._state.position = target
        self.progress_changed.emit(self._state.position, self._state.duration)
        if self._player is not None:
            self._player.setPosition(int(target * 1000))

    def stop(self) -> None:
        if self._vol_save_timer.isActive():
            self._vol_save_timer.stop()
            self._flush_volume_config()
        self._stall_timer.stop()
        self._active = False
        self._play_gen += 1
        self._current_ref = ""
        self._current_track = None
        self._play_next_on_radio = False
        self._resume_pos = 0.0
        self._last_good_pos = 0.0
        self._last_pos_change_at = 0.0
        self._last_watchdog_pos = -1
        self._stop_player_silently()
        self._state = MediaState(has_session=False)
        self.state_changed.emit(self._state)

    def _on_position(self, ms: int) -> None:
        sec = max(0.0, ms / 1000.0)
        if ms >= 1000:
            self._last_good_pos = sec
        if ms != self._last_watchdog_pos:
            self._last_watchdog_pos = ms
            self._last_pos_change_at = time.monotonic()
        self._state.position = sec
        self.progress_changed.emit(self._state.position, self._state.duration)
        # Smart preloading: warm the next queued YouTube track at 75% progress or <=30s left
        dur = self._state.duration
        if (
            dur > 10.0
            and self._current_ref
            and self._next_preloaded_for != self._current_ref
            and (sec >= dur * 0.75 or (dur - sec) <= 30.0)
            and self._queue_idx + 1 < len(self._queue)
        ):
            nxt = self._queue[self._queue_idx + 1]
            if nxt.source == "youtube":
                self._next_preloaded_for = self._current_ref
                preload_youtube_stream(nxt.ref)

    def _on_duration(self, ms: int) -> None:
        if ms > 0:
            self._state.duration = ms / 1000.0
            self.progress_changed.emit(self._state.position, self._state.duration)

    def _on_playback_state(self, pb_state) -> None:
        from PyQt6.QtMultimedia import QMediaPlayer

        playing = pb_state == QMediaPlayer.PlaybackState.PlayingState
        if playing and self._active and self._state.app_id == "winbar_yt":
            if self._last_pos_change_at <= 0.0:
                self._last_pos_change_at = time.monotonic()
            if not self._stall_timer.isActive():
                self._stall_timer.start()
        else:
            self._stall_timer.stop()
        if playing != self._state.is_playing:
            self._state.is_playing = playing
            self.state_changed.emit(self._state)

    def _check_stream_stall(self) -> None:
        """Reconnect if a YouTube stream stops advancing while supposedly playing."""
        if not self._active or not self._state.is_playing or self._state.app_id != "winbar_yt":
            self._stall_timer.stop()
            return
        if self._last_pos_change_at <= 0.0 or self._player is None:
            return
        from PyQt6.QtMultimedia import QMediaPlayer

        if self._player.playbackState() != QMediaPlayer.PlaybackState.PlayingState:
            self._stall_timer.stop()
            return
        if (time.monotonic() - self._last_pos_change_at) < STALL_TIMEOUT_SEC:
            return
        self._stall_timer.stop()
        self._last_pos_change_at = 0.0
        track = self._current_track
        gen = self._play_gen
        logging.warning("Stream stalled for >=%.1fs at %.1fs; reconnecting: %s", STALL_TIMEOUT_SEC, max(self._state.position, self._last_good_pos), track.title if track else "")
        self._stop_player_silently()
        self._schedule_retry_or_skip(track, gen, reason="Stream Stalled")

    def _schedule_retry_or_skip(self, track: TrackResult | None, gen: int, reason: str = "Playback Error") -> None:
        """Auto-retry failed YouTube tracks (separate startup & mid-song budgets), then skip."""
        self._stall_timer.stop()
        played_stably = self._stream_ok_since > 0.0 and (time.monotonic() - self._stream_ok_since) >= MIDSONG_STABLE_SEC
        if played_stably:
            self._consecutive_skips = 0
        self._stream_ok_since = 0.0
        if not self._active or gen != self._play_gen:
            return

        if track is not None and track.source == "youtube":
            best_pos = max(self._state.position, self._last_good_pos)
            if played_stably:
                ms_attempt = self._midsong_retries.get(track.ref, 0)
                if ms_attempt < MAX_MIDSONG_RECONNECTS:
                    ms_attempt += 1
                    self._midsong_retries[track.ref] = ms_attempt
                    if best_pos > 1.0:
                        self._resume_pos = best_pos
                    tier = 0 if ms_attempt == 1 else 1
                    use_fallback = (tier == 1)
                    delay_ms = 350 if ms_attempt == 1 else 800
                    mm, ss = divmod(int(self._resume_pos), 60)
                    self._state.app_name = f"Reconnecting at {mm}:{ss:02d}…"
                    self._state.is_playing = False
                    self.state_changed.emit(self._state)
                    logging.info(
                        "Mid-song reconnect (%d/%d, pos=%d:%02d, tier=%d): %s",
                        ms_attempt,
                        MAX_MIDSONG_RECONNECTS,
                        mm,
                        ss,
                        tier,
                        track.title,
                    )

                    def _kick_ms(t: TrackResult = track, g: int = gen, fb: bool = use_fallback, ft: int = tier) -> None:
                        if g != self._play_gen or not self._active or t.ref != self._current_ref:
                            return

                        def _resolve_ms() -> None:
                            stream_url, thumb_url, dur = _resolve_youtube_audio_url(
                                t.ref, force_refresh=True, fallback_format=fb, fallback_tier=ft
                            )
                            t_updated = TrackResult(
                                source="youtube",
                                title=t.title,
                                artist=t.artist,
                                ref=t.ref,
                                duration=dur or t.duration,
                                thumb_url=thumb_url or t.thumb_url,
                            )
                            self._stream_ready.emit(t_updated, stream_url or "", thumb_url or t.thumb_url, g)

                        threading.Thread(target=_resolve_ms, daemon=True).start()

                    QTimer.singleShot(delay_ms, _kick_ms)
                    return

            attempt = self._retry_counts.get(track.ref, 0)
            if attempt < MAX_AUTO_RETRIES:
                attempt += 1
                self._retry_counts[track.ref] = attempt
                if best_pos > 1.0:
                    self._resume_pos = best_pos
                # Alternate webm/opus (itag 251), fresh m4a (140), and low-bitrate fallback across retries
                tier = 1 if attempt == 1 else (0 if attempt == 2 else 2)
                use_fallback = (tier == 1)
                delay_ms = (400, 900, 1500)[min(attempt - 1, 2)]
                self._state.app_name = f"Retrying ({attempt}/{MAX_AUTO_RETRIES})…"
                self._state.is_playing = False
                self.state_changed.emit(self._state)
                logging.info(
                    "Auto-retrying YouTube track (%d/%d, tier=%d) in %dms: %s",
                    attempt,
                    MAX_AUTO_RETRIES,
                    tier,
                    delay_ms,
                    track.title,
                )

                def _kick_retry(t: TrackResult = track, g: int = gen, fb: bool = use_fallback, ft: int = tier) -> None:
                    if g != self._play_gen or not self._active or t.ref != self._current_ref:
                        return

                    def _resolve_retry() -> None:
                        stream_url, thumb_url, dur = _resolve_youtube_audio_url(
                            t.ref, force_refresh=True, fallback_format=fb, fallback_tier=ft
                        )
                        t_updated = TrackResult(
                            source="youtube",
                            title=t.title,
                            artist=t.artist,
                            ref=t.ref,
                            duration=dur or t.duration,
                            thumb_url=thumb_url or t.thumb_url,
                        )
                        self._stream_ready.emit(t_updated, stream_url or "", thumb_url or t.thumb_url, g)

                    threading.Thread(target=_resolve_retry, daemon=True).start()

                QTimer.singleShot(delay_ms, _kick_retry)
                return

        # All retries exhausted (or local track error) -> auto-skip to next if safe
        can_skip = self._consecutive_skips < MAX_CONSECUTIVE_SKIPS and (
            len(self._queue) > 1 or (track is not None and track.source == "youtube" and self._autoplay_related)
        )
        if can_skip:
            self._consecutive_skips += 1
            self._state.app_name = "Skipping to next…"
            self._state.is_playing = False
            self.state_changed.emit(self._state)
            logging.info("Auto-skipping failed track (%d/%d): %s", self._consecutive_skips, MAX_CONSECUTIVE_SKIPS, track.title if track else "")

            def _do_skip(g: int = gen) -> None:
                if g == self._play_gen and self._active:
                    self.next_track()

            QTimer.singleShot(600, _do_skip)
            return

        self._state.app_name = reason
        self._state.is_playing = False
        self.state_changed.emit(self._state)

    def _on_error(self, error, error_string: str) -> None:
        if self._handling_error or not self._active:
            return
        self._handling_error = True
        try:
            # Stop immediately so Qt6 FFmpeg cannot spam Demuxing failed every ~23ms.
            self._stop_player_silently()
            track = self._current_track
            gen = self._play_gen
            logging.warning(
                "BuiltInMusicPlayer error (%s): %s | track=%s",
                error,
                error_string,
                track.ref if track else "",
            )
            self._schedule_retry_or_skip(track, gen, reason="Playback Error")
        finally:
            self._handling_error = False

    def _on_media_status(self, status) -> None:
        from PyQt6.QtMultimedia import QMediaPlayer

        if status == QMediaPlayer.MediaStatus.LoadingMedia:
            if self._state.app_name != "Buffering…" and not self._state.app_name.startswith("Retrying"):
                self._state.app_name = "Buffering…"
                self.state_changed.emit(self._state)
        elif status in (QMediaPlayer.MediaStatus.LoadedMedia, QMediaPlayer.MediaStatus.BufferedMedia):
            if self._resume_pos > 0.5 and self._player is not None:
                target_ms = int(self._resume_pos * 1000)
                if status == QMediaPlayer.MediaStatus.BufferedMedia or self._player.position() < 500:
                    try:
                        self._player.setPosition(target_ms)
                    except Exception:
                        pass
                if status == QMediaPlayer.MediaStatus.BufferedMedia:
                    self._resume_pos = 0.0
            if status == QMediaPlayer.MediaStatus.BufferedMedia:
                if self._stream_ok_since <= 0.0:
                    self._stream_ok_since = time.monotonic()
                elif (time.monotonic() - self._stream_ok_since) >= 20.0:
                    self._consecutive_skips = 0
                if self._state.app_name in ("Buffering…", "Loading…", "Reconnecting…", "Skipping to next…") or self._state.app_name.startswith("Retrying"):
                    self._state.app_name = "YouTube" if self._state.app_id == "winbar_yt" else "WinBar Local"
                    self.state_changed.emit(self._state)
        elif status == QMediaPlayer.MediaStatus.EndOfMedia:
            self.next_track(from_end=True)

