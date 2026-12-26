import json
from pathlib import Path
import tempfile
import unittest
import zipfile
from unittest.mock import patch

import check_resource_notices as checks


class ResourceNoticeTests(unittest.TestCase):
    def test_distributed_source_link_matches_repository_copy(self):
        relative = "third-party/sources/lawkb-ort-1.31.0-eigen-source.zip"
        notice = "\n".join(checks.reviewed_texts())
        self.assertIn("https://raw.githubusercontent.com/randyou/lawkb/main/" + relative, notice)
        self.assertIn(checks.sha((checks.ROOT / relative).read_bytes()), notice)

    def test_source_bundle_is_pinned_and_excludes_unrelated_assets(self):
        with tempfile.TemporaryDirectory() as tmp, patch.object(checks, "ROOT", Path(tmp)):
            root = Path(tmp)
            inputs = root / "reports/acceptance/rc1-license-inputs.json"
            inputs.parent.mkdir(parents=True)
            names = ("eigen.zip", "s390x-build.patch", "s390x-build-werror.patch",
                     "ort-deps.txt", "ort-eigen.cmake", "ort-LICENSE", "ort-ThirdPartyNotices.txt")
            for name in (*names, "model.onnx"):
                (root / name).write_bytes(name.encode())
            inputs.write_text(json.dumps({n: {"sha256": checks.sha(n.encode())}
                                          for n in names}), encoding="utf8")
            output = root / "bundle.zip"
            checks.bundle_eigen_sources(root, output)
            with zipfile.ZipFile(output) as bundle:
                self.assertEqual(set(bundle.namelist()), {*names, "sources.json", "README.txt"})
                self.assertEqual(json.loads(bundle.read("sources.json")), json.loads(inputs.read_bytes()))
            with self.assertRaises(FileExistsError):
                checks.bundle_eigen_sources(root, output)
            (root / "s390x-build.patch").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "source mismatch"):
                checks.bundle_eigen_sources(root, root / "invalid.zip")
            self.assertFalse((root / "invalid.zip").exists())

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
