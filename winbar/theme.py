"""Single authentic macOS Menu Bar theme with Windows Accent Color & vibrancy helpers."""

from __future__ import annotations

import random
import winreg
from dataclasses import dataclass, replace

from PyQt6.QtCore import QObject, QTimer, Qt, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QFontDatabase, QImage, QPixmap

PERSONALIZE_KEY = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
DWM_KEY = r"Software\Microsoft\Windows\DWM"

# Consistent corner-radius scale used across the whole app
RADIUS_BAR = 10
RADIUS_POPUP = 14
RADIUS_TILE = 10
RADIUS_BUTTON = 8
RADIUS_PILL = 6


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


def read_windows_accent_color() -> str | None:
    """Read Windows DWM AccentColor (ABGR DWORD) as '#RRGGBB'."""
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, DWM_KEY) as key:
            val, _ = winreg.QueryValueEx(key, "AccentColor")
            dword = int(val) & 0xFFFFFFFF
            r = dword & 0xFF
            g = (dword >> 8) & 0xFF
            b = (dword >> 16) & 0xFF
            return f"#{r:02X}{g:02X}{b:02X}"
    except OSError:
        return None


def tokens_with_accent(tokens: MacThemeTokens, accent_pref: str = "system") -> MacThemeTokens:
    """Apply either the Windows DWM accent color or a manual hex override."""
    chosen: str | None = None
    if accent_pref and accent_pref != "system" and accent_pref.startswith("#") and len(accent_pref) == 7:
        chosen = accent_pref
    else:
        chosen = read_windows_accent_color()
    if not chosen:
        return tokens
    return replace(tokens, accent_blue=chosen, tile_active_bg=chosen)


_NOISE_TILE: QPixmap | None = None


def get_vibrancy_noise_tile() -> QPixmap:
    """Generate a tiny cached subtle film-grain tile for authentic macOS glass vibrancy."""
    global _NOISE_TILE
    if _NOISE_TILE is not None:
        return _NOISE_TILE
    size = 64
    img = QImage(size, size, QImage.Format.Format_ARGB32)
    rng = random.Random(42)
    for y in range(size):
        for x in range(size):
            v = rng.randint(110, 255)
            a = rng.randint(3, 9)  # ultra-subtle frosted grain (~2%)
            img.setPixelColor(x, y, QColor(v, v, v, a))
    _NOISE_TILE = QPixmap.fromImage(img)
    return _NOISE_TILE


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


def make_bar_font(family: str, size: float = 12.5, weight: QFont.Weight = QFont.Weight.Medium) -> QFont:
    font = QFont(family)
    font.setPointSizeF(size * 72.0 / 96.0)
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
    """Polls Windows light/dark theme & accent color cleanly with Auto/Dark/Light override."""

    theme_changed = pyqtSignal(object)  # emits MacThemeTokens

    def __init__(
        self,
        accent_pref: str = "system",
        theme_mode: str = "auto",
        parent: QObject | None = None,
    ) -> None:
        super().__init__(parent)
        self._sys_is_dark = read_windows_is_dark()
        self._theme_mode = theme_mode if theme_mode in ("auto", "dark", "light") else "auto"
        self._accent_pref = accent_pref
        self._accent = read_windows_accent_color()
        self._timer = QTimer(self)
        self._timer.setInterval(1500)
        self._timer.timeout.connect(self._check)
        self._timer.start()

    @property
    def is_dark(self) -> bool:
        if self._theme_mode == "dark":
            return True
        if self._theme_mode == "light":
            return False
        return self._sys_is_dark

    @property
    def tokens(self) -> MacThemeTokens:
        base = DARK_TOKENS if self.is_dark else LIGHT_TOKENS
        return tokens_with_accent(base, self._accent_pref)

    def set_theme_mode(self, mode: str) -> None:
        if mode not in ("auto", "dark", "light"):
            mode = "auto"
        if mode != self._theme_mode:
            self._theme_mode = mode
            self.theme_changed.emit(self.tokens)

    def set_accent_pref(self, accent_pref: str) -> None:
        if accent_pref != self._accent_pref:
            self._accent_pref = accent_pref
            self.theme_changed.emit(self.tokens)

    def _check(self) -> None:
        sys_dark = read_windows_is_dark()
        acc = read_windows_accent_color()
        if sys_dark != self._sys_is_dark or acc != self._accent:
            self._sys_is_dark = sys_dark
            self._accent = acc
            self.theme_changed.emit(self.tokens)
