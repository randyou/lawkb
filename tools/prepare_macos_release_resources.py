#!/usr/bin/env python3
"""Fetch hash-pinned BGE and ONNX Runtime resources for macOS arm64 releases."""

from __future__ import annotations

import argparse
from pathlib import Path
import struct
import sys
import tarfile
from typing import BinaryIO, Callable
import urllib.request

from prepare_linux_release_resources import (
    ResourceError,
    download_verified,
    prepare_embedding_pack,
    verify_file,
)


ORT_VERSION = "1.31.0"
ORT_ARCHIVE_NAME = f"onnxruntime-osx-arm64-{ORT_VERSION}.tgz"
ORT_URL = (
    f"https://github.com/microsoft/onnxruntime/releases/download/"
    f"v{ORT_VERSION}/{ORT_ARCHIVE_NAME}"
)
ORT_ARCHIVE_SIZE = 36_549_009
ORT_ARCHIVE_SHA256 = (
    "1031b36dd3bdaa8d976a6130d9cf2a05e9be320b93ae804f8427b91dc3432afc"
)
ORT_MEMBER_SUFFIX = f"/lib/libonnxruntime.{ORT_VERSION}.dylib"
MACHO_64_LE_MAGIC = 0xFEEDFACF
CPU_TYPE_ARM64 = 0x0100000C


def verify_macho_arm64(path: Path) -> None:
    if not path.is_file() or path.is_symlink():
        raise ResourceError(f"missing regular Mach-O file: {path}")
    payload = path.read_bytes()[:8]
    if len(payload) < 8:
        raise ResourceError(f"truncated Mach-O file: {path}")
    magic, cpu_type = struct.unpack("<II", payload)
    if magic != MACHO_64_LE_MAGIC or cpu_type != CPU_TYPE_ARM64:
        raise ResourceError(
            f"ONNX Runtime library is not a 64-bit little-endian arm64 Mach-O: {path}"
        )


def extract_onnxruntime_member(archive_path: Path, output_library: Path) -> None:
    selected: tarfile.TarInfo | None = None
    with tarfile.open(archive_path, "r:gz") as archive:
        for member in archive.getmembers():
            if not member.name.endswith(ORT_MEMBER_SUFFIX):
                continue
            if not member.isfile() or member.issym() or member.islnk():
                raise ResourceError(
                    f"expected regular ONNX Runtime library member: {member.name}"
                )
            if selected is not None:
                raise ResourceError("ONNX Runtime archive contains duplicate libraries")
            selected = member
        if selected is None:
            raise ResourceError(
                "ONNX Runtime archive does not contain a member ending in "
                f"{ORT_MEMBER_SUFFIX}"
            )
        source = archive.extractfile(selected)
        if source is None:
            raise ResourceError("could not read ONNX Runtime library from archive")
        output_library.parent.mkdir(parents=True, exist_ok=True)
        partial = output_library.with_name(f"{output_library.name}.part")
        partial.unlink(missing_ok=True)
        try:
            with source, partial.open("wb") as output:
                while True:
                    chunk = source.read(1024 * 1024)
                    if not chunk:
                        break
                    output.write(chunk)
            verify_macho_arm64(partial)
            partial.replace(output_library)
        finally:
            partial.unlink(missing_ok=True)


def extract_arm64_onnxruntime(
    archive_path: Path,
    output_library: Path,
    *,
    expected_size: int = ORT_ARCHIVE_SIZE,
    expected_sha256: str = ORT_ARCHIVE_SHA256,
) -> None:
    verify_file(archive_path, expected_size, expected_sha256)
    extract_onnxruntime_member(archive_path, output_library)


def prepare_onnxruntime(
    output_dir: Path,
    cache_dir: Path | None = None,
    *,
    opener: Callable[..., BinaryIO] = urllib.request.urlopen,
) -> Path:
    download_root = cache_dir if cache_dir is not None else output_dir
    download_root.mkdir(parents=True, exist_ok=True)
    archive = download_root / ORT_ARCHIVE_NAME
    download_verified(
        ORT_URL,
        archive,
        ORT_ARCHIVE_SIZE,
        ORT_ARCHIVE_SHA256,
        opener=opener,
    )
    destination = output_dir / "libonnxruntime.dylib"
    extract_arm64_onnxruntime(archive, destination)
    return destination


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=(
            "Download and verify the pinned BGE model pack and ONNX Runtime "
            "macOS arm64 dylib used by self-signed community packages."
        )
    )
    parser.add_argument(
        "--output-root",
        type=Path,
        required=True,
        help="Directory that receives embedding-pack/ and onnxruntime/.",
    )
    parser.add_argument(
        "--cache-dir",
        type=Path,
        help="Optional persistent download cache outside the Git worktree.",
    )
    parser.add_argument("--skip-bge", action="store_true")
    parser.add_argument("--skip-ort", action="store_true")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    output_root = args.output_root.expanduser().resolve()
    cache_dir = args.cache_dir.expanduser().resolve() if args.cache_dir else None
    try:
        if not args.skip_bge:
            pack = prepare_embedding_pack(output_root / "embedding-pack", cache_dir)
            print(f"embedding pack: {pack}")
        if not args.skip_ort:
            library = prepare_onnxruntime(output_root / "onnxruntime", cache_dir)
            print(f"onnxruntime: {library}")
    except (OSError, ResourceError, tarfile.TarError) as error:
        print(f"resource preparation failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
