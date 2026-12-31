"""Guard public documentation paths and isolate the quick start from user files."""
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]


class UserDocsTest(unittest.TestCase):
    def test_relative_links(self):
        for name in ("README.md", "docs/usage.md", "docs/design/desktop-guidelines.md"):
            path = ROOT / name
            for link in re.findall(r"\]\(([^)]+)\)", path.read_text("utf8")):
                target = link.partition("#")[0]
                if target and not target.startswith(("https:", "http:")):
                    self.assertTrue((path.parent / target).exists(), (name, link))

    def test_quickstart_has_private_directories(self):
        text = (ROOT / "README.md").read_text("utf8")
        self.assertIn("mktemp -d", text)
        self.assertIn("[guid]::NewGuid()", text)
        self.assertNotIn("../sample.txt", text)
        self.assertNotIn("../demo", text)
        for line in text.splitlines():
            if "--workspace" in line:
                self.assertIn('--workspace "$demo/kb"', line)
