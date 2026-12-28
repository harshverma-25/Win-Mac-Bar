"""Unit tests for Phase 1–4 diagnostics, native WlanConnect/WlanSetProfile, and BT pairing types."""

from __future__ import annotations

import ctypes as C
from ctypes import wintypes as W
import unittest
from unittest.mock import patch

from winbar.services.native_wifi import (
    Interface,
    ProfileInfo,
    _build_personal_profile_xml,
    connect_wifi_native,
)


def _pack_list(items) -> bytes:
    header = C.string_at(C.byref(W.DWORD(len(items))), 4) + b"\x00\x00\x00\x00"
    return header + b"".join(bytes(x) for x in items)


class _FakeWlanApi:
    def __init__(self, profiles=(), connect_err=0, query_connected_ssid="", set_profile_err=0):
        self.profiles = list(profiles)
        self.connect_err = connect_err
        self.query_connected_ssid = query_connected_ssid
        self.set_profile_err = set_profile_err
        self.connect_calls = []
        self.set_profile_calls = []
        self._bufs = []

    def _keep(self, raw: bytes) -> int:
        buf = C.create_string_buffer(raw)
        self._bufs.append(buf)
        return C.addressof(buf)

    def WlanOpenHandle(self, _client, _res, ver_ptr, handle_ptr):
        C.cast(handle_ptr, C.POINTER(W.HANDLE))[0] = 1
        return 0

    def WlanCloseHandle(self, _handle, _res):
        return 0

    def WlanFreeMemory(self, _ptr):
        return None

    def WlanEnumInterfaces(self, _handle, _res, out_ptr):
        iface = Interface()
        iface.description = "Wi-Fi"
        iface.state = 1
        C.cast(out_ptr, C.POINTER(C.c_void_p))[0] = self._keep(_pack_list([iface]))
        return 0

    def WlanGetProfileList(self, _handle, _guid, _res, out_ptr):
        infos = []
        for name in self.profiles:
            pi = ProfileInfo()
            pi.name = name
            infos.append(pi)
        C.cast(out_ptr, C.POINTER(C.c_void_p))[0] = self._keep(_pack_list(infos))
        return 0

    def WlanSetProfile(self, _handle, _guid, _flags, xml, _sec, _overwrite, _res, reason_ptr):
        self.set_profile_calls.append(xml)
        return self.set_profile_err

    def WlanConnect(self, _handle, _guid, params_ptr, _res):
        self.connect_calls.append(True)
        return self.connect_err

    def WlanQueryInterface(self, _handle, _guid, _opcode, _res, size_ptr, data_ptr, _type_ptr):
        from winbar.services.native_wifi import Connection

        conn = Connection()
        if self.query_connected_ssid:
            conn.state = 1
            raw = self.query_connected_ssid.encode("utf-8")
            conn.association.ssid.length = len(raw)
            for i, b in enumerate(raw[:32]):
                conn.association.ssid.data[i] = b
        buf = C.create_string_buffer(bytes(conn))
        self._bufs.append(buf)
        C.cast(size_ptr, C.POINTER(W.DWORD))[0] = C.sizeof(Connection)
        C.cast(data_ptr, C.POINTER(C.c_void_p))[0] = C.addressof(buf)
        return 0


class NativeWifiAndRadioTests(unittest.TestCase):
    def test_profile_xml_escapes_special_chars(self) -> None:
        xml = _build_personal_profile_xml("Cafe & Bar", "p@ss<1>&2", "WPA3SAE")
        self.assertIn("Cafe &amp; Bar", xml)
        self.assertIn("p@ss&lt;1&gt;&amp;2", xml)
        self.assertIn("<authentication>WPA3SAE</authentication>", xml)

    def test_connect_saved_profile_verifies_active_ssid(self) -> None:
        api = _FakeWlanApi(profiles=["HomeWiFi"], query_connected_ssid="HomeWiFi")
        res = connect_wifi_native("HomeWiFi", timeout_s=1.0, api=api)
        self.assertTrue(res.ok)
        self.assertEqual(res.status, "connected")
        self.assertEqual(len(api.connect_calls), 1)

    def test_connect_unsaved_profile_requests_password(self) -> None:
        api = _FakeWlanApi(profiles=["Other"])
        res = connect_wifi_native("NewNet", timeout_s=0.6, api=api)
        self.assertFalse(res.ok)
        self.assertEqual(res.status, "needs_password")
        self.assertEqual(len(api.connect_calls), 0)

    def test_connect_with_password_sets_profile_and_reports_auth_failure_on_mismatch(self) -> None:
        api = _FakeWlanApi(profiles=[], query_connected_ssid="WrongNet")
        with patch("winbar.services.native_wifi.time.sleep", return_value=None):
            res = connect_wifi_native("NewNet", password="secretpassword", timeout_s=0.5, api=api)
        self.assertFalse(res.ok)
        self.assertEqual(res.status, "auth_failed")
        self.assertEqual(len(api.set_profile_calls), 1)

    def test_connect_rejects_short_password_before_calling_wlan(self) -> None:
        api = _FakeWlanApi(profiles=[])
        res = connect_wifi_native("NewNet", password="123", api=api)
        self.assertFalse(res.ok)
        self.assertEqual(res.status, "auth_failed")
        self.assertEqual(len(api.set_profile_calls), 0)


if __name__ == "__main__":
    unittest.main()

