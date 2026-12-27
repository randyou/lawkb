#!/usr/bin/env python3
"""Assemble a Debian package from a verified LawKB Linux portable package."""

from __future__ import annotations

import argparse
from datetime import UTC, datetime
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys


class DebianPackageError(RuntimeError):
    pass


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def debian_version(version: str) -> str:
    """Map a SemVer prerelease separator to Debian's lower-sorting tilde."""

    candidate = version.replace("-", "~")
    if not re.fullmatch(r"[0-9][A-Za-z0-9.+:~]*", candidate):
        raise DebianPackageError(f"version is not valid for a Debian package: {version}")
    return candidate


def installed_size_kib(root: Path) -> int:
    total = sum(
        path.stat().st_size
        for path in root.rglob("*")
        if path.is_file() and not path.is_symlink()
    )
    return max(1, (total + 1023) // 1024)


def _desktop_entry() -> str:
    return """[Desktop Entry]
Type=Application
Name=LawKB
Name[zh_CN]=LawKB 离线法律知识库
Comment=Offline legal knowledge base with hybrid retrieval
Comment[zh_CN]=支持混合检索的离线法律知识库
Exec=/usr/bin/lawkb-desktop
Icon=lawkb
Terminal=false
Categories=Office;Database;Education;
Keywords=law;legal;knowledge;法律;法规;知识库;
StartupNotify=true
"""


def _control_file(version: str, size_kib: int) -> str:
    return f"""Package: lawkb
Version: {debian_version(version)}
Section: misc
Priority: optional
Architecture: amd64
Maintainer: randyou <randyou@users.noreply.github.com>
Installed-Size: {size_kib}
Depends: libc6, libgcc-s1, libstdc++6, libvulkan1, libxkbcommon0, libxkbcommon-x11-0, libxcb1, libxcb-randr0, libxcb-shape0, libxcb-shm0, libxcb-xfixes0, libxcb-xkb1, libx11-xcb1, libfontconfig1, libfreetype6, libasound2 | libasound2t64
Homepage: https://github.com/randyou/lawkb
Description: offline legal knowledge base for desktop and CLI
 LawKB imports local legal materials, preserves an authoritative SQLite
 store, and builds a hybrid BM25 and BGE dense LanceDB index. This package
 bundles the desktop application, CLI, worker, BGE model pack, and ONNX
 Runtime CPU library. Final release artifacts carry external self-signed
 OpenPGP detached signatures under the community distribution policy.
"""


def stage_debian_package(
    package_dir: Path,
    staging_root: Path,
    version: str,
    icon_source: Path,
) -> Path:
    package_dir = package_dir.resolve()
    if not package_dir.is_dir():
        raise DebianPackageError(f"package directory is missing: {package_dir}")
    for required in (
        "bin/lawkb-cli",
        "bin/lawkb-worker",
        "bin/lawkb-desktop",
        "config/evidence-policy.json",
        "models/embedding/embedding-pack.json",
        "bin/libonnxruntime.so",
        "release-manifest.json",
        "verify-package.py",
    ):
        path = package_dir / required
        if not path.is_file():
            raise DebianPackageError(f"package is missing required file: {required}")
    if staging_root.exists():
        shutil.rmtree(staging_root)
    staging_root.mkdir(parents=True)

    installed_root = staging_root / "usr" / "lib" / "lawkb"
    shutil.copytree(package_dir, installed_root, symlinks=True)
    for name in ("lawkb-cli", "lawkb-worker", "lawkb-desktop"):
        (installed_root / "bin" / name).chmod(0o755)

    usr_bin = staging_root / "usr" / "bin"
    usr_bin.mkdir(parents=True, exist_ok=True)
    for command, binary in (
        ("lawkb", "lawkb-cli"),
        ("lawkb-desktop", "lawkb-desktop"),
    ):
        link = usr_bin / command
        if link.exists() or link.is_symlink():
            link.unlink()
        link.symlink_to(f"../lib/lawkb/bin/{binary}")

    applications = staging_root / "usr" / "share" / "applications"
    applications.mkdir(parents=True, exist_ok=True)
    (applications / "lawkb.desktop").write_text(
        _desktop_entry(), encoding="utf-8", newline="\n"
    )
    icons = staging_root / "usr" / "share" / "icons" / "hicolor" / "scalable" / "apps"
    icons.mkdir(parents=True, exist_ok=True)
    shutil.copy2(icon_source, icons / "lawkb.svg")

    debian = staging_root / "DEBIAN"
    debian.mkdir(parents=True)
    (debian / "control").write_text(
        _control_file(version, installed_size_kib(staging_root)),
        encoding="utf-8",
        newline="\n",
    )
    (debian / "conffiles").write_text("", encoding="utf-8", newline="\n")
    return staging_root


def stage_split_debian_product(package_dir: Path, staging_root: Path) -> Path:
    """Stage a local unsigned split package without owning the other product.

    Legacy installed 'lawkb' owns both command names, so declare Conflicts
    rather than letting a package manager overwrite the old installation.
    """
    from verify_release_package import VerificationError, verify_package
    try:
        verify_package(package_dir,mode="development")
    except VerificationError as error:
        raise DebianPackageError(f"invalid split product: {error}") from error
    package=json.loads((package_dir/"release-manifest.json").read_text(encoding="utf8"))["package"]
    product=package.get("product")
    if product not in {"cli","desktop"} or package.get("platform")!="linux-x86_64":
        raise DebianPackageError("split Debian staging requires a Linux x86_64 CLI or desktop product")
    if staging_root.exists():
        raise DebianPackageError("split staging root already exists; choose a fresh directory")
    name=f"lawkb-{product}"
    installed=staging_root/"usr"/"lib"/name
    shutil.copytree(package_dir,installed)
    for binary in (f"lawkb-{product}","lawkb-worker"):
        (installed/"bin"/binary).chmod(0o755)
    usr_bin=staging_root/"usr"/"bin"
    usr_bin.mkdir(parents=True)
    command="lawkb" if product=="cli" else "lawkb-desktop"
    (usr_bin/command).symlink_to(f"../lib/{name}/bin/{name}")
    if product=="desktop":
        applications=staging_root/"usr"/"share"/"applications"
        applications.mkdir(parents=True)
        (applications/"lawkb-desktop.desktop").write_text(
            _desktop_entry().replace("Icon=lawkb\n","Icon=lawkb-desktop\n"),
            encoding="utf8")
        icons=staging_root/"usr"/"share"/"icons"/"hicolor"/"scalable"/"apps"
        icons.mkdir(parents=True)
        shutil.copy2(installed/"assets"/"lawkb.svg",icons/"lawkb-desktop.svg")
    debian=staging_root/"DEBIAN"
    debian.mkdir()
    dependencies=("libc6, libgcc-s1, libstdc++6" if product=="cli" else
                  _control_file(package["version"],1).split("Depends: ",1)[1].splitlines()[0])
    control=(f"Package: {name}\nVersion: {debian_version(package['version'])}\n"
             "Section: misc\nPriority: optional\nArchitecture: amd64\n"
             "Maintainer: randyou <randyou@users.noreply.github.com>\n"
             f"Installed-Size: {installed_size_kib(staging_root)}\nDepends: {dependencies}\n"
             "Conflicts: lawkb\n"
             f"Description: LawKB {product} independent development product\n"
             " Unsigned local split product. Not a published release.\n")
    (debian/"control").write_text(control,encoding="utf8")
    (debian/"conffiles").write_text("",encoding="utf8")
    return staging_root


def build_deb(
    package_dir: Path,
    output_root: Path,
    version: str,
    icon_source: Path,
    *,
    staging_root: Path | None = None,
    dpkg_deb: str | None = None,
) -> tuple[Path, Path]:
    output_root.mkdir(parents=True, exist_ok=True)
    stage = staging_root or output_root / ".deb-staging"
    stage_debian_package(package_dir, stage, version, icon_source)
    deb_version = debian_version(version)
    deb_path = output_root / f"lawkb_{deb_version}_amd64.deb"
    executable = dpkg_deb or shutil.which("dpkg-deb")
    if executable is None:
        raise DebianPackageError(
            "dpkg-deb is required to build the .deb package; install dpkg-dev"
        )
    subprocess.run(
        [executable, "--root-owner-group", "--build", str(stage), str(deb_path)],
        check=True,
    )
    if staging_root is None:
        shutil.rmtree(stage)
    sidecar = output_root / f"{deb_path.name}.sha256"
    sidecar.write_text(
        f"{sha256_file(deb_path)}  {deb_path.name}\n", encoding="utf-8", newline="\n"
    )
    return deb_path, sidecar


def tree_sha256(root: Path) -> str:
    digest = hashlib.sha256()
    for path in sorted(root.rglob("*")):
        if not path.is_file():
            continue
        relative = path.relative_to(root).as_posix()
        digest.update(relative.encode("utf-8"))
        digest.update(b"\0")
        digest.update(str(path.stat().st_size).encode("ascii"))
        digest.update(b"\0")
        digest.update(sha256_file(path).encode("ascii"))
        digest.update(b"\n")
    return digest.hexdigest()


def write_evidence(
    output_root: Path,
    package_dir: Path,
    archive: Path,
    deb: Path,
    version: str,
    embedding_pack: Path,
    onnx_library: Path,
) -> Path:
    evidence = {
        "schema_version": 1,
        "generated_at": datetime.now(UTC).isoformat(),
        "version": version,
        "platform": "linux-x86_64",
        "signature": {
            "status": "unsigned",
            "checksum_is_code_signature": False,
            "gpg_detached_signature": None,
        },
        "portable_archive": {
            "name": archive.name,
            "size_bytes": archive.stat().st_size,
            "sha256": sha256_file(archive),
        },
        "debian_package": {
            "name": deb.name,
            "size_bytes": deb.stat().st_size,
            "sha256": sha256_file(deb),
        },
        "package_tree_sha256": tree_sha256(package_dir),
        "embedded_resources": {
            "embedding_pack": {
                "id": "BAAI/bge-small-zh-v1.5",
                "version": "1.0.0-qdrant-46fbe35f",
                "manifest_sha256": sha256_file(
                    embedding_pack / "embedding-pack.json"
                ),
                "model_sha256": sha256_file(embedding_pack / "model.onnx"),
            },
            "onnxruntime": {
                "version": "1.31.0",
                "library_sha256": sha256_file(onnx_library),
            },
        },
        "notes": [
            "Checksums establish integrity only; they are not code signatures.",
            "Debian package is unsigned and intended for local or community acceptance.",
            "Ubuntu runner runtime smoke is recorded separately after package assembly.",
        ],
    }
    destination = output_root / "linux-release-evidence.json"
    destination.write_text(
        json.dumps(evidence, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
        newline="\n",
    )
    return destination


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package-dir", type=Path, required=True)
    parser.add_argument("--version")
    parser.add_argument("--output-root", type=Path, required=True)
    parser.add_argument("--icon", type=Path)
    parser.add_argument("--stage-split-development",action="store_true",
                        help="Stage the unsigned split product using the manifest version and packaged icon only.")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    try:
        if args.stage_split_development:
            if args.version or args.icon:
                raise DebianPackageError("split development staging uses manifest version and packaged icon")
            stage=stage_split_debian_product(args.package_dir,args.output_root)
            print(f"unsigned_development_stage={stage}")
            return 0
        if not args.version or not args.icon:
            raise DebianPackageError("legacy Debian packaging requires --version and --icon")
        deb, sidecar = build_deb(
            args.package_dir,
            args.output_root,
            args.version,
            args.icon,
        )
        print(f"{deb} sha256={sha256_file(deb)} sidecar={sidecar}")
    except (OSError, subprocess.CalledProcessError, DebianPackageError) as error:
        print(f"Debian package build failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
