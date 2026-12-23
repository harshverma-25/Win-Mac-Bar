"""Bounded, in-memory clipboard capture with Windows exclusion metadata."""
MAX_ENTRY_BYTES = 64 * 1024
MAX_ENTRIES = 20


def capture(history: list[str], mime, enabled: bool) -> bool:
    if not enabled:
        history.clear()
        return False
    if mime is None or not mime.hasText():
        return False
    formats = set(mime.formats())
    def names(name):
        return (name, f'application/x-qt-windows-mime;value="{name}"')
    if any(name in formats for name in names("ExcludeClipboardContentFromMonitorProcessing")):
        return False
    for name in names("CanIncludeInClipboardHistory"):
        if name in formats and int.from_bytes(bytes(mime.data(name))[:4], "little") == 0:
            return False
    if "application/x-kde-passwordManagerHint" in formats:
        return False
    text = mime.text()
    if not text or len(text) > MAX_ENTRY_BYTES or len(text.encode("utf-8")) > MAX_ENTRY_BYTES:
        return False
    if text in history:
        history.remove(text)
    history.insert(0, text)
    del history[MAX_ENTRIES:]
    return True
