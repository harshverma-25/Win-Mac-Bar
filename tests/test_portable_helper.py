"""Exercise the real PowerShell helper with disposable files and a stub launcher."""
import json
import ctypes
from ctypes import wintypes
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest

HELPER = Path(__file__).resolve().parents[1] / "assets/update-portable.ps1"
POWERSHELL = Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32/WindowsPowerShell/v1.0/powershell.exe"


@unittest.skipUnless(sys.platform == "win32", "Windows PowerShell integration")
class PortableHelperTests(unittest.TestCase):
    def run_helper(self, fail_first_launch=False, locked_target=False):
        with tempfile.TemporaryDirectory(prefix="winbar helper test ") as directory:
            root = Path(directory)
            target, source = root / "WinBar old.exe", root / "download.exe"
            target.write_bytes(b"old portable executable")
            source.write_bytes(b"new portable executable")
            parent = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"], creationflags=0x08000000)
            request = root / "request.json"
            request.write_text(json.dumps({"parent_pid": parent.pid, "source": str(source), "target": str(target)}))
            harness = root / "harness.ps1"
            # No executable is actually launched: only file replacement and parent waiting are real.
            harness.write_text('''param([string]$Helper, [string]$Request, [string]$FailFirst)
$script:launchCount = 0
function global:Start-Process {
    param($FilePath, $WorkingDirectory, $WindowStyle)
    $script:launchCount++
    if ($FailFirst -eq 'yes' -and $script:launchCount -eq 1) { throw 'Simulated launch failure' }
}
& $Helper -RequestPath $Request
''')
            helper = subprocess.Popen([str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", str(harness), str(HELPER), str(request), "yes" if fail_first_launch else "no"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=0x08000000)
            lock_handle = None
            kernel = ctypes.WinDLL("kernel32", use_last_error=True)
            kernel.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
            kernel.CreateFileW.restype = wintypes.HANDLE
            kernel.CloseHandle.argtypes = [wintypes.HANDLE]
            try:
                deadline = time.monotonic() + 15
                while not (root / "ready").exists() and helper.poll() is None and time.monotonic() < deadline:
                    time.sleep(0.05)
                self.assertTrue((root / "ready").exists(), "helper did not acknowledge readiness")
                # The helper must not replace the file merely because it has started.
                self.assertEqual(target.read_bytes(), b"old portable executable")
                if locked_target:
                    lock_handle = kernel.CreateFileW(str(target), 0x80000000, 1, None, 3, 0, None)
                    self.assertNotEqual(lock_handle, ctypes.c_void_p(-1).value)
                parent.terminate()
                parent.wait(timeout=5)
                if locked_target:
                    time.sleep(0.8)
                    self.assertIsNone(helper.poll())
                    self.assertEqual(target.read_bytes(), b"old portable executable")
                    kernel.CloseHandle(lock_handle)
                    lock_handle = None
                stdout, stderr = helper.communicate(timeout=20)
                result = (root / "result.txt").read_text()
                self.assertEqual(target.read_bytes(), b"old portable executable" if fail_first_launch else b"new portable executable", result + stderr.decode(errors="replace"))
                if fail_first_launch:
                    self.assertIn("Previous executable restored", result)
                else:
                    backups = list(root.glob(".winbar-backup-*.exe"))
                    self.assertEqual(len(backups), 1)
                    self.assertEqual(backups[0].read_bytes(), b"old portable executable")
                self.assertFalse(list(root.glob(".winbar-update-*.exe")))
            finally:
                if lock_handle is not None:
                    kernel.CloseHandle(lock_handle)
                for process in (parent, helper):
                    if process.poll() is None:
                        process.terminate()
                        process.wait(timeout=5)
                helper.stdout.close()
                helper.stderr.close()

    def test_wait_replace_and_keep_backup(self):
        self.run_helper()

    def test_failed_launch_rolls_back(self):
        self.run_helper(fail_first_launch=True)

    def test_locked_target_is_retried(self):
        self.run_helper(locked_target=True)


if __name__ == "__main__":
    unittest.main()
