from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from zipfile import ZipFile

import prepare_windows_release_resources as resources


class WindowsReleaseResourcesTests(unittest.TestCase):
    def test_unexpected_or_corrupt_runtime_cannot_replace_existing_dll(self):
        for name in ("wrong", resources.ORT_NAME):
            with self.subTest(name=name), TemporaryDirectory() as folder:
                root = Path(folder)
                archive = root / "runtime.zip"
                destination = root / "onnxruntime.dll"
                destination.write_bytes(b"existing")
                with ZipFile(archive, "w") as package:
                    package.writestr(f"{name}/lib/onnxruntime.dll", b"invalid")
                with self.assertRaises(resources.ResourceError):
                    resources.extract_runtime(archive, destination)
                self.assertEqual(destination.read_bytes(), b"existing")
                self.assertEqual(set(root.iterdir()), {archive, destination})
