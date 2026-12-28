"""Locale-independent WLAN status, native connect/profile setup, and IPv4 Ethernet detection."""
import ctypes as C
from ctypes import wintypes as W
from dataclasses import dataclass, field
import socket
import time
from xml.sax.saxutils import escape as xml_escape

from winbar.services.diagnostics import log_operation
from winbar.services.known_folders import GUID


class WLANConnectionParameters(C.Structure):
    _fields_ = [
        ("wlanConnectionMode", W.DWORD),
        ("strProfile", W.LPCWSTR),
        ("pDot11Ssid", C.c_void_p),
        ("pDesiredBssidList", C.c_void_p),
        ("dot11BssType", W.DWORD),
        ("dwFlags", W.DWORD),
    ]


class SSID(C.Structure):
    _fields_ = [("length", W.DWORD), ("data", C.c_ubyte * 32)]

    def text(self):
        return bytes(self.data[:min(32, self.length)]).decode("utf-8", errors="replace")


class Interface(C.Structure):
    _fields_ = [("guid", GUID), ("description", W.WCHAR * 256), ("state", W.DWORD)]


class Association(C.Structure):
    _fields_ = [("ssid", SSID), ("bss_type", W.DWORD), ("bssid", C.c_ubyte * 6),
                ("phy", W.DWORD), ("phy_index", W.DWORD), ("signal", W.DWORD),
                ("rx", W.DWORD), ("tx", W.DWORD)]


class Connection(C.Structure):
    _fields_ = [("state", W.DWORD), ("mode", W.DWORD), ("profile", W.WCHAR * 256),
                ("association", Association), ("security", W.DWORD * 4)]


class AvailableNetwork(C.Structure):
    _fields_ = [("profile", W.WCHAR * 256), ("ssid", SSID), ("bss_type", W.DWORD),
                ("bss_count", W.DWORD), ("connectable", W.BOOL), ("reason", W.DWORD),
                ("phy_count", W.DWORD), ("phys", W.DWORD * 8), ("more_phys", W.BOOL),
                ("signal", W.DWORD), ("security", W.BOOL), ("auth", W.DWORD),
                ("cipher", W.DWORD), ("flags", W.DWORD), ("reserved", W.DWORD)]


class ProfileInfo(C.Structure):
    _fields_ = [("name", W.WCHAR * 256), ("flags", W.DWORD)]


@dataclass
class WifiConnectResult:
    ok: bool
    status: str  # "connected" | "needs_password" | "auth_failed" | "permission" | "unavailable" | "timeout" | "error"
    ssid: str = ""
    message: str = ""
    error_code: int = 0


@dataclass
class WifiSnapshot:
    connected: bool = False
    ssid: str = ""
    signal: int = 0
    networks: list = field(default_factory=list)
    status: str = "disconnected"
    message: str = "Wi-Fi is not connected."


def _error(code):
    if code == 5:
        return "permission", "Wi-Fi access denied. Check Windows Location permissions for desktop apps."
    if code == 1062:
        return "unavailable", "Windows WLAN AutoConfig service is not running."
    return "unavailable", f"Wi-Fi information unavailable (Windows error {code})."


def _api():
    api = C.WinDLL("wlanapi")
    for name, args in {
        "WlanOpenHandle": [W.DWORD, C.c_void_p, C.POINTER(W.DWORD), C.POINTER(W.HANDLE)],
        "WlanCloseHandle": [W.HANDLE, C.c_void_p],
        "WlanEnumInterfaces": [W.HANDLE, C.c_void_p, C.POINTER(C.c_void_p)],
        "WlanQueryInterface": [W.HANDLE, C.POINTER(GUID), W.DWORD, C.c_void_p, C.POINTER(W.DWORD), C.POINTER(C.c_void_p), C.POINTER(W.DWORD)],
        "WlanGetAvailableNetworkList": [W.HANDLE, C.POINTER(GUID), W.DWORD, C.c_void_p, C.POINTER(C.c_void_p)],
        "WlanGetProfileList": [W.HANDLE, C.POINTER(GUID), C.c_void_p, C.POINTER(C.c_void_p)],
        "WlanSetProfile": [W.HANDLE, C.POINTER(GUID), W.DWORD, W.LPCWSTR, W.LPCWSTR, W.BOOL, C.c_void_p, C.POINTER(W.DWORD)],
        "WlanConnect": [W.HANDLE, C.POINTER(GUID), C.c_void_p, C.c_void_p],
        "WlanScan": [W.HANDLE, C.POINTER(GUID), C.c_void_p, C.c_void_p, C.c_void_p],
    }.items():
        fn = getattr(api, name)
        fn.argtypes, fn.restype = args, W.DWORD
    api.WlanFreeMemory.argtypes, api.WlanFreeMemory.restype = [C.c_void_p], None
    return api


def _records(pointer, kind):
    count = W.DWORD.from_address(pointer.value).value
    if count > 4096:
        raise ValueError("Invalid WLAN list length")
    return [kind.from_buffer_copy(C.string_at(pointer.value + 8 + i * C.sizeof(kind), C.sizeof(kind))) for i in range(count)]


def query_wifi(include_networks=False, api=None):
    result = WifiSnapshot()
    try:
        api = api or _api()
    except OSError:
        result.status, result.message = "unavailable", "Windows Wi-Fi API is unavailable."
        return result
    handle, version = W.HANDLE(), W.DWORD()
    error = api.WlanOpenHandle(2, None, C.byref(version), C.byref(handle))
    if error:
        result.status, result.message = _error(error)
        return result
    try:
        pointer = C.c_void_p()
        error = api.WlanEnumInterfaces(handle, None, C.byref(pointer))
        if error:
            result.status, result.message = _error(error)
            return result
        try:
            interfaces = _records(pointer, Interface) if pointer.value else []
        finally:
            if pointer.value:
                api.WlanFreeMemory(pointer)
        if not interfaces:
            result.status, result.message = "unavailable", "No Wi-Fi adapter is available."
        networks = {}
        for interface in interfaces:
            if interface.state == 1:
                data, size, opcode_type = C.c_void_p(), W.DWORD(), W.DWORD()
                error = api.WlanQueryInterface(handle, C.byref(interface.guid), 7, None, C.byref(size), C.byref(data), C.byref(opcode_type))
                try:
                    if not error and data.value and size.value >= C.sizeof(Connection):
                        connection = C.cast(data, C.POINTER(Connection)).contents
                        result.connected = True
                        result.ssid = connection.association.ssid.text()
                        result.signal = min(100, connection.association.signal)
                        result.status, result.message = "connected", ""
                    elif error:
                        result.status, result.message = _error(error)
                finally:
                    if data.value:
                        api.WlanFreeMemory(data)
            if include_networks:
                scan_error = api.WlanScan(handle, C.byref(interface.guid), None, None, None)
                data = C.c_void_p()
                error = api.WlanGetAvailableNetworkList(handle, C.byref(interface.guid), 0, None, C.byref(data))
                try:
                    if not error and data.value:
                        for network in _records(data, AvailableNetwork):
                            ssid = network.ssid.text()
                            if ssid:
                                networks[ssid] = max(networks.get(ssid, 0), min(100, network.signal))
                    elif error:
                        result.status, result.message = _error(error)
                    if scan_error and not networks:
                        result.status, result.message = _error(scan_error)
                finally:
                    if data.value:
                        api.WlanFreeMemory(data)
        result.networks = sorted(networks.items(), key=lambda pair: (-pair[1], pair[0]))
        return result
    except (OSError, ValueError):
        result.status, result.message = "unavailable", "Could not read Windows Wi-Fi information."
        return result
    finally:
        api.WlanCloseHandle(handle, None)


def _build_personal_profile_xml(ssid: str, password: str, auth: str = "WPA2PSK") -> str:
    """Build a minimal Windows WLAN profile XML (never logged)."""
    safe_name = xml_escape(ssid)
    safe_hex = ssid.encode("utf-8").hex().upper()
    safe_key = xml_escape(password)
    auth_mode = auth if auth in ("WPA2PSK", "WPA3SAE") else "WPA2PSK"
    return (
        '<?xml version="1.0"?>'
        '<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">'
        f"<name>{safe_name}</name>"
        "<SSIDConfig><SSID>"
        f"<hex>{safe_hex}</hex><name>{safe_name}</name>"
        "</SSID></SSIDConfig>"
        "<connectionType>ESS</connectionType>"
        "<connectionMode>auto</connectionMode>"
        "<MSM><security><authEncryption>"
        f"<authentication>{auth_mode}</authentication>"
        "<encryption>AES</encryption>"
        "<useOneX>false</useOneX>"
        "</authEncryption><sharedKey>"
        "<keyType>passPhrase</keyType>"
        "<protected>false</protected>"
        f"<keyMaterial>{safe_key}</keyMaterial>"
        "</sharedKey></security></MSM>"
        "</WLANProfile>"
    )


def _has_saved_profile(api, handle, guid, ssid: str) -> bool:
    data = C.c_void_p()
    err = api.WlanGetProfileList(handle, C.byref(guid), None, C.byref(data))
    if err or not data.value:
        return False
    try:
        for prof in _records(data, ProfileInfo):
            if prof.name == ssid:
                return True
    finally:
        api.WlanFreeMemory(data)
    return False


def connect_wifi_native(
    ssid: str,
    password: str | None = None,
    timeout_s: float = 12.0,
    api=None,
) -> WifiConnectResult:
    """Connect using Win32 WlanConnect (+ WlanSetProfile if password supplied) and verify state."""
    t0 = time.perf_counter()
    clean = (ssid or "").strip()
    if not clean:
        return WifiConnectResult(False, "error", message="No network selected.")
    try:
        api = api or _api()
    except OSError:
        log_operation("wifi_connect", (time.perf_counter() - t0) * 1000, False, detail="wlanapi unavailable")
        return WifiConnectResult(False, "unavailable", clean, "Windows Wi-Fi API is unavailable.")

    handle, version = W.HANDLE(), W.DWORD()
    err = api.WlanOpenHandle(2, None, C.byref(version), C.byref(handle))
    if err:
        st, msg = _error(err)
        log_operation("wifi_connect", (time.perf_counter() - t0) * 1000, False, err, msg)
        return WifiConnectResult(False, st, clean, msg, err)

    try:
        ptr = C.c_void_p()
        err = api.WlanEnumInterfaces(handle, None, C.byref(ptr))
        if err:
            st, msg = _error(err)
            log_operation("wifi_connect", (time.perf_counter() - t0) * 1000, False, err, msg)
            return WifiConnectResult(False, st, clean, msg, err)
        try:
            interfaces = _records(ptr, Interface) if ptr.value else []
        finally:
            if ptr.value:
                api.WlanFreeMemory(ptr)
        if not interfaces:
            log_operation("wifi_connect", (time.perf_counter() - t0) * 1000, False, detail="no adapter")
            return WifiConnectResult(False, "unavailable", clean, "No Wi-Fi adapter is available.")

        iface = interfaces[0]
        if password is not None:
            if len(password) < 8 or len(password) > 63:
                return WifiConnectResult(False, "auth_failed", clean, "Password must be 8–63 characters.")
            reason = W.DWORD(0)
            xml = _build_personal_profile_xml(clean, password, "WPA2PSK")
            err = api.WlanSetProfile(handle, C.byref(iface.guid), 0, xml, None, True, None, C.byref(reason))
            if err:
                st = "permission" if err == 5 else "error"
                msg = f"Could not save network profile (Windows error {err}, reason {reason.value})."
                log_operation("wifi_set_profile", (time.perf_counter() - t0) * 1000, False, err, f"reason={reason.value}")
                return WifiConnectResult(False, st, clean, msg, err)
        elif not _has_saved_profile(api, handle, iface.guid, clean):
            return WifiConnectResult(
                False,
                "needs_password",
                clean,
                f"Enter the password for '{clean}' to connect.",
            )

        params = WLANConnectionParameters()
        params.wlanConnectionMode = 0  # wlan_connection_mode_profile
        params.strProfile = clean
        params.pDot11Ssid = None
        params.pDesiredBssidList = None
        params.dot11BssType = 1  # dot11_BSS_type_infrastructure
        params.dwFlags = 0

        err = api.WlanConnect(handle, C.byref(iface.guid), C.byref(params), None)
        if err:
            st, msg = _error(err) if err in (5, 1062) else ("error", f"Windows rejected connection (error {err}).")
            log_operation("wifi_connect", (time.perf_counter() - t0) * 1000, False, err, msg)
            return WifiConnectResult(False, st, clean, msg, err)

        # Verify actual active association before reporting success.
        deadline = time.monotonic() + max(0.5, timeout_s)
        while time.monotonic() < deadline:
            data, size, opcode_type = C.c_void_p(), W.DWORD(), W.DWORD()
            qerr = api.WlanQueryInterface(handle, C.byref(iface.guid), 7, None, C.byref(size), C.byref(data), C.byref(opcode_type))
            try:
                if not qerr and data.value and size.value >= C.sizeof(Connection):
                    conn = C.cast(data, C.POINTER(Connection)).contents
                    if conn.state == 1 and conn.association.ssid.text() == clean:
                        elapsed = (time.perf_counter() - t0) * 1000
                        log_operation("wifi_connect", elapsed, True, detail=f"connected={clean}")
                        return WifiConnectResult(True, "connected", clean, f"Connected to {clean}.")
            finally:
                if data.value:
                    api.WlanFreeMemory(data)
            time.sleep(0.35)

        elapsed = (time.perf_counter() - t0) * 1000
        status = "auth_failed" if password is not None else "timeout"
        msg = (
            f"Could not connect to '{clean}'. Check the password and try again."
            if password is not None
            else f"Timed out waiting to connect to '{clean}'."
        )
        log_operation("wifi_connect", elapsed, False, detail=status)
        return WifiConnectResult(False, status, clean, msg)
    except (OSError, ValueError) as exc:
        log_operation("wifi_connect", (time.perf_counter() - t0) * 1000, False, detail=type(exc).__name__)
        return WifiConnectResult(False, "error", clean, f"Wi-Fi connection error: {exc}")
    finally:
        api.WlanCloseHandle(handle, None)


class SocketAddress(C.Structure):
    _fields_ = [("address", C.c_void_p), ("length", C.c_int)]


class Unicast(C.Structure):
    pass


Unicast._fields_ = [("length", W.DWORD), ("flags", W.DWORD), ("next", C.POINTER(Unicast)), ("socket", SocketAddress)]


class Adapter(C.Structure):
    pass


Adapter._fields_ = [("length", W.DWORD), ("index", W.DWORD), ("next", C.POINTER(Adapter)),
                   ("name", C.c_char_p), ("unicast", C.POINTER(Unicast)),
                   ("anycast", C.c_void_p), ("multicast", C.c_void_p), ("dns", C.c_void_p),
                   ("suffix", C.c_wchar_p), ("description", C.c_wchar_p), ("friendly", C.c_wchar_p),
                   ("physical", C.c_ubyte * 8), ("physical_length", W.DWORD), ("flags", W.DWORD),
                   ("mtu", W.DWORD), ("type", W.DWORD), ("status", W.DWORD)]


def ethernet_ip(api=None):
    """Identify Ethernet by IANA interface type 6, never localized adapter names."""
    api = api or C.WinDLL("iphlpapi")
    api.GetAdaptersAddresses.argtypes = [W.ULONG, W.ULONG, C.c_void_p, C.c_void_p, C.POINTER(W.ULONG)]
    api.GetAdaptersAddresses.restype = W.ULONG
    size = W.ULONG(15000)
    for _ in range(3):
        buffer = C.create_string_buffer(size.value)
        code = api.GetAdaptersAddresses(2, 14, None, buffer, C.byref(size))
        if code == 111:
            continue
        if code:
            return ""
        current = C.cast(buffer, C.POINTER(Adapter))
        while current:
            adapter = current.contents
            if adapter.type == 6 and adapter.status == 1:
                address = adapter.unicast
                while address:
                    raw = address.contents.socket
                    if raw.address and raw.length >= 16:
                        data = C.string_at(raw.address, 16)
                        if int.from_bytes(data[:2], "little") == 2:
                            ip = socket.inet_ntoa(data[4:8])
                            if not ip.startswith(("169.254.", "127.")) and ip != "0.0.0.0":
                                return ip
                    address = address.contents.next
            current = adapter.next
        return ""
    return ""
