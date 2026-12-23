"""GitHub Releases update checker & zero-uninstall in-place updater for WinBar."""

from __future__ import annotations

import json
import hashlib
import logging
import os
import re
import subprocess
import sys
import tempfile
import time
import urllib.request
import urllib.parse
import struct
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

from winbar import __version__
from winbar.config import CONFIG_DIR

GITHUB_RELEASES_API = "https://api.github.com/repos/harshverma-25/Win-Mac-Bar/releases/latest"
UPDATE_STATE_FILE = CONFIG_DIR / "update_check.json"
AUTO_CHECK_INTERVAL_SEC = 12 * 3600.0


@dataclass(frozen=True)
class UpdateInfo:
    version: str
    tag: str
    html_url: str
    notes: str
    installer_url: str
    installer_name: str
    portable_url: str
    portable_name: str
    installer_size: int = 0
    portable_size: int = 0
    installer_digest: str = ""
    portable_digest: str = ""


@dataclass(frozen=True)
class DownloadedUpdate:
    path: Path
    mode: str


def parse_version(tag_or_ver: str) -> tuple[int, ...]:
    nums = [int(x) for x in re.findall(r"\d+", tag_or_ver or "")]
    return tuple(nums) if nums else (0,)


def is_newer_version(remote_tag: str, current_ver: str = __version__) -> bool:
    r = parse_version(remote_tag)
    c = parse_version(current_ver)
    n = max(len(r), len(c))
    r_pad = r + (0,) * (n - len(r))
    c_pad = c + (0,) * (n - len(c))
    return r_pad > c_pad


def detect_install_mode() -> str:
    """Return 'installed' (Inno Setup), 'portable' (one-file exe), or 'source'."""
    if not getattr(sys, "frozen", False):
        return "source"
    exe_dir = Path(sys.executable).resolve().parent
    if (exe_dir / "unins000.exe").exists() or not hasattr(sys, "_MEIPASS") or (exe_dir / "_internal").exists():
        return "installed"
    return "portable"


def _read_state() -> dict:
    try:
        if UPDATE_STATE_FILE.exists():
            raw = json.loads(UPDATE_STATE_FILE.read_text(encoding="utf-8-sig"))
            if isinstance(raw, dict):
                return raw
    except Exception:
        pass
    return {}


def _write_state(data: dict) -> None:
    try:
        CONFIG_DIR.mkdir(parents=True, exist_ok=True)
        UPDATE_STATE_FILE.write_text(json.dumps(data), encoding="utf-8")
    except Exception:
        pass


def get_skipped_version() -> str:
    return str(_read_state().get("skipped_version") or "").strip()


def set_skipped_version(tag: str) -> None:
    state = _read_state()
    state["skipped_version"] = str(tag or "").strip()
    _write_state(state)


def should_show_popup(info: UpdateInfo) -> bool:
    return bool(info.tag) and info.tag != get_skipped_version()


def should_auto_check() -> bool:
    last = float(_read_state().get("last_check", 0.0) or 0.0)
    return (time.time() - last) >= AUTO_CHECK_INTERVAL_SEC


def _record_check_time() -> None:
    state = _read_state()
    state["last_check"] = time.time()
    _write_state(state)


def check_for_updates(timeout: float = 6.0) -> tuple[UpdateInfo | None, str]:
    """Query GitHub Releases API. Returns (UpdateInfo if newer else None, status_text)."""
    try:
        req = urllib.request.Request(
            GITHUB_RELEASES_API,
            headers={
                "User-Agent": f"WinBar/{__version__}",
                "Accept": "application/vnd.github+json",
            },
        )
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            data = json.loads(resp.read().decode("utf-8", errors="ignore"))
        _record_check_time()
        tag = str(data.get("tag_name") or "").strip()
        if not tag:
            return None, "No releases published yet."
        if not is_newer_version(tag, __version__):
            return None, f"You're up to date (v{__version__})."

        installer_url = ""
        installer_name = ""
        portable_url = ""
        portable_name = ""
        metadata = {}
        for asset in data.get("assets") or []:
            name = str(asset.get("name") or "")
            url = str(asset.get("browser_download_url") or "")
            low = name.lower()
            if not url:
                continue
            if "setup" in low and low.endswith(".exe"):
                installer_url, installer_name = url, name
                metadata["installer_size"] = max(0, int(asset.get("size") or 0))
                metadata["installer_digest"] = str(asset.get("digest") or "")
            elif "portable" in low and low.endswith(".exe"):
                portable_url, portable_name = url, name
                metadata["portable_size"] = max(0, int(asset.get("size") or 0))
                metadata["portable_digest"] = str(asset.get("digest") or "")

        notes = str(data.get("body") or "").strip()
        info = UpdateInfo(
            version=tag.lstrip("vV"),
            tag=tag,
            html_url=str(data.get("html_url") or "https://github.com/harshverma-25/Win-Mac-Bar/releases"),
            notes=notes[:600],
            installer_url=installer_url,
            installer_name=installer_name,
            portable_url=portable_url,
            portable_name=portable_name,
            **metadata,
        )
        return info, f"Update available: {tag}"
    except Exception as exc:
        logging.debug("Update check failed: %s", exc)
        return None, "Could not reach GitHub Releases."


def download_update_asset(
    info: UpdateInfo,
    mode: str,
    on_progress: Callable[[int, int], None] | None = None,
    is_cancelled: Callable[[], bool] = lambda: False,
) -> DownloadedUpdate | None:
    """Download the appropriate .exe asset for `mode` into %TEMP%."""
    if mode == "installed" and info.installer_url:
        url, fname = info.installer_url, info.installer_name or f"WinBar-Setup-{info.tag}.exe"
    elif mode == "portable" and info.portable_url:
        url, fname = info.portable_url, info.portable_name or "WinBar-Portable.exe"
    else:
        return None

    dest = None
    partial = None
    try:
        if urllib.parse.urlparse(url).scheme != "https" or Path(fname).suffix.lower() != ".exe":
            raise ValueError("Expected an HTTPS executable asset")
        expected = info.portable_size if mode == "portable" else info.installer_size
        digest = info.portable_digest if mode == "portable" else info.installer_digest
        hasher = hashlib.sha256()
        dest = Path(tempfile.mkdtemp(prefix="WinBarUpdate_")) / Path(fname).name
        partial = dest.with_suffix(".exe.part")
        req = urllib.request.Request(url, headers={"User-Agent": f"WinBar/{__version__}"})
        with urllib.request.urlopen(req, timeout=30.0) as resp:
            total = int(resp.headers.get("Content-Length") or 0)
            if expected and total and total != expected:
                raise ValueError("Release size does not match response size")
            done = 0
            with partial.open("wb") as fh:
                while True:
                    if is_cancelled():
                        raise InterruptedError("Download cancelled")
                    chunk = resp.read(65536)
                    if not chunk:
                        break
                    fh.write(chunk)
                    done += len(chunk)
                    if done > 1024 * 1024 * 1024 or (expected and done > expected):
                        raise ValueError("Update exceeds expected size")
                    hasher.update(chunk)
                    if on_progress is not None:
                        on_progress(done, total)
        if is_cancelled() or done <= 100_000 or (total > 0 and done != total) or (expected and done != expected):
            raise ValueError("Incomplete update download")
        if digest and digest.lower() != "sha256:" + hasher.hexdigest():
            raise ValueError("Release digest mismatch or unsupported digest")
        if not is_windows_executable(partial):
            raise ValueError("Downloaded asset is not a Windows executable")
        os.replace(partial, dest)
        return DownloadedUpdate(dest, mode)
    except Exception as exc:
        logging.warning("Update download failed: %s", exc)
        try:
            if dest is not None:
                dest.unlink(missing_ok=True)
            if partial is not None:
                partial.unlink(missing_ok=True)
            if dest is not None:
                dest.parent.rmdir()
        except Exception:
            pass
        return None


def is_windows_executable(path: Path) -> bool:
    """Validate PE headers/section bounds, allowing installer overlay data."""
    try:
        size = path.stat().st_size
        with path.open("rb") as stream:
            dos = stream.read(64)
            if len(dos) != 64 or dos[:2] != b"MZ":
                return False
            offset = struct.unpack_from("<I", dos, 60)[0]
            if not 64 <= offset <= min(size - 24, 1024 * 1024):
                return False
            stream.seek(offset)
            header = stream.read(24)
            machine, sections = struct.unpack_from("<HH", header, 4)
            optional_size, flags = struct.unpack_from("<HH", header, 20)
            if header[:4] != b"PE\0\0" or machine not in (0x14c, 0x8664, 0xaa64) or not 1 <= sections <= 96 or not flags & 2 or flags & 0x2000:
                return False
            optional = stream.read(optional_size)
            if len(optional) < 96 or struct.unpack_from("<H", optional)[0] not in (0x10b, 0x20b):
                return False
            for _ in range(sections):
                section = stream.read(40)
                if len(section) != 40:
                    return False
                raw_size, raw_offset = struct.unpack_from("<II", section, 16)
                if raw_size and raw_offset + raw_size > size:
                    return False
        return True
    except (OSError, struct.error):
        return False


def has_matching_asset(info: UpdateInfo, mode: str) -> bool:
    return bool(info.portable_url) if mode == "portable" else bool(info.installer_url) if mode == "installed" else False


def launch_in_place_update(download: DownloadedUpdate, mode: str) -> bool:
    """Launch silent in-place upgrade (no manual uninstall) so caller can quit immediately."""
    try:
        if not isinstance(download, DownloadedUpdate) or download.mode != mode:
            return False
        downloaded_path = download.path.resolve(strict=True)
        if mode not in ("portable", "installed") or downloaded_path.suffix.lower() != ".exe":
            return False
        if mode == "portable" and getattr(sys, "frozen", False):
            return _launch_portable_helper(downloaded_path)
        if mode == "portable":
            return False

        # Inno Setup silent in-place upgrade (same AppId preserves config & relaunches via [Run])
        subprocess.Popen(
            [str(downloaded_path), "/SILENT", "/CLOSEAPPLICATIONS"],
            shell=False,
        )
        return True
    except Exception as exc:
        logging.warning("Failed launching updater: %s", exc)
        return False


def _launch_portable_helper(downloaded_path: Path) -> bool:
    """Wait for helper readiness before allowing the current app to shut down."""
    from winbar.storage import atomic_write_text

    job = Path(tempfile.mkdtemp(prefix="WinBarApply_"))
    helper = job / "apply.ps1"
    bundled_helper = Path(__file__).resolve().parents[2] / "assets" / "update-portable.ps1"
    helper.write_bytes(bundled_helper.read_bytes())
    request = job / "request.json"
    atomic_write_text(request, json.dumps({
        "parent_pid": os.getpid(), "source": str(downloaded_path),
        "target": str(Path(sys.executable).resolve()),
    }), backup=False)
    powershell = Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    proc = subprocess.Popen(
        [str(powershell), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
         "-File", str(helper), "-RequestPath", str(request)],
        creationflags=0x08000000, shell=False,
    )
    deadline = time.monotonic() + 10.0
    while time.monotonic() < deadline:
        if (job / "ready").exists() and proc.poll() is None:
            return True
        if proc.poll() is not None:
            return False
        time.sleep(0.05)
    proc.terminate()
    logging.warning("Portable updater did not become ready; details in %s", job)
    return False

