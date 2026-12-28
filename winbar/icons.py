"""Cupertino / SF Symbols–matched monochrome icons with strict macOS optical alignment.

Rules enforced:
- Fill vs. Stroke split matching macOS menu bar:
  * Filled: Focus (moon), Volume (speaker + arcs), Wi-Fi, Bluetooth, Overflow dots, Battery body.
  * Medium rounded stroke (stroke-width="2" on 24x24 viewBox, round caps/joins): Search, User, Media.
- Hand-crafted Control Center: top pill hollow w/ filled knob on right, bottom pill filled w/ hollow knob on left.
- Battery: monochrome 22x11 shell (rx=2.5, 1.3px stroke), monochrome fill, inverted bolt cutout when charging
  (turns red only when <= 15%).
- Uniform 20px-tall centered QPixmap canvas so EVERY glyph shares the exact same horizontal centerline.
"""

from __future__ import annotations

from functools import lru_cache

from PyQt6.QtCore import QByteArray, QRectF, Qt
from PyQt6.QtGui import QColor, QIcon, QPainter, QPainterPath, QPen, QPixmap
from PyQt6.QtSvg import QSvgRenderer

# Optical (width, height) in logical px for a 28px bar
OPTICAL_SIZES: dict[str, tuple[float, float]] = {
    "user": (14.0, 14.0),
    "media_play": (14.0, 14.0),
    "media_pause": (14.0, 14.0),
    "dnd": (14.0, 14.0),
    "dnd_outline": (14.0, 14.0),
    "search": (14.0, 14.0),
    "volume_high": (14.0, 14.0),
    "volume_mid": (14.0, 14.0),
    "volume_low": (14.0, 14.0),
    "volume_mute": (14.0, 14.0),
    "bluetooth": (14.0, 14.0),
    "wifi_3": (15.0, 13.0),
    "wifi_2": (15.0, 13.0),
    "wifi_1": (15.0, 13.0),
    "wifi_off": (15.0, 13.0),
    "control_center": (15.0, 13.0),
    "overflow": (15.0, 13.0),
    "airplay": (15.0, 13.0),
    "sun": (14.0, 14.0),
    "coffee": (14.0, 14.0),
    "camera": (14.0, 14.0),
    "clipboard": (14.0, 14.0),
    "timer": (14.0, 14.0),
    "notes": (14.0, 14.0),
    "trash": (14.0, 14.0),
    "cloud": (15.0, 13.0),
    "bolt": (14.0, 14.0),
    "activity": (15.0, 13.0),
    "clock": (14.0, 14.0),
    "app_window": (14.0, 14.0),
    "keyboard": (15.0, 13.0),
    "net_speed": (14.0, 14.0),
    "ethernet": (14.0, 14.0),
    "check": (14.0, 14.0),
    "folder": (14.0, 14.0),
    "palette": (14.0, 14.0),
    "layout_icon": (14.0, 14.0),
    "widgets_icon": (14.0, 14.0),
    "music_note": (14.0, 14.0),
}

UNIFORM_BAR_ICON_HEIGHT = 20.0

SVG_ICONS: dict[str, str] = {
    # Hand-crafted macOS Control Center (15x13 optical box):
    # Top pill: hollow outline with filled knob on RIGHT
    # Bottom pill: filled pill with hollow knob cutout on LEFT
    "control_center": """<svg viewBox="0 0 24 21" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="1.5" y="1.6" width="21" height="7.6" rx="3.8" stroke="CURRENT" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="18.5" cy="5.4" r="2.35" fill="CURRENT"/>
  <mask id="cc-cut">
    <rect x="0" y="0" width="24" height="21" fill="white"/>
    <circle cx="5.5" cy="15.6" r="2.5" fill="black"/>
  </mask>
  <rect x="1.5" y="11.8" width="21" height="7.6" rx="3.8" fill="CURRENT" mask="url(#cc-cut)"/>
</svg>""",
    # Overflow (•••): 3 dots with ~2.2px diameter and ~2px gaps inside 15x13 optical box
    "overflow": """<svg viewBox="0 0 15 13" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="3.3" cy="6.5" r="1.2" fill="CURRENT"/>
  <circle cx="7.5" cy="6.5" r="1.2" fill="CURRENT"/>
  <circle cx="11.7" cy="6.5" r="1.2" fill="CURRENT"/>
</svg>""",
    # Cupertino Search (stroke-width="2" on 24x24 viewBox, rounded caps/joins)
    "search": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="10.8" cy="10.8" r="6.6" stroke="CURRENT" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M15.8 15.8L20.5 20.5" stroke="CURRENT" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    # Cupertino Wi-Fi (FILLED crisp arcs)
    "wifi_3": """<svg viewBox="0 0 24 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M12 15.2a1.9 1.9 0 1 0 0 3.8 1.9 1.9 0 0 0 0-3.8Z" fill="CURRENT"/>
  <path d="M12 10.6c-2.2 0-4.2.9-5.7 2.3a1.25 1.25 0 1 0 1.75 1.8c1.05-1 2.45-1.6 3.95-1.6s2.9.6 3.95 1.6a1.25 1.25 0 1 0 1.75-1.8A8 8 0 0 0 12 10.6Z" fill="CURRENT"/>
  <path d="M12 6c-3.45 0-6.6 1.4-8.85 3.65a1.25 1.25 0 1 0 1.75 1.8A10 10 0 0 1 12 8.5c2.75 0 5.25 1.1 7.1 2.95a1.25 1.25 0 1 0 1.75-1.8A12.5 12.5 0 0 0 12 6Z" fill="CURRENT"/>
  <path d="M12 1.3C7.25 1.3 2.95 3.2-.1 6.3a1.25 1.25 0 0 0 1.8 1.75A14.5 14.5 0 0 1 12 3.8c4.05 0 7.7 1.65 10.3 4.25a1.25 1.25 0 0 0 1.8-1.75A17 17 0 0 0 12 1.3Z" fill="CURRENT"/>
</svg>""",
    "wifi_2": """<svg viewBox="0 0 24 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M12 15.2a1.9 1.9 0 1 0 0 3.8 1.9 1.9 0 0 0 0-3.8Z" fill="CURRENT"/>
  <path d="M12 10.6c-2.2 0-4.2.9-5.7 2.3a1.25 1.25 0 1 0 1.75 1.8c1.05-1 2.45-1.6 3.95-1.6s2.9.6 3.95 1.6a1.25 1.25 0 1 0 1.75-1.8A8 8 0 0 0 12 10.6Z" fill="CURRENT"/>
  <path d="M12 6c-3.45 0-6.6 1.4-8.85 3.65a1.25 1.25 0 1 0 1.75 1.8A10 10 0 0 1 12 8.5c2.75 0 5.25 1.1 7.1 2.95a1.25 1.25 0 1 0 1.75-1.8A12.5 12.5 0 0 0 12 6Z" fill="CURRENT"/>
  <path d="M12 1.3C7.25 1.3 2.95 3.2-.1 6.3a1.25 1.25 0 0 0 1.8 1.75A14.5 14.5 0 0 1 12 3.8c4.05 0 7.7 1.65 10.3 4.25a1.25 1.25 0 0 0 1.8-1.75A17 17 0 0 0 12 1.3Z" fill="CURRENT" fill-opacity="0.28"/>
</svg>""",
    "wifi_1": """<svg viewBox="0 0 24 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M12 15.2a1.9 1.9 0 1 0 0 3.8 1.9 1.9 0 0 0 0-3.8Z" fill="CURRENT"/>
  <path d="M12 10.6c-2.2 0-4.2.9-5.7 2.3a1.25 1.25 0 1 0 1.75 1.8c1.05-1 2.45-1.6 3.95-1.6s2.9.6 3.95 1.6a1.25 1.25 0 1 0 1.75-1.8A8 8 0 0 0 12 10.6Z" fill="CURRENT"/>
  <path d="M12 6c-3.45 0-6.6 1.4-8.85 3.65a1.25 1.25 0 1 0 1.75 1.8A10 10 0 0 1 12 8.5c2.75 0 5.25 1.1 7.1 2.95a1.25 1.25 0 1 0 1.75-1.8A12.5 12.5 0 0 0 12 6Z" fill="CURRENT" fill-opacity="0.28"/>
  <path d="M12 1.3C7.25 1.3 2.95 3.2-.1 6.3a1.25 1.25 0 0 0 1.8 1.75A14.5 14.5 0 0 1 12 3.8c4.05 0 7.7 1.65 10.3 4.25a1.25 1.25 0 0 0 1.8-1.75A17 17 0 0 0 12 1.3Z" fill="CURRENT" fill-opacity="0.28"/>
</svg>""",
    "wifi_off": """<svg viewBox="0 0 24 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M12 15.2a1.9 1.9 0 1 0 0 3.8 1.9 1.9 0 0 0 0-3.8Z" fill="CURRENT" fill-opacity="0.30"/>
  <path d="M12 10.6c-2.2 0-4.2.9-5.7 2.3a1.25 1.25 0 1 0 1.75 1.8c1.05-1 2.45-1.6 3.95-1.6s2.9.6 3.95 1.6a1.25 1.25 0 1 0 1.75-1.8A8 8 0 0 0 12 10.6Z" fill="CURRENT" fill-opacity="0.30"/>
  <path d="M12 6c-3.45 0-6.6 1.4-8.85 3.65a1.25 1.25 0 1 0 1.75 1.8A10 10 0 0 1 12 8.5c2.75 0 5.25 1.1 7.1 2.95a1.25 1.25 0 1 0 1.75-1.8A12.5 12.5 0 0 0 12 6Z" fill="CURRENT" fill-opacity="0.30"/>
  <path d="M12 1.3C7.25 1.3 2.95 3.2-.1 6.3a1.25 1.25 0 0 0 1.8 1.75A14.5 14.5 0 0 1 12 3.8c4.05 0 7.7 1.65 10.3 4.25a1.25 1.25 0 0 0 1.8-1.75A17 17 0 0 0 12 1.3Z" fill="CURRENT" fill-opacity="0.30"/>
  <path d="M3.2 2.2L20.8 18.2" stroke="CURRENT" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    # Cupertino Volume (FILLED speaker cone + crisp filled arcs)
    "volume_high": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M3.2 8.8H7.2L12.4 4.2C13.0 3.7 13.8 4.1 13.8 4.9V19.1C13.8 19.9 13.0 20.3 12.4 19.8L7.2 15.2H3.2C2.4 15.2 1.8 14.6 1.8 13.8V10.2C1.8 9.4 2.4 8.8 3.2 8.8Z" fill="CURRENT"/>
  <path d="M16.4 8.4C17.6 9.3 18.3 10.6 18.3 12C18.3 13.4 17.6 14.7 16.4 15.6" stroke="CURRENT" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M19.2 5.4C21.2 7.1 22.3 9.4 22.3 12C22.3 14.6 21.2 16.9 19.2 18.6" stroke="CURRENT" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "volume_mid": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M3.8 8.8H7.8L13.0 4.2C13.6 3.7 14.4 4.1 14.4 4.9V19.1C14.4 19.9 13.6 20.3 13.0 19.8L7.8 15.2H3.8C3.0 15.2 2.4 14.6 2.4 13.8V10.2C2.4 9.4 3.0 8.8 3.8 8.8Z" fill="CURRENT"/>
  <path d="M17.2 8.4C18.4 9.3 19.1 10.6 19.1 12C19.1 13.4 18.4 14.7 17.2 15.6" stroke="CURRENT" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "volume_low": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M5.2 8.8H9.2L14.4 4.2C15.0 3.7 15.8 4.1 15.8 4.9V19.1C15.8 19.9 15.0 20.3 14.4 19.8L9.2 15.2H5.2C4.4 15.2 3.8 14.6 3.8 13.8V10.2C3.8 9.4 4.4 8.8 5.2 8.8Z" fill="CURRENT"/>
</svg>""",
    "volume_mute": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M3.8 8.8H7.8L13.0 4.2C13.6 3.7 14.4 4.1 14.4 4.9V19.1C14.4 19.9 13.6 20.3 13.0 19.8L7.8 15.2H3.8C3.0 15.2 2.4 14.6 2.4 13.8V10.2C2.4 9.4 3.0 8.8 3.8 8.8Z" fill="CURRENT" fill-opacity="0.72"/>
  <path d="M3.5 3.5L20.5 20.5" stroke="CURRENT" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    # Cupertino Bluetooth (crisp bold glyph)
    "bluetooth": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M6.8 7.5L17.2 16.5L12 21.2V2.8L17.2 7.5L6.8 16.5" stroke="CURRENT" stroke-width="2.15" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    # Cupertino Focus / Moon (SOLID FILLED crescent moon)
    "dnd": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M18.6 15.4C17.1 16.0 15.4 16.2 13.7 15.9C9.8 15.2 7.2 11.6 7.5 7.6C7.7 5.6 8.6 3.9 10.1 2.7C6.0 3.1 2.8 6.6 2.8 11.0C2.8 15.7 6.6 19.5 11.3 19.5C15.0 19.5 18.1 17.2 19.4 13.9C19.2 14.5 18.9 15.0 18.6 15.4Z" fill="CURRENT"/>
</svg>""",
    "dnd_outline": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M18.3 14.9C16.9 15.5 15.3 15.7 13.6 15.4C9.9 14.7 7.4 11.3 7.7 7.5C7.9 5.6 8.8 4.0 10.2 2.9C6.1 3.3 3.0 6.8 3.0 11.0C3.0 15.5 6.7 19.2 11.2 19.2C14.8 19.2 17.9 17.0 19.1 13.8L18.3 14.9Z" fill="CURRENT" fill-opacity="0.88"/>
</svg>""",
    # Cupertino Media Play / Pause (rounded 2px stroke on 24x24)
    "media_play": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="12" cy="12" r="9.0" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M10.1 8.4L16.1 12L10.1 15.6V8.4Z" fill="CURRENT"/>
</svg>""",
    "media_pause": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="12" cy="12" r="9.0" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <rect x="8.8" y="8.2" width="2.3" height="7.6" rx="0.8" fill="CURRENT"/>
  <rect x="12.9" y="8.2" width="2.3" height="7.6" rx="0.8" fill="CURRENT"/>
</svg>""",
    "media_prev": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="4.0" y="5.0" width="2.6" height="14.0" rx="1.3" fill="CURRENT"/>
  <path d="M19.2 5.4C19.2 4.6 18.3 4.1 17.6 4.6L7.6 11.1C7.0 11.5 7.0 12.5 7.6 12.9L17.6 19.4C18.3 19.9 19.2 19.4 19.2 18.6V5.4Z" fill="CURRENT"/>
</svg>""",
    "media_next": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="17.4" y="5.0" width="2.6" height="14.0" rx="1.3" fill="CURRENT"/>
  <path d="M4.8 5.4C4.8 4.6 5.7 4.1 6.4 4.6L16.4 11.1C17.0 11.5 17.0 12.5 16.4 12.9L6.4 19.4C5.7 19.9 4.8 19.4 4.8 18.6V5.4Z" fill="CURRENT"/>
</svg>""",
    "transport_play": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M7.0 4.8C7.0 3.9 8.0 3.4 8.8 3.9L19.6 11.1C20.3 11.5 20.3 12.5 19.6 12.9L8.8 20.1C8.0 20.6 7.0 20.1 7.0 19.2V4.8Z" fill="CURRENT"/>
</svg>""",
    "transport_pause": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="6.2" y="4.2" width="4.4" height="15.6" rx="1.8" fill="CURRENT"/>
  <rect x="13.4" y="4.2" width="4.4" height="15.6" rx="1.8" fill="CURRENT"/>
</svg>""",
    # Cupertino User Profile (rounded 2px stroke on 24x24)
    "user": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="12" cy="12" r="9.2" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="12" cy="9.4" r="3.0" fill="CURRENT"/>
  <path d="M6.4 17.9C7.7 15.5 9.7 14.3 12 14.3C14.3 14.3 16.3 15.5 17.6 17.9" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    # Helper icons for popups & Settings
    "brightness": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="12" cy="12" r="4.4" fill="CURRENT"/>
  <path d="M12 2.8V5.0M12 19.0V21.2M2.8 12H5.0M19.0 12H21.2M5.5 5.5L7.1 7.1M16.9 16.9L18.5 18.5M18.5 5.5L16.9 7.1M7.1 16.9L5.5 18.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "settings": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="12" cy="12" r="3.2" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M12 3.2L13.3 5.2C13.8 5.3 14.3 5.5 14.8 5.8L17.0 5.0L18.8 6.8L18.0 9.0C18.3 9.5 18.5 10.0 18.6 10.5L20.6 11.8L18.6 13.1C18.5 13.6 18.3 14.1 18.0 14.6L18.8 16.8L17.0 18.6L14.8 17.8C14.3 18.1 13.8 18.3 13.3 18.4L12 20.4L10.7 18.4C10.2 18.3 9.7 18.1 9.2 17.8L7.0 18.6L5.2 16.8L6.0 14.6C5.7 14.1 5.5 13.6 5.4 13.1L3.4 11.8L5.4 10.5C5.5 10.0 5.7 9.5 6.0 9.0L5.2 6.8L7.0 5.0L9.2 5.8C9.7 5.5 10.2 5.3 10.7 5.2L12 3.2Z" stroke="CURRENT" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "lock": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="5" y="10.5" width="14" height="9.8" rx="2.4" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M8.3 10.5V7.8C8.3 5.6 9.9 4.0 12 4.0C14.1 4.0 15.7 5.6 15.7 7.8V10.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "power": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M12 3.5V11.2" stroke="CURRENT" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M7.3 6.3C5.3 7.7 4.0 10.0 4.0 12.6C4.0 17.0 7.6 20.5 12 20.5C16.4 20.5 20.0 17.0 20.0 12.6C20.0 10.0 18.7 7.7 16.7 6.3" stroke="CURRENT" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "airplay": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M6.0 16.8H4.2C3.1 16.8 2.2 15.9 2.2 14.8V6.2C2.2 5.1 3.1 4.2 4.2 4.2H19.8C20.9 4.2 21.8 5.1 21.8 6.2V14.8C21.8 15.9 20.9 16.8 19.8 16.8H18.0" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M12 13.8L17.0 20.0H7.0L12 13.8Z" fill="CURRENT"/>
</svg>""",
    "sun": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="12" cy="12" r="4.5" fill="CURRENT"/>
  <path d="M12 2.5V5.0M12 19.0V21.5M2.5 12H5.0M19.0 12H21.5M5.3 5.3L7.0 7.0M17.0 17.0L18.7 18.7M18.7 5.3L17.0 7.0M7.0 17.0L5.3 18.7" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round"/>
</svg>""",
    "coffee": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M4.5 9.0H16.5V14.5C16.5 17.5 14.0 19.8 10.5 19.8C7.0 19.8 4.5 17.5 4.5 14.5V9.0Z" fill="CURRENT"/>
  <path d="M16.5 10.2H18.2C19.6 10.2 20.6 11.2 20.6 12.6C20.6 14.0 19.6 15.0 18.2 15.0H16.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round"/>
  <path d="M8.0 4.0V6.3M12.5 4.0V6.3" stroke="CURRENT" stroke-width="1.9" stroke-linecap="round"/>
</svg>""",
    "camera": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="2.8" y="6.8" width="18.4" height="12.6" rx="2.8" stroke="CURRENT" stroke-width="2.0" stroke-linejoin="round"/>
  <path d="M8.2 6.8L9.6 4.4H14.4L15.8 6.8" stroke="CURRENT" stroke-width="2.0" stroke-linejoin="round"/>
  <circle cx="12" cy="13.1" r="3.2" fill="CURRENT"/>
</svg>""",
    "clipboard": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="5.2" y="5.5" width="13.6" height="15.2" rx="2.4" stroke="CURRENT" stroke-width="2.0" stroke-linejoin="round"/>
  <rect x="8.8" y="3.0" width="6.4" height="3.8" rx="1.2" fill="CURRENT"/>
  <path d="M8.8 11.2H15.2M8.8 15.0H13.4" stroke="CURRENT" stroke-width="1.8" stroke-linecap="round"/>
</svg>""",
    "timer": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="12" cy="13.2" r="7.6" stroke="CURRENT" stroke-width="2.0"/>
  <path d="M12 13.2V9.2M9.5 3.2H14.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round"/>
</svg>""",
    "notes": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="4.5" y="3.8" width="15.0" height="16.4" rx="2.6" stroke="CURRENT" stroke-width="2.0"/>
  <path d="M8.2 9.0H15.8M8.2 12.6H15.8M8.2 16.2H12.4" stroke="CURRENT" stroke-width="1.9" stroke-linecap="round"/>
</svg>""",
    "trash": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M4.5 6.8H19.5M9.0 6.8V4.6C9.0 4.0 9.5 3.5 10.1 3.5H13.9C14.5 3.5 15.0 4.0 15.0 4.6V6.8" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round"/>
  <path d="M6.8 6.8L7.8 18.8C7.9 19.7 8.6 20.4 9.5 20.4H14.5C15.4 20.4 16.1 19.7 16.2 18.8L17.2 6.8" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "cloud": """<svg viewBox="0 0 24 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M7.2 17.4H17.6C20.2 17.4 22.2 15.4 22.2 12.9C22.2 10.6 20.5 8.7 18.3 8.4C17.6 5.0 14.7 2.5 11.2 2.5C7.8 2.5 5.0 4.8 4.2 8.0C2.2 8.5 0.8 10.3 0.8 12.5C0.8 15.2 3.0 17.4 5.7 17.4H7.2Z" fill="CURRENT"/>
</svg>""",
    "bolt": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M13.5 2.4L5.2 13.4H11.6L10.3 21.6L18.8 10.4H12.4L13.5 2.4Z" fill="CURRENT"/>
</svg>""",
    "activity": """<svg viewBox="0 0 24 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M2.0 10.2H6.4L9.2 3.6L13.8 16.4L16.6 10.2H22.0" stroke="CURRENT" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "clock": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="12" cy="12" r="9.0" stroke="CURRENT" stroke-width="2.0"/>
  <path d="M12 6.8V12.2L15.6 14.4" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "app_window": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="3.0" y="4.5" width="18.0" height="15.0" rx="2.8" stroke="CURRENT" stroke-width="2.0"/>
  <path d="M3.0 9.0H21.0" stroke="CURRENT" stroke-width="1.8"/>
  <circle cx="6.4" cy="6.8" r="0.9" fill="CURRENT"/>
  <circle cx="9.2" cy="6.8" r="0.9" fill="CURRENT"/>
</svg>""",
    "keyboard": """<svg viewBox="0 0 24 20" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="2.0" y="3.5" width="20.0" height="13.0" rx="2.6" stroke="CURRENT" stroke-width="2.0"/>
  <path d="M6.0 7.6H8.0M11.0 7.6H13.0M16.0 7.6H18.0M6.0 10.6H8.0M11.0 10.6H13.0M16.0 10.6H18.0M7.8 13.6H16.2" stroke="CURRENT" stroke-width="1.8" stroke-linecap="round"/>
</svg>""",
    "net_speed": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M8.0 4.5V19.0M8.0 19.0L4.2 15.2M8.0 19.0L11.8 15.2" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M16.0 19.5V5.0M16.0 5.0L12.2 8.8M16.0 5.0L19.8 8.8" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "ethernet": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="3.5" y="4.5" width="17.0" height="15.0" rx="2.6" stroke="CURRENT" stroke-width="2.0"/>
  <path d="M8.0 13.5H16.0M9.8 16.2H14.2M7.8 8.2V10.6M10.6 8.2V10.6M13.4 8.2V10.6M16.2 8.2V10.6" stroke="CURRENT" stroke-width="1.8" stroke-linecap="round"/>
</svg>""",
    "palette": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M12 3.0C6.8 3.0 2.8 6.8 2.8 11.6C2.8 16.4 6.6 20.5 11.4 20.5C12.8 20.5 13.8 19.5 13.8 18.2C13.8 17.5 13.5 16.9 13.1 16.4C12.7 15.9 12.4 15.3 12.4 14.6C12.4 13.3 13.4 12.3 14.7 12.3H17.0C19.3 12.3 21.2 10.4 21.2 8.1C21.2 5.2 17.0 3.0 12 3.0Z" stroke="CURRENT" stroke-width="2.0" stroke-linejoin="round"/>
  <circle cx="7.8" cy="11.2" r="1.3" fill="CURRENT"/>
  <circle cx="10.2" cy="7.4" r="1.3" fill="CURRENT"/>
  <circle cx="14.6" cy="7.4" r="1.3" fill="CURRENT"/>
</svg>""",
    "layout_icon": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="3.0" y="4.5" width="18.0" height="5.4" rx="2.2" stroke="CURRENT" stroke-width="2.0"/>
  <rect x="3.0" y="12.5" width="7.8" height="7.0" rx="2.0" stroke="CURRENT" stroke-width="2.0"/>
  <rect x="13.2" y="12.5" width="7.8" height="7.0" rx="2.0" stroke="CURRENT" stroke-width="2.0"/>
</svg>""",
    "widgets_icon": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="3.5" y="3.5" width="7.2" height="7.2" rx="2.0" stroke="CURRENT" stroke-width="2.0"/>
  <rect x="13.3" y="3.5" width="7.2" height="7.2" rx="2.0" stroke="CURRENT" stroke-width="2.0"/>
  <rect x="3.5" y="13.3" width="7.2" height="7.2" rx="2.0" stroke="CURRENT" stroke-width="2.0"/>
  <rect x="13.3" y="13.3" width="7.2" height="7.2" rx="2.0" stroke="CURRENT" stroke-width="2.0"/>
</svg>""",
    "folder": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M3.2 7.2C3.2 5.9 4.2 4.8 5.6 4.8H9.5L11.6 7.4H18.4C19.8 7.4 20.8 8.4 20.8 9.8V16.8C20.8 18.1 19.8 19.2 18.4 19.2H5.6C4.2 19.2 3.2 18.1 3.2 16.8V7.2Z" stroke="CURRENT" stroke-width="2.0" stroke-linejoin="round"/>
</svg>""",
    "check": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M5.0 12.6L9.6 17.2L19.0 7.2" stroke="CURRENT" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "minus": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M5.5 12H18.5" stroke="CURRENT" stroke-width="2.2" stroke-linecap="round"/>
</svg>""",
    "window_min": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M5.5 16.5H18.5" stroke="CURRENT" stroke-width="2.2" stroke-linecap="round"/>
</svg>""",
    "window_max": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="5.0" y="5.0" width="14.0" height="14.0" rx="2.4" stroke="CURRENT" stroke-width="2.0"/>
</svg>""",
    "window_close": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M6.0 6.0L18.0 18.0M18.0 6.0L6.0 18.0" stroke="CURRENT" stroke-width="2.2" stroke-linecap="round"/>
</svg>""",
    "pin": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M12 14.5V20.5M7.2 4.5H16.8L15.4 10.0L18.2 13.0V14.5H5.8V13.0L8.6 10.0L7.2 4.5Z" stroke="CURRENT" stroke-width="1.9" stroke-linejoin="round" stroke-linecap="round"/>
</svg>""",
    "key_lock": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="4.0" y="4.5" width="16.0" height="15.0" rx="3.0" stroke="CURRENT" stroke-width="2.0"/>
  <path d="M12 8.2L15.6 12.2H13.4V15.8H10.6V12.2H8.4L12 8.2Z" fill="CURRENT"/>
</svg>""",
    "music_note": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M9.5 17.5V6.2L19.0 4.0V15.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <circle cx="7.0" cy="17.5" r="2.6" fill="CURRENT"/>
  <circle cx="16.5" cy="15.5" r="2.6" fill="CURRENT"/>
</svg>""",
    "chevron_left": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M14.8 5.5L8.3 12L14.8 18.5" stroke="CURRENT" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "chevron_right": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M9.2 5.5L15.7 12L9.2 18.5" stroke="CURRENT" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "sparkles": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M12 2.8L13.9 8.6L19.7 10.5L13.9 12.4L12 18.2L10.1 12.4L4.3 10.5L10.1 8.6L12 2.8Z" fill="CURRENT"/>
  <path d="M19.0 15.2L19.9 17.6L22.3 18.5L19.9 19.4L19.0 21.8L18.1 19.4L15.7 18.5L18.1 17.6L19.0 15.2Z" fill="CURRENT" fill-opacity="0.85"/>
</svg>""",
    "globe": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="12" cy="12" r="8.8" stroke="CURRENT" stroke-width="2.0"/>
  <ellipse cx="12" cy="12" rx="4.0" ry="8.8" stroke="CURRENT" stroke-width="1.8"/>
  <path d="M3.6 12H20.4" stroke="CURRENT" stroke-width="1.8"/>
</svg>""",
    "info": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <circle cx="12" cy="12" r="9.0" stroke="CURRENT" stroke-width="2.0"/>
  <circle cx="12" cy="7.8" r="1.2" fill="CURRENT"/>
  <path d="M12 11.2V16.8" stroke="CURRENT" stroke-width="2.1" stroke-linecap="round"/>
</svg>""",
    "spotify": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M6.4 9.1C10.1 7.9 14.5 8.1 18.0 10.1" stroke="CURRENT" stroke-width="2.1" stroke-linecap="round"/>
  <path d="M7.3 12.6C10.4 11.7 13.9 11.9 16.8 13.5" stroke="CURRENT" stroke-width="1.9" stroke-linecap="round"/>
  <path d="M8.3 15.9C10.8 15.2 13.5 15.4 15.7 16.6" stroke="CURRENT" stroke-width="1.7" stroke-linecap="round"/>
</svg>""",
    "screen_mirror": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <rect x="3.2" y="5.0" width="12.2" height="9.2" rx="1.8" stroke="CURRENT" stroke-width="1.9"/>
  <rect x="8.6" y="9.8" width="12.2" height="9.2" rx="1.8" stroke="CURRENT" stroke-width="1.9"/>
</svg>""",
    "kbd_brightness": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M5.5 16.0H18.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round"/>
  <path d="M12 7.5V10.0M7.2 9.5L8.9 11.2M16.8 9.5L15.1 11.2M4.8 13.2H7.0M17.0 13.2H19.2" stroke="CURRENT" stroke-width="1.9" stroke-linecap="round"/>
  <path d="M9.6 13.2C9.6 11.9 10.7 10.8 12 10.8C13.3 10.8 14.4 11.9 14.4 13.2" stroke="CURRENT" stroke-width="1.9" stroke-linecap="round"/>
</svg>""",
    "shuffle": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M16.5 4.5H20.0V8.0M16.5 19.5H20.0V16.0" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M4.0 7.0H7.2C8.4 7.0 9.4 7.6 10.1 8.5L13.9 15.5C14.6 16.4 15.6 17.0 16.8 17.0H20.0" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M4.0 17.0H7.2C8.4 17.0 9.4 16.4 10.1 15.5L10.8 14.2M13.2 9.8L13.9 8.5C14.6 7.6 15.6 7.0 16.8 7.0H20.0" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "repeat": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M17.0 3.5L20.0 6.5L17.0 9.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M4.0 11.5V9.5C4.0 7.8 5.4 6.5 7.0 6.5H19.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M7.0 20.5L4.0 17.5L7.0 14.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M20.0 12.5V14.5C20.0 16.2 18.6 17.5 17.0 17.5H4.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "repeat_one": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M17.0 3.5L20.0 6.5L17.0 9.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M4.0 11.5V9.5C4.0 7.8 5.4 6.5 7.0 6.5H19.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M7.0 20.5L4.0 17.5L7.0 14.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M20.0 12.5V14.5C20.0 16.2 18.6 17.5 17.0 17.5H4.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M11.1 10.6L12.3 9.7V14.5" stroke="CURRENT" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>
</svg>""",
    "open_external": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M14.0 4.5H19.5V10.0M19.5 4.5L11.0 13.0" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M18.0 13.5V17.8C18.0 18.9 17.1 19.8 16.0 19.8H6.2C5.1 19.8 4.2 18.9 4.2 17.8V8.0C4.2 6.9 5.1 6.0 6.2 6.0H10.5" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round"/>
</svg>""",
    "queue_list": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M4.5 7.0H19.5M4.5 12.0H15.0M4.5 17.0H12.0" stroke="CURRENT" stroke-width="2.0" stroke-linecap="round"/>
  <path d="M17.0 13.5L20.8 16.0L17.0 18.5V13.5Z" fill="CURRENT"/>
</svg>""",
    "close_x": """<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
  <path d="M6.5 6.5L17.5 17.5M17.5 6.5L6.5 17.5" stroke="CURRENT" stroke-width="2.1" stroke-linecap="round"/>
</svg>""",
}


@lru_cache(maxsize=256)
def render_svg_pixmap(name: str, color: str, size: int = 16, dpr: float = 2.0) -> QPixmap:
    """Render an SVG icon into a square pixmap (for popups & Settings)."""
    raw = SVG_ICONS.get(name, SVG_ICONS["overflow"])
    opacity = 1.0
    svg_color = color
    if color.strip().lower().startswith("rgba("):
        from winbar.theme import qcolor

        qc = qcolor(color)
        svg_color = qc.name(QColor.NameFormat.HexRgb)
        opacity = qc.alphaF()
    svg_data = raw.replace("CURRENT", svg_color).encode("utf-8")
    renderer = QSvgRenderer(QByteArray(svg_data))
    px = max(1, int(round(size * dpr)))
    pixmap = QPixmap(px, px)
    pixmap.fill(Qt.GlobalColor.transparent)
    p = QPainter(pixmap)
    p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)
    if opacity < 0.999:
        p.setOpacity(opacity)
    renderer.render(p, QRectF(0, 0, px, px))
    p.end()
    pixmap.setDevicePixelRatio(dpr)
    return pixmap


@lru_cache(maxsize=256)
def render_bar_icon_pixmap(name: str, color: str, dpr: float = 2.0) -> QPixmap:
    """Render an SVG icon at its exact optical size centered in a uniform 20px-tall canvas."""
    opt_w, opt_h = OPTICAL_SIZES.get(name, (14.0, 14.0))
    canvas_w = opt_w + 2.0
    canvas_h = UNIFORM_BAR_ICON_HEIGHT

    pw = max(1, int(round(canvas_w * dpr)))
    ph = max(1, int(round(canvas_h * dpr)))
    pixmap = QPixmap(pw, ph)
    pixmap.fill(Qt.GlobalColor.transparent)

    raw = SVG_ICONS.get(name, SVG_ICONS["overflow"])
    svg_data = raw.replace("CURRENT", color).encode("utf-8")
    renderer = QSvgRenderer(QByteArray(svg_data))

    target_w = opt_w * dpr
    target_h = opt_h * dpr
    ox = (pw - target_w) / 2.0
    oy = (ph - target_h) / 2.0

    p = QPainter(pixmap)
    p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)
    renderer.render(p, QRectF(ox, oy, target_w, target_h))
    p.end()
    pixmap.setDevicePixelRatio(dpr)
    return pixmap


def render_svg_icon(name: str, color: str, size: int = 16, dpr: float = 2.0) -> QIcon:
    return QIcon(render_svg_pixmap(name, color, size, dpr))


def render_battery_pixmap(
    percent: int,
    color: str,
    charging: bool = False,
    low_color: str = "#FF453A",
    dpr: float = 2.0,
) -> QPixmap:
    """Exact macOS monochrome battery: 22x11 outer shell (rx=2.5, 1.3px stroke), dark bolt cutout."""
    canvas_w = 26.0
    canvas_h = UNIFORM_BAR_ICON_HEIGHT
    pw, ph = int(round(canvas_w * dpr)), int(round(canvas_h * dpr))
    pixmap = QPixmap(pw, ph)
    pixmap.fill(Qt.GlobalColor.transparent)

    p = QPainter(pixmap)
    p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    p.scale(dpr, dpr)

    base = QColor(color)
    green = QColor("#30D158")
    # Center the 22x11 shell vertically inside the 20px-tall canvas
    shell_x = 1.0
    shell_y = (canvas_h - 11.0) / 2.0
    shell_w = 21.0
    shell_h = 11.0

    outline = QColor(green) if charging else QColor(base)
    outline.setAlphaF(0.65 if charging else 0.45)
    p.setPen(QPen(outline, 1.3))
    p.setBrush(Qt.BrushStyle.NoBrush)
    p.drawRoundedRect(QRectF(shell_x, shell_y, shell_w, shell_h), 2.5, 2.5)

    # Positive terminal cap
    cap = QColor(green) if charging else QColor(base)
    cap.setAlphaF(0.65 if charging else 0.45)
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(cap)
    p.drawRoundedRect(QRectF(shell_x + shell_w + 1.2, shell_y + 3.5, 1.8, 4.0), 0.9, 0.9)

    # Green fill when charging, red when critically low (<= 15%), monochrome otherwise
    clamped = max(0, min(100, percent))
    pad = 2.0
    max_fill_w = shell_w - pad * 2.0
    fill_w = max(1.8, max_fill_w * (clamped / 100.0)) if clamped > 0 else 0.0
    if fill_w > 0:
        if charging:
            fill_c = green
        elif clamped <= 15:
            fill_c = QColor(low_color)
        else:
            fill_c = QColor(base)
        p.setBrush(fill_c)
        p.drawRoundedRect(QRectF(shell_x + pad, shell_y + pad, fill_w, shell_h - pad * 2.0), 1.3, 1.3)

    # Crisp bolt cutout when charging
    if charging:
        cx = shell_x + shell_w / 2.0
        cy = shell_y + shell_h / 2.0
        bolt = QPainterPath()
        bolt.moveTo(cx + 1.2, cy - 4.4)
        bolt.lineTo(cx - 2.3, cy + 0.5)
        bolt.lineTo(cx + 0.1, cy + 0.5)
        bolt.lineTo(cx - 1.2, cy + 4.4)
        bolt.lineTo(cx + 2.3, cy - 0.5)
        bolt.lineTo(cx - 0.1, cy - 0.5)
        bolt.closeSubpath()

        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor("#FFFFFF"))
        p.drawPath(bolt)

    p.end()
    pixmap.setDevicePixelRatio(dpr)
    return pixmap


def render_language_badge(code: str, fg_color: str, dpr: float = 2.0) -> QPixmap:
    """Render macOS rounded filled input source badge centered in 20px-tall canvas."""
    text = (code or "A").strip().upper()[:2]
    bw = 16.0 if len(text) == 1 else 21.0
    bh = 14.0
    canvas_w = bw + 2.0
    canvas_h = UNIFORM_BAR_ICON_HEIGHT
    pixmap = QPixmap(int(round(canvas_w * dpr)), int(round(canvas_h * dpr)))
    pixmap.fill(Qt.GlobalColor.transparent)

    p = QPainter(pixmap)
    p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    p.setRenderHint(QPainter.RenderHint.TextAntialiasing, True)
    p.scale(dpr, dpr)

    fg = QColor(fg_color)
    bg = QColor(fg)
    bg.setAlphaF(0.90)
    ox = (canvas_w - bw) / 2.0
    oy = (canvas_h - bh) / 2.0
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(bg)
    p.drawRoundedRect(QRectF(ox, oy, bw, bh), 3.2, 3.2)

    font = p.font()
    font.setPixelSize(9)
    font.setBold(True)
    p.setFont(font)
    inv = QColor("#1D1D1F") if fg.lightness() > 140 else QColor("#FFFFFF")
    p.setPen(inv)
    p.drawText(QRectF(ox, oy, bw, bh), Qt.AlignmentFlag.AlignCenter, text)

    p.end()
    pixmap.setDevicePixelRatio(dpr)
    return pixmap


@lru_cache(maxsize=32)
def render_avatar_pixmap(
    image_path: str | None,
    fallback_color: str,
    size: int = 16,
    dpr: float = 2.0,
) -> QPixmap:
    """Render Windows account picture as a crisp circular avatar centered in a 20px canvas if <=18."""
    if not image_path:
        return render_bar_icon_pixmap("user", fallback_color, dpr) if size <= 18 else render_svg_pixmap("user", fallback_color, size, dpr)

    src = QPixmap(image_path)
    if src.isNull():
        return render_bar_icon_pixmap("user", fallback_color, dpr) if size <= 18 else render_svg_pixmap("user", fallback_color, size, dpr)

    canvas_h = int(UNIFORM_BAR_ICON_HEIGHT) if size <= 18 else size
    canvas_w = size + 2 if size <= 18 else size
    cw, ch = int(round(canvas_w * dpr)), int(round(canvas_h * dpr))
    px = max(1, int(round(size * dpr)))

    sw, sh = src.width(), src.height()
    side = min(sw, sh)
    cx, cy = (sw - side) // 2, (sh - side) // 2
    cropped = src.copy(cx, cy, side, side).scaled(
        px, px, Qt.AspectRatioMode.KeepAspectRatioByExpanding, Qt.TransformationMode.SmoothTransformation
    )

    out = QPixmap(cw, ch)
    out.fill(Qt.GlobalColor.transparent)

    ox = (cw - px) / 2.0
    oy = (ch - px) / 2.0
    p = QPainter(out)
    p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)

    clip = QPainterPath()
    clip.addEllipse(QRectF(ox, oy, px, px))
    p.setClipPath(clip)
    p.drawPixmap(int(round(ox)), int(round(oy)), cropped)

    p.setClipping(False)
    ring = QColor(fallback_color)
    ring.setAlphaF(0.28)
    p.setPen(QPen(ring, max(1.0, dpr * 0.75)))
    p.setBrush(Qt.BrushStyle.NoBrush)
    p.drawEllipse(QRectF(ox + 0.5, oy + 0.5, px - 1.0, px - 1.0))

    p.end()
    out.setDevicePixelRatio(dpr)
    return out


def render_album_art_pixmap(
    raw_bytes: bytes | None,
    fallback_color: str,
    size: int = 48,
    radius: int = 9,
    dpr: float = 2.0,
) -> QPixmap:
    """Decode raw SMTC album-art bytes directly via QImage.fromData (no Pillow) into a rounded QPixmap."""
    px = max(1, int(round(size * dpr)))
    out = QPixmap(px, px)
    out.fill(Qt.GlobalColor.transparent)

    p = QPainter(out)
    p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)

    clip = QPainterPath()
    clip.addRoundedRect(QRectF(0, 0, px, px), radius * dpr, radius * dpr)

    decoded = False
    if raw_bytes:
        from PyQt6.QtGui import QImage

        img = QImage.fromData(QByteArray(raw_bytes))
        if not img.isNull():
            sw, sh = img.width(), img.height()
            side = min(sw, sh)
            cx, cy = (sw - side) // 2, (sh - side) // 2
            scaled = img.copy(cx, cy, side, side).scaled(
                px,
                px,
                Qt.AspectRatioMode.KeepAspectRatioByExpanding,
                Qt.TransformationMode.SmoothTransformation,
            )
            p.setClipPath(clip)
            p.drawImage(0, 0, scaled)
            decoded = True

    if not decoded:
        bg = QColor(fallback_color)
        bg.setAlphaF(0.12)
        p.fillPath(clip, bg)
        note_sz = int(size * 0.46)
        note = render_svg_pixmap("music_note", fallback_color, note_sz, dpr)
        target = note_sz * dpr
        p.drawPixmap(QRectF((px - target) / 2.0, (px - target) / 2.0, target, target), note, QRectF(0, 0, note.width(), note.height()))

    p.setClipping(False)
    ring = QColor(fallback_color)
    ring.setAlphaF(0.18)
    p.setPen(QPen(ring, max(1.0, dpr * 0.6)))
    p.setBrush(Qt.BrushStyle.NoBrush)
    p.drawRoundedRect(QRectF(0.5, 0.5, px - 1.0, px - 1.0), radius * dpr, radius * dpr)

    p.end()
    out.setDevicePixelRatio(dpr)
    return out


def app_logo_icon(fallback_color: str = "#FFFFFF", size: int = 24) -> QIcon:
    """Return the official WinBar app logo QIcon from assets/winbar.svg (or .png)."""
    import sys
    from pathlib import Path

    candidates = [
        Path(__file__).resolve().parent.parent / "assets" / "winbar.svg",
        Path(__file__).resolve().parent.parent / "assets" / "winbar.png",
    ]
    meipass = getattr(sys, "_MEIPASS", None)
    if meipass:
        candidates.extend([
            Path(meipass) / "assets" / "winbar.svg",
            Path(meipass) / "assets" / "winbar.png",
        ])
    for p in candidates:
        if p.exists():
            icon = QIcon(str(p))
            if not icon.isNull():
                return icon
    return render_svg_icon("control_center", fallback_color, size)

