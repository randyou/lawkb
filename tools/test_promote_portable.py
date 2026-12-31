from pathlib import Path
import tempfile
import unittest
import zipfile

from promote_portable import compare, inventory, promote, unpack, write_archive


class PromotionTest(unittest.TestCase):
    def test_allowlist(self):
        before = {"README.md": "old", "bin/lawkb-worker": "locked"}
        compare(before, {**before, "README.md": "new"})
        for after in ({}, {**before, "unlisted": "file"}, {**before, "bin/lawkb-worker": "other"}):
            with self.assertRaises(ValueError):
                compare(before, after)

    def test_round_trip(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "lawkb-x").mkdir()
            (root / "lawkb-x/bin").write_bytes(b"payload")
            for ext, mode in ((".zip", 0o644), (".tar.gz", 0o755)):
                path = root / ("lawkb-x" + ext)
                modes = {"lawkb-x/bin": mode}
                write_archive(path, root, modes)
                result = root / ("check" + ext)
                self.assertEqual(unpack(path, "lawkb-x", result), modes)
                self.assertEqual(inventory(result / "lawkb-x"), inventory(root / "lawkb-x"))
                with self.assertRaisesRegex(ValueError, "digest mismatch"):
                    promote(path, "bad", "a" * 40, root, root / "notes")

    def test_reject_escape(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            path = root / "lawkb-x.zip"
            with zipfile.ZipFile(path, "x") as z:
                z.writestr("lawkb-x/../other", b"data")
            with self.assertRaisesRegex(ValueError, "archive path"):
                unpack(path, "lawkb-x", root)
            self.assertFalse((root / "other").exists())
