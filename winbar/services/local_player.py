"""Built-in WinBar music player: Local ~/Music files + YouTube/YT Music audio streaming.

Uses PyQt6 QtMultimedia (QMediaPlayer + QAudioOutput) lazy-created only on first playback,
so idle startup RAM stays untouched. Emits MediaState compatible with MediaPopup.
"""

from __future__ import annotations

import logging
import re
import threading
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from PyQt6.QtCore import QObject, QUrl, pyqtSignal

from winbar.services.media_service import MediaState

AUDIO_EXTS = {".mp3", ".m4a", ".wav", ".flac", ".ogg", ".aac", ".wma"}


@dataclass(frozen=True)
class TrackResult:
    source: str  # "local" | "youtube"
    title: str
    artist: str
    ref: str  # file path for local, video URL for youtube
    duration: float = 0.0
    thumb_url: str = ""


def scan_local_music(limit: int = 300) -> list[TrackResult]:
    """Scan ~/Music recursively for audio files."""
    music_dir = Path.home() / "Music"
    if not music_dir.exists():
        return []
    results: list[TrackResult] = []
    try:
        for p in sorted(music_dir.rglob("*")):
            if p.is_file() and p.suffix.lower() in AUDIO_EXTS:
                stem = p.stem.replace("_", " ").strip()
                artist = p.parent.name if p.parent != music_dir else "Local Library"
                if " - " in stem:
                    parts = stem.split(" - ", 1)
                    artist, title = parts[0].strip(), parts[1].strip()
                else:
                    title = stem
                results.append(TrackResult(source="local", title=title, artist=artist, ref=str(p)))
                if len(results) >= limit:
                    break
    except Exception as exc:
        logging.debug("Local music scan failed: %s", exc)
    return results


def search_local_music(query: str, limit: int = 5) -> list[TrackResult]:
    q = query.strip().lower()
    tracks = scan_local_music()
    if not q:
        return tracks[:limit]
    hits = [t for t in tracks if q in t.title.lower() or q in t.artist.lower()]
    return hits[:limit]


def search_youtube(query: str, limit: int = 6) -> list[TrackResult]:
    """Search YouTube via yt-dlp extract_flat (fast, no download)."""
    q = query.strip()
    if not q:
        return []
    try:
        import yt_dlp

        opts = {
            "quiet": True,
            "no_warnings": True,
            "extract_flat": True,
            "skip_download": True,
            "noplaylist": True,
        }
        with yt_dlp.YoutubeDL(opts) as ydl:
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
        return results
    except Exception as exc:
        logging.warning("YouTube search failed: %s", exc)
        return []


def _resolve_youtube_audio_url(video_url: str) -> tuple[str | None, str, float]:
    """Resolve direct audio-only stream URL (preferring m4a/AAC for native QtMultimedia playback)."""
    try:
        import yt_dlp

        opts = {
            "quiet": True,
            "no_warnings": True,
            "skip_download": True,
            "noplaylist": True,
            "format": "bestaudio[ext=m4a]/bestaudio[acodec^=mp4a]/bestaudio/best",
        }
        with yt_dlp.YoutubeDL(opts) as ydl:
            info = ydl.extract_info(video_url, download=False)
        if not info:
            return None, "", 0.0
        stream_url = info.get("url")
        thumb = info.get("thumbnail") or ""
        dur = float(info.get("duration") or 0.0)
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
    _stream_ready = pyqtSignal(object, str, object)  # (TrackResult, stream_url, thumb_bytes)
    _radio_ready = pyqtSignal(list, bool)  # (related_tracks, play_next)

    def __init__(self, parent: QObject | None = None) -> None:
        super().__init__(parent)
        self._player: Any = None
        self._audio: Any = None
        self._state = MediaState()
        self._queue: list[TrackResult] = []
        self._queue_idx: int = -1
        self._played_refs: set[str] = set()
        self._autoplay_related = True
        self._radio_fetching = False
        self._active = False
        self._stream_ready.connect(self._on_stream_ready)
        self._radio_ready.connect(self._on_radio_ready)

    @property
    def is_active(self) -> bool:
        return self._active and self._state.has_session

    @property
    def state(self) -> MediaState:
        return self._state

    def _ensure_player(self) -> bool:
        if self._player is not None:
            return True
        try:
            from PyQt6.QtMultimedia import QAudioOutput, QMediaPlayer

            self._audio = QAudioOutput(self)
            self._audio.setVolume(0.85)
            self._player = QMediaPlayer(self)
            self._player.setAudioOutput(self._audio)
            self._player.positionChanged.connect(self._on_position)
            self._player.durationChanged.connect(self._on_duration)
            self._player.playbackStateChanged.connect(self._on_playback_state)
            self._player.mediaStatusChanged.connect(self._on_media_status)
            return True
        except Exception as exc:
            logging.warning("QtMultimedia unavailable: %s", exc)
            return False

    def play_track(self, track: TrackResult, queue: list[TrackResult] | None = None) -> None:
        self._played_refs.add(track.ref)
        if queue is not None:
            # Start a fresh queue from the chosen track (radio will append similar songs automatically)
            self._queue = [track]
            self._queue_idx = 0
        else:
            if not self._queue:
                self._queue = [track]
                self._queue_idx = 0

        if track.source == "local":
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
                thumb_bytes = _fetch_bytes(thumb_url or track.thumb_url) if stream_url else None
                t_updated = TrackResult(
                    source="youtube",
                    title=track.title,
                    artist=track.artist,
                    ref=track.ref,
                    duration=dur or track.duration,
                    thumb_url=thumb_url or track.thumb_url,
                )
                self._stream_ready.emit(t_updated, stream_url or "", thumb_bytes)

            threading.Thread(target=_resolve, daemon=True).start()

    def _on_stream_ready(self, track: TrackResult, stream_url: str, thumb_bytes: bytes | None) -> None:
        if not stream_url:
            self._state.app_name = "Stream Error"
            self._state.is_playing = False
            self.state_changed.emit(self._state)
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
            position=0.0,
            duration=track.duration,
            thumbnail_bytes=thumb_bytes,
        )
        self._player.setSource(QUrl(stream_url))
        self._player.play()
        self.state_changed.emit(self._state)

        # Prefetch similar songs in the background so playback continues seamlessly
        if self._autoplay_related and len(self._queue) - self._queue_idx <= 3:
            self._prefetch_radio(track.ref)

    def _prefetch_radio(self, seed_url: str, play_next_when_ready: bool = False) -> None:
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
        if related:
            self._queue.extend(related)
            if play_next and self._active and self._queue_idx + 1 < len(self._queue):
                self._queue_idx += 1
                self.play_track(self._queue[self._queue_idx])

    def toggle_play_pause(self) -> None:
        if self._player is None:
            return
        from PyQt6.QtMultimedia import QMediaPlayer

        if self._player.playbackState() == QMediaPlayer.PlaybackState.PlayingState:
            self._player.pause()
        else:
            self._player.play()

    def pause(self) -> None:
        if self._player is not None:
            self._player.pause()

    def next_track(self) -> None:
        if not self._queue:
            return
        if self._queue_idx + 1 < len(self._queue):
            self._queue_idx += 1
            self.play_track(self._queue[self._queue_idx])
            return
        # End of queue — fetch more similar songs from the last YouTube track automatically!
        cur = self._queue[self._queue_idx]
        if self._autoplay_related and cur.source == "youtube":
            self._prefetch_radio(cur.ref, play_next_when_ready=True)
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
        if self._player is not None:
            self._player.setPosition(max(0, int(seconds * 1000)))

    def stop(self) -> None:
        self._active = False
        if self._player is not None:
            try:
                self._player.stop()
            except Exception:
                pass
        self._state = MediaState(has_session=False)
        self.state_changed.emit(self._state)

    def _on_position(self, ms: int) -> None:
        self._state.position = max(0.0, ms / 1000.0)
        self.progress_changed.emit(self._state.position, self._state.duration)

    def _on_duration(self, ms: int) -> None:
        if ms > 0:
            self._state.duration = ms / 1000.0
            self.progress_changed.emit(self._state.position, self._state.duration)

    def _on_playback_state(self, pb_state) -> None:
        from PyQt6.QtMultimedia import QMediaPlayer

        self._state.is_playing = pb_state == QMediaPlayer.PlaybackState.PlayingState
        self.state_changed.emit(self._state)

    def _on_media_status(self, status) -> None:
        from PyQt6.QtMultimedia import QMediaPlayer

        if status == QMediaPlayer.MediaStatus.EndOfMedia:
            self.next_track()

