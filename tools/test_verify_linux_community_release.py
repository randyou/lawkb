from __future__ import annotations

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock

TOOLS = Path(__file__).resolve().parent
REPO = TOOLS.parent
sys.path.insert(0, str(TOOLS))

import verify_linux_community_release as verifier  # noqa: E402


FINGERPRINT = "ABCDEF0123456789ABCDEF0123456789ABCDEF01"


def sha256(payload: bytes) -> str:
    return hashlib.sha256(payload).hexdigest()


def write_signed_fixture(root: Path) -> tuple[Path, Path]:
    dist = root / "dist"
    signing = dist / "signing"
    signing.mkdir(parents=True)
    artifacts = {
        "lawkb-v0.1.0-linux-x86_64.tar.gz": b"portable-archive",
        "lawkb_0.1.0_amd64.deb": b"debian-package",
        "linux-release-evidence.json": b'{"schema_version":1}\n',
    }
    for name, payload in artifacts.items():
        (dist / name).write_bytes(payload)
        (signing / f"{name}.asc").write_text(
            f"-----BEGIN PGP SIGNATURE-----\n{name}\n",
            encoding="utf-8",
        )
    checksum_path = signing / "SHA256SUMS"
    checksum_path.write_text(
        "".join(
            f"{sha256(payload)}  {name}\n"
            for name, payload in sorted(artifacts.items())
        ),
        encoding="utf-8",
    )
    (signing / "SHA256SUMS.asc").write_text(
        "-----BEGIN PGP SIGNATURE-----\nchecksums\n",
        encoding="utf-8",
    )
    public_key = signing / "lawkb-linux-release-public-key.asc"
    public_key.write_text(
        "-----BEGIN PGP PUBLIC KEY BLOCK-----\npublic\n",
        encoding="utf-8",
    )
    signed = []
    for source in [*(dist / name for name in sorted(artifacts)), checksum_path]:
        signature = signing / f"{source.name}.asc"
        signed.append(
            {
                "path": source.name,
                "size": source.stat().st_size,
                "sha256": sha256(source.read_bytes()),
                "signature": signature.name,
                "signature_sha256": sha256(signature.read_bytes()),
            }
        )
    evidence = {
        "schema_version": 1,
        "mode": "self-signed-community-release",
        "platform": "linux-x86_64",
        "distribution_policy": "community-self-signed-v1",
        "scheme": "openpgp-detached",
        "fingerprint": FINGERPRINT,
        "public_key_path": public_key.name,
        "public_key_sha256": sha256(public_key.read_bytes()),
        "ephemeral_key": True,
        "timestamped": False,
        "public_trust_established": False,
        "signatures_verified_in_fresh_keyring": True,
        "signed_files": signed,
    }
    (signing / "linux-self-signed-release.json").write_text(
        json.dumps(evidence, indent=2) + "\n",
        encoding="utf-8",
    )
    return dist, signing


class LinuxCommunityVerificationTests(unittest.TestCase):
    def test_checksum_parser_rejects_duplicates_and_unsafe_paths(self):
        with tempfile.TemporaryDirectory() as raw:
            path = Path(raw) / "SHA256SUMS"
            path.write_text(f"{'a' * 64}  lawkb.tar.gz\n", encoding="utf-8")
            self.assertEqual(
                verifier.parse_checksums(path), {"lawkb.tar.gz": "a" * 64}
            )
            path.write_text(
                f"{'a' * 64}  lawkb.tar.gz\n{'b' * 64}  lawkb.tar.gz\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(verifier.VerificationError, "duplicates"):
                verifier.parse_checksums(path)
            path.write_text(f"{'a' * 64}  ../escape\n", encoding="utf-8")
            with self.assertRaisesRegex(verifier.VerificationError, "format"):
                verifier.parse_checksums(path)

    def test_gpg_status_requires_validsig(self):
        self.assertEqual(
            verifier.valid_signature_fingerprint(
                f"[GNUPG:] VALIDSIG {FINGERPRINT} 2026-12-19 0 4 0 1 8 00 {FINGERPRINT}\n"
            ),
            FINGERPRINT,
        )
        with self.assertRaisesRegex(verifier.VerificationError, "VALIDSIG"):
            verifier.valid_signature_fingerprint("[GNUPG:] GOODSIG abc\n")

    def test_openpgp_verification_checks_hashes_signatures_and_checksums(self):
        with tempfile.TemporaryDirectory() as raw:
            dist, signing = write_signed_fixture(Path(raw))

            def fake_gpg(_gpg, _home, arguments):
                stdout = ""
                if "--verify" in arguments:
                    stdout = f"[GNUPG:] VALIDSIG {FINGERPRINT} 2026-12-19 0 4 0 1 8 00 {FINGERPRINT}\n"
                return SimpleNamespace(returncode=0, stdout=stdout, stderr="")

            with mock.patch.object(verifier, "run_gpg", side_effect=fake_gpg):
                result = verifier.verify_openpgp(
                    dist,
                    signing,
                    gpg=str(Path(verifier.__file__).resolve()),
                )
            self.assertTrue(result["verified"])
            self.assertEqual(result["fingerprint"], FINGERPRINT)
            self.assertFalse(result["public_trust_established"])
            self.assertEqual(len(result["verified_signatures"]), 4)
            self.assertEqual(len(result["checksum_files"]), 3)

    def test_tampered_signature_or_artifact_is_rejected(self):
        with tempfile.TemporaryDirectory() as raw:
            dist, signing = write_signed_fixture(Path(raw))
            signature = signing / "lawkb_0.1.0_amd64.deb.asc"
            signature.write_text("tampered", encoding="utf-8")
            fake = SimpleNamespace(
                returncode=0,
                stdout=(
                    f"[GNUPG:] VALIDSIG {FINGERPRINT} 2026-12-19 "
                    "0 4 0 1 8 00 " + FINGERPRINT + "\n"
                ),
                stderr="",
            )
            with mock.patch.object(verifier, "run_gpg", return_value=fake):
                with self.assertRaisesRegex(
                    verifier.VerificationError, "signature SHA-256"
                ):
                    verifier.verify_openpgp(
                        dist,
                        signing,
                        gpg=str(Path(verifier.__file__).resolve()),
                    )

    def test_deb_locator_requires_exactly_one_amd64_package(self):
        with tempfile.TemporaryDirectory() as raw:
            dist = Path(raw)
            with self.assertRaisesRegex(verifier.VerificationError, "found 0"):
                verifier.locate_deb(dist)
            (dist / "lawkb_0.1.0_amd64.deb").write_bytes(b"deb")
            self.assertEqual(
                verifier.locate_deb(dist).name, "lawkb_0.1.0_amd64.deb"
            )

    def test_lifecycle_requires_ephemeral_ci_flag(self):
        self.assertFalse(any(arg == "--lifecycle-ephemeral-ci" for arg in sys.argv))
        with mock.patch.dict(verifier.os.environ, {}, clear=True):
            if sys.platform.startswith("linux"):
                with self.assertRaisesRegex(
                    verifier.VerificationError, "ephemeral GitHub runner"
                ):
                    verifier.privileged_command()
            else:
                with self.assertRaisesRegex(
                    verifier.VerificationError, "only on Linux"
                ):
                    verifier.privileged_command()

    def test_workflows_run_lifecycle_and_publish_evidence(self):
        release = (
            REPO / ".github" / "workflows" / "community-release.yml"
        ).read_text(encoding="utf-8")
        official = (
            REPO / ".github" / "workflows" / "linux-official-package.yml"
        ).read_text(encoding="utf-8")
        smoke = (
            REPO / ".github" / "workflows" / "package-smoke.yml"
        ).read_text(encoding="utf-8")
        for text in (release, official):
            self.assertIn("tools/verify_linux_community_release.py", text)
            self.assertIn("--lifecycle-ephemeral-ci", text)
        self.assertIn("dist/linux-deb-lifecycle.json", release)
        self.assertIn(".tmp/linux-deb-lifecycle.json", official)
        self.assertIn("artifact_run_id", smoke)
        self.assertIn("lawkb-linux-deb-lifecycle-evidence", smoke)
        self.assertIn("signing-verified", smoke)


if __name__ == "__main__":
    unittest.main()
