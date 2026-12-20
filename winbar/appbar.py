"""Win32 AppBar reservation, DWM Acrylic glass blur, and fullscreen detection."""

from __future__ import annotations

import ctypes
from ctypes import wintypes

# Shell AppBar constants
ABM_NEW = 0x00000000
ABM_REMOVE = 0x00000001
ABM_QUERYPOS = 0x00000002
ABM_SETPOS = 0x00000003
ABE_TOP = 1

# DWM & Acrylic constants
WCA_ACCENT_POLICY = 19
ACCENT_DISABLED = 0
ACCENT_ENABLE_BLURBEHIND = 3
ACCENT_ENABLE_ACRYLICBLURBEHIND = 4

GWL_EXSTYLE = -20
WS_EX_TOOLWINDOW = 0x00000080
WS_EX_NOACTIVATE = 0x08000000


class RECT(ctypes.Structure):
    _fields_ = [
        ("left", wintypes.LONG),
        ("top", wintypes.LONG),
        ("right", wintypes.LONG),
        ("bottom", wintypes.LONG),
    ]


class APPBARDATA(ctypes.Structure):
    _fields_ = [
        ("cbSize", wintypes.DWORD),
        ("hWnd", wintypes.HWND),
        ("uCallbackMessage", wintypes.UINT),
        ("uEdge", wintypes.UINT),
        ("rc", RECT),
        ("lParam", wintypes.LPARAM),
    ]


class ACCENT_POLICY(ctypes.Structure):
    _fields_ = [
        ("AccentState", ctypes.c_int),
        ("AccentFlags", ctypes.c_int),
        ("GradientColor", ctypes.c_uint32),
        ("AnimationId", ctypes.c_int),
    ]


class WINDOWCOMPOSITIONATTRIBDATA(ctypes.Structure):
    _fields_ = [
        ("Attribute", ctypes.c_int),
        ("Data", ctypes.POINTER(ACCENT_POLICY)),
        ("SizeOfData", ctypes.c_size_t),
    ]


class MONITORINFO(ctypes.Structure):
    _fields_ = [
        ("cbSize", wintypes.DWORD),
        ("rcMonitor", RECT),
        ("rcWork", RECT),
        ("dwFlags", wintypes.DWORD),
    ]


shell32 = ctypes.windll.shell32
user32 = ctypes.windll.user32
dwmapi = ctypes.windll.dwmapi

try:
    _set_wca = user32.SetWindowCompositionAttribute
    _set_wca.argtypes = [wintypes.HWND, ctypes.POINTER(WINDOWCOMPOSITIONATTRIBDATA)]
    _set_wca.restype = ctypes.c_bool
except AttributeError:
    _set_wca = None


def make_tool_window(hwnd: int) -> None:
    """Keep WinBar out of Alt+Tab and taskbar."""
    style = user32.GetWindowLongW(hwnd, GWL_EXSTYLE)
    user32.SetWindowLongW(hwnd, GWL_EXSTYLE, style | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)


def apply_acrylic_blur(hwnd: int, rgb: tuple[int, int, int], alpha: float) -> None:
    """Apply native Windows Acrylic / Blur-behind glass effect."""
    if _set_wca is None:
        return
    r, g, b = rgb
    a = max(0, min(255, int(round(alpha * 255))))
    # GradientColor format is 0xAABBGGRR
    gradient = (a << 24) | (b << 16) | (g << 8) | r
    policy = ACCENT_POLICY()
    policy.AccentState = ACCENT_ENABLE_ACRYLICBLURBEHIND
    policy.AccentFlags = 2  # Draw all borders smoothly
    policy.GradientColor = gradient
    policy.AnimationId = 0

    data = WINDOWCOMPOSITIONATTRIBDATA()
    data.Attribute = WCA_ACCENT_POLICY
    data.Data = ctypes.pointer(policy)
    data.SizeOfData = ctypes.sizeof(policy)
    try:
        if not _set_wca(hwnd, ctypes.byref(data)):
            policy.AccentState = ACCENT_ENABLE_BLURBEHIND
            _set_wca(hwnd, ctypes.byref(data))
    except Exception:
        pass


class AppBarController:
    """Registers WinBar as a top desktop AppBar so maximized windows sit below it."""

    def __init__(self, hwnd: int) -> None:
        self._hwnd = hwnd
        self._registered = False

    def register(self, x: int, y: int, width: int, height: int) -> None:
        abd = APPBARDATA()
        abd.cbSize = ctypes.sizeof(APPBARDATA)
        abd.hWnd = self._hwnd
        abd.uEdge = ABE_TOP
        if not self._registered:
            shell32.SHAppBarMessage(ABM_NEW, ctypes.byref(abd))
            self._registered = True

        abd.rc.left = x
        abd.rc.top = y
        abd.rc.right = x + width
        abd.rc.bottom = y + height
        shell32.SHAppBarMessage(ABM_QUERYPOS, ctypes.byref(abd))
        abd.rc.bottom = abd.rc.top + height
        shell32.SHAppBarMessage(ABM_SETPOS, ctypes.byref(abd))

    def unregister(self) -> None:
        if not self._registered:
            return
        abd = APPBARDATA()
        abd.cbSize = ctypes.sizeof(APPBARDATA)
        abd.hWnd = self._hwnd
        shell32.SHAppBarMessage(ABM_REMOVE, ctypes.byref(abd))
        self._registered = False


def is_foreground_fullscreen(ignore_hwnds: set[int] | None = None) -> bool:
    """Return True if the active foreground window covers the entire primary monitor."""
    hwnd = user32.GetForegroundWindow()
    if not hwnd or (ignore_hwnds and hwnd in ignore_hwnds):
        return False

    # Ignore desktop / shell windows
    buf = ctypes.create_unicode_buffer(64)
    user32.GetClassNameW(hwnd, buf, 64)
    if buf.value in ("Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"):
        return False

    if user32.IsIconic(hwnd):
        return False

    rect = RECT()
    if not user32.GetWindowRect(hwnd, ctypes.byref(rect)):
        return False

    monitor = user32.MonitorFromWindow(hwnd, 2)  # MONITOR_DEFAULTTONEAREST
    if not monitor:
        return False
    mi = MONITORINFO()
    mi.cbSize = ctypes.sizeof(MONITORINFO)
    if not user32.GetMonitorInfoW(monitor, ctypes.byref(mi)):
        return False

    m = mi.rcMonitor
    return (
        rect.left <= m.left
        and rect.top <= m.top
        and rect.right >= m.right
        and rect.bottom >= m.bottom
    )

