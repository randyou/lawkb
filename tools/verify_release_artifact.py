#!/usr/bin/env python3
"""Verify downloaded LawKB CI release artifacts without trusting their archives."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
from typing import Any
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parent))

from verify_release_package import VerificationError as PackageVerificationError
from verify_release_package import verify_package


PLATFORMS = {"linux": "", "windows": ".exe", "macos": ""}
EXPECTED_FILES = {
    "release-manifest.json",
    "README.md",
    "LICENSE",
    "THIRD_PARTY_NOTICES.md",
    "verify-package.py",
}
ARCHIVE_SUFFIXES = (".tar.gz", ".zip")
MAX_ARCHIVE_MEMBERS = 10_000
MAX_ARCHIVE_BYTES = 2 * 1024 * 1024 * 1024
MAX_OUTER_BYTES = 1024 * 1024 * 1024
HEX64 = re.compile(r"^[0-9a-f]{64}$")
HEX40 = re.compile(r"^[0-9a-f]{40}$")


class ArtifactVerificationError(RuntimeError):
    """An artifact failed a structural, integrity, or policy check."""


def fail(message: str) -> None:
    raise ArtifactVerificationError(message)


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def regular_file(path: Path, label: str) -> None:
    if path.is_symlink() or not path.is_file():
        fail(f"{label} is missing or is not a regular file: {path}")


def safe_member_path(value: str, label: str) -> PurePosixPath:
    if not isinstance(value, str) or not value:
        fail(f"{label} has an empty archive member name")
    if "\\" in value or ":" in value or value.startswith("/"):
        fail(f"{label} is not a safe relative POSIX path: {value!r}")
    if any(ord(character) < 32 for character in value):
        fail(f"{label} contains a control character: {value!r}")
    path = PurePosixPath(value)
    if not path.parts or any(part in {"", ".", ".."} for part in path.parts):
        fail(f"{label} contains an unsafe path component: {value!r}")
    return path


def destination_for(root: Path, relative: PurePosixPath, label: str) -> Path:
    candidate = root.joinpath(*relative.parts)
    try:
        candidate.resolve(strict=False).relative_to(root.resolve())
    except ValueError:
        fail(f"{label} escapes the extraction root: {relative.as_posix()}")
    return candidate


def validate_zip_members(
    archive: zipfile.ZipFile,
    label: str,
    *,
    maximum_bytes: int,
) -> list[tuple[zipfile.ZipInfo, PurePosixPath]]:
    entries = archive.infolist()
    if len(entries) > MAX_ARCHIVE_MEMBERS:
        fail(f"{label} contains too many members: {len(entries)}")
    seen: set[str] = set()
    total = 0
    validated: list[tuple[zipfile.ZipInfo, PurePosixPath]] = []
    for info in entries:
        relative = safe_member_path(info.filename, label)
        normalized = relative.as_posix()
        if normalized in seen:
            fail(f"{label} contains duplicate member: {normalized}")
        seen.add(normalized)
        if info.flag_bits & 0x1:
            fail(f"{label} contains an encrypted member: {normalized}")
        unix_mode = (info.external_attr >> 16) & 0xFFFF
        file_type = stat.S_IFMT(unix_mode)
        if file_type not in {0, stat.S_IFREG, stat.S_IFDIR}:
            fail(f"{label} contains a link or special file: {normalized}")
        if info.is_dir() and file_type not in {0, stat.S_IFDIR}:
            fail(f"{label} directory member has an invalid type: {normalized}")
        if not info.is_dir() and file_type == stat.S_IFDIR:
            fail(f"{label} file member is marked as a directory: {normalized}")
        if info.compress_type not in {zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED}:
            fail(f"{label} uses an unsupported compression method: {normalized}")
        if info.file_size < 0:
            fail(f"{label} has a negative size: {normalized}")
        total += info.file_size
        if total > maximum_bytes:
            fail(f"{label} exceeds the decompressed byte limit")
        validated.append((info, relative))
    return validated


def extract_zip_safely(
    archive_path: Path,
    destination: Path,
    label: str,
) -> list[str]:
    destination.mkdir(parents=True, exist_ok=False)
    extracted: list[str] = []
    try:
        with zipfile.ZipFile(archive_path) as archive:
            for info, relative in validate_zip_members(
                archive, label, maximum_bytes=MAX_OUTER_BYTES
            ):
                target = destination_for(destination, relative, label)
                if info.is_dir():
                    target.mkdir(parents=True, exist_ok=True)
                    continue
                target.parent.mkdir(parents=True, exist_ok=True)
                with archive.open(info, "r") as source, target.open("xb") as output:
                    shutil.copyfileobj(source, output, length=1024 * 1024)
                extracted.append(relative.as_posix())
    except (OSError, zipfile.BadZipFile, RuntimeError) as error:
        fail(f"{label} could not be read safely: {error}")
    return extracted


def validate_tar_members(archive: tarfile.TarFile, label: str) -> list[tuple[tarfile.TarInfo, PurePosixPath]]:
    members = archive.getmembers()
    if len(members) > MAX_ARCHIVE_MEMBERS:
        fail(f"{label} contains too many members: {len(members)}")
    seen: set[str] = set()
    total = 0
    validated: list[tuple[tarfile.TarInfo, PurePosixPath]] = []
    for member in members:
        raw = member.name.rstrip("/") if member.isdir() else member.name
        relative = safe_member_path(raw, label)
        normalized = relative.as_posix()
        if normalized in seen:
            fail(f"{label} contains duplicate member: {normalized}")
        seen.add(normalized)
        if not (member.isfile() or member.isdir()):
            fail(f"{label} contains a link or special file: {normalized}")
        if member.size < 0:
            fail(f"{label} has a negative size: {normalized}")
        total += member.size
        if total > MAX_ARCHIVE_BYTES:
            fail(f"{label} exceeds the decompressed byte limit")
        validated.append((member, relative))
    return validated


def extract_tar_gz_safely(
    archive_path: Path,
    destination: Path,
    label: str,
) -> list[str]:
    destination.mkdir(parents=True, exist_ok=False)
    extracted: list[str] = []
    try:
        with tarfile.open(archive_path, "r:gz") as archive:
            for member, relative in validate_tar_members(archive, label):
                target = destination_for(destination, relative, label)
                if member.isdir():
                    target.mkdir(parents=True, exist_ok=True)
                    continue
                target.parent.mkdir(parents=True, exist_ok=True)
                source = archive.extractfile(member)
                if source is None:
                    fail(f"{label} could not provide file content: {relative}")
                with source, target.open("xb") as output:
                    shutil.copyfileobj(source, output, length=1024 * 1024)
                extracted.append(relative.as_posix())
    except (OSError, tarfile.TarError) as error:
        fail(f"{label} could not be read safely: {error}")
    return extracted


def parse_sidecar(path: Path, archive_name: str) -> str:
    regular_file(path, "checksum sidecar")
    try:
        content = path.read_text(encoding="ascii")
    except (OSError, UnicodeDecodeError) as error:
        fail(f"checksum sidecar is not readable ASCII: {error}")
    match = re.fullmatch(r"([0-9a-f]{64}) [ *]([^\r\n]+)\r?\n?", content)
    if match is None:
        fail("checksum sidecar must contain one lowercase SHA-256 and one file name")
    recorded_hash, recorded_name = match.groups()
    if recorded_name != archive_name:
        fail(
            f"checksum sidecar names {recorded_name!r}, expected {archive_name!r}"
        )
    return recorded_hash


def archive_kind(name: str) -> str | None:
    for suffix in ARCHIVE_SUFFIXES:
        if name.endswith(suffix):
            return suffix
    return None


def find_package_root(extraction_root: Path) -> Path:
    manifests = [
        path
        for path in extraction_root.rglob("release-manifest.json")
        if path.is_file() and not path.is_symlink()
    ]
    if len(manifests) != 1:
        fail(f"inner archive must contain one release-manifest.json, found {len(manifests)}")
    package_root = manifests[0].parent
    top_level = [path for path in extraction_root.iterdir()]
    if len(top_level) != 1 or top_level[0] != package_root:
        fail("inner archive must contain one top-level package directory")
    return package_root


def load_json_object(path: Path, label: str) -> tuple[bytes, dict[str, Any]]:
    regular_file(path, label)
    raw = path.read_bytes()
    try:
        value = json.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        fail(f"{label} is not valid UTF-8 JSON: {error}")
    if not isinstance(value, dict):
        fail(f"{label} must contain one JSON object")
    return raw, value


def command_result(command: list[str], *, env: dict[str, str], cwd: Path) -> dict[str, Any]:
    completed = subprocess.run(
        command,
        cwd=cwd,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=120,
        check=False,
    )
    result = {
        "command": command,
        "exit_code": completed.returncode,
        "stdout": completed.stdout.strip(),
        "stderr": completed.stderr.strip(),
    }
    if completed.returncode != 0:
        fail(
            f"runtime smoke command failed with exit {completed.returncode}: "
            f"{' '.join(command)}\nstdout: {completed.stdout}\nstderr: {completed.stderr}"
        )
    return result


def run_windows_smoke(package_root: Path, work_root: Path) -> dict[str, Any]:
    cli = package_root / "bin" / "lawkb-cli.exe"
    worker = package_root / "bin" / "lawkb-worker.exe"
    regular_file(cli, "packaged Windows CLI")
    regular_file(worker, "packaged Windows worker")
    smoke_root = work_root / "runtime-smoke"
    smoke_root.mkdir(parents=True, exist_ok=False)
    workspace = smoke_root / "workspace"
    restored = smoke_root / "restored"
    backup = smoke_root / "backup"
    fixture = smoke_root / "artifact-smoke.md"
    fixture.write_text(
        "# 离线工件验收规则\n\n"
        "第一条 离线工件验收规则用于确认提示保存、合同解除和备份恢复可用。\n\n"
        "第二条 本文件只用于 release artifact smoke test，不属于正式法律意见。\n",
        encoding="utf-8",
    )
    env = os.environ.copy()
    env.pop("LAWKB_WORKER_BIN", None)
    env["LAWKB_WORKER_BIN"] = str(worker)

    def cli_command(workspace_path: Path, *arguments: str) -> list[str]:
        return [str(cli), "--workspace", str(workspace_path), *arguments]

    results: list[dict[str, Any]] = []
    results.append(command_result(cli_command(workspace, "init"), env=env, cwd=smoke_root))
    results.append(
        command_result(
            cli_command(
                workspace,
                "import",
                str(fixture),
                "--kind",
                "regulation",
                "--external-version-id",
                "artifact-smoke-v1",
                "--status",
                "effective",
                "--effective-from",
                "2020-01-01",
                "--effective-to",
                "2099-12-31",
                "--jurisdiction",
                "cn",
                "--tag",
                "cn",
                "--tag",
                "national",
                "--index",
            ),
            env=env,
            cwd=smoke_root,
        )
    )
    query = "离线工件验收规则 提示保存 合同解除"
    search = command_result(
        cli_command(
            workspace,
            "search",
            query,
            "--authority",
            "effective",
            "--as-of",
            "2026-12-19",
            "--json",
        ),
        env=env,
        cwd=smoke_root,
    )
    search_json = json.loads(search["stdout"])
    if search_json.get("evidence_status") != "sufficient":
        fail("packaged search did not return sufficient evidence for the smoke fixture")
    if not search_json.get("hits"):
        fail("packaged search returned no hits for the smoke fixture")
    results.append(search)
    results.append(
        command_result(
            cli_command(workspace, "backup", "create", str(backup)),
            env=env,
            cwd=smoke_root,
        )
    )
    results.append(
        command_result(
            cli_command(restored, "backup", "restore", str(backup)),
            env=env,
            cwd=smoke_root,
        )
    )
    results.append(
        command_result(
            cli_command(restored, "index", "rebuild"),
            env=env,
            cwd=smoke_root,
        )
    )
    results.append(
        command_result(
            cli_command(
                restored,
                "search",
                query,
                "--authority",
                "effective",
                "--as-of",
                "2026-12-19",
                "--json",
            ),
            env=env,
            cwd=smoke_root,
        )
    )
    restored_search = json.loads(results[-1]["stdout"])
    if restored_search.get("evidence_status") != "sufficient" or not restored_search.get("hits"):
        fail("restored packaged workspace did not pass the search smoke")
    return {
        "status": "passed",
        "commands": len(results),
        "workspace": str(workspace),
        "restored_workspace": str(restored),
        "steps": [
            {
                "operation": item["command"][3] if len(item["command"]) > 3 else "unknown",
                "exit_code": item["exit_code"],
            }
            for item in results
        ],
    }


def verify_release_artifact(
    artifact: Path,
    *,
    platform: str,
    commit: str,
    expected_sha256: str,
    expected_size: int | None = None,
    artifact_name: str | None = None,
    work_root: Path | None = None,
    forbid_optional_resources: bool = True,
    windows_smoke: bool = False,
) -> dict[str, Any]:
    if platform not in PLATFORMS:
        fail(f"unsupported platform: {platform}")
    if not HEX40.fullmatch(commit):
        fail("commit must be 40 lowercase hexadecimal characters")
    expected_digest = expected_sha256.removeprefix("sha256:").lower()
    if not HEX64.fullmatch(expected_digest):
        fail("expected SHA-256 must contain 64 hexadecimal characters")
    if expected_size is not None and expected_size <= 0:
        fail("expected size must be positive")
    if windows_smoke and platform != "windows":
        fail("--windows-smoke is valid only with --platform windows")

    regular_file(artifact, "downloaded artifact")
    # `gh api .../zip` stores the response with a `.zip` suffix while the
    # GitHub artifact's actual name has no suffix (for example
    # `lawkb-windows-<commit>`). Accept both spellings of the local cache file,
    # but still compare the caller-supplied or normalized name with the
    # expected artifact identity.
    actual_name = artifact_name or artifact.name.removesuffix(".zip")
    expected_name = f"lawkb-{platform}-{commit}"
    if actual_name != expected_name:
        fail(f"artifact name is {actual_name!r}, expected {expected_name!r}")
    actual_size = artifact.stat().st_size
    if expected_size is not None and actual_size != expected_size:
        fail(f"outer artifact size mismatch: {actual_size} != {expected_size}")
    actual_digest = sha256_file(artifact)
    if actual_digest != expected_digest:
        fail(f"outer artifact SHA-256 mismatch: {actual_digest} != {expected_digest}")

    owned_temp: tempfile.TemporaryDirectory[str] | None = None
    if work_root is None:
        owned_temp = tempfile.TemporaryDirectory(prefix="lawkb-artifact-")
        working = Path(owned_temp.name)
    else:
        working = work_root.resolve()
        if working.exists() and any(working.iterdir()):
            fail(f"work directory must be new or empty: {working}")
        working.mkdir(parents=True, exist_ok=True)

    try:
        outer_dir = working / "outer"
        outer_files = extract_zip_safely(artifact, outer_dir, "outer artifact")
        inner_candidates: list[tuple[Path, str]] = []
        sidecars: list[Path] = []
        manifests: list[Path] = []
        for relative_name in outer_files:
            path = outer_dir.joinpath(*PurePosixPath(relative_name).parts)
            kind = archive_kind(relative_name)
            if kind is not None and "/" not in relative_name:
                inner_candidates.append((path, kind))
            elif relative_name.endswith(".sha256") and "/" not in relative_name:
                sidecars.append(path)
            elif PurePosixPath(relative_name).name == "release-manifest.json":
                manifests.append(path)
            else:
                fail(f"outer artifact contains an unexpected file: {relative_name}")
        if len(inner_candidates) != 1:
            fail(f"outer artifact must contain one inner archive, found {len(inner_candidates)}")
        inner_archive, inner_kind = inner_candidates[0]
        if len(sidecars) != 1:
            fail(f"outer artifact must contain one checksum sidecar, found {len(sidecars)}")
        if len(manifests) != 1:
            fail(f"outer artifact must contain one manifest copy, found {len(manifests)}")
        expected_sidecar = outer_dir / f"{inner_archive.name}.sha256"
        if sidecars[0] != expected_sidecar:
            fail("checksum sidecar name does not match the inner archive")
        recorded_inner_hash = parse_sidecar(sidecars[0], inner_archive.name)
        actual_inner_hash = sha256_file(inner_archive)
        if recorded_inner_hash != actual_inner_hash:
            fail("inner archive SHA-256 does not match its checksum sidecar")

        outer_manifest_raw, outer_manifest = load_json_object(
            manifests[0], "uploaded manifest copy"
        )
        package_root_path = working / "package-root"
        if inner_kind == ".zip":
            extract_zip_safely(inner_archive, package_root_path, "inner archive")
        else:
            extract_tar_gz_safely(inner_archive, package_root_path, "inner archive")
        package_root = find_package_root(package_root_path)
        inner_manifest_raw, _inner_manifest = load_json_object(
            package_root / "release-manifest.json", "inner manifest"
        )
        if outer_manifest_raw != inner_manifest_raw:
            fail("uploaded manifest copy differs from the manifest inside the archive")

        package = outer_manifest.get("package")
        if not isinstance(package, dict):
            fail("manifest package must be an object")
        platform_id = package.get("platform")
        if not isinstance(platform_id, str) or not platform_id.startswith(f"{platform}-"):
            fail(f"manifest platform {platform_id!r} does not match {platform!r}")
        if package.get("profile") != "release":
            fail("manifest package profile must be release")
        optional = package.get("optional_resources")
        if not isinstance(optional, dict):
            fail("manifest package.optional_resources must be an object")
        if forbid_optional_resources and any(value is not False for value in optional.values()):
            fail(
                "CI artifact unexpectedly declares optional models or runtimes; "
                "use --allow-optional-resources only for a deliberate model-pack artifact"
            )

        try:
            package_summary, errors, warnings = verify_package(
                package_root,
                mode="development",
            )
        except PackageVerificationError as error:
            fail(f"portable package verification failed: {error}")
        if errors:
            fail("portable package verification reported errors: " + "; ".join(errors))
        if package_summary.get("platform") != platform_id:
            fail("portable package verifier reported a mismatched platform")
        if forbid_optional_resources:
            optional_components = [
                component.get("id")
                for component in outer_manifest.get("components", [])
                if isinstance(component, dict)
                and component.get("kind") in {"model-pack", "runtime"}
            ]
            if optional_components:
                fail(
                    "optional model/runtime components are present: "
                    + ", ".join(map(str, optional_components))
                )

        smoke: dict[str, Any] | None = None
        if windows_smoke:
            smoke = run_windows_smoke(package_root, working)
        return {
            "ok": True,
            "artifact": {
                "name": actual_name,
                "path": str(artifact.resolve()),
                "size": actual_size,
                "sha256": actual_digest,
                "commit": commit,
                "platform": platform,
            },
            "inner_archive": {
                "name": inner_archive.name,
                "size": inner_archive.stat().st_size,
                "sha256": actual_inner_hash,
                "format": inner_kind,
            },
            "manifest": {
                "release": outer_manifest.get("release"),
                "platform": platform_id,
                "profile": package.get("profile"),
                "signed": package.get("signed"),
                "notarized": package.get("notarized"),
                "optional_resources": optional,
            },
            "portable_package": package_summary,
            "warnings": warnings,
            "windows_smoke": smoke,
            "extracted_package": str(package_root) if work_root is not None else None,
            "work_root": str(working) if work_root is not None else None,
        }
    finally:
        if owned_temp is not None:
            owned_temp.cleanup()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifact", type=Path)
    parser.add_argument("--platform", choices=sorted(PLATFORMS), required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--expected-sha256", required=True)
    parser.add_argument("--expected-size", type=int)
    parser.add_argument("--artifact-name")
    parser.add_argument("--work-dir", type=Path)
    parser.add_argument("--json-out", type=Path)
    parser.add_argument("--allow-optional-resources", action="store_true")
    parser.add_argument("--windows-smoke", action="store_true")
    args = parser.parse_args()
    try:
        summary = verify_release_artifact(
            args.artifact,
            platform=args.platform,
            commit=args.commit,
            expected_sha256=args.expected_sha256,
            expected_size=args.expected_size,
            artifact_name=args.artifact_name,
            work_root=args.work_dir,
            forbid_optional_resources=not args.allow_optional_resources,
            windows_smoke=args.windows_smoke,
        )
    except (ArtifactVerificationError, OSError, ValueError) as error:
        print(f"artifact verification failed: {error}", file=sys.stderr)
        return 1
    rendered = json.dumps(summary, indent=2, ensure_ascii=False) + "\n"
    if args.json_out is not None:
        args.json_out.parent.mkdir(parents=True, exist_ok=True)
        args.json_out.write_text(rendered, encoding="utf-8")
    print(rendered, end="")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
