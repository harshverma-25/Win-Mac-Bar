"""Bluetooth enumeration (Win32 bthprops.cpl) and WinRT radio toggling."""

from __future__ import annotations

import ctypes
import logging
import subprocess
import threading
from ctypes import wintypes
from dataclasses import dataclass

CREATE_NO_WINDOW = 0x08000000
_kernel32 = ctypes.WinDLL("kernel32")


@dataclass(frozen=True)
class BluetoothDevice:
    name: str
    address: int
    connected: bool
    kind: str  # "audio" | "phone" | "input" | "device"


@dataclass(frozen=True)
class BluetoothStatus:
    radio_on: bool = False
    devices: tuple[BluetoothDevice, ...] = ()
    adapter_present: bool = True

    @property
    def connected_names(self) -> list[str]:
        return [d.name for d in self.devices if d.connected]


@dataclass(frozen=True)
class RadioResult:
    ok: bool
    status: str  # "ok" | "denied" | "unavailable" | "busy" | "error"
    state: str = "unknown"  # "on" | "off" | "unknown"
    message: str = ""


_RADIO_LOCKS: dict[str, threading.Lock] = {
    "Bluetooth": threading.Lock(),
    "WiFi": threading.Lock(),
}


def _bt_kind_from_cod(cod: int) -> str:
    major = (cod >> 8) & 0x1F
    if major == 4:  # Audio/Video
        return "audio"
    if major == 2:  # Phone
        return "phone"
    if major == 5:  # Peripheral (mouse/keyboard)
        return "input"
    return "device"


def get_bluetooth_status() -> BluetoothStatus:
    """Fast (~1-3ms) Win32 Bluetooth radio & paired device query via bthprops.cpl."""
    try:
        bth = ctypes.WinDLL("bthprops.cpl")

        class _SYSTEMTIME(ctypes.Structure):
            _fields_ = [
                ("wYear", wintypes.WORD), ("wMonth", wintypes.WORD),
                ("wDayOfWeek", wintypes.WORD), ("wDay", wintypes.WORD),
                ("wHour", wintypes.WORD), ("wMinute", wintypes.WORD),
                ("wSecond", wintypes.WORD), ("wMilliseconds", wintypes.WORD),
            ]

        class _FIND_RADIO_PARAMS(ctypes.Structure):
            _fields_ = [("dwSize", wintypes.DWORD)]

        class _DEVICE_SEARCH_PARAMS(ctypes.Structure):
            _fields_ = [
                ("dwSize", wintypes.DWORD),
                ("fReturnAuthenticated", wintypes.BOOL),
                ("fReturnRemembered", wintypes.BOOL),
                ("fReturnUnknown", wintypes.BOOL),
                ("fReturnConnected", wintypes.BOOL),
                ("fIssueInquiry", wintypes.BOOL),
                ("cTimeoutMultiplier", ctypes.c_ubyte),
                ("hRadio", wintypes.HANDLE),
            ]

        class _DEVICE_INFO(ctypes.Structure):
            _fields_ = [
                ("dwSize", wintypes.DWORD),
                ("Address", ctypes.c_uint64),
                ("ulClassofDevice", ctypes.c_ulong),
                ("fConnected", wintypes.BOOL),
                ("fRemembered", wintypes.BOOL),
                ("fAuthenticated", wintypes.BOOL),
                ("stLastSeen", _SYSTEMTIME),
                ("stLastUsed", _SYSTEMTIME),
                ("szName", wintypes.WCHAR * 248),
            ]

        bth.BluetoothFindFirstRadio.argtypes = [ctypes.POINTER(_FIND_RADIO_PARAMS), ctypes.POINTER(wintypes.HANDLE)]
        bth.BluetoothFindFirstRadio.restype = wintypes.HANDLE
        bth.BluetoothFindRadioClose.argtypes = [wintypes.HANDLE]
        bth.BluetoothFindRadioClose.restype = wintypes.BOOL
        bth.BluetoothFindFirstDevice.argtypes = [ctypes.POINTER(_DEVICE_SEARCH_PARAMS), ctypes.POINTER(_DEVICE_INFO)]
        bth.BluetoothFindFirstDevice.restype = wintypes.HANDLE
        bth.BluetoothFindNextDevice.argtypes = [wintypes.HANDLE, ctypes.POINTER(_DEVICE_INFO)]
        bth.BluetoothFindNextDevice.restype = wintypes.BOOL
        bth.BluetoothFindDeviceClose.argtypes = [wintypes.HANDLE]
        bth.BluetoothFindDeviceClose.restype = wintypes.BOOL

        rp = _FIND_RADIO_PARAMS(ctypes.sizeof(_FIND_RADIO_PARAMS))
        h_rad = wintypes.HANDLE()
        h_find_r = bth.BluetoothFindFirstRadio(ctypes.byref(rp), ctypes.byref(h_rad))
        radio_on = bool(h_find_r)
        if h_find_r:
            if h_rad:
                _kernel32.CloseHandle(h_rad)
            bth.BluetoothFindRadioClose(h_find_r)

        sp = _DEVICE_SEARCH_PARAMS(
            dwSize=ctypes.sizeof(_DEVICE_SEARCH_PARAMS),
            fReturnAuthenticated=True,
            fReturnRemembered=True,
            fReturnUnknown=False,
            fReturnConnected=True,
            fIssueInquiry=False,
            cTimeoutMultiplier=0,
            hRadio=None,
        )
        di = _DEVICE_INFO(dwSize=ctypes.sizeof(_DEVICE_INFO))
        hf = bth.BluetoothFindFirstDevice(ctypes.byref(sp), ctypes.byref(di))
        devices: list[BluetoothDevice] = []
        if hf:
            try:
                while True:
                    name = (di.szName or "").strip()
                    if name:
                        devices.append(
                            BluetoothDevice(
                                name=name,
                                address=int(di.Address),
                                connected=bool(di.fConnected),
                                kind=_bt_kind_from_cod(int(di.ulClassofDevice)),
                            )
                        )
                    if not bth.BluetoothFindNextDevice(hf, ctypes.byref(di)):
                        break
            finally:
                bth.BluetoothFindDeviceClose(hf)

        devices.sort(key=lambda d: (not d.connected, d.name.lower()))
        return BluetoothStatus(radio_on=radio_on, devices=tuple(devices))
    except (OSError, ValueError, AttributeError) as exc:
        logging.debug("get_bluetooth_status failed: %s", exc)
        return BluetoothStatus(radio_on=False, devices=())


def toggle_radio(kind: str, enabled: bool) -> RadioResult:
    """Toggle a Windows radio ('Bluetooth' or 'WiFi') via WinRT with verification and lock guard."""
    if kind not in ("Bluetooth", "WiFi"):
        raise ValueError(f"Unsupported radio kind: {kind!r}")
    lock = _RADIO_LOCKS[kind]
    if not lock.acquire(blocking=False):
        return RadioResult(False, "busy", message=f"{kind} change already in progress.")
    target = "On" if enabled else "Off"
    ps = (
        "Add-Type -AssemblyName System.Runtime.WindowsRuntime; "
        "$asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { "
        "$_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and "
        "$_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' })[0]; "
        "Function Await($WinRtTask, $ResultType) { "
        "$asTask = $asTaskGeneric.MakeGenericMethod($ResultType); "
        "$netTask = $asTask.Invoke($null, @($WinRtTask)); "
        "$netTask.Wait(-1) | Out-Null; "
        "$netTask.Result }; "
        "[Windows.Devices.Radios.Radio, Windows.System.Devices, ContentType=WindowsRuntime] | Out-Null; "
        "$radios = Await ([Windows.Devices.Radios.Radio]::GetRadiosAsync()) "
        "([System.Collections.Generic.IReadOnlyList[Windows.Devices.Radios.Radio]]); "
        f"$r = $radios | Where-Object {{ $_.Kind -eq '{kind}' }} | Select-Object -First 1; "
        "if (-not $r) { Write-Output 'STATE=unavailable'; exit 2 }; "
        f"$res = Await ($r.SetStateAsync('{target}')) ([Windows.Devices.Radios.RadioAccessStatus]); "
        "if ($res -ne 'Allowed') { Write-Output \"STATE=$($r.State)\"; Write-Error \"RadioAccessStatus=$res\"; exit 3 }; "
        "$actual = $r.State; "
        "Write-Output \"STATE=$actual\"; "
        f"if ($actual -eq '{target}') {{ exit 0 }} else {{ exit 4 }}"
    )
    try:
        res = subprocess.run(
            ["powershell", "-NoProfile", "-WindowStyle", "Hidden", "-Command", ps],
            creationflags=CREATE_NO_WINDOW,
            capture_output=True,
            text=True,
            timeout=8.0,
        )
        stdout = (res.stdout or "").strip()
        stderr = (res.stderr or "").strip()[:300]
        state = "unknown"
        for line in stdout.splitlines():
            if line.startswith("STATE="):
                raw_state = line.split("=", 1)[1].strip().lower()
                if raw_state in ("on", "off"):
                    state = raw_state
        if res.returncode == 0:
            return RadioResult(True, "ok", state=state or target.lower())
        if res.returncode == 2:
            return RadioResult(False, "unavailable", message=f"No {kind} adapter found.")
        if res.returncode == 3:
            return RadioResult(False, "denied", state=state, message=f"Windows denied {kind} access.")
        if res.returncode == 4:
            return RadioResult(False, "error", state=state, message=f"{kind} did not reach {target} state.")
        logging.warning("toggle_radio(%s, %s) failed rc=%s stderr=%s", kind, enabled, res.returncode, stderr)
        return RadioResult(False, "error", state=state, message=stderr or f"Failed to change {kind}.")
    except subprocess.TimeoutExpired:
        logging.warning("toggle_radio(%s, %s) timed out", kind, enabled)
        return RadioResult(False, "error", message=f"{kind} toggle timed out.")
    except OSError as exc:
        logging.warning("toggle_radio(%s, %s) OS error: %s", kind, enabled, exc)
        return RadioResult(False, "error", message=str(exc))
    finally:
        lock.release()


def set_radio_enabled(kind: str, enabled: bool) -> bool:
    """Toggle a Windows radio ('Bluetooth' or 'WiFi') via WinRT Radio.SetStateAsync."""
    return toggle_radio(kind, enabled).ok


def set_bluetooth_enabled(enabled: bool) -> bool:
    """Toggle Windows Bluetooth radio via WinRT Radio.SetStateAsync."""
    return toggle_radio("Bluetooth", enabled).ok


def set_wifi_enabled(enabled: bool) -> bool:
    """Toggle Windows Wi-Fi radio via WinRT Radio.SetStateAsync."""
    return toggle_radio("WiFi", enabled).ok

