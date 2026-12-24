import re
import unittest
from pathlib import Path

import winbar

ROOT = Path(__file__).resolve().parent.parent


class VersionParityTests(unittest.TestCase):
    def test_version_matches_installer_and_readme(self):
        ver = winbar.__version__
        iss = (ROOT / "installer" / "WinBar.iss").read_text(encoding="utf-8")
        m = re.search(r'#define\s+MyAppVersion\s+"([^"]+)"', iss)
        self.assertIsNotNone(m, "MyAppVersion missing in installer/WinBar.iss")
        self.assertEqual(m.group(1), ver)

        readme = (ROOT / "README.md").read_text(encoding="utf-8")
        self.assertIn(f"WinBar-Setup-v{ver}.exe", readme)

    def test_spotlight_clear_clipboard_history(self):
        import os

        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        from PyQt6.QtWidgets import QApplication
        from winbar.theme import build_tokens
        from winbar.ui.spotlight_popup import SpotlightPopup

        app = QApplication.instance() or QApplication([])
        sp = SpotlightPopup(
            build_tokens("adaptive_glass", "dark", "system"),
            clipboard_history=["secret-token-123"],
            enable_clipboard=True,
        )
        self.assertEqual(sp._clipboard, ["secret-token-123"])
        sp.clear_clipboard_history()
        self.assertEqual(sp._clipboard, [])
        self.assertFalse(sp._enable_clipboard)
        sp.close()
        app.processEvents()


if __name__ == "__main__":
    unittest.main()

