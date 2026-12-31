"""Regression tests for the Windows settings smoke fixture, not packaged files."""
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

from smoke_settings_center import remove_staged_exe


def locked(code=32):
    error = PermissionError("locked test fixture")
    error.winerror = code
    return error


class SettingsCleanupTests(unittest.TestCase):
    @patch("smoke_settings_center.time.sleep")
    def test_transient_sharing_violation(self, sleep):
        path = Mock()
        path.unlink.side_effect = [locked(), locked(), None]
        remove_staged_exe(path)
        self.assertEqual(path.unlink.call_count, 3)
        self.assertEqual(sleep.call_count, 2)

    @patch("smoke_settings_center.time.sleep")
    def test_persistent_sharing_violation_propagates(self, sleep):
        path = Mock()
        path.unlink.side_effect = locked()
        with self.assertRaises(PermissionError):
            remove_staged_exe(path)
        self.assertEqual(path.unlink.call_count, 7)
        self.assertLessEqual(sum(c.args[0] for c in sleep.call_args_list), 3.2)

    @patch("smoke_settings_center.time.sleep")
    def test_other_permission_errors_fail_immediately(self, sleep):
        path = Mock()
        path.unlink.side_effect = locked(5)
        with self.assertRaises(PermissionError):
            remove_staged_exe(path)
        sleep.assert_not_called()

    @unittest.skipUnless(os.name == "nt", "requires Windows sharing semantics")
    def test_real_open_handle_released_before_retry(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "lawkb-desktop.exe"
            path.write_bytes(b"fixture")
            with path.open("rb") as handle:
                with patch("smoke_settings_center.time.sleep", side_effect=lambda _: handle.close()) as wait:
                    remove_staged_exe(path)
                    wait.assert_called_once()
            self.assertFalse(path.exists())
