"""GitHub Releases update checker & zero-uninstall in-place updater for WinBar."""

from __future__ import annotations

import json
import logging
import os
import re
import subprocess
import sys
import tempfile
import time
import urllib.request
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
        for asset in data.get("assets") or []:
            name = str(asset.get("name") or "")
            url = str(asset.get("browser_download_url") or "")
            low = name.lower()
            if not url:
                continue
            if "setup" in low and low.endswith(".exe"):
                installer_url, installer_name = url, name
            elif "portable" in low and low.endswith(".exe"):
                portable_url, portable_name = url, name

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
        )
        return info, f"Update available: {tag}"
    except Exception as exc:
        logging.debug("Update check failed: %s", exc)
        return None, "Could not reach GitHub Releases."


def download_update_asset(
    info: UpdateInfo,
    mode: str,
    on_progress: Callable[[int, int], None] | None = None,
) -> Path | None:
    """Download the appropriate .exe asset for `mode` into %TEMP%."""
    if mode == "installed" and info.installer_url:
        url, fname = info.installer_url, info.installer_name or f"WinBar-Setup-{info.tag}.exe"
    elif mode == "portable" and info.portable_url:
        url, fname = info.portable_url, info.portable_name or "WinBar-Portable.exe"
    elif info.installer_url:
        url, fname = info.installer_url, info.installer_name or f"WinBar-Setup-{info.tag}.exe"
    else:
        return None

    dest = Path(tempfile.gettempdir()) / f"WinBarUpdate_{fname}"
    try:
        req = urllib.request.Request(url, headers={"User-Agent": f"WinBar/{__version__}"})
        with urllib.request.urlopen(req, timeout=30.0) as resp:
            total = int(resp.headers.get("Content-Length") or 0)
            done = 0
            with dest.open("wb") as fh:
                while True:
                    chunk = resp.read(65536)
                    if not chunk:
                        break
                    fh.write(chunk)
                    done += len(chunk)
                    if on_progress is not None:
                        on_progress(done, total)
        return dest if dest.exists() and dest.stat().st_size > 100_000 else None
    except Exception as exc:
        logging.warning("Update download failed: %s", exc)
        try:
            dest.unlink(missing_ok=True)
        except Exception:
            pass
        return None


def launch_in_place_update(downloaded_path: Path, mode: str) -> bool:
    """Launch silent in-place upgrade (no manual uninstall) so caller can quit immediately."""
    try:
        if mode == "portable" and getattr(sys, "frozen", False):
            target_exe = os.path.abspath(sys.executable)
            src_exe = str(downloaded_path)
            cmd = f'ping -n 3 127.0.0.1 >nul & move /y "{src_exe}" "{target_exe}" & start "" "{target_exe}"'
            subprocess.Popen(["cmd", "/c", cmd], creationflags=0x08000000, shell=False)
            return True

        # Inno Setup silent in-place upgrade (same AppId preserves config & relaunches via [Run])
        subprocess.Popen(
            [str(downloaded_path), "/SILENT", "/CLOSEAPPLICATIONS"],
            shell=False,
        )
        return True
    except Exception as exc:
        logging.warning("Failed launching updater: %s", exc)
        return False

