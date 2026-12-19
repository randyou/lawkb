#!/usr/bin/env python3
"""Generate a deterministic CycloneDX SBOM for LawKB's locked Rust graph."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
import uuid
from pathlib import Path
from urllib.parse import quote


GENERATOR_VERSION = "1"
DEFAULT_OUTPUT = Path("release/sbom.cdx.json")


def normalize_spdx_expression(raw: str) -> str:
    """Convert legacy Cargo slash-separated alternatives to SPDX OR syntax."""
    return re.sub(r"\s*/\s*", " OR ", raw.strip())


def project_defaults() -> tuple[str, str]:
    import tomllib

    cargo_toml = Path(__file__).resolve().parents[1] / "Cargo.toml"
    with cargo_toml.open("rb") as handle:
        document = tomllib.load(handle)
    package = document.get("workspace", {}).get("package", {})
    return str(package.get("version", "0.0.0")), str(package.get("license", "UNRESOLVED"))


def load_cargo_metadata(cargo: str = "cargo") -> dict:
    completed = subprocess.run(
        [cargo, "metadata", "--format-version", "1", "--locked", "--offline"],
        check=False,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if completed.returncode != 0:
        raise RuntimeError(
            "cargo metadata failed; run with --locked metadata already cached:\n"
            + completed.stderr.strip()
        )
    return json.loads(completed.stdout)


def _license_entries(raw: str | None) -> list[dict]:
    if not raw or not raw.strip():
        return [{"license": {"name": "UNRESOLVED"}}]
    return [{"expression": normalize_spdx_expression(raw)}]


def _base_purl(name: str, version: str) -> str:
    return f"pkg:cargo/{quote(name, safe='-._~')}@{quote(version, safe='+-._~')}"


def _component_refs(metadata: dict) -> tuple[list[dict], dict[str, str]]:
    workspace_members = set(metadata.get("workspace_members", []))
    packages = sorted(metadata.get("packages", []), key=lambda item: item["id"])
    used_refs: set[str] = set()
    components: list[dict] = []
    ref_by_id: dict[str, str] = {}

    for package in packages:
        name = package["name"]
        version = package["version"]
        base_purl = _base_purl(name, version)
        bom_ref = base_purl
        if bom_ref in used_refs:
            source_digest = hashlib.sha256(
                str(package.get("source") or package["id"]).encode("utf-8")
            ).hexdigest()[:12]
            bom_ref = f"{base_purl}?lawkb_source={source_digest}"
        used_refs.add(bom_ref)
        ref_by_id[package["id"]] = bom_ref

        is_workspace = package["id"] in workspace_members
        application_crates = {"lawkb-cli", "lawkb-desktop"}
        component: dict = {
            "type": (
                "application"
                if is_workspace and name in application_crates
                else "library"
            ),
            "bom-ref": bom_ref,
            "name": name,
            "version": version,
            "purl": base_purl,
            "licenses": _license_entries(package.get("license")),
            "properties": [
                {
                    "name": "lawkb:cargo:license-declared",
                    "value": str(package.get("license") or "UNRESOLVED"),
                },
                {
                    "name": "lawkb:cargo:workspace-member",
                    "value": "true" if is_workspace else "false",
                },
            ],
        }
        if package.get("source"):
            component["properties"].append(
                {"name": "lawkb:cargo:source", "value": str(package["source"])}
            )
        checksum = package.get("checksum")
        if isinstance(checksum, str) and re.fullmatch(r"[0-9a-fA-F]{64}", checksum):
            component["hashes"] = [{"alg": "SHA-256", "content": checksum.lower()}]
        components.append(component)

    components.sort(key=lambda item: (item["name"], item["version"], item["bom-ref"]))
    return components, ref_by_id


def build_sbom(
    metadata: dict,
    *,
    project_version: str | None = None,
    project_license: str | None = None,
) -> dict:
    default_version, default_license = project_defaults()
    version = project_version or default_version
    license_id = project_license or default_license
    components, ref_by_id = _component_refs(metadata)

    workspace_refs = {
        ref_by_id[package_id]
        for package_id in metadata.get("workspace_members", [])
        if package_id in ref_by_id
    }
    dependencies: dict[str, set[str]] = {"lawkb": workspace_refs}
    for node in metadata.get("resolve", {}).get("nodes", []):
        ref = ref_by_id.get(node["id"])
        if ref is None:
            continue
        dependencies[ref] = {
            ref_by_id[dependency]
            for dependency in node.get("dependencies", [])
            if dependency in ref_by_id
        }

    dependency_entries = [
        {"ref": ref, "dependsOn": sorted(dependencies.get(ref, set()))}
        for ref in sorted(set(ref_by_id.values()) | {"lawkb"})
    ]
    canonical_for_uuid = json.dumps(
        {
            "version": version,
            "license": license_id,
            "components": components,
            "dependencies": dependency_entries,
        },
        ensure_ascii=False,
        sort_keys=True,
        separators=(",", ":"),
    )
    serial = uuid.uuid5(
        uuid.NAMESPACE_URL, "https://github.com/randyou/lawkb/sbom/" + canonical_for_uuid
    )

    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": f"urn:uuid:{serial}",
        "version": 1,
        "metadata": {
            "tools": {
                "components": [
                    {
                        "type": "application",
                        "name": "lawkb-sbom-generator",
                        "version": GENERATOR_VERSION,
                        "licenses": [{"license": {"id": "MIT"}}],
                    }
                ]
            },
            "component": {
                "type": "application",
                "bom-ref": "lawkb",
                "name": "lawkb",
                "version": version,
                "licenses": _license_entries(license_id),
                "purl": f"pkg:github/randyou/lawkb@{quote(version, safe='+-._~')}",
                "properties": [
                    {
                        "name": "lawkb:sbom:scope",
                        "value": "locked Cargo packages; native runtimes, model packs, and build tools are tracked by release manifests",
                    }
                ],
            },
        },
        "components": components,
        "dependencies": dependency_entries,
    }


def serialize(sbom: dict) -> bytes:
    return (json.dumps(sbom, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode(
        "utf-8"
    )


def describe_difference(expected: bytes, actual: bytes) -> str:
    try:
        old = json.loads(expected)
        new = json.loads(actual)
    except (UnicodeDecodeError, json.JSONDecodeError):
        return "existing file is not valid UTF-8 CycloneDX JSON"
    old_components = {item["bom-ref"]: item for item in old.get("components", [])}
    new_components = {item["bom-ref"]: item for item in new.get("components", [])}
    missing = sorted(set(old_components) - set(new_components))
    extra = sorted(set(new_components) - set(old_components))
    changed = sorted(
        ref
        for ref in set(old_components) & set(new_components)
        if old_components[ref] != new_components[ref]
    )
    details = [
        f"components expected={len(old_components)} actual={len(new_components)}",
    ]
    for label, items in (("missing", missing), ("extra", extra), ("changed", changed)):
        if items:
            preview = ", ".join(items[:5])
            suffix = f" (+{len(items) - 5} more)" if len(items) > 5 else ""
            details.append(f"{label}: {preview}{suffix}")
    old_dependencies = {
        item["ref"]: item.get("dependsOn", []) for item in old.get("dependencies", [])
    }
    new_dependencies = {
        item["ref"]: item.get("dependsOn", []) for item in new.get("dependencies", [])
    }
    if old_dependencies != new_dependencies:
        details.append("dependency edges differ")
    if old.get("metadata") != new.get("metadata"):
        details.append("metadata differs")
    return "; ".join(details)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    parser.add_argument("--cargo", default="cargo")
    parser.add_argument("--metadata-file", type=Path)
    parser.add_argument("--project-version")
    parser.add_argument("--project-license")
    parser.add_argument(
        "--check",
        action="store_true",
        help="verify the output file is byte-for-byte reproducible",
    )
    args = parser.parse_args(argv)

    if args.metadata_file:
        metadata = json.loads(args.metadata_file.read_text(encoding="utf-8"))
    else:
        metadata = load_cargo_metadata(args.cargo)
    rendered = serialize(
        build_sbom(
            metadata,
            project_version=args.project_version,
            project_license=args.project_license,
        )
    )

    if args.check:
        if not args.output.exists():
            print(f"SBOM is missing: {args.output}", file=sys.stderr)
            return 1
        existing = args.output.read_bytes()
        normalized_existing = existing.replace(b"\r\n", b"\n")
        if normalized_existing != rendered:
            print(
                "SBOM is stale: "
                + describe_difference(normalized_existing, rendered)
                + f". Regenerate with {Path(__file__).as_posix()}",
                file=sys.stderr,
            )
            return 1
        print(f"SBOM matches locked Cargo graph: {args.output}")
        return 0

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(rendered)
    count = len(json.loads(rendered)["components"])
    print(f"Wrote {args.output} with {count} components")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
