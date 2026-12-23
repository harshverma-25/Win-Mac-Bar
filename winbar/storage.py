"""Crash-resistant local text persistence with a previous-version backup."""

import os
from pathlib import Path
import tempfile


def atomic_write_text(path: Path, text: str, *, backup: bool = True) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, name = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    temporary = Path(name)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="") as stream:
            stream.write(text)
            stream.flush()
            os.fsync(stream.fileno())
        if backup and path.exists():
            atomic_write_text(path.with_name(path.name + ".bak"), path.read_text(encoding="utf-8"), backup=False)
        os.replace(temporary, path)
    finally:
        temporary.unlink(missing_ok=True)
