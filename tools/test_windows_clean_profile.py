from __future__ import annotations

import json
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "test-windows-clean-profile.ps1"
PROBE = ROOT / "scripts" / "windows-clean-profile-probe.cs"
FIXTURE_DIR = ROOT / "tests" / "fixtures" / "windows-clean-profile"
EVIDENCE = ROOT / "reports" / "acceptance" / "windows-clean-profile-evidence.json"


class WindowsCleanProfileHarnessTests(unittest.TestCase):
    def test_windows_powershell_script_is_ascii_safe(self) -> None:
        data = SCRIPT.read_bytes()
        self.assertTrue(data)
        self.assertTrue(all(byte < 128 for byte in data))
        self.assertIn(b"$ErrorActionPreference = \"Stop\"", data)

    def test_script_enforces_clean_profile_and_bounded_cleanup(self) -> None:
        text = SCRIPT.read_text(encoding="utf-8")
        for expected in (
            'refusing to run because HKCU LawKB uninstall metadata already exists',
            'refusing to run because a Desktop LawKB shortcut already exists',
            'refusing to run because the default per-user LawKB install already exists',
            '$env:USERPROFILE = $profileHome',
            '$env:APPDATA = $profileRoaming',
            '$env:LOCALAPPDATA = $profileLocal',
            '$env:TEMP = $profileTemp',
            '$env:PATH = "$windowsRoot\\System32;$windowsRoot"',
            'development tools remain visible to child processes',
            'Remove-SafeWorkRoot $workRoot $systemTemp',
        ):
            self.assertIn(expected, text)

    def test_script_exercises_installer_cli_desktop_and_uninstall(self) -> None:
        text = SCRIPT.read_text(encoding="utf-8")
        for expected in (
            '"/S /D=$installRoot"',
            '"cli-init"',
            '"cli-import-index"',
            '"cli-search"',
            '"cli-backup-create"',
            '"cli-backup-restore"',
            '"cli-restored-index-rebuild"',
            '"cli-restored-search"',
            '[LawKbPeInspector]::GetSubsystem($desktop)',
            'GPUI window opened',
            'existing desktop activation requested',
            'visible_console_windows',
            'app_directory_removed = $true',
            'sentinel_outside_app_preserved = $true',
        ):
            self.assertIn(expected, text)

    def test_native_probe_observes_console_windows_and_pe_subsystem(self) -> None:
        text = PROBE.read_text(encoding="utf-8")
        for expected in (
            "class LawKbPeInspector",
            "peOffset + 24 + 68",
            "class LawKbWindowProbe",
            "CreateToolhelp32Snapshot",
            "EnumWindows",
            "IsWindowVisible",
            "conhost.exe",
            "openconsole.exe",
            "windowsterminal.exe",
            "Thread.Sleep(20)",
        ):
            self.assertIn(expected, text)

    def test_utf8_law_fixture_supports_exact_phrase_assertion(self) -> None:
        fixture = (FIXTURE_DIR / "labour-contract-law.md").read_text(encoding="utf-8")
        query = (FIXTURE_DIR / "query.txt").read_text(encoding="utf-8").strip()
        phrase = (FIXTURE_DIR / "expected-phrase.txt").read_text(encoding="utf-8").strip()
        self.assertIn(phrase, fixture)
        self.assertIn("劳动合同", query)
        self.assertIn("第三十七条", fixture)

    def test_recorded_acceptance_evidence_passed_without_overclaiming(self) -> None:
        evidence = json.loads(EVIDENCE.read_text(encoding="utf-8"))
        self.assertEqual(evidence["result"], "passed")
        self.assertEqual(evidence["scope"], "clean-profile-not-clean-vm")
        self.assertEqual(evidence["install"]["exit_code"], 0)
        self.assertEqual(evidence["install"]["shortcuts_created"], 2)
        self.assertTrue(evidence["install"]["payload_verified"])
        self.assertEqual(evidence["cli"]["import"]["blocks_created"], 5)
        self.assertEqual(evidence["cli"]["search"]["mode"], "hybrid")
        self.assertEqual(evidence["cli"]["search"]["evidence_status"], "sufficient")
        self.assertEqual(evidence["cli"]["search"]["expected_phrase_rank"], 1)
        self.assertEqual(evidence["cli"]["backup"]["restored_search_mode"], "hybrid")
        self.assertEqual(evidence["desktop"]["pe_subsystem"]["value"], 2)
        self.assertEqual(
            evidence["desktop"]["second_instance"]["exit_code"],
            0,
        )
        self.assertTrue(evidence["desktop"]["second_instance"]["activation_requested"])
        self.assertEqual(
            evidence["visible_window_check"]["cli_and_worker"]["visible_windows"],
            [],
        )
        self.assertEqual(
            evidence["visible_window_check"]["desktop"]["visible_console_windows"],
            [],
        )
        self.assertTrue(evidence["uninstall"]["sentinel_outside_app_preserved"])
        self.assertTrue(evidence["cleanup"]["work_directory_removed"])
        self.assertIn("not a clean Windows VM", " ".join(evidence["limits"]))


if __name__ == "__main__":
    unittest.main()
