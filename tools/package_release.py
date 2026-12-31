#!/usr/bin/env python3
"""Assemble an offline lawkb portable package for Windows, Linux, or macOS."""

from __future__ import annotations

import argparse
from datetime import UTC, datetime
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import platform as host_platform
import re
import shutil
import subprocess
import sys
import tarfile
from typing import Any
import zipfile

from verify_release_package import VerificationError, verify_package
from release_policy import (
    COMMUNITY_POLICY_ID,
    MACOS_SELF_SIGNED_MODES,
    MACOS_SELF_SIGNED_RELEASE_MODE,
)


PLATFORMS = {
    "windows": {
        "binary_suffix": ".exe",
        "onnx_name": "onnxruntime.dll",
        "archive_suffix": ".zip",
        "runtime_kind": "windows",
    },
    "linux": {
        "binary_suffix": "",
        "onnx_name": "libonnxruntime.so",
        "archive_suffix": ".tar.gz",
        "runtime_kind": "linux",
    },
    "macos": {
        "binary_suffix": "",
        "onnx_name": "libonnxruntime.dylib",
        "archive_suffix": ".tar.gz",
        "runtime_kind": "macos",
    },
}
ARCH_ALIASES = {
    "amd64": "x86_64",
    "x64": "x86_64",
    "x86_64": "x86_64",
    "aarch64": "arm64",
    "arm64": "arm64",
}
VERSION_PATTERN = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(?:[+-][A-Za-z0-9.-]+)?$")
EVIDENCE_POLICY_RELATIVE = "config/evidence-policy.json"
MACOS_SELF_SIGNED_CERTIFICATE_RELATIVE = "trust/lawkb-self-signed.cer"
MACOS_SELF_SIGNED_EVIDENCE_RELATIVE = "trust/lawkb-self-signed-evidence.json"


class PackagingError(RuntimeError):
    pass


def fail(message: str) -> None:
    raise PackagingError(message)


def nonempty(value: Any) -> bool:
    return isinstance(value, str) and bool(value.strip())


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def safe_relative(value: Any, label: str) -> str:
    if not isinstance(value, str) or not value.strip():
        fail(f"{label} path must not be empty")
    if "\\" in value or ":" in value or value.startswith("/"):
        fail(f"{label} must be a safe relative POSIX path: {value}")
    path = PurePosixPath(value)
    if (
        path.is_absolute()
        or not path.parts
        or any(part in {"", ".", ".."} for part in path.parts)
        or any(ord(character) < 32 for character in value)
    ):
        fail(f"{label} has an unsafe component: {value}")
    return value


def contained(root: Path, relative: str, label: str) -> Path:
    safe_relative(relative, label)
    candidate = root.joinpath(*PurePosixPath(relative).parts)
    try:
        candidate.resolve(strict=False).relative_to(root.resolve())
    except ValueError:
        fail(f"{label} escapes its root: {relative}")
    return candidate


def regular_file(value: str | Path, label: str) -> Path:
    path = Path(value).expanduser()
    if path.is_symlink():
        fail(f"{label} must not be a symlink: {path}")
    if not path.is_file():
        fail(f"{label} is missing or not a regular file: {path}")
    return path.resolve()


def regular_directory(value: str | Path, label: str) -> Path:
    path = Path(value).expanduser()
    if path.is_symlink():
        fail(f"{label} must not be a symlink: {path}")
    if not path.is_dir():
        fail(f"{label} is missing or not a directory: {path}")
    return path.resolve()


def write_text(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")


def relative_to_posix(path: Path, root: Path) -> str:
    return path.relative_to(root).as_posix()


def detect_platform(value: str) -> str:
    if value != "auto":
        return value
    system = host_platform.system().lower()
    if system == "windows":
        return "windows"
    if system == "darwin":
        return "macos"
    if system == "linux":
        return "linux"
    fail(f"unsupported host platform: {system}")


def detect_arch(value: str) -> str:
    if value != "auto":
        return value
    machine = host_platform.machine().lower()
    if machine not in ARCH_ALIASES:
        fail(f"unsupported host architecture: {machine}")
    return ARCH_ALIASES[machine]


def workspace_version(repo: Path) -> str:
    text = (repo / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(
        r"(?ms)^\[workspace\.package\].*?^version\s*=\s*\"([^\"]+)\"",
        text,
    )
    if not match:
        fail("could not read workspace version from Cargo.toml")
    return match.group(1)


def check_windows_fxc(env: dict[str, str]) -> None:
    # GPUI discovers the Windows SDK's FXC itself. DXC can produce a valid
    # executable whose shader bytecode fails when D3D11 creates the window.
    compiler = env.get("GPUI_FXC_PATH", "").replace("\\", "/").split("/")[-1]
    if compiler.lower() in {"dxc", "dxc.exe"}:
        fail("GPUI_FXC_PATH must point to Windows SDK fxc.exe, not dxc.exe")


def build_binaries(repo: Path, args: argparse.Namespace, env: dict[str, str]) -> None:
    # Windows release packages use the measured single-unit profile. Keep
    # explicit Cargo overrides for paired builds and leave other targets alone.
    if args.profile == "release" and detect_platform(args.platform) == "windows":
        env = env.copy()
        env.setdefault("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "1")
    release_flag = ["--release"] if args.profile == "release" else []
    if getattr(args, "candidate", False):
        release_flag.extend(["--locked", "--target-dir", env["CARGO_TARGET_DIR"]])
    product = getattr(args, "product", "bundle")
    if product != "desktop":
        subprocess.run(
            ["cargo", "build", "-p", "lawkb-cli", *release_flag],
            cwd=repo, env=env, check=True,
        )
    worker_command = ["cargo", "build", "-p", "lawkb-worker", *release_flag]
    if args.embedding_pack is not None:
        worker_command.extend(["--features", "fastembed-embeddings"])
    subprocess.run(
        worker_command,
        cwd=repo,
        env=env,
        check=True,
    )
    if product == "cli":
        return
    if detect_platform(args.platform) == "windows":
        check_windows_fxc(env)
    subprocess.run(
        [
            "cargo",
            "build",
            "-p",
            "lawkb-desktop",
            "--features",
            "gpui-ui",
            *release_flag,
        ],
        cwd=repo,
        env=env,
        check=True,
    )


def read_json(path: Path, label: str) -> dict[str, Any]:
    regular_file(path, label)
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        fail(f"{label} is not valid JSON: {error}")
    if not isinstance(value, dict):
        fail(f"{label} must be a JSON object")
    return value


def copy_if_regular(source: Path, destination: Path, label: str) -> None:
    regular_file(source, label)
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, destination)


def is_embedded_runtime(name: str, runtime_kind: str) -> bool:
    lower = name.lower()
    if runtime_kind == "windows":
        return lower.endswith(".dll")
    if runtime_kind == "linux":
        return ".so" in lower and (lower.startswith("lib") or "ggml" in lower)
    return lower.endswith(".dylib")


def run_hook(
    command: str,
    extra_args: list[str],
    targets: list[Path],
    label: str,
) -> None:
    executable = shutil.which(command)
    if executable is None and Path(command).is_file():
        executable = str(Path(command).resolve())
    if executable is None:
        fail(f"{label} command was not found: {command}")
    completed = subprocess.run(
        [executable, *extra_args, *[str(target) for target in targets]],
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if completed.returncode != 0:
        # By default never echo hook output: generic signing wrappers may
        # accidentally include tokens or certificate details. The explicit
        # opt-in is reserved for trusted, sanitized workflows such as the
        # repository's macOS self-signed smoke.
        if os.environ.get("LAWKB_PACKAGER_HOOK_DEBUG") == "1":
            for stream_name, payload in (
                ("stdout", completed.stdout),
                ("stderr", completed.stderr),
            ):
                text = payload.decode("utf-8", errors="replace").strip()
                if text:
                    print(f"{label} hook {stream_name}: {text}", file=sys.stderr)
        fail(f"{label} command failed with exit code {completed.returncode}")


def verify_macos_self_signed_evidence(package_dir: Path) -> dict[str, Any]:
    certificate_path = contained(
        package_dir,
        MACOS_SELF_SIGNED_CERTIFICATE_RELATIVE,
        "macOS self-signed certificate",
    )
    regular_file(certificate_path, "macOS self-signed certificate")
    if certificate_path.stat().st_size == 0:
        fail("macOS self-signed certificate is empty")
    evidence_path = contained(
        package_dir,
        MACOS_SELF_SIGNED_EVIDENCE_RELATIVE,
        "macOS self-signed evidence",
    )
    regular_file(evidence_path, "macOS self-signed evidence")
    try:
        evidence = json.loads(evidence_path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
        fail(f"macOS self-signed evidence is invalid JSON: {error}")
    if not isinstance(evidence, dict):
        fail("macOS self-signed evidence must be an object")
    if evidence.get("schema_version") != 1:
        fail("macOS self-signed evidence schema_version must be 1")
    if evidence.get("mode") not in MACOS_SELF_SIGNED_MODES:
        fail("macOS self-signed evidence mode is unsupported")
    if evidence.get("platform") != "macos":
        fail("macOS self-signed evidence platform must be macos")
    if not nonempty(evidence.get("subject")):
        fail("macOS self-signed evidence subject must not be empty")
    for field in (
        "timestamped",
        "full_chain_trusted",
        "notarized",
        "code_signature_verified",
    ):
        if not isinstance(evidence.get(field), bool):
            fail(f"macOS self-signed evidence {field} must be boolean")
    if evidence["timestamped"] or evidence["full_chain_trusted"] or evidence["notarized"]:
        fail(
            "macOS self-signed community evidence cannot claim timestamp, "
            "public trust, or notarization"
        )
    if evidence["code_signature_verified"] is not True:
        fail("macOS self-signed codesign verification was not recorded as passed")
    identity_hash = evidence.get("identity_hash")
    if (
        not isinstance(identity_hash, str)
        or len(identity_hash) not in {40, 64}
        or any(character not in "0123456789abcdef" for character in identity_hash)
    ):
        fail("macOS self-signed identity_hash must be 40 or 64 lowercase hex characters")
    certificate_sha256 = evidence.get("certificate_sha256")
    if certificate_sha256 != sha256_file(certificate_path):
        fail("macOS self-signed certificate SHA-256 does not match evidence")
    files = evidence.get("files")
    if not isinstance(files, list) or len(files) != 3:
        fail("macOS self-signed evidence must describe exactly three signed binaries")
    expected_paths = {
        "bin/lawkb-cli",
        "bin/lawkb-worker",
        "bin/lawkb-desktop",
    }
    actual_paths: set[str] = set()
    for index, item in enumerate(files):
        label = f"macOS self-signed evidence files[{index}]"
        if not isinstance(item, dict):
            fail(f"{label} must be an object")
        relative = safe_relative(item.get("path"), label)
        if relative not in expected_paths or relative in actual_paths:
            fail(f"{label} has an unexpected or duplicate binary path: {relative}")
        actual_paths.add(relative)
        binary = contained(package_dir, relative, label)
        regular_file(binary, label)
        if item.get("size") != binary.stat().st_size:
            fail(f"{label} size does not match signed binary")
        if item.get("sha256") != sha256_file(binary):
            fail(f"{label} SHA-256 does not match signed binary")
        cdhash = item.get("cdhash")
        if (
            not isinstance(cdhash, str)
            or len(cdhash) not in {40, 64}
            or any(character not in "0123456789abcdef" for character in cdhash)
        ):
            fail(f"{label} cdhash must be 40 or 64 lowercase hex characters")
        if not nonempty(item.get("identifier")):
            fail(f"{label} codesign identifier must not be empty")
    if actual_paths != expected_paths:
        fail("macOS self-signed evidence does not cover all three binaries")
    return evidence


def component(
    package_dir: Path,
    *,
    component_id: str,
    kind: str,
    required: bool,
    artifact: str | None,
    license_name: str,
    notes: str,
    platform_id: str,
    builtin: bool = False,
    files: list[dict[str, Any]] | None = None,
    extra: dict[str, Any] | None = None,
) -> dict[str, Any]:
    value: dict[str, Any] = {
        "id": component_id,
        "kind": kind,
        "required": required,
        "builtin": builtin,
        "status": "verified",
        "platforms": ["*"] if builtin else [platform_id],
        "artifact": artifact,
        "sha256": None,
        "size": None,
        "license": license_name,
        "notes": notes,
    }
    if artifact is not None:
        path = contained(package_dir, safe_relative(artifact, component_id), component_id)
        regular_file(path, component_id)
        value["sha256"] = sha256_file(path)
        value["size"] = path.stat().st_size
    if files is not None:
        value["files"] = files
    if extra:
        value.update(extra)
    return value


def create_archive(package_dir: Path, archive_path: Path, platform: str) -> None:
    if archive_path.exists():
        archive_path.unlink()
    files = sorted(path for path in package_dir.rglob("*") if path.is_file())
    if any(path.is_symlink() for path in package_dir.rglob("*")):
        fail("refusing to archive a package containing symlinks")
    if platform == "windows":
        with zipfile.ZipFile(
            archive_path,
            "w",
            compression=zipfile.ZIP_DEFLATED,
            compresslevel=9,
        ) as archive:
            for path in files:
                arcname = f"{package_dir.name}/{path.relative_to(package_dir).as_posix()}"
                archive.write(path, arcname)
    else:
        with tarfile.open(archive_path, "w:gz", compresslevel=9) as archive:
            for path in files:
                arcname = f"{package_dir.name}/{path.relative_to(package_dir).as_posix()}"
                archive.add(path, arcname=arcname, recursive=False)


def parse_args() -> argparse.Namespace:
    repo_default = Path(__file__).resolve().parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--platform",
        choices=("auto", "windows", "linux", "macos"),
        default="auto",
    )
    parser.add_argument(
        "--arch",
        choices=("auto", "x86_64", "arm64"),
        default="auto",
    )
    parser.add_argument("--product", choices=("bundle", "cli", "desktop"), default="bundle",
                        help="Split products default to development unless --candidate is specified.")
    parser.add_argument("--version", default="")
    parser.add_argument("--candidate", action="store_true",
                        help="Build a native, internal split candidate from a clean Git checkout.")
    parser.add_argument("--profile", choices=("debug", "release"), default="release")
    parser.add_argument("--output-root", type=Path)
    parser.add_argument("--repo", type=Path, default=repo_default)
    parser.add_argument("--skip-build", action="store_true")
    parser.add_argument("--do-not-archive", action="store_true")
    parser.add_argument("--cli", type=Path)
    parser.add_argument("--worker", type=Path)
    parser.add_argument("--desktop", type=Path)
    parser.add_argument("--windows-mt", help="Windows SDK manifest tool for desktop PE staging")
    parser.add_argument("--embedding-pack", type=Path)
    parser.add_argument("--onnx-runtime-lib", type=Path)
    parser.add_argument("--embedded-model", type=Path)
    parser.add_argument("--embedded-model-manifest", type=Path)
    parser.add_argument("--embedded-worker", type=Path)
    parser.add_argument("--embedded-runtime-dir", type=Path)
    parser.add_argument("--project-license", type=Path)
    parser.add_argument("--sign-command")
    parser.add_argument("--sign-arg", action="append", default=[])
    parser.add_argument(
        "--macos-self-signed",
        action="store_true",
        help=(
            "Record macOS community-release self-signed codesign evidence "
            "written by the signing hook."
        ),
    )
    parser.add_argument(
        "--linux-external-self-signed",
        action="store_true",
        help=(
            "Declare that final Linux archives receive self-signed OpenPGP "
            "detached signatures outside the package tree."
        ),
    )
    parser.add_argument("--notarize-command")
    parser.add_argument("--notarize-arg", action="append", default=[])
    parser.add_argument("--require-signed", action="store_true")
    parser.add_argument("--require-notarized", action="store_true")
    return parser.parse_args()


def candidate_commit(repo: Path) -> str:
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, text=True).strip()

    commit = git("rev-parse", "HEAD")
    if not re.fullmatch(r"[0-9a-f]{40}", commit) or git("status", "--porcelain", "-uall"):
        fail("candidate requires a clean Git checkout")
    return commit


def main() -> int:
    try:
        args = parse_args()
        repo = regular_directory(args.repo, "repository")
        platform_name = detect_platform(args.platform)
        arch = detect_arch(args.arch)
        config = PLATFORMS[platform_name]
        split = args.product != "bundle"
        binary_ids = ("lawkb-worker",) + (
            ("lawkb-cli", "lawkb-desktop") if not split else (f"lawkb-{args.product}",)
        )
        if split:
            if not args.embedding_pack or not args.onnx_runtime_lib:
                fail("split product requires its own explicit embedding pack and ONNX Runtime")
            if (args.product == "cli" and args.desktop) or (args.product == "desktop" and args.cli):
                fail("a split product cannot accept the other product executable")
            if any((args.sign_command,args.require_signed,args.notarize_command,args.require_notarized,
                    args.macos_self_signed,args.linux_external_self_signed)):
                fail("split package signing/publishing is pending candidate acceptance")
            if args.product == "cli" and any((args.embedded_model,args.embedded_worker,args.embedded_runtime_dir,args.embedded_model_manifest)):
                fail("CLI does not include desktop-only embedded generation resources")
        platform_id = f"{platform_name}-{arch}"
        version = args.version or workspace_version(repo)
        if not VERSION_PATTERN.fullmatch(version):
            fail(f"version must be a simple semantic version: {version}")
        if args.require_signed and not args.sign_command:
            fail("--require-signed needs --sign-command")
        if args.require_notarized and (
            platform_name != "macos" or not args.notarize_command
        ):
            fail("--require-notarized requires macOS and --notarize-command")
        if args.notarize_command and platform_name != "macos":
            fail("notarization hooks are only enabled for macOS packages")
        if args.notarize_command and args.do_not_archive:
            fail("--notarize-command requires archive creation")
        if args.linux_external_self_signed and platform_name != "linux":
            fail("--linux-external-self-signed is valid only for Linux packages")

        env = os.environ.copy()
        source_commit = None
        if args.candidate:
            if not split or args.profile != "release" or args.skip_build:
                fail("candidate requires a release build of one split product")
            if any((args.cli, args.desktop, args.worker, args.embedded_worker)):
                fail("candidate cannot use prebuilt executables")
            if version != workspace_version(repo):
                fail("candidate version must match the workspace")
            if (platform_name, arch) != (detect_platform("auto"), detect_arch("auto")):
                fail("candidate requires a native host matching the package target")
            if env.get("CARGO_BUILD_TARGET"):
                fail("candidate does not support CARGO_BUILD_TARGET")
            source_commit = candidate_commit(repo)
            env["CARGO_TARGET_DIR"] = str((repo / env.get("CARGO_TARGET_DIR", "target")).resolve())
        if not args.skip_build:
            build_binaries(repo, args, env)

        target_dir = (Path(env["CARGO_TARGET_DIR"]) if args.candidate else repo / "target") / args.profile
        suffix = config["binary_suffix"]
        supplied = {"lawkb-cli": args.cli, "lawkb-worker": args.worker, "lawkb-desktop": args.desktop}
        sources = {binary: regular_file(supplied[binary] or target_dir / f"{binary}{suffix}", binary)
                   for binary in binary_ids}
        output_root = (args.output_root or repo / "dist").resolve()
        output_root.mkdir(parents=True, exist_ok=True)
        product_name = "lawkb" if not split else f"lawkb-{args.product}"
        package_name = f"{product_name}-v{version}-{platform_id}"
        package_dir = (output_root / package_name).resolve(strict=False)
        try:
            package_dir.relative_to(output_root)
        except ValueError:
            fail("package directory escapes output root")
        if package_dir == output_root:
            fail("package directory must be below output root")
        if package_dir.exists():
            if split:
                fail("split package output already exists; use a fresh output root")
            shutil.rmtree(package_dir)

        bin_dir = package_dir / "bin"
        bin_dir.mkdir(parents=True)
        packaged_binaries = {binary: bin_dir / f"{binary}{suffix}" for binary in binary_ids}
        for binary, source in sources.items():
            destination = packaged_binaries[binary]
            if platform_name == "windows" and sys.platform == "win32" and binary == "lawkb-desktop":
                # Cross-platform layout fixtures are not executable PEs.
                with source.open("rb") as stream:
                    is_pe = stream.read(2) == b"MZ"
                if is_pe:
                    from stage_windows_desktop import prepare_for_packaging
                    try:
                        prepare_for_packaging(source, destination, repo / "assets/brand/lawkb.ico",
                                              args.windows_mt)
                    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as exc:
                        fail(f"Windows desktop PE staging failed: {exc}")
                    continue
            copy_if_regular(source, destination, binary)
        if split:
            write_text(bin_dir / "lawkb-product.json", json.dumps({
                "schema_version": 1, "product": args.product,
                "version": version, "platform": platform_id
            },indent=2)+"\n")
        brand_artifact = None
        if args.product == "desktop" and platform_name in {"macos","linux"}:
            source, brand_artifact = (
                (repo/"assets"/"brand"/"lawkb.icns", "assets/lawkb.icns")
                if platform_name == "macos" else
                (repo/"release"/"lawkb.svg", "assets/lawkb.svg")
            )
            destination = package_dir / brand_artifact
            destination.parent.mkdir()
            copy_if_regular(source,destination,"desktop brand asset")
        evidence_policy_source = regular_file(
            repo / EVIDENCE_POLICY_RELATIVE,
            "app evidence policy configuration",
        )
        try:
            evidence_policy_data = json.loads(
                evidence_policy_source.read_text(encoding="utf-8")
            )
        except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
            fail(f"app evidence policy configuration is invalid JSON: {error}")
        if (
            not isinstance(evidence_policy_data, dict)
            or evidence_policy_data.get("schema_version") != 1
            or not isinstance(evidence_policy_data.get("id"), str)
            or not evidence_policy_data["id"].strip()
        ):
            fail(
                "app evidence policy configuration must be schema_version 1 "
                "with a non-empty id"
            )
        evidence_policy_destination = (
            package_dir / EVIDENCE_POLICY_RELATIVE
        )
        evidence_policy_destination.parent.mkdir(parents=True)
        shutil.copy2(evidence_policy_source, evidence_policy_destination)

        if args.embedding_pack is not None or args.onnx_runtime_lib is not None:
            if args.embedding_pack is None or args.onnx_runtime_lib is None:
                fail("--embedding-pack and --onnx-runtime-lib must be supplied together")
        embedding_included = args.embedding_pack is not None
        embedding_files: list[dict[str, Any]] = []
        embedding_manifest_data: dict[str, Any] | None = None
        if embedding_included:
            pack_root = regular_directory(args.embedding_pack, "embedding pack")
            pack_manifest_path = regular_file(
                pack_root / "embedding-pack.json",
                "embedding-pack.json",
            )
            embedding_manifest_data = read_json(
                pack_manifest_path,
                "embedding-pack.json",
            )
            if embedding_manifest_data.get("format_version") != 1:
                fail("embedding-pack.json format_version must be 1")
            for field in ("id", "version", "license"):
                if not isinstance(embedding_manifest_data.get(field), str) or not str(
                    embedding_manifest_data[field]
                ).strip():
                    fail(f"embedding-pack.json {field} must not be empty")
            declared_files = embedding_manifest_data.get("files")
            if not isinstance(declared_files, list) or not declared_files:
                fail("embedding-pack.json must declare files")
            embedding_destination = package_dir / "models" / "embedding"
            embedding_destination.mkdir(parents=True)
            seen_paths: set[str] = set()
            for item in declared_files:
                if not isinstance(item, dict):
                    fail("embedding pack file entry must be an object")
                relative = safe_relative(item.get("path"), "embedding pack file")
                if relative in seen_paths:
                    fail(f"duplicate embedding pack file: {relative}")
                seen_paths.add(relative)
                source = contained(pack_root, relative, "embedding pack file")
                regular_file(source, f"embedding pack file {relative}")
                if source.stat().st_size != item.get("size"):
                    fail(f"embedding pack size mismatch: {relative}")
                if sha256_file(source) != str(item.get("sha256", "")).lower():
                    fail(f"embedding pack sha256 mismatch: {relative}")
                destination = contained(
                    embedding_destination,
                    relative,
                    "embedding pack file",
                )
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(source, destination)
                embedding_files.append(
                    {
                        "path": f"models/embedding/{relative}",
                        "sha256": sha256_file(destination),
                        "size": destination.stat().st_size,
                    }
                )
            copy_if_regular(
                pack_manifest_path,
                embedding_destination / "embedding-pack.json",
                "embedding-pack.json",
            )
            onnx_source = regular_file(args.onnx_runtime_lib, "ONNX Runtime library")
            copy_if_regular(
                onnx_source,
                bin_dir / config["onnx_name"],
                "ONNX Runtime library",
            )

        embedded_args = [
            args.embedded_model,
            args.embedded_worker,
            args.embedded_runtime_dir,
        ]
        embedded_included = any(value is not None for value in embedded_args)
        embedded_model_manifest_data: dict[str, Any] | None = None
        embedded_model_name: str | None = None
        runtime_files: list[Path] = []
        if embedded_included:
            if any(value is None for value in embedded_args):
                fail(
                    "--embedded-model, --embedded-worker, and "
                    "--embedded-runtime-dir must be supplied together"
                )
            model_source = regular_file(args.embedded_model, "embedded model")
            embedded_worker_source = regular_file(
                args.embedded_worker,
                "embedded-enabled worker",
            )
            runtime_root = regular_directory(
                args.embedded_runtime_dir,
                "embedded runtime directory",
            )
            manifest_path = args.embedded_model_manifest or Path(
                f"{model_source}.manifest.json"
            )
            embedded_model_manifest_data = read_json(
                manifest_path,
                "embedded model manifest",
            )
            if embedded_model_manifest_data.get("format_version") != 1:
                fail("embedded model manifest format_version must be 1")
            if embedded_model_manifest_data.get("file") != model_source.name:
                fail("embedded model manifest file does not match selected model")
            if not isinstance(embedded_model_manifest_data.get("license"), str) or not str(
                embedded_model_manifest_data["license"]
            ).strip():
                fail("embedded model manifest license must not be empty")
            if embedded_model_manifest_data.get("size_bytes") != model_source.stat().st_size:
                fail("embedded model size mismatch")
            if sha256_file(model_source) != str(
                embedded_model_manifest_data.get("sha256", "")
            ).lower():
                fail("embedded model sha256 mismatch")
            copy_if_regular(
                embedded_worker_source,
                packaged_binaries["lawkb-worker"],
                "embedded-enabled worker",
            )
            runtime_files = sorted(
                (
                    item
                    for item in runtime_root.iterdir()
                    if item.is_file()
                    and is_embedded_runtime(item.name, config["runtime_kind"])
                ),
                key=lambda item: item.name,
            )
            if not runtime_files:
                fail("embedded runtime directory contains no platform runtime libraries")
            seen_runtime: set[str] = {config["onnx_name"]}
            has_ggml = False
            has_llama = False
            for runtime_file in runtime_files:
                if runtime_file.is_symlink():
                    fail(f"embedded runtime must not be a symlink: {runtime_file}")
                if runtime_file.name in seen_runtime:
                    fail(f"duplicate runtime file name: {runtime_file.name}")
                seen_runtime.add(runtime_file.name)
                lower = runtime_file.name.lower()
                has_ggml = has_ggml or "ggml" in lower
                has_llama = has_llama or "llama" in lower
                copy_if_regular(
                    runtime_file,
                    bin_dir / runtime_file.name,
                    "embedded runtime library",
                )
            if not has_ggml or not has_llama:
                fail("embedded runtime must include ggml and llama libraries")
            embedded_model_name = model_source.name
            embedded_dir = package_dir / "models" / "embedded"
            embedded_dir.mkdir(parents=True)
            copy_if_regular(
                model_source,
                embedded_dir / embedded_model_name,
                "embedded model",
            )
            copy_if_regular(
                manifest_path,
                embedded_dir / f"{embedded_model_name}.manifest.json",
                "embedded model manifest",
            )

        signed = False
        if args.sign_command:
            run_hook(
                args.sign_command,
                args.sign_arg,
                [
                    packaged_binaries["lawkb-cli"],
                    packaged_binaries["lawkb-worker"],
                    packaged_binaries["lawkb-desktop"],
                ],
                "signing",
            )
            signed = True
        if args.macos_self_signed:
            if platform_name != "macos":
                fail("--macos-self-signed is valid only for macOS packages")
            if not args.sign_command:
                fail("--macos-self-signed requires --sign-command")
            if args.notarize_command:
                fail("self-signed community packages must not claim notarization")

        self_signed_evidence: dict[str, Any] | None = None
        if args.macos_self_signed:
            self_signed_evidence = verify_macos_self_signed_evidence(package_dir)

        license_source = regular_file(
            args.project_license or repo / "LICENSE",
            "project license",
        )
        shutil.copy2(license_source, package_dir / "LICENSE")
        shutil.copy2(
            repo / "release" / "THIRD_PARTY_NOTICES.md",
            package_dir / "THIRD_PARTY_NOTICES.md",
        )
        if (
            embedding_manifest_data
            and embedding_manifest_data.get("id") == "BAAI/bge-small-zh-v1.5"
            and embedding_manifest_data.get("version") == "1.0.0-qdrant-46fbe35f"
        ):
            supplement = repo / "docs/licenses/bge-onnxruntime-1.31.0.md"
            with (package_dir / "THIRD_PARTY_NOTICES.md").open("a", encoding="utf-8") as notices:
                notices.write("\n\n" + supplement.read_text(encoding="utf-8"))
                extra = repo / "docs/licenses/bge-provenance.md"
                notices.write("\n\n" + extra.read_text(encoding="utf-8"))
        verifier_source = repo / "tools" / "verify_release_package.py"
        shutil.copy2(verifier_source, package_dir / "verify-package.py")
        archive_name = f"{package_name}{config['archive_suffix']}"
        readme = (repo / "release" / "PACKAGE_README_CROSS_PLATFORM.md").read_text(
            encoding="utf-8"
        )
        verify_command = (
            "python verify-package.py ."
            if platform_name == "windows"
            else "python3 verify-package.py ."
        )
        readme = (
            readme.replace("{{VERSION}}", version)
            .replace("{{PROFILE}}", args.profile)
            .replace("{{PLATFORM}}", platform_id)
            .replace("{{ARCH}}", arch)
            .replace("{{ARCHIVE}}", archive_name)
            .replace("{{VERIFY_COMMAND}}", verify_command)
            .replace(
                "{{SIGNING_LABEL}}",
                (
                    "self-signed community release"
                    if self_signed_evidence is not None
                    else "unsigned development"
                ),
            )
            .replace(
                "{{SIGNING_DETAIL}}",
                (
                    "The three binaries are signed with a self-signed macOS "
                    "community-release certificate. They are not Developer ID "
                    "signed, not notarized, and not trusted by Gatekeeper or the "
                    "public Apple trust chain."
                    if self_signed_evidence is not None
                    else "It is hash-verified at assembly time and is not a signed "
                    "or notarized release."
                ),
            )
            .replace(
                "{{SIGNING_GUIDANCE}}",
                (
                    "## macOS self-signed community signature\n\n"
                    "The three binaries are signed with the self-signed certificate "
                    "in `trust/lawkb-self-signed.cer`; sanitized `codesign` evidence "
                    "is in `trust/lawkb-self-signed-evidence.json`. Verify with "
                    "`codesign --verify --strict --verbose=2 <binary>` and "
                    "`codesign -dv --verbose=4 <binary>`. This certificate has no "
                    "public Apple trust chain and the package is not notarized. "
                    "Gatekeeper may block first launch. For a dedicated test machine, "
                    "explicitly trust the exported public certificate or remove the "
                    "quarantine attribute from the extracted files; do not disable "
                    "Gatekeeper globally."
                    if self_signed_evidence is not None
                    else ""
                ),
            )
        )
        if split:
            command = f"bin/lawkb-{args.product}{suffix}"
            if args.candidate:
                verify_command += " --mode candidate"
                notice = f"Unsigned internal candidate from {source_commit}. Not approved for release. "
            else:
                notice = "Unsigned local development split product; not a candidate/release. "
            readme = (
                f"# lawkb-{args.product} {version} ({platform_id})\n\n"
                + notice + "The legacy combined package remains available as a separate install.\n\n"
                f"Verify: `{verify_command}`. Start: `{command}`"
                + (" `--help`" if args.product == "cli" else "") + ".\n\n"
                "Keep this entire directory intact. Its own worker, evidence policy, "
                "embedding pack and ONNX Runtime must remain adjacent; no desktop/CLI "
                "sibling package or PATH worker is borrowed. Do not merge installation roots. "
                "Use absolute paths or place the intended root's bin directory first on PATH. "
                "For migration, remove stale combined-package PATH entries only after verifying "
                "the independently installed product; this pack makes no PATH changes. "
                "Explicit CLI flags, including a user-provided model pack, retain legacy semantics.\n\n"
                "Workspaces are separate from installations. Back them up before upgrading, "
                "close all processes using a workspace before switching products, and remove only "
                "the selected installation directory after confirming no process is using it.\n"
            )
        write_text(package_dir / "README.md", readme)

        binary_notes = {
            "lawkb-cli": "Offline CLI; uses the adjacent managed worker.",
            "lawkb-worker": "Isolated parser and embedded-llama generation worker." if embedded_included else "Isolated parser and optional model worker.",
            "lawkb-desktop": "GPUI desktop build; platform signing and release acceptance pending.",
        }
        components: list[dict[str, Any]] = [
            component(package_dir, component_id=binary, kind="binary", required=True,
                      artifact=f"bin/{binary}{suffix}", license_name="MIT",
                      notes=binary_notes[binary], platform_id=platform_id)
            for binary in binary_ids
        ] + [
            component(
                package_dir,
                component_id="evidence-policy",
                kind="configuration",
                required=True,
                artifact=EVIDENCE_POLICY_RELATIVE,
                license_name="MIT",
                notes=(
                    "Versioned app-owned evidence-policy tuning resource; "
                    "replaced when the package is updated."
                ),
                platform_id=platform_id,
            ),
            component(
                package_dir,
                component_id="local-hash-char-ngram-v1",
                kind="builtin-model",
                required=True,
                artifact=None,
                license_name="MIT",
                notes="Deterministic offline hash embedding fallback.",
                platform_id=platform_id,
                builtin=True,
            ),
            component(
                package_dir,
                component_id="lance-ngram-tokenizer",
                kind="tokenizer",
                required=True,
                artifact=None,
                license_name="MIT",
                notes="Built-in LanceDB ngram tokenizer; no dictionary download.",
                platform_id=platform_id,
                builtin=True,
            ),
        ]

        if split:
            components.append(component(
                package_dir, component_id="split-product-identity", kind="configuration", required=True,
                artifact="bin/lawkb-product.json", license_name="MIT",
                notes="Pins managed worker and ONNX Runtime to this independent product root.",
                platform_id=platform_id))
        if brand_artifact:
            components.append(component(
                package_dir, component_id="desktop-brand", kind="configuration", required=True,
                artifact=brand_artifact, license_name="MIT", notes="Platform desktop application icon.",
                platform_id=platform_id))
        if self_signed_evidence is not None:
            components.extend(
                [
                    component(
                        package_dir,
                        component_id="macos-self-signed-certificate",
                        kind="configuration",
                        required=True,
                        artifact=MACOS_SELF_SIGNED_CERTIFICATE_RELATIVE,
                        license_name="Public certificate (self-signed)",
                        notes=(
                            "Public DER certificate for local macOS acceptance "
                            "signature verification."
                        ),
                        platform_id=platform_id,
                    ),
                    component(
                        package_dir,
                        component_id="macos-self-signed-signing-evidence",
                        kind="configuration",
                        required=True,
                        artifact=MACOS_SELF_SIGNED_EVIDENCE_RELATIVE,
                        license_name="MIT",
                        notes=(
                            "Sanitized macOS codesign evidence; no private key, "
                            "keychain, or password."
                        ),
                        platform_id=platform_id,
                    ),
                ]
            )

        if embedding_included and embedding_manifest_data is not None:
            components.append(
                component(
                    package_dir,
                    component_id="semantic-embedding-pack",
                    kind="model-pack",
                    required=split,
                    artifact="models/embedding/embedding-pack.json",
                    license_name=str(embedding_manifest_data["license"]),
                    notes="Explicitly enabled local semantic embedding pack; no runtime download.",
                    platform_id=platform_id,
                    files=embedding_files,
                    extra={
                        "version": str(embedding_manifest_data["version"]),
                        "model_id": str(embedding_manifest_data["id"]),
                    },
                )
            )
            components.append(
                component(
                    package_dir,
                    component_id="onnxruntime-cpu",
                    kind="runtime",
                    required=split,
                    artifact=f"bin/{config['onnx_name']}",
                    license_name="MIT",
                    notes="Dynamically loaded ONNX Runtime CPU runtime.",
                    platform_id=platform_id,
                )
            )

        if embedded_included and embedded_model_manifest_data is not None:
            assert embedded_model_name is not None
            model_relative = f"models/embedded/{embedded_model_name}"
            sidecar_relative = f"{model_relative}.manifest.json"
            sidecar_path = contained(package_dir, sidecar_relative, "embedded manifest")
            components.append(
                component(
                    package_dir,
                    component_id="embedded-generation-model",
                    kind="model-pack",
                    required=False,
                    artifact=model_relative,
                    license_name=str(embedded_model_manifest_data["license"]),
                    notes=(
                        "Requires the embedded-llama-enabled worker and declared "
                        "runtime libraries."
                    ),
                    platform_id=platform_id,
                    files=[
                        {
                            "path": sidecar_relative,
                            "sha256": sha256_file(sidecar_path),
                            "size": sidecar_path.stat().st_size,
                        }
                    ],
                )
            )
            runtime_relatives = [
                f"bin/{runtime_file.name}" for runtime_file in runtime_files
            ]
            components.append(
                component(
                    package_dir,
                    component_id="embedded-llama-runtime",
                    kind="runtime",
                    required=False,
                    artifact=runtime_relatives[0],
                    license_name="MIT OR Apache-2.0",
                    notes=(
                        "Native runtime for an embedded-llama-enabled worker."
                    ),
                    platform_id=platform_id,
                    files=[
                        {
                            "path": relative,
                            "sha256": sha256_file(contained(package_dir, relative, "runtime")),
                            "size": contained(package_dir, relative, "runtime").stat().st_size,
                        }
                        for relative in runtime_relatives[1:]
                    ],
                )
            )

        generated_at = datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
        release_label = (
            f"{version}-{platform_id}-{args.profile}-"
            f"{'signed' if signed else 'unsigned'}"
        )
        if platform_name == "windows":
            signing_status = "resolved"
            signing_blocking = False
            signing_reason = (
                "Community release policy resolves signing by publishing "
                "Windows portable packages only; Authenticode and an NSIS "
                "installer are not release inputs."
            )
        elif self_signed_evidence is not None:
            signing_status = "resolved"
            signing_blocking = False
            signing_reason = (
                "Community release policy accepts macOS self-signed codesign "
                "evidence; Apple notarization is not required."
            )
        elif args.linux_external_self_signed:
            signing_status = "resolved"
            signing_blocking = False
            signing_reason = (
                "Final Linux archives receive community self-signed OpenPGP "
                "detached signatures and an exported public key."
            )
        elif signed:
            signing_status = "resolved"
            signing_blocking = False
            signing_reason = "Binaries were signed by the configured external hook."
        else:
            signing_status = "pending"
            signing_blocking = True
            signing_reason = (
                "Package binaries are unsigned and no community signing policy "
                "was declared."
            )
        unresolved: list[dict[str, Any]] = [
            {
                "id": f"{platform_name}-code-signing",
                "status": signing_status,
                "blocking_release": signing_blocking,
                "reason": signing_reason,
            },
            {
                "id": "offline-release-acceptance",
                "status": "pending",
                "blocking_release": True,
                "reason": "Final clean-machine and cross-platform rollback acceptance remain pending.",
            },
            {
                "id": "production-embedding-model-pack",
                "status": "pending" if embedding_included else "not-frozen",
                "blocking_release": True,
                "reason": "Optional packs may be packaged explicitly, but final redistribution notices and release approval remain pending.",
            },
            {
                "id": "embedded-llama-native-validation",
                "status": "resolved" if embedded_included else "excluded",
                "blocking_release": False,
                "reason": "Optional embedded generation is included only with an embedded-enabled worker and verified runtime/model files.",
            },
            {
                "id": "pdf-ocr-pipeline",
                "status": "excluded",
                "blocking_release": False,
                "reason": "PDF support is text-layer only; scanned/image OCR is not included.",
            },
        ]
        if platform_name == "macos":
            unresolved.insert(
                1,
                {
                    "id": "macos-notarization",
                    "status": "resolved",
                    "blocking_release": False,
                    "reason": (
                        "A post-archive notarization hook is configured."
                        if args.notarize_command
                        else "Community release policy resolves this gate by "
                        "publishing un-notarized self-signed macOS artifacts."
                    ),
                },
            )

        manifest = {
            "schema_version": 1,
            "release": release_label,
            "generated_at": generated_at,
            "package": {
                "name": package_name,
                "version": version,
                "profile": args.profile,
                "platform": platform_id,
                "architecture": arch,
                "distribution_policy": COMMUNITY_POLICY_ID,
                "distribution_channel": "community",
                "release_artifact": (
                    "portable-zip"
                    if platform_name == "windows"
                    else (
                        "portable-tar.gz+app+dmg"
                        if platform_name == "macos"
                        else "portable-tar.gz+deb"
                    )
                ),
                "signed": signed,
                "signature_status": (
                    MACOS_SELF_SIGNED_RELEASE_MODE
                    if self_signed_evidence is not None
                    else ("signed-hook" if signed else "unsigned")
                ),
                "artifact_signing": (
                    "self-signed-openpgp-detached"
                    if args.linux_external_self_signed
                    else (
                        "self-signed-codesign"
                        if self_signed_evidence is not None
                        else ("external-sign-hook" if signed else "none")
                    )
                ),
                "notarized": False,
                "notarization_status": (
                    "hook-configured-post-archive"
                    if args.notarize_command
                    else ("not-run" if platform_name == "macos" else "not-applicable")
                ),
                "optional_resources": {
                    "semantic_embedding_pack": embedding_included,
                    "onnx_runtime": embedding_included,
                    "embedded_generation_model": embedded_included,
                },
            },
            "platforms": [
                {
                    "id": platform_id,
                    "status": "pending",
                    "evidence": (
                        "Package assembled and integrity-verified locally; final "
                        "platform distribution acceptance remains pending."
                    ),
                }
            ],
            "components": components,
            "unresolved_release_inputs": unresolved,
        }
        if split:
            manifest["package"].update({
                "product": args.product, "distribution_channel": "development-split",
                "release_artifact": "portable-zip" if platform_name == "windows" else "portable-tar.gz",
            })
            manifest["unresolved_release_inputs"].append({
                "id": "split-product-candidate-acceptance", "status": "pending",
                "blocking_release": True,
                "reason": "M5/M6 independent-product native, signing, migration and rollback acceptance pending.",
            })
        if args.candidate:
            if candidate_commit(repo) != source_commit:
                fail("candidate source changed during assembly")
            manifest["package"].update(distribution_channel="candidate-split", source_commit=source_commit)
        if self_signed_evidence is not None:
            manifest["package"].update(
                {
                    "signature_subject": self_signed_evidence["subject"],
                    "signature_identity_hash": self_signed_evidence["identity_hash"],
                    "signature_certificate_sha256": self_signed_evidence[
                        "certificate_sha256"
                    ],
                    "signature_timestamped": False,
                    "signature_full_chain_trusted": False,
                    "code_signature_verified": True,
                }
            )
        write_text(
            package_dir / "release-manifest.json",
            json.dumps(manifest, indent=2, ensure_ascii=False) + "\n",
        )
        summary, _errors, _warnings = verify_package(
            package_dir,
            mode="candidate" if args.candidate else "development",
            require_signed=args.require_signed,
        )

        archive_path = output_root / archive_name
        archive_hash: str | None = None
        if not args.do_not_archive:
            create_archive(package_dir, archive_path, platform_name)
            archive_hash = sha256_file(archive_path)
            write_text(
                output_root / f"{archive_path.name}.sha256",
                f"{archive_hash}  {archive_path.name}\n",
            )
            if args.notarize_command:
                run_hook(
                    args.notarize_command,
                    args.notarize_arg,
                    [archive_path],
                    "notarization",
                )
                write_text(
                    output_root / f"{archive_path.name}.notarization.json",
                    json.dumps(
                        {
                            "schema_version": 1,
                            "status": "hook-succeeded",
                            "archive": archive_path.name,
                            "archive_sha256": archive_hash,
                            "generated_at": datetime.now(UTC).strftime(
                                "%Y-%m-%dT%H:%M:%SZ"
                            ),
                            "evidence_source": "external-notarization-hook",
                        },
                        indent=2,
                        ensure_ascii=False,
                    )
                    + "\n",
                )

        print(f"package_dir={package_dir}")
        print(f"platform={platform_id}")
        print(f"components={summary['components']}")
        print(f"files={summary['files']}")
        print(f"signed={str(signed).lower()}")
        if archive_hash is not None:
            print(f"archive={archive_path}")
            print(f"archive_sha256={archive_hash}")
        if args.notarize_command and archive_hash is not None:
            print("notarized_hook=passed")
        return 0
    except (PackagingError, VerificationError, OSError, subprocess.CalledProcessError) as error:
        print(f"packaging failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
