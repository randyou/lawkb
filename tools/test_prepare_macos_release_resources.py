from __future__ import annotations

from io import BytesIO
from pathlib import Path
import struct
import sys
import tarfile
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))

from prepare_macos_release_resources import (  # noqa: E402
    CPU_TYPE_ARM64,
    MACHO_64_LE_MAGIC,
    ORT_MEMBER_SUFFIX,
    ResourceError,
    extract_onnxruntime_member,
    verify_macho_arm64,
)


def arm64_header() -> bytes:
    return struct.pack("<II", MACHO_64_LE_MAGIC, CPU_TYPE_ARM64) + b"\0" * 24


def write_archive(path: Path, members: list[tuple[str, bytes, str]]) -> None:
    with tarfile.open(path, "w:gz") as archive:
        for name, payload, kind in members:
            info = tarfile.TarInfo(name)
            if kind == "file":
                info.size = len(payload)
                archive.addfile(info, BytesIO(payload))
            elif kind == "symlink":
                info.type = tarfile.SYMTYPE
                info.linkname = "libonnxruntime.1.31.0.dylib"
                archive.addfile(info)


class MacosReleaseResourceTests(unittest.TestCase):
    def test_extracts_regular_arm64_dylib_from_pinned_member_layout(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            archive = root / "ort.tgz"
            member = "onnxruntime-osx-arm64-1.31.0" + ORT_MEMBER_SUFFIX
            payload = arm64_header() + b"ort"
            write_archive(
                archive,
                [
                    (member, payload, "file"),
                    (
                        "onnxruntime-osx-arm64-1.31.0/lib/libonnxruntime.dylib",
                        b"",
                        "symlink",
                    ),
                ],
            )
            output = root / "out" / "libonnxruntime.dylib"
            extract_onnxruntime_member(archive, output)
            self.assertEqual(output.read_bytes(), payload)
            verify_macho_arm64(output)

    def test_rejects_missing_duplicate_symlink_and_non_arm64_library(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            archive = root / "ort.tgz"
            member = "onnxruntime-osx-arm64-1.31.0" + ORT_MEMBER_SUFFIX
            write_archive(archive, [(member, b"x", "symlink")])
            with self.assertRaisesRegex(ResourceError, "regular ONNX Runtime"):
                extract_onnxruntime_member(archive, root / "out.dylib")

            write_archive(archive, [("unrelated/libonnxruntime.so", b"x", "file")])
            with self.assertRaisesRegex(ResourceError, "does not contain"):
                extract_onnxruntime_member(archive, root / "out.dylib")

            write_archive(
                archive,
                [(member, arm64_header(), "file"), (member, arm64_header(), "file")],
            )
            with self.assertRaisesRegex(ResourceError, "duplicate"):
                extract_onnxruntime_member(archive, root / "out.dylib")

            wrong = root / "wrong.dylib"
            wrong.write_bytes(struct.pack("<II", MACHO_64_LE_MAGIC, 0x01000007))
            with self.assertRaisesRegex(ResourceError, "arm64 Mach-O"):
                verify_macho_arm64(wrong)


if __name__ == "__main__":
    unittest.main()
