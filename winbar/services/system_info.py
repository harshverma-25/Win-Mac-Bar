"""Clean, crash-proof, 64-bit safe Windows system services."""

from __future__ import annotations

import ctypes
import os
import re
import subprocess
from ctypes import wintypes
from dataclasses import dataclass

CREATE_NO_WINDOW = 0x08000000
user32 = ctypes.windll.user32
kernel32 = ctypes.windll.kernel32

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
    except Exception:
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
                try:
                    comtypes.CoInitialize()
                except Exception:
                    pass
                self._com_initialized = True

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
            timeout=3.0,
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
                f"$m = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction SilentlyContinue; if ($m) {{ Invoke-CimMethod -InputObject $m -MethodName WmiSetBrightness -Arguments @{{Timeout=1; Brightness={val}}} | Out-Null }}",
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
@dataclass(frozen=True)
class NetworkStatus:
    connected: bool = False
    kind: str = "wifi"
    ssid: str = ""
    signal: int = 0


def get_network_status() -> NetworkStatus:
    try:
        out = subprocess.check_output(
            ["netsh", "wlan", "show", "interfaces"],
            creationflags=CREATE_NO_WINDOW,
            timeout=3.0,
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
    try:
        out = subprocess.check_output(
            ["netsh", "wlan", "show", "networks", "mode=bssid"],
            creationflags=CREATE_NO_WINDOW,
            timeout=3.5,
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
    if not ssid:
        return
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
    except Exception:
        pass
    return "A"


def cycle_input_language() -> None:
    try:
        hwnd = user32.GetForegroundWindow()
        if hwnd:
            user32.PostMessageW(hwnd, WM_INPUTLANGCHANGEREQUEST, INPUTLANGCHANGE_FORWARD, 0)
    except Exception:
        pass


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
_OWN_PID = os.getpid()


def get_active_app_name() -> str:
    """Return a clean short display name for the currently focused Windows app."""
    global _LAST_APP_NAME
    try:
        hwnd = user32.GetForegroundWindow()
        if not hwnd:
            return _LAST_APP_NAME
        pid = wintypes.DWORD(0)
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        if not pid.value or pid.value == _OWN_PID:
            return _LAST_APP_NAME

        import psutil

        proc = psutil.Process(pid.value)
        raw = proc.name()
        stem = os.path.splitext(raw)[0].strip()
        if not stem or stem.lower() in ("searchhost", "shellexperiencehost", "startmenuexperiencehost"):
            return _LAST_APP_NAME
        mapped = _APP_NAME_MAP.get(stem.lower())
        if mapped:
            _LAST_APP_NAME = mapped
        else:
            _LAST_APP_NAME = stem[:18].replace("_", " ").strip().title() or "Desktop"
        return _LAST_APP_NAME
    except Exception:
        return _LAST_APP_NAME


_NET_PREV_BYTES: tuple[int, int, float] | None = None


def get_system_stats_text() -> str:
    """Return compact live CPU % · RAM % · download speed string."""
    global _NET_PREV_BYTES
    try:
        import time
        import psutil

        cpu = int(round(psutil.cpu_percent(interval=None)))
        ram = int(round(psutil.virtual_memory().percent))
        now = time.monotonic()
        net = psutil.net_io_counters()
        rx = net.bytes_recv if net else 0
        speed_txt = ""
        if _NET_PREV_BYTES is not None:
            prev_rx, _, prev_t = _NET_PREV_BYTES
            dt = max(0.1, now - prev_t)
            bps = max(0.0, (rx - prev_rx) / dt)
            if bps >= 1024 * 1024:
                speed_txt = f"  ↓{bps / (1024 * 1024):.1f}M/s"
            elif bps >= 1024:
                speed_txt = f"  ↓{bps / 1024:.0f}K/s"
        _NET_PREV_BYTES = (rx, net.bytes_sent if net else 0, now)
        return f"CPU {cpu}%  RAM {ram}%{speed_txt}"
    except Exception:
        return "CPU --%  RAM --%"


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
def get_audio_sessions() -> list[tuple[str, int, int]]:
    """Return list of (app_display_name, pid, volume_percent) for active audio apps."""
    result: list[tuple[str, int, int]] = []
    try:
        from pycaw.pycaw import AudioUtilities

        seen: set[int] = set()
        for session in AudioUtilities.GetAllSessions():
            proc = session.Process
            if proc is None:
                continue
            pid = int(proc.pid)
            if pid in seen or pid == _OWN_PID:
                continue
            seen.add(pid)
            name = os.path.splitext(proc.name())[0]
            label = _APP_NAME_MAP.get(name.lower(), name[:16].title())
            vol = int(round(session.SimpleAudioVolume.GetMasterVolume() * 100))
            result.append((label, pid, max(0, min(100, vol))))
    except Exception:
        pass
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


_shell32 = ctypes.windll.shell32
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
_TRAFFIC_PREV: tuple[int, int, float] | None = None


def get_network_traffic_text() -> str:
    global _TRAFFIC_PREV
    try:
        import time
        import psutil

        now = time.monotonic()
        net = psutil.net_io_counters()
        if not net:
            return "↓0K  ↑0K"
        rx, tx = int(net.bytes_recv), int(net.bytes_sent)
        if _TRAFFIC_PREV is None:
            _TRAFFIC_PREV = (rx, tx, now)
            return "↓0K  ↑0K"
        prx, ptx, pt = _TRAFFIC_PREV
        dt = max(0.2, now - pt)
        _TRAFFIC_PREV = (rx, tx, now)

        def _fmt(bps: float) -> str:
            bps = max(0.0, bps)
            if bps >= 1024 * 1024:
                return f"{bps / (1024 * 1024):.1f}M"
            if bps >= 1024:
                return f"{bps / 1024:.0f}K"
            return f"{bps:.0f}B"

        return f"↓{_fmt((rx - prx) / dt)}  ↑{_fmt((tx - ptx) / dt)}"
    except Exception:
        return "↓0K  ↑0K"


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
def get_weather_summary() -> tuple[str, str]:
    """Return (short_temp_str, detail_str) e.g. ('24°', 'Clear · Feels 25° · Humidity 52%')."""
    try:
        import json
        import urllib.request

        req = urllib.request.Request(
            "https://wttr.in/?format=j1",
            headers={"User-Agent": "WinBar/1.0"},
        )
        with urllib.request.urlopen(req, timeout=4.0) as resp:
            data = json.loads(resp.read().decode("utf-8", errors="ignore"))
        cur = data["current_condition"][0]
        temp = cur.get("temp_C", "--")
        feels = cur.get("FeelsLikeC", temp)
        hum = cur.get("humidity", "--")
        desc = cur.get("weatherDesc", [{}])[0].get("value", "").strip()
        area = data.get("nearest_area", [{}])[0].get("areaName", [{}])[0].get("value", "")
        detail = f"{area}: {desc} · Feels {feels}°C · Humidity {hum}%" if area else f"{desc} · Feels {feels}°C"
        return f"{temp}°", detail
    except Exception:
        return "--°", "Weather unavailable"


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
    except Exception:
        pass
