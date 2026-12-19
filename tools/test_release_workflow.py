#!/usr/bin/env python3
"""Static workflow checks for the cross-platform release artifact job."""

from __future__ import annotations

from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = ROOT / ".github" / "workflows" / "release-packages.yml"
sys.path.insert(0, str(ROOT / "tools"))

import package_release


class ReleaseWorkflowTests(unittest.TestCase):
    def test_release_workflow_covers_three_platforms_and_unsigned_artifacts(
        self,
    ) -> None:
        text = WORKFLOW.read_text(encoding="utf-8")
        for required in (
            "workflow_dispatch:",
            'tags: ["v*"]',
            "ubuntu-latest",
            "macos-latest",
            "windows-latest",
            "cargo build --release -p lawkb-cli -p lawkb-worker",
            "cargo build --release -p lawkb-desktop --features gpui-ui",
            "tools/package_release.py",
            '"--skip-build"',
            "actions/upload-artifact@v4",
            "timeout-minutes: 180",
            "github.ref_type == 'tag'",
            "permissions:\n      contents: write",
            "gh release upload",
        ):
            self.assertIn(required, text)

    def test_release_workflow_does_not_claim_signing_or_request_broad_secrets(
        self,
    ) -> None:
        text = WORKFLOW.read_text(encoding="utf-8")
        self.assertNotIn("--sign-command", text)
        self.assertNotIn("--require-signed", text)
        self.assertNotIn("pull_request_target", text)
        self.assertIn("secrets.GITHUB_TOKEN", text)
        self.assertNotIn("secrets.", text.replace("secrets.GITHUB_TOKEN", ""))

    def test_default_release_input_is_a_supported_semver(self) -> None:
        self.assertIsNotNone(package_release.VERSION_PATTERN.fullmatch("0.1.0-dev"))


if __name__ == "__main__":
    unittest.main()
