from __future__ import annotations

import hashlib
import json
from pathlib import Path
from types import SimpleNamespace
import subprocess
import sys
import tempfile
import unittest
from unittest import mock


TOOLS = Path(__file__).resolve().parent
REPO = TOOLS.parent
sys.path.insert(0, str(TOOLS))

from write_macos_self_signed_evidence import (  # noqa: E402
    EvidenceError,
    parse_codesign_details,
    write_evidence,
)
from check_release_manifest import validate_manifest  # noqa: E402


def sha256(payload: bytes) -> str:
    return hashlib.sha256(payload).hexdigest()


def write_file(path: Path, payload: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(payload)


class MacosSelfSignedEvidenceTests(unittest.TestCase):
    def test_codesign_details_require_cdhash_and_identifier(self):
        output = """
Executable=/tmp/lawkb-cli
Identifier=lawkb-cli
Format=Mach-O thin (arm64)
CDHash=0123456789abcdef0123456789abcdef01234567
TeamIdentifier=not set
Timestamp=none
"""
        self.assertEqual(
            parse_codesign_details(output),
            ("0123456789abcdef0123456789abcdef01234567", "lawkb-cli"),
        )
        with self.assertRaises(EvidenceError):
            parse_codesign_details("Identifier=lawkb-cli\n")

    def test_evidence_writer_records_only_sanitized_signed_binary_hashes(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            package_root = root / "package"
            binaries = {
                "bin/lawkb-cli": b"cli-macho",
                "bin/lawkb-worker": b"worker-macho",
                "bin/lawkb-desktop": b"desktop-macho",
            }
            for relative, payload in binaries.items():
                write_file(package_root / relative, payload)
            certificate = root / "public.der"
            certificate.write_bytes(b"\x30\x82\x01\x00public-certificate")
            outputs = {}
            for relative in binaries:
                identifier = Path(relative).name
                outputs[str((package_root / relative).resolve())] = (
                    f"Identifier={identifier}\n"
                    f"CDHash={sha256(identifier.encode())[:40]}\n"
                    "Timestamp=none\n"
                )

            def fake_run(command, **_kwargs):
                target = command[-1]
                return SimpleNamespace(
                    returncode=0,
                    stdout=outputs[target],
                )

            targets = [str(package_root / relative) for relative in binaries]
            with mock.patch(
                "write_macos_self_signed_evidence.subprocess.run",
                side_effect=fake_run,
            ):
                evidence = write_evidence(
                    package_root,
                    certificate,
                    "A" * 40,
                    "CN=LawKB Community Release",
                    targets,
                    "/usr/bin/codesign",
                )
            self.assertEqual(evidence["mode"], "self-signed-community-release")
            self.assertFalse(evidence["timestamped"])
            self.assertFalse(evidence["full_chain_trusted"])
            self.assertFalse(evidence["notarized"])
            self.assertTrue(evidence["code_signature_verified"])
            self.assertEqual(evidence["identity_hash"], "a" * 40)
            self.assertEqual(len(evidence["files"]), 3)
            self.assertEqual(
                evidence["certificate_sha256"],
                sha256(certificate.read_bytes()),
            )
            self.assertEqual(
                (package_root / "trust/lawkb-self-signed.cer").read_bytes(),
                certificate.read_bytes(),
            )
            stored = json.loads(
                (
                    package_root / "trust/lawkb-self-signed-evidence.json"
                ).read_text(encoding="utf-8")
            )
            self.assertEqual(stored, evidence)
            serialized = json.dumps(stored)
            self.assertNotIn("private", serialized.lower())
            self.assertNotIn("password", serialized.lower())

    def test_non_der_certificate_is_rejected(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            package_root = root / "package"
            write_file(package_root / "bin/lawkb-cli", b"x")
            certificate = root / "not-der.pem"
            certificate.write_text("-----BEGIN CERTIFICATE-----\n", encoding="ascii")
            with self.assertRaisesRegex(EvidenceError, "DER encoded"):
                write_evidence(
                    package_root,
                    certificate,
                    "a" * 40,
                    "CN=LawKB Community Release",
                    [str(package_root / "bin/lawkb-cli")],
                    "/usr/bin/codesign",
                )


class MacosSelfSignedPackageTests(unittest.TestCase):
    def make_hook(self, path: Path) -> None:
        path.write_text(
            "import hashlib, json, pathlib, sys\n"
            "targets = [pathlib.Path(p) for p in sys.argv[1:]]\n"
            "for target in targets:\n"
            "    target.write_bytes(target.read_bytes() + b'signed')\n"
            "root = targets[0].parent.parent\n"
            "trust = root / 'trust'\n"
            "trust.mkdir(parents=True, exist_ok=True)\n"
            "cert = b'\\x30\\x82\\x01\\x00synthetic-public-cert'\n"
            "(trust / 'lawkb-self-signed.cer').write_bytes(cert)\n"
            "files = []\n"
            "for target in sorted(targets):\n"
            "    payload = target.read_bytes()\n"
            "    files.append({\n"
            "        'path': target.relative_to(root).as_posix(),\n"
            "        'size': len(payload),\n"
            "        'sha256': hashlib.sha256(payload).hexdigest(),\n"
            "        'cdhash': 'a' * 40,\n"
            "        'identifier': target.name,\n"
            "    })\n"
            "evidence = {\n"
            "    'schema_version': 1,\n"
            "    'mode': 'self-signed-community-release',\n"
            "    'platform': 'macos',\n"
            "    'subject': 'CN=LawKB Community Release',\n"
            "    'identity_hash': 'b' * 40,\n"
            "    'certificate_path': 'trust/lawkb-self-signed.cer',\n"
            "    'certificate_sha256': hashlib.sha256(cert).hexdigest(),\n"
            "    'timestamped': False,\n"
            "    'full_chain_trusted': False,\n"
            "    'notarized': False,\n"
            "    'code_signature_verified': True,\n"
            "    'files': files,\n"
            "}\n"
            "(trust / 'lawkb-self-signed-evidence.json').write_text(\n"
            "    json.dumps(evidence), encoding='utf-8')\n",
            encoding="utf-8",
        )

    def package(self, root: Path) -> tuple[subprocess.CompletedProcess[str], Path]:
        hook = root / "sign-hook.py"
        self.make_hook(hook)
        inputs = root / "inputs"
        for name, payload in (
            ("lawkb-cli", b"cli"),
            ("lawkb-worker", b"worker"),
            ("lawkb-desktop", b"desktop"),
        ):
            write_file(inputs / name, payload)
        output = root / "dist"
        completed = subprocess.run(
            [
                sys.executable,
                str(TOOLS / "package_release.py"),
                "--repo",
                str(REPO),
                "--platform",
                "macos",
                "--arch",
                "arm64",
                "--version",
                "0.1.0-smoke",
                "--profile",
                "debug",
                "--skip-build",
                "--output-root",
                str(output),
                "--cli",
                str(inputs / "lawkb-cli"),
                "--worker",
                str(inputs / "lawkb-worker"),
                "--desktop",
                str(inputs / "lawkb-desktop"),
                "--sign-command",
                sys.executable,
                "--sign-arg",
                str(hook),
                "--macos-self-signed",
            ],
            check=False,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        return completed, output / "lawkb-v0.1.0-smoke-macos-arm64"

    def test_self_signed_macos_package_is_a_community_release(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            completed, package_dir = self.package(root)
            self.assertEqual(completed.returncode, 0, msg=completed.stderr)
            manifest = json.loads(
                (package_dir / "release-manifest.json").read_text(encoding="utf-8")
            )
            package = manifest["package"]
            self.assertTrue(package["signed"])
            self.assertEqual(
                package["signature_status"],
                "self-signed-community-release",
            )
            self.assertFalse(package["notarized"])
            self.assertFalse(package["signature_timestamped"])
            self.assertFalse(package["signature_full_chain_trusted"])
            self.assertTrue(package["code_signature_verified"])
            components = {
                item["id"]: item for item in manifest["components"]
            }
            self.assertIn("macos-self-signed-certificate", components)
            self.assertIn("macos-self-signed-signing-evidence", components)
            signing_gap = next(
                item
                for item in manifest["unresolved_release_inputs"]
                if item["id"] == "macos-code-signing"
            )
            self.assertEqual(signing_gap["status"], "resolved")
            self.assertFalse(signing_gap["blocking_release"])
            self.assertIn(
                "self-signed community release",
                (package_dir / "README.md").read_text(encoding="utf-8"),
            )
            errors, _warnings = validate_manifest(
                manifest,
                root=package_dir,
                mode="development",
            )
            self.assertEqual(errors, [])
            checked = subprocess.run(
                [
                    sys.executable,
                    str(TOOLS / "verify_release_package.py"),
                    str(package_dir),
                ],
                check=False,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            self.assertEqual(checked.returncode, 0, msg=checked.stderr)
            community = subprocess.run(
                [
                    sys.executable,
                    str(TOOLS / "verify_release_package.py"),
                    str(package_dir),
                    "--mode",
                    "community",
                ],
                check=False,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            self.assertEqual(community.returncode, 0, msg=community.stderr)
            production = subprocess.run(
                [
                    sys.executable,
                    str(TOOLS / "verify_release_package.py"),
                    str(package_dir),
                    "--mode",
                    "release",
                ],
                check=False,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            self.assertNotEqual(production.returncode, 0)
            self.assertNotIn("self-signed", production.stderr.lower())

            evidence_path = package_dir / "trust/lawkb-self-signed-evidence.json"
            evidence = json.loads(evidence_path.read_text(encoding="utf-8"))
            evidence["files"][0]["sha256"] = "0" * 64
            evidence_path.write_text(json.dumps(evidence), encoding="utf-8")
            tampered = subprocess.run(
                [
                    sys.executable,
                    str(TOOLS / "verify_release_package.py"),
                    str(package_dir),
                ],
                check=False,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            self.assertNotEqual(tampered.returncode, 0)

    def test_self_signed_flag_requires_macos_hook(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            inputs = root / "inputs"
            for name in ("cli", "worker", "desktop"):
                write_file(inputs / name, b"x")
            completed = subprocess.run(
                [
                    sys.executable,
                    str(TOOLS / "package_release.py"),
                    "--repo",
                    str(REPO),
                    "--platform",
                "macos",
                    "--arch",
                    "x86_64",
                    "--version",
                    "0.1.0-smoke",
                    "--profile",
                    "debug",
                    "--skip-build",
                    "--output-root",
                    str(root / "dist"),
                    "--cli",
                    str(inputs / "cli"),
                    "--worker",
                    str(inputs / "worker"),
                    "--desktop",
                    str(inputs / "desktop"),
                    "--macos-self-signed",
                ],
                check=False,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            self.assertNotEqual(completed.returncode, 0)
            self.assertIn("requires --sign-command", completed.stderr)


if __name__ == "__main__":
    unittest.main()
