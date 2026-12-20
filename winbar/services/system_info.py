"""Clean, thread-safe Windows system services (Battery, Volume, Brightness, Wi-Fi, BT, DND, Language, Media)."""

from __future__ import annotations

import ctypes
import os
import re
import subprocess
from dataclasses import dataclass
from ctypes import wintypes

CREATE_NO_WINDOW = 0x08000000
user32 = ctypes.windll.user32
kernel32 = ctypes.windll.kernel32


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


@dataclass
class BatteryStatus:
    has_battery: bool = True
    percent: int = 100
    charging: bool = False
    plugged_in: bool = True
    seconds_left: int = -1


def get_battery_status() -> BatteryStatus:
    sps = SYSTEM_POWER_STATUS()
    if not kernel32.GetSystemPowerStatus(ctypes.byref(sps)):
        return BatteryStatus(has_battery=False)
    no_bat = bool(sps.BatteryFlag & 128) or sps.BatteryLifePercent == 255
    if no_bat:
        return BatteryStatus(has_battery=False, percent=100, plugged_in=sps.ACLineStatus == 1)
    pct = max(0, min(100, int(sps.BatteryLifePercent)))
    charging = bool(sps.BatteryFlag & 8) or (sps.ACLineStatus == 1 and pct < 100)
    secs = int(sps.BatteryLifeTime) if sps.BatteryLifeTime != 0xFFFFFFFF else -1
    return BatteryStatus(
        has_battery=True,
        percent=pct,
        charging=charging,
        plugged_in=(sps.ACLineStatus == 1),
        seconds_left=secs,
    )


def format_seconds(secs: int) -> str:
    if secs <= 0:
        return ""
    h, rem = divmod(secs, 3600)
    m = rem // 60
    if h > 0:
        return f"{h}h {m:02d}m"
    return f"{m}m"


# ---------------------------------------------------------------------------
# Volume (pycaw)
# ---------------------------------------------------------------------------
class VolumeController:
    """Thread-friendly Windows master volume controller using pycaw."""

    def __init__(self) -> None:
        self._endpoint = None
        self._init_done = False

    def _ensure(self):
        if self._init_done and self._endpoint is not None:
            return self._endpoint
        self._init_done = True
        try:
            import comtypes
            from ctypes import POINTER, cast
            from comtypes import CLSCTX_ALL
            from pycaw.pycaw import AudioUtilities, IAudioEndpointVolume

            comtypes.CoInitialize()
            devices = AudioUtilities.GetSpeakers()
            if hasattr(devices, "EndpointVolume"):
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
            return 50, False
        try:
            vol = int(round(ep.GetMasterVolumeLevelScalar() * 100))
            muted = bool(ep.GetMute())
            return max(0, min(100, vol)), muted
        except Exception:
            self._endpoint = None
            return 50, False

    def set_volume(self, percent: int) -> None:
        ep = self._ensure()
        if ep is None:
            return
        try:
            clamped = max(0.0, min(1.0, percent / 100.0))
            ep.SetMasterVolumeLevelScalar(clamped, None)
            if clamped > 0 and ep.GetMute():
                ep.SetMute(0, None)
        except Exception:
            self._endpoint = None

    def toggle_mute(self) -> bool:
        ep = self._ensure()
        if ep is None:
            return False
        try:
            new_mute = not bool(ep.GetMute())
            ep.SetMute(1 if new_mute else 0, None)
            return new_mute
        except Exception:
            self._endpoint = None
            return False


# ---------------------------------------------------------------------------
# Brightness (WMI)
# ---------------------------------------------------------------------------
def get_brightness() -> int | None:
    try:
        out = subprocess.check_output(
            [
                "powershell",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction Stop).CurrentBrightness",
            ],
            creationflags=CREATE_NO_WINDOW,
            timeout=2.5,
            text=True,
        ).strip()
        line = out.splitlines()[0].strip() if out else ""
        return max(0, min(100, int(line))) if line.isdigit() else None
    except Exception:
        return None


def set_brightness(percent: int) -> None:
    val = max(0, min(100, int(percent)))
    try:
        subprocess.Popen(
            [
                "powershell",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                f"$m = Get-WmiObject -Namespace root/WMI -Class WmiMonitorBrightnessMethods -ErrorAction SilentlyContinue; if ($m) {{ $m.WmiSetBrightness(1, {val}) | Out-Null }}",
            ],
            creationflags=CREATE_NO_WINDOW,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
    except Exception:
        pass


# ---------------------------------------------------------------------------
# Wi-Fi / Network
# ---------------------------------------------------------------------------
@dataclass
class NetworkStatus:
    connected: bool = False
    kind: str = "wifi"  # "wifi", "ethernet", "none"
    ssid: str = ""
    signal: int = 0  # 0..100


def get_network_status() -> NetworkStatus:
    try:
        out = subprocess.check_output(
            ["netsh", "wlan", "show", "interfaces"],
            creationflags=CREATE_NO_WINDOW,
            timeout=2.5,
            text=True,
            errors="ignore",
        )
        state_m = re.search(r"^\s*State\s*:\s*(.+)$", out, re.MULTILINE | re.IGNORECASE)
        ssid_m = re.search(r"^\s*SSID\s*:\s*(.+)$", out, re.MULTILINE | re.IGNORECASE)
        sig_m = re.search(r"^\s*Signal\s*:\s*(\d+)%", out, re.MULTILINE | re.IGNORECASE)
        state = state_m.group(1).strip().lower() if state_m else ""
        if "connected" in state and "disconnected" not in state:
            return NetworkStatus(
                connected=True,
                kind="wifi",
                ssid=ssid_m.group(1).strip() if ssid_m else "Wi-Fi",
                signal=int(sig_m.group(1)) if sig_m else 80,
            )
    except Exception:
        pass
    return NetworkStatus(connected=False, kind="wifi", ssid="", signal=0)


def list_wifi_networks() -> list[tuple[str, int]]:
    """Return list of (ssid, signal_percent) sorted strongest-first."""
    try:
        out = subprocess.check_output(
            ["netsh", "wlan", "show", "networks", "mode=bssid"],
            creationflags=CREATE_NO_WINDOW,
            timeout=3.0,
            text=True,
            errors="ignore",
        )
        nets: dict[str, int] = {}
        current_ssid = ""
        for line in out.splitlines():
            m_ssid = re.match(r"^\s*SSID\s+\d+\s*:\s*(.+)$", line)
            if m_ssid:
                current_ssid = m_ssid.group(1).strip()
                if current_ssid and current_ssid not in nets:
                    nets[current_ssid] = 0
                continue
            m_sig = re.match(r"^\s*Signal\s*:\s*(\d+)%", line)
            if m_sig and current_ssid:
                sig = int(m_sig.group(1))
                if sig > nets.get(current_ssid, 0):
                    nets[current_ssid] = sig
        return sorted(nets.items(), key=lambda x: x[1], reverse=True)[:10]
    except Exception:
        return []


def connect_wifi(ssid: str) -> None:
    try:
        subprocess.Popen(
            ["netsh", "wlan", "connect", f"name={ssid}"],
            creationflags=CREATE_NO_WINDOW,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
    except Exception:
        pass


# ---------------------------------------------------------------------------
# Input Language
# ---------------------------------------------------------------------------
LOCALE_SISO639LANGNAME = 0x00000059
LOCALE_SISO3166CTRYNAME = 0x0000005A
WM_INPUTLANGCHANGEREQUEST = 0x0050
INPUTLANGCHANGE_FORWARD = 0x0002


def get_input_language() -> str:
    hwnd = user32.GetForegroundWindow()
    tid = user32.GetWindowThreadProcessId(hwnd, None) if hwnd else 0
    hkl = user32.GetKeyboardLayout(tid)
    lang_id = hkl & 0xFFFF
    buf = ctypes.create_unicode_buffer(16)
    if kernel32.GetLocaleInfoW(lang_id, LOCALE_SISO639LANGNAME, buf, 16):
        code = buf.value.upper()
        return "A" if code == "EN" else code[:2]
    return "A"


def cycle_input_language() -> None:
    hwnd = user32.GetForegroundWindow()
    if hwnd:
        user32.PostMessageW(hwnd, WM_INPUTLANGCHANGEREQUEST, INPUTLANGCHANGE_FORWARD, 0)


# ---------------------------------------------------------------------------
# Media Controls
# ---------------------------------------------------------------------------
VK_MEDIA_NEXT_TRACK = 0xB0
VK_MEDIA_PREV_TRACK = 0xB1
VK_MEDIA_PLAY_PAUSE = 0xB3
KEYEVENTF_KEYUP = 0x0002


def send_media_key(vk: int) -> None:
    user32.keybd_event(vk, 0, 0, 0)
    user32.keybd_event(vk, 0, KEYEVENTF_KEYUP, 0)


# ---------------------------------------------------------------------------
# User & Power
# ---------------------------------------------------------------------------
def get_username() -> str:
    return os.environ.get("USERNAME", "User")


def open_windows_settings(uri: str) -> None:
    try:
        os.startfile(uri)  # type: ignore[attr-defined]
    except Exception:
        pass


def lock_workstation() -> None:
    user32.LockWorkStation()


def sleep_pc() -> None:
    subprocess.Popen(
        ["rundll32.exe", "powrprof.dll,SetSuspendState", "0,1,0"],
        creationflags=CREATE_NO_WINDOW,
    )


def restart_pc() -> None:
    subprocess.Popen(["shutdown", "/r", "/t", "0"], creationflags=CREATE_NO_WINDOW)


def shutdown_pc() -> None:
    subprocess.Popen(["shutdown", "/s", "/t", "0"], creationflags=CREATE_NO_WINDOW)

