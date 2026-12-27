#!/usr/bin/env python3
"""Assemble, self-sign, and package a macOS community-release app and DMG."""

from __future__ import annotations

import argparse
from datetime import UTC, datetime
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import plistlib
import re
import shutil
import stat
import subprocess
import sys
import tempfile
from typing import Any

from release_policy import (
    MACOS_SELF_SIGNED_LEGACY_MODE,
    MACOS_SELF_SIGNED_RELEASE_MODE,
)


APP_NAME = "LawKB.app"
BUNDLE_IDENTIFIER = "io.github.randyou.lawkb"
MINIMUM_SYSTEM_VERSION = "11.0"
EXPECTED_BINARIES = ("lawkb-cli", "lawkb-worker", "lawkb-desktop")
ONNX_RUNTIME_NAME = "libonnxruntime.dylib"
HEX40 = re.compile(r"^[0-9a-f]{40}$")
HEX64 = re.compile(r"^[0-9a-f]{64}$")
SEMVER = re.compile(r"^([0-9]+\.[0-9]+\.[0-9]+)(?:[+-].*)?$")


class AppDmgError(RuntimeError):
    pass


def fail(message: str) -> None:
    raise AppDmgError(message)


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def regular_file(path: Path, label: str) -> Path:
    if path.is_symlink():
        fail(f"{label} must not be a symlink: {path}")
    if not path.is_file():
        fail(f"{label} is missing or not a regular file: {path}")
    return path


def ensure_no_symlinks(root: Path, label: str) -> None:
    for entry in root.rglob("*"):
        if entry.is_symlink():
            fail(f"{label} must not contain symlinks: {entry}")


def copy_regular(
    source: Path,
    destination: Path,
    label: str,
    *,
    executable: bool = False,
) -> None:
    regular_file(source, label)
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, destination)
    if executable and os.name != "nt":
        destination.chmod(destination.stat().st_mode | stat.S_IXUSR)


def copy_tree_regular(source: Path, destination: Path, label: str) -> None:
    if source.is_symlink() or not source.is_dir():
        fail(f"{label} is missing, not a directory, or is a symlink: {source}")
    ensure_no_symlinks(source, label)
    for item in sorted(source.rglob("*")):
        if not item.is_file():
            continue
        relative = item.relative_to(source)
        target = destination / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(item, target)


def contained_directory(root: Path, relative: PurePosixPath, label: str) -> Path:
    if relative.is_absolute() or ".." in relative.parts or "." in relative.parts:
        fail(f"{label} has an unsafe path: {relative}")
    target = root.joinpath(*relative.parts)
    try:
        target.resolve(strict=False).relative_to(root.resolve())
    except ValueError:
        fail(f"{label} escapes its root: {relative}")
    return target


def remove_existing_directory(path: Path, parent: Path) -> None:
    try:
        resolved = path.resolve(strict=False)
        resolved.relative_to(parent.resolve())
    except ValueError:
        fail(f"refusing to remove directory outside output root: {path}")
    if resolved == parent.resolve():
        fail("refusing to remove output root")
    if path.exists():
        shutil.rmtree(path)


def tree_sha256(root: Path) -> str:
    ensure_no_symlinks(root, "application bundle")
    digest = hashlib.sha256()
    files = sorted(item for item in root.rglob("*") if item.is_file())
    for item in files:
        relative = item.relative_to(root).as_posix().encode("utf-8")
        digest.update(len(relative).to_bytes(8, "big"))
        digest.update(relative)
        digest.update(item.stat().st_size.to_bytes(8, "big"))
        with item.open("rb") as stream:
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(chunk)
    return digest.hexdigest()


def numeric_bundle_version(version: str) -> str:
    match = SEMVER.fullmatch(version)
    if match is None:
        fail(f"version is not compatible with a macOS bundle version: {version}")
    return match.group(1)


def load_package(package_dir: Path) -> dict[str, Any]:
    if not package_dir.is_dir() or package_dir.is_symlink():
        fail(f"portable package directory is missing or unsafe: {package_dir}")
    manifest_path = regular_file(
        package_dir / "release-manifest.json",
        "portable release manifest",
    )
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
        fail(f"portable release manifest is invalid JSON: {error}")
    if not isinstance(manifest, dict) or not isinstance(manifest.get("package"), dict):
        fail("portable release manifest must contain a package object")
    package = manifest["package"]
    if package.get("platform") not in {"macos-arm64", "macos-x86_64"}:
        fail("app/DMG packaging requires a macOS portable package")
    if package.get("architecture") not in {"arm64", "x86_64"}:
        fail("macOS portable package has an unsupported architecture")
    if package.get("signature_status") not in {
        MACOS_SELF_SIGNED_RELEASE_MODE,
        MACOS_SELF_SIGNED_LEGACY_MODE,
    }:
        fail("app/DMG packaging requires a self-signed macOS portable package")
    if package.get("signed") is not True or package.get("notarized") is not False:
        fail("portable package has an unsupported macOS signing/notarization state")
    for field in (
        "version",
        "signature_subject",
        "signature_identity_hash",
        "signature_certificate_sha256",
    ):
        if not isinstance(package.get(field), str) or not package[field].strip():
            fail(f"portable package is missing {field}")
    numeric_bundle_version(package["version"])
    identity = package["signature_identity_hash"].lower()
    if not (HEX40.fullmatch(identity) or HEX64.fullmatch(identity)):
        fail("portable package identity hash is invalid")
    return manifest


def write_info_plist(app: Path, version: str) -> dict[str, Any]:
    numeric_version = numeric_bundle_version(version)
    info = {
        "CFBundleDevelopmentRegion": "zh_CN",
        "CFBundleDisplayName": "LawKB",
        "CFBundleExecutable": "lawkb-desktop",
        "CFBundleIdentifier": BUNDLE_IDENTIFIER,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": "LawKB",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": numeric_version,
        "CFBundleSupportedPlatforms": ["MacOSX"],
        "CFBundleVersion": numeric_version,
        "LawKBPackageVersion": version,
        "LSApplicationCategoryType": "public.app-category.education",
        "LSMinimumSystemVersion": MINIMUM_SYSTEM_VERSION,
        "NSHighResolutionCapable": True,
    }
    contents = app / "Contents"
    (contents / "Info.plist").write_bytes(
        plistlib.dumps(info, fmt=plistlib.FMT_XML, sort_keys=True)
    )
    (contents / "PkgInfo").write_bytes(b"APPL????")
    return info


def create_app_bundle(package_dir: Path, container: Path) -> dict[str, Any]:
    manifest = load_package(package_dir)
    package = manifest["package"]
    version = package["version"]
    arch = package["architecture"]
    app = container / APP_NAME
    contents = app / "Contents"
    macos = contents / "MacOS"
    resources = contents / "Resources"
    macos.mkdir(parents=True)
    resources.mkdir(parents=True)

    for name in EXPECTED_BINARIES:
        copy_regular(
            package_dir / "bin" / name,
            macos / name,
            f"packaged macOS binary {name}",
            executable=True,
        )

    onnx_source = package_dir / "bin" / ONNX_RUNTIME_NAME
    if onnx_source.exists():
        copy_regular(
            onnx_source,
            macos / ONNX_RUNTIME_NAME,
            "ONNX Runtime dylib",
            executable=True,
        )

    copy_regular(
        package_dir / "config" / "evidence-policy.json",
        resources / "config" / "evidence-policy.json",
        "evidence policy resource",
    )
    embedding_source = package_dir / "models" / "embedding"
    if embedding_source.exists():
        copy_tree_regular(
            embedding_source,
            resources / "models" / "embedding",
            "embedding pack",
        )

    for name in ("LICENSE", "THIRD_PARTY_NOTICES.md", "README.md"):
        copy_regular(package_dir / name, resources / name, name)
    certificate_source = regular_file(
        package_dir / "trust" / "lawkb-self-signed.cer",
        "self-signed public certificate",
    )
    copy_regular(
        certificate_source,
        resources / "trust" / "lawkb-self-signed.cer",
        "self-signed public certificate",
    )

    info = write_info_plist(app, version)
    ensure_no_symlinks(app, "application bundle")
    return {
        "app": app,
        "package": package,
        "manifest": manifest,
        "info": info,
        "embedding_included": embedding_source.exists(),
        "onnx_included": onnx_source.exists(),
    }


def create_split_app_bundle(package_dir: Path, container: Path) -> dict[str, Any]:
    """Stage an unsigned, isolated split desktop app for local development only.

    The existing signed bundle/DMG path is intentionally separate; this function
    cannot generate release signing evidence or claim notarization.
    """
    from verify_release_package import VerificationError, verify_package
    try:
        verify_package(package_dir, mode="development")
    except VerificationError as error:
        fail(f"invalid split desktop package: {error}")
    manifest = json.loads((package_dir/"release-manifest.json").read_text(encoding="utf8"))
    package = manifest["package"]
    if package.get("product") != "desktop" or package.get("platform") not in {"macos-arm64","macos-x86_64"}:
        fail("split app staging requires a macOS desktop product")
    app = container / "LawKB Desktop.app"
    macos = app/"Contents"/"MacOS"
    resources = app/"Contents"/"Resources"
    if app.exists():
        fail("split app already exists; use a fresh container")
    macos.mkdir(parents=True)
    resources.mkdir(parents=True)
    for name in ("lawkb-desktop","lawkb-worker",ONNX_RUNTIME_NAME):
        copy_regular(package_dir/"bin"/name,macos/name,name,executable=True)
    copy_regular(package_dir/"bin"/"lawkb-product.json",macos/"lawkb-product.json","product identity")
    copy_regular(package_dir/"assets"/"lawkb.icns",resources/"LawKB.icns","application icon")
    copy_tree_regular(package_dir/"models"/"embedding",resources/"models"/"embedding","embedding pack")
    copy_regular(package_dir/"config"/"evidence-policy.json",resources/"config"/"evidence-policy.json","evidence policy")
    for name in ("LICENSE","THIRD_PARTY_NOTICES.md","README.md","release-manifest.json"):
        copy_regular(package_dir/name,resources/name,name)
    info=write_info_plist(app,package["version"])
    info.update(CFBundleIdentifier=BUNDLE_IDENTIFIER+".desktop",
                CFBundleDisplayName="LawKB Desktop",CFBundleName="LawKB Desktop",
                CFBundleIconFile="LawKB.icns", LawKBProduct="desktop")
    (app/"Contents"/"Info.plist").write_bytes(plistlib.dumps(info,fmt=plistlib.FMT_XML,sort_keys=True))
    ensure_no_symlinks(app,"split desktop app")
    return {"app":app,"info":info,"package":package,"signed":False,"notarized":False}


def run_tool(command: str, arguments: list[str], label: str) -> str:
    executable = command if Path(command).is_file() else shutil.which(command)
    if executable is None:
        fail(f"{label} command was not found: {command}")
    completed = subprocess.run(
        [executable, *arguments],
        check=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if completed.returncode != 0:
        fail(f"{label} failed with exit code {completed.returncode}")
    return completed.stdout


def parse_codesign_details(output: str) -> dict[str, str]:
    fields: dict[str, str] = {}
    for line in output.splitlines():
        if "=" not in line:
            continue
        key, value = line.split("=", 1)
        key = key.strip()
        value = value.strip()
        if key in {"Identifier", "CDHash", "Authority", "TeamIdentifier", "Timestamp"}:
            fields.setdefault(key, value)
    cdhash = fields.get("CDHash", "").lower()
    identifier = fields.get("Identifier", "")
    authority = fields.get("Authority", "")
    if not (HEX40.fullmatch(cdhash) or HEX64.fullmatch(cdhash)):
        fail("codesign details do not contain a valid CDHash")
    if not identifier or any(ord(character) < 32 for character in identifier):
        fail("codesign details do not contain a valid identifier")
    if not authority or any(ord(character) < 32 for character in authority):
        fail("codesign details do not contain an authority")
    team_identifier = fields.get("TeamIdentifier", "")
    if not team_identifier or any(ord(character) < 32 for character in team_identifier):
        fail("codesign details do not contain TeamIdentifier")
    timestamp = fields.get("Timestamp", "none").lower()
    if timestamp != "none":
        fail("self-signed bundle unexpectedly contains a trusted timestamp")
    fields["CDHash"] = cdhash
    fields["Timestamp"] = "none"
    return fields


def sign_bundle(
    app: Path,
    identity: str,
    keychain: Path,
    codesign: str,
) -> None:
    macos = app / "Contents" / "MacOS"
    for executable in sorted(macos.iterdir(), key=lambda item: item.name):
        if not executable.is_file() or executable.is_symlink():
            fail(f"unexpected non-regular file in Contents/MacOS: {executable.name}")
        run_tool(
            codesign,
            [
                "--force",
                "--sign",
                identity,
                "--keychain",
                str(keychain),
                "--timestamp=none",
                str(executable),
            ],
            f"codesign signing for {executable.name}",
        )
    run_tool(
        codesign,
        [
            "--force",
            "--sign",
            identity,
            "--keychain",
            str(keychain),
            "--timestamp=none",
            str(app),
        ],
        "codesign bundle signing",
    )


def inspect_signed_bundle(app: Path, codesign: str) -> dict[str, Any]:
    run_tool(
        codesign,
        ["--verify", "--deep", "--strict", "--verbose=4", str(app)],
        "codesign deep verification",
    )
    bundle_details = parse_codesign_details(
        run_tool(codesign, ["-dv", "--verbose=4", str(app)], "codesign bundle details")
    )
    files: list[dict[str, Any]] = []
    macos = app / "Contents" / "MacOS"
    for path in sorted(macos.iterdir(), key=lambda item: item.name):
        if not path.is_file() or path.is_symlink():
            fail(f"unexpected non-regular file in Contents/MacOS: {path.name}")
        name = path.name
        run_tool(
            codesign,
            ["--verify", "--strict", "--verbose=2", str(path)],
            f"codesign verification for {name}",
        )
        details = parse_codesign_details(
            run_tool(
                codesign,
                ["-dv", "--verbose=4", str(path)],
                f"codesign details for {name}",
            )
        )
        files.append(
            {
                "path": path.relative_to(app).as_posix(),
                "size": path.stat().st_size,
                "sha256": sha256_file(path),
                "cdhash": details["CDHash"],
                "identifier": details["Identifier"],
                "authority": details["Authority"],
                "team_identifier": details["TeamIdentifier"],
            }
        )
    return {"bundle_details": bundle_details, "executables": files}


def bundle_file_inventory(app: Path) -> list[dict[str, Any]]:
    files: list[dict[str, Any]] = []
    for path in sorted(item for item in app.rglob("*") if item.is_file()):
        files.append(
            {
                "path": path.relative_to(app).as_posix(),
                "size": path.stat().st_size,
                "sha256": sha256_file(path),
            }
        )
    return files


def write_sha256sums(app: Path, destination: Path) -> None:
    lines = []
    for item in bundle_file_inventory(app):
        lines.append(f"{item['sha256']}  {APP_NAME}/{item['path']}")
    destination.write_text("\n".join(lines) + "\n", encoding="utf-8")


def dmg_readme(version: str) -> str:
    return f"""LawKB {version} macOS self-signed community-release DMG

This image contains a self-signed, non-notarized LawKB.app built for local
acceptance and community review. It is not Developer ID signed and is not
trusted by Gatekeeper or the public Apple trust chain.

Before distributing this application more widely, replace the ephemeral
self-signed certificate with a Developer ID Application certificate, notarize
the archive, and complete clean-Mac startup acceptance.

The receiving machine may verify the bundle with:

  codesign --verify --deep --strict --verbose=4 LawKB.app
  codesign -dv --verbose=4 LawKB.app

Never disable Gatekeeper globally. See LawKB.app/Contents/Resources/README.md
and app-evidence.json in this image for the complete packaging and signing
boundary.
"""


def create_dmg(staging: Path, dmg: Path, version: str, hdiutil: str) -> None:
    if dmg.exists():
        dmg.unlink()
    run_tool(
        hdiutil,
        [
            "create",
            "-volname",
            f"LawKB {version}",
            "-srcfolder",
            str(staging),
            "-ov",
            "-format",
            "UDZO",
            str(dmg),
        ],
        "hdiutil create",
    )
    regular_file(dmg, "created DMG")
    run_tool(hdiutil, ["verify", str(dmg)], "hdiutil verify")


def verify_mounted_dmg(
    dmg: Path,
    expected_tree: str,
    hdiutil: str,
    codesign: str,
) -> None:
    with tempfile.TemporaryDirectory(prefix="lawkb-dmg-mount-") as raw:
        mountpoint = Path(raw) / "mount"
        mountpoint.mkdir()
        attached = False
        try:
            run_tool(
                hdiutil,
                [
                    "attach",
                    "-nobrowse",
                    "-readonly",
                    "-mountpoint",
                    str(mountpoint),
                    str(dmg),
                ],
                "hdiutil attach",
            )
            attached = True
            mounted_app = mountpoint / APP_NAME
            if tree_sha256(mounted_app) != expected_tree:
                fail("mounted DMG application bundle differs from the signed bundle")
            run_tool(
                codesign,
                ["--verify", "--deep", "--strict", "--verbose=2", str(mounted_app)],
                "mounted app codesign verification",
            )
        finally:
            if attached:
                run_tool(hdiutil, ["detach", str(mountpoint), "-quiet"], "hdiutil detach")


def build_app_dmg(
    package_dir: Path,
    output_root: Path,
    identity: str,
    keychain: Path,
    *,
    codesign: str = "/usr/bin/codesign",
    hdiutil: str = "/usr/bin/hdiutil",
) -> dict[str, Any]:
    package_dir = package_dir.resolve()
    output_root = output_root.resolve()
    output_root.mkdir(parents=True, exist_ok=True)
    manifest = load_package(package_dir)
    package = manifest["package"]
    version = package["version"]
    arch = package["architecture"]
    expected_identity = package["signature_identity_hash"].lower()
    if identity.lower() != expected_identity:
        fail("bundle signing identity differs from the portable package identity")
    regular_file(keychain, "temporary signing keychain")

    container = output_root / f"{package_dir.name}-app"
    remove_existing_directory(container, output_root)
    container.mkdir(parents=True)
    created = create_app_bundle(package_dir, container)
    app: Path = created["app"]

    sign_bundle(app, identity, keychain, codesign)
    inspected = inspect_signed_bundle(app, codesign)
    bundle_details = inspected["bundle_details"]
    if bundle_details["Identifier"] != BUNDLE_IDENTIFIER:
        fail("signed bundle identifier does not match Info.plist")

    certificate = regular_file(
        app / "Contents" / "Resources" / "trust" / "lawkb-self-signed.cer",
        "bundle public certificate",
    )
    certificate_sha = sha256_file(certificate)
    if certificate_sha != package["signature_certificate_sha256"]:
        fail("bundle certificate hash differs from portable package evidence")

    inventory = bundle_file_inventory(app)
    tree_hash = tree_sha256(app)
    evidence: dict[str, Any] = {
        "schema_version": 1,
        "mode": MACOS_SELF_SIGNED_RELEASE_MODE,
        "platform": "macos",
        "generated_at": datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "bundle": {
            "name": APP_NAME,
            "identifier": bundle_details["Identifier"],
            "executable": created["info"]["CFBundleExecutable"],
            "package_version": version,
            "short_version": created["info"]["CFBundleShortVersionString"],
            "build_version": created["info"]["CFBundleVersion"],
            "architecture": arch,
            "minimum_system_version": MINIMUM_SYSTEM_VERSION,
            "tree_sha256": tree_hash,
            "files": inventory,
            "executables": inspected["executables"],
            "embedding_pack_included": created["embedding_included"],
            "onnx_runtime_included": created["onnx_included"],
        },
        "signing": {
            "subject": package["signature_subject"],
            "identity_hash": identity.lower(),
            "authority": bundle_details["Authority"],
            "team_identifier": bundle_details["TeamIdentifier"],
            "certificate_path": "Contents/Resources/trust/lawkb-self-signed.cer",
            "certificate_sha256": certificate_sha,
            "timestamped": False,
            "full_chain_trusted": False,
            "notarized": False,
            "code_signature_verified": True,
            "deep_strict_verified": True,
        },
    }

    with tempfile.TemporaryDirectory(prefix="lawkb-dmg-stage-") as raw:
        staging = Path(raw) / "stage"
        staging.mkdir()
        staged_app = staging / APP_NAME
        shutil.copytree(app, staged_app, symlinks=True)
        if tree_sha256(staged_app) != tree_hash:
            fail("DMG staging copy differs from the signed application bundle")
        (staging / "app-evidence.json").write_text(
            json.dumps(evidence, indent=2, ensure_ascii=False) + "\n",
            encoding="utf-8",
        )
        (staging / "README.txt").write_text(dmg_readme(version), encoding="utf-8")
        write_sha256sums(staged_app, staging / "SHA256SUMS")
        dmg = output_root / f"{package_dir.name}.dmg"
        create_dmg(staging, dmg, version, hdiutil)

    dmg_sha = sha256_file(dmg)
    verify_mounted_dmg(dmg, tree_hash, hdiutil, codesign)
    (output_root / f"{dmg.name}.sha256").write_text(
        f"{dmg_sha}  {dmg.name}\n",
        encoding="utf-8",
    )
    final_evidence = {
        **evidence,
        "dmg": {
            "file": dmg.name,
            "size": dmg.stat().st_size,
            "sha256": dmg_sha,
            "format": "UDZO",
            "hdiutil_verified": True,
            "mounted_bundle_tree_sha256": tree_hash,
            "mounted_codesign_verified": True,
        },
    }
    evidence_path = output_root / f"{package_dir.name}-app-dmg-evidence.json"
    evidence_path.write_text(
        json.dumps(final_evidence, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )
    return {
        "app": app,
        "dmg": dmg,
        "evidence": evidence_path,
        "tree_sha256": tree_hash,
        "dmg_sha256": dmg_sha,
    }


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package-dir", type=Path, required=True)
    parser.add_argument("--output-root", type=Path, required=True)
    parser.add_argument("--identity")
    parser.add_argument("--keychain", type=Path)
    parser.add_argument("--stage-split-development", action="store_true",
                        help="Stage an unsigned split desktop app only; no signing, DMG or release evidence.")
    parser.add_argument("--codesign", default="/usr/bin/codesign")
    parser.add_argument("--hdiutil", default="/usr/bin/hdiutil")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    try:
        if args.stage_split_development:
            if args.identity or args.keychain:
                fail("split development staging must not use signing credentials")
            result=create_split_app_bundle(args.package_dir,args.output_root)
            print(f"unsigned_development_app={result['app']}")
            return 0
        if not args.identity or not args.keychain:
            fail("signing a legacy portable app requires --identity and --keychain")
        if sys.platform != "darwin":
            fail("LawKB.app signing and DMG creation must run on macOS")
        result = build_app_dmg(
            args.package_dir,
            args.output_root,
            args.identity,
            args.keychain,
            codesign=args.codesign,
            hdiutil=args.hdiutil,
        )
    except (AppDmgError, OSError, subprocess.SubprocessError) as error:
        print(f"macOS app/DMG packaging failed: {error}", file=sys.stderr)
        return 1
    print(f"app_bundle={result['app']}")
    print(f"app_tree_sha256={result['tree_sha256']}")
    print(f"dmg={result['dmg']}")
    print(f"dmg_sha256={result['dmg_sha256']}")
    print(f"dmg_evidence={result['evidence']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
