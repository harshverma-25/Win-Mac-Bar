"""Exclude stale UI Automation measurements from taskbar region commits."""
import threading


class ClipGate:
    def __init__(self):
        self._generation = 0
        self._enabled = True
        self._lock = threading.Lock()

    def token(self):
        return self._generation

    def invalidate(self):
        self._generation += 1

    def enable(self):
        self.invalidate()
        self._enabled = True

    def commit(self, generation, operation):
        with self._lock:
            if not self._enabled or generation != self._generation:
                return False
            return operation()

    def restore(self, operation, timeout=0.2):
        self._enabled = False
        self.invalidate()
        if not self._lock.acquire(timeout=timeout):
            return False
        try:
            return operation() is not False
        finally:
            self._lock.release()
