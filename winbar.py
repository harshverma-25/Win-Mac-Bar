"""WinBar entry point — launch the authentic macOS menu bar on Windows."""

from __future__ import annotations

import atexit
import ctypes
import logging
import signal
import subprocess
import sys
import threading
from pathlib import Path


def _run_restore_watchdog(parent_pid: int) -> int:
    """Zero-CPU detached watchdog: restores Shell_TrayWnd region if WinBar is force-killed."""
    SYNCHRONIZE = 0x00100000
    INFINITE = 0xFFFFFFFF
    kernel32 = ctypes.windll.kernel32
    user32 = ctypes.windll.user32
    h_proc = kernel32.OpenProcess(SYNCHRONIZE, False, int(parent_pid))
    if h_proc:
        try:
            kernel32.WaitForSingleObject(h_proc, INFINITE)
        finally:
            kernel32.CloseHandle(h_proc)
    flag = Path.home() / ".winbar" / "clip_active.flag"
    if flag.exists():
        try:
            hwnd = user32.FindWindowW("Shell_TrayWnd", None)
            if hwnd:
                user32.SetWindowRgn(hwnd, None, True)
        except Exception:
            pass
        try:
            flag.unlink(missing_ok=True)
        except Exception:
            pass
    return 0


if __name__ == "__main__" and len(sys.argv) >= 3 and sys.argv[1] == "--restore-watchdog":
    try:
        raise SystemExit(_run_restore_watchdog(int(sys.argv[2])))
    except ValueError:
        raise SystemExit(1)

from PyQt6.QtCore import Qt
from PyQt6.QtGui import QFontDatabase, QGuiApplication
from PyQt6.QtWidgets import QApplication

from winbar.bar_window import WinBarWindow
from winbar.config import CONFIG_DIR, ConfigManager
from winbar.theme import make_bar_font, resolve_ui_font_family


def _suppress_child_console_windows() -> None:
    """Prevent yt-dlp / JS runtimes (node/deno) from flashing a black console window on Windows."""
    if sys.platform != "win32":
        return
    orig_popen = subprocess.Popen
    create_no_window = 0x08000000

    class _SilentPopen(orig_popen):  # type: ignore[misc,valid-type]
        def __init__(self, *args, **kwargs):
            flags = kwargs.get("creationflags") or 0
            kwargs["creationflags"] = flags | create_no_window
            super().__init__(*args, **kwargs)

    subprocess.Popen = _SilentPopen  # type: ignore[misc]


def _setup_logging() -> None:
    try:
        CONFIG_DIR.mkdir(parents=True, exist_ok=True)
        logging.basicConfig(
            filename=str(CONFIG_DIR / "winbar.log"),
            level=logging.INFO,
            format="%(asctime)s [%(levelname)s] %(message)s",
        )
    except Exception:
        pass

    def _excepthook(exc_type, exc_value, exc_tb) -> None:
        logging.exception("Unhandled exception", exc_info=(exc_type, exc_value, exc_tb))

    def _thread_excepthook(args: threading.ExceptHookArgs) -> None:
        logging.exception("Unhandled thread exception", exc_info=(args.exc_type, args.exc_value, args.exc_traceback))

    sys.excepthook = _excepthook
    threading.excepthook = _thread_excepthook


def _load_bundled_fonts() -> None:
    fonts_dir = Path(__file__).resolve().parent / "assets" / "fonts"
    if not fonts_dir.exists():
        return
    for ext in ("*.ttf", "*.otf"):
        for font_file in fonts_dir.glob(ext):
            QFontDatabase.addApplicationFont(str(font_file))


def _acquire_single_instance() -> int | None:
    mutex = ctypes.windll.kernel32.CreateMutexW(None, False, "WinBar_SingleInstance_Mutex_v1")
    if ctypes.windll.kernel32.GetLastError() == 183:  # ERROR_ALREADY_EXISTS
        return None
    return mutex


def main() -> int:
    _suppress_child_console_windows()
    _setup_logging()

    mutex = _acquire_single_instance()
    if mutex is None:
        return 0

    QGuiApplication.setHighDpiScaleFactorRoundingPolicy(
        Qt.HighDpiScaleFactorRoundingPolicy.PassThrough
    )

    app = QApplication(sys.argv)
    app.setQuitOnLastWindowClosed(False)
    app.setApplicationName("WinBar")

    _load_bundled_fonts()

    config = ConfigManager()
    ui_fam = resolve_ui_font_family(str(config.get("font_family", "SF Pro Text")))
    app.setFont(make_bar_font(ui_fam, 13.0))
    bar = WinBarWindow(config)
    atexit.register(bar.cleanup)

    # Guarantee ghost AppBar cleanup even on unexpected uncaught exception
    orig_hook = sys.excepthook

    def _safe_excepthook(exc_type, exc_value, exc_tb) -> None:
        try:
            bar.cleanup()
        except Exception:
            pass
        orig_hook(exc_type, exc_value, exc_tb)

    sys.excepthook = _safe_excepthook

    def _handle_signal(_sig, _frame) -> None:
        bar.cleanup()
        app.quit()

    signal.signal(signal.SIGINT, _handle_signal)
    signal.signal(signal.SIGTERM, _handle_signal)

    bar.show()
    try:
        return app.exec()
    finally:
        try:
            ctypes.windll.kernel32.CloseHandle(mutex)
        except Exception:
            pass


if __name__ == "__main__":
    raise SystemExit(main())
