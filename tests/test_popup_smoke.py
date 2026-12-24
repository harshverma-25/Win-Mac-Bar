import os
import unittest

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PyQt6.QtWidgets import QApplication
from winbar.config import ConfigManager
from winbar.popups import extras, items
from winbar.services import system_info as si
from winbar.services.local_player import BuiltInMusicPlayer
from winbar.services.media_service import MediaService
from winbar.services.update_service import UpdateInfo
from winbar.settings_window import SettingsWindow
from winbar.theme import ThemeWatcher, build_tokens
from winbar.ui.media_popup import MediaPopup
from winbar.ui.spotlight_popup import SpotlightPopup
from winbar.ui.update_dialog import UpdateDialog


class AllPopupSmokeTests(unittest.TestCase):
    """Instantiate every popup and Settings page to catch missing imports or broken constructors."""

    def test_all_popups_and_settings_pages_instantiate(self):
        app = QApplication.instance() or QApplication([])
        tok = build_tokens("adaptive_glass", "dark", "system")
        cfg = ConfigManager()
        tw = ThemeWatcher()
        svc = MediaService()
        lp = BuiltInMusicPlayer()
        vol = si.VolumeController()

        try:
            sw = SettingsWindow(cfg, tw)
            for i in range(6):
                sw.select_page(i)
                app.processEvents()
            sw.close()

            popups = [
                SpotlightPopup(tok, clipboard_history=["a"], enable_clipboard=True),
                MediaPopup(tok, media_service=svc, local_player=lp),
                UpdateDialog(UpdateInfo("2.0.3", "v2.0.3", "https://example.com", "notes", "", "", "", ""), tok),
                items.ControlCenterPopup(
                    tok, vol, si.NetworkStatus(), 70, False, False,
                    lambda: False, lambda: None, lambda v: None, lambda v: None, lambda: None,
                    media_service=svc, local_player=lp, bt_status=si.BluetoothStatus(),
                ),
                items.BatteryPopup(tok, si.BatteryStatus(True, 80, True, True), True, lambda: None),
                items.BluetoothPopup(tok, si.BluetoothStatus()),
                items.WifiPopup(tok, si.NetworkStatus()),
                items.VolumePopup(tok, vol, lambda v: None),
                items.CalendarPopup(tok),
                items.UserPopup(tok, lambda: None, lambda: None),
                items.OverflowPopup(tok, ["display"], {"display": {"label": "Display", "icon": "brightness"}}, lambda w: None),
                extras.DisplayPopup(tok, 75, lambda v: None),
                extras.KeepAwakePopup(tok, False, "", lambda m: None),
                extras.ScreenshotPopup(tok),
                extras.ClipboardPopup(tok, ["sample"], lambda: None),
                extras.TimerPopup(tok, 1500, False, lambda s: None, lambda: None, lambda: None),
                extras.NotesPopup(tok),
                extras.RecycleBinPopup(tok, lambda: None),
                extras.PowerPlanPopup(tok),
                extras.WeatherPopup(tok, "24°C", "Clear", lambda: None),
                extras.ActiveAppPopup(tok, "Brave", 0, lambda: None),
                extras.SystemStatsPopup(tok, 12.0),
                extras.NetTrafficPopup(tok),
                extras.CapsLockPopup(tok),
            ]
            for pop in popups:
                pop.close()
                app.processEvents()
        finally:
            svc.stop()


if __name__ == "__main__":
    unittest.main()
