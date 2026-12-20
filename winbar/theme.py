"""Single authentic macOS Menu Bar theme with Auto Light/Dark glass adaptation."""

from __future__ import annotations

import winreg
from dataclasses import dataclass

from PyQt6.QtCore import QObject, QTimer, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QFontDatabase

PERSONALIZE_KEY = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"


@dataclass(frozen=True)
class MacThemeTokens:
    is_dark: bool
    bar_bg_rgb: tuple[int, int, int]
    bar_border: str
    fg: str
    fg_muted: str
    pill_hover: str
    pill_active: str
    popup_bg: str
    popup_border: str
    tile_bg: str
    tile_bg_hover: str
    tile_active_bg: str
    tile_active_fg: str
    accent_blue: str
    accent_green: str
    accent_purple: str
    accent_red: str
    divider: str
    slider_track: str
    slider_fill: str


DARK_TOKENS = MacThemeTokens(
    is_dark=True,
    bar_bg_rgb=(28, 28, 34),
    bar_border="rgba(255, 255, 255, 0.11)",
    fg="#F5F5F7",
    fg_muted="rgba(245, 245, 247, 0.62)",
    pill_hover="rgba(255, 255, 255, 0.13)",
    pill_active="rgba(255, 255, 255, 0.22)",
    popup_bg="rgba(34, 34, 40, 0.90)",
    popup_border="rgba(255, 255, 255, 0.16)",
    tile_bg="rgba(255, 255, 255, 0.09)",
    tile_bg_hover="rgba(255, 255, 255, 0.14)",
    tile_active_bg="#0A84FF",
    tile_active_fg="#FFFFFF",
    accent_blue="#0A84FF",
    accent_green="#30D158",
    accent_purple="#BF5AF2",
    accent_red="#FF453A",
    divider="rgba(255, 255, 255, 0.12)",
    slider_track="rgba(255, 255, 255, 0.16)",
    slider_fill="#FFFFFF",
)

LIGHT_TOKENS = MacThemeTokens(
    is_dark=False,
    bar_bg_rgb=(242, 242, 247),
    bar_border="rgba(0, 0, 0, 0.10)",
    fg="#1D1D1F",
    fg_muted="rgba(29, 29, 31, 0.58)",
    pill_hover="rgba(0, 0, 0, 0.08)",
    pill_active="rgba(0, 0, 0, 0.14)",
    popup_bg="rgba(248, 248, 252, 0.92)",
    popup_border="rgba(0, 0, 0, 0.12)",
    tile_bg="rgba(0, 0, 0, 0.055)",
    tile_bg_hover="rgba(0, 0, 0, 0.09)",
    tile_active_bg="#007AFF",
    tile_active_fg="#FFFFFF",
    accent_blue="#007AFF",
    accent_green="#28CD41",
    accent_purple="#AF52DE",
    accent_red="#FF3B30",
    divider="rgba(0, 0, 0, 0.10)",
    slider_track="rgba(0, 0, 0, 0.12)",
    slider_fill="#FFFFFF",
)


def read_windows_is_dark() -> bool:
    """Return True when Windows taskbar/shell uses Dark Mode."""
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, PERSONALIZE_KEY) as key:
            for name in ("SystemUsesLightTheme", "AppsUseLightTheme"):
                try:
                    value, _ = winreg.QueryValueEx(key, name)
                    return int(value) == 0
                except OSError:
                    continue
    except OSError:
        pass
    return True


def resolve_ui_font_family(preferred: str = "SF Pro Text") -> str:
    """Prefer SF Pro Text/Display, then Inter, then Segoe UI Variable Text."""
    families = set(QFontDatabase.families())
    candidates = [
        preferred,
        "SF Pro Text",
        "SF Pro Display",
        "SF Pro",
        "Inter",
        "Segoe UI Variable Text",
        "Segoe UI Variable Display",
        "Segoe UI",
    ]
    for name in candidates:
        if name in families:
            return name
    return QFont().defaultFamily()


def make_bar_font(family: str, size: int = 13, weight: QFont.Weight = QFont.Weight.Medium) -> QFont:
    font = QFont(family)
    font.setPixelSize(size)
    font.setWeight(weight)
    font.setHintingPreference(QFont.HintingPreference.PreferNoHinting)
    font.setStyleStrategy(QFont.StyleStrategy.PreferAntialias)
    return font


def bar_rgba_css(tokens: MacThemeTokens, opacity: float) -> str:
    r, g, b = tokens.bar_bg_rgb
    return f"rgba({r}, {g}, {b}, {opacity:.2f})"


def bar_qcolor(tokens: MacThemeTokens, opacity: float) -> QColor:
    r, g, b = tokens.bar_bg_rgb
    c = QColor(r, g, b)
    c.setAlphaF(max(0.0, min(1.0, opacity)))
    return c


class ThemeWatcher(QObject):
    """Polls Windows theme preference smoothly so the bar adapts instantly."""

    theme_changed = pyqtSignal(object)  # emits MacThemeTokens

    def __init__(self, parent: QObject | None = None) -> None:
        super().__init__(parent)
        self._is_dark = read_windows_is_dark()
        self._timer = QTimer(self)
        self._timer.setInterval(1200)
        self._timer.timeout.connect(self._check)
        self._timer.start()

    @property
    def tokens(self) -> MacThemeTokens:
        return DARK_TOKENS if self._is_dark else LIGHT_TOKENS

    @property
    def is_dark(self) -> bool:
        return self._is_dark

    def _check(self) -> None:
        dark = read_windows_is_dark()
        if dark != self._is_dark:
            self._is_dark = dark
            self.theme_changed.emit(self.tokens)

