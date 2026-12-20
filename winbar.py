"""WinBar entry point — launch the authentic macOS menu bar on Windows."""

from __future__ import annotations

import atexit
import ctypes
import logging
import signal
import sys
import threading
from pathlib import Path

from PyQt6.QtCore import Qt
from PyQt6.QtGui import QFontDatabase, QGuiApplication
from PyQt6.QtWidgets import QApplication

from winbar.bar_window import WinBarWindow
from winbar.config import CONFIG_DIR, ConfigManager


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
    return app.exec()


if __name__ == "__main__":
    raise SystemExit(main())
