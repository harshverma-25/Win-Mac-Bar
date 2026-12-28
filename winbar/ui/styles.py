"""Single source of truth for WinBar Fluent 2 glass styles (zero hardcoded hex colors)."""

from __future__ import annotations

from PyQt6.QtGui import QFont
from PyQt6.QtWidgets import QHBoxLayout, QLabel, QWidget

from winbar.theme import (
    FONT_BODY,
    FONT_CAPTION,
    FONT_TITLE,
    MacThemeTokens,
    RADIUS_CARD,
    RADIUS_CONTROL,
    ROW_HEIGHT,
    make_ui_font,
)


def text_label(
    text: str,
    tokens: MacThemeTokens,
    size: int = FONT_BODY,
    bold: bool = False,
    muted: bool = False,
    disabled: bool = False,
) -> QLabel:
    lbl = QLabel(text)
    lbl.setFont(make_ui_font(None, size, QFont.Weight.DemiBold if bold else QFont.Weight.Normal))
    color = tokens.text_disabled if disabled else (tokens.fg_muted if muted else tokens.fg)
    lbl.setStyleSheet(f"color: {color}; background: transparent;")
    return lbl


def section_label(text: str, tokens: MacThemeTokens) -> QLabel:
    lbl = text_label(text.upper(), tokens, size=FONT_CAPTION, bold=True, muted=True)
    return lbl


def divider_style(tokens: MacThemeTokens) -> str:
    return f"background: {tokens.divider}; border: none;"


def card_style(tokens: MacThemeTokens, elevated: bool = False, radius: int = RADIUS_CARD) -> str:
    bg = tokens.surface_card_elevated if elevated else tokens.surface_card
    border = tokens.border_strong if elevated else tokens.border_subtle
    return f"background: {bg}; border: 1px solid {border}; border-radius: {radius}px;"


def row_button_style(
    tokens: MacThemeTokens,
    active: bool = False,
    danger: bool = False,
    radius: int = RADIUS_CONTROL,
) -> str:
    fg = tokens.tile_active_fg if active else (tokens.accent_red if danger else tokens.fg)
    bg = tokens.tile_active_bg if active else "transparent"
    hover = tokens.tile_active_bg if active else tokens.pill_hover
    pressed = tokens.tile_active_bg if active else tokens.pill_active
    return (
        f"QPushButton {{ background: {bg}; color: {fg}; border: none; border-radius: {radius}px;"
        f" padding: 6px 10px; min-height: {ROW_HEIGHT - 12}px; text-align: left; font-size: {FONT_BODY}px; }}"
        f"QPushButton:hover {{ background: {hover}; }}"
        f"QPushButton:pressed {{ background: {pressed}; }}"
        f"QPushButton:focus {{ border: 2px solid {tokens.focus_ring}; }}"
        f"QPushButton:disabled {{ color: {tokens.text_disabled}; }}"
    )


def icon_button_style(tokens: MacThemeTokens, radius: int = RADIUS_CONTROL, filled: bool = False) -> str:
    bg = tokens.tile_bg if filled else "transparent"
    return (
        f"QPushButton {{ background: {bg}; color: {tokens.fg}; border: none; border-radius: {radius}px; }}"
        f"QPushButton:hover {{ background: {tokens.pill_hover}; }}"
        f"QPushButton:pressed {{ background: {tokens.pill_active}; }}"
        f"QPushButton:focus {{ border: 2px solid {tokens.focus_ring}; }}"
        f"QPushButton:disabled {{ color: {tokens.text_disabled}; }}"
    )


def chip_style(tokens: MacThemeTokens, accent: bool = False, danger: bool = False) -> str:
    if danger:
        bg = tokens.accent_red
        fg = tokens.tile_active_fg
    elif accent:
        bg = tokens.tile_active_bg
        fg = tokens.tile_active_fg
    else:
        bg = tokens.tile_bg
        fg = tokens.fg_muted
    return f"background: {bg}; color: {fg}; border: none; border-radius: 6px; padding: 2px 8px;"


def input_style(tokens: MacThemeTokens, radius: int = RADIUS_CONTROL) -> str:
    return (
        f"QLineEdit {{ background: {tokens.tile_bg}; color: {tokens.fg};"
        f" border: 1px solid {tokens.border_subtle}; border-radius: {radius}px;"
        f" padding: 6px 10px; font-size: {FONT_BODY}px; }}"
        f"QLineEdit:focus {{ border: 1.5px solid {tokens.focus_ring}; }}"
        f"QLineEdit:disabled {{ color: {tokens.text_disabled}; }}"
    )


def popup_header(
    title: str,
    tokens: MacThemeTokens,
    badge: str | None = None,
    action: QWidget | None = None,
) -> QHBoxLayout:
    row = QHBoxLayout()
    row.setContentsMargins(0, 0, 0, 0)
    row.setSpacing(8)
    row.addWidget(text_label(title, tokens, size=FONT_TITLE, bold=True))
    row.addStretch()
    if badge:
        b = text_label(badge, tokens, size=FONT_CAPTION, bold=True, muted=True)
        b.setStyleSheet(chip_style(tokens))
        row.addWidget(b)
    if action is not None:
        row.addWidget(action)
    return row

