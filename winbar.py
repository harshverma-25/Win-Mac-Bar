"""WinBar entry point — launch the authentic macOS menu bar on Windows."""

from __future__ import annotations

import atexit
import ctypes
import signal
import sys
from pathlib import Path

from PyQt6.QtCore import Qt
from PyQt6.QtGui import QFontDatabase
from PyQt6.QtWidgets import QApplication

from winbar.bar_window import WinBarWindow
from winbar.config import ConfigManager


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
    mutex = _acquire_single_instance()
    if mutex is None:
        return 0

    app = QApplication(sys.argv)
    app.setQuitOnLastWindowClosed(False)
    app.setApplicationName("WinBar")

    _load_bundled_fonts()

    config = ConfigManager()
    bar = WinBarWindow(config)
    atexit.register(bar.cleanup)

    def _handle_signal(_sig, _frame) -> None:
        bar.cleanup()
        app.quit()

    signal.signal(signal.SIGINT, _handle_signal)
    signal.signal(signal.SIGTERM, _handle_signal)

    bar.show()
    return app.exec()


if __name__ == "__main__":
    raise SystemExit(main())

