from pathlib import Path
import tempfile
import unittest
from zipfile import ZipFile

from fetch_rc_profile_package import select, unpack


class ProfileSourceTests(unittest.TestCase):
    def test_only_successful_main_dispatch_on_exact_commit(self):
        repo = {"full_name": "owner/project"}
        run = dict(id=42, repository=repo, head_repository=repo, head_branch="main",
                   head_sha="sha", event="workflow_dispatch", status="completed",
                   conclusion="success", path=".github/workflows/community-release.yml")
        select(run, "owner/project", "sha", "42")
        for key, value in dict(id=43, head_repository={"full_name": "fork/project"},
                               head_branch="feature", head_sha="other", event="pull_request",
                               conclusion="failure", status="queued", path="other.yml").items():
            with self.subTest(key=key), self.assertRaises(ValueError):
                select({**run, key: value}, "owner/project", "sha", "42")

    def test_mismatched_sidecar_blocks_extraction(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            name = "lawkb-v0.1.0-windows-x64.zip"
            archive = folder / "outer.zip"
            with ZipFile(archive, "w") as outer:
                outer.writestr(name, b"bad")
                outer.writestr(name + ".sha256", "0" * 64)
            with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                unpack(archive, folder, "-windows-x64.zip")
            self.assertFalse((folder / "tree").exists())
