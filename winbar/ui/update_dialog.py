"""macOS-style 'Update Available' popup dialog with in-place download & install."""

from __future__ import annotations

import threading
import webbrowser

from PyQt6 import sip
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
    download_update_asset,
    set_skipped_version,
)
from winbar.theme import MacThemeTokens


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
        self._mode = detect_install_mode()

        self.setWindowTitle("Software Update")
        self.setWindowIcon(app_logo_icon(tokens.fg, 24))
        self.setWindowFlags(
            Qt.WindowType.Window
            | Qt.WindowType.WindowStaysOnTopHint
            | Qt.WindowType.WindowCloseButtonHint
        )
        self.setFixedWidth(440)
        self.setAttribute(Qt.WidgetAttribute.WA_DeleteOnClose, True)

        bg = "#1E1E1E" if tokens.is_dark else "#F5F5F7"
        card = "#2A2A2C" if tokens.is_dark else "#FFFFFF"
        border = "rgba(255,255,255,0.10)" if tokens.is_dark else "rgba(0,0,0,0.10)"
        fg = "#FFFFFF" if tokens.is_dark else "#1D1D1F"
        muted = "#98989D" if tokens.is_dark else "#6E6E73"
        accent = tokens.accent_blue

        self.setStyleSheet(
            f"QWidget#updRoot {{ background: {bg}; color: {fg}; }}"
            f"QPushButton#secondary {{ background: {card}; color: {fg}; border: 1px solid {border};"
            f" border-radius: 7px; padding: 6px 14px; font-size: 12px; }}"
            f"QPushButton#secondary:hover {{ border-color: {accent}; }}"
            f"QPushButton#primary {{ background: {accent}; color: #FFFFFF; border: none;"
            f" border-radius: 7px; padding: 6px 16px; font-size: 12px; font-weight: 600; }}"
            f"QPushButton#primary:disabled {{ opacity: 0.6; }}"
            f"QPushButton#link {{ background: transparent; color: {muted}; border: none; font-size: 11px; padding: 4px 2px; }}"
            f"QPushButton#link:hover {{ color: {fg}; }}"
            f"QProgressBar {{ background: {card}; border: none; border-radius: 3px; height: 6px; }}"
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
            f"QScrollArea {{ background: {card}; border: 1px solid {border}; border-radius: 9px; }}"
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

        self._update_btn = QPushButton("View Release" if self._mode == "source" else "Update & Restart")
        self._update_btn.setObjectName("primary")
        self._update_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self._update_btn.clicked.connect(self._start_update)
        btns.addWidget(self._update_btn)
        root.addLayout(btns)

        self._dl_progress.connect(self._on_progress)
        self._dl_finished.connect(self._on_finished)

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
        set_skipped_version(self._info.tag)
        self.close()

    def _start_update(self) -> None:
        if self._mode == "source":
            webbrowser.open(self._info.html_url)
            self.close()
            return
        self._update_btn.setEnabled(False)
        self._later_btn.setEnabled(False)
        self._status.setText("Downloading update…")
        self._status.show()
        self._bar.setRange(0, 0)
        self._bar.show()
        self.adjustSize()
        info, mode = self._info, self._mode

        def _worker() -> None:
            path = download_update_asset(info, mode, on_progress=lambda d, t: self._dl_progress.emit(d, t))
            if not sip.isdeleted(self):
                try:
                    self._dl_finished.emit(path, mode)
                except RuntimeError:
                    pass

        threading.Thread(target=_worker, name="WinBar-UpdateDialogDL", daemon=True).start()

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
            self._on_apply_update(path, mode)
