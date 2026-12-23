"""Typed Win32 process handles and crash recovery, without importing Qt."""
import ctypes
from ctypes import wintypes
import logging
from pathlib import Path

KERNEL = ctypes.WinDLL("kernel32", use_last_error=True)
USER = ctypes.WinDLL("user32", use_last_error=True)
KERNEL.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
KERNEL.OpenProcess.restype = wintypes.HANDLE
KERNEL.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
KERNEL.WaitForSingleObject.restype = wintypes.DWORD
KERNEL.CloseHandle.argtypes = [wintypes.HANDLE]
KERNEL.CloseHandle.restype = wintypes.BOOL
KERNEL.CreateMutexW.argtypes = [ctypes.c_void_p, wintypes.BOOL, wintypes.LPCWSTR]
KERNEL.CreateMutexW.restype = wintypes.HANDLE
USER.FindWindowW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR]
USER.FindWindowW.restype = wintypes.HWND
USER.FindWindowExW.argtypes = [wintypes.HWND, wintypes.HWND, wintypes.LPCWSTR, wintypes.LPCWSTR]
USER.FindWindowExW.restype = wintypes.HWND
USER.SetWindowRgn.argtypes = [wintypes.HWND, wintypes.HRGN, wintypes.BOOL]
USER.SetWindowRgn.restype = ctypes.c_int


def close_handle(handle, kernel=KERNEL):
    if handle and not kernel.CloseHandle(handle):
        logging.warning("CloseHandle failed: %s", ctypes.get_last_error())


def acquire_single_instance(kernel=KERNEL, last_error=ctypes.get_last_error):
    ctypes.set_last_error(0)
    handle = kernel.CreateMutexW(None, False, "WinBar_SingleInstance_Mutex_v1")
    error = last_error()
    if not handle:
        raise OSError(error, "Could not create the WinBar instance mutex")
    if error == 183:
        close_handle(handle, kernel)
        return None
    return handle


def restore_watchdog(parent_pid, flag=None, kernel=KERNEL, user=USER, last_error=ctypes.get_last_error):
    flag = flag or Path.home() / ".winbar" / "clip_active.flag"
    handle = kernel.OpenProcess(0x00100000, False, parent_pid)
    if handle:
        try:
            result = kernel.WaitForSingleObject(handle, 0xFFFFFFFF)
            if result != 0:
                logging.error("Watchdog wait failed: result=%s error=%s", result, last_error())
                return 1
        finally:
            close_handle(handle, kernel)
    elif last_error() != 87:  # Invalid PID means the parent has already exited.
        logging.error("Watchdog cannot open parent: %s", last_error())
        return 1
    try:
        if not flag.exists() or flag.read_text(encoding="utf-8").strip() != str(parent_pid):
            return 0  # Never undo a newer instance's clip.
        main = user.FindWindowW("Shell_TrayWnd", None)
        if main and not user.SetWindowRgn(main, None, True):
            raise OSError("Could not restore primary taskbar")
        previous = None
        while True:
            secondary = user.FindWindowExW(None, previous, "Shell_SecondaryTrayWnd", None)
            if not secondary:
                break
            if not user.SetWindowRgn(secondary, None, True):
                raise OSError("Could not restore secondary taskbar")
            previous = secondary
        flag.unlink(missing_ok=True)
        return 0
    except OSError:
        logging.exception("Taskbar watchdog recovery failed; recovery flag retained")
        return 1
