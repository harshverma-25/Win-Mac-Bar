"""Native Windows 11 taskbar customization service.

Uses official Registry keys, SHAppBarMessage, and UI Automation (DesktopWindowContentBridge)
+ SetWindowRgn clipping (same safe, zero-injection approach as RoundedTB / TaskbarXI).
"""

from __future__ import annotations

import ctypes
import logging
import subprocess
import winreg
from ctypes import wintypes
from dataclasses import dataclass
from typing import Any

ADV_KEY = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"
SEARCH_KEY = r"Software\Microsoft\Windows\CurrentVersion\Search"

ABM_GETSTATE = 0x00000004
ABM_SETSTATE = 0x0000000A
ABS_AUTOHIDE = 0x0000001
ABS_ALWAYSONTOP = 0x0000002

HWND_BROADCAST = 0xFFFF
WM_SETTINGCHANGE = 0x001A
SMTO_ABORTIFHUNG = 0x0002

SIMPLEREGION = 2
COMPLEXREGION = 3


class _APPBARDATA(ctypes.Structure):
    _fields_ = [
        ("cbSize", wintypes.DWORD),
        ("hWnd", wintypes.HWND),
        ("uCallbackMessage", wintypes.UINT),
        ("uEdge", wintypes.UINT),
        ("rc", wintypes.RECT),
        ("lParam", ctypes.c_ssize_t),
    ]


# Dedicated WinDLL handles prevent clobbering global ctypes.windll argtypes used by appbar.py.
_user32 = ctypes.WinDLL("user32")
_gdi32 = ctypes.WinDLL("gdi32")
_shell32 = ctypes.WinDLL("shell32")

_user32.FindWindowW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR]
_user32.FindWindowW.restype = wintypes.HWND
_user32.FindWindowExW.argtypes = [wintypes.HWND, wintypes.HWND, wintypes.LPCWSTR, wintypes.LPCWSTR]
_user32.FindWindowExW.restype = wintypes.HWND
_user32.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
_user32.GetWindowRect.restype = wintypes.BOOL
_user32.SetWindowRgn.argtypes = [wintypes.HWND, wintypes.HRGN, wintypes.BOOL]
_user32.SetWindowRgn.restype = ctypes.c_int
_user32.GetWindowRgnBox.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
_user32.GetWindowRgnBox.restype = ctypes.c_int
_user32.SendMessageTimeoutW.argtypes = [
    wintypes.HWND,
    wintypes.UINT,
    wintypes.WPARAM,
    wintypes.LPCWSTR,
    wintypes.UINT,
    wintypes.UINT,
    ctypes.POINTER(ctypes.c_size_t),
]
_user32.SendMessageTimeoutW.restype = ctypes.c_ssize_t

_gdi32.CreateRectRgn.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int]
_gdi32.CreateRectRgn.restype = wintypes.HRGN
_gdi32.CreateRoundRectRgn.argtypes = [
    ctypes.c_int,
    ctypes.c_int,
    ctypes.c_int,
    ctypes.c_int,
    ctypes.c_int,
    ctypes.c_int,
]
_gdi32.CreateRoundRectRgn.restype = wintypes.HRGN
_gdi32.DeleteObject.argtypes = [wintypes.HGDIOBJ]
_gdi32.DeleteObject.restype = wintypes.BOOL

_shell32.SHAppBarMessage.argtypes = [wintypes.DWORD, ctypes.POINTER(_APPBARDATA)]
_shell32.SHAppBarMessage.restype = ctypes.c_size_t


@dataclass
class TaskbarState:
    alignment: str = "center"  # "center" | "left"
    auto_hide: bool = False
    search_mode: str = "pill"  # "hidden" | "icon" | "box" | "pill"
    combine_mode: str = "always"  # "always" | "full" | "never"
    size: str = "normal"  # "small" | "normal"
    show_task_view: bool = True
    show_widgets: bool = True
    show_chat: bool = False
    show_clock: bool = True
    show_tray: bool = True
    pill_mode: bool = False


_SEARCH_TO_INT = {"hidden": 0, "icon": 1, "box": 2, "pill": 3}
_INT_TO_SEARCH = {v: k for k, v in _SEARCH_TO_INT.items()}
_COMBINE_TO_INT = {"always": 0, "full": 1, "never": 2}
_INT_TO_COMBINE = {v: k for k, v in _COMBINE_TO_INT.items()}


def _reg_read_dword(subkey: str, name: str, default: int) -> int:
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, subkey, 0, winreg.KEY_READ) as k:
            val, _ = winreg.QueryValueEx(k, name)
            return int(val)
    except Exception:
        return default


def _reg_write_dword(subkey: str, name: str, value: int) -> bool:
    try:
        with winreg.CreateKeyEx(winreg.HKEY_CURRENT_USER, subkey, 0, winreg.KEY_SET_VALUE) as k:
            winreg.SetValueEx(k, name, 0, winreg.REG_DWORD, int(value))
        return True
    except Exception as exc:
        logging.warning("Taskbar registry write failed (%s\\%s=%s): %s", subkey, name, value, exc)
        return False


def _broadcast_setting_change(section: str = "TraySettings") -> None:
    try:
        result = ctypes.c_size_t(0)
        _user32.SendMessageTimeoutW(
            wintypes.HWND(HWND_BROADCAST),
            WM_SETTINGCHANGE,
            0,
            section,
            SMTO_ABORTIFHUNG,
            1000,
            ctypes.byref(result),
        )
    except Exception:
        pass


def _get_dpi_scale(hwnd: int) -> float:
    try:
        fn = getattr(_user32, "GetDpiForWindow", None)
        if fn is not None:
            dpi = int(fn(wintypes.HWND(hwnd)))
            if dpi > 0:
                return dpi / 96.0
    except Exception:
        pass
    return 1.0


def _find_secondary_trays() -> list[int]:
    hwnds: list[int] = []
    prev = 0
    while True:
        sec = _user32.FindWindowExW(None, wintypes.HWND(prev), "Shell_SecondaryTrayWnd", None)
        if not sec:
            break
        hwnds.append(int(sec))
        prev = int(sec)
    return hwnds


def get_shell_tray_hwnd() -> int:
    return int(_user32.FindWindowW("Shell_TrayWnd", None) or 0)


def _find_xaml_bridge(shell_tray_hwnd: int) -> int:
    if not shell_tray_hwnd:
        return 0
    return int(
        _user32.FindWindowExW(
            wintypes.HWND(shell_tray_hwnd),
            None,
            "Windows.UI.Composition.DesktopWindowContentBridge",
            None,
        )
        or 0
    )


# ---------------------------------------------------------------------------
# UI Automation + SetWindowRgn Clipper (Win11 XAML Islands Safe)
# ---------------------------------------------------------------------------
class TaskbarRegionClipper:
    """Clips Shell_TrayWnd via UIA measurements on DesktopWindowContentBridge.

    Never injects DLLs into explorer.exe. Caches the last applied rect and
    checks GetWindowRgnBox so Explorer resets are recovered with ~0% idle CPU.
    """

    def __init__(self) -> None:
        self._uia: Any = None
        self._uia_mod: Any = None
        self._cond: Any = None
        self._last_mode: str = "none"
        self._last_rect: tuple[int, int, int, int] | None = None
        self._last_hwnd: int = 0

    def _ensure_uia(self) -> bool:
        if self._uia is not None:
            return True
        try:
            import comtypes.client

            mod = comtypes.client.GetModule("UIAutomationCore.dll")
            uia = comtypes.client.CreateObject(mod.CUIAutomation, interface=mod.IUIAutomation)
            self._uia_mod = mod
            self._uia = uia
            self._cond = uia.CreateTrueCondition()
            return True
        except Exception as exc:
            logging.warning("UI Automation init failed: %s", exc)
            return False

    def _measure_elements(self, shell_hwnd: int) -> tuple[tuple[int, int, int, int] | None, int | None, tuple[int, int, int, int]]:
        """Return (app_dock_screen_rect, tray_left_screen_x, taskbar_screen_rect)."""
        tb_rc = wintypes.RECT()
        if not _user32.GetWindowRect(wintypes.HWND(shell_hwnd), ctypes.byref(tb_rc)):
            return None, None, (0, 0, 0, 0)
        tb_rect = (int(tb_rc.left), int(tb_rc.top), int(tb_rc.right), int(tb_rc.bottom))

        bridge = _find_xaml_bridge(shell_hwnd)
        if not bridge or not self._ensure_uia():
            return None, None, tb_rect

        try:
            root = self._uia.ElementFromHandle(bridge)
            if not root:
                return None, None, tb_rect
            els = root.FindAll(self._uia_mod.TreeScope_Descendants, self._cond)
            if not els:
                return None, None, tb_rect

            app_left: int | None = None
            app_top: int | None = None
            app_right: int | None = None
            app_bottom: int | None = None
            tray_left: int | None = None

            count = int(els.Length)
            for i in range(count):
                el = els.GetElement(i)
                if not el:
                    continue
                r = el.CurrentBoundingRectangle
                rl, rt, rr, rb = int(r.left), int(r.top), int(r.right), int(r.bottom)
                if rr <= rl or rb <= rt:
                    continue
                cls = el.CurrentClassName or ""
                aid = el.CurrentAutomationId or ""

                # Right-side system tray icons
                if cls.startswith("SystemTray.") or aid == "SystemTrayIcon":
                    if tray_left is None or rl < tray_left:
                        tray_left = rl
                    continue

                # Center/left taskbar items (Start, Search, Task View, Widgets, Pinned/Open Apps)
                is_app_item = (
                    cls == "Taskbar.TaskListButtonAutomationPeer"
                    or aid.startswith("Appid:")
                    or aid in ("StartButton", "SearchButton", "TaskViewButton", "WidgetsButton", "SearchBoxTextBlock")
                    or (cls == "ToggleButton" and aid in ("StartButton", "TaskViewButton", "WidgetsButton"))
                )
                if is_app_item:
                    app_left = rl if app_left is None else min(app_left, rl)
                    app_top = rt if app_top is None else min(app_top, rt)
                    app_right = rr if app_right is None else max(app_right, rr)
                    app_bottom = rb if app_bottom is None else max(app_bottom, rb)

            app_rect: tuple[int, int, int, int] | None = (
                (app_left, app_top, app_right, app_bottom)
                if app_left is not None and app_top is not None and app_right is not None and app_bottom is not None
                else None
            )
            return app_rect, tray_left, tb_rect
        except Exception as exc:
            logging.debug("Taskbar UIA measure failed: %s", exc)
            return None, None, tb_rect

    def _current_rgn_box(self, shell_hwnd: int) -> tuple[int, int, int, int] | None:
        rgn_rc = wintypes.RECT()
        kind = int(_user32.GetWindowRgnBox(wintypes.HWND(shell_hwnd), ctypes.byref(rgn_rc)))
        if kind in (SIMPLEREGION, COMPLEXREGION):
            return (int(rgn_rc.left), int(rgn_rc.top), int(rgn_rc.right), int(rgn_rc.bottom))
        return None

    def apply(self, mode: str, corner_radius: int = 10, pad_x: int = 10, commit=None) -> tuple[int, int, int, int] | None:
        """Apply region clipping mode: 'none' | 'hide_tray' | 'pill'."""
        shell_hwnd = get_shell_tray_hwnd()
        if not shell_hwnd:
            return None

        if mode == "none":
            self.restore()
            return None

        app_rect, tray_left, tb_rect = self._measure_elements(shell_hwnd)
        tb_l, tb_t, tb_r, tb_b = tb_rect
        tb_w = tb_r - tb_l
        tb_h = tb_b - tb_t
        if tb_w <= 0 or tb_h <= 0:
            return None

        scale = _get_dpi_scale(shell_hwnd)
        target: tuple[int, int, int, int] | None = None
        use_round = False

        if mode == "pill":
            if app_rect is None:
                return None
            al, _at, ar, _ab = app_rect
            pad = int(round(pad_x * scale))
            cl = max(0, (al - tb_l) - pad)
            cr = min(tb_w, (ar - tb_l) + pad)
            ct = 0
            cb = tb_h
            if cr - cl < 40:
                return None
            target = (cl, ct, cr, cb)
            use_round = True
        elif mode == "hide_tray":
            if tray_left is None:
                return None
            cut_x = max(60, min(tb_w, tray_left - tb_l - int(round(2 * scale))))
            target = (0, 0, cut_x, tb_h)
            use_round = False
        else:
            return None

        # Skip redundant SetWindowRgn if rect matches AND Explorer didn't reset the region
        cur_box = self._current_rgn_box(shell_hwnd)
        if (
            self._last_mode == mode
            and self._last_hwnd == shell_hwnd
            and self._last_rect == target
            and cur_box == target
        ):
            return target

        l, t, r, b = target
        if use_round:
            rad = max(0, min(int(round(corner_radius * scale)) * 2, b - t))
            hrgn = _gdi32.CreateRoundRectRgn(l, t, r + 1, b + 1, rad, rad)
        else:
            hrgn = _gdi32.CreateRectRgn(l, t, r, b)

        if not hrgn:
            return None

        operation = lambda: int(_user32.SetWindowRgn(wintypes.HWND(shell_hwnd), hrgn, True))
        ok = commit(operation) if commit is not None else operation()
        if ok:
            # Windows owns hrgn after successful SetWindowRgn; do NOT delete it.
            self._last_mode = mode
            self._last_rect = target
            self._last_hwnd = shell_hwnd
            return target
        else:
            _gdi32.DeleteObject(hrgn)
            return None

    def restore(self) -> bool:
        ok = True
        shell_hwnd = get_shell_tray_hwnd()
        if shell_hwnd:
            ok = bool(_user32.SetWindowRgn(wintypes.HWND(shell_hwnd), None, True)) and ok
        for sec in _find_secondary_trays():
            ok = bool(_user32.SetWindowRgn(wintypes.HWND(sec), None, True)) and ok
        self._last_mode = "none"
        self._last_rect = None
        self._last_hwnd = 0
        return ok


_CLIPPER = TaskbarRegionClipper()


def get_clipper() -> TaskbarRegionClipper:
    return _CLIPPER


def apply_clip_mode(mode: str, corner_radius: int = 10, pad_x: int = 10) -> tuple[int, int, int, int] | None:
    return _CLIPPER.apply(mode, corner_radius=corner_radius, pad_x=pad_x)


def restore_clip_region() -> bool:
    return _CLIPPER.restore()


# ---------------------------------------------------------------------------
# Native Windows 11 Registry & AppBar Controls
# ---------------------------------------------------------------------------
def get_auto_hide() -> bool:
    try:
        tray = get_shell_tray_hwnd()
        abd = _APPBARDATA()
        abd.cbSize = ctypes.sizeof(_APPBARDATA)
        abd.hWnd = wintypes.HWND(tray)
        state = int(_shell32.SHAppBarMessage(ABM_GETSTATE, ctypes.byref(abd)))
        return bool(state & ABS_AUTOHIDE)
    except Exception:
        return False


def set_auto_hide(enabled: bool) -> bool:
    try:
        tray = get_shell_tray_hwnd()
        abd = _APPBARDATA()
        abd.cbSize = ctypes.sizeof(_APPBARDATA)
        abd.hWnd = wintypes.HWND(tray)
        cur = int(_shell32.SHAppBarMessage(ABM_GETSTATE, ctypes.byref(abd)))
        new_state = (cur | ABS_AUTOHIDE) if enabled else (cur & ~ABS_AUTOHIDE)
        if cur & ABS_ALWAYSONTOP:
            new_state |= ABS_ALWAYSONTOP
        abd.lParam = new_state
        _shell32.SHAppBarMessage(ABM_SETSTATE, ctypes.byref(abd))
        return True
    except Exception as exc:
        logging.warning("Failed setting taskbar auto-hide: %s", exc)
        return False


def set_alignment(align: str) -> bool:
    val = 0 if align == "left" else 1
    ok = _reg_write_dword(ADV_KEY, "TaskbarAl", val)
    _broadcast_setting_change("TraySettings")
    return ok


def set_search_mode(mode: str) -> bool:
    val = _SEARCH_TO_INT.get(mode, 3)
    ok = _reg_write_dword(SEARCH_KEY, "SearchboxTaskbarMode", val)
    _broadcast_setting_change("TraySettings")
    return ok


def set_combine_mode(mode: str) -> bool:
    val = _COMBINE_TO_INT.get(mode, 0)
    ok = _reg_write_dword(ADV_KEY, "TaskbarGlomLevel", val)
    _broadcast_setting_change("TraySettings")
    return ok


def set_taskbar_size(size: str) -> bool:
    """Set Windows 11 taskbar size: 'small' (TaskbarSi=0) or 'normal' (TaskbarSi=1)."""
    val = 0 if size == "small" else 1
    ok = _reg_write_dword(ADV_KEY, "TaskbarSi", val)
    _broadcast_setting_change("TraySettings")
    return ok


def get_taskbar_size() -> str:
    return "small" if _reg_read_dword(ADV_KEY, "TaskbarSi", 1) == 0 else "normal"


def restart_explorer() -> None:
    """Gracefully restart explorer.exe (needed on some Win11 builds to apply TaskbarSi)."""
    try:
        subprocess.Popen(
            ["cmd", "/c", "taskkill /f /im explorer.exe & start explorer.exe"],
            creationflags=0x08000000,  # CREATE_NO_WINDOW
            shell=False,
        )
    except Exception as exc:
        logging.warning("Failed restarting Explorer: %s", exc)


def set_task_view_visible(visible: bool) -> bool:
    ok = _reg_write_dword(ADV_KEY, "ShowTaskViewButton", 1 if visible else 0)
    _broadcast_setting_change("TraySettings")
    return ok


def set_widgets_visible(visible: bool) -> bool:
    ok = _reg_write_dword(ADV_KEY, "TaskbarDa", 1 if visible else 0)
    _broadcast_setting_change("TraySettings")
    return ok


def set_chat_visible(visible: bool) -> bool:
    ok = _reg_write_dword(ADV_KEY, "TaskbarMn", 1 if visible else 0)
    _broadcast_setting_change("TraySettings")
    return ok


def set_clock_visible(visible: bool) -> bool:
    ok = _reg_write_dword(ADV_KEY, "ShowSystrayDateTimeValueName", 1 if visible else 0)
    _broadcast_setting_change("TraySettings")
    return ok


def set_tray_visible(visible: bool) -> bool:
    """Hide or restore the right-side system tray using UIA + SetWindowRgn."""
    if visible:
        restore_clip_region()
        return True
    return apply_clip_mode("hide_tray") is not None


def get_taskbar_state(hide_tray_pref: bool = False, pill_mode_pref: bool = False) -> TaskbarState:
    align = "left" if _reg_read_dword(ADV_KEY, "TaskbarAl", 1) == 0 else "center"
    search_val = _reg_read_dword(SEARCH_KEY, "SearchboxTaskbarMode", 3)
    combine_val = _reg_read_dword(ADV_KEY, "TaskbarGlomLevel", 0)
    return TaskbarState(
        alignment=align,
        auto_hide=get_auto_hide(),
        search_mode=_INT_TO_SEARCH.get(search_val, "pill"),
        combine_mode=_INT_TO_COMBINE.get(combine_val, "always"),
        size=get_taskbar_size(),
        show_task_view=_reg_read_dword(ADV_KEY, "ShowTaskViewButton", 1) != 0,
        show_widgets=_reg_read_dword(ADV_KEY, "TaskbarDa", 1) != 0,
        show_chat=_reg_read_dword(ADV_KEY, "TaskbarMn", 0) != 0,
        show_clock=_reg_read_dword(ADV_KEY, "ShowSystrayDateTimeValueName", 1) != 0,
        show_tray=not hide_tray_pref,
        pill_mode=pill_mode_pref,
    )


def restore_windows_defaults() -> None:
    restore_clip_region()
    set_alignment("center")
    set_auto_hide(False)
    set_search_mode("pill")
    set_combine_mode("always")
    set_taskbar_size("normal")
    set_task_view_visible(True)
    set_widgets_visible(True)
    set_chat_visible(False)
    set_clock_visible(True)


_PREFERENCE_KEYS = (
    (ADV_KEY, "TaskbarAl"), (ADV_KEY, "TaskbarGlomLevel"), (ADV_KEY, "TaskbarSi"),
    (ADV_KEY, "ShowTaskViewButton"), (ADV_KEY, "TaskbarDa"), (ADV_KEY, "TaskbarMn"),
    (ADV_KEY, "ShowSystrayDateTimeValueName"), (SEARCH_KEY, "SearchboxTaskbarMode"),
)


def capture_preferences():
    """Capture exact values, including missing keys, before WinBar edits them."""
    values = {}
    for path, name in _PREFERENCE_KEYS:
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path, 0, winreg.KEY_READ) as key:
                values[(path, name)] = winreg.QueryValueEx(key, name)
        except FileNotFoundError:
            values[(path, name)] = None
    return {"values": values, "auto_hide": get_auto_hide()}


def restore_preferences(snapshot) -> bool:
    ok = True
    for path, name in _PREFERENCE_KEYS:
        if (path, name) not in snapshot["values"]:
            continue
        previous = snapshot["values"][(path, name)]
        try:
            with winreg.CreateKeyEx(winreg.HKEY_CURRENT_USER, path, 0, winreg.KEY_SET_VALUE) as key:
                if previous is None:
                    try:
                        winreg.DeleteValue(key, name)
                    except FileNotFoundError:
                        pass
                else:
                    value, kind = previous
                    winreg.SetValueEx(key, name, 0, kind, value)
        except OSError:
            ok = False
            logging.warning("Could not restore taskbar preference %s", name, exc_info=True)
    ok = set_auto_hide(snapshot["auto_hide"]) and ok
    _broadcast_setting_change("TraySettings")
    return ok
