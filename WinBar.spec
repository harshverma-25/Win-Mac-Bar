# -*- mode: python ; coding: utf-8 -*-

from pathlib import Path

ROOT = Path(SPECPATH)

HIDDEN_IMPORTS = [
    "winbar.settings_window",
    "winbar.popups.extras",
    "winbar.services.media_service",
    "winbar.services.local_player",
    "winbar.services.spotlight_service",
    "winbar.services.taskbar_service",
    "winbar.services.update_service",
    "winbar.ui.update_dialog",
    "winbar.ui.spotlight_popup",
    "winbar.ui.media_popup",
    "winbar.ui.media_bar",
    "winbar.ui.controls",
    "winbar.ui.motion",
]

a = Analysis(
    [str(ROOT / "winbar.py")],
    pathex=[str(ROOT)],
    binaries=[],
    datas=[(str(ROOT / "assets"), "assets")],
    hiddenimports=HIDDEN_IMPORTS,
    hookspath=[],
    hooksconfig={},
    runtime_hooks=[],
    excludes=["PIL", "Pillow"],
    noarchive=False,
    optimize=0,
)
pyz = PYZ(a.pure)

exe = EXE(
    pyz,
    a.scripts,
    [],
    exclude_binaries=True,
    name="WinBar",
    debug=False,
    bootloader_ignore_signals=False,
    strip=False,
    upx=True,
    console=False,
    disable_windowed_traceback=False,
    argv_emulation=False,
    target_arch=None,
    codesign_identity=None,
    entitlements_file=None,
    icon=[str(ROOT / "assets" / "winbar.ico")],
)
coll = COLLECT(
    exe,
    a.binaries,
    a.datas,
    strip=False,
    upx=True,
    upx_exclude=[],
    name="WinBar",
)
