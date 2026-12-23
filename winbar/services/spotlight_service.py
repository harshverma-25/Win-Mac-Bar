"""Smart Spotlight search engine: fuzzy/acronym apps, math, units, cached FX, files, bangs & frecency."""

from __future__ import annotations

import ast
import json
import logging
import math
import operator
import os
import re
import threading
import time
import urllib.parse
import urllib.request
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Callable
from PyQt6.QtCore import QCoreApplication, QObject, pyqtSignal

HISTORY_FILE = Path.home() / ".winbar" / "spotlight_history.json"
FX_CACHE_FILE = Path.home() / ".winbar" / "fx_cache.json"
FX_TTL_SEC = 12 * 3600.0
MAX_HISTORY = 24


@dataclass
class SpotlightResult:
    kind: str  # "math" | "unit" | "currency" | "app" | "command" | "file" | "clipboard" | "music" | "web"
    title: str
    subtitle: str = ""
    tag: str = ""
    icon_name: str = "search"
    target: str = ""  # file path / URL / value to copy / command key
    action_id: str = ""
    score: float = 0.0
    accent_tint: str | None = None
    extra: dict[str, str] = field(default_factory=dict)


# ---------------------------------------------------------------------------
# Frecency History
# ---------------------------------------------------------------------------
_history_lock = threading.Lock()
_history_cache: list[dict] | None = None


def _load_history() -> list[dict]:
    global _history_cache
    if _history_cache is not None:
        return _history_cache
    try:
        if HISTORY_FILE.exists():
            raw = json.loads(HISTORY_FILE.read_text(encoding="utf-8"))
            if isinstance(raw, list):
                _history_cache = [r for r in raw if isinstance(r, dict) and r.get("title") and r.get("target")]
                return _history_cache
    except Exception:
        pass
    _history_cache = []
    return _history_cache


def _save_history(items: list[dict]) -> None:
    try:
        HISTORY_FILE.parent.mkdir(parents=True, exist_ok=True)
        HISTORY_FILE.write_text(json.dumps(items[:MAX_HISTORY], indent=2), encoding="utf-8")
    except Exception as exc:
        logging.debug("Failed saving spotlight history: %s", exc)


def record_launch(item: SpotlightResult) -> None:
    if item.kind not in ("app", "file", "command"):
        return
    with _history_lock:
        hist = list(_load_history())
        now = time.time()
        found = False
        for entry in hist:
            if entry.get("kind") == item.kind and entry.get("target") == item.target:
                entry["count"] = int(entry.get("count", 1)) + 1
                entry["ts"] = now
                entry["title"] = item.title
                entry["subtitle"] = item.subtitle
                found = True
                break
        if not found:
            hist.insert(
                0,
                {
                    "kind": item.kind,
                    "title": item.title,
                    "subtitle": item.subtitle,
                    "target": item.target,
                    "icon_name": item.icon_name,
                    "count": 1,
                    "ts": now,
                },
            )
        hist.sort(key=lambda e: (e.get("ts", 0.0)), reverse=True)
        global _history_cache
        _history_cache = hist[:MAX_HISTORY]
        _save_history(_history_cache)


def clear_history() -> None:
    global _history_cache
    with _history_lock:
        _history_cache = []
        try:
            if HISTORY_FILE.exists():
                HISTORY_FILE.unlink()
        except Exception:
            pass


def frecency_boost(kind: str, target: str) -> float:
    now = time.time()
    for e in _load_history():
        if e.get("kind") == kind and e.get("target") == target:
            count = int(e.get("count", 1))
            age_days = max(0.0, (now - float(e.get("ts", now))) / 86400.0)
            recency = 20.0 / (1.0 + age_days * 0.25)
            return min(55.0, recency + min(25.0, count * 3.5))
    return 0.0


def get_recent_launches(limit: int = 4) -> list[SpotlightResult]:
    out: list[SpotlightResult] = []
    for e in _load_history():
        target = str(e.get("target", ""))
        kind = str(e.get("kind", "app"))
        if kind in ("app", "file") and target and not Path(target).exists():
            continue
        out.append(
            SpotlightResult(
                kind=kind,
                title=str(e.get("title", "")),
                subtitle=str(e.get("subtitle", "")),
                tag="Recent",
                icon_name=str(e.get("icon_name", "app_window" if kind == "app" else "folder")),
                target=target,
            )
        )
        if len(out) >= limit:
            break
    return out


# ---------------------------------------------------------------------------
# App Indexing + Fuzzy / Acronym Scoring
# ---------------------------------------------------------------------------
_APP_INDEX: list[tuple[str, str]] | None = None
_APP_LOCK = threading.Lock()


def ensure_app_index(force_rebuild: bool = False) -> list[tuple[str, str]]:
    global _APP_INDEX
    with _APP_LOCK:
        if _APP_INDEX is not None and not force_rebuild:
            return _APP_INDEX
        entries: list[tuple[str, str]] = []
        seen: set[str] = set()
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
                    if not name or key in seen or "uninstall" in key or "readme" in key:
                        continue
                    seen.add(key)
                    entries.append((name, str(lnk)))
            except Exception:
                continue
        entries.sort(key=lambda x: x[0].lower())
        _APP_INDEX = entries
        return _APP_INDEX


def rebuild_app_index_async(on_done: Callable[[int], None] | None = None) -> None:
    def _worker() -> None:
        idx = ensure_app_index(force_rebuild=True)
        if on_done is not None:
            on_done(len(idx))

    threading.Thread(target=_worker, name="WinBar-AppIndex", daemon=True).start()


def _fuzzy_score(query: str, text: str) -> float:
    q = query.strip().lower()
    t = text.strip().lower()
    if not q or not t:
        return 0.0
    if t == q:
        return 120.0
    if t.startswith(q):
        return 100.0 - min(15.0, (len(t) - len(q)) * 0.4)
    # Word-boundary start
    words = [w for w in re.split(r"[\s\-_./]+", t) if w]
    if any(w.startswith(q) for w in words):
        return 82.0
    # Acronym match (e.g. "vsc" -> "Visual Studio Code")
    acronym = "".join(w[0] for w in words if w)
    if len(q) >= 2 and acronym.startswith(q):
        return 76.0
    # Substring match
    pos = t.find(q)
    if pos >= 0:
        return 68.0 - min(20.0, pos * 0.8)
    # Ordered subsequence fuzzy match (strictly for len >= 2)
    if len(q) >= 2:
        idx = 0
        hits = 0
        gaps = 0
        prev = -1
        for ch in q:
            found = t.find(ch, idx)
            if found < 0:
                return 0.0
            if prev >= 0:
                gaps += found - prev - 1
            prev = found
            idx = found + 1
            hits += 1
        if hits == len(q) and gaps <= len(q) * 3:
            return max(25.0, 52.0 - gaps * 3.0)
    return 0.0


def search_apps(query: str, limit: int = 6) -> list[SpotlightResult]:
    q = query.strip()
    if not q:
        return []
    scored: list[tuple[float, str, str]] = []
    for name, path in ensure_app_index():
        s = _fuzzy_score(q, name)
        if s > 0:
            s += frecency_boost("app", path)
            scored.append((s, name, path))
    scored.sort(key=lambda x: (-x[0], x[1].lower()))
    return [
        SpotlightResult(
            kind="app",
            title=name,
            subtitle=str(Path(path).parent.name),
            tag="App",
            icon_name="app_window",
            target=path,
            score=score,
        )
        for score, name, path in scored[:limit]
    ]


# ---------------------------------------------------------------------------
# Enhanced Safe Math Evaluator
# ---------------------------------------------------------------------------
def _fmt_num(val: float) -> str:
    if not math.isfinite(val):
        return str(val)
    if abs(val - round(val)) < 1e-9 and abs(val) < 1e15:
        return f"{int(round(val)):,}"
    return f"{val:,.6g}"


def eval_math(expr: str) -> tuple[str, str] | None:
    """Return (formatted_result, display_expr) or None."""
    s = expr.strip()
    if not s or len(s) > 80:
        return None
    # Strip commas in numbers like 1,200 * 12
    clean = re.sub(r"(\d),(\d{3})\b", r"\1\2", s)
    clean = clean.replace("×", "*").replace("÷", "/")

    # Percentage patterns: "15% of 240", "500 + 18%", "500 - 10%"
    m_of = re.fullmatch(r"(-?\d+(?:\.\d+)?)\s*%\s+of\s+(-?\d+(?:\.\d+)?)", clean, re.IGNORECASE)
    if m_of:
        pct, base = float(m_of.group(1)), float(m_of.group(2))
        return _fmt_num((pct / 100.0) * base), f"{pct:g}% of {base:g}"

    m_pm = re.fullmatch(r"(-?\d+(?:\.\d+)?)\s*([+\-])\s*(\d+(?:\.\d+)?)\s*%", clean)
    if m_pm:
        base, op, pct = float(m_pm.group(1)), m_pm.group(2), float(m_pm.group(3))
        delta = base * (pct / 100.0)
        val = base + delta if op == "+" else base - delta
        return _fmt_num(val), f"{base:g} {op} {pct:g}%"

    has_fn = any(fn in clean.lower() for fn in ("sqrt(", "sin(", "cos(", "tan(", "log(", "log10(", "abs(", "round("))
    if not has_fn and (not any(c.isdigit() for c in clean) or not any(op in clean for op in "+-*/%^()")):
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
    funcs = {
        "sqrt": math.sqrt,
        "sin": lambda x: math.sin(math.radians(x)),
        "cos": lambda x: math.cos(math.radians(x)),
        "tan": lambda x: math.tan(math.radians(x)),
        "log": math.log,
        "log10": math.log10,
        "abs": abs,
        "round": round,
    }
    consts = {"pi": math.pi, "e": math.e}

    def _bounded(value):
        if type(value) not in (int, float) or not math.isfinite(value) or abs(value) > 1e100:
            raise ValueError("Result outside calculator limits")
        return value

    def _ev(node, depth=0):
        if depth > 16:
            raise ValueError("Expression too deeply nested")
        if isinstance(node, ast.Constant) and type(node.value) in (int, float):
            return _bounded(node.value)
        if isinstance(node, ast.Name) and node.id.lower() in consts:
            return consts[node.id.lower()]
        if isinstance(node, ast.BinOp) and type(node.op) in ops:
            left, right = _ev(node.left, depth + 1), _ev(node.right, depth + 1)
            if isinstance(node.op, ast.Pow):
                if abs(right) > 100:
                    raise ValueError("Exponent too large")
                if left and math.log10(abs(left)) * right > 100:
                    raise ValueError("Power result too large")
            return _bounded(ops[type(node.op)](left, right))
        if isinstance(node, ast.UnaryOp) and type(node.op) in ops:
            return _bounded(ops[type(node.op)](_ev(node.operand, depth + 1)))
        if isinstance(node, ast.Call) and isinstance(node.func, ast.Name) and node.func.id.lower() in funcs:
            if node.keywords or len(node.args) > 2:
                raise ValueError("Unsupported function arguments")
            args = [_ev(a, depth + 1) for a in node.args]
            if node.func.id.lower() == "round" and len(args) == 2 and abs(args[1]) > 100:
                raise ValueError("Precision too large")
            return _bounded(funcs[node.func.id.lower()](*args))
        raise ValueError("Unsupported")

    try:
        tree = ast.parse(clean.replace("^", "**"), mode="eval")
        if sum(1 for _ in ast.walk(tree)) > 64:
            return None
        res = _ev(tree.body)
        if not isinstance(res, (int, float)):
            return None
        return _fmt_num(float(res)), s
    except Exception:
        return None


# ---------------------------------------------------------------------------
# Offline Unit Conversions
# ---------------------------------------------------------------------------
_LENGTH_TO_M = {
    "mm": 0.001, "cm": 0.01, "m": 1.0, "km": 1000.0,
    "in": 0.0254, "inch": 0.0254, "inches": 0.0254,
    "ft": 0.3048, "foot": 0.3048, "feet": 0.3048,
    "yd": 0.9144, "mi": 1609.344, "mile": 1609.344, "miles": 1609.344,
}
_WEIGHT_TO_KG = {
    "mg": 1e-6, "g": 0.001, "kg": 1.0, "t": 1000.0,
    "oz": 0.0283495, "lb": 0.45359237, "lbs": 0.45359237,
}
_DATA_TO_B = {
    "b": 1.0, "kb": 1024.0, "mb": 1024.0**2, "gb": 1024.0**3, "tb": 1024.0**4,
}
_TIME_TO_S = {
    "s": 1.0, "sec": 1.0, "secs": 1.0,
    "min": 60.0, "mins": 60.0, "hr": 3600.0, "hrs": 3600.0, "h": 3600.0,
    "day": 86400.0, "days": 86400.0, "d": 86400.0,
}
_TEMP_UNITS = {"c": "°C", "celsius": "°C", "f": "°F", "fahrenheit": "°F", "k": "K", "kelvin": "K"}

_UNIT_RE = re.compile(r"^\s*(-?\d+(?:,\d{3})*(?:\.\d+)?)\s*([a-zA-Z]+)\s+(?:to|in)\s+([a-zA-Z]+)\s*$", re.IGNORECASE)


def eval_unit_conversion(expr: str) -> tuple[str, str] | None:
    m = _UNIT_RE.match(expr)
    if not m:
        return None
    val = float(m.group(1).replace(",", ""))
    u_from = m.group(2).lower()
    u_to = m.group(3).lower()

    # Temperature
    if u_from in _TEMP_UNITS and u_to in _TEMP_UNITS:
        sf, st = _TEMP_UNITS[u_from], _TEMP_UNITS[u_to]
        if sf == st:
            res = val
        else:
            # Convert to C first
            c = val if sf == "°C" else ((val - 32.0) * 5.0 / 9.0 if sf == "°F" else val - 273.15)
            res = c if st == "°C" else (c * 9.0 / 5.0 + 32.0 if st == "°F" else c + 273.15)
        return f"{_fmt_num(res)} {st}", f"{val:g} {sf} → {st}"

    for table in (_LENGTH_TO_M, _WEIGHT_TO_KG, _DATA_TO_B, _TIME_TO_S):
        if u_from in table and u_to in table:
            res = val * table[u_from] / table[u_to]
            return f"{_fmt_num(res)} {u_to}", f"{val:g} {u_from} → {u_to}"
    return None


# ---------------------------------------------------------------------------
# Cached Currency Conversion (open.er-api.com, 12h TTL)
# ---------------------------------------------------------------------------
_FX_CODES = {
    "usd", "eur", "gbp", "inr", "jpy", "aud", "cad", "chf", "cny", "hkd",
    "sgd", "nzd", "sek", "nok", "krw", "mxn", "brl", "zar", "aed", "sar",
}
_fx_rates: dict[str, float] | None = None
_fx_ts: float = 0.0
_fx_fetching = False
_fx_error = ""
_fx_last_attempt = 0.0


class CurrencyEvents(QObject):
    changed = pyqtSignal()


_FX_EVENTS = None


def currency_events():
    global _FX_EVENTS
    if _FX_EVENTS is None:
        _FX_EVENTS = CurrencyEvents(QCoreApplication.instance())
    return _FX_EVENTS


@dataclass(frozen=True)
class CurrencyResult:
    title: str
    subtitle: str
    state: str
    value: str = ""



def _load_fx_cache() -> dict[str, float] | None:
    global _fx_rates, _fx_ts
    if _fx_rates is not None:
        return _fx_rates
    try:
        if FX_CACHE_FILE.exists():
            raw = json.loads(FX_CACHE_FILE.read_text(encoding="utf-8"))
            if isinstance(raw, dict) and isinstance(raw.get("rates"), dict):
                _fx_rates = {k.lower(): float(v) for k, v in raw["rates"].items() if math.isfinite(float(v)) and float(v) > 0} or None
                _fx_ts = float(raw.get("ts", 0.0))
                return _fx_rates
    except Exception:
        pass
    return None


def _refresh_fx_async() -> None:
    global _fx_fetching, _fx_last_attempt
    if _fx_fetching or (_fx_last_attempt and time.monotonic() - _fx_last_attempt < 30):
        return
    _fx_fetching = True
    _fx_last_attempt = time.monotonic()
    events = currency_events()

    def _worker() -> None:
        global _fx_rates, _fx_ts, _fx_fetching, _fx_error
        try:
            req = urllib.request.Request(
                "https://open.er-api.com/v6/latest/USD",
                headers={"User-Agent": "WinBar/1.0"},
            )
            with urllib.request.urlopen(req, timeout=4.0) as resp:
                data = json.loads(resp.read().decode("utf-8"))
            if isinstance(data, dict) and isinstance(data.get("rates"), dict):
                rates = {k.lower(): float(v) for k, v in data["rates"].items() if math.isfinite(float(v)) and float(v) > 0}
                if not rates:
                    raise ValueError("No usable exchange rates")
                _fx_rates = rates
                _fx_error = ""
                _fx_ts = time.time()
                FX_CACHE_FILE.parent.mkdir(parents=True, exist_ok=True)
                FX_CACHE_FILE.write_text(json.dumps({"ts": _fx_ts, "rates": _fx_rates}), encoding="utf-8")
            else:
                raise ValueError("No exchange rates in response")
        except Exception as exc:
            _fx_error = "Could not fetch exchange rates. Check your connection and retry in 30 seconds."
            logging.debug("FX refresh failed: %s", exc)
        finally:
            _fx_fetching = False
            try:
                events.changed.emit()
            except RuntimeError:
                pass

    threading.Thread(target=_worker, name="WinBar-FX", daemon=True).start()


def eval_currency_conversion(expr: str) -> CurrencyResult | None:
    m = _UNIT_RE.match(expr)
    if not m:
        return None
    u_from = m.group(2).lower()
    u_to = m.group(3).lower()
    if u_from not in _FX_CODES or u_to not in _FX_CODES:
        return None
    val = float(m.group(1).replace(",", ""))
    rates = _load_fx_cache()
    if rates is None or (time.time() - _fx_ts) > FX_TTL_SEC:
        _refresh_fx_async()
    if rates and u_from in rates and u_to in rates and rates[u_from] > 0:
        res = val * (rates[u_to] / rates[u_from])
        age = max(0, int((time.time() - _fx_ts) / 60))
        stale = time.time() - _fx_ts > FX_TTL_SEC
        value = f"{res:,.2f} {u_to.upper()}"
        return CurrencyResult(value, f"{val:,.2f} {u_from.upper()} → {u_to.upper()} · rates {age} min old" + (" · offline/stale" if stale else ""), "stale" if stale else "ready", value)
    if _fx_error and not _fx_fetching:
        return CurrencyResult("Rates unavailable", _fx_error, "error")
    if rates and not _fx_fetching:
        return CurrencyResult("Currency unavailable", "This currency is not included in the latest rates.", "error")
    return CurrencyResult("Fetching rates…", f"{val:g} {u_from.upper()} → {u_to.upper()}", "loading")


# ---------------------------------------------------------------------------
# Fast Debounced File & Folder Search
# ---------------------------------------------------------------------------
def search_user_files(
    query: str,
    limit: int = 5,
    max_depth: int = 3,
    is_cancelled: Callable[[], bool] | None = None,
) -> list[SpotlightResult]:
    q = query.strip().lower()
    if len(q) < 2:
        return []
    home = Path.home()
    roots = [home / "Desktop", home / "Downloads", home / "Documents", home / "Music", home / "Pictures"]
    hits: list[tuple[float, Path, bool]] = []
    skip_dirs = {"node_modules", ".git", "__pycache__", ".venv", "venv", "AppData"}

    for root in roots:
        if not root.exists():
            continue
        base_depth = len(root.parts)
        for dirpath, dirnames, filenames in os.walk(root):
            if is_cancelled and is_cancelled():
                return []
            depth = len(Path(dirpath).parts) - base_depth
            if depth >= max_depth:
                dirnames[:] = []
            else:
                dirnames[:] = [d for d in dirnames if d not in skip_dirs and not d.startswith(".")]

            for dname in dirnames:
                s = _fuzzy_score(q, dname)
                if s >= 55.0:
                    p = Path(dirpath) / dname
                    hits.append((s - 8.0 + frecency_boost("file", str(p)), p, True))
            for fname in filenames:
                if fname.startswith("."):
                    continue
                s = _fuzzy_score(q, fname)
                if s >= 58.0:
                    p = Path(dirpath) / fname
                    hits.append((s + frecency_boost("file", str(p)), p, False))
            if len(hits) >= 40:
                break

    hits.sort(key=lambda x: (-x[0], x[1].name.lower()))
    out: list[SpotlightResult] = []
    for score, p, is_dir in hits[:limit]:
        try:
            st = p.stat()
            sz = "" if is_dir else _format_size(st.st_size)
            mtime = time.strftime("%b %d, %Y", time.localtime(st.st_mtime))
        except Exception:
            sz, mtime = "", ""
        out.append(
            SpotlightResult(
                kind="file",
                title=p.name,
                subtitle=str(p.parent),
                tag="Folder" if is_dir else "File",
                icon_name="folder" if is_dir else "app_window",
                target=str(p),
                score=score,
                extra={"size": sz, "modified": mtime, "is_dir": "1" if is_dir else "0"},
            )
        )
    return out


def _format_size(n: int) -> str:
    val = float(max(0, n))
    for unit in ("B", "KB", "MB", "GB", "TB"):
        if val < 1024.0 or unit == "TB":
            return f"{val:.1f} {unit}" if unit != "B" else f"{int(val)} B"
        val /= 1024.0
    return f"{val:.1f} TB"


# ---------------------------------------------------------------------------
# Web Bangs & URL Detection
# ---------------------------------------------------------------------------
_BANGS = {
    "g": ("Google Search", "https://www.google.com/search?q={q}", "globe"),
    "yt": ("YouTube Search", "https://www.youtube.com/results?search_query={q}", "media_play"),
    "gh": ("GitHub Search", "https://github.com/search?q={q}", "globe"),
    "w": ("Wikipedia", "https://en.wikipedia.org/wiki/Special:Search?search={q}", "globe"),
}


def parse_web_bang(query: str) -> SpotlightResult | None:
    parts = query.strip().split(None, 1)
    if len(parts) == 2 and parts[0].lower() in _BANGS and parts[1].strip():
        label, tpl, ic = _BANGS[parts[0].lower()]
        term = parts[1].strip()
        return SpotlightResult(
            kind="web",
            title=f'{label}: "{term}"',
            subtitle=f"Open in default browser ({parts[0].lower()} bang)",
            tag="Web",
            icon_name=ic,
            target=tpl.format(q=urllib.parse.quote(term)),
            score=95.0,
        )
    q = query.strip()
    if "." in q and " " not in q and not q.startswith(".") and re.match(r"^(https?://)?[a-zA-Z0-9\-]+\.[a-zA-Z]{2,}", q):
        url = q if q.startswith(("http://", "https://")) else f"https://{q}"
        return SpotlightResult(
            kind="web",
            title=f"Open {q}",
            subtitle=url,
            tag="URL",
            icon_name="globe",
            target=url,
            score=90.0,
        )
    return None

