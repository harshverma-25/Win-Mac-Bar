"""macOS-style 'Update Available' popup dialog with in-place download & install."""

from __future__ import annotations

import webbrowser

from PyQt6.QtCore import Qt, pyqtSignal
from PyQt6.QtGui import QFont, QGuiApplication
from PyQt6.QtWidgets import (
    QHBoxLayout,
    QLabel,
    QProgressBar,
    QPushButton,
    QScrollArea,
    QVBoxLayout,
    QWidget,
)

from winbar import __version__
from winbar.appbar import apply_window_chrome
from winbar.icons import app_logo_icon
from winbar.services.update_service import (
    UpdateInfo,
    detect_install_mode,
    download_update_asset,  # noqa: F401 - patched by tests
    has_matching_asset,
    set_skipped_version,
)
from winbar.theme import MacThemeTokens, RADIUS_CONTROL


class UpdateDialog(QWidget):
    """Floating macOS Software Update window shown when a new GitHub release is available."""

    _dl_progress = pyqtSignal(int, int)
    _dl_finished = pyqtSignal(object, str)

    def __init__(
        self,
        info: UpdateInfo,
        tokens: MacThemeTokens,
        on_apply_update=None,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._info = info
        self._tokens = tokens
        self._on_apply_update = on_apply_update
        from winbar.services.update_job import update_job
        self._job = update_job()
        self._mode = detect_install_mode()
        self._manual_update = not has_matching_asset(info, self._mode)

        self.setWindowTitle("Software Update")
        self.setWindowIcon(app_logo_icon(tokens.fg, 24))
        self.setWindowFlags(
            Qt.WindowType.Window
            | Qt.WindowType.WindowStaysOnTopHint
            | Qt.WindowType.WindowCloseButtonHint
        )
        self.setMinimumWidth(360)
        self.setMaximumWidth(440)
        self.setAttribute(Qt.WidgetAttribute.WA_DeleteOnClose, True)

        bg = tokens.window_bg
        fg = tokens.fg
        muted = tokens.fg_muted
        accent = tokens.accent_blue

        self.setStyleSheet(
            f"QWidget#updRoot {{ background: {bg}; color: {fg}; }}"
            f"QPushButton#secondary {{ background: {tokens.surface_card}; color: {fg}; border: 1px solid {tokens.border_subtle};"
            f" border-radius: {RADIUS_CONTROL}px; padding: 6px 14px; font-size: 12px; }}"
            f"QPushButton#secondary:hover {{ background: {tokens.pill_hover}; border-color: {tokens.border_strong}; }}"
            f"QPushButton#secondary:focus {{ border: 2px solid {tokens.focus_ring}; }}"
            f"QPushButton#primary {{ background: {accent}; color: {tokens.tile_active_fg}; border: none;"
            f" border-radius: {RADIUS_CONTROL}px; padding: 6px 16px; font-size: 12px; font-weight: 600; }}"
            f"QPushButton#primary:focus {{ border: 2px solid {tokens.focus_ring}; }}"
            f"QPushButton#primary:disabled {{ color: {tokens.text_disabled}; }}"
            f"QPushButton#link {{ background: transparent; color: {muted}; border: none; font-size: 11px; padding: 4px 2px; }}"
            f"QPushButton#link:hover {{ color: {fg}; }}"
            f"QProgressBar {{ background: {tokens.surface_card}; border: none; border-radius: 3px; height: 6px; }}"
            f"QProgressBar::chunk {{ background: {accent}; border-radius: 3px; }}"
        )
        self.setObjectName("updRoot")

        root = QVBoxLayout(self)
        root.setContentsMargins(20, 18, 20, 16)
        root.setSpacing(12)

        # Header: Logo + version title
        hdr = QHBoxLayout()
        hdr.setSpacing(14)
        logo = QLabel()
        logo.setPixmap(app_logo_icon(fg, 48).pixmap(48, 48))
        logo.setFixedSize(48, 48)
        logo.setStyleSheet("background: transparent;")
        hdr.addWidget(logo)

        tcol = QVBoxLayout()
        tcol.setSpacing(2)
        title = QLabel(f"WinBar {info.tag} is Available")
        tf = QFont()
        tf.setPixelSize(15)
        tf.setWeight(QFont.Weight.DemiBold)
        title.setFont(tf)
        title.setStyleSheet(f"color: {fg}; background: transparent;")
        sub = QLabel(f"You're currently running v{__version__}.")
        sub.setStyleSheet(f"color: {muted}; font-size: 12px; background: transparent;")
        tcol.addWidget(title)
        tcol.addWidget(sub)
        hdr.addLayout(tcol, 1)
        root.addLayout(hdr)

        # Release notes box
        notes_text = (info.notes or "Bug fixes, stability improvements, and polish.").strip()
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFixedHeight(110)
        scroll.setStyleSheet(
            f"QScrollArea {{ background: {tokens.surface_card}; border: 1px solid {tokens.border_subtle}; border-radius: {RADIUS_CONTROL}px; }}"
        )
        notes_lbl = QLabel(notes_text)
        notes_lbl.setWordWrap(True)
        notes_lbl.setAlignment(Qt.AlignmentFlag.AlignTop | Qt.AlignmentFlag.AlignLeft)
        notes_lbl.setStyleSheet(f"color: {fg}; background: transparent; padding: 10px; font-size: 12px;")
        scroll.setWidget(notes_lbl)
        root.addWidget(scroll)

        # Status & progress bar (hidden until downloading)
        self._status = QLabel("")
        self._status.setStyleSheet(f"color: {muted}; font-size: 11px; background: transparent;")
        self._status.hide()
        if self._manual_update and self._mode != "source":
            self._status.setText("This release has no matching build for your edition. View the release for download options.")
            self._status.setWordWrap(True)
            self._status.show()
        root.addWidget(self._status)

        self._bar = QProgressBar()
        self._bar.setTextVisible(False)
        self._bar.setRange(0, 100)
        self._bar.hide()
        root.addWidget(self._bar)

        # Buttons row
        btns = QHBoxLayout()
        btns.setSpacing(8)
        skip_btn = QPushButton("Skip This Version")
        self._skip_btn = skip_btn
        skip_btn.setObjectName("link")
        skip_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        skip_btn.clicked.connect(self._skip_version)
        btns.addWidget(skip_btn)
        btns.addStretch()

        self._later_btn = QPushButton("Later")
        self._later_btn.setObjectName("secondary")
        self._later_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self._later_btn.clicked.connect(self.close)
        btns.addWidget(self._later_btn)
        self._cancel_btn = QPushButton("Cancel download")
        self._cancel_btn.setObjectName("secondary")
        self._cancel_btn.clicked.connect(self._job.cancel)
        self._cancel_btn.hide()
        btns.addWidget(self._cancel_btn)

        self._update_btn = QPushButton("View Release" if self._manual_update else "Update & Restart")
        self._update_btn.setObjectName("primary")
        self._update_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self._update_btn.clicked.connect(self._start_update)
        btns.addWidget(self._update_btn)
        root.addLayout(btns)

        self._dl_progress.connect(self._on_progress)
        self._dl_finished.connect(self._on_finished)
        self._job.changed.connect(self._sync_job)
        self._sync_job()

        self.adjustSize()
        scr = QGuiApplication.primaryScreen()
        if scr is not None:
            geo = scr.availableGeometry()
            self.move(geo.center().x() - self.width() // 2, geo.center().y() - self.height() // 2)

    def showEvent(self, event) -> None:  # type: ignore[override]
        super().showEvent(event)
        try:
            apply_window_chrome(int(self.winId()), self._tokens.is_dark, backdrop="mica")
        except Exception:
            pass

    def _skip_version(self) -> None:
        if self._job.active:
            return
        set_skipped_version(self._info.tag)
        self.close()

    def _start_update(self) -> None:
        if self._manual_update:
            webbrowser.open(self._info.html_url)
            self.close()
            return
        self._job.start(self._info, self._mode)

    def _sync_job(self):
        job = self._job
        if job.state == "idle":
            return
        self._status.setText(job.message)
        self._status.setWordWrap(True)
        self._status.show()
        self._bar.setVisible(job.state == "downloading")
        self._bar.setRange(0, 100 if job.total else 0)
        if job.total:
            self._bar.setValue(min(100, round(100 * job.done / job.total)))
        self._skip_btn.setEnabled(not job.active)
        self._update_btn.setEnabled(not job.active)
        self._later_btn.setEnabled(True)
        self._later_btn.setText("Background" if job.active else "Later")
        self._cancel_btn.setVisible(job.state in ("downloading", "cancelling"))
        self._cancel_btn.setEnabled(job.state == "downloading")
        self.adjustSize()

    def _on_progress(self, done: int, total: int) -> None:
        if total > 0:
            pct = max(0, min(100, int(round(done * 100 / total))))
            self._bar.setRange(0, 100)
            self._bar.setValue(pct)
            self._status.setText(f"Downloading {self._info.tag}…  {pct}%  ({done // (1024 * 1024)} / {max(1, total // (1024 * 1024))} MB)")
        else:
            self._status.setText(f"Downloading {self._info.tag}…  {done // 1024} KB")

    def _on_finished(self, path, mode: str) -> None:
        if path is None:
            self._bar.hide()
            self._status.setText("Download failed. Check your connection or try Settings → General.")
            self._status.setStyleSheet("color: #FF453A; font-size: 11px; background: transparent;")
            self._update_btn.setEnabled(True)
            self._later_btn.setEnabled(True)
            return
        self._status.setText("Installing update & restarting…")
        if callable(self._on_apply_update):
            if not self._on_apply_update(path, mode):
                self._status.setText("Could not start the update. WinBar is still running. Retry or view the release.")
                self._status.setWordWrap(True)
                self._update_btn.setEnabled(True)
                self._later_btn.setEnabled(True)

