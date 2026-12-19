#!/usr/bin/env python3
"""Build and assemble the official Linux x64 LawKB release bundle."""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import subprocess
import sys

from build_linux_deb import (
    DebianPackageError,
    build_deb,
    debian_version,
    write_evidence,
)
from prepare_linux_release_resources import ResourceError


VERSION_PATTERN = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(?:[+-][A-Za-z0-9.-]+)?$")


class OfficialPackageError(RuntimeError):
    pass


def workspace_version(repo: Path) -> str:
    text = (repo / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(
        r"(?ms)^\[workspace\.package\].*?^version\s*=\s*\"([^\"]+)\"", text
    )
    if not match:
        raise OfficialPackageError("could not read workspace version from Cargo.toml")
    return match.group(1)


def regular_directory(path: Path, label: str) -> Path:
    resolved = path.expanduser().resolve()
    if resolved.is_symlink() or not resolved.is_dir():
        raise OfficialPackageError(f"{label} is not a regular directory: {path}")
    return resolved


def regular_file(path: Path, label: str) -> Path:
    resolved = path.expanduser().resolve()
    if resolved.is_symlink() or not resolved.is_file():
        raise OfficialPackageError(f"{label} is not a regular file: {path}")
    return resolved


def run_checked(command: list[str], *, cwd: Path | None = None) -> None:
    subprocess.run(command, cwd=cwd, check=True)


def build_binaries(repo: Path, profile: str) -> None:
    if not sys.platform.startswith("linux"):
        raise OfficialPackageError(
            "--skip-build is required when assembling a Linux package off Linux"
        )
    release = ["--release"] if profile == "release" else []
    run_checked(["cargo", "build", "-p", "lawkb-cli", *release], cwd=repo)
    run_checked(
        [
            "cargo",
            "build",
            "-p",
            "lawkb-worker",
            "--features",
            "fastembed-embeddings",
            *release,
        ],
        cwd=repo,
    )
    run_checked(
        [
            "cargo",
            "build",
            "-p",
            "lawkb-desktop",
            "--features",
            "gpui-ui",
            *release,
        ],
        cwd=repo,
    )


def parse_args() -> argparse.Namespace:
    repo_default = Path(__file__).resolve().parent.parent
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, default=repo_default)
    parser.add_argument("--version")
    parser.add_argument("--profile", choices=("debug", "release"), default="release")
    parser.add_argument("--skip-build", action="store_true")
    parser.add_argument("--output-root", type=Path, default=repo_default / "dist")
    parser.add_argument(
        "--embedding-pack",
        type=Path,
        default=repo_default / ".tmp" / "linux-release-resources" / "embedding-pack",
    )
    parser.add_argument(
        "--onnx-runtime-lib",
        type=Path,
        default=repo_default
        / ".tmp"
        / "linux-release-resources"
        / "onnxruntime"
        / "libonnxruntime.so",
    )
    parser.add_argument("--icon", type=Path)
    parser.add_argument("--no-deb", action="store_true")
    parser.add_argument(
        "--external-self-signed",
        action="store_true",
        help=(
            "Declare that the final tar.gz/deb receive self-signed OpenPGP "
            "detached signatures from sign_linux_self_signed_release.py."
        ),
    )
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    repo = regular_directory(args.repo, "repository")
    version = args.version or workspace_version(repo)
    if not VERSION_PATTERN.fullmatch(version):
        print(
            f"package failed: version must be a simple semantic version: {version}",
            file=sys.stderr,
        )
        return 1
    output_root = args.output_root.expanduser().resolve()
    output_root.mkdir(parents=True, exist_ok=True)
    try:
        embedding_pack = regular_directory(args.embedding_pack, "embedding pack")
        onnx_library = regular_file(args.onnx_runtime_lib, "ONNX Runtime library")
        icon = regular_file(args.icon or repo / "release" / "lawkb.svg", "application icon")
        if not args.skip_build:
            build_binaries(repo, args.profile)

        package_command = [
            sys.executable,
            str(repo / "tools" / "package_release.py"),
            "--repo",
            str(repo),
            "--platform",
            "linux",
            "--arch",
            "x86_64",
            "--version",
            version,
            "--profile",
            args.profile,
            "--skip-build",
            "--embedding-pack",
            str(embedding_pack),
            "--onnx-runtime-lib",
            str(onnx_library),
            "--output-root",
            str(output_root),
        ]
        if args.external_self_signed:
            package_command.append("--linux-external-self-signed")
        run_checked(package_command)
        package_dir = output_root / f"lawkb-v{version}-linux-x86_64"
        archive = output_root / f"{package_dir.name}.tar.gz"
        if not archive.is_file():
            raise OfficialPackageError(f"portable archive was not created: {archive}")

        deb_path: Path | None = None
        if not args.no_deb:
            deb_path, _sidecar = build_deb(
                package_dir,
                output_root,
                version,
                icon,
            )
            evidence = write_evidence(
                output_root,
                package_dir,
                archive,
                deb_path,
                version,
                embedding_pack,
                onnx_library,
            )
        else:
            evidence = None

        print(f"package_dir={package_dir}")
        print(f"portable_archive={archive}")
        if deb_path is not None:
            print(f"debian_package={deb_path}")
        if evidence is not None:
            print(f"release_evidence={evidence}")
    except (
        OSError,
        subprocess.CalledProcessError,
        OfficialPackageError,
        DebianPackageError,
        ResourceError,
    ) as error:
        print(f"Linux package build failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
