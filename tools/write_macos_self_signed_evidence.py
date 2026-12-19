#!/usr/bin/env python3
"""Verify macOS community self-signed `codesign` output and write evidence."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import sys
from typing import Any

from release_policy import MACOS_SELF_SIGNED_RELEASE_MODE


EXPECTED_BINARIES = (
    "bin/lawkb-cli",
    "bin/lawkb-worker",
    "bin/lawkb-desktop",
)
HEX40 = re.compile(r"^[0-9a-f]{40}$")
HEX64 = re.compile(r"^[0-9a-f]{64}$")


class EvidenceError(RuntimeError):
    pass


def fail(message: str) -> None:
    raise EvidenceError(message)


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def run_codesign(codesign: str, arguments: list[str]) -> str:
    completed = subprocess.run(
        [codesign, *arguments],
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if completed.returncode != 0:
        fail(f"codesign {' '.join(arguments[:2])} failed with exit {completed.returncode}")
    return completed.stdout


def parse_codesign_details(output: str) -> tuple[str, str]:
    cdhash = ""
    identifier = ""
    for line in output.splitlines():
        if line.startswith("CDHash="):
            cdhash = line.split("=", 1)[1].strip().lower()
        elif line.startswith("Identifier="):
            identifier = line.split("=", 1)[1].strip()
    if not (HEX40.fullmatch(cdhash) or HEX64.fullmatch(cdhash)):
        fail("codesign details do not contain a valid CDHash")
    if not identifier or any(ord(character) < 32 for character in identifier):
        fail("codesign details do not contain a valid identifier")
    return cdhash, identifier


def write_evidence(
    package_root: Path,
    certificate: Path,
    identity_hash: str,
    subject: str,
    targets: list[str],
    codesign: str,
) -> dict[str, Any]:
    root = package_root.resolve()
    if not root.is_dir():
        fail(f"package root is not a directory: {root}")
    certificate = certificate.resolve()
    if not certificate.is_file() or certificate.is_symlink():
        fail("public certificate for self-signed evidence is missing")
    certificate_bytes = certificate.read_bytes()
    if not certificate_bytes or certificate_bytes[0] != 0x30:
        fail("public certificate must be DER encoded")
    identity = identity_hash.strip().lower()
    if not (HEX40.fullmatch(identity) or HEX64.fullmatch(identity)):
        fail("identity hash must be 40 or 64 hexadecimal characters")
    if not subject.strip() or any(ord(character) < 32 for character in subject):
        fail("certificate subject must not be empty or contain control characters")
    if not targets:
        fail("at least one signed binary is required")

    relative_targets = []
    for raw in targets:
        target = Path(raw).resolve()
        try:
            relative = target.relative_to(root).as_posix()
        except ValueError:
            fail(f"signed binary is outside package root: {target}")
        if relative not in EXPECTED_BINARIES:
            fail(f"signed binary has unexpected package path: {relative}")
        if not target.is_file() or target.is_symlink():
            fail(f"signed binary is missing or not regular: {relative}")
        relative_targets.append((relative, target))
    relative_targets.sort()
    if (
        len(relative_targets) != len(EXPECTED_BINARIES)
        or {relative for relative, _target in relative_targets}
        != set(EXPECTED_BINARIES)
    ):
        fail("self-signed evidence must cover exactly CLI, worker, and desktop")

    files: list[dict[str, Any]] = []
    for relative, target in relative_targets:
        run_codesign(codesign, ["--verify", "--strict", "--verbose=2", str(target)])
        details = run_codesign(codesign, ["-dv", "--verbose=4", str(target)])
        cdhash, identifier = parse_codesign_details(details)
        files.append(
            {
                "path": relative,
                "size": target.stat().st_size,
                "sha256": sha256_file(target),
                "cdhash": cdhash,
                "identifier": identifier,
            }
        )

    trust_dir = root / "trust"
    trust_dir.mkdir(parents=True, exist_ok=True)
    certificate_destination = trust_dir / "lawkb-self-signed.cer"
    shutil.copyfile(certificate, certificate_destination)
    evidence = {
        "schema_version": 1,
        "mode": MACOS_SELF_SIGNED_RELEASE_MODE,
        "platform": "macos",
        "subject": subject.strip(),
        "identity_hash": identity,
        "certificate_path": "trust/lawkb-self-signed.cer",
        "certificate_sha256": sha256_file(certificate_destination),
        "timestamped": False,
        "full_chain_trusted": False,
        "notarized": False,
        "code_signature_verified": True,
        "files": files,
    }
    evidence_path = trust_dir / "lawkb-self-signed-evidence.json"
    evidence_path.write_text(
        json.dumps(evidence, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )
    return evidence


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package-root", type=Path, required=True)
    parser.add_argument("--certificate", type=Path, required=True)
    parser.add_argument("--identity-hash", required=True)
    parser.add_argument("--subject", required=True)
    parser.add_argument("--codesign", default="/usr/bin/codesign")
    parser.add_argument("targets", nargs="+")
    args = parser.parse_args()
    try:
        evidence = write_evidence(
            args.package_root,
            args.certificate,
            args.identity_hash,
            args.subject,
            args.targets,
            args.codesign,
        )
    except (EvidenceError, OSError) as error:
        print(f"macOS self-signed evidence failed: {error}", file=sys.stderr)
        return 1
    print(
        "macOS self-signed evidence: "
        f"{len(evidence['files'])} binaries, "
        f"certificate_sha256={evidence['certificate_sha256']}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
