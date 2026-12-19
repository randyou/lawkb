#!/usr/bin/env python3
"""Validate release inputs and report unfinished offline/distribution gates."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import sys
from typing import Any


SCHEMA_VERSION = 1
PLATFORM_STATUSES = {"verified", "pending"}
COMPONENT_STATUSES = {
    "verified",
    "source-verified",
    "pending",
    "not-frozen",
    "excluded",
}
COMPONENT_KINDS = {
    "binary",
    "builtin-model",
    "configuration",
    "model-pack",
    "tokenizer",
    "parser-model",
    "runtime",
}
UNRESOLVED_STATUSES = {"pending", "not-frozen", "excluded", "resolved"}
HEX = set("0123456789abcdef")


def _nonempty_string(value: Any) -> bool:
    return isinstance(value, str) and bool(value.strip())


def _valid_sha256(value: Any) -> bool:
    return (
        isinstance(value, str)
        and len(value) == 64
        and set(value) <= HEX
    )


def _safe_relative_path(value: str) -> bool:
    path = PurePosixPath(value)
    return (
        not path.is_absolute()
        and "\\" not in value
        and ".." not in path.parts
        and bool(path.parts)
    )


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def validate_manifest(
    manifest: dict[str, Any],
    *,
    root: Path | None = None,
    mode: str = "development",
) -> tuple[list[str], list[str]]:
    """Return (errors, warnings).

    Development mode allows explicitly unresolved optional inputs so the
    repository can audit its current state. Release mode requires every
    blocking input and every required component to be verified.
    """

    if mode not in {"development", "release"}:
        raise ValueError(f"unsupported mode: {mode}")

    errors: list[str] = []
    warnings: list[str] = []

    def error(message: str) -> None:
        errors.append(message)

    def warning(message: str) -> None:
        warnings.append(message)

    if manifest.get("schema_version") != SCHEMA_VERSION:
        error("schema_version must be 1")
    if not _nonempty_string(manifest.get("release")):
        error("release must be a non-empty string")

    platforms = manifest.get("platforms")
    platform_ids: set[str] = set()
    if not isinstance(platforms, list) or not platforms:
        error("platforms must be a non-empty list")
        platforms = []
    for index, platform in enumerate(platforms):
        prefix = f"platforms[{index}]"
        if not isinstance(platform, dict):
            error(f"{prefix} must be an object")
            continue
        platform_id = platform.get("id")
        if not _nonempty_string(platform_id):
            error(f"{prefix}.id must be non-empty")
        elif platform_id in platform_ids:
            error(f"{prefix}.id duplicates {platform_id}")
        else:
            platform_ids.add(platform_id)
        status = platform.get("status")
        if status not in PLATFORM_STATUSES:
            error(f"{prefix}.status must be verified or pending")
        if status == "verified" and not _nonempty_string(platform.get("evidence")):
            error(f"{prefix}.evidence is required for verified platforms")
        if status == "pending":
            message = f"platform {platform_id} is pending verification"
            if mode == "release":
                error(message)
            else:
                warning(message)

    components = manifest.get("components")
    component_ids: set[str] = set()
    if not isinstance(components, list) or not components:
        error("components must be a non-empty list")
        components = []
    for index, component in enumerate(components):
        prefix = f"components[{index}]"
        if not isinstance(component, dict):
            error(f"{prefix} must be an object")
            continue
        component_id = component.get("id")
        if not _nonempty_string(component_id):
            error(f"{prefix}.id must be non-empty")
        elif component_id in component_ids:
            error(f"{prefix}.id duplicates {component_id}")
        else:
            component_ids.add(component_id)

        kind = component.get("kind")
        status = component.get("status")
        required = component.get("required")
        builtin = component.get("builtin")
        if kind not in COMPONENT_KINDS:
            error(f"{prefix}.kind is not supported")
        if status not in COMPONENT_STATUSES:
            error(f"{prefix}.status is not supported")
        if not isinstance(required, bool):
            error(f"{prefix}.required must be boolean")
        if not isinstance(builtin, bool):
            error(f"{prefix}.builtin must be boolean")

        component_platforms = component.get("platforms")
        if not isinstance(component_platforms, list) or not component_platforms:
            error(f"{prefix}.platforms must be a non-empty list")
        else:
            for platform in component_platforms:
                if platform != "*" and platform not in platform_ids:
                    error(f"{prefix} references unknown platform {platform}")

        license_name = component.get("license")
        if not _nonempty_string(license_name):
            error(f"{prefix}.license must be non-empty")
        elif license_name.upper() == "UNRESOLVED":
            message = f"component {component_id} has unresolved license"
            if mode == "release":
                error(message)
            else:
                warning(message)

        if required and status in {"pending", "not-frozen", "excluded"}:
            message = f"required component {component_id} has status {status}"
            if mode == "release":
                error(message)
            else:
                warning(message)
        if status == "source-verified" and mode == "release":
            error(f"component {component_id} is source-verified, not packaged/verified")

        artifact = component.get("artifact")
        sha256 = component.get("sha256")
        size = component.get("size")
        if artifact is not None:
            if not _nonempty_string(artifact) or not _safe_relative_path(artifact):
                error(f"{prefix}.artifact must be a safe relative POSIX path")
                continue
            if not _valid_sha256(sha256):
                error(f"{prefix}.sha256 must be 64 lowercase hex characters")
            if not isinstance(size, int) or size <= 0:
                error(f"{prefix}.size must be a positive integer")
            if root is not None:
                candidate = root / Path(*PurePosixPath(artifact).parts)
                try:
                    candidate.resolve().relative_to(root.resolve())
                except ValueError:
                    error(f"{prefix}.artifact escapes the release root")
                    continue
                if candidate.is_symlink():
                    error(f"{prefix}.artifact must not be a symlink")
                elif not candidate.is_file():
                    error(f"{prefix}.artifact is missing: {artifact}")
                else:
                    if size != candidate.stat().st_size:
                        error(f"{prefix}.size does not match {artifact}")
                    if sha256 != _sha256(candidate):
                        error(f"{prefix}.sha256 does not match {artifact}")
        elif status == "verified" and not builtin:
            message = f"verified component {component_id} has no packaged artifact"
            if mode == "release":
                error(message)
            else:
                warning(message)

    unresolved = manifest.get("unresolved_release_inputs", [])
    unresolved_ids: set[str] = set()
    if not isinstance(unresolved, list):
        error("unresolved_release_inputs must be a list")
        unresolved = []
    for index, item in enumerate(unresolved):
        prefix = f"unresolved_release_inputs[{index}]"
        if not isinstance(item, dict):
            error(f"{prefix} must be an object")
            continue
        item_id = item.get("id")
        if not _nonempty_string(item_id):
            error(f"{prefix}.id must be non-empty")
        elif item_id in unresolved_ids:
            error(f"{prefix}.id duplicates {item_id}")
        else:
            unresolved_ids.add(item_id)
        status = item.get("status")
        if status not in UNRESOLVED_STATUSES:
            error(f"{prefix}.status is not supported")
        if not _nonempty_string(item.get("reason")):
            error(f"{prefix}.reason must be non-empty")
        if not isinstance(item.get("blocking_release"), bool):
            error(f"{prefix}.blocking_release must be boolean")
        if status != "resolved":
            message = f"unresolved input {item_id}: {status}"
            if item.get("blocking_release") and mode == "release":
                error(message)
            else:
                warning(message)

    return sorted(set(errors)), sorted(set(warnings))


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("manifest", type=Path)
    parser.add_argument("--root", type=Path, default=Path("."))
    parser.add_argument(
        "--mode",
        choices=("development", "release"),
        default="development",
    )
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    try:
        manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        print(f"manifest read error: {error}", file=sys.stderr)
        return 2
    errors, warnings = validate_manifest(
        manifest,
        root=args.root,
        mode=args.mode,
    )
    if args.json:
        print(
            json.dumps(
                {"mode": args.mode, "errors": errors, "warnings": warnings},
                indent=2,
                ensure_ascii=False,
            )
        )
    else:
        for warning in warnings:
            print(f"warning: {warning}")
        for error in errors:
            print(f"error: {error}", file=sys.stderr)
        if errors:
            print(f"{len(errors)} release gate error(s)")
        else:
            print(f"manifest valid for {args.mode} with {len(warnings)} warning(s)")
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main())

