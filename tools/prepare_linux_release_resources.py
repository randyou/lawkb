#!/usr/bin/env python3
"""Fetch hash-pinned Linux release resources outside the Git worktree."""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import shutil
import sys
import tarfile
import time
from typing import BinaryIO, Callable
import urllib.error
import urllib.request


class ResourceError(RuntimeError):
    pass


@dataclass(frozen=True)
class PinnedFile:
    remote_name: str
    local_name: str
    size: int
    sha256: str


BGE_REVISION = "46fbe35fd4374a00fee7de77dfddaeb6dd6a2c59"
BGE_REPOSITORY = "Qdrant/bge-small-zh-v1.5"
BGE_BASE_URL = f"https://huggingface.co/{BGE_REPOSITORY}/resolve/{BGE_REVISION}/"
BGE_FILES = (
    PinnedFile(
        remote_name="model_optimized.onnx",
        local_name="model.onnx",
        size=94_781_076,
        sha256="1294ea4b6331115a353d81f96b85e8c8d7fdcc284453d5b2fab5b016230aad38",
    ),
    PinnedFile(
        remote_name="config.json",
        local_name="config.json",
        size=739,
        sha256="9088751d39abbf86ec3d19ffca92ad62ad19075f7e59712e6c71217fa125d1d3",
    ),
    PinnedFile(
        remote_name="special_tokens_map.json",
        local_name="special_tokens_map.json",
        size=125,
        sha256="b6d346be366a7d1d48332dbc9fdf3bf8960b5d879522b7799ddba59e76237ee3",
    ),
    PinnedFile(
        remote_name="tokenizer.json",
        local_name="tokenizer.json",
        size=439_125,
        sha256="48cea5d44424912a6fd1ea647bf4fe50b55ab8b1e5879c3275f80e339e8fae26",
    ),
    PinnedFile(
        remote_name="tokenizer_config.json",
        local_name="tokenizer_config.json",
        size=367,
        sha256="e6f3b96db926a37d4039995fbf5ad17de158dfb8f6343d607e4dbaad18d75f5a",
    ),
)

ORT_VERSION = "1.31.0"
ORT_ARCHIVE_NAME = f"onnxruntime-linux-x64-{ORT_VERSION}.tgz"
ORT_URL = (
    f"https://github.com/microsoft/onnxruntime/releases/download/"
    f"v{ORT_VERSION}/{ORT_ARCHIVE_NAME}"
)
ORT_ARCHIVE_SIZE = 11_408_003
ORT_ARCHIVE_SHA256 = (
    "cc5c72baf5ae5c8238a6841f0897227be2d02826b9cf98eaf02fdefaeeb03a57"
)
ORT_MEMBER_SUFFIX = f"/lib/libonnxruntime.so.{ORT_VERSION}"


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def verify_file(path: Path, expected_size: int, expected_sha256: str) -> None:
    if not path.is_file() or path.is_symlink():
        raise ResourceError(f"missing regular resource file: {path}")
    actual_size = path.stat().st_size
    if actual_size != expected_size:
        raise ResourceError(
            f"size mismatch for {path.name}: expected {expected_size}, got {actual_size}"
        )
    actual_sha256 = sha256_file(path).lower()
    if actual_sha256 != expected_sha256.lower():
        raise ResourceError(
            f"SHA-256 mismatch for {path.name}: expected {expected_sha256}, "
            f"got {actual_sha256}"
        )


def download_verified(
    url: str,
    destination: Path,
    expected_size: int,
    expected_sha256: str,
    *,
    opener: Callable[..., BinaryIO] = urllib.request.urlopen,
    attempts: int = 4,
) -> None:
    """Download one pinned file, retrying transient failures and reusing a valid cache."""

    destination.parent.mkdir(parents=True, exist_ok=True)
    try:
        verify_file(destination, expected_size, expected_sha256)
        return
    except ResourceError:
        pass

    partial = destination.with_name(f"{destination.name}.part")
    last_error: Exception | None = None
    for attempt in range(1, attempts + 1):
        try:
            partial.unlink(missing_ok=True)
            request = urllib.request.Request(
                url,
                headers={
                    "User-Agent": "lawkb-release-packager/1",
                    "Accept": "application/octet-stream",
                },
            )
            with opener(
                request,
                timeout=60,
            ) as response, partial.open("wb") as output:
                while True:
                    chunk = response.read(1024 * 1024)
                    if not chunk:
                        break
                    output.write(chunk)
            verify_file(partial, expected_size, expected_sha256)
            partial.replace(destination)
            return
        except (OSError, urllib.error.URLError, ResourceError) as error:
            last_error = error
            partial.unlink(missing_ok=True)
            if attempt < attempts:
                time.sleep(2 ** (attempt - 1))
    raise ResourceError(f"could not download verified {url}: {last_error}")


def embedding_manifest() -> dict[str, object]:
    return {
        "format_version": 1,
        "id": "BAAI/bge-small-zh-v1.5",
        "version": "1.0.0-qdrant-46fbe35f",
        "dimension": 512,
        "max_input_tokens": 512,
        "preprocessing": "cls-normalized-v1",
        "query_prefix": "为这个句子生成表示以用于检索相关文章：",
        "runtime": "fastembed-8.0.0-ort-dynamic-cpu",
        "license": "MIT",
        "files": [
            {
                "path": item.local_name,
                "sha256": item.sha256,
                "size": item.size,
            }
            for item in BGE_FILES
        ],
    }


def prepare_embedding_pack(
    output_dir: Path,
    cache_dir: Path | None = None,
    *,
    base_url: str = BGE_BASE_URL,
    opener: Callable[..., BinaryIO] = urllib.request.urlopen,
) -> Path:
    output_dir.mkdir(parents=True, exist_ok=True)
    download_root = cache_dir if cache_dir is not None else output_dir
    download_root.mkdir(parents=True, exist_ok=True)
    for item in BGE_FILES:
        cached = download_root / f"{BGE_REVISION}-{item.remote_name}"
        download_verified(
            f"{base_url}{item.remote_name}",
            cached,
            item.size,
            item.sha256,
            opener=opener,
        )
        destination = output_dir / item.local_name
        if cached.resolve() != destination.resolve():
            try:
                verify_file(destination, item.size, item.sha256)
            except ResourceError:
                shutil.copy2(cached, destination.with_name(f"{destination.name}.part"))
                destination.with_name(f"{destination.name}.part").replace(destination)
        verify_file(destination, item.size, item.sha256)

    manifest = embedding_manifest()
    (output_dir / "embedding-pack.json").write_text(
        json.dumps(manifest, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
        newline="\n",
    )
    return output_dir


def extract_onnxruntime_member(archive_path: Path, output_library: Path) -> None:
    selected: tarfile.TarInfo | None = None
    with tarfile.open(archive_path, "r:gz") as archive:
        for member in archive.getmembers():
            if not member.name.endswith(ORT_MEMBER_SUFFIX):
                continue
            if not member.isfile():
                raise ResourceError(
                    f"expected regular ONNX Runtime library member: {member.name}"
                )
            if selected is not None:
                raise ResourceError("ONNX Runtime archive contains duplicate libraries")
            selected = member
        if selected is None:
            raise ResourceError(
                f"ONNX Runtime archive does not contain a member ending in {ORT_MEMBER_SUFFIX}"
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
            if not partial.is_file():
                raise ResourceError("ONNX Runtime extraction produced no file")
            partial.replace(output_library)
        finally:
            partial.unlink(missing_ok=True)


def extract_linux_onnxruntime(archive_path: Path, output_library: Path) -> None:
    verify_file(archive_path, ORT_ARCHIVE_SIZE, ORT_ARCHIVE_SHA256)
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
    destination = output_dir / "libonnxruntime.so"
    extract_linux_onnxruntime(archive, destination)
    return destination


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=(
            "Download and verify the pinned BGE model pack and ONNX Runtime "
            "Linux x64 library used by the official Linux package."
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
