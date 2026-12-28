"""Dynamic Liquid Glass theme engine with curated presets, accent gradients & media tinting."""

from __future__ import annotations

import random
import winreg
from dataclasses import dataclass, replace

from PyQt6.QtCore import QByteArray, QObject, QTimer, Qt, pyqtSignal
from PyQt6.QtGui import QColor, QFont, QFontDatabase, QImage, QPixmap

PERSONALIZE_KEY = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
DWM_KEY = r"Software\Microsoft\Windows\DWM"

# Unified Windows 11 Fluent 2 corner-radius & spacing scale used across the whole app
RADIUS_SHELL = 16
RADIUS_BAR = 8
RADIUS_POPUP = RADIUS_SHELL
RADIUS_CARD = 8
RADIUS_TILE = 8
RADIUS_CONTROL = 6
RADIUS_BUTTON = RADIUS_CONTROL
RADIUS_PILL = 6

POPUP_PADDING = 12
POPUP_GAP = 8
ROW_HEIGHT = 36
ICON_SIZE_LIST = 16
ICON_SIZE_BAR = 14

SPACE_XS = 4
SPACE_SM = 8
SPACE_MD = 12
SPACE_LG = 16

FONT_CAPTION = 11
FONT_SMALL = 11
FONT_BODY = 12
FONT_SUBHEAD = 13
FONT_TITLE = 14
FONT_HEADING = 18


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
    # Dynamic Liquid Glass extensions (all defaulted for full backwards compatibility)
    preset_id: str = "adaptive_glass"
    preset_name: str = "Adaptive Glass"
    accent_secondary: str = "#5AC8FA"
    popup_bg_rgb: tuple[int, int, int] = (28, 28, 36)
    popup_alpha: float = 0.86
    card_bg_rgb: tuple[int, int, int] = (255, 255, 255)
    card_alpha: float = 0.08
    specular_top: str = "rgba(255, 255, 255, 0.22)"
    ambient_glow: str = "#0A84FF"
    window_bg: str = "#14141A"
    sidebar_bg: str = "#191920"
    card_bg_hex: str = "#22222B"
    shadow_alpha: int = 24
    # Phase 1 & 2 shared glass material, border, focus & disabled tokens
    popup_blur_alpha: float = 0.54
    popup_surface_alpha_blur: float = 0.72
    surface_card: str = "rgba(255, 255, 255, 0.065)"
    surface_card_elevated: str = "rgba(255, 255, 255, 0.095)"
    border_subtle: str = "rgba(255, 255, 255, 0.08)"
    border_strong: str = "rgba(255, 255, 255, 0.16)"
    focus_ring: str = "#0A84FF"
    text_disabled: str = "rgba(235, 235, 245, 0.34)"


DARK_TOKENS = MacThemeTokens(
    is_dark=True,
    bar_bg_rgb=(10, 12, 20),
    bar_border="rgba(255, 255, 255, 0.06)",
    fg="#FFFFFF",
    fg_muted="rgba(255, 255, 255, 0.62)",
    pill_hover="rgba(255, 255, 255, 0.09)",
    pill_active="rgba(255, 255, 255, 0.15)",
    popup_bg="rgba(10, 12, 20, 0.92)",
    popup_border="rgba(255, 255, 255, 0.06)",
    tile_bg="rgba(255, 255, 255, 0.065)",
    tile_bg_hover="rgba(255, 255, 255, 0.115)",
    tile_active_bg="#0A84FF",
    tile_active_fg="#FFFFFF",
    accent_blue="#0A84FF",
    accent_green="#30D158",
    accent_purple="#5E5CE6",
    accent_red="#FF453A",
    divider="rgba(255, 255, 255, 0.07)",
    slider_track="rgba(255, 255, 255, 0.16)",
    slider_fill="#FFFFFF",
    preset_id="adaptive_glass",
    preset_name="Windows Glass",
    accent_secondary="#0A84FF",
    popup_bg_rgb=(10, 12, 20),
    popup_alpha=0.92,
    card_bg_rgb=(255, 255, 255),
    card_alpha=0.05,
    specular_top="rgba(255, 255, 255, 0.07)",
    ambient_glow="",
    window_bg="#0D0F17",
    sidebar_bg="#11131D",
    card_bg_hex="#181B26",
    shadow_alpha=24,
    popup_blur_alpha=0.38,
    popup_surface_alpha_blur=0.10,
    surface_card="rgba(255, 255, 255, 0.055)",
    surface_card_elevated="rgba(255, 255, 255, 0.085)",
    border_subtle="rgba(255, 255, 255, 0.04)",
    border_strong="rgba(255, 255, 255, 0.08)",
    focus_ring="#0A84FF",
    text_disabled="rgba(255, 255, 255, 0.36)",
)

LIGHT_TOKENS = MacThemeTokens(
    is_dark=False,
    bar_bg_rgb=(243, 243, 243),
    bar_border="rgba(0, 0, 0, 0.08)",
    fg="#1B1B1B",
    fg_muted="rgba(27, 27, 27, 0.62)",
    pill_hover="rgba(0, 0, 0, 0.05)",
    pill_active="rgba(0, 0, 0, 0.09)",
    popup_bg="rgba(243, 243, 243, 0.94)",
    popup_border="rgba(0, 0, 0, 0.10)",
    tile_bg="rgba(0, 0, 0, 0.04)",
    tile_bg_hover="rgba(0, 0, 0, 0.075)",
    tile_active_bg="#0067C0",
    tile_active_fg="#FFFFFF",
    accent_blue="#0067C0",
    accent_green="#107C10",
    accent_purple="#5856D6",
    accent_red="#C42B1C",
    divider="rgba(0, 0, 0, 0.08)",
    slider_track="rgba(0, 0, 0, 0.14)",
    slider_fill="#FFFFFF",
    preset_id="adaptive_glass",
    preset_name="Windows Glass",
    accent_secondary="#0067C0",
    popup_bg_rgb=(243, 243, 243),
    popup_alpha=0.95,
    card_bg_rgb=(255, 255, 255),
    card_alpha=0.72,
    specular_top="rgba(255, 255, 255, 0.85)",
    ambient_glow="",
    window_bg="#F3F3F3",
    sidebar_bg="#EDEDED",
    card_bg_hex="#FFFFFF",
    shadow_alpha=14,
    popup_blur_alpha=0.60,
    popup_surface_alpha_blur=0.72,
    surface_card="rgba(255, 255, 255, 0.70)",
    surface_card_elevated="rgba(255, 255, 255, 0.86)",
    border_subtle="rgba(0, 0, 0, 0.07)",
    border_strong="rgba(0, 0, 0, 0.12)",
    focus_ring="#0067C0",
    text_disabled="rgba(27, 27, 27, 0.36)",
)


# Curated Dynamic Liquid Glass Presets Gallery
THEME_PRESETS: dict[str, dict[str, object]] = {
    "adaptive_glass": {
        "name": "Adaptive Glass",
        "desc": "Syncs with Windows theme & accent",
        "is_dark": None,  # follows system / theme_mode
        "bar_bg_rgb": None,
        "accent": None,
        "accent_secondary": None,
        "ambient_glow": None,
        "preview": ("#1C1C24", "#0A84FF", "#5AC8FA"),
    },
    "liquid_obsidian": {
        "name": "Liquid Obsidian",
        "desc": "Deep charcoal glass & ice rim",
        "is_dark": True,
        "bar_bg_rgb": (14, 16, 22),
        "popup_bg_rgb": (16, 18, 25),
        "popup_alpha": 0.90,
        "accent": "#64D2FF",
        "accent_secondary": "#0A84FF",
        "ambient_glow": "#38BDF8",
        "window_bg": "#0C0E13",
        "sidebar_bg": "#11141B",
        "card_bg_hex": "#181C26",
        "preview": ("#0E1016", "#64D2FF", "#0A84FF"),
    },
    "aurora_frost": {
        "name": "Aurora Frost",
        "desc": "Translucent slate, cyan to violet",
        "is_dark": True,
        "bar_bg_rgb": (18, 24, 38),
        "popup_bg_rgb": (20, 26, 42),
        "popup_alpha": 0.86,
        "accent": "#22D3EE",
        "accent_secondary": "#A855F7",
        "ambient_glow": "#7C3AED",
        "window_bg": "#0F1523",
        "sidebar_bg": "#141B2D",
        "card_bg_hex": "#1C253B",
        "preview": ("#121826", "#22D3EE", "#A855F7"),
    },
    "midnight_indigo": {
        "name": "Midnight Indigo",
        "desc": "Velvet indigo & electric blue",
        "is_dark": True,
        "bar_bg_rgb": (20, 18, 42),
        "popup_bg_rgb": (24, 21, 48),
        "popup_alpha": 0.88,
        "accent": "#6366F1",
        "accent_secondary": "#38BDF8",
        "ambient_glow": "#6366F1",
        "window_bg": "#100E21",
        "sidebar_bg": "#16132C",
        "card_bg_hex": "#1E1A3B",
        "preview": ("#14122A", "#6366F1", "#38BDF8"),
    },
    "warm_graphite": {
        "name": "Warm Graphite",
        "desc": "Studio dark with amber warmth",
        "is_dark": True,
        "bar_bg_rgb": (28, 24, 22),
        "popup_bg_rgb": (32, 27, 24),
        "popup_alpha": 0.88,
        "accent": "#FF9F0A",
        "accent_secondary": "#FF6B35",
        "ambient_glow": "#FF9F0A",
        "window_bg": "#151211",
        "sidebar_bg": "#1C1816",
        "card_bg_hex": "#26201D",
        "preview": ("#1C1816", "#FF9F0A", "#FF6B35"),
    },
    "daylight_pearl": {
        "name": "Daylight Pearl",
        "desc": "Crisp alabaster frosted glass",
        "is_dark": False,
        "bar_bg_rgb": (246, 247, 252),
        "popup_bg_rgb": (248, 249, 254),
        "popup_alpha": 0.90,
        "accent": "#007AFF",
        "accent_secondary": "#5E5CE6",
        "ambient_glow": "#60A5FA",
        "window_bg": "#EEF1F7",
        "sidebar_bg": "#E4E8F2",
        "card_bg_hex": "#FFFFFF",
        "preview": ("#EFF2F8", "#007AFF", "#5E5CE6"),
    },
    "sakura_glass": {
        "name": "Sakura Glass",
        "desc": "Soft blush rose translucent tint",
        "is_dark": True,
        "bar_bg_rgb": (36, 22, 32),
        "popup_bg_rgb": (40, 24, 36),
        "popup_alpha": 0.87,
        "accent": "#FF5C8D",
        "accent_secondary": "#C084FC",
        "ambient_glow": "#EC4899",
        "window_bg": "#1A1017",
        "sidebar_bg": "#23151F",
        "card_bg_hex": "#2E1C29",
        "preview": ("#241620", "#FF5C8D", "#C084FC"),
    },
}

PRESET_ORDER = tuple(THEME_PRESETS.keys())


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


def derive_secondary_accent(primary_hex: str) -> str:
    """Generate a harmonious analogous secondary gradient stop from any hex accent."""
    c = QColor(primary_hex)
    if not c.isValid():
        return "#5AC8FA"
    h, s, l, _ = c.getHslF()
    if h < 0:
        h = 0.58
    h2 = (h + 0.085) % 1.0
    s2 = max(0.35, min(0.95, s * 1.02))
    l2 = max(0.42, min(0.72, l + 0.08))
    return QColor.fromHslF(h2, s2, l2).name()


def qcolor(spec: str) -> QColor:
    """Parse '#RRGGBB' OR CSS 'rgba(r, g, b, a)' cleanly into a QColor (never defaults to black)."""
    s = (spec or "").strip()
    if s.startswith("rgba(") and s.endswith(")"):
        parts = [p.strip() for p in s[5:-1].split(",")]
        if len(parts) == 4:
            try:
                r, g, b = int(float(parts[0])), int(float(parts[1])), int(float(parts[2]))
                a = float(parts[3])
                if a <= 1.0:
                    a *= 255.0
                return QColor(max(0, min(255, r)), max(0, min(255, g)), max(0, min(255, b)), max(0, min(255, int(round(a)))))
            except Exception:
                pass
    c = QColor(s)
    return c if c.isValid() else QColor("#F5F5F7")


def blend_colors(c1: QColor, c2: QColor, t: float) -> QColor:
    """Linearly interpolate between two QColors."""
    t = max(0.0, min(1.0, t))
    return QColor(
        int(round(c1.red() + (c2.red() - c1.red()) * t)),
        int(round(c1.green() + (c2.green() - c1.green()) * t)),
        int(round(c1.blue() + (c2.blue() - c1.blue()) * t)),
        int(round(c1.alpha() + (c2.alpha() - c1.alpha()) * t)),
    )


def extract_dominant_color(raw_bytes: bytes | None) -> str | None:
    """Fast native QImage color sampling (24x24, zero Pillow) for album-art reactive tint."""
    if not raw_bytes:
        return None
    try:
        img = QImage.fromData(QByteArray(raw_bytes))
        if img.isNull():
            return None
        small = img.scaled(24, 24, Qt.AspectRatioMode.IgnoreAspectRatio, Qt.TransformationMode.FastTransformation)
        best_r = best_g = best_b = 0.0
        best_w = 0.0
        for y in range(small.height()):
            for x in range(small.width()):
                c = small.pixelColor(x, y)
                if c.alpha() < 128:
                    continue
                _, s, l, _ = c.getHslF()
                if l < 0.14 or l > 0.88:
                    continue
                # Favor vibrant, readable mid-tone album colors
                w = (s ** 1.6) * (1.0 - abs(l - 0.52))
                if w > 0.02:
                    best_r += c.red() * w
                    best_g += c.green() * w
                    best_b += c.blue() * w
                    best_w += w
        if best_w <= 0.05:
            return None
        out = QColor(int(best_r / best_w), int(best_g / best_w), int(best_b / best_w))
        h, s, l, _ = out.getHslF()
        # Keep legible & tasteful
        return QColor.fromHslF(max(0.0, h), max(0.45, min(0.88, s)), max(0.46, min(0.64, l))).name()
    except Exception:
        return None


_WALLPAPER_CACHE: tuple[str, int, tuple[int, int, int] | None] = ("", 0, None)


def read_windows_wallpaper_rgb() -> tuple[int, int, int] | None:
    """Sample average RGB from the active Windows wallpaper (cached by path + mtime)."""
    global _WALLPAPER_CACHE
    try:
        from pathlib import Path

        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Control Panel\Desktop") as key:
            wp_path, _ = winreg.QueryValueEx(key, "WallPaper")
        wp_str = str(wp_path or "").strip()
        if not wp_str:
            return None
        p = Path(wp_str)
        if not p.exists():
            return None
        mtime = p.stat().st_mtime_ns
        if _WALLPAPER_CACHE[0] == wp_str and _WALLPAPER_CACHE[1] == mtime:
            return _WALLPAPER_CACHE[2]
        img = QImage(wp_str)
        if img.isNull():
            _WALLPAPER_CACHE = (wp_str, mtime, None)
            return None
        small = img.scaled(24, 24, Qt.AspectRatioMode.IgnoreAspectRatio, Qt.TransformationMode.FastTransformation)
        rs = gs = bs = n = 0
        for y in range(small.height()):
            for x in range(small.width()):
                c = small.pixelColor(x, y)
                rs += c.red()
                gs += c.green()
                bs += c.blue()
                n += 1
        rgb = (rs // n, gs // n, bs // n) if n > 0 else None
        _WALLPAPER_CACHE = (wp_str, mtime, rgb)
        return rgb
    except Exception:
        return None


def _blend_rgb(base: tuple[int, int, int], tint: tuple[int, int, int], weight: float) -> tuple[int, int, int]:
    w = max(0.0, min(1.0, weight))
    return (
        int(round(base[0] * (1.0 - w) + tint[0] * w)),
        int(round(base[1] * (1.0 - w) + tint[1] * w)),
        int(round(base[2] * (1.0 - w) + tint[2] * w)),
    )


def tokens_with_accent(tokens: MacThemeTokens, accent_pref: str = "system") -> MacThemeTokens:
    """Apply either the Windows DWM accent color or a manual hex override."""
    chosen: str | None = None
    if accent_pref and accent_pref != "system" and accent_pref.startswith("#") and len(accent_pref) == 7:
        chosen = accent_pref
    elif tokens.preset_id == "adaptive_glass":
        chosen = read_windows_accent_color()
    if not chosen:
        return tokens
    sec = chosen if tokens.preset_id == "adaptive_glass" else derive_secondary_accent(chosen)
    glow = "" if tokens.preset_id == "adaptive_glass" else chosen
    return replace(
        tokens,
        accent_blue=chosen,
        tile_active_bg=chosen,
        accent_secondary=sec,
        ambient_glow=glow,
        focus_ring=chosen,
    )


def tokens_with_media_tint(tokens: MacThemeTokens, media_hex: str | None) -> MacThemeTokens:
    """Subtly shift ambient glow & accent gradient stop toward the playing track's cover art."""
    if not media_hex:
        return tokens
    mc = QColor(media_hex)
    if not mc.isValid():
        return tokens
    sec = derive_secondary_accent(media_hex)
    return replace(tokens, ambient_glow=mc.name(), accent_secondary=sec)


def build_tokens(preset_id: str = "adaptive_glass", theme_mode: str = "auto", accent_pref: str = "system") -> MacThemeTokens:
    """Resolve full DesignTokens from preset + theme_mode + accent override."""
    if preset_id not in THEME_PRESETS:
        preset_id = "adaptive_glass"
    spec = THEME_PRESETS[preset_id]
    sys_dark = read_windows_is_dark()

    preset_is_dark = spec["is_dark"]
    if preset_id == "adaptive_glass" or preset_is_dark is None:
        is_dark = True if theme_mode == "dark" else (False if theme_mode == "light" else sys_dark)
    else:
        if theme_mode == "dark":
            is_dark = True
        elif theme_mode == "light":
            is_dark = False
        else:
            is_dark = bool(preset_is_dark)

    base = DARK_TOKENS if is_dark else LIGHT_TOKENS
    tokens = replace(base, preset_id=preset_id, preset_name=str(spec["name"]))

    if preset_id == "adaptive_glass":
        wp_rgb = read_windows_wallpaper_rgb()
        if wp_rgb is not None:
            # Subtle deep-obsidian wallpaper tint shared across Bar, Popups & Settings
            w = 0.22 if is_dark else 0.10
            tinted = _blend_rgb(tokens.bar_bg_rgb, wp_rgb, w)
            r, g, b = tinted
            tokens = replace(
                tokens,
                bar_bg_rgb=tinted,
                popup_bg_rgb=tinted,
                popup_bg=f"rgba({r}, {g}, {b}, {tokens.popup_alpha:.2f})",
                window_bg=f"#{r:02X}{g:02X}{b:02X}",
                sidebar_bg=f"#{max(0, r - 6):02X}{max(0, g - 6):02X}{max(0, b - 6):02X}",
            )
    else:
        if is_dark == bool(preset_is_dark):
            if spec.get("bar_bg_rgb"):
                tokens = replace(tokens, bar_bg_rgb=spec["bar_bg_rgb"])  # type: ignore[arg-type]
            if spec.get("popup_bg_rgb"):
                tokens = replace(tokens, popup_bg_rgb=spec["popup_bg_rgb"])  # type: ignore[arg-type]
            if spec.get("popup_alpha"):
                tokens = replace(tokens, popup_alpha=float(spec["popup_alpha"]))  # type: ignore[arg-type]
            if spec.get("window_bg"):
                tokens = replace(tokens, window_bg=str(spec["window_bg"]))
            if spec.get("sidebar_bg"):
                tokens = replace(tokens, sidebar_bg=str(spec["sidebar_bg"]))
            if spec.get("card_bg_hex"):
                tokens = replace(tokens, card_bg_hex=str(spec["card_bg_hex"]))
        if spec.get("accent"):
            acc = str(spec["accent"])
            sec = str(spec.get("accent_secondary") or derive_secondary_accent(acc))
            glow = str(spec.get("ambient_glow") or acc)
            tokens = replace(tokens, accent_blue=acc, tile_active_bg=acc, accent_secondary=sec, ambient_glow=glow)

    return tokens_with_accent(tokens, accent_pref)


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
            a = rng.randint(3, 8)
            img.setPixelColor(x, y, QColor(v, v, v, a))
    tile = QPixmap.fromImage(img)
    _NOISE_TILE = tile
    return tile


def resolve_ui_font_family(preferred: str = "Segoe UI Variable Text") -> str:
    """Prefer native Windows 11 Segoe UI Variable, then Inter, then SF Pro Text."""
    families = set(QFontDatabase.families())
    candidates = [
        preferred,
        "Segoe UI Variable Text",
        "Segoe UI Variable Display",
        "Segoe UI",
        "Inter",
        "SF Pro Text",
        "SF Pro Display",
    ]
    for name in candidates:
        if name in families:
            return name
    return QFont().defaultFamily()


def make_bar_font(family: str, size: float = 12.0, weight: QFont.Weight = QFont.Weight.Medium) -> QFont:
    font = QFont(family)
    px = max(11.0, float(round(size)))
    font.setPointSizeF(px * 72.0 / 96.0)
    font.setWeight(weight)
    font.setHintingPreference(QFont.HintingPreference.PreferDefaultHinting)
    font.setStyleStrategy(QFont.StyleStrategy.PreferAntialias)
    return font


def make_ui_font(family: str | None, px: float = FONT_BODY, weight: QFont.Weight = QFont.Weight.Normal) -> QFont:
    font = QFont(family) if family else QFont()
    font.setPixelSize(max(11, int(round(px))))
    font.setWeight(weight)
    font.setHintingPreference(QFont.HintingPreference.PreferDefaultHinting)
    font.setStyleStrategy(QFont.StyleStrategy.PreferAntialias)
    return font


def acrylic_tint_alpha(opacity: float, blur_strength: int, is_dark: bool = True) -> float:
    """Single WCA Acrylic tint formula shared by Bar, Islands, Popups & Spotlight."""
    if blur_strength <= 0:
        return 0.0
    op = max(0.0, min(1.0, float(opacity)))
    b_scale = max(0.0, min(1.0, float(blur_strength) / 100.0))
    if is_dark:
        base = max(0.28, min(0.62, op * 0.42 + 0.24))
    else:
        base = max(0.30, min(0.68, op * 0.46 + 0.24))
    return base * b_scale


def glass_scrim_alpha(opacity: float, blur_strength: int, is_dark: bool = True) -> float:
    """Single painted overlay alpha kept minimal when blur is active so WCA Acrylic shines through."""
    op = max(0.0, min(1.0, float(opacity)))
    if blur_strength <= 0:
        return max(0.84, min(0.96, op + 0.28))
    if is_dark:
        return max(0.04, min(0.24, 0.04 + op * 0.18))
    return max(0.14, min(0.40, 0.12 + op * 0.26))


def bar_rgba_css(tokens: MacThemeTokens, opacity: float) -> str:
    r, g, b = tokens.bar_bg_rgb
    return f"rgba({r}, {g}, {b}, {opacity:.2f})"


def bar_qcolor(tokens: MacThemeTokens, opacity: float) -> QColor:
    r, g, b = tokens.bar_bg_rgb
    c = QColor(r, g, b)
    c.setAlphaF(max(0.0, min(1.0, opacity)))
    return c


class ThemeWatcher(QObject):
    """Watches Windows light/dark theme, accent color & active Liquid Glass preset."""

    theme_changed = pyqtSignal(object)  # emits MacThemeTokens

    def __init__(
        self,
        accent_pref: str = "system",
        theme_mode: str = "auto",
        preset_id: str = "adaptive_glass",
        parent: QObject | None = None,
    ) -> None:
        super().__init__(parent)
        self._sys_is_dark = read_windows_is_dark()
        self._theme_mode = theme_mode if theme_mode in ("auto", "dark", "light") else "auto"
        self._preset_id = preset_id if preset_id in THEME_PRESETS else "adaptive_glass"
        self._accent_pref = accent_pref
        self._accent = read_windows_accent_color()
        self._wp_rgb = read_windows_wallpaper_rgb()
        self._timer = QTimer(self)
        self._timer.setInterval(1500)
        self._timer.timeout.connect(self._check)
        self._timer.start()

    @property
    def is_dark(self) -> bool:
        return self.tokens.is_dark

    @property
    def preset_id(self) -> str:
        return self._preset_id

    @property
    def tokens(self) -> MacThemeTokens:
        return build_tokens(self._preset_id, self._theme_mode, self._accent_pref)

    def set_preset(self, preset_id: str) -> None:
        if preset_id not in THEME_PRESETS:
            preset_id = "adaptive_glass"
        if preset_id != self._preset_id:
            self._preset_id = preset_id
            self.theme_changed.emit(self.tokens)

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
        wp = read_windows_wallpaper_rgb()
        if sys_dark != self._sys_is_dark or acc != self._accent or wp != self._wp_rgb:
            self._sys_is_dark = sys_dark
            self._accent = acc
            self._wp_rgb = wp
            self.theme_changed.emit(self.tokens)
