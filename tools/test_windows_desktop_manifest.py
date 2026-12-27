"""Offline manifest contract and desktop CI wiring tests."""
from pathlib import Path
import unittest
import xml.etree.ElementTree as ET

from check_windows_desktop_manifest import inspect_manifest

MANIFEST = b"""<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
<requestedExecutionLevel level="asInvoker" uiAccess="false"/>
</requestedPrivileges></security></trustInfo>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
<dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
<dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
<heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType>
</windowsSettings></application>
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
<supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
</application></compatibility>
<dependency><dependentAssembly><assemblyIdentity name="Microsoft.Windows.Common-Controls"
 version="6.0.0.0" type="win32"/></dependentAssembly></dependency></assembly>"""


class ManifestTests(unittest.TestCase):
    def test_gpui_manifest_preserves_required_desktop_behavior(self):
        errors, warnings = inspect_manifest(MANIFEST)
        self.assertEqual(errors, [])
        self.assertEqual(len(warnings), 1)
        self.assertIn("longPathAware", warnings[0])

    def test_long_path_declaration(self):
        data = MANIFEST.replace(b"</windowsSettings>", b'<longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware></windowsSettings>')
        self.assertEqual(inspect_manifest(data), ([], []))

    def test_fails_when_manifest_regresses_desktop_dpi_and_privileges(self):
        errors, _ = inspect_manifest(MANIFEST.replace(b"PerMonitorV2", b"System")
                                      .replace(b"asInvoker", b"requireAdministrator"))
        self.assertEqual(len(errors), 2)

    def test_cli_style_missing_gpui_settings_is_not_desktop_pass(self):
        errors, _ = inspect_manifest(b'<assembly xmlns="urn:schemas-microsoft-com:asm.v1" />')
        self.assertGreaterEqual(len(errors), 5)

    def test_invalid_xml_is_not_a_pass(self):
        with self.assertRaises(ET.ParseError):
            inspect_manifest(b"not a manifest")

    def test_desktop_ci_has_distinct_build_and_smoke_stages(self):
        path = Path(__file__).resolve().parents[1] / ".github/workflows/desktop-native.yml"
        workflow = path.read_text(encoding="utf8")
        for marker in (
            "ubuntu-latest, macos-latest, windows-latest",
            "cargo test --locked -p lawkb-desktop --features driver",
            "cargo build --locked -p lawkb-desktop --features gpui-ui",
            "cargo build --locked -p lawkb-cli -p lawkb-worker",
            "cargo build --locked -p lawkb-desktop --features driver",
            "if: runner.os != 'Linux'",
            "if: runner.os == 'Linux'",
            "xvfb-run -a",
            "python tools/smoke_desktop_navigation.py",
            "python tools/smoke_chat_sessions.py",
            "python tools/check_windows_desktop_manifest.py",
            "contents: read",
        ):
            self.assertIn(marker, workflow)
        # The hardware IME and real-reader scripts require an owner and an
        # interactive desktop: they must not be scheduled by unattended CI.
        self.assertNotIn("smoke_windows_ime_uia.py", workflow)
        self.assertNotIn("smoke_windows_narrator.py", workflow)


if __name__ == "__main__":
    unittest.main()
