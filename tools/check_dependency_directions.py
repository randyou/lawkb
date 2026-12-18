#!/usr/bin/env python3
"""Fail when a workspace package crosses an architectural dependency seam."""

from __future__ import annotations

import json
import subprocess
import sys
from typing import Any


FORBIDDEN: dict[str, set[str]] = {
    "lawkb-engine": {
        "lawkb-app",
        "lawkb-cli",
        "lawkb-desktop",
        "lawkb-llm",
        "lawkb-worker",
        "gpui-kit",
        "clap",
    },
    "lawkb-llm": {
        "lawkb-app",
        "lawkb-cli",
        "lawkb-desktop",
        "lawkb-engine",
        "lawkb-worker",
        "gpui-kit",
        "rusqlite",
        "lancedb",
    },
    "lawkb-worker": {
        "lawkb-app",
        "lawkb-cli",
        "lawkb-desktop",
        "gpui-kit",
        "clap",
        "lancedb",
        "rusqlite",
    },
    "lawkb-app": {
        "lawkb-cli",
        "lawkb-desktop",
        "gpui-kit",
        "clap",
    },
    "lawkb-desktop": {
        "lawkb-cli",
        "lawkb-engine",
        "lawkb-llm",
        "lawkb-worker",
    },
    "lawkb-cli": {
        "lawkb-desktop",
        "lawkb-engine",
        "lawkb-llm",
        "lawkb-worker",
        "gpui-kit",
    },
}


def violations(metadata: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    packages = metadata.get("packages", [])
    for package in packages:
        name = package["name"]
        forbidden = FORBIDDEN.get(name, set())
        for dependency in package.get("dependencies", []):
            dependency_name = dependency["name"]
            if dependency_name in forbidden:
                errors.append(f"{name} must not depend on {dependency_name}")
    return sorted(set(errors))


def main() -> int:
    completed = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        check=True,
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    errors = violations(json.loads(completed.stdout))
    if errors:
        for error in errors:
            print(f"dependency violation: {error}", file=sys.stderr)
        return 1
    print("dependency directions are valid")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

