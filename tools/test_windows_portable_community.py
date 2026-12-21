from __future__ import annotations

import json
from pathlib import Path
import unittest


ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "test-windows-portable-community.ps1"
WORKFLOW = ROOT / ".github" / "workflows" / "community-release.yml"
EVIDENCE = ROOT / "reports" / "acceptance" / "windows-portable-community-evidence.json"
HOSTED_EVIDENCE = ROOT / "reports" / "acceptance" / "windows-portable-community-hosted-evidence.json"


class WindowsPortableCommunityTests(unittest.TestCase):
    def test_script_is_ascii_safe_and_exercises_portable_policy(self):
        text = SCRIPT.read_text(encoding="utf-8")
        self.assertTrue(all(ord(character) < 128 for character in text))
        for required in (
            "community-self-signed-v1",
            "portable-zip",
            "local-hash-char-ngram-v1:256",
            "optional_bge_ort_included",
            "cli-import-index",
            "cli-search",
            "cli-show-authority",
            "cli-backup-create",
            "cli-backup-restore",
            "cli-restored-index-rebuild",
            "cli-restored-search",
            "GPUI window opened",
            "existing desktop activation requested",
            "AllowUnavailableDesktop",
        ):
            self.assertIn(required, text)
        self.assertNotIn("build-windows-installer", text)
        self.assertNotIn("Get-AuthenticodeSignature", text)

    def test_workflow_smokes_zip_and_uploads_diagnostics(self):
        text = WORKFLOW.read_text(encoding="utf-8")
        self.assertIn("Smoke extracted portable ZIP in an isolated profile", text)
        self.assertIn("scripts/test-windows-portable-community.ps1", text)
        self.assertIn("-AllowUnavailableDesktop", text)
        self.assertIn("Upload portable smoke diagnostics", text)
        self.assertIn("lawkb-windows-portable-smoke-$", text)
        windows = text.split("  macos-self-signed:", 1)[0]
        for required in (
            "tools/prepare_windows_release_resources.py",
            "-p lawkb-worker --features fastembed-embeddings",
            "-EmbeddingPack .tmp/windows-release-resources/embedding-pack",
            "-OnnxRuntimeDll .tmp/windows-release-resources/onnxruntime/onnxruntime.dll",
            "-RequireBge",
        ):
            self.assertIn(required, windows)

    def test_recorded_run_revalidates_community_zip_without_bge_or_nsis(self):
        evidence = json.loads(EVIDENCE.read_text(encoding="utf-8"))
        self.assertEqual(evidence["result"], "passed")
        self.assertEqual(evidence["artifact"]["size_bytes"], 210_164_066)
        self.assertEqual(
            evidence["artifact"]["sha256"],
            "a1d744c7a69a7cacd1b913a55db2f5f0622e4df8d219f9a740a0dcf2bd8e50f2",
        )
        self.assertTrue(evidence["artifact"]["sidecar_matches"])
        self.assertEqual(evidence["package"]["release_artifact"], "portable-zip")
        self.assertFalse(evidence["package"]["signed"])
        self.assertFalse(evidence["package"]["optional_bge_ort_included"])
        self.assertTrue(evidence["package"]["powershell_verifier_passed"])
        self.assertTrue(evidence["package"]["python_community_verifier_passed"])
        self.assertEqual(
            evidence["cli"]["index_status"]["embedding_fingerprint"],
            "local-hash-char-ngram-v1:256",
        )
        self.assertEqual(evidence["cli"]["search"]["evidence_status"], "sufficient")
        self.assertTrue(evidence["cli"]["authority_show"]["expected_phrase_present"])
        self.assertTrue(evidence["cli"]["backup"]["index_rebuilt"])
        self.assertEqual(evidence["desktop"]["status"], "window-opened")
        self.assertTrue(evidence["desktop"]["single_instance"]["activation_requested"])

    def test_hosted_runner_evidence_keeps_window_and_cli_results(self):
        evidence = json.loads(HOSTED_EVIDENCE.read_text(encoding="utf-8"))
        self.assertEqual(evidence["result"], "passed")
        self.assertEqual(evidence["artifact"]["size_bytes"], 210_164_060)
        self.assertEqual(
            evidence["artifact"]["sha256"],
            "587dac65c28c1497d9f86868065f341de91fbaf1e8ba58331399e1681fafe544",
        )
        self.assertEqual(evidence["package"]["version"], "0.1.0-community.2")
        self.assertTrue(evidence["package"]["powershell_verifier_passed"])
        self.assertTrue(evidence["package"]["python_community_verifier_passed"])
        self.assertEqual(evidence["cli"]["search"]["expected_phrase_rank"], 1)
        self.assertTrue(evidence["cli"]["backup"]["index_rebuilt"])
        self.assertEqual(evidence["desktop"]["status"], "window-opened")
        self.assertTrue(evidence["desktop"]["single_instance"]["activation_requested"])
        self.assertEqual(
            evidence["desktop"]["window_probe"]["visible_console_windows"],
            [],
        )


if __name__ == "__main__":
    unittest.main()
