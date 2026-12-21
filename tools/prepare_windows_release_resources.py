"""Prepare the pinned BGE pack and CPU ONNX Runtime for Windows x64."""

import argparse
from pathlib import Path
import shutil
from tempfile import NamedTemporaryFile
from zipfile import ZipFile

from prepare_linux_release_resources import (
    ResourceError,
    download_verified,
    prepare_embedding_pack,
    verify_file,
)

ORT_VERSION = "1.31.0"
ORT_NAME = f"onnxruntime-win-x64-{ORT_VERSION}"
ORT_URL = f"https://github.com/microsoft/onnxruntime/releases/download/v{ORT_VERSION}/{ORT_NAME}.zip"
ORT_SHA256 = "3958d8a44984160692c1b4ffd0de3cb48f8c39f9d34bb31e433db06e30b82195"
DLL_SHA256 = "0c42dc4e278f0968fdf9ebf1b1e54a74c657a9942e70803e453c91993451cf4c"


def extract_runtime(archive: Path, destination: Path) -> None:
    member = f"{ORT_NAME}/lib/onnxruntime.dll"
    destination.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(archive) as package:
        if package.namelist().count(member) != 1:
            raise ResourceError(f"expected exactly one {member}")
        target = NamedTemporaryFile(dir=destination.parent, delete=False)
        temporary = Path(target.name)
        try:
            with target, package.open(member) as source:
                shutil.copyfileobj(source, target)
            verify_file(temporary, 17_253_176, DLL_SHA256)
            temporary.replace(destination)
        finally:
            temporary.unlink(missing_ok=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-root", type=Path, required=True)
    parser.add_argument("--cache-dir", type=Path)
    args = parser.parse_args()
    cache = args.cache_dir or args.output_root / "cache"
    archive = cache / f"{ORT_NAME}.zip"
    download_verified(ORT_URL, archive, 82_887_349, ORT_SHA256)
    extract_runtime(archive, args.output_root / "onnxruntime" / "onnxruntime.dll")
    prepare_embedding_pack(args.output_root / "embedding-pack", cache)


if __name__ == "__main__":
    main()
