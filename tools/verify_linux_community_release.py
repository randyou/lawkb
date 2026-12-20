#!/usr/bin/env python3
"""Verify Linux community signatures and optionally exercise an ephemeral .deb."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from typing import Any

from smoke_linux_release import SmokeError, exercise_cli


SIGNING_EVIDENCE = "linux-self-signed-release.json"
CHECKSUMS = "SHA256SUMS"
SIGNATURE_MODE = "self-signed-community-release"
POLICY_ID = "community-self-signed-v1"
HEX40 = re.compile(r"^[0-9a-fA-F]{40}$")
HEX64 = re.compile(r"^[0-9a-fA-F]{64}$")
SYSTEM_PATHS = (
    Path("/usr/bin/lawkb"),
    Path("/usr/bin/lawkb-desktop"),
    Path("/usr/share/applications/lawkb.desktop"),
    Path("/usr/share/icons/hicolor/scalable/apps/lawkb.svg"),
    Path("/usr/lib/lawkb"),
)


class VerificationError(RuntimeError):
    pass


def fail(message: str) -> None:
    raise VerificationError(message)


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


def contained_file(root: Path, name: object, label: str) -> Path:
    if not isinstance(name, str) or not name or Path(name).name != name:
        fail(f"{label} must be a basename")
    candidate = root / name
    if candidate.resolve().parent != root.resolve():
        fail(f"{label} escapes its directory: {name}")
    return regular_file(candidate, label)


def parse_checksums(path: Path) -> dict[str, str]:
    regular_file(path, "SHA256SUMS")
    records: dict[str, str] = {}
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        match = re.fullmatch(r"([0-9a-fA-F]{64})  ([^/\\]+)", line)
        if not match:
            fail(f"SHA256SUMS line {number} has an unsupported format")
        digest, name = match.group(1).lower(), match.group(2)
        if name in records:
            fail(f"SHA256SUMS duplicates {name}")
        records[name] = digest
    if not records:
        fail("SHA256SUMS is empty")
    return records


def verify_checksums(dist_dir: Path, signing_dir: Path) -> list[dict[str, Any]]:
    records = parse_checksums(signing_dir / CHECKSUMS)
    results: list[dict[str, Any]] = []
    for name, expected in sorted(records.items()):
        artifact = contained_file(dist_dir, name, "checksummed artifact")
        actual = sha256_file(artifact)
        if actual != expected:
            fail(f"SHA256SUMS mismatch for {name}")
        results.append(
            {
                "path": name,
                "size": artifact.stat().st_size,
                "sha256": actual,
            }
        )
    return results


def run_gpg(
    gpg: str,
    home: Path,
    arguments: list[str],
) -> subprocess.CompletedProcess[str]:
    completed = subprocess.run(
        [gpg, "--batch", "--yes", "--homedir", str(home), *arguments],
        check=False,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if completed.returncode != 0:
        detail = (completed.stderr or completed.stdout or "").strip()
        fail(f"gpg {' '.join(arguments[:2])} failed: {detail}")
    return completed


def valid_signature_fingerprint(status_output: str) -> str:
    for line in status_output.splitlines():
        if line.startswith("[GNUPG:] VALIDSIG "):
            fields = line.split()
            if len(fields) >= 3:
                return fields[2].upper()
    fail("gpg status output did not contain VALIDSIG")
    raise AssertionError("unreachable")


def verify_openpgp(
    dist_dir: Path,
    signing_dir: Path,
    *,
    gpg: str = "gpg",
) -> dict[str, Any]:
    gpg_path = shutil.which(gpg) if os.path.sep not in gpg else gpg
    if not gpg_path or not Path(gpg_path).is_file():
        fail(f"gpg executable was not found: {gpg}")
    evidence_path = regular_file(signing_dir / SIGNING_EVIDENCE, "signing evidence")
    try:
        evidence = json.loads(evidence_path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
        fail(f"signing evidence is invalid JSON: {error}")
    if not isinstance(evidence, dict) or evidence.get("schema_version") != 1:
        fail("signing evidence must be a schema_version 1 object")
    expected_identity = {
        "mode": SIGNATURE_MODE,
        "platform": "linux-x86_64",
        "distribution_policy": POLICY_ID,
        "scheme": "openpgp-detached",
        "ephemeral_key": True,
        "timestamped": False,
        "public_trust_established": False,
        "signatures_verified_in_fresh_keyring": True,
    }
    for field, expected in expected_identity.items():
        if evidence.get(field) != expected:
            fail(f"signing evidence {field} must be {expected!r}")
    fingerprint = str(evidence.get("fingerprint", "")).upper()
    if not (HEX40.fullmatch(fingerprint) or HEX64.fullmatch(fingerprint)):
        fail("signing evidence fingerprint is invalid")
    public_key = contained_file(
        signing_dir,
        evidence.get("public_key_path"),
        "Linux release public key",
    )
    if sha256_file(public_key) != evidence.get("public_key_sha256"):
        fail("Linux release public key SHA-256 does not match evidence")
    signed_files = evidence.get("signed_files")
    if not isinstance(signed_files, list) or len(signed_files) < 4:
        fail("signing evidence must list at least four signed files")
    verified: list[dict[str, Any]] = []
    with tempfile.TemporaryDirectory(prefix="lawkb-community-gpg-verify-") as raw:
        home = Path(raw)
        home.chmod(0o700)
        run_gpg(gpg_path, home, ["--import", str(public_key)])
        seen: set[str] = set()
        for index, item in enumerate(signed_files):
            if not isinstance(item, dict):
                fail(f"signed_files[{index}] must be an object")
            source_root = signing_dir if item.get("path") == CHECKSUMS else dist_dir
            source = contained_file(
                source_root,
                item.get("path"),
                f"signed_files[{index}].path",
            )
            signature = contained_file(
                signing_dir,
                item.get("signature"),
                f"signed_files[{index}].signature",
            )
            if source.name in seen:
                fail(f"signed artifact is duplicated: {source.name}")
            seen.add(source.name)
            if item.get("size") != source.stat().st_size:
                fail(f"signed artifact size mismatch: {source.name}")
            if item.get("sha256") != sha256_file(source):
                fail(f"signed artifact SHA-256 mismatch: {source.name}")
            if item.get("signature_sha256") != sha256_file(signature):
                fail(f"detached signature SHA-256 mismatch: {signature.name}")
            status = run_gpg(
                gpg_path,
                home,
                ["--status-fd", "1", "--verify", str(signature), str(source)],
            )
            actual_fingerprint = valid_signature_fingerprint(status.stdout)
            if actual_fingerprint != fingerprint:
                fail(f"detached signature signer mismatch for {source.name}")
            verified.append(
                {
                    "path": source.name,
                    "signature": signature.name,
                    "fingerprint": actual_fingerprint,
                }
            )
    checksum_files = verify_checksums(dist_dir, signing_dir)
    return {
        "verified": True,
        "fingerprint": fingerprint,
        "public_key": public_key.name,
        "public_key_sha256": sha256_file(public_key),
        "public_trust_established": False,
        "verified_signatures": verified,
        "checksum_files": checksum_files,
    }


def run_checked(
    command: list[str],
    *,
    timeout: int = 300,
) -> subprocess.CompletedProcess[str]:
    completed = subprocess.run(
        command,
        check=False,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=timeout,
    )
    if completed.returncode != 0:
        detail = (completed.stderr or completed.stdout or "").strip()
        fail(
            f"command failed ({completed.returncode}): "
            f"{' '.join(command[:3])}: {detail}"
        )
    return completed


def privileged_command() -> list[str]:
    if os.name != "posix" or not sys.platform.startswith("linux"):
        fail("real .deb lifecycle verification is supported only on Linux")
    if os.environ.get("GITHUB_ACTIONS") != "true":
        fail("system package lifecycle requires an explicit ephemeral GitHub runner")
    if os.geteuid() == 0:
        return []
    sudo = shutil.which("sudo")
    if not sudo:
        fail("passwordless sudo or root is required for .deb lifecycle verification")
    return [sudo, "-n"]


def package_installed() -> bool:
    dpkg_query = shutil.which("dpkg-query")
    if not dpkg_query:
        fail("dpkg-query is required for .deb lifecycle verification")
    completed = subprocess.run(
        [dpkg_query, "-W", "-f=${Status}", "lawkb"],
        check=False,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    return completed.returncode == 0 and "install ok installed" in completed.stdout


def locate_deb(dist_dir: Path) -> Path:
    debs = sorted(dist_dir.glob("lawkb_*_amd64.deb"))
    if len(debs) != 1:
        fail(f"expected one Linux Debian package, found {len(debs)}")
    return regular_file(debs[0], "Linux Debian package")


def verify_installed_tree() -> dict[str, Any]:
    installed_root = Path("/usr/lib/lawkb")
    if not installed_root.is_dir():
        fail("installed /usr/lib/lawkb directory is missing")
    expected_links = {
        Path("/usr/bin/lawkb"): "../lib/lawkb/bin/lawkb-cli",
        Path("/usr/bin/lawkb-desktop"): "../lib/lawkb/bin/lawkb-desktop",
    }
    link_targets: dict[str, str] = {}
    for link, expected in expected_links.items():
        if not link.is_symlink() or os.readlink(link) != expected:
            fail(f"installed command symlink is invalid: {link}")
        link_targets[str(link)] = expected
    desktop_entry = Path("/usr/share/applications/lawkb.desktop")
    regular_file(desktop_entry, "installed desktop entry")
    if "Exec=/usr/bin/lawkb-desktop" not in desktop_entry.read_text(encoding="utf-8"):
        fail("installed desktop entry has an invalid Exec line")
    regular_file(
        Path("/usr/share/icons/hicolor/scalable/apps/lawkb.svg"),
        "installed application icon",
    )
    verifier = Path(__file__).resolve().parent / "verify_release_package.py"
    run_checked(
        [sys.executable, str(verifier), str(installed_root), "--mode", "community"]
    )
    return {
        "root": str(installed_root),
        "command_symlinks": link_targets,
        "desktop_entry": str(desktop_entry),
        "package_verifier": "passed",
    }


def installed_cli_smoke(work_root: Path) -> dict[str, Any]:
    clean_root = work_root / "installed-cli"
    home = clean_root / "home"
    runtime = clean_root / "runtime"
    for directory in (home, runtime):
        directory.mkdir(parents=True, exist_ok=False)
    env = {
        "PATH": "/usr/bin:/bin",
        "HOME": str(home),
        "XDG_RUNTIME_DIR": str(runtime),
        "XDG_STATE_HOME": str(clean_root / "state"),
        "XDG_CACHE_HOME": str(clean_root / "cache"),
        "LANG": "C.UTF-8",
    }
    try:
        return exercise_cli(Path("/usr/lib/lawkb"), clean_root, env)
    except SmokeError as error:
        fail(f"installed CLI/BGE smoke failed: {error}")
        raise AssertionError("unreachable")


def exercise_deb_lifecycle(dist_dir: Path, work_dir: Path) -> dict[str, Any]:
    privilege = privileged_command()
    for tool in ("apt-get", "dpkg", "dpkg-query"):
        if not shutil.which(tool):
            fail(f"{tool} is required for .deb lifecycle verification")
    if package_installed() or any(
        path.exists() or path.is_symlink() for path in SYSTEM_PATHS
    ):
        fail("LawKB is already installed; lifecycle smoke requires a clean ephemeral runner")
    deb = locate_deb(dist_dir)
    work_root = work_dir.expanduser().resolve()
    if work_root.exists():
        fail(f"lifecycle work directory must be new: {work_root}")
    work_root.mkdir(parents=True)
    sentinel = work_root / "user-data" / "sentinel.txt"
    sentinel.parent.mkdir()
    sentinel_payload = b"lawkb-user-data-must-survive-package-removal\n"
    sentinel.write_bytes(sentinel_payload)
    installed = False
    result: dict[str, Any] = {
        "deb": deb.name,
        "deb_sha256": sha256_file(deb),
        "ephemeral_github_runner": True,
        "sentinel_before": str(sentinel),
    }
    try:
        run_checked(
            [
                *privilege,
                "apt-get",
                "install",
                "-y",
                "--no-install-recommends",
                str(deb),
            ],
            timeout=300,
        )
        installed = True
        version = run_checked(
            ["dpkg-query", "-W", "-f=${Version}", "lawkb"]
        ).stdout.strip()
        if not version:
            fail("dpkg-query did not report the installed package version")
        result["installed_package_version"] = version
        result["installed_tree"] = verify_installed_tree()
        result["installed_cli"] = installed_cli_smoke(work_root)
    finally:
        if installed or package_installed():
            run_checked([*privilege, "dpkg", "-r", "lawkb"], timeout=180)
    residual = [str(path) for path in SYSTEM_PATHS if path.exists() or path.is_symlink()]
    if residual:
        fail(f"package removal left system paths behind: {residual}")
    if not sentinel.is_file() or sentinel.read_bytes() != sentinel_payload:
        fail("uninstall did not preserve the user-data sentinel")
    if package_installed():
        fail("lawkb remains installed after dpkg removal")
    result.update(
        {
            "removed": True,
            "system_residual_paths": residual,
            "sentinel_preserved": True,
        }
    )
    return result


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dist", type=Path, required=True)
    parser.add_argument("--signing-dir", type=Path)
    parser.add_argument("--gpg", default="gpg")
    parser.add_argument(
        "--lifecycle-ephemeral-ci",
        action="store_true",
        help=(
            "Install and remove the .deb on a clean ephemeral GitHub runner; "
            "never use this flag on a normal workstation"
        ),
    )
    parser.add_argument("--work-dir", type=Path, default=Path(".tmp/linux-deb-lifecycle"))
    parser.add_argument("--evidence-out", type=Path)
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    dist = args.dist.expanduser().resolve()
    signing_dir = (args.signing_dir or dist / "signing").expanduser().resolve()
    try:
        if not dist.is_dir() or dist.is_symlink():
            fail(f"distribution directory is missing: {dist}")
        signing = verify_openpgp(dist, signing_dir, gpg=args.gpg)
        lifecycle = (
            exercise_deb_lifecycle(dist, args.work_dir)
            if args.lifecycle_ephemeral_ci
            else None
        )
        evidence = {
            "schema_version": 1,
            "mode": SIGNATURE_MODE,
            "platform": "linux-x86_64",
            "distribution_policy": POLICY_ID,
            "signing": signing,
            "lifecycle": lifecycle,
        }
        if args.evidence_out:
            output = args.evidence_out.expanduser().resolve()
            output.parent.mkdir(parents=True, exist_ok=True)
            output.write_text(
                json.dumps(evidence, indent=2, ensure_ascii=False) + "\n",
                encoding="utf-8",
                newline="\n",
            )
        elif args.lifecycle_ephemeral_ci:
            fail("--lifecycle-ephemeral-ci requires --evidence-out")
        print(
            "Linux community release verified: "
            f"signatures={len(signing['verified_signatures'])} "
            f"lifecycle={str(lifecycle is not None).lower()} "
            f"fingerprint={signing['fingerprint']}"
        )
    except (OSError, subprocess.SubprocessError, VerificationError) as error:
        print(f"Linux community verification failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
