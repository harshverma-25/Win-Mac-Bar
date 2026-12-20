"""SF Symbols–style crisp monochrome SVG icons rendered at native DPI.

Every icon uses `currentColor` replacement so Light/Dark mode transitions are
instant and razor-sharp on 1x, 1.25x, 1.5x, 2x, and 3x displays.
"""

from __future__ import annotations

from functools import lru_cache

from PyQt6.QtCore import QByteArray, QRectF, Qt
from PyQt6.QtGui import QColor, QIcon, QPainter, QPainterPath, QPen, QPixmap
from PyQt6.QtSvg import QSvgRenderer

# All viewBoxes are tuned to match the optical weight & proportions of macOS menu bar icons.
SVG_ICONS: dict[str, str] = {
    # Exact two-stacked-toggles Control Center icon (Screenshots 1 & 3)
    "control_center": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="2.2" y="2.8" width="15.6" height="6.2" rx="3.1" stroke="CURRENT" stroke-width="1.45"/>
  <circle cx="5.4" cy="5.9" r="2.1" fill="CURRENT"/>
  <rect x="2.2" y="11" width="15.6" height="6.2" rx="3.1" stroke="CURRENT" stroke-width="1.45"/>
  <circle cx="14.6" cy="14.1" r="2.1" fill="CURRENT"/>
</svg>""",
    # Spotlight magnifying glass (Screenshots 1, 2 & 3)
    "search": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="9.1" cy="9.1" r="5.3" stroke="CURRENT" stroke-width="1.65"/>
  <path d="M13.1 13.1L16.7 16.7" stroke="CURRENT" stroke-width="1.65" stroke-linecap="round"/>
</svg>""",
    # Wi-Fi strength levels (macOS 3-arc fan)
    "wifi_3": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M2.2 7.4C4.4 5.2 7.1 4.1 10 4.1C12.9 4.1 15.6 5.2 17.8 7.4" stroke="CURRENT" stroke-width="1.75" stroke-linecap="round"/>
  <path d="M4.9 10.3C6.3 8.9 8.1 8.1 10 8.1C11.9 8.1 13.7 8.9 15.1 10.3" stroke="CURRENT" stroke-width="1.75" stroke-linecap="round"/>
  <path d="M7.6 13.2C8.3 12.5 9.1 12.1 10 12.1C10.9 12.1 11.7 12.5 12.4 13.2" stroke="CURRENT" stroke-width="1.75" stroke-linecap="round"/>
  <circle cx="10" cy="15.7" r="1.25" fill="CURRENT"/>
</svg>""",
    "wifi_2": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M2.2 7.4C4.4 5.2 7.1 4.1 10 4.1C12.9 4.1 15.6 5.2 17.8 7.4" stroke="CURRENT" stroke-opacity="0.28" stroke-width="1.75" stroke-linecap="round"/>
  <path d="M4.9 10.3C6.3 8.9 8.1 8.1 10 8.1C11.9 8.1 13.7 8.9 15.1 10.3" stroke="CURRENT" stroke-width="1.75" stroke-linecap="round"/>
  <path d="M7.6 13.2C8.3 12.5 9.1 12.1 10 12.1C10.9 12.1 11.7 12.5 12.4 13.2" stroke="CURRENT" stroke-width="1.75" stroke-linecap="round"/>
  <circle cx="10" cy="15.7" r="1.25" fill="CURRENT"/>
</svg>""",
    "wifi_1": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M2.2 7.4C4.4 5.2 7.1 4.1 10 4.1C12.9 4.1 15.6 5.2 17.8 7.4" stroke="CURRENT" stroke-opacity="0.28" stroke-width="1.75" stroke-linecap="round"/>
  <path d="M4.9 10.3C6.3 8.9 8.1 8.1 10 8.1C11.9 8.1 13.7 8.9 15.1 10.3" stroke="CURRENT" stroke-opacity="0.28" stroke-width="1.75" stroke-linecap="round"/>
  <path d="M7.6 13.2C8.3 12.5 9.1 12.1 10 12.1C10.9 12.1 11.7 12.5 12.4 13.2" stroke="CURRENT" stroke-width="1.75" stroke-linecap="round"/>
  <circle cx="10" cy="15.7" r="1.25" fill="CURRENT"/>
</svg>""",
    "wifi_off": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M2.2 7.4C4.4 5.2 7.1 4.1 10 4.1C12.9 4.1 15.6 5.2 17.8 7.4" stroke="CURRENT" stroke-opacity="0.32" stroke-width="1.75" stroke-linecap="round"/>
  <path d="M4.9 10.3C6.3 8.9 8.1 8.1 10 8.1C11.9 8.1 13.7 8.9 15.1 10.3" stroke="CURRENT" stroke-opacity="0.32" stroke-width="1.75" stroke-linecap="round"/>
  <path d="M7.6 13.2C8.3 12.5 9.1 12.1 10 12.1C10.9 12.1 11.7 12.5 12.4 13.2" stroke="CURRENT" stroke-opacity="0.32" stroke-width="1.75" stroke-linecap="round"/>
  <circle cx="10" cy="15.7" r="1.25" fill="CURRENT" fill-opacity="0.32"/>
  <path d="M3.2 3.2L16.8 16.8" stroke="CURRENT" stroke-width="1.7" stroke-linecap="round"/>
</svg>""",
    "ethernet": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="3" y="4" width="14" height="12" rx="2" stroke="CURRENT" stroke-width="1.5"/>
  <path d="M7 11H13M8.5 13.5H11.5M6.5 7V9M9 7V9M11.5 7V9M13.5 7V9" stroke="CURRENT" stroke-width="1.4" stroke-linecap="round"/>
</svg>""",
    # Volume icons
    "volume_high": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M3.5 8.2H6.4L10 4.9V15.1L6.4 11.8H3.5C3.1 11.8 2.8 11.5 2.8 11.1V8.9C2.8 8.5 3.1 8.2 3.5 8.2Z" fill="CURRENT"/>
  <path d="M12.6 7.5C13.4 8.2 13.9 9.1 13.9 10C13.9 10.9 13.4 11.8 12.6 12.5" stroke="CURRENT" stroke-width="1.55" stroke-linecap="round"/>
  <path d="M14.9 5.3C16.3 6.5 17.1 8.2 17.1 10C17.1 11.8 16.3 13.5 14.9 14.7" stroke="CURRENT" stroke-width="1.55" stroke-linecap="round"/>
</svg>""",
    "volume_mid": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M3.5 8.2H6.4L10 4.9V15.1L6.4 11.8H3.5C3.1 11.8 2.8 11.5 2.8 11.1V8.9C2.8 8.5 3.1 8.2 3.5 8.2Z" fill="CURRENT"/>
  <path d="M12.6 7.5C13.4 8.2 13.9 9.1 13.9 10C13.9 10.9 13.4 11.8 12.6 12.5" stroke="CURRENT" stroke-width="1.55" stroke-linecap="round"/>
</svg>""",
    "volume_low": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M4.2 8.2H7.1L10.7 4.9V15.1L7.1 11.8H4.2C3.8 11.8 3.5 11.5 3.5 11.1V8.9C3.5 8.5 3.8 8.2 4.2 8.2Z" fill="CURRENT"/>
</svg>""",
    # Exact slashed muted speaker (Screenshot 2)
    "volume_mute": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M4.2 8.2H7.1L10.7 4.9V15.1L7.1 11.8H4.2C3.8 11.8 3.5 11.5 3.5 11.1V8.9C3.5 8.5 3.8 8.2 4.2 8.2Z" fill="CURRENT" fill-opacity="0.78"/>
  <path d="M3.2 3.2L16.6 16.6" stroke="CURRENT" stroke-width="1.75" stroke-linecap="round"/>
</svg>""",
    # Bluetooth
    "bluetooth": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M6.2 6.5L13.8 13.3L10 16.8V3.2L13.8 6.7L6.2 13.5" stroke="CURRENT" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    # Focus / Do Not Disturb moon (Screenshot 3)
    "dnd": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M13.8 12.6C12.8 13.0 11.8 13.1 10.7 12.9C8.2 12.4 6.5 10.2 6.7 7.6C6.8 6.1 7.6 4.8 8.8 4.0C6.1 4.2 4.0 6.5 4.0 9.4C4.0 12.5 6.5 15.0 9.6 15.0C11.9 15.0 13.8 13.6 14.7 11.6C14.4 12.0 14.1 12.3 13.8 12.6Z" fill="CURRENT"/>
</svg>""",
    "dnd_outline": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M14.3 12.2C13.3 12.6 12.2 12.7 11.1 12.5C8.5 12.0 6.8 9.7 7.0 7.1C7.1 5.7 7.8 4.5 8.9 3.7C6.0 3.9 3.7 6.3 3.7 9.4C3.7 12.6 6.3 15.2 9.5 15.2C11.9 15.2 13.9 13.8 14.8 11.8L14.3 12.2Z" stroke="CURRENT" stroke-width="1.5" stroke-linejoin="round"/>
</svg>""",
    # Media circle play / pause (Screenshot 3)
    "media_play": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="10" cy="10" r="6.7" stroke="CURRENT" stroke-width="1.5"/>
  <path d="M8.6 7.2L13.2 10L8.6 12.8V7.2Z" fill="CURRENT"/>
</svg>""",
    "media_pause": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="10" cy="10" r="6.7" stroke="CURRENT" stroke-width="1.5"/>
  <rect x="7.8" y="7.1" width="1.7" height="5.8" rx="0.5" fill="CURRENT"/>
  <rect x="10.5" y="7.1" width="1.7" height="5.8" rx="0.5" fill="CURRENT"/>
</svg>""",
    "media_prev": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M15.8 6.4L10.3 10L15.8 13.6V6.4Z" fill="CURRENT"/>
  <path d="M9.6 6.4L4.1 10L9.6 13.6V6.4Z" fill="CURRENT"/>
</svg>""",
    "media_next": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M4.2 6.4L9.7 10L4.2 13.6V6.4Z" fill="CURRENT"/>
  <path d="M10.4 6.4L15.9 10L10.4 13.6V6.4Z" fill="CURRENT"/>
</svg>""",
    # User circle avatar (Screenshot 2)
    "user": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="10" cy="10" r="6.9" stroke="CURRENT" stroke-width="1.55"/>
  <circle cx="10" cy="8.1" r="2.3" fill="CURRENT"/>
  <path d="M5.6 14.5C6.6 12.7 8.1 11.9 10 11.9C11.9 11.9 13.4 12.7 14.4 14.5" stroke="CURRENT" stroke-width="1.6" stroke-linecap="round"/>
</svg>""",
    # Overflow dots (Screenshot 3)
    "overflow": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="5.2" cy="10" r="1.45" stroke="CURRENT" stroke-width="1.2"/>
  <circle cx="10" cy="10" r="1.45" stroke="CURRENT" stroke-width="1.2"/>
  <circle cx="14.8" cy="10" r="1.45" stroke="CURRENT" stroke-width="1.2"/>
</svg>""",
    # Display / Brightness sun
    "brightness": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="10" cy="10" r="3.4" fill="CURRENT"/>
  <path d="M10 3.2V4.7M10 15.3V16.8M3.2 10H4.7M15.3 10H16.8M5.2 5.2L6.3 6.3M13.7 13.7L14.8 14.8M14.8 5.2L13.7 6.3M6.3 13.7L5.2 14.8" stroke="CURRENT" stroke-width="1.5" stroke-linecap="round"/>
</svg>""",
    # Settings gear
    "settings": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="10" cy="10" r="2.7" stroke="CURRENT" stroke-width="1.5"/>
  <path d="M10 3.3L11.0 4.9C11.4 5.0 11.8 5.1 12.1 5.3L13.9 4.7L15.3 6.1L14.7 7.9C14.9 8.2 15.0 8.6 15.1 9.0L16.7 10L15.1 11.0C15.0 11.4 14.9 11.8 14.7 12.1L15.3 13.9L13.9 15.3L12.1 14.7C11.8 14.9 11.4 15.0 11.0 15.1L10 16.7L9.0 15.1C8.6 15.0 8.2 14.9 7.9 14.7L6.1 15.3L4.7 13.9L5.3 12.1C5.1 11.8 5.0 11.4 4.9 11.0L3.3 10L4.9 9.0C5.0 8.6 5.1 8.2 5.3 7.9L4.7 6.1L6.1 4.7L7.9 5.3C8.2 5.1 8.6 5.0 9.0 4.9L10 3.3Z" stroke="CURRENT" stroke-width="1.35" stroke-linejoin="round"/>
</svg>""",
    # Lock
    "lock": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="4.5" y="8.8" width="11" height="7.6" rx="1.8" stroke="CURRENT" stroke-width="1.5"/>
  <path d="M7 8.8V6.7C7 5.0 8.3 3.7 10 3.7C11.7 3.7 13 5.0 13 6.7V8.8" stroke="CURRENT" stroke-width="1.5" stroke-linecap="round"/>
</svg>""",
    # Power
    "power": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M10 3.3V9.6" stroke="CURRENT" stroke-width="1.65" stroke-linecap="round"/>
  <path d="M6.4 5.5C4.8 6.6 3.8 8.4 3.8 10.4C3.8 13.8 6.6 16.5 10 16.5C13.4 16.5 16.2 13.8 16.2 10.4C16.2 8.4 15.2 6.6 13.6 5.5" stroke="CURRENT" stroke-width="1.6" stroke-linecap="round"/>
</svg>""",
    # Chevron right / left
    "chevron_right": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M7.8 5.2L12.6 10L7.8 14.8" stroke="CURRENT" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "chevron_left": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M12.2 5.2L7.4 10L12.2 14.8" stroke="CURRENT" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    # AirPlay / Mirroring
    "airplay": """<svg viewBox="0 0 20 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M5.2 13.6H3.8C3.1 13.6 2.5 13.0 2.5 12.3V5.4C2.5 4.7 3.1 4.1 3.8 4.1H16.2C16.9 4.1 17.5 4.7 17.5 5.4V12.3C17.5 13.0 16.9 13.6 16.2 13.6H14.8" stroke="CURRENT" stroke-width="1.5" stroke-linecap="round"/>
  <path d="M10 11.4L14 16.2H6L10 11.4Z" fill="CURRENT"/>
</svg>""",
}


@lru_cache(maxsize=256)
def render_svg_pixmap(name: str, color: str, size: int = 18, dpr: float = 2.0) -> QPixmap:
    """Render an SVG icon by name at `size` logical pixels scaled by `dpr`."""
    raw = SVG_ICONS.get(name, SVG_ICONS["overflow"])
    svg_data = raw.replace("CURRENT", color).encode("utf-8")
    renderer = QSvgRenderer(QByteArray(svg_data))
    px_size = max(1, int(round(size * dpr)))
    pixmap = QPixmap(px_size, px_size)
    pixmap.fill(Qt.GlobalColor.transparent)
    painter = QPainter(pixmap)
    painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    painter.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)
    renderer.render(painter, QRectF(0, 0, px_size, px_size))
    painter.end()
    pixmap.setDevicePixelRatio(dpr)
    return pixmap


def render_svg_icon(name: str, color: str, size: int = 18, dpr: float = 2.0) -> QIcon:
    return QIcon(render_svg_pixmap(name, color, size, dpr))


def render_battery_pixmap(
    percent: int,
    color: str,
    charging: bool = False,
    low_color: str = "#FF453A",
    charging_color: str = "#30D158",
    dpr: float = 2.0,
) -> QPixmap:
    """Render an exact macOS-style battery outline, terminal cap, fill, and charging bolt."""
    w, h = 25, 14
    pw, ph = int(round(w * dpr)), int(round(h * dpr))
    pixmap = QPixmap(pw, ph)
    pixmap.fill(Qt.GlobalColor.transparent)

    p = QPainter(pixmap)
    p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    p.scale(dpr, dpr)

    base = QColor(color)
    outline = QColor(base)
    outline.setAlphaF(0.48)

    # Outer shell
    shell = QRectF(0.9, 1.4, 20.6, 11.2)
    p.setPen(QPen(outline, 1.15))
    p.setBrush(Qt.BrushStyle.NoBrush)
    p.drawRoundedRect(shell, 2.8, 2.8)

    # Terminal cap on right
    cap_color = QColor(base)
    cap_color.setAlphaF(0.45)
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(cap_color)
    p.drawRoundedRect(QRectF(22.4, 4.9, 1.9, 4.2), 0.95, 0.95)

    # Inner fill bar
    clamped = max(0, min(100, percent))
    max_fill_w = 17.0
    fill_w = max(1.6, max_fill_w * (clamped / 100.0)) if clamped > 0 else 0.0
    if fill_w > 0:
        if charging:
            fill_c = QColor(charging_color)
        elif clamped <= 15:
            fill_c = QColor(low_color)
        else:
            fill_c = QColor(base)
        p.setBrush(fill_c)
        p.drawRoundedRect(QRectF(2.7, 3.2, fill_w, 7.6), 1.45, 1.45)

    # Charging lightning bolt centered over the shell
    if charging:
        bolt = QPainterPath()
        bolt.moveTo(12.2, 2.0)
        bolt.lineTo(8.5, 7.3)
        bolt.lineTo(11.1, 7.3)
        bolt.lineTo(10.0, 12.0)
        bolt.lineTo(13.9, 6.6)
        bolt.lineTo(11.3, 6.6)
        bolt.closeSubpath()
        p.setPen(QPen(QColor("#000000" if base.lightness() > 140 else "#FFFFFF"), 0.7))
        p.setBrush(base)
        p.drawPath(bolt)

    p.end()
    pixmap.setDevicePixelRatio(dpr)
    return pixmap


def render_language_badge(code: str, fg_color: str, dpr: float = 2.0) -> QPixmap:
    """Render macOS rounded filled input source badge like `[A]` in Screenshot 2."""
    text = (code or "A").strip().upper()[:2]
    w = 18 if len(text) == 1 else 23
    h = 16
    pixmap = QPixmap(int(round(w * dpr)), int(round(h * dpr)))
    pixmap.fill(Qt.GlobalColor.transparent)

    p = QPainter(pixmap)
    p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    p.setRenderHint(QPainter.RenderHint.TextAntialiasing, True)
    p.scale(dpr, dpr)

    fg = QColor(fg_color)
    bg = QColor(fg)
    bg.setAlphaF(0.88)
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(bg)
    p.drawRoundedRect(QRectF(0.5, 0.5, w - 1, h - 1), 3.4, 3.4)

    font = p.font()
    font.setPixelSize(10)
    font.setBold(True)
    p.setFont(font)
    # Invert text color inside filled badge
    inv = QColor("#1D1D1F") if fg.lightness() > 140 else QColor("#FFFFFF")
    p.setPen(inv)
    p.drawText(QRectF(0, 0, w, h), Qt.AlignmentFlag.AlignCenter, text)

    p.end()
    pixmap.setDevicePixelRatio(dpr)
    return pixmap


@lru_cache(maxsize=32)
def render_avatar_pixmap(
    image_path: str | None,
    fallback_color: str,
    size: int = 18,
    dpr: float = 2.0,
) -> QPixmap:
    """Render Windows account picture as a razor-sharp circular avatar with hairline border."""
    if not image_path:
        return render_svg_pixmap("user", fallback_color, size, dpr)

    src = QPixmap(image_path)
    if src.isNull():
        return render_svg_pixmap("user", fallback_color, size, dpr)

    px = max(1, int(round(size * dpr)))
    # Center-crop to square before scaling
    sw, sh = src.width(), src.height()
    side = min(sw, sh)
    cx, cy = (sw - side) // 2, (sh - side) // 2
    cropped = src.copy(cx, cy, side, side).scaled(
        px,
        px,
        Qt.AspectRatioMode.KeepAspectRatioByExpanding,
        Qt.TransformationMode.SmoothTransformation,
    )

    out = QPixmap(px, px)
    out.fill(Qt.GlobalColor.transparent)

    p = QPainter(out)
    p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)

    clip = QPainterPath()
    margin = max(1.0, dpr * 0.5)
    clip.addEllipse(QRectF(margin, margin, px - margin * 2, px - margin * 2))
    p.setClipPath(clip)
    p.drawPixmap(0, 0, cropped)

    p.setClipping(False)
    ring = QColor(fallback_color)
    ring.setAlphaF(0.28)
    p.setPen(QPen(ring, max(1.0, dpr * 0.8)))
    p.setBrush(Qt.BrushStyle.NoBrush)
    p.drawEllipse(QRectF(margin, margin, px - margin * 2, px - margin * 2))

    p.end()
    out.setDevicePixelRatio(dpr)
    return out

