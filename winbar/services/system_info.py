"""Clean, crash-proof, 64-bit safe Windows system services."""

from __future__ import annotations

import ctypes
import json
import logging
import os
import re
import socket
import subprocess
import threading
import time
import winreg
from ctypes import wintypes
from dataclasses import dataclass
from pathlib import Path

CREATE_NO_WINDOW = 0x08000000
# Dedicated WinDLL handles prevent clobbering global ctypes.windll argtypes across modules.
user32 = ctypes.WinDLL("user32")
kernel32 = ctypes.WinDLL("kernel32")
CACHE_DIR = Path.home() / ".winbar"
WEATHER_CACHE_FILE = CACHE_DIR / "weather_cache.json"

# Explicit 64-bit safe signatures
user32.GetForegroundWindow.argtypes = []
user32.GetForegroundWindow.restype = wintypes.HWND

user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
user32.GetWindowThreadProcessId.restype = wintypes.DWORD

user32.GetKeyboardLayout.argtypes = [wintypes.DWORD]
user32.GetKeyboardLayout.restype = wintypes.HANDLE

user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
user32.PostMessageW.restype = wintypes.BOOL

user32.keybd_event.argtypes = [ctypes.c_ubyte, ctypes.c_ubyte, wintypes.DWORD, ctypes.c_size_t]
user32.keybd_event.restype = None

user32.LockWorkStation.argtypes = []
user32.LockWorkStation.restype = wintypes.BOOL

kernel32.GetLocaleInfoW.argtypes = [wintypes.LCID, wintypes.DWORD, wintypes.LPWSTR, ctypes.c_int]
kernel32.GetLocaleInfoW.restype = ctypes.c_int


# ---------------------------------------------------------------------------
# Battery
# ---------------------------------------------------------------------------
class SYSTEM_POWER_STATUS(ctypes.Structure):
    _fields_ = [
        ("ACLineStatus", ctypes.c_byte),
        ("BatteryFlag", ctypes.c_byte),
        ("BatteryLifePercent", ctypes.c_byte),
        ("SystemStatusFlag", ctypes.c_byte),
        ("BatteryLifeTime", wintypes.DWORD),
        ("BatteryFullLifeTime", wintypes.DWORD),
    ]


kernel32.GetSystemPowerStatus.argtypes = [ctypes.POINTER(SYSTEM_POWER_STATUS)]
kernel32.GetSystemPowerStatus.restype = wintypes.BOOL


@dataclass(frozen=True)
class BatteryStatus:
    has_battery: bool = True
    percent: int = 100
    charging: bool = False
    plugged_in: bool = True
    seconds_left: int = -1


def get_battery_status() -> BatteryStatus:
    try:
        sps = SYSTEM_POWER_STATUS()
        if not kernel32.GetSystemPowerStatus(ctypes.byref(sps)):
            return BatteryStatus(has_battery=False)
        flag = sps.BatteryFlag & 0xFF
        raw_pct = sps.BatteryLifePercent & 0xFF
        no_bat = bool(flag & 128) or raw_pct == 255
        if no_bat:
            return BatteryStatus(has_battery=False, percent=100, plugged_in=(sps.ACLineStatus == 1))
        pct = max(0, min(100, int(raw_pct)))
        charging = bool(flag & 8) or (sps.ACLineStatus == 1 and pct < 100)
        secs = int(sps.BatteryLifeTime) if sps.BatteryLifeTime != 0xFFFFFFFF else -1
        return BatteryStatus(
            has_battery=True,
            percent=pct,
            charging=charging,
            plugged_in=(sps.ACLineStatus == 1),
            seconds_left=secs,
        )
    except Exception as exc:
        from winbar.services.diagnostics import log_warning_ratelimited

        log_warning_ratelimited("battery_query", "Battery query failed: %s", exc, interval_s=120.0)
        return BatteryStatus(has_battery=False)


def format_seconds(secs: int) -> str:
    if secs <= 0:
        return ""
    h, rem = divmod(secs, 3600)
    m = rem // 60
    return f"{h}h {m:02d}m" if h > 0 else f"{m}m"


# ---------------------------------------------------------------------------
# Volume (pycaw) — main-thread safe with graceful re-init
# ---------------------------------------------------------------------------
class VolumeController:
    """Windows master volume controller using pycaw with automatic COM recovery."""

    def __init__(self) -> None:
        self._endpoint = None
        self._com_initialized = False
        self._last_good: tuple[int, bool] = (50, False)

    def _ensure(self):
        if self._endpoint is not None:
            return self._endpoint
        try:
            import comtypes
            from ctypes import POINTER, cast
            from comtypes import CLSCTX_ALL
            from pycaw.pycaw import AudioUtilities, IAudioEndpointVolume

            if not self._com_initialized:
                from winbar.services.diagnostics import RPC_E_CHANGED_MODE, hresult_name, log_warning_ratelimited

                try:
                    comtypes.CoInitialize()
                    self._com_initialized = True
                except OSError as exc:
                    hr = getattr(exc, "winerror", None)
                    if hr is None and exc.args and isinstance(exc.args[0], int):
                        hr = exc.args[0]
                    if isinstance(hr, int) and (hr & 0xFFFFFFFF) == RPC_E_CHANGED_MODE:
                        # Already initialized in MTA on this thread; proceed using existing apartment.
                        log_warning_ratelimited(
                            "volume_com_mode",
                            "VolumeController COM apartment already initialized in different mode: %s",
                            hresult_name(hr),
                            interval_s=300.0,
                        )
                        self._com_initialized = True
                    else:
                        log_warning_ratelimited(
                            "volume_com_init",
                            "VolumeController COM init failed: %s",
                            hresult_name(exc) or exc,
                            interval_s=120.0,
                        )

            devices = AudioUtilities.GetSpeakers()
            if devices is None:
                return None
            if hasattr(devices, "EndpointVolume") and devices.EndpointVolume is not None:
                self._endpoint = devices.EndpointVolume
            else:
                interface = devices.Activate(IAudioEndpointVolume._iid_, CLSCTX_ALL, None)
                self._endpoint = cast(interface, POINTER(IAudioEndpointVolume))
        except Exception:
            self._endpoint = None
        return self._endpoint

    def get_state(self) -> tuple[int, bool]:
        ep = self._ensure()
        if ep is None:
            return self._last_good
        try:
            vol = int(round(ep.GetMasterVolumeLevelScalar() * 100))
            muted = bool(ep.GetMute())
            self._last_good = (max(0, min(100, vol)), muted)
            return self._last_good
        except Exception:
            self._endpoint = None
            return self._last_good

    def set_volume(self, percent: int) -> None:
        ep = self._ensure()
        if ep is None:
            return
        try:
            clamped = max(0.0, min(1.0, percent / 100.0))
            ep.SetMasterVolumeLevelScalar(clamped, None)
            if clamped > 0 and ep.GetMute():
                ep.SetMute(0, None)
            self._last_good = (max(0, min(100, int(percent))), False)
        except Exception:
            self._endpoint = None

    def toggle_mute(self) -> bool:
        ep = self._ensure()
        if ep is None:
            return self._last_good[1]
        try:
            new_mute = not bool(ep.GetMute())
            ep.SetMute(1 if new_mute else 0, None)
            self._last_good = (self._last_good[0], new_mute)
            return new_mute
        except Exception:
            self._endpoint = None
            return self._last_good[1]


# ---------------------------------------------------------------------------
# Brightness (Dedicated STA COM worker thread — eliminates RPC_E_WRONG_THREAD)
# ---------------------------------------------------------------------------
class _WmiBrightness:
    """In-process WMI COM brightness controller pinned to a single dedicated thread.

    Calling a cached STA WMI COM proxy across QThreadPool workers and the Qt main
    thread triggers ``0x8001010E`` (RPC_E_WRONG_THREAD). Owning the COM apartment
    and WMI proxies exclusively on one lazy daemon worker eliminates that fault.
    """

    def __init__(self, timeout_s: float = 2.5) -> None:
        self._timeout_s = timeout_s
        self._svc = None
        self._method_obj = None
        self._in_params_proto = None
        self._com_init = False
        self._lock = threading.Lock()
        self._cv = threading.Condition(self._lock)
        self._thread: threading.Thread | None = None
        self._stopped = False
        self._pending_set: int | None = None
        self._get_waiters: list[tuple[threading.Event, list[int | None]]] = []
        self._set_waiters: list[tuple[threading.Event, list[bool]]] = []
        self._last_good: int | None = None

    def _ensure_thread(self) -> None:
        if self._thread is not None and self._thread.is_alive():
            return
        self._stopped = False
        self._thread = threading.Thread(
            target=self._run_loop,
            name="WinBar-WmiBrightness",
            daemon=True,
        )
        self._thread.start()

    def _init_com_on_worker(self) -> None:
        if self._com_init:
            return
        from winbar.services.diagnostics import RPC_E_CHANGED_MODE, hresult_name, log_warning_ratelimited

        try:
            import comtypes

            comtypes.CoInitialize()
            self._com_init = True
        except OSError as exc:
            hr = getattr(exc, "winerror", None)
            if hr is None and exc.args and isinstance(exc.args[0], int):
                hr = exc.args[0]
            if isinstance(hr, int) and (hr & 0xFFFFFFFF) == RPC_E_CHANGED_MODE:
                # Thread apartment already initialized in a different mode (rare on fresh thread).
                log_warning_ratelimited(
                    "wmi_com_mode",
                    "WMI brightness worker COM apartment mismatch: %s",
                    hresult_name(hr),
                )
            else:
                log_warning_ratelimited(
                    "wmi_com_init",
                    "WMI brightness COM init failed: %s",
                    hresult_name(exc) or exc,
                )

    def _uninit_com_on_worker(self) -> None:
        self._svc = None
        self._method_obj = None
        self._in_params_proto = None
        if not self._com_init:
            return
        try:
            import comtypes

            comtypes.CoUninitialize()
        except Exception:
            pass
        finally:
            self._com_init = False

    def _connect_on_worker(self) -> bool:
        if self._svc is not None:
            return True
        from winbar.services.diagnostics import hresult_name, log_warning_ratelimited

        try:
            import comtypes.client

            self._init_com_on_worker()
            locator = comtypes.client.CreateObject("WbemScripting.SWbemLocator")
            self._svc = locator.ConnectServer(".", "root\\WMI")
            return True
        except Exception as exc:
            log_warning_ratelimited(
                "wmi_connect",
                "WMI brightness connect failed: %s (%s)",
                hresult_name(exc) or type(exc).__name__,
                exc,
                interval_s=120.0,
            )
            self._svc = None
            return False

    def _get_on_worker(self) -> int | None:
        from winbar.services.diagnostics import hresult_name, log_warning_ratelimited

        if not self._connect_on_worker() or self._svc is None:
            return None
        try:
            items = list(self._svc.ExecQuery("SELECT CurrentBrightness FROM WmiMonitorBrightness"))
            if not items:
                return None
            val = max(0, min(100, int(items[0].Properties_.Item("CurrentBrightness").Value)))
            self._last_good = val
            return val
        except Exception as exc:
            log_warning_ratelimited(
                "wmi_get",
                "WMI brightness query failed: %s (%s)",
                hresult_name(exc) or type(exc).__name__,
                exc,
                interval_s=120.0,
            )
            self._svc = None
            self._method_obj = None
            self._in_params_proto = None
            return None

    def _set_on_worker(self, val: int) -> bool:
        from winbar.services.diagnostics import hresult_name, log_warning_ratelimited

        if not self._connect_on_worker() or self._svc is None:
            return False
        try:
            if self._method_obj is None or self._in_params_proto is None:
                m_items = list(self._svc.ExecQuery("SELECT * FROM WmiMonitorBrightnessMethods"))
                if not m_items:
                    return False
                self._method_obj = m_items[0]
                self._in_params_proto = self._method_obj.Methods_.Item("WmiSetBrightness").InParameters

            params = self._in_params_proto.SpawnInstance_()
            params.Properties_.Item("Timeout").Value = 0
            params.Properties_.Item("Brightness").Value = val
            self._method_obj.ExecMethod_("WmiSetBrightness", params)
            self._last_good = val
            return True
        except Exception as exc:
            log_warning_ratelimited(
                "wmi_set",
                "WMI set brightness failed: %s (%s)",
                hresult_name(exc) or type(exc).__name__,
                exc,
                interval_s=60.0,
            )
            self._svc = None
            self._method_obj = None
            self._in_params_proto = None
            return False

    def _run_loop(self) -> None:
        try:
            while True:
                with self._cv:
                    while not self._stopped and self._pending_set is None and not self._get_waiters:
                        self._cv.wait()
                    if self._stopped and self._pending_set is None and not self._get_waiters:
                        return
                    target_set = self._pending_set
                    self._pending_set = None
                    set_waiters = self._set_waiters
                    self._set_waiters = []
                    get_waiters = self._get_waiters
                    self._get_waiters = []

                if target_set is not None:
                    ok = self._set_on_worker(target_set)
                    for ev, box in set_waiters:
                        box.append(ok)
                        ev.set()

                if get_waiters:
                    val = self._get_on_worker()
                    for ev, box in get_waiters:
                        box.append(val)
                        ev.set()
        finally:
            self._uninit_com_on_worker()

    def get(self) -> int | None:
        ev = threading.Event()
        box: list[int | None] = []
        with self._cv:
            if self._stopped:
                return self._last_good
            self._ensure_thread()
            self._get_waiters.append((ev, box))
            self._cv.notify()
        if ev.wait(self._timeout_s) and box:
            return box[0]
        return self._last_good

    def set(self, percent: int, wait: bool = False) -> bool:
        val = max(0, min(100, int(percent)))
        ev = threading.Event() if wait else None
        box: list[bool] = []
        with self._cv:
            if self._stopped:
                return False
            self._ensure_thread()
            self._pending_set = val
            if ev is not None:
                self._set_waiters.append((ev, box))
            self._cv.notify()
        if ev is not None:
            return bool(ev.wait(self._timeout_s) and box and box[0])
        return True

    def shutdown(self, timeout_s: float = 1.0) -> None:
        with self._cv:
            self._stopped = True
            t = self._thread
            self._cv.notify_all()
        if t is not None and t.is_alive() and t is not threading.current_thread():
            t.join(timeout=timeout_s)


_WMI_BRIGHTNESS = _WmiBrightness()


def get_brightness() -> int | None:
    return _WMI_BRIGHTNESS.get()


def set_brightness(percent: int) -> None:
    _WMI_BRIGHTNESS.set(percent)


def shutdown_brightness_worker() -> None:
    _WMI_BRIGHTNESS.shutdown()


# ---------------------------------------------------------------------------
# Wi-Fi / Network
# ---------------------------------------------------------------------------
@dataclass(frozen=True)
class NetworkStatus:
    connected: bool = False
    kind: str = "wifi"  # "wifi" | "ethernet" | "none"
    ssid: str = ""
    signal: int = 0
    local_ip: str = ""
    detail: str = ""


def get_local_ip() -> str:
    """Return active LAN IPv4 address via psutil without opening external sockets."""
    try:
        import psutil

        stats = psutil.net_if_stats()
        addrs = psutil.net_if_addrs()
        for iface, st in stats.items():
            low = iface.lower()
            if not st.isup or "loopback" in low or "virtual" in low:
                continue
            for a in addrs.get(iface, []):
                if (
                    a.family == socket.AF_INET
                    and a.address
                    and not a.address.startswith("169.254.")
                    and a.address != "127.0.0.1"
                ):
                    return a.address
    except Exception:
        pass
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.connect(("8.8.8.8", 80))
            return s.getsockname()[0]
    except Exception:
        return ""


def get_network_status() -> NetworkStatus:
    from winbar.services.native_wifi import query_wifi, ethernet_ip
    wifi = query_wifi()
    if wifi.connected:
        return NetworkStatus(True, "wifi", wifi.ssid or "Wi-Fi", wifi.signal, get_local_ip(), wifi.message)
    try:
        wired = ethernet_ip()
    except OSError:
        wired = ""
    if wired:
        return NetworkStatus(True, "ethernet", "Ethernet", 100, wired, wifi.message)
    return NetworkStatus(connected=False, kind="none", detail=wifi.message)


class WifiNetworks(list):
    def __init__(self, networks=(), message=""):
        super().__init__(networks)
        self.message = message


def list_wifi_networks() -> list[tuple[str, int]]:
    from winbar.services.native_wifi import query_wifi
    result = query_wifi(include_networks=True)
    return WifiNetworks(result.networks, result.message if result.status in ("permission", "unavailable") else "")


def connect_wifi(ssid: str, password: str | None = None) -> tuple[bool, str]:
    """Connect to a Wi-Fi network via Win32 Native Wi-Fi (WlanConnect) and verify association."""
    from winbar.services.native_wifi import connect_wifi_native

    res = connect_wifi_native(ssid, password=password)
    return res.ok, res.message


# ---------------------------------------------------------------------------
# Input Language
# ---------------------------------------------------------------------------
LOCALE_SISO639LANGNAME = 0x00000059
WM_INPUTLANGCHANGEREQUEST = 0x0050
INPUTLANGCHANGE_FORWARD = 0x0002


def get_input_language() -> str:
    try:
        hwnd = user32.GetForegroundWindow()
        tid = user32.GetWindowThreadProcessId(hwnd, None) if hwnd else 0
        hkl = user32.GetKeyboardLayout(tid)
        if not hkl:
            return "A"
        lang_id = int(hkl) & 0xFFFF
        buf = ctypes.create_unicode_buffer(16)
        if kernel32.GetLocaleInfoW(lang_id, LOCALE_SISO639LANGNAME, buf, 16):
            code = buf.value.upper()
            return "A" if code == "EN" else (code[:2] or "A")
    except (OSError, ValueError, TypeError) as exc:
        logging.debug("get_input_language failed: %s", exc)
    return "A"


def get_installed_layout_count() -> int:
    try:
        user32.GetKeyboardLayoutList.argtypes = [ctypes.c_int, ctypes.c_void_p]
        user32.GetKeyboardLayoutList.restype = ctypes.c_int
        return max(0, int(user32.GetKeyboardLayoutList(0, None)))
    except (OSError, ValueError) as exc:
        logging.debug("get_installed_layout_count failed: %s", exc)
        return 1


def cycle_input_language() -> bool:
    """Cycle keyboard layout; returns False if only one layout is installed."""
    if get_installed_layout_count() <= 1:
        return False
    try:
        hwnd = user32.GetForegroundWindow()
        if hwnd:
            user32.PostMessageW(hwnd, WM_INPUTLANGCHANGEREQUEST, INPUTLANGCHANGE_FORWARD, 0)
            return True
    except (OSError, ValueError) as exc:
        logging.debug("cycle_input_language failed: %s", exc)
    return False


# ---------------------------------------------------------------------------
# Windows Do Not Disturb / Notifications Toggle (Registry ToastEnabled + Settings)
# ---------------------------------------------------------------------------
_NOTIF_KEY = r"Software\Microsoft\Windows\CurrentVersion\PushNotifications"


def get_dnd_state() -> bool:
    """Return True if Windows Toast notifications are suppressed (DND ON)."""
    try:
        import winreg

        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, _NOTIF_KEY, 0, winreg.KEY_READ) as key:
            val, _ = winreg.QueryValueEx(key, "ToastEnabled")
            return int(val) == 0
    except OSError:
        return False


def set_dnd_state(enabled: bool) -> bool:
    """Toggle Windows ToastEnabled flag cleanly; returns True on success."""
    try:
        import winreg

        with winreg.CreateKeyEx(winreg.HKEY_CURRENT_USER, _NOTIF_KEY, 0, winreg.KEY_SET_VALUE) as key:
            winreg.SetValueEx(key, "ToastEnabled", 0, winreg.REG_DWORD, 0 if enabled else 1)
            return True
    except OSError as exc:
        logging.warning("Failed to set ToastEnabled DND state: %s", exc)
        return False


# ---------------------------------------------------------------------------
# Media Controls (64-bit safe)
# ---------------------------------------------------------------------------
VK_MEDIA_NEXT_TRACK = 0xB0
VK_MEDIA_PREV_TRACK = 0xB1
VK_MEDIA_PLAY_PAUSE = 0xB3
KEYEVENTF_KEYUP = 0x0002


def send_media_key(vk: int) -> None:
    try:
        code = ctypes.c_ubyte(vk & 0xFF)
        user32.keybd_event(code, 0, 0, 0)
        user32.keybd_event(code, 0, KEYEVENTF_KEYUP, 0)
    except Exception:
        pass


# ---------------------------------------------------------------------------
# User & Power
# ---------------------------------------------------------------------------
_CACHED_AVATAR_PATH: str | None = None
_AVATAR_CHECKED = False


def get_username() -> str:
    return os.environ.get("USERNAME", "User")


def _get_current_user_sid() -> str | None:
    try:
        out = subprocess.check_output(
            ["whoami", "/user", "/fo", "csv", "/nh"],
            creationflags=CREATE_NO_WINDOW,
            timeout=2.0,
            text=True,
        ).strip()
        parts = out.split(",")
        if len(parts) >= 2:
            return parts[1].strip().strip('"')
    except Exception:
        pass
    return None


def get_user_avatar_path() -> str | None:
    """Return path to the user's Windows account picture (cached)."""
    global _CACHED_AVATAR_PATH, _AVATAR_CHECKED
    if _AVATAR_CHECKED:
        return _CACHED_AVATAR_PATH
    _AVATAR_CHECKED = True

    import winreg
    from pathlib import Path

    sid = _get_current_user_sid()
    if sid:
        try:
            key_path = rf"SOFTWARE\Microsoft\Windows\CurrentVersion\AccountPicture\Users\{sid}"
            with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, key_path, 0, winreg.KEY_READ) as key:
                for value_name in ("Image192", "Image240", "Image96", "Image448", "Image208", "Image64", "Image48", "Image40"):
                    try:
                        img_path, _ = winreg.QueryValueEx(key, value_name)
                        if isinstance(img_path, str) and Path(img_path).is_file():
                            _CACHED_AVATAR_PATH = img_path
                            return _CACHED_AVATAR_PATH
                    except OSError:
                        continue
        except OSError:
            pass

        pub_dir = Path(os.environ.get("PUBLIC", r"C:\Users\Public")) / "AccountPictures" / sid
        if pub_dir.is_dir():
            imgs = sorted(
                (p for p in pub_dir.iterdir() if p.suffix.lower() in (".jpg", ".jpeg", ".png")),
                key=lambda p: p.stat().st_size,
                reverse=True,
            )
            if imgs:
                _CACHED_AVATAR_PATH = str(imgs[0])
                return _CACHED_AVATAR_PATH

    return None


def open_windows_settings(uri: str) -> None:
    try:
        os.startfile(uri)  # type: ignore[attr-defined]
    except Exception:
        pass


def lock_workstation() -> None:
    try:
        user32.LockWorkStation()
    except Exception:
        pass


def sleep_pc() -> None:
    try:
        subprocess.Popen(
            ["rundll32.exe", "powrprof.dll,SetSuspendState", "0,1,0"],
            creationflags=CREATE_NO_WINDOW,
        )
    except Exception:
        pass


def restart_pc() -> None:
    try:
        subprocess.Popen(["shutdown", "/r", "/t", "0"], creationflags=CREATE_NO_WINDOW)
    except Exception:
        pass


def shutdown_pc() -> None:
    try:
        subprocess.Popen(["shutdown", "/s", "/t", "0"], creationflags=CREATE_NO_WINDOW)
    except Exception:
        pass


# ---------------------------------------------------------------------------
# Active Foreground App Name & Compact System Stats
# ---------------------------------------------------------------------------
_APP_NAME_MAP: dict[str, str] = {
    "code": "VS Code",
    "code - insiders": "VS Code",
    "chrome": "Chrome",
    "msedge": "Edge",
    "firefox": "Firefox",
    "brave": "Brave",
    "opera": "Opera",
    "explorer": "Explorer",
    "windowsterminal": "Terminal",
    "powershell": "PowerShell",
    "cmd": "Command Prompt",
    "spotify": "Spotify",
    "discord": "Discord",
    "telegram": "Telegram",
    "whatsapp": "WhatsApp",
    "slack": "Slack",
    "notion": "Notion",
    "figma": "Figma",
    "notepad": "Notepad",
    "applicationframehost": "Settings",
    "systemsettings": "Settings",
}

_LAST_APP_NAME = "Desktop"
_LAST_APP_HWND = 0
_OWN_PID = os.getpid()

# Prime psutil CPU baseline once so the first readout is never a fake 0%
try:
    import psutil as _ps_init
    _ps_init.cpu_percent(interval=None)
except Exception:
    pass


def get_active_app_info() -> tuple[str, int]:
    """Return (clean_name, hwnd) for the currently focused non-WinBar app."""
    global _LAST_APP_NAME, _LAST_APP_HWND
    try:
        hwnd = user32.GetForegroundWindow()
        if not hwnd:
            return _LAST_APP_NAME, _LAST_APP_HWND
        pid = wintypes.DWORD(0)
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        if not pid.value or pid.value == _OWN_PID:
            return _LAST_APP_NAME, _LAST_APP_HWND

        import psutil

        proc = psutil.Process(pid.value)
        raw = proc.name()
        stem = os.path.splitext(raw)[0].strip()
        if not stem or stem.lower() in ("searchhost", "shellexperiencehost", "startmenuexperiencehost"):
            return _LAST_APP_NAME, _LAST_APP_HWND
        mapped = _APP_NAME_MAP.get(stem.lower())
        if mapped:
            _LAST_APP_NAME = mapped
        else:
            _LAST_APP_NAME = stem[:18].replace("_", " ").strip().title() or "Desktop"
        _LAST_APP_HWND = int(hwnd)
        return _LAST_APP_NAME, _LAST_APP_HWND
    except Exception:
        return _LAST_APP_NAME, _LAST_APP_HWND


def get_active_app_name() -> str:
    return get_active_app_info()[0]


# Active Window actions (64-bit safe)
user32.ShowWindow.argtypes = [wintypes.HWND, ctypes.c_int]
user32.ShowWindow.restype = wintypes.BOOL
user32.IsZoomed.argtypes = [wintypes.HWND]
user32.IsZoomed.restype = wintypes.BOOL
user32.SetWindowPos.argtypes = [
    wintypes.HWND, wintypes.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wintypes.UINT
]
user32.SetWindowPos.restype = wintypes.BOOL
user32.GetWindowLongPtrW.argtypes = [wintypes.HWND, ctypes.c_int]
user32.GetWindowLongPtrW.restype = ctypes.c_ssize_t

SW_MINIMIZE = 6
SW_MAXIMIZE = 3
SW_RESTORE = 9
WM_CLOSE = 0x0010
GWL_EXSTYLE = -20
WS_EX_TOPMOST = 0x00000008
HWND_TOPMOST = wintypes.HWND(-1)
HWND_NOTOPMOST = wintypes.HWND(-2)
SWP_NOMOVE = 0x0002
SWP_NOSIZE = 0x0001
SWP_NOACTIVATE = 0x0010


def window_is_topmost(hwnd: int) -> bool:
    if not hwnd:
        return False
    try:
        return bool(user32.GetWindowLongPtrW(wintypes.HWND(hwnd), GWL_EXSTYLE) & WS_EX_TOPMOST)
    except Exception:
        return False


def window_action(hwnd: int, action: str) -> None:
    if not hwnd:
        return
    h = wintypes.HWND(hwnd)
    try:
        if action == "minimize":
            user32.ShowWindow(h, SW_MINIMIZE)
        elif action == "maximize":
            user32.ShowWindow(h, SW_RESTORE if user32.IsZoomed(h) else SW_MAXIMIZE)
        elif action == "topmost":
            top = window_is_topmost(hwnd)
            user32.SetWindowPos(h, HWND_NOTOPMOST if top else HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)
        elif action == "close":
            user32.PostMessageW(h, WM_CLOSE, 0, 0)
    except Exception as exc:
        logging.warning("Window action '%s' failed: %s", action, exc)


def open_task_manager() -> None:
    try:
        subprocess.Popen(["taskmgr.exe"], creationflags=CREATE_NO_WINDOW)
    except Exception:
        pass


_SHARED_NET_PREV: tuple[int, int, float] | None = None
_SHARED_NET_START: tuple[int, int] | None = None


def _sample_net_rates() -> tuple[float, float, int, int]:
    """Single shared counter returning (rx_bps, tx_bps, session_rx_bytes, session_tx_bytes)."""
    global _SHARED_NET_PREV, _SHARED_NET_START
    import psutil

    now = time.monotonic()
    net = psutil.net_io_counters()
    if not net:
        return 0.0, 0.0, 0, 0
    rx, tx = int(net.bytes_recv), int(net.bytes_sent)
    if _SHARED_NET_START is None:
        _SHARED_NET_START = (rx, tx)
    srx = max(0, rx - _SHARED_NET_START[0])
    stx = max(0, tx - _SHARED_NET_START[1])
    if _SHARED_NET_PREV is None:
        _SHARED_NET_PREV = (rx, tx, now)
        return 0.0, 0.0, srx, stx
    prx, ptx, pt = _SHARED_NET_PREV
    dt = max(0.2, now - pt)
    _SHARED_NET_PREV = (rx, tx, now)
    return max(0.0, (rx - prx) / dt), max(0.0, (tx - ptx) / dt), srx, stx


def _fmt_speed(bps: float) -> str:
    if bps >= 1024 * 1024:
        return f"{bps / (1024 * 1024):.1f}M"
    if bps >= 1024:
        return f"{bps / 1024:.0f}K"
    return f"{bps:.0f}B"


_LAST_CPU_PCT: int = 0


def _sample_cpu_percent() -> int:
    global _LAST_CPU_PCT
    import psutil

    val = int(round(psutil.cpu_percent(interval=None)))
    # psutil returns 0.0 when queried twice within milliseconds; keep last valid sample.
    if val > 0 or _LAST_CPU_PCT == 0:
        _LAST_CPU_PCT = val
    return _LAST_CPU_PCT


def get_system_stats_text() -> str:
    """Return compact live CPU % · RAM % string."""
    try:
        import psutil

        cpu = _sample_cpu_percent()
        ram = int(round(psutil.virtual_memory().percent))
        return f"CPU {cpu}%  RAM {ram}%"
    except Exception:
        return "CPU --%  RAM --%"


def get_system_stats_detail() -> dict:
    """Return detailed CPU, RAM, and multi-drive storage stats for the popover."""
    try:
        import psutil

        cpu = _sample_cpu_percent()
        vm = psutil.virtual_memory()
        drives: list[tuple[str, str, float]] = []
        tot_bytes = 0
        used_bytes = 0
        seen_devs: set[str] = set()
        for part in psutil.disk_partitions(all=False):
            if "cdrom" in (part.opts or "").lower() or not part.fstype:
                continue
            dev_key = part.mountpoint.rstrip("\\").upper()
            if dev_key in seen_devs:
                continue
            seen_devs.add(dev_key)
            try:
                du = psutil.disk_usage(part.mountpoint)
                if du.total <= 0:
                    continue
                tot_bytes += du.total
                used_bytes += du.used
                drives.append((dev_key, f"{du.free / (1024**3):.1f} GB free of {du.total / (1024**3):.0f} GB", float(du.percent)))
            except Exception:
                continue
        if not drives:
            drive = os.environ.get("SystemDrive", "C:") + "\\"
            du = psutil.disk_usage(drive)
            tot_bytes = du.total
            used_bytes = du.used
            drives.append((drive.rstrip("\\"), f"{du.free / (1024**3):.1f} GB free of {du.total / (1024**3):.0f} GB", float(du.percent)))
        total_pct = (used_bytes / tot_bytes * 100.0) if tot_bytes > 0 else 0.0
        primary_txt = f"{drives[0][1]} ({drives[0][0]})"
        return {
            "cpu": f"{cpu}%",
            "ram": f"{int(round(vm.percent))}%  ({vm.used / (1024**3):.1f} / {vm.total / (1024**3):.1f} GB)",
            "disk": primary_txt,
            "disk_pct": round(total_pct, 1),
            "drives": drives,
            "procs": str(len(psutil.pids())),
        }
    except Exception:
        return {"cpu": "--", "ram": "--", "disk": "--", "disk_pct": 0.0, "drives": [], "procs": "--"}


def get_network_traffic_detail() -> tuple[str, dict[str, str]]:
    """Return (short_bar_text, detail_dict)."""
    try:
        rx_bps, tx_bps, srx, stx = _sample_net_rates()
        bar = f"↓{_fmt_speed(rx_bps)}  ↑{_fmt_speed(tx_bps)}"
        detail = {
            "down": f"{_fmt_speed(rx_bps)}/s",
            "up": f"{_fmt_speed(tx_bps)}/s",
            "session_rx": format_bytes(srx),
            "session_tx": format_bytes(stx),
            "ip": get_local_ip() or "Unavailable",
        }
        return bar, detail
    except Exception:
        return "↓0K  ↑0K", {"down": "0B/s", "up": "0B/s", "session_rx": "0 B", "session_tx": "0 B", "ip": "--"}


# ---------------------------------------------------------------------------
# macOS-Style Privacy Dots (Microphone = orange, Camera = green)
# ---------------------------------------------------------------------------
def _consent_store_active(capability: str) -> bool:
    """Return True if any packaged or unpackaged app is actively using `capability`."""
    import winreg

    base = rf"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{capability}"
    for sub in (base, base + r"\NonPackaged"):
        try:
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, sub, 0, winreg.KEY_READ) as root:
                i = 0
                while True:
                    try:
                        name = winreg.EnumKey(root, i)
                        i += 1
                    except OSError:
                        break
                    if name == "NonPackaged":
                        continue
                    try:
                        with winreg.OpenKey(root, name, 0, winreg.KEY_READ) as app_key:
                            stop, _ = winreg.QueryValueEx(app_key, "LastUsedTimeStop")
                            start, _ = winreg.QueryValueEx(app_key, "LastUsedTimeStart")
                            if int(start) > 0 and int(stop) == 0:
                                return True
                    except OSError:
                        continue
        except OSError:
            continue
    return False


def get_privacy_indicators() -> tuple[bool, bool]:
    """Return (mic_active, camera_active)."""
    try:
        return _consent_store_active("microphone"), _consent_store_active("webcam")
    except Exception:
        return False, False


# ---------------------------------------------------------------------------
# Keep Awake / Caffeine (SetThreadExecutionState)
# ---------------------------------------------------------------------------
ES_CONTINUOUS = 0x80000000
ES_SYSTEM_REQUIRED = 0x00000001
ES_DISPLAY_REQUIRED = 0x00000002

kernel32.SetThreadExecutionState.argtypes = [wintypes.DWORD]
kernel32.SetThreadExecutionState.restype = wintypes.DWORD


def set_keep_awake(enabled: bool) -> None:
    """Prevent display sleep while enabled."""
    try:
        flags = (ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED) if enabled else ES_CONTINUOUS
        kernel32.SetThreadExecutionState(flags)
    except Exception:
        pass


# ---------------------------------------------------------------------------
# Per-App Audio Sessions (pycaw mixer)
# ---------------------------------------------------------------------------
def _clean_audio_name(raw_name: str) -> str:
    stem = os.path.splitext(raw_name)[0].strip().strip(".")
    low = stem.lower()
    if low in _APP_NAME_MAP:
        return _APP_NAME_MAP[low]
    if "microsoft.media" in low or "zunemusic" in low:
        return "Media Player"
    if "zunevideo" in low:
        return "Movies & TV"
    if "shellexperience" in low:
        return "Windows Shell"
    if "." in stem:
        # Take the cleanest segment instead of leaving "Microsoft.Media."
        parts = [p for p in stem.split(".") if p and p.lower() != "microsoft"]
        if parts:
            stem = parts[-1]
    return stem[:16].replace("_", " ").strip().title() or "App"


def get_audio_sessions() -> list[tuple[str, int, int]]:
    """Return list of (app_display_name, pid, volume_percent) for active audio apps."""
    result: list[tuple[str, int, int]] = []
    try:
        from pycaw.pycaw import AudioUtilities

        seen_names: dict[str, tuple[str, int, int]] = {}
        for session in AudioUtilities.GetAllSessions():
            proc = session.Process
            if proc is None:
                continue
            pid = int(proc.pid)
            if pid == _OWN_PID:
                continue
            label = _clean_audio_name(proc.name())
            vol = max(0, min(100, int(round(session.SimpleAudioVolume.GetMasterVolume() * 100))))
            if label not in seen_names:
                seen_names[label] = (label, pid, vol)
        result = list(seen_names.values())
    except Exception as exc:
        logging.debug("get_audio_sessions failed: %s", exc)
    return result[:6]


def set_app_session_volume(pid: int, percent: int) -> None:
    try:
        from pycaw.pycaw import AudioUtilities

        clamped = max(0.0, min(1.0, percent / 100.0))
        for session in AudioUtilities.GetAllSessions():
            if session.Process is not None and int(session.Process.pid) == pid:
                session.SimpleAudioVolume.SetMasterVolume(clamped, None)
                return
    except Exception:
        pass


# ---------------------------------------------------------------------------
# Spotlight Start Menu Index & Safe Inline Math Evaluator
# ---------------------------------------------------------------------------
_APP_INDEX: list[tuple[str, str]] | None = None


def _ensure_app_index() -> list[tuple[str, str]]:
    global _APP_INDEX
    if _APP_INDEX is not None:
        return _APP_INDEX
    from pathlib import Path

    entries: list[tuple[str, str]] = []
    seen_names: set[str] = set()
    roots = [
        Path(os.environ.get("PROGRAMDATA", r"C:\ProgramData")) / "Microsoft/Windows/Start Menu/Programs",
        Path(os.environ.get("APPDATA", "")) / "Microsoft/Windows/Start Menu/Programs",
    ]
    for root in roots:
        if not root.exists():
            continue
        try:
            for lnk in root.rglob("*.lnk"):
                name = lnk.stem.strip()
                key = name.lower()
                if not name or key in seen_names or "uninstall" in key:
                    continue
                seen_names.add(key)
                entries.append((name, str(lnk)))
        except Exception:
            continue
    entries.sort(key=lambda x: x[0].lower())
    _APP_INDEX = entries
    return _APP_INDEX


def search_start_menu_apps(query: str, limit: int = 5) -> list[tuple[str, str]]:
    q = query.strip().lower()
    if not q:
        return []
    index = _ensure_app_index()
    prefix = [(n, p) for n, p in index if n.lower().startswith(q)]
    contains = [(n, p) for n, p in index if q in n.lower() and not n.lower().startswith(q)]
    return (prefix + contains)[:limit]


def eval_math_expression(expr: str) -> str | None:
    """Safely evaluate simple arithmetic expressions like '480 * 1.18' -> '566.4'."""
    import ast
    import operator

    s = expr.strip()
    if not s or not any(ch.isdigit() for ch in s) or not any(op in s for op in "+-*/%^()"):
        return None
    if len(s) > 64:
        return None

    ops = {
        ast.Add: operator.add,
        ast.Sub: operator.sub,
        ast.Mult: operator.mul,
        ast.Div: operator.truediv,
        ast.FloorDiv: operator.floordiv,
        ast.Mod: operator.mod,
        ast.Pow: operator.pow,
        ast.USub: operator.neg,
        ast.UAdd: operator.pos,
    }

    def _eval(node):
        if isinstance(node, ast.Constant) and isinstance(node.value, (int, float)):
            return node.value
        if isinstance(node, ast.BinOp) and type(node.op) in ops:
            if isinstance(node.op, ast.Pow) and isinstance(node.right, ast.Constant) and abs(node.right.value) > 100:
                raise ValueError("Exponent too large")
            return ops[type(node.op)](_eval(node.left), _eval(node.right))
        if isinstance(node, ast.UnaryOp) and type(node.op) in ops:
            return ops[type(node.op)](_eval(node.operand))
        raise ValueError("Unsupported syntax")

    try:
        tree = ast.parse(s.replace("^", "**"), mode="eval")
        res = _eval(tree.body)
        if isinstance(res, float):
            if res.is_integer():
                return str(int(res))
            return f"{res:.6g}"
        return str(res)
    except Exception:
        return None


# ---------------------------------------------------------------------------
# Recycle Bin (SHQueryRecycleBinW / SHEmptyRecycleBinW)
# ---------------------------------------------------------------------------
class SHQUERYRBINFO(ctypes.Structure):
    _fields_ = [
        ("cbSize", wintypes.DWORD),
        ("i64Size", ctypes.c_int64),
        ("i64NumItems", ctypes.c_int64),
    ]


_shell32 = ctypes.WinDLL("shell32")
_shell32.SHQueryRecycleBinW.argtypes = [wintypes.LPCWSTR, ctypes.POINTER(SHQUERYRBINFO)]
_shell32.SHQueryRecycleBinW.restype = ctypes.c_long
_shell32.SHEmptyRecycleBinW.argtypes = [wintypes.HWND, wintypes.LPCWSTR, wintypes.DWORD]
_shell32.SHEmptyRecycleBinW.restype = ctypes.c_long


def get_recycle_bin_info() -> tuple[int, int]:
    """Return (item_count, total_bytes)."""
    try:
        info = SHQUERYRBINFO()
        info.cbSize = ctypes.sizeof(SHQUERYRBINFO)
        if _shell32.SHQueryRecycleBinW(None, ctypes.byref(info)) == 0:
            return int(max(0, info.i64NumItems)), int(max(0, info.i64Size))
    except Exception:
        pass
    return 0, 0


def empty_recycle_bin() -> None:
    try:
        # SHERB_NOCONFIRMATION (1) | SHERB_NOPROGRESSUI (2) | SHERB_NOSOUND (4)
        _shell32.SHEmptyRecycleBinW(None, None, 0x00000007)
    except Exception:
        pass


def format_bytes(size: int) -> str:
    val = float(max(0, size))
    for unit in ("B", "KB", "MB", "GB", "TB"):
        if val < 1024.0 or unit == "TB":
            return f"{val:.0f} {unit}" if unit == "B" else f"{val:.1f} {unit}"
        val /= 1024.0
    return "0 B"


# ---------------------------------------------------------------------------
# Key Locks (Caps Lock / Num Lock)
# ---------------------------------------------------------------------------
user32.GetKeyState.argtypes = [ctypes.c_int]
user32.GetKeyState.restype = ctypes.c_short
VK_CAPITAL = 0x14
VK_NUMLOCK = 0x90


def get_key_locks() -> tuple[bool, bool]:
    """Return (caps_on, num_on)."""
    try:
        return bool(user32.GetKeyState(VK_CAPITAL) & 1), bool(user32.GetKeyState(VK_NUMLOCK) & 1)
    except Exception:
        return False, False


# ---------------------------------------------------------------------------
# Network Traffic (separate ↓ / ↑ live throughput string)
# ---------------------------------------------------------------------------
def get_network_traffic_text() -> str:
    return get_network_traffic_detail()[0]


# ---------------------------------------------------------------------------
# Windows Power Plans (powercfg)
# ---------------------------------------------------------------------------
def get_power_plans() -> list[tuple[str, str, bool]]:
    """Return list of (guid, name, is_active)."""
    plans: list[tuple[str, str, bool]] = []
    try:
        out = subprocess.check_output(
            ["powercfg", "/list"],
            creationflags=CREATE_NO_WINDOW,
            timeout=2.5,
            text=True,
            errors="ignore",
        )
        for line in out.splitlines():
            m = re.search(r"Power Scheme GUID:\s*([0-9a-fA-F-]+)\s*\(([^)]+)\)\s*(\*?)", line)
            if m:
                plans.append((m.group(1), m.group(2).strip(), m.group(3) == "*"))
    except Exception:
        pass
    return plans


def set_power_plan(guid: str) -> None:
    if not guid:
        return
    try:
        subprocess.Popen(
            ["powercfg", "/setactive", guid],
            creationflags=CREATE_NO_WINDOW,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
    except Exception:
        pass


# ---------------------------------------------------------------------------
# Weather (wttr.in lightweight JSON — zero API keys needed)
# ---------------------------------------------------------------------------
def load_cached_weather(unit: str = "C") -> tuple[str, str]:
    try:
        if WEATHER_CACHE_FILE.exists():
            data = json.loads(WEATHER_CACHE_FILE.read_text(encoding="utf-8"))
            temp, detail = _format_weather(data, unit)
            age_sec = max(0.0, time.time() - WEATHER_CACHE_FILE.stat().st_mtime)
            if age_sec >= 3600:
                age_txt = f"{int(age_sec // 3600)}h ago"
            elif age_sec >= 120:
                age_txt = f"{int(age_sec // 60)}m ago"
            else:
                age_txt = "just now"
            return temp, f"{detail} · Updated {age_txt}"
    except Exception as exc:
        logging.debug("load_cached_weather failed: %s", exc)
    return "--°", "Loading weather…"


def _format_weather(data: dict, unit: str = "C") -> tuple[str, str]:
    cur = data["current_condition"][0]
    if unit.upper() == "F":
        temp = cur.get("temp_F", "--")
        feels = cur.get("FeelsLikeF", temp)
        u_lbl = "°F"
    else:
        temp = cur.get("temp_C", "--")
        feels = cur.get("FeelsLikeC", temp)
        u_lbl = "°C"
    hum = cur.get("humidity", "--")
    desc = cur.get("weatherDesc", [{}])[0].get("value", "").strip()
    area = data.get("nearest_area", [{}])[0].get("areaName", [{}])[0].get("value", "")
    detail = f"{area}: {desc} · Feels {feels}{u_lbl} · Humidity {hum}%" if area else f"{desc} · Feels {feels}{u_lbl}"
    return f"{temp}°", detail


def get_weather_summary(unit: str = "C") -> tuple[str, str]:
    """Fetch & locally cache weather from wttr.in (zero API keys)."""
    try:
        import urllib.request

        req = urllib.request.Request(
            "https://wttr.in/?format=j1",
            headers={"User-Agent": "WinBar/1.0"},
        )
        with urllib.request.urlopen(req, timeout=4.5) as resp:
            data = json.loads(resp.read().decode("utf-8", errors="ignore"))
        try:
            CACHE_DIR.mkdir(parents=True, exist_ok=True)
            WEATHER_CACHE_FILE.write_text(json.dumps(data), encoding="utf-8")
        except Exception:
            pass
        return _format_weather(data, unit)
    except Exception as exc:
        logging.debug("Weather fetch failed: %s", exc)
        return load_cached_weather(unit)


# ---------------------------------------------------------------------------
# Screenshot / Snip Helpers
# ---------------------------------------------------------------------------
def launch_snip(mode: str = "region") -> None:
    try:
        if mode == "region":
            open_windows_settings("ms-screenclip:")
        elif mode == "record":
            open_windows_settings("ms-screensketch:")
        elif mode == "snipping":
            subprocess.Popen(["SnippingTool.exe"], creationflags=CREATE_NO_WINDOW)
        elif mode == "projection":
            subprocess.Popen(["DisplaySwitch.exe"], creationflags=CREATE_NO_WINDOW)
    except OSError as exc:
        logging.debug("launch_snip(%s) failed: %s", mode, exc)


# ---------------------------------------------------------------------------
# Bluetooth & Radio (re-exported from winbar.services.radio_service)
# ---------------------------------------------------------------------------
from winbar.services.radio_service import (  # noqa: E402, F401
    BluetoothDevice,
    BluetoothStatus,
    RadioResult,
    _RADIO_LOCKS,
    _bt_kind_from_cod,
    get_bluetooth_status,
    set_bluetooth_enabled,
    set_radio_enabled,
    set_wifi_enabled,
    toggle_radio,
)


def get_night_light_state() -> bool | None:
    """Read Windows 11 Night Light state from CloudStore registry bytes (None if unavailable)."""
    key_path = (
        r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current"
        r"\default$windows.data.bluelightreduction.bluelightreductionstate"
        r"\windows.data.bluelightreduction.bluelightreductionstate"
    )
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key_path) as k:
            data, _ = winreg.QueryValueEx(k, "Data")
        if isinstance(data, (bytes, bytearray)) and len(data) > 18:
            # Windows 10/11 CloudStore binary format: byte 18 is 0x15 when enabled, 0x13 when disabled
            if data[18] == 0x15:
                return True
            if data[18] == 0x13:
                return False
    except (OSError, ValueError, TypeError) as exc:
        logging.debug("get_night_light_state failed: %s", exc)
    return None


def set_night_light_state(enable: bool) -> bool | None:
    """Toggle Windows 10/11 Night Light directly via CloudStore registry bytes; returns verified state or None."""
    key_path = (
        r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current"
        r"\default$windows.data.bluelightreduction.bluelightreductionstate"
        r"\windows.data.bluelightreduction.bluelightreductionstate"
    )
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key_path, 0, winreg.KEY_READ | winreg.KEY_SET_VALUE) as k:
            raw, reg_type = winreg.QueryValueEx(k, "Data")
            if not isinstance(raw, (bytes, bytearray)) or len(raw) < 25:
                return None
            buf = bytearray(raw)
            currently_on = buf[18] == 0x15
            if currently_on == enable:
                return enable
            if enable:
                buf[18] = 0x15
                if buf[23:25] != b"\x10\x00":
                    buf[23:23] = b"\x10\x00"
            else:
                buf[18] = 0x13
                if buf[23:25] == b"\x10\x00":
                    del buf[23:25]
            # Increment timestamp nibble so Windows Shell picks up the change immediately.
            buf[10] = (buf[10] + 1) & 0xFF
            winreg.SetValueEx(k, "Data", 0, reg_type, bytes(buf))
        return get_night_light_state()
    except (OSError, ValueError, TypeError) as exc:
        logging.warning("set_night_light_state(%s) failed: %s", enable, exc)
        return None


def toggle_night_light() -> bool | None:
    cur = get_night_light_state()
    if cur is None:
        return None
    return set_night_light_state(not cur)


def list_audio_output_devices() -> list[tuple[str, bool]]:
    """Return connected audio output devices as [(description, is_default)] via QtMultimedia."""
    try:
        from PyQt6.QtMultimedia import QMediaDevices

        default_dev = QMediaDevices.defaultAudioOutput()
        default_id = default_dev.id() if not default_dev.isNull() else b""
        out: list[tuple[str, bool]] = []
        seen: set[bytes] = set()
        for dev in QMediaDevices.audioOutputs():
            if dev.isNull():
                continue
            did = dev.id()
            if did in seen:
                continue
            seen.add(did)
            desc = (dev.description() or "Audio Output").strip()
            out.append((desc, bool(default_id and did == default_id)))
        return sorted(out, key=lambda x: (not x[1], x[0].lower()))
    except Exception as exc:
        logging.debug("list_audio_output_devices failed: %s", exc)
        return []

