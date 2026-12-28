"""Bluetooth enumeration (Win32 bthprops.cpl) and direct in-process WinRT radio/pairing."""

from __future__ import annotations

import asyncio
import ctypes
import logging
import threading
import time
from ctypes import wintypes
from dataclasses import dataclass

from winbar.services.diagnostics import log_operation

_kernel32 = ctypes.WinDLL("kernel32")
_kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
_kernel32.CloseHandle.restype = wintypes.BOOL


@dataclass(frozen=True)
class BluetoothDevice:
    name: str
    address: int
    connected: bool
    kind: str  # "audio" | "phone" | "input" | "device"


@dataclass(frozen=True)
class DiscoveredBluetoothDevice:
    device_id: str
    name: str
    paired: bool = False
    can_pair: bool = True


@dataclass(frozen=True)
class BluetoothStatus:
    radio_on: bool = False
    devices: tuple[BluetoothDevice, ...] = ()
    adapter_present: bool = True
    radio_state: str = "unknown"  # "on" | "off" | "disabled" | "unknown"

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


def _run_async(coro, timeout_s: float = 8.0):
    """Run a WinRT coroutine safely on an isolated event loop."""
    return asyncio.run(asyncio.wait_for(coro, timeout=timeout_s))


def _query_radio_state(kind: str) -> str:
    """Read effective Windows radio state via direct in-process WinRT (zero PowerShell)."""
    t0 = time.perf_counter()
    try:
        from winrt.windows.devices.radios import Radio, RadioKind, RadioState

        target_kind = RadioKind.BLUETOOTH if kind == "Bluetooth" else RadioKind.WI_FI

        async def _read() -> str:
            radios = await Radio.get_radios_async()
            for r in radios:
                if r.kind == target_kind:
                    st = r.state
                    if st == RadioState.ON:
                        return "on"
                    if st == RadioState.OFF:
                        return "off"
                    if st == RadioState.DISABLED:
                        return "disabled"
                    return "unknown"
            return "unavailable"

        state = _run_async(_read(), timeout_s=4.0)
        log_operation(f"radio_state:{kind}", (time.perf_counter() - t0) * 1000, True, detail=state)
        return state
    except Exception as exc:
        log_operation(f"radio_state:{kind}", (time.perf_counter() - t0) * 1000, False, detail=type(exc).__name__)
        logging.debug("WinRT radio state query failed for %s: %s", kind, exc)
        return "unknown"


def discover_bluetooth_devices(timeout_s: float = 12.0) -> list[DiscoveredBluetoothDevice]:
    """Discover nearby unpaired Bluetooth devices via WinRT DeviceWatcher (returns fast without hanging)."""
    t0 = time.perf_counter()
    try:
        from winrt.windows.devices.bluetooth import BluetoothDevice as WinRtBtDevice
        from winrt.windows.devices.enumeration import DeviceInformation

        found_map: dict[str, DiscoveredBluetoothDevice] = {}
        lock = threading.Lock()
        done_evt = threading.Event()

        selector = WinRtBtDevice.get_device_selector_from_pairing_state(False)
        watcher = DeviceInformation.create_watcher_aqs_filter(selector)

        def _on_added(_w, info) -> None:
            try:
                name = (info.name or "").strip()
                did = str(info.id or "")
                if not name or not did:
                    return
                pairing = info.pairing
                with lock:
                    found_map[did] = DiscoveredBluetoothDevice(
                        device_id=did,
                        name=name,
                        paired=bool(pairing.is_paired) if pairing else False,
                        can_pair=bool(pairing.can_pair) if pairing else True,
                    )
            except Exception:
                pass

        def _on_enum_completed(_w, _args) -> None:
            done_evt.set()

        t_add = watcher.add_added(_on_added)
        t_done = watcher.add_enumeration_completed(_on_enum_completed)
        watcher.start()
        try:
            done_evt.wait(timeout=max(2.0, min(20.0, timeout_s)))
        finally:
            try:
                watcher.stop()
            except Exception:
                pass
            try:
                watcher.remove_added(t_add)
                watcher.remove_enumeration_completed(t_done)
            except Exception:
                pass

        with lock:
            devices = sorted(found_map.values(), key=lambda d: d.name.lower())
        log_operation("bt_discover", (time.perf_counter() - t0) * 1000, True, detail=f"count={len(devices)}")
        return devices
    except Exception as exc:
        log_operation("bt_discover", (time.perf_counter() - t0) * 1000, False, detail=type(exc).__name__)
        return []


def pair_bluetooth_device(device_id: str, timeout_s: float = 25.0) -> RadioResult:
    """Pair a Bluetooth device via WinRT DeviceInformation.Pairing.PairAsync (Windows handles PIN/consent)."""
    t0 = time.perf_counter()
    if not device_id:
        return RadioResult(False, "error", message="No Bluetooth device selected.")
    try:
        from winrt.windows.devices.enumeration import DeviceInformation, DevicePairingResultStatus

        async def _pair() -> RadioResult:
            info = await DeviceInformation.create_from_id_async(device_id)
            if info is None or info.pairing is None:
                return RadioResult(False, "unavailable", message="Device does not support pairing.")
            if info.pairing.is_paired:
                return RadioResult(True, "ok", state="paired", message="Device is already paired.")
            res = await info.pairing.pair_async()
            status = res.status
            if status in (DevicePairingResultStatus.PAIRED, DevicePairingResultStatus.ALREADY_PAIRED):
                return RadioResult(True, "ok", state="paired", message="Paired successfully.")
            if status == DevicePairingResultStatus.ACCESS_DENIED:
                return RadioResult(False, "denied", message="Windows denied pairing access.")
            if status == DevicePairingResultStatus.REJECTED_BY_HANDLER:
                return RadioResult(False, "error", message="Pairing was cancelled.")
            return RadioResult(False, "error", message=f"Pairing failed ({status.name.lower().replace('_', ' ')}).")

        result = _run_async(_pair(), timeout_s=timeout_s)
        log_operation("bt_pair", (time.perf_counter() - t0) * 1000, result.ok, detail=result.status)
        return result
    except TimeoutError:
        log_operation("bt_pair", (time.perf_counter() - t0) * 1000, False, detail="timeout")
        return RadioResult(False, "error", message="Pairing timed out. Confirm the prompt in Windows.")
    except Exception as exc:
        log_operation("bt_pair", (time.perf_counter() - t0) * 1000, False, detail=type(exc).__name__)
        return RadioResult(False, "error", message=f"Pairing failed: {exc}")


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
        adapter_present = bool(h_find_r)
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
        radio_state = _query_radio_state("Bluetooth")
        adapter_present = adapter_present or radio_state in ("on", "off", "disabled")
        return BluetoothStatus(
            radio_on=radio_state == "on",
            devices=tuple(devices),
            adapter_present=adapter_present,
            radio_state=radio_state,
        )
    except (OSError, ValueError, AttributeError) as exc:
        logging.debug("get_bluetooth_status failed: %s", exc)
        return BluetoothStatus(radio_on=False, devices=(), adapter_present=False, radio_state="unknown")


def toggle_radio(kind: str, enabled: bool) -> RadioResult:
    """Toggle a Windows radio ('Bluetooth' or 'WiFi') via direct in-process WinRT with readback."""
    if kind not in ("Bluetooth", "WiFi"):
        raise ValueError(f"Unsupported radio kind: {kind!r}")
    lock = _RADIO_LOCKS[kind]
    if not lock.acquire(blocking=False):
        return RadioResult(False, "busy", message=f"{kind} change already in progress.")
    t0 = time.perf_counter()
    target_lbl = "on" if enabled else "off"
    try:
        from winrt.windows.devices.radios import Radio, RadioAccessStatus, RadioKind, RadioState

        target_kind = RadioKind.BLUETOOTH if kind == "Bluetooth" else RadioKind.WI_FI
        target_state = RadioState.ON if enabled else RadioState.OFF

        async def _toggle() -> RadioResult:
            access = await Radio.request_access_async()
            if access != RadioAccessStatus.ALLOWED:
                return RadioResult(False, "denied", message=f"Windows denied {kind} access ({access.name}).")
            radios = await Radio.get_radios_async()
            radio = next((r for r in radios if r.kind == target_kind), None)
            if radio is None:
                return RadioResult(False, "unavailable", message=f"No {kind} adapter found.")
            res = await radio.set_state_async(target_state)
            actual = radio.state
            actual_lbl = "on" if actual == RadioState.ON else ("off" if actual == RadioState.OFF else "unknown")
            if res != RadioAccessStatus.ALLOWED:
                return RadioResult(False, "denied", state=actual_lbl, message=f"Windows denied {kind} change.")
            if actual == target_state:
                return RadioResult(True, "ok", state=actual_lbl)
            return RadioResult(False, "error", state=actual_lbl, message=f"{kind} did not reach {target_lbl} state.")

        result = _run_async(_toggle(), timeout_s=6.0)
        log_operation(f"radio_toggle:{kind}", (time.perf_counter() - t0) * 1000, result.ok, detail=f"{result.status}:{result.state}")
        return result
    except TimeoutError:
        log_operation(f"radio_toggle:{kind}", (time.perf_counter() - t0) * 1000, False, detail="timeout")
        return RadioResult(False, "error", message=f"{kind} toggle timed out.")
    except Exception as exc:
        log_operation(f"radio_toggle:{kind}", (time.perf_counter() - t0) * 1000, False, detail=type(exc).__name__)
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

