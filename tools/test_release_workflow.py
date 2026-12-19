#!/usr/bin/env python3
"""Static workflow checks for the cross-platform release artifact job."""

from __future__ import annotations

from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = ROOT / ".github" / "workflows" / "community-release.yml"
LEGACY_WORKFLOW = ROOT / ".github" / "workflows" / "release-packages.yml"
sys.path.insert(0, str(ROOT / "tools"))

import package_release


class ReleaseWorkflowTests(unittest.TestCase):
    def test_community_release_workflow_covers_three_platform_policies(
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
            "scripts\\package-windows.ps1",
            "scripts/package-macos-self-signed.sh",
            "scripts/package-linux-official.sh",
            "--external-self-signed",
            "tools/sign_linux_self_signed_release.py",
            "--mode community",
            "actions/upload-artifact@v4",
            "timeout-minutes: 180",
            "timeout-minutes: 240",
            "github.ref_type == 'tag'",
            "permissions:\n      contents: write",
            "gh release upload",
        ):
            self.assertIn(required, text)

    def test_community_release_workflow_requests_only_github_token(
        self,
    ) -> None:
        text = WORKFLOW.read_text(encoding="utf-8")
        self.assertNotIn("--require-signed", text)
        self.assertNotIn("pull_request_target", text)
        self.assertIn("secrets.GITHUB_TOKEN", text)
        self.assertNotIn("secrets.", text.replace("secrets.GITHUB_TOKEN", ""))
        self.assertNotIn("NSIS", text)

    def test_legacy_unsigned_workflow_is_not_tag_publishable(self) -> None:
        text = LEGACY_WORKFLOW.read_text(encoding="utf-8")
        self.assertIn("workflow_dispatch:", text)
        self.assertNotIn('tags: ["v*"]', text)

    def test_default_release_input_is_a_supported_semver(self) -> None:
        self.assertIsNotNone(
            package_release.VERSION_PATTERN.fullmatch("0.1.0-community.1")
        )


if __name__ == "__main__":
    unittest.main()
