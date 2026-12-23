import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import check_resource_notices as checks


class ResourceNoticeTests(unittest.TestCase):
    def test_notices_reject_missing_truncated_and_repeated_text(self):
        original, extra = checks.reviewed_texts()
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "THIRD_PARTY_NOTICES.md"
            path.write_bytes((original + extra).replace("\n", "\r\n").encode("utf8"))
            checks.verify_notices(path)
            for bad in [original, extra, original + extra[:-50], original + extra * 2,
                        original.replace("Copyright (c) Microsoft", "Changed") + extra]:
                path.write_bytes(bad.encode("utf8"))
                with self.assertRaises(ValueError):
                    checks.verify_notices(path)

    def test_vocabulary_order_and_completeness(self):
        vocab = {str(n): n for n in range(21128)}
        content = ("\n".join(vocab) + "\n").encode()
        for key in ("0", "1"):
            vocab[key] = 1 - int(key)
        with self.assertRaisesRegex(ValueError, "vocabulary mismatch"):
            checks.verify_vocabulary({"model": {"vocab": vocab}}, content)
        vocab.pop("1")
        with self.assertRaisesRegex(ValueError, "invalid vocabulary IDs"):
            checks.verify_vocabulary({"model": {"vocab": vocab}}, content)

    def test_runtime_requires_actual_bytes_even_with_matching_manifest(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(checks, "BGE_FILES", []):
            root = Path(folder)
            pack = root / "models/embedding"
            pack.mkdir(parents=True)
            (pack / "embedding-pack.json").write_text(
                json.dumps(checks.embedding_manifest()), encoding="utf8")
            baseline = checks.ROOT / "release/community.6/manifest.windows-x86_64.json"
            (root / "release-manifest.json").write_bytes(baseline.read_bytes())
            (root / "bin").mkdir()
            (root / "bin/onnxruntime.dll").write_bytes(b"replacement")
            with self.assertRaisesRegex(ValueError, "runtime mismatch"):
                checks.verify_package_inputs(root)
