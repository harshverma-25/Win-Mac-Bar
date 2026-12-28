"""Lightweight structured diagnostic logging for Win32/WinRT operations (no secrets)."""

from __future__ import annotations

import logging
import threading
import time

# Standard COM HRESULTs for threading diagnostics
RPC_E_CHANGED_MODE = 0x80010106
RPC_E_WRONG_THREAD = 0x8001010E

_RATE_LOCK = threading.Lock()
_LAST_LOG: dict[str, tuple[float, int]] = {}


def hresult_name(exc_or_code: BaseException | int | None) -> str:
    """Return canonical COM HRESULT name + hex code when recognized."""
    code: int | None = None
    if isinstance(exc_or_code, int):
        code = exc_or_code & 0xFFFFFFFF
    elif exc_or_code is not None:
        hr = getattr(exc_or_code, "hresult", None)
        if hr is None and getattr(exc_or_code, "args", ()):
            first = exc_or_code.args[0]
            if isinstance(first, int):
                hr = first
        if isinstance(hr, int):
            code = hr & 0xFFFFFFFF
    if code is None:
        return ""
    if code == RPC_E_CHANGED_MODE:
        return f"RPC_E_CHANGED_MODE (0x{code:08X})"
    if code == RPC_E_WRONG_THREAD:
        return f"RPC_E_WRONG_THREAD (0x{code:08X})"
    return f"0x{code:08X}"


def log_operation(
    operation: str,
    elapsed_ms: float,
    ok: bool,
    error_code: int | str | None = None,
    detail: str = "",
) -> None:
    """Log operation outcome, latency, and error code without passwords or profile XML."""
    parts = [f"op={operation}", f"ok={ok}", f"elapsed_ms={elapsed_ms:.1f}"]
    if error_code is not None and error_code != "":
        parts.append(f"win_err={error_code}")
    if detail:
        safe = " ".join(str(detail).split())[:180]
        parts.append(f"detail={safe}")
    msg = " ".join(parts)
    if ok:
        logging.info(msg)
    else:
        logging.warning(msg)


def log_warning_ratelimited(key: str, message: str, *args, interval_s: float = 60.0) -> None:
    """Emit a warning at most once per `interval_s` seconds per key, reporting suppressed count."""
    now = time.monotonic()
    with _RATE_LOCK:
        prev = _LAST_LOG.get(key)
        if prev is not None and (now - prev[0]) < interval_s:
            _LAST_LOG[key] = (prev[0], prev[1] + 1)
            return
        suppressed = prev[1] if prev is not None else 0
        _LAST_LOG[key] = (now, 0)
    if suppressed > 0:
        logging.warning(f"{message} (suppressed {suppressed} similar)", *args)
    else:
        logging.warning(message, *args)

