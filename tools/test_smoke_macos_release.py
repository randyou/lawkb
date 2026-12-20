from __future__ import annotations

from pathlib import Path
import sys
import unittest

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))

from smoke_macos_release import SmokeError, validate_runtime_manifest  # noqa: E402


def manifest(*, pack: bool = True, runtime: bool = True) -> dict:
    return {
        "package": {
            "signature_status": "self-signed-community-release",
            "optional_resources": {
                "semantic_embedding_pack": pack,
                "onnx_runtime": runtime,
            },
        },
        "components": [
            {"id": "semantic-embedding-pack"},
            {"id": "onnxruntime-cpu"},
        ],
    }


class MacosCommunitySmokeTests(unittest.TestCase):
    def test_requires_self_signed_community_bge_and_runtime(self):
        validate_runtime_manifest(manifest())
        with self.assertRaisesRegex(SmokeError, "BGE"):
            validate_runtime_manifest(manifest(pack=False))
        with self.assertRaisesRegex(SmokeError, "ONNX Runtime"):
            validate_runtime_manifest(manifest(runtime=False))
        wrong = manifest()
        wrong["package"]["signature_status"] = "self-signed-local-acceptance"
        with self.assertRaisesRegex(SmokeError, "self-signed community"):
            validate_runtime_manifest(wrong)


if __name__ == "__main__":
    unittest.main()
