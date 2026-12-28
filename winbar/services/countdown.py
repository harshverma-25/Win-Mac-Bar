"""Deadline-based countdowns. On Windows elapsed time includes system sleep."""

import ctypes
import math
import sys
import time

if sys.platform == "win32":
    _kernel32 = ctypes.WinDLL("kernel32")
    _ticks = _kernel32.GetTickCount64
    _ticks.argtypes = []
    _ticks.restype = ctypes.c_ulonglong


def elapsed_clock() -> float:
    return _ticks() / 1000.0 if sys.platform == "win32" else time.monotonic()


class Countdown:
    def __init__(self, clock=elapsed_clock):
        self._clock = clock
        self._deadline = None
        self._remaining = 0.0
        self.finished = False

    @property
    def remaining(self) -> int:
        return math.ceil(self._seconds())

    def _seconds(self) -> float:
        return max(0.0, self._deadline - self._clock()) if self.running else self._remaining

    @property
    def running(self) -> bool:
        return self._deadline is not None

    def reset(self, seconds: float = 0) -> None:
        self._deadline = None
        self._remaining = max(0.0, float(seconds))
        self.finished = False

    def resume(self) -> None:
        if not self.running and self._remaining > 0:
            self._deadline = self._clock() + self._remaining

    def pause(self) -> None:
        self._remaining = self._seconds()
        self._deadline = None

    def poll(self) -> bool:
        if self.running and self._seconds() <= 0:
            self._deadline = None
            self._remaining = 0.0
            self.finished = True
            return True
        return False
