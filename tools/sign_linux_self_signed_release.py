#!/usr/bin/env python3
"""Create an ephemeral self-signed OpenPGP release identity for Linux artifacts."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from typing import Any

from release_policy import COMMUNITY_POLICY_ID, LINUX_RELEASE_SIGNATURE_SCHEME


SUBJECT = "LawKB Community Release (self-signed)"
SIGNING_SCHEME = LINUX_RELEASE_SIGNATURE_SCHEME
SIGNATURE_MODE = "self-signed-community-release"


class SigningError(RuntimeError):
    pass


def fail(message: str) -> None:
    raise SigningError(message)


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def regular_file(path: Path, label: str) -> Path:
    if path.is_symlink() or not path.is_file():
        fail(f"{label} is missing or not a regular file: {path}")
    return path


def discover_release_artifacts(dist_dir: Path) -> list[Path]:
    root = dist_dir.expanduser().resolve()
    if root.is_symlink() or not root.is_dir():
        fail(f"distribution directory is missing: {root}")
    archives = sorted(root.glob("lawkb-v*-linux-x86_64.tar.gz"))
    debs = sorted(root.glob("lawkb_*_amd64.deb"))
    evidence = root / "linux-release-evidence.json"
    if len(archives) != 1:
        fail(f"expected one Linux portable archive, found {len(archives)}")
    if len(debs) != 1:
        fail(f"expected one Linux Debian package, found {len(debs)}")
    items = [
        regular_file(archives[0], "Linux portable archive"),
        regular_file(debs[0], "Linux Debian package"),
        regular_file(evidence, "Linux release evidence"),
    ]
    for item in items[:2]:
        regular_file(Path(f"{item}.sha256"), f"checksum sidecar for {item.name}")
    return items


def write_checksums(output_dir: Path, files: list[Path]) -> Path:
    checksum_path = output_dir / "SHA256SUMS"
    lines = [
        f"{sha256_file(path)}  {path.name}"
        for path in sorted(files, key=lambda item: item.name)
    ]
    checksum_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return checksum_path


def update_release_evidence(
    evidence_path: Path,
    *,
    fingerprint: str,
    public_key_name: str,
) -> None:
    try:
        document = json.loads(evidence_path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
        fail(f"Linux release evidence is invalid JSON: {error}")
    if not isinstance(document, dict) or document.get("schema_version") != 1:
        fail("Linux release evidence must be a schema_version 1 object")
    document["signature"] = {
        "status": SIGNATURE_MODE,
        "scheme": SIGNING_SCHEME,
        "checksum_is_code_signature": False,
        "public_trust_established": False,
        "timestamped": False,
        "fingerprint": fingerprint,
        "public_key": f"signing/{public_key_name}",
        "evidence": "signing/linux-self-signed-release.json",
    }
    notes = document.get("notes")
    if isinstance(notes, list):
        document["notes"] = [
            note
            for note in notes
            if not (
                isinstance(note, str)
                and "Debian package is unsigned" in note
            )
        ] + [
            "Portable archive, Debian package, SHA256SUMS, and release evidence "
            "carry ephemeral self-signed OpenPGP detached signatures."
        ]
    evidence_path.write_text(
        json.dumps(document, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
        newline="\n",
    )


def run_gpg(
    gpg: str,
    home: Path,
    arguments: list[str],
    *,
    capture: bool = False,
) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env["GNUPGHOME"] = str(home)
    completed = subprocess.run(
        [gpg, "--batch", "--yes", "--homedir", str(home), *arguments],
        check=False,
        env=env,
        capture_output=capture,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if completed.returncode != 0:
        detail = (completed.stderr or completed.stdout or "").strip()
        fail(f"gpg {' '.join(arguments[:2])} failed: {detail}")
    return completed


def generate_ephemeral_key(gpg: str, home: Path) -> str:
    home.mkdir(parents=True, exist_ok=True)
    home.chmod(0o700)
    run_gpg(
        gpg,
        home,
        [
            "--pinentry-mode",
            "loopback",
            "--passphrase",
            "",
            "--quick-generate-key",
            SUBJECT,
            "rsa3072",
            "sign",
            "0",
        ],
    )
    listed = run_gpg(
        gpg,
        home,
        ["--with-colons", "--list-secret-keys"],
        capture=True,
    )
    for line in listed.stdout.splitlines():
        columns = line.split(":")
        if columns and columns[0] == "fpr" and len(columns) > 9:
            fingerprint = columns[9].strip().upper()
            if fingerprint:
                return fingerprint
    fail("gpg did not report a generated signing-key fingerprint")
    raise AssertionError("unreachable")


def export_public_key(gpg: str, home: Path, fingerprint: str, destination: Path) -> None:
    completed = run_gpg(
        gpg,
        home,
        ["--armor", "--export", fingerprint],
        capture=True,
    )
    if "BEGIN PGP PUBLIC KEY BLOCK" not in completed.stdout:
        fail("gpg did not export an armored public key")
    destination.write_text(completed.stdout, encoding="utf-8")


def detach_sign(
    gpg: str,
    home: Path,
    fingerprint: str,
    source: Path,
    *,
    output_dir: Path,
) -> Path:
    signature = output_dir / f"{source.name}.asc"
    run_gpg(
        gpg,
        home,
        [
            "--local-user",
            fingerprint,
            "--armor",
            "--detach-sign",
            "--output",
            str(signature),
            str(source),
        ],
    )
    regular_file(signature, f"detached signature for {source.name}")
    return signature


def verify_signatures(
    gpg: str,
    public_key: Path,
    signed_pairs: list[tuple[Path, Path]],
) -> None:
    with tempfile.TemporaryDirectory(prefix="lawkb-linux-gpg-verify-") as raw:
        home = Path(raw)
        home.chmod(0o700)
        run_gpg(gpg, home, ["--import", str(public_key)])
        for source, signature in signed_pairs:
            run_gpg(gpg, home, ["--verify", str(signature), str(source)])


def sign_release(
    dist_dir: Path,
    *,
    output_dir: Path | None = None,
    gpg: str = "gpg",
) -> dict[str, Any]:
    gpg_path = shutil.which(gpg) if os.path.sep not in gpg else gpg
    if not gpg_path or not Path(gpg_path).is_file():
        fail(f"gpg executable was not found: {gpg}")
    root = dist_dir.expanduser().resolve()
    artifacts = discover_release_artifacts(root)
    signing_dir = (output_dir or root / "signing").expanduser().resolve()
    signing_dir.mkdir(parents=True, exist_ok=True)
    if any(signing_dir.iterdir()):
        fail(f"signing output directory must be empty: {signing_dir}")

    with tempfile.TemporaryDirectory(prefix="lawkb-linux-signing-home-") as raw_home:
        home = Path(raw_home)
        fingerprint = generate_ephemeral_key(gpg_path, home)
        public_key = signing_dir / "lawkb-linux-release-public-key.asc"
        export_public_key(gpg_path, home, fingerprint, public_key)

        update_release_evidence(
            artifacts[2],
            fingerprint=fingerprint,
            public_key_name=public_key.name,
        )
        checksum_path = write_checksums(signing_dir, artifacts)
        files_to_sign = [*artifacts, checksum_path]
        signed_pairs: list[tuple[Path, Path]] = []
        records: list[dict[str, Any]] = []
        for source in files_to_sign:
            signature = detach_sign(
                gpg_path,
                home,
                fingerprint,
                source,
                output_dir=signing_dir,
            )
            signed_pairs.append((source, signature))
            records.append(
                {
                    "path": source.name,
                    "size": source.stat().st_size,
                    "sha256": sha256_file(source),
                    "signature": signature.name,
                    "signature_sha256": sha256_file(signature),
                }
            )
        verify_signatures(gpg_path, public_key, signed_pairs)

    evidence = {
        "schema_version": 1,
        "mode": SIGNATURE_MODE,
        "platform": "linux-x86_64",
        "distribution_policy": COMMUNITY_POLICY_ID,
        "scheme": SIGNING_SCHEME,
        "subject": SUBJECT,
        "fingerprint": fingerprint,
        "public_key_path": public_key.name,
        "public_key_sha256": sha256_file(public_key),
        "ephemeral_key": True,
        "timestamped": False,
        "public_trust_established": False,
        "signatures_verified_in_fresh_keyring": True,
        "signed_files": records,
    }
    evidence_path = signing_dir / "linux-self-signed-release.json"
    evidence_path.write_text(
        json.dumps(evidence, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )
    return evidence


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dist", type=Path, default=Path("dist"))
    parser.add_argument("--output-dir", type=Path)
    parser.add_argument("--gpg", default="gpg")
    args = parser.parse_args(argv)
    try:
        evidence = sign_release(
            args.dist,
            output_dir=args.output_dir,
            gpg=args.gpg,
        )
    except (OSError, SigningError) as error:
        print(f"Linux self-signed release signing failed: {error}", file=sys.stderr)
        return 1
    print(
        "Linux self-signed release: "
        f"fingerprint={evidence['fingerprint']} "
        f"signed_files={len(evidence['signed_files'])}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
