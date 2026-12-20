from __future__ import annotations

import json
from pathlib import Path
import shutil
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))

from sign_linux_self_signed_release import (  # noqa: E402
    SIGNATURE_MODE,
    SigningError,
    discover_release_artifacts,
    sign_release,
)
import sign_linux_self_signed_release as signer  # noqa: E402


def make_dist(root: Path) -> Path:
    dist = root / "dist"
    dist.mkdir()
    files = {
        "lawkb-v0.1.0-linux-x86_64.tar.gz": b"portable",
        "lawkb-v0.1.0-linux-x86_64.tar.gz.sha256": b"archive-sidecar",
        "lawkb_0.1.0_amd64.deb": b"debian",
        "lawkb_0.1.0_amd64.deb.sha256": b"deb-sidecar",
        "linux-release-evidence.json": (
            b'{"schema_version": 1, "notes": ["Debian package is unsigned"]}'
        ),
    }
    for name, payload in files.items():
        (dist / name).write_bytes(payload)
    return dist


class LinuxSelfSignedReleaseTests(unittest.TestCase):
    def test_discovers_archive_deb_and_evidence_only(self):
        with tempfile.TemporaryDirectory() as raw:
            dist = make_dist(Path(raw))
            (dist / "unrelated.txt").write_text("ignored", encoding="utf-8")
            names = [path.name for path in discover_release_artifacts(dist)]
        self.assertEqual(
            names,
            [
                "lawkb-v0.1.0-linux-x86_64.tar.gz",
                "lawkb_0.1.0_amd64.deb",
                "linux-release-evidence.json",
            ],
        )

    def test_missing_duplicate_or_wrong_platform_artifacts_fail(self):
        with tempfile.TemporaryDirectory() as raw:
            dist = make_dist(Path(raw))
            (dist / "lawkb_0.1.0_amd64.deb").unlink()
            with self.assertRaisesRegex(SigningError, "Debian package"):
                discover_release_artifacts(dist)
        with tempfile.TemporaryDirectory() as raw:
            dist = make_dist(Path(raw))
            (dist / "lawkb-v0.1.1-linux-x86_64.tar.gz").write_bytes(b"duplicate")
            with self.assertRaisesRegex(SigningError, "one Linux portable"):
                discover_release_artifacts(dist)
        with tempfile.TemporaryDirectory() as raw:
            dist = make_dist(Path(raw))
            (dist / "lawkb_0.2.0_amd64.deb").write_bytes(b"duplicate-deb")
            with self.assertRaisesRegex(SigningError, "one Linux Debian"):
                discover_release_artifacts(dist)

    def test_signing_workflow_builds_evidence_without_real_gpg(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            dist = make_dist(root)

            def fake_gpg(_gpg, _home, arguments, **_kwargs):
                if "--list-secret-keys" in arguments:
                    return SimpleNamespace(
                        returncode=0,
                        stdout="fpr:::::::::ABCDEF0123456789ABCDEF0123456789ABCDEF01:\n",
                        stderr="",
                    )
                if "--export" in arguments:
                    return SimpleNamespace(
                        returncode=0,
                        stdout=(
                            "-----BEGIN PGP PUBLIC KEY BLOCK-----\n"
                            "fake-public-key\n"
                            "-----END PGP PUBLIC KEY BLOCK-----\n"
                        ),
                        stderr="",
                    )
                if "--local-user" in arguments:
                    output = Path(arguments[arguments.index("--output") + 1])
                    output.write_text(
                        "-----BEGIN PGP SIGNATURE-----\n"
                        "fake-signature\n"
                        "-----END PGP SIGNATURE-----\n",
                        encoding="utf-8",
                    )
                return SimpleNamespace(returncode=0, stdout="", stderr="")

            with mock.patch.object(signer, "run_gpg", side_effect=fake_gpg):
                evidence = sign_release(
                    dist,
                    output_dir=dist / "signing",
                    gpg=str(Path(signer.__file__).resolve()),
                )
            self.assertEqual(
                evidence["fingerprint"],
                "ABCDEF0123456789ABCDEF0123456789ABCDEF01",
            )
            self.assertEqual(len(evidence["signed_files"]), 4)
            self.assertTrue(
                (dist / "signing" / "SHA256SUMS.asc").is_file()
            )
            for record in evidence["signed_files"]:
                signature = dist / "signing" / record["signature"]
                self.assertTrue(signature.is_file(), msg=signature)
                self.assertFalse((dist / record["signature"]).exists())
            self.assertTrue(
                (dist / "signing" / "lawkb_0.1.0_amd64.deb.asc").is_file()
            )
            release_evidence = json.loads(
                (dist / "linux-release-evidence.json").read_text(encoding="utf-8")
            )
            self.assertEqual(
                release_evidence["signature"]["status"],
                SIGNATURE_MODE,
            )

    @unittest.skipUnless(
        sys.platform.startswith("linux") and shutil.which("gpg"),
        "real gpg integration test runs only on the Linux release platform",
    )
    def test_ephemeral_key_signs_and_verifies_without_private_material(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            dist = make_dist(root)
            evidence = sign_release(dist, output_dir=dist / "signing")
            self.assertEqual(evidence["mode"], SIGNATURE_MODE)
            self.assertEqual(evidence["scheme"], "openpgp-detached")
            self.assertTrue(evidence["ephemeral_key"])
            self.assertFalse(evidence["timestamped"])
            self.assertFalse(evidence["public_trust_established"])
            self.assertTrue(evidence["signatures_verified_in_fresh_keyring"])
            self.assertEqual(len(evidence["fingerprint"]), 40)
            self.assertEqual(len(evidence["signed_files"]), 4)
            signing_dir = dist / "signing"
            public_key = signing_dir / "lawkb-linux-release-public-key.asc"
            self.assertIn(
                "BEGIN PGP PUBLIC KEY BLOCK",
                public_key.read_text(encoding="utf-8"),
            )
            self.assertTrue((signing_dir / "SHA256SUMS.asc").is_file())
            for name in (
                "lawkb-v0.1.0-linux-x86_64.tar.gz.asc",
                "lawkb_0.1.0_amd64.deb.asc",
                "linux-release-evidence.json.asc",
            ):
                self.assertTrue((signing_dir / name).is_file(), name)
            release_evidence = json.loads(
                (dist / "linux-release-evidence.json").read_text(encoding="utf-8")
            )
            self.assertEqual(
                release_evidence["signature"]["fingerprint"],
                evidence["fingerprint"],
            )
            stored = json.loads(
                (signing_dir / "linux-self-signed-release.json").read_text(
                    encoding="utf-8"
                )
            )
            self.assertEqual(stored, evidence)
            serialized = json.dumps(stored).lower()
            self.assertNotIn("private key", serialized)
            self.assertNotIn("begin pgp private", serialized)
            self.assertFalse(any(path.suffix in {".key", ".pem"} for path in signing_dir.iterdir()))


if __name__ == "__main__":
    unittest.main()
