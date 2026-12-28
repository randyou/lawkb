"""Offline manifest contract and desktop CI wiring tests."""
from pathlib import Path
import unittest
import struct
import tempfile
from types import SimpleNamespace
from unittest.mock import patch
import xml.etree.ElementTree as ET

from check_windows_desktop_manifest import inspect_manifest, read_pe_stack_reserve
from smoke_chat_sessions import drive
from stage_windows_desktop import enable_long_paths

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
    def test_brand_icon_checks_every_payload_and_group(self):
        from check_windows_desktop_manifest import check_brand_icon
        ico = Path(__file__).resolve().parents[1] / "assets/brand/lawkb.ico"
        data = ico.read_bytes()
        count, = struct.unpack_from("<H", data, 4)
        group = bytearray(data[:6])
        images = {}
        for i in range(count):
            start = 6 + i * 16
            size, offset = struct.unpack_from("<II", data, start + 8)
            group.extend(data[start:start + 12] + struct.pack("<H", 101 + i))
            images[101 + i] = data[offset:offset + size]

        def resource(path, number, kind):
            if kind == 14 and number == 1:
                return bytes(group)
            self.assertEqual(kind, 3)
            return images[number]

        with patch("check_windows_desktop_manifest.read_resource", side_effect=resource):
            self.assertEqual(check_brand_icon(Path("desktop.exe"), ico), 10)
            images[100 + count] = b"wrong"
            with self.assertRaisesRegex(ValueError, "content mismatch"):
                check_brand_icon(Path("desktop.exe"), ico)
            group[6] ^= 1
            with self.assertRaisesRegex(ValueError, "metadata mismatch"):
                check_brand_icon(Path("desktop.exe"), ico)
            group.pop()
            with self.assertRaisesRegex(ValueError, "directory"):
                check_brand_icon(Path("desktop.exe"), ico)

    def test_gpui_manifest_preserves_required_desktop_behavior(self):
        errors, warnings = inspect_manifest(MANIFEST)
        self.assertEqual(errors, [])
        self.assertEqual(len(warnings), 1)
        self.assertIn("longPathAware", warnings[0])

    def test_staging_is_idempotent_and_preserves_gpui_settings(self):
        data = enable_long_paths(MANIFEST)
        self.assertEqual(inspect_manifest(data), ([], []))
        self.assertEqual(enable_long_paths(data), data)
        with self.assertRaises(ValueError):
            enable_long_paths(data.replace(b">true<", b">false<"))
        with self.assertRaises(ValueError):
            enable_long_paths(MANIFEST.replace(b"asInvoker", b"requireAdministrator"))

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

    def test_stack_reserve_is_read_without_executing_the_binary(self):
        with tempfile.TemporaryDirectory() as raw:
            path = Path(raw) / "test.exe"
            for magic, kind, expected in ((0x20B, "<Q", 16 * 1024 * 1024),
                                          (0x10B, "<I", 2 * 1024 * 1024)):
                header = bytearray(0x80 + 24 + 0xF0)
                header[:2] = b"MZ"
                struct.pack_into("<I", header, 0x3C, 0x80)
                header[0x80:0x84] = b"PE\0\0"
                struct.pack_into("<H", header, 0x80 + 20, 0xF0)
                struct.pack_into("<H", header, 0x80 + 24, magic)
                struct.pack_into(kind, header, 0x80 + 24 + 72, expected)
                path.write_bytes(header)
                self.assertEqual(read_pe_stack_reserve(path), expected)
            path.write_bytes(b"MZ")
            with self.assertRaises(ValueError):
                read_pe_stack_reserve(path)

    def test_native_driver_reports_the_first_failed_command_not_only_exit_code(self):
        reply = SimpleNamespace(returncode=1, stdout=b'{"ok":true}\n{"ok":false,"error":"No element"}\n',
                                stderr=b"")
        with patch("smoke_chat_sessions.subprocess.run", return_value=reply):
            with self.assertRaisesRegex(RuntimeError, r"Driver command 2 .*click label:Missing.*No element"):
                drive(Path("fake.exe"), {}, "wait 200\nclick label:Missing\nquit\n")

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
            "--min-stack-reserve-mib 16",
            "contents: read",
        ):
            self.assertIn(marker, workflow)
        # The hardware IME and real-reader scripts require an owner and an
        # interactive desktop: they must not be scheduled by unattended CI.
        self.assertNotIn("smoke_windows_ime_uia.py", workflow)
        self.assertNotIn("smoke_windows_narrator.py", workflow)


if __name__ == "__main__":
    unittest.main()
