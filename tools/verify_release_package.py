#!/usr/bin/env python3
"""Verify an assembled lawkb portable package on Windows, Linux, or macOS."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
from pathlib import Path, PurePosixPath
import sys
from typing import Any


PLATFORMS = {
    "windows": {
        "binary_suffix": ".exe",
        "onnx_name": "onnxruntime.dll",
    },
    "linux": {
        "binary_suffix": "",
        "onnx_name": "libonnxruntime.so",
    },
    "macos": {
        "binary_suffix": "",
        "onnx_name": "libonnxruntime.dylib",
    },
}
ARCHES = {"x86_64", "arm64"}
FIXED_FILES = {
    "release-manifest.json",
    "README.md",
    "LICENSE",
    "THIRD_PARTY_NOTICES.md",
}
PYTHON_VERIFIER = "verify-package.py"
POWERSHELL_VERIFIER = "verify-package.ps1"
MACOS_SELF_SIGNED_CERTIFICATE = "trust/lawkb-self-signed.cer"
MACOS_SELF_SIGNED_EVIDENCE = "trust/lawkb-self-signed-evidence.json"
MACOS_SELF_SIGNED_RELEASE_MODE = "self-signed-community-release"
MACOS_SELF_SIGNED_LEGACY_MODE = "self-signed-local-acceptance"
MACOS_SELF_SIGNED_MODES = {
    MACOS_SELF_SIGNED_RELEASE_MODE,
    MACOS_SELF_SIGNED_LEGACY_MODE,
}
HEX = set("0123456789abcdef")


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
        fail(f"{label} has an unsafe path component: {value}")
    return value


def contained_path(root: Path, relative: str, label: str) -> Path:
    safe_relative(relative, label)
    candidate = root.joinpath(*PurePosixPath(relative).parts)
    try:
        candidate.resolve(strict=False).relative_to(root.resolve())
    except ValueError:
        fail(f"{label} escapes package root: {relative}")
    return candidate


def regular_file(path: Path, label: str) -> None:
    if path.is_symlink() or not path.is_file():
        fail(f"{label} is missing or not a regular file: {path}")


def nonempty(value: Any) -> bool:
    return isinstance(value, str) and bool(value.strip())


def verify_declared(
    root: Path,
    relative: Any,
    digest: Any,
    size: Any,
    label: str,
    *,
    declared: set[str],
    allowed: set[str],
) -> Path:
    rel = safe_relative(relative, label)
    if (
        not isinstance(digest, str)
        or len(digest) != 64
        or any(character not in "0123456789abcdef" for character in digest)
    ):
        fail(f"{label} sha256 must be 64 lowercase hex characters")
    if not isinstance(size, int) or isinstance(size, bool) or size <= 0:
        fail(f"{label} size must be positive")
    path = contained_path(root, rel, label)
    regular_file(path, label)
    if path.stat().st_size != size:
        fail(f"{label} size mismatch: {rel}")
    if sha256_file(path) != digest:
        fail(f"{label} sha256 mismatch: {rel}")
    declared.add(rel)
    allowed.add(rel)
    return path


def verify_package(
    package_dir: Path,
    *,
    mode: str = "development",
    require_signed: bool = False,
) -> tuple[dict[str, Any], list[str], list[str]]:
    if mode not in {"development", "candidate", "portable", "community", "release"}:
        fail(f"unsupported mode: {mode}")
    if not package_dir.exists() or package_dir.is_symlink() or not package_dir.is_dir():
        fail(f"package directory does not exist or is a symlink: {package_dir}")
    root = package_dir.resolve()
    manifest_path = root / "release-manifest.json"
    regular_file(manifest_path, "release-manifest.json")
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        fail(f"release-manifest.json is not valid JSON: {error}")
    if not isinstance(manifest, dict) or manifest.get("schema_version") != 1:
        fail("release-manifest.json must be an object with schema_version 1")
    if not nonempty(manifest.get("release")):
        fail("manifest release must not be empty")
    package = manifest.get("package")
    if not isinstance(package, dict):
        fail("manifest package must be an object")
    product = package.get("product", "bundle")
    if product not in {"bundle", "cli", "desktop"}:
        fail("manifest package.product must be bundle, cli or desktop")
    split = product != "bundle"
    if mode in {"candidate", "portable"}:
        if not split or package.get("distribution_channel") != f"{mode}-split":
            fail(f"{mode} mode requires a split {mode}")
        commit = package.get("source_commit")
        if not isinstance(commit, str) or not re.fullmatch(r"[0-9a-f]{40}", commit):
            fail(f"{mode} requires a source commit")
        expected_name = f"lawkb-{product}-v{package.get('version')}-{package.get('platform')}"
        if package.get("name") != expected_name or package.get("profile") != "release":
            fail(f"{mode} product, version or release profile mismatch")
    elif package.get("distribution_channel") == "candidate-split":
        fail("internal candidate requires candidate mode")
    elif split and (mode != "development" or package.get("distribution_channel") != "development-split"):
        fail("split products are local development artifacts pending candidate acceptance")
    platform_id = package.get("platform")
    if not isinstance(platform_id, str) or "-" not in platform_id:
        fail("manifest package.platform must be a supported platform id")
    platform_name, arch = platform_id.split("-", 1)
    if platform_name not in PLATFORMS or arch not in ARCHES:
        fail(f"unsupported package platform: {platform_id}")
    if package.get("signed") is not True and package.get("signed") is not False:
        fail("manifest package.signed must be boolean")
    if package.get("notarized") is not True and package.get("notarized") is not False:
        fail("manifest package.notarized must be boolean")
    signed = bool(package["signed"])
    notarized = bool(package["notarized"])
    if require_signed and not signed:
        fail("package is unsigned but --require-signed was requested")
    signature_status = package.get("signature_status")
    if mode in {"community", "release"} and platform_name == "macos":
        if not signed:
            fail(
                "macOS community release requires self-signed codesign "
                "evidence"
            )
        if signature_status not in MACOS_SELF_SIGNED_MODES and signature_status != "signed-hook":
            fail("macOS release has an unsupported signing status")
        if signature_status in MACOS_SELF_SIGNED_MODES and notarized:
            fail("self-signed macOS release must not claim notarization")
    if mode in {"community", "release"} and platform_name == "windows":
        if package.get("release_artifact") != "portable-zip":
            fail("Windows community releases publish the portable ZIP only")
    if mode in {"community", "release"} and platform_name == "linux":
        if package.get("artifact_signing") != "self-signed-openpgp-detached":
            fail(
                "Linux community releases require external self-signed "
                "OpenPGP detached signatures"
            )

    components = manifest.get("components")
    if not isinstance(components, list) or not components:
        fail("manifest must declare components")
    declared: set[str] = set()
    allowed: set[str] = set(FIXED_FILES) | {PYTHON_VERIFIER, POWERSHELL_VERIFIER}
    component_ids: dict[str, dict[str, Any]] = {}
    model_pack_artifacts: list[str] = []
    runtime_artifacts: list[str] = []

    for index, component in enumerate(components):
        label = f"components[{index}]"
        if not isinstance(component, dict):
            fail(f"{label} must be an object")
        component_id = component.get("id")
        if not nonempty(component_id):
            fail(f"{label}.id must not be empty")
        if component_id in component_ids:
            fail(f"duplicate component id: {component_id}")
        component_ids[component_id] = component
        if not nonempty(component.get("license")) or component["license"] == "UNRESOLVED":
            fail(f"component {component_id} has no resolved license")
        if component.get("required") is True and component.get("builtin") is not True:
            if component.get("artifact") is None:
                fail(f"required component {component_id} has no packaged artifact")
        component_platforms = component.get("platforms")
        if not isinstance(component_platforms, list) or not component_platforms:
            fail(f"component {component_id} must declare platforms")
        for listed_platform in component_platforms:
            if listed_platform not in {"*", platform_id}:
                fail(f"component {component_id} references unknown platform {listed_platform}")
        artifact = component.get("artifact")
        if artifact is not None:
            verify_declared(
                root,
                artifact,
                component.get("sha256"),
                component.get("size"),
                f"component {component_id}",
                declared=declared,
                allowed=allowed,
            )
            if component.get("kind") == "model-pack":
                model_pack_artifacts.append(str(artifact))
            if component.get("kind") == "runtime":
                runtime_artifacts.append(str(artifact))
        files = component.get("files", [])
        if not isinstance(files, list):
            fail(f"component {component_id}.files must be a list")
        for file_index, item in enumerate(files):
            if not isinstance(item, dict):
                fail(f"component {component_id}.files[{file_index}] must be an object")
            verify_declared(
                root,
                item.get("path"),
                item.get("sha256"),
                item.get("size"),
                f"component {component_id} file",
                declared=declared,
                allowed=allowed,
            )

    suffix = PLATFORMS[platform_name]["binary_suffix"]
    expected_binaries = {
        "lawkb-cli": f"bin/lawkb-cli{suffix}",
        "lawkb-worker": f"bin/lawkb-worker{suffix}",
        "lawkb-desktop": f"bin/lawkb-desktop{suffix}",
    }
    if split:
        unexpected = f"lawkb-{'desktop' if product == 'cli' else 'cli'}"
        if unexpected in component_ids:
            fail(f"split product must not contain {unexpected}")
        if (root / expected_binaries[unexpected]).exists():
            fail(f"split product contains other product executable: {unexpected}")
        del expected_binaries[unexpected]
        identity = component_ids.get("split-product-identity", {})
        relative = "bin/lawkb-product.json"
        if identity.get("artifact") != relative or identity.get("kind") != "configuration" or identity.get("required") is not True:
            fail("split product must declare a required identity marker")
        try:
            marker = json.loads((root / relative).read_text(encoding="utf8"))
        except (OSError, UnicodeError, json.JSONDecodeError) as error:
            fail(f"split product identity marker is invalid: {error}")
        if marker != {"schema_version":1,"product":product,"version":package.get("version"),"platform":platform_id}:
            fail("split product identity marker does not match manifest")
        onnx = component_ids.get("onnxruntime-cpu", {})
        embedding = component_ids.get("semantic-embedding-pack", {})
        if (onnx.get("artifact") != f"bin/{PLATFORMS[platform_name]['onnx_name']}"
            or embedding.get("artifact") != "models/embedding/embedding-pack.json"
            or onnx.get("required") is not True or embedding.get("required") is not True):
            fail("split product must contain its own required embedding pack and ONNX Runtime")
        if product == "cli" and any(key in component_ids for key in ("embedded-generation-model","embedded-llama-runtime")):
            fail("CLI split product includes desktop-only embedded generation")
        if product == "desktop" and platform_name in {"macos","linux"}:
            icon = component_ids.get("desktop-brand", {})
            expected_icon = "assets/lawkb.icns" if platform_name == "macos" else "assets/lawkb.svg"
            if icon.get("required") is not True or icon.get("artifact") != expected_icon:
                fail("split desktop requires its declared platform brand asset")
        elif "desktop-brand" in component_ids:
            fail("unexpected desktop brand component for this product/platform")
    elif "split-product-identity" in component_ids or (root / "bin/lawkb-product.json").exists():
        fail("legacy bundle must not contain a split product identity marker")
    for component_id, expected in expected_binaries.items():
        component = component_ids.get(component_id)
        if component is None:
            fail(f"required component is missing: {component_id}")
        if component.get("artifact") != expected:
            fail(f"component {component_id} must point to {expected}")
        if component.get("kind") != "binary" or component.get("required") is not True:
            fail(f"component {component_id} must be a required binary")
    evidence_policy = component_ids.get("evidence-policy")
    if evidence_policy is None:
        fail("required app configuration component is missing: evidence-policy")
    if evidence_policy.get("kind") != "configuration":
        fail("component evidence-policy must have kind configuration")
    if evidence_policy.get("required") is not True:
        fail("component evidence-policy must be required")
    if evidence_policy.get("artifact") != "config/evidence-policy.json":
        fail(
            "component evidence-policy must point to "
            "config/evidence-policy.json"
        )
    if signature_status in MACOS_SELF_SIGNED_MODES:
        if platform_name != "macos" or not signed or notarized:
            fail(
                "self-signed community evidence is valid only for a "
                "signed, non-notarized macOS package"
            )
        if mode in {"community", "release"} and signature_status == MACOS_SELF_SIGNED_LEGACY_MODE:
            fail(
                "published community releases must use the "
                "self-signed-community-release status"
            )
        if (
            package.get("signature_timestamped") is not False
            or package.get("signature_full_chain_trusted") is not False
            or package.get("code_signature_verified") is not True
        ):
            fail("macOS self-signed package trust and verification flags are invalid")
        for field in (
            "signature_subject",
            "signature_identity_hash",
            "signature_certificate_sha256",
        ):
            if not nonempty(package.get(field)):
                fail(f"macOS self-signed package {field} must not be empty")
        certificate = contained_path(
            root,
            MACOS_SELF_SIGNED_CERTIFICATE,
            "macOS self-signed certificate",
        )
        evidence_path = contained_path(
            root,
            MACOS_SELF_SIGNED_EVIDENCE,
            "macOS self-signed evidence",
        )
        regular_file(certificate, "macOS self-signed certificate")
        regular_file(evidence_path, "macOS self-signed evidence")
        if sha256_file(certificate) != package.get("signature_certificate_sha256"):
            fail("macOS self-signed certificate SHA-256 does not match manifest")
        for component_id in (
            "macos-self-signed-certificate",
            "macos-self-signed-signing-evidence",
        ):
            item = component_ids.get(component_id)
            if item is None or item.get("required") is not True:
                fail(f"required macOS signing component is missing: {component_id}")
        if (
            component_ids["macos-self-signed-certificate"].get("artifact")
            != MACOS_SELF_SIGNED_CERTIFICATE
        ):
            fail("macos-self-signed-certificate points to the wrong artifact")
        if (
            component_ids["macos-self-signed-signing-evidence"].get("artifact")
            != MACOS_SELF_SIGNED_EVIDENCE
        ):
            fail("macos-self-signed-signing-evidence points to the wrong artifact")
        try:
            evidence = json.loads(evidence_path.read_text(encoding="utf-8"))
        except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
            fail(f"macOS self-signed evidence is invalid JSON: {error}")
        if not isinstance(evidence, dict):
            fail("macOS self-signed evidence must be an object")
        if (
            evidence.get("schema_version") != 1
            or evidence.get("mode") != signature_status
            or evidence.get("platform") != "macos"
        ):
            fail("macOS self-signed evidence identity is invalid")
        if evidence.get("certificate_sha256") != package.get(
            "signature_certificate_sha256"
        ):
            fail("macOS self-signed evidence certificate hash does not match manifest")
        if evidence.get("identity_hash") != package.get("signature_identity_hash"):
            fail("macOS self-signed evidence identity hash does not match manifest")
        if evidence.get("subject") != package.get("signature_subject"):
            fail("macOS self-signed evidence subject does not match manifest")
        for field in (
            "timestamped",
            "full_chain_trusted",
            "notarized",
            "code_signature_verified",
        ):
            if not isinstance(evidence.get(field), bool):
                fail(f"macOS self-signed evidence {field} must be boolean")
        if (
            evidence["timestamped"]
            or evidence["full_chain_trusted"]
            or evidence["notarized"]
            or not evidence["code_signature_verified"]
        ):
            fail("macOS self-signed evidence makes an unsupported trust claim")
        evidence_files = evidence.get("files")
        if not isinstance(evidence_files, list) or len(evidence_files) != 3:
            fail("macOS self-signed evidence must describe three binaries")
        expected_evidence_paths = set(expected_binaries.values())
        actual_evidence_paths: set[str] = set()
        for index, item in enumerate(evidence_files):
            if not isinstance(item, dict):
                fail(f"macOS self-signed evidence files[{index}] must be an object")
            relative = safe_relative(
                item.get("path"),
                f"macOS self-signed evidence files[{index}]",
            )
            if (
                relative not in expected_evidence_paths
                or relative in actual_evidence_paths
            ):
                fail(f"unexpected macOS signed binary path: {relative}")
            actual_evidence_paths.add(relative)
            binary = contained_path(root, relative, "macOS signed binary")
            if item.get("sha256") != sha256_file(binary):
                fail(f"macOS signed binary hash mismatch: {relative}")
            if item.get("size") != binary.stat().st_size:
                fail(f"macOS signed binary size mismatch: {relative}")
            cdhash = item.get("cdhash")
            if (
                not isinstance(cdhash, str)
                or len(cdhash) not in {40, 64}
                or any(character not in HEX for character in cdhash)
            ):
                fail(f"invalid macOS cdhash: {relative}")
            if not nonempty(item.get("identifier")):
                fail(f"missing macOS codesign identifier: {relative}")
        if actual_evidence_paths != expected_evidence_paths:
            fail("macOS signed evidence does not cover all required binaries")

    for document in FIXED_FILES:
        path = contained_path(root, document, document)
        regular_file(path, document)
        allowed.add(document)
    packaged_verifiers = [
        name
        for name in (PYTHON_VERIFIER, POWERSHELL_VERIFIER)
        if (root / name).is_file() and not (root / name).is_symlink()
    ]
    if not packaged_verifiers:
        fail(
            "package must contain verify-package.py or verify-package.ps1"
        )

    for pack_manifest_relative in model_pack_artifacts:
        if PurePosixPath(pack_manifest_relative).name != "embedding-pack.json":
            continue
        pack_parent = PurePosixPath(pack_manifest_relative).parent
        pack_manifest_path = contained_path(root, pack_manifest_relative, "embedding-pack.json")
        try:
            pack_manifest = json.loads(pack_manifest_path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as error:
            fail(f"embedding-pack.json is invalid: {error}")
        if pack_manifest.get("format_version") != 1:
            fail("embedding pack format_version must be 1")
        if not nonempty(pack_manifest.get("license")):
            fail("embedding pack license must not be empty")
        pack_files = pack_manifest.get("files")
        if not isinstance(pack_files, list) or not pack_files:
            fail("embedding pack must declare files")
        for item in pack_files:
            if not isinstance(item, dict):
                fail("embedding pack file entry must be an object")
            relative = safe_relative(item.get("path"), "embedding pack file")
            package_relative = str(pack_parent / PurePosixPath(relative))
            if package_relative not in declared:
                fail(
                    "embedding pack file is not declared by release-manifest.json: "
                    f"{package_relative}"
                )
            path = contained_path(root, package_relative, "embedding pack file")
            if path.stat().st_size != item.get("size"):
                fail(f"embedding pack size mismatch: {package_relative}")
            if sha256_file(path) != str(item.get("sha256", "")).lower():
                fail(f"embedding pack sha256 mismatch: {package_relative}")

    package_files: set[str] = set()
    for directory, dirnames, filenames in os.walk(root, followlinks=False):
        directory_path = Path(directory)
        for name in list(dirnames):
            child = directory_path / name
            if child.is_symlink():
                fail(f"package must not contain symlinked directories: {child}")
        for name in filenames:
            child = directory_path / name
            if child.is_symlink():
                fail(f"package must not contain symlinks: {child}")
            relative = child.relative_to(root).as_posix()
            package_files.add(relative)
            if relative not in allowed:
                fail(f"undeclared file in package: {relative}")

    onnx_name = PLATFORMS[platform_name]["onnx_name"]
    model_pack_present = any(
        component.get("kind") == "model-pack" for component in components
    )
    for relative in package_files:
        name = PurePosixPath(relative).name
        if relative.startswith("models/") and not model_pack_present:
            fail(f"model file present without model-pack component: {relative}")
        if name == onnx_name and "onnxruntime-cpu" not in component_ids:
            fail(f"{onnx_name} present without onnxruntime-cpu component")
        lower = name.lower()
        if platform_name == "windows":
            llama_runtime = lower.endswith(".dll") and (
                lower.startswith("ggml") or "llama" in lower
            )
        elif platform_name == "linux":
            llama_runtime = ".so" in lower and (
                "ggml" in lower or "llama" in lower
            )
        else:
            llama_runtime = lower.endswith(".dylib") and (
                "ggml" in lower or "llama" in lower
            )
        if llama_runtime and "embedded-llama-runtime" not in component_ids:
            fail(f"native llama runtime present without embedded-llama-runtime: {relative}")

    errors: list[str] = []
    warnings: list[str] = []
    platforms = manifest.get("platforms")
    if not isinstance(platforms, list) or not platforms:
        fail("manifest platforms must be non-empty")
    if not any(item.get("id") == platform_id for item in platforms if isinstance(item, dict)):
        fail("manifest platforms must include the package platform")
    for item in platforms:
        if not isinstance(item, dict):
            fail("manifest platform entry must be an object")
        if item.get("status") == "pending":
            message = f"platform {item.get('id')} is pending verification"
            if mode == "release":
                errors.append(message)
            else:
                warnings.append(message)
        elif item.get("status") != "verified":
            fail("platform status must be verified or pending")

    unresolved = manifest.get("unresolved_release_inputs", [])
    if not isinstance(unresolved, list):
        fail("unresolved_release_inputs must be a list")
    seen_unresolved: set[str] = set()
    for item in unresolved:
        if not isinstance(item, dict) or not nonempty(item.get("id")):
            fail("unresolved release input must have an id")
        item_id = item["id"]
        if item_id in seen_unresolved:
            fail(f"duplicate unresolved input id: {item_id}")
        seen_unresolved.add(item_id)
        status = item.get("status")
        if status not in {"pending", "not-frozen", "excluded", "resolved"}:
            fail(f"unresolved input {item_id} has unsupported status")
        if not isinstance(item.get("blocking_release"), bool):
            fail(f"unresolved input {item_id} blocking_release must be boolean")
        if status != "resolved":
            message = f"unresolved input {item_id}: {status}"
            if mode == "release" and item["blocking_release"]:
                errors.append(message)
            else:
                warnings.append(message)

    if mode == "portable":
        if (
            package.get("distribution_policy") != "unsigned-portable-v1"
            or signed or notarized or signature_status != "unsigned"
            or package.get("artifact_signing") != "none"
            or not re.fullmatch(r"[0-9a-f]{64}", str(package.get("candidate_sha256", "")))
        ):
            fail("portable policy or candidate provenance mismatch")
        required = {
            f"{platform_name}-code-signing", "offline-release-acceptance",
            "production-embedding-model-pack", "split-product-candidate-acceptance",
        }
        if not required.issubset(seen_unresolved) or any(
            item["blocking_release"] or item["status"] not in {"resolved", "excluded"}
            or not nonempty(item.get("reason"))
            or (item["id"] in required and item["status"] != "resolved")
            for item in unresolved
        ):
            fail("portable distribution requires explicit release decisions")
        inventory = manifest.get("portable_sha256")
        if not isinstance(inventory, dict) or set(inventory) != package_files - {"release-manifest.json"}:
            fail("portable file inventory mismatch")
        for name, expected in inventory.items():
            if sha256_file(root / name) != expected:
                fail(f"portable digest mismatch: {name}")

    if mode == "candidate" and not any(
        item["id"] == "split-product-candidate-acceptance"
        and item["status"] == "pending" and item["blocking_release"]
        for item in unresolved
    ):
        fail("candidate requires a pending release gate")
    if errors:
        fail("; ".join(sorted(set(errors))))
    summary = {
        "platform": platform_id,
        "components": len(components),
        "files": len(package_files),
        "declared_artifacts": len(declared),
        "signed": signed,
        "notarized": notarized,
        "runtime_declared": len(runtime_artifacts),
    }
    return summary, sorted(set(errors)), sorted(set(warnings))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package_dir", type=Path)
    parser.add_argument(
        "--mode",
        choices=("development", "candidate", "portable", "community", "release"),
        default="development",
    )
    parser.add_argument("--require-signed", action="store_true")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    try:
        summary, errors, warnings = verify_package(
            args.package_dir,
            mode=args.mode,
            require_signed=args.require_signed,
        )
    except VerificationError as error:
        if args.json:
            print(
                json.dumps(
                    {"ok": False, "errors": [str(error)], "warnings": []},
                    ensure_ascii=False,
                )
            )
        else:
            print(f"package verification failed: {error}", file=sys.stderr)
        return 1
    if args.json:
        print(
            json.dumps(
                {
                    "ok": True,
                    "summary": summary,
                    "errors": errors,
                    "warnings": warnings,
                },
                indent=2,
                ensure_ascii=False,
            )
        )
    else:
        for warning in warnings:
            print(f"warning: {warning}")
        print(
            "verified package: "
            f"{summary['components']} component(s), "
            f"{summary['files']} file(s), "
            f"{summary['declared_artifacts']} declared artifact(s), "
            f"platform={summary['platform']}, "
            f"signed={str(summary['signed']).lower()}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
