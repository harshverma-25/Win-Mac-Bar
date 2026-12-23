"""One application-owned update download, shared by all update views."""
import threading
from PyQt6.QtCore import QCoreApplication, QObject, pyqtSignal
from winbar.services.update_service import download_update_asset


class UpdateJob(QObject):
    changed = pyqtSignal()
    _progress = pyqtSignal(int, int)
    _finished = pyqtSignal(object)

    def __init__(self, parent=None, downloader=download_update_asset):
        super().__init__(parent)
        self.state = "idle"
        self.message = ""
        self.done = self.total = 0
        self.info = self.artifact = None
        self.mode = ""
        self.apply_update = None
        self._downloader = downloader
        self._cancel = threading.Event()
        self._progress.connect(self._on_progress)
        self._finished.connect(self._on_finished)

    @property
    def active(self):
        return self.state in ("downloading", "cancelling", "installing")

    def start(self, info, mode):
        if self.active:
            return False
        if self.artifact is not None and self.info == info and self.mode == mode:
            return self.install()
        self.info, self.mode, self.artifact = info, mode, None
        self.done = self.total = 0
        self._cancel.clear()
        self.state, self.message = "downloading", "Downloading update… You can close this window; downloading continues."
        self.changed.emit()
        def progress(done, total):
            try:
                self._progress.emit(done, total)
            except RuntimeError:
                self._cancel.set()
        def worker():
            try:
                artifact = self._downloader(info, mode, on_progress=progress, is_cancelled=self._cancel.is_set)
            except Exception:
                import logging
                logging.exception("Update worker failed")
                artifact = None
            if self._cancel.is_set() and artifact is not None:
                artifact.path.unlink(missing_ok=True)
                artifact = None
            try:
                self._finished.emit(artifact)
            except RuntimeError:
                pass
        threading.Thread(target=worker, name="WinBar-UpdateDownload", daemon=True).start()
        return True

    def cancel(self):
        if self.state in ("downloading", "cancelling"):
            self._cancel.set()
            self.state, self.message = "cancelling", "Cancelling download…"
            self.changed.emit()

    def _on_progress(self, done, total):
        if self.state == "downloading":
            self.done, self.total = done, total
            self.message = f"Downloading update… {done // 1024} KB" + (f" / {total // 1024} KB" if total else "")
            self.changed.emit()

    def _on_finished(self, artifact):
        if self._cancel.is_set():
            if artifact is not None:
                artifact.path.unlink(missing_ok=True)
            self.state, self.message = "cancelled", "Download cancelled."
        elif artifact is None:
            self.state, self.message = "failed", "Download failed validation or could not complete. Retry or view the release."
        else:
            self.artifact = artifact
            self.state, self.message = "ready", "Update downloaded and validated."
        self.changed.emit()
        if self.state == "ready" and self.apply_update is not None:
            self.install()

    def install(self):
        if self.artifact is None or self.active or self.apply_update is None:
            return False
        self.state, self.message = "installing", "Starting updater…"
        self.changed.emit()
        try:
            launched = self.apply_update(self.artifact, self.mode)
        except Exception:
            import logging
            logging.exception("Updater launch failed")
            launched = False
        if not launched:
            self.state, self.message = "failed", "Could not start the update. WinBar is still running; retry."
            self.changed.emit()
            return False
        return True


_JOB = None


def update_job():
    global _JOB
    if _JOB is None:
        app = QCoreApplication.instance()
        _JOB = UpdateJob(app)
        if app is not None:
            app.aboutToQuit.connect(_JOB.cancel)
    return _JOB
