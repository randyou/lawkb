from pathlib import Path
import hashlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))

from check_release_manifest import validate_manifest


def release_manifest(artifact: str, digest: str, size: int):
    return {
        "schema_version": 1,
        "release": "1.0.0",
        "platforms": [
            {"id": "linux-x86_64", "status": "verified", "evidence": "ci"}
        ],
        "components": [
            {
                "id": "lawkb-cli",
                "kind": "binary",
                "required": True,
                "builtin": False,
                "status": "verified",
                "platforms": ["linux-x86_64"],
                "artifact": artifact,
                "sha256": digest,
                "size": size,
                "license": "Apache-2.0",
            }
        ],
        "unresolved_release_inputs": [],
    }


class ReleaseManifestTests(unittest.TestCase):
    def test_development_manifest_audits_current_gaps(self):
        path = (
            Path(__file__).resolve().parents[1]
            / "release"
            / "manifest.dev.json"
        )
        import json

        manifest = json.loads(path.read_text(encoding="utf-8"))
        errors, warnings = validate_manifest(manifest, mode="development")
        self.assertEqual(errors, [])
        self.assertTrue(any("pending verification" in item for item in warnings))
        release_errors, _ = validate_manifest(manifest, mode="release")
        self.assertTrue(
            any("production-embedding-model-pack" in item for item in release_errors)
        )

    def test_release_mode_verifies_artifact_size_and_hash(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            payload = b"release-binary"
            (root / "lawkb").write_bytes(payload)
            manifest = release_manifest(
                "lawkb",
                hashlib.sha256(payload).hexdigest(),
                len(payload),
            )
            self.assertEqual(
                validate_manifest(manifest, root=root, mode="release"),
                ([], []),
            )
            (root / "lawkb").write_bytes(b"tampered-binary")
            errors, _ = validate_manifest(manifest, root=root, mode="release")
            self.assertTrue(any("sha256 does not match" in item for item in errors))
            self.assertTrue(any("size does not match" in item for item in errors))

    def test_unsafe_paths_missing_files_and_duplicate_ids_fail(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = release_manifest("..\\outside.exe", "0" * 64, 1)
            errors, _ = validate_manifest(manifest, root=root, mode="release")
            self.assertTrue(any("safe relative POSIX path" in item for item in errors))

            manifest = release_manifest("missing.exe", "0" * 64, 1)
            errors, _ = validate_manifest(manifest, root=root, mode="release")
            self.assertTrue(any("artifact is missing" in item for item in errors))

            manifest["components"].append(manifest["components"][0])
            errors, _ = validate_manifest(manifest, mode="release")
            self.assertTrue(any("duplicates lawkb-cli" in item for item in errors))

    def test_release_rejects_pending_required_component_and_blocker(self):
        manifest = release_manifest("missing.exe", "0" * 64, 1)
        manifest["components"][0]["status"] = "pending"
        manifest["components"][0]["license"] = "UNRESOLVED"
        manifest["unresolved_release_inputs"] = [
            {
                "id": "model",
                "status": "not-frozen",
                "blocking_release": True,
                "reason": "weights not selected",
            }
        ]
        errors, _ = validate_manifest(manifest, mode="release")
        self.assertTrue(any("required component lawkb-cli" in item for item in errors))
        self.assertTrue(any("unresolved license" in item for item in errors))
        self.assertTrue(any("unresolved input model" in item for item in errors))


if __name__ == "__main__":
    unittest.main()
