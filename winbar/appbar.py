"""Win32 AppBar reservation, DWM Acrylic glass blur, and fullscreen detection.

All Win32 calls declare explicit 64-bit argtypes/restype to prevent handle truncation crashes.
"""

from __future__ import annotations

import ctypes
from ctypes import wintypes

# Shell AppBar constants
ABM_NEW = 0x00000000
ABM_REMOVE = 0x00000001
ABM_QUERYPOS = 0x00000002
ABM_SETPOS = 0x00000003
ABE_TOP = 1
ABN_FULLSCREENAPP = 0x00000002
WM_APPBAR_CALLBACK = 0x0400 + 211  # WM_USER + 211

GA_ROOT = 2
QUNS_RUNNING_D3D_FULL_SCREEN = 3
QUNS_PRESENTATION_MODE = 4

# DWM & Acrylic constants
WCA_ACCENT_POLICY = 19
ACCENT_DISABLED = 0
ACCENT_ENABLE_BLURBEHIND = 3
ACCENT_ENABLE_ACRYLICBLURBEHIND = 4

DWMWA_USE_IMMERSIVE_DARK_MODE = 20
DWMWA_WINDOW_CORNER_PREFERENCE = 33
DWMWA_BORDER_COLOR = 34
DWMWA_CAPTION_COLOR = 35
DWMWA_SYSTEMBACKDROP_TYPE = 38
DWMWCP_DEFAULT = 0
DWMWCP_DONOTROUND = 1
DWMWCP_ROUND = 2
DWMWCP_ROUNDSMALL = 3
DWMSBT_NONE = 1
DWMSBT_MAINWINDOW = 2  # Mica
DWMSBT_TRANSIENTWINDOW = 3  # Acrylic
DWMSBT_TABBEDWINDOW = 4  # Mica Alt

GWL_STYLE = -16
GWL_EXSTYLE = -20
WS_CAPTION = 0x00C00000
WS_THICKFRAME = 0x00040000
WS_MAXIMIZE = 0x01000000
WS_EX_TOOLWINDOW = 0x00000080
WS_EX_NOACTIVATE = 0x08000000
WS_EX_TRANSPARENT = 0x00000020
MONITOR_DEFAULTTONEAREST = 2


RECT = wintypes.RECT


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


# Use dedicated WinDLL handles so other modules (e.g. taskbar_service) cannot overwrite argtypes.
shell32 = ctypes.WinDLL("shell32")
user32 = ctypes.WinDLL("user32")
gdi32 = ctypes.WinDLL("gdi32")
dwmapi = ctypes.WinDLL("dwmapi")

dwmapi.DwmSetWindowAttribute.argtypes = [wintypes.HWND, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD]
dwmapi.DwmSetWindowAttribute.restype = ctypes.c_long

gdi32.CreateRoundRectRgn.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int]
gdi32.CreateRoundRectRgn.restype = wintypes.HANDLE
user32.SetWindowRgn.argtypes = [wintypes.HWND, wintypes.HANDLE, wintypes.BOOL]
user32.SetWindowRgn.restype = ctypes.c_int

# Explicit 64-bit safe function signatures
shell32.SHAppBarMessage.argtypes = [wintypes.DWORD, ctypes.POINTER(APPBARDATA)]
shell32.SHAppBarMessage.restype = ctypes.c_size_t

user32.GetWindowLongPtrW.argtypes = [wintypes.HWND, ctypes.c_int]
user32.GetWindowLongPtrW.restype = ctypes.c_ssize_t
user32.SetWindowLongPtrW.argtypes = [wintypes.HWND, ctypes.c_int, ctypes.c_ssize_t]
user32.SetWindowLongPtrW.restype = ctypes.c_ssize_t

user32.GetForegroundWindow.argtypes = []
user32.GetForegroundWindow.restype = wintypes.HWND

user32.GetAncestor.argtypes = [wintypes.HWND, wintypes.UINT]
user32.GetAncestor.restype = wintypes.HWND

user32.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
user32.GetClassNameW.restype = ctypes.c_int

try:
    _sh_quns = shell32.SHQueryUserNotificationState
    _sh_quns.argtypes = [ctypes.POINTER(ctypes.c_int)]
    _sh_quns.restype = ctypes.c_long
except AttributeError:
    _sh_quns = None

user32.IsIconic.argtypes = [wintypes.HWND]
user32.IsIconic.restype = wintypes.BOOL

user32.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(RECT)]
user32.GetWindowRect.restype = wintypes.BOOL

user32.MonitorFromWindow.argtypes = [wintypes.HWND, wintypes.DWORD]
user32.MonitorFromWindow.restype = wintypes.HANDLE

user32.GetMonitorInfoW.argtypes = [wintypes.HANDLE, ctypes.POINTER(MONITORINFO)]
user32.GetMonitorInfoW.restype = wintypes.BOOL

user32.SetWindowPos.argtypes = [
    wintypes.HWND,
    wintypes.HWND,
    ctypes.c_int,
    ctypes.c_int,
    ctypes.c_int,
    ctypes.c_int,
    wintypes.UINT,
]
user32.SetWindowPos.restype = wintypes.BOOL

try:
    _set_wca = user32.SetWindowCompositionAttribute
    _set_wca.argtypes = [wintypes.HWND, ctypes.POINTER(WINDOWCOMPOSITIONATTRIBDATA)]
    _set_wca.restype = wintypes.BOOL
except AttributeError:
    _set_wca = None


def make_tool_window(hwnd: int, click_through: bool = False) -> None:
    """Keep WinBar out of Alt+Tab and taskbar (optionally click-through for glass backdrops)."""
    try:
        h = wintypes.HWND(hwnd)
        style = user32.GetWindowLongPtrW(h, GWL_EXSTYLE)
        extra = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
        if click_through:
            extra |= WS_EX_TRANSPARENT
        user32.SetWindowLongPtrW(h, GWL_EXSTYLE, style | extra)
    except Exception:
        pass


def apply_window_chrome(
    hwnd: int,
    is_dark: bool,
    caption_rgb: tuple[int, int, int] | None = None,
    backdrop: str = "mica",
) -> None:
    """Apply immersive Win11 dark/light titlebar, caption color & Mica/Acrylic backdrop."""
    if not hwnd:
        return
    h = wintypes.HWND(hwnd)
    try:
        dark_val = ctypes.c_int(1 if is_dark else 0)
        dwmapi.DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, ctypes.byref(dark_val), ctypes.sizeof(dark_val))
    except Exception:
        pass
    if caption_rgb is not None:
        try:
            r, g, b = caption_rgb
            colorref = ctypes.c_uint32((b << 16) | (g << 8) | r)
            dwmapi.DwmSetWindowAttribute(h, DWMWA_CAPTION_COLOR, ctypes.byref(colorref), ctypes.sizeof(colorref))
        except Exception:
            pass
    try:
        btype = DWMSBT_NONE
        if backdrop == "mica":
            btype = DWMSBT_MAINWINDOW
        elif backdrop == "acrylic":
            btype = DWMSBT_TRANSIENTWINDOW
        elif backdrop == "tabbed":
            btype = DWMSBT_TABBEDWINDOW
        val = ctypes.c_int(btype)
        dwmapi.DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, ctypes.byref(val), ctypes.sizeof(val))
    except Exception:
        pass


def keep_behind(back_hwnd: int, front_hwnd: int) -> None:
    """Place glass backdrop window immediately behind the bar window in z-order (non-activating)."""
    if not back_hwnd or not front_hwnd:
        return
    SWP_NOSIZE = 0x0001
    SWP_NOMOVE = 0x0002
    SWP_NOACTIVATE = 0x0010
    try:
        user32.SetWindowPos(
            wintypes.HWND(back_hwnd),
            wintypes.HWND(front_hwnd),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    except Exception:
        pass


def set_window_rounded_region(hwnd: int, width: int, height: int, radius: int, dpr: float = 1.0) -> None:
    """Use native Windows 11 DWM hardware anti-aliased rounded corners (no jagged GDI clipping)."""
    if not hwnd:
        return
    try:
        h = wintypes.HWND(hwnd)
        # Always clear any legacy GDI region so DWM draws silky anti-aliased corners & shadows
        user32.SetWindowRgn(h, None, True)
        if radius <= 0:
            pref = ctypes.c_int(DWMWCP_DONOTROUND)
        elif radius <= 6:
            pref = ctypes.c_int(DWMWCP_ROUNDSMALL)
        else:
            pref = ctypes.c_int(DWMWCP_ROUND)
        hr = dwmapi.DwmSetWindowAttribute(
            h, DWMWA_WINDOW_CORNER_PREFERENCE, ctypes.byref(pref), ctypes.sizeof(pref)
        )
        # Fallback to HiDPI-safe rounded region only on older Windows 10 builds where DWM returns error
        if hr != 0 and radius > 0:
            rc = RECT()
            if user32.GetWindowRect(h, ctypes.byref(rc)):
                pw = max(1, rc.right - rc.left)
                ph = max(1, rc.bottom - rc.top)
            else:
                pw = max(1, int(round(width * dpr)))
                ph = max(1, int(round(height * dpr)))
            pd = max(2, int(round(min(radius * 2 * dpr, ph))))
            rgn = gdi32.CreateRoundRectRgn(0, 0, pw + 1, ph + 1, pd, pd)
            user32.SetWindowRgn(h, rgn, True)
    except Exception:
        pass


def apply_acrylic_blur(hwnd: int, rgb: tuple[int, int, int], alpha: float, blur_strength: int = 75) -> None:
    """Apply real Windows 11 Acrylic / Blur-behind frosted glass effect.

    Uses a light tint alpha so wallpaper colors & text blur through cleanly instead of
    turning into a flat dark strip.
    """
    if not hwnd:
        return
    h = wintypes.HWND(hwnd)

    # Clear legacy WCA when user disables blur completely
    if blur_strength <= 0:
        if _set_wca is not None:
            policy = ACCENT_POLICY(ACCENT_DISABLED, 0, 0, 0)
            data = WINDOWCOMPOSITIONATTRIBDATA(WCA_ACCENT_POLICY, ctypes.pointer(policy), ctypes.sizeof(policy))
            try:
                _set_wca(h, ctypes.byref(data))
            except Exception:
                pass
        return

    # Prefer direct WCA Acrylic with low tint alpha so wallpaper colors glow softly through the blur.
    # Only hint DWMSBT_TRANSIENTWINDOW when SetWindowCompositionAttribute is unavailable, because
    # combining both causes Windows 11 DWM to override WCA with a thick opaque grey tint.
    if _set_wca is None:
        try:
            backdrop = ctypes.c_int(DWMSBT_TRANSIENTWINDOW)
            dwmapi.DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, ctypes.byref(backdrop), ctypes.sizeof(backdrop))
        except Exception:
            pass
        return

    try:
        none_bd = ctypes.c_int(DWMSBT_NONE)
        dwmapi.DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, ctypes.byref(none_bd), ctypes.sizeof(none_bd))
    except Exception:
        pass

    r, g, b = rgb
    from winbar.theme import acrylic_tint_alpha

    is_dark = (0.299 * r + 0.587 * g + 0.114 * b) < 128
    eff_alpha = acrylic_tint_alpha(alpha, blur_strength, is_dark=is_dark)
    a = max(0, min(255, int(round(eff_alpha * 255))))
    gradient = (a << 24) | (b << 16) | (g << 8) | r

    policy = ACCENT_POLICY()
    policy.AccentState = ACCENT_ENABLE_ACRYLICBLURBEHIND if blur_strength >= 30 else ACCENT_ENABLE_BLURBEHIND
    policy.AccentFlags = 2
    policy.GradientColor = gradient
    policy.AnimationId = 0

    data = WINDOWCOMPOSITIONATTRIBDATA()
    data.Attribute = WCA_ACCENT_POLICY
    data.Data = ctypes.pointer(policy)
    data.SizeOfData = ctypes.sizeof(policy)
    try:
        if not _set_wca(h, ctypes.byref(data)):
            policy.AccentState = ACCENT_ENABLE_BLURBEHIND
            _set_wca(h, ctypes.byref(data))
    except Exception:
        pass


class AppBarController:
    """Registers WinBar as a top desktop AppBar so maximized windows sit below it."""

    def __init__(self, hwnd: int) -> None:
        self._hwnd = hwnd
        self._registered = False

    def register(self, x: int, y: int, width: int, height: int) -> None:
        if not self._hwnd:
            return
        try:
            abd = APPBARDATA()
            abd.cbSize = ctypes.sizeof(APPBARDATA)
            abd.hWnd = wintypes.HWND(self._hwnd)
            abd.uCallbackMessage = WM_APPBAR_CALLBACK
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
        except Exception as exc:
            import logging
            logging.warning("AppBar register failed: %s", exc)

    def unregister(self) -> None:
        if not self._registered or not self._hwnd:
            return
        try:
            abd = APPBARDATA()
            abd.cbSize = ctypes.sizeof(APPBARDATA)
            abd.hWnd = wintypes.HWND(self._hwnd)
            shell32.SHAppBarMessage(ABM_REMOVE, ctypes.byref(abd))
        except Exception as exc:
            import logging
            logging.warning("AppBar unregister failed: %s", exc)
        finally:
            self._registered = False


_IGNORED_FULLSCREEN_CLASSES = frozenset({
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "MultitaskingViewFrame",
    "XamlExplorerHostIslandWindow",
    "Windows.UI.Core.CoreWindow",
})


def get_foreground_root_hwnd() -> int:
    """Return top-level root HWND of the current foreground window (0 if none)."""
    try:
        hwnd = user32.GetForegroundWindow()
        if not hwnd:
            return 0
        root = user32.GetAncestor(hwnd, GA_ROOT)
        return int(root) if root else int(hwnd)
    except Exception:
        return 0


def describe_foreground_window() -> str:
    """Compact diagnostic string for the current foreground root window."""
    try:
        hwnd = get_foreground_root_hwnd()
        if not hwnd:
            return "hwnd=0"
        h = wintypes.HWND(hwnd)
        buf = ctypes.create_unicode_buffer(64)
        user32.GetClassNameW(h, buf, 64)
        rect = RECT()
        user32.GetWindowRect(h, ctypes.byref(rect))
        st = user32.GetWindowLongPtrW(h, GWL_STYLE) & 0xFFFFFFFF
        mon = user32.MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)
        mi = MONITORINFO()
        mi.cbSize = ctypes.sizeof(MONITORINFO)
        m_str = w_str = "?"
        if mon and user32.GetMonitorInfoW(mon, ctypes.byref(mi)):
            m = mi.rcMonitor
            w = mi.rcWork
            m_str = f"({m.left},{m.top},{m.right},{m.bottom})"
            w_str = f"({w.left},{w.top},{w.right},{w.bottom})"
        qval = -1
        if _sh_quns is not None:
            q = ctypes.c_int(0)
            if _sh_quns(ctypes.byref(q)) == 0:
                qval = q.value
        return (
            f"hwnd={hwnd} cls={buf.value} rect=({rect.left},{rect.top},{rect.right},{rect.bottom}) "
            f"mon={m_str} work={w_str} style=0x{st:08x} quns={qval}"
        )
    except Exception as exc:
        return f"err={exc}"


def is_foreground_fullscreen(
    ignore_hwnds: set[int] | None = None,
    bar_hwnd: int | None = None,
) -> bool:
    """Return True if the active foreground window is fullscreen on WinBar's monitor."""
    try:
        hwnd_int = get_foreground_root_hwnd()
        if not hwnd_int:
            return False
        if ignore_hwnds and hwnd_int in ignore_hwnds:
            return False
        hwnd = wintypes.HWND(hwnd_int)

        buf = ctypes.create_unicode_buffer(64)
        user32.GetClassNameW(hwnd, buf, 64)
        if buf.value in _IGNORED_FULLSCREEN_CLASSES:
            return False

        if user32.IsIconic(hwnd):
            return False

        monitor = user32.MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
        if not monitor:
            return False
        if bar_hwnd:
            bar_mon = user32.MonitorFromWindow(wintypes.HWND(bar_hwnd), MONITOR_DEFAULTTONEAREST)
            if bar_mon and bar_mon != monitor:
                return False

        # Exclusive D3D game or presentation fullscreen
        if _sh_quns is not None:
            qstate = ctypes.c_int(0)
            if _sh_quns(ctypes.byref(qstate)) == 0 and qstate.value in (
                QUNS_RUNNING_D3D_FULL_SCREEN,
                QUNS_PRESENTATION_MODE,
            ):
                return True

        rect = RECT()
        if not user32.GetWindowRect(hwnd, ctypes.byref(rect)):
            return False

        mi = MONITORINFO()
        mi.cbSize = ctypes.sizeof(MONITORINFO)
        if not user32.GetMonitorInfoW(monitor, ctypes.byref(mi)):
            return False

        m = mi.rcMonitor
        w = mi.rcWork
        tol = 4  # handle fractional DPI rounding (125%, 150%, 175%)

        # Case 1: Window covers the entire physical monitor (standard fullscreen)
        if (
            rect.left <= m.left + tol
            and rect.top <= m.top + tol
            and rect.right >= m.right - tol
            and rect.bottom >= m.bottom - tol
        ):
            return True

        # Case 2: Borderless video/browser fullscreen clamped to rcWork (below AppBar)
        style = user32.GetWindowLongPtrW(hwnd, GWL_STYLE) & 0xFFFFFFFF
        borderless = not (style & WS_CAPTION) and not (style & WS_THICKFRAME) and not (style & WS_MAXIMIZE)
        if (
            borderless
            and rect.left <= w.left + tol
            and rect.top <= w.top + tol
            and rect.right >= w.right - tol
            and rect.bottom >= w.bottom - tol
        ):
            return True

        return False
    except Exception:
        return False
