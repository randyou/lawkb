from __future__ import annotations

import hashlib
import json
from pathlib import Path
import plistlib
import sys
import tempfile
import unittest
from unittest import mock


TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))

from package_macos_app_dmg import (  # noqa: E402
    APP_NAME,
    BUNDLE_IDENTIFIER,
    AppDmgError,
    build_app_dmg,
    create_app_bundle,
    parse_codesign_details,
    tree_sha256,
)


def sha256(payload: bytes) -> str:
    return hashlib.sha256(payload).hexdigest()


def write_file(path: Path, payload: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(payload)


def make_portable_package(root: Path, *, version: str = "0.1.0-smoke") -> Path:
    package = root / "lawkb-v0.1.0-smoke-macos-arm64"
    payloads = {
        "bin/lawkb-cli": b"cli-macho",
        "bin/lawkb-worker": b"worker-macho",
        "bin/lawkb-desktop": b"desktop-macho",
        "bin/libonnxruntime.dylib": b"onnxruntime-macho",
        "config/evidence-policy.json": b'{"schema_version":1,"id":"smoke"}\n',
        "models/embedding/embedding-pack.json": b'{"format_version":1}\n',
        "models/embedding/model.onnx": b"onnx-model",
        "trust/lawkb-self-signed.cer": b"\x30\x82public-certificate",
        "LICENSE": b"MIT License\n",
        "THIRD_PARTY_NOTICES.md": b"Third-party notices\n",
        "README.md": b"Portable package readme\n",
    }
    for relative, payload in payloads.items():
        write_file(package / relative, payload)
    certificate_sha = sha256(payloads["trust/lawkb-self-signed.cer"])
    manifest = {
        "schema_version": 1,
        "package": {
            "name": package.name,
            "version": version,
            "profile": "release",
            "platform": "macos-arm64",
            "architecture": "arm64",
            "signed": True,
            "signature_status": "self-signed-community-release",
            "notarized": False,
            "signature_subject": "CN=LawKB Community Release",
            "signature_identity_hash": "b" * 40,
            "signature_certificate_sha256": certificate_sha,
            "optional_resources": {
                "semantic_embedding_pack": True,
                "onnx_runtime": True,
                "embedded_generation_model": False,
            },
        },
    }
    write_file(
        package / "release-manifest.json",
        (json.dumps(manifest, indent=2) + "\n").encode(),
    )
    return package


class MacosAppBundleTests(unittest.TestCase):
    def test_bundle_has_standard_layout_plist_and_offscreen_resources(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            package = make_portable_package(root)
            container = root / "app-container"
            created = create_app_bundle(package, container)
            app = container / APP_NAME

            self.assertEqual(created["app"], app)
            self.assertTrue(created["embedding_included"])
            self.assertTrue(created["onnx_included"])
            for relative, payload in {
                "Contents/MacOS/lawkb-cli": b"cli-macho",
                "Contents/MacOS/lawkb-worker": b"worker-macho",
                "Contents/MacOS/lawkb-desktop": b"desktop-macho",
                "Contents/MacOS/libonnxruntime.dylib": b"onnxruntime-macho",
                "Contents/Resources/config/evidence-policy.json": (
                    b'{"schema_version":1,"id":"smoke"}\n'
                ),
                "Contents/Resources/models/embedding/embedding-pack.json": (
                    b'{"format_version":1}\n'
                ),
                "Contents/Resources/models/embedding/model.onnx": b"onnx-model",
                "Contents/Resources/LICENSE": b"MIT License\n",
                "Contents/Resources/trust/lawkb-self-signed.cer": (
                    b"\x30\x82public-certificate"
                ),
            }.items():
                self.assertEqual((app / relative).read_bytes(), payload, relative)

            info = plistlib.loads(
                (app / "Contents/Info.plist").read_bytes()
            )
            self.assertEqual(info["CFBundleExecutable"], "lawkb-desktop")
            self.assertEqual(info["CFBundleIdentifier"], BUNDLE_IDENTIFIER)
            self.assertEqual(info["CFBundleName"], "LawKB")
            self.assertEqual(info["CFBundlePackageType"], "APPL")
            self.assertEqual(info["CFBundleShortVersionString"], "0.1.0")
            self.assertEqual(info["LawKBPackageVersion"], "0.1.0-smoke")
            self.assertEqual(info["LSMinimumSystemVersion"], "11.0")
            self.assertTrue(info["NSHighResolutionCapable"])
            self.assertEqual((app / "Contents/PkgInfo").read_bytes(), b"APPL????")
            self.assertFalse((app / "Contents/Resources/trust").joinpath(
                "lawkb-self-signed-evidence.json"
            ).exists())

            first = tree_sha256(app)
            (app / "Contents/Resources/config/evidence-policy.json").write_bytes(
                b'{"schema_version":1,"id":"changed"}\n'
            )
            self.assertNotEqual(tree_sha256(app), first)

    def test_codesign_details_require_bundle_identity_and_no_timestamp(self):
        output = """
Identifier=io.github.randyou.lawkb
Format=app bundle with Mach-O thin (arm64)
Authority=LawKB Local Acceptance
CDHash=0123456789abcdef0123456789abcdef01234567
TeamIdentifier=not set
Timestamp=none
"""
        parsed = parse_codesign_details(output)
        self.assertEqual(parsed["Identifier"], BUNDLE_IDENTIFIER)
        self.assertEqual(parsed["Authority"], "LawKB Local Acceptance")
        self.assertEqual(parsed["TeamIdentifier"], "not set")
        with self.assertRaisesRegex(AppDmgError, "timestamp"):
            parse_codesign_details(
                output.replace("Timestamp=none", "Timestamp=2026-12-19T00:00:00Z")
            )
        with self.assertRaisesRegex(AppDmgError, "[Aa]uthority"):
            parse_codesign_details(
                "\n".join(
                    line for line in output.splitlines() if not line.startswith("Authority=")
                )
            )

    def test_build_app_dmg_records_bundle_and_dmg_evidence(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            package = make_portable_package(root)
            output = root / "dist"
            keychain = root / "temporary.keychain-db"
            keychain.write_bytes(b"test-keychain-placeholder")
            inspected = {
                "bundle_details": {
                    "Identifier": BUNDLE_IDENTIFIER,
                    "CDHash": "a" * 40,
                    "Authority": "LawKB Local Acceptance",
                    "TeamIdentifier": "not set",
                    "Timestamp": "none",
                },
                "executables": [
                    {
                        "path": "Contents/MacOS/lawkb-desktop",
                        "size": 13,
                        "sha256": "0" * 64,
                        "cdhash": "c" * 40,
                        "identifier": BUNDLE_IDENTIFIER,
                        "authority": "LawKB Local Acceptance",
                        "team_identifier": "not set",
                    }
                ],
            }

            def fake_create_dmg(staging: Path, dmg: Path, _version: str, _tool: str) -> None:
                self.assertTrue((staging / APP_NAME / "Contents/Info.plist").is_file())
                self.assertTrue((staging / "app-evidence.json").is_file())
                self.assertTrue((staging / "SHA256SUMS").is_file())
                dmg.write_bytes(b"fake-dmg:" + (staging / "app-evidence.json").read_bytes()[:64])

            with (
                mock.patch("package_macos_app_dmg.sign_bundle") as sign_bundle,
                mock.patch(
                    "package_macos_app_dmg.inspect_signed_bundle",
                    return_value=inspected,
                ),
                mock.patch(
                    "package_macos_app_dmg.create_dmg",
                    side_effect=fake_create_dmg,
                ),
                mock.patch("package_macos_app_dmg.verify_mounted_dmg") as mounted,
            ):
                result = build_app_dmg(
                    package,
                    output,
                    "B" * 40,
                    keychain,
                    codesign="/fake/codesign",
                    hdiutil="/fake/hdiutil",
                )

            sign_bundle.assert_called_once()
            mounted.assert_called_once()
            self.assertEqual(
                result["dmg"],
                (output / f"{package.name}.dmg").resolve(),
            )
            evidence = json.loads(result["evidence"].read_text(encoding="utf-8"))
            self.assertEqual(evidence["schema_version"], 1)
            self.assertEqual(evidence["mode"], "self-signed-community-release")
            self.assertEqual(evidence["bundle"]["identifier"], BUNDLE_IDENTIFIER)
            self.assertEqual(evidence["bundle"]["package_version"], "0.1.0-smoke")
            self.assertEqual(evidence["bundle"]["tree_sha256"], result["tree_sha256"])
            self.assertTrue(evidence["bundle"]["embedding_pack_included"])
            self.assertTrue(evidence["bundle"]["onnx_runtime_included"])
            self.assertEqual(evidence["signing"]["identity_hash"], "b" * 40)
            self.assertFalse(evidence["signing"]["notarized"])
            self.assertFalse(evidence["signing"]["timestamped"])
            self.assertFalse(evidence["signing"]["full_chain_trusted"])
            self.assertTrue(evidence["signing"]["deep_strict_verified"])
            self.assertEqual(evidence["dmg"]["sha256"], result["dmg_sha256"])
            self.assertTrue(evidence["dmg"]["hdiutil_verified"])
            self.assertEqual(
                (output / f"{package.name}.dmg.sha256").read_text(encoding="utf-8"),
                f"{result['dmg_sha256']}  {package.name}.dmg\n",
            )
            serialized = result["evidence"].read_text(encoding="utf-8").lower()
            self.assertNotIn("private key", serialized)
            self.assertNotIn("password", serialized)
            self.assertNotIn("keychain-password", serialized)

    def test_build_rejects_identity_mismatch_before_signing(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            package = make_portable_package(root)
            keychain = root / "temporary.keychain-db"
            keychain.write_bytes(b"test-keychain-placeholder")
            with self.assertRaisesRegex(AppDmgError, "identity differs"):
                build_app_dmg(
                    package,
                    root / "dist",
                    "c" * 40,
                    keychain,
                )


if __name__ == "__main__":
    unittest.main()
