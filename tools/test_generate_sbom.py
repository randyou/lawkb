from pathlib import Path
import json
import subprocess
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

from generate_sbom import (
    build_sbom,
    load_cargo_metadata,
    normalize_spdx_expression,
    serialize,
)


def fixture_metadata() -> dict:
    return {
        "packages": [
            {
                "name": "lawkb-cli",
                "version": "1.2.3",
                "id": "workspace-cli",
                "source": None,
                "license": "MIT",
                "checksum": None,
            },
            {
                "name": "serde",
                "version": "1.0.0",
                "id": "registry-serde",
                "source": "registry+https://github.com/rust-lang/crates.io-index",
                "license": "MIT/Apache-2.0",
                "checksum": "A" * 64,
            },
        ],
        "workspace_members": ["workspace-cli"],
        "resolve": {
            "nodes": [
                {"id": "workspace-cli", "dependencies": ["registry-serde"]},
                {"id": "registry-serde", "dependencies": []},
            ]
        },
    }


class SbomTests(unittest.TestCase):
    def test_builds_root_workspace_and_transitive_dependencies(self):
        sbom = build_sbom(
            fixture_metadata(), project_version="1.2.3", project_license="MIT"
        )
        root = sbom["metadata"]["component"]
        self.assertEqual(root["bom-ref"], "lawkb")
        self.assertEqual(root["version"], "1.2.3")
        self.assertEqual(root["licenses"], [{"expression": "MIT"}])

        by_name = {item["name"]: item for item in sbom["components"]}
        self.assertEqual(by_name["serde"]["purl"], "pkg:cargo/serde@1.0.0")
        self.assertEqual(
            by_name["serde"]["licenses"], [{"expression": "MIT OR Apache-2.0"}]
        )
        self.assertEqual(
            by_name["serde"]["hashes"], [{"alg": "SHA-256", "content": "a" * 64}]
        )
        dependencies = {item["ref"]: item["dependsOn"] for item in sbom["dependencies"]}
        self.assertEqual(dependencies["lawkb"], ["pkg:cargo/lawkb-cli@1.2.3"])
        self.assertEqual(
            dependencies["pkg:cargo/lawkb-cli@1.2.3"],
            ["pkg:cargo/serde@1.0.0"],
        )

    def test_output_is_deterministic_and_has_unique_references(self):
        first = serialize(
            build_sbom(
                fixture_metadata(), project_version="1.2.3", project_license="MIT"
            )
        )
        second = serialize(
            build_sbom(
                fixture_metadata(), project_version="1.2.3", project_license="MIT"
            )
        )
        self.assertEqual(first, second)
        document = json.loads(first)
        refs = [item["bom-ref"] for item in document["components"]]
        self.assertEqual(len(refs), len(set(refs)))

    def test_legacy_slash_license_is_normalized(self):
        self.assertEqual(
            normalize_spdx_expression("MIT/Apache-2.0"), "MIT OR Apache-2.0"
        )

    def test_cargo_metadata_decodes_utf8_on_windows_console_code_pages(self):
        completed = SimpleNamespace(
            returncode=0,
            stdout='{"packages": [], "workspace_members": [], "resolve": {"nodes": []}}',
            stderr="warning: 中文诊断",
        )
        with mock.patch(
            "generate_sbom.subprocess.run", return_value=completed
        ) as run:
            metadata = load_cargo_metadata()
        self.assertEqual(metadata["packages"], [])
        self.assertEqual(run.call_args.kwargs["encoding"], "utf-8")
        self.assertEqual(run.call_args.kwargs["errors"], "replace")

    def test_check_mode_detects_match_and_stale_file(self):
        script = Path(__file__).resolve().parent / "generate_sbom.py"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            metadata = root / "metadata.json"
            output = root / "sbom.json"
            metadata.write_text(json.dumps(fixture_metadata()), encoding="utf-8")
            base = [
                sys.executable,
                str(script),
                "--metadata-file",
                str(metadata),
                "--output",
                str(output),
                "--project-version",
                "1.2.3",
                "--project-license",
                "MIT",
            ]
            self.assertEqual(
                subprocess.run(base, check=False, capture_output=True).returncode, 0
            )
            self.assertEqual(
                subprocess.run(
                    [*base, "--check"], check=False, capture_output=True
                ).returncode,
                0,
            )
            output.write_bytes(output.read_bytes().replace(b"\n", b"\r\n"))
            self.assertEqual(
                subprocess.run(
                    [*base, "--check"], check=False, capture_output=True
                ).returncode,
                0,
            )
            output.write_text("{}", encoding="utf-8")
            self.assertEqual(
                subprocess.run(
                    [*base, "--check"], check=False, capture_output=True
                ).returncode,
                1,
            )


if __name__ == "__main__":
    unittest.main()
