from __future__ import annotations

import hashlib
import io
import json
from pathlib import Path
import sys
import tarfile
import tempfile
import unittest
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parent))

from verify_release_artifact import (
    ArtifactVerificationError,
    extract_tar_gz_safely,
    verify_release_artifact,
)


COMMIT = "a" * 40


def digest(payload: bytes) -> str:
    return hashlib.sha256(payload).hexdigest()


def write_package(root: Path, platform: str, *, extra_file: bool = False) -> dict:
    suffix = ".exe" if platform == "windows" else ""
    platform_id = f"{platform}-x86_64"
    binaries = {
        "lawkb-cli": f"bin/lawkb-cli{suffix}",
        "lawkb-worker": f"bin/lawkb-worker{suffix}",
        "lawkb-desktop": f"bin/lawkb-desktop{suffix}",
    }
    files: dict[str, bytes] = {
        "README.md": b"readme\n",
        "LICENSE": b"MIT\n",
        "THIRD_PARTY_NOTICES.md": b"notices\n",
        "verify-package.py": b"# verifier\n",
        "config/evidence-policy.json": b'{"schema_version":1,"id":"test"}\n',
    }
    components = []
    for component_id, relative in binaries.items():
        payload = f"fixture-{component_id}".encode()
        files[relative] = payload
        components.append(
            {
                "id": component_id,
                "kind": "binary",
                "required": True,
                "builtin": False,
                "platforms": [platform_id],
                "artifact": relative,
                "sha256": digest(payload),
                "size": len(payload),
                "license": "MIT",
            }
        )
    components.extend(
        [
            {
                "id": "evidence-policy",
                "kind": "configuration",
                "required": True,
                "builtin": False,
                "platforms": [platform_id],
                "artifact": "config/evidence-policy.json",
                "sha256": digest(files["config/evidence-policy.json"]),
                "size": len(files["config/evidence-policy.json"]),
                "license": "MIT",
            },
            {
                "id": "local-hash-char-ngram-v1",
                "kind": "builtin-model",
                "required": True,
                "builtin": True,
                "platforms": [platform_id],
                "artifact": None,
                "license": "MIT",
            },
            {
                "id": "lance-ngram-tokenizer",
                "kind": "tokenizer",
                "required": True,
                "builtin": True,
                "platforms": [platform_id],
                "artifact": None,
                "license": "MIT",
            },
        ]
    )
    manifest = {
        "schema_version": 1,
        "release": f"0.1.0-{platform_id}-release-unsigned",
        "package": {
            "name": f"lawkb-v0.1.0-{platform_id}",
            "version": "0.1.0",
            "profile": "release",
            "platform": platform_id,
            "architecture": "x86_64",
            "signed": False,
            "notarized": False,
            "optional_resources": {
                "semantic_embedding_pack": False,
                "onnx_runtime": False,
                "embedded_generation_model": False,
            },
        },
        "platforms": [
            {
                "id": platform_id,
                "status": "verified",
                "evidence": "unit test fixture",
            }
        ],
        "components": components,
        "unresolved_release_inputs": [],
    }
    if extra_file:
        files["models/rogue.bin"] = b"undeclared model"
    for relative, payload in files.items():
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(payload)
    manifest_path = root / "release-manifest.json"
    manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
    return manifest


def write_inner_zip(package_root: Path, output: Path) -> None:
    def entries():
        for path in sorted(package_root.rglob("*")):
            yield path

    with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED) as archive:
        for path in entries():
            relative = f"{package_root.name}/{path.relative_to(package_root).as_posix()}"
            if path.is_dir():
                archive.writestr(relative + "/", b"")
            else:
                archive.write(path, relative)


def write_inner_tar(package_root: Path, output: Path) -> None:
    with tarfile.open(output, "w:gz") as archive:
        archive.add(package_root, arcname=package_root.name, recursive=True)


def write_outer(
    destination: Path,
    platform: str,
    *,
    tar_inner: bool = False,
    tamper_sidecar: bool = False,
    unexpected_file: bool = False,
) -> tuple[bytes, str]:
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        package_root = root / f"lawkb-v0.1.0-{platform}-x86_64"
        write_package(package_root, platform)
        archive_name = (
            f"{package_root.name}.tar.gz" if tar_inner else f"{package_root.name}.zip"
        )
        archive_path = root / archive_name
        if tar_inner:
            write_inner_tar(package_root, archive_path)
        else:
            write_inner_zip(package_root, archive_path)
        archive_hash = hashlib.sha256(archive_path.read_bytes()).hexdigest()
        if tamper_sidecar:
            archive_hash = "0" * 64
        with zipfile.ZipFile(destination, "w", zipfile.ZIP_DEFLATED) as outer:
            outer.write(archive_path, archive_name)
            outer.writestr(f"{archive_name}.sha256", f"{archive_hash}  {archive_name}\n")
            outer.write(
                package_root / "release-manifest.json",
                f"{package_root.name}/release-manifest.json",
            )
            if unexpected_file:
                outer.writestr("unexpected.txt", "no")
    payload = destination.read_bytes()
    return payload, hashlib.sha256(payload).hexdigest()


class ReleaseArtifactTests(unittest.TestCase):
    def test_windows_zip_artifact_is_verified_without_runtime_execution(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            artifact = root / f"lawkb-windows-{COMMIT}.zip"
            payload, outer_hash = write_outer(artifact, "windows")
            result = verify_release_artifact(
                artifact,
                platform="windows",
                commit=COMMIT,
                expected_sha256=f"sha256:{outer_hash}",
                expected_size=len(payload),
                work_root=root / "work",
            )
            self.assertTrue(result["ok"])
            self.assertEqual(result["inner_archive"]["format"], ".zip")
            self.assertEqual(result["manifest"]["platform"], "windows-x86_64")
            self.assertFalse(result["windows_smoke"])
            self.assertEqual(result["portable_package"]["files"], 9)

    def test_linux_tar_gz_inner_artifact_is_verified(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            artifact = root / f"lawkb-linux-{COMMIT}.zip"
            _, outer_hash = write_outer(artifact, "linux", tar_inner=True)
            result = verify_release_artifact(
                artifact,
                platform="linux",
                commit=COMMIT,
                expected_sha256=outer_hash,
            )
            self.assertEqual(result["inner_archive"]["format"], ".tar.gz")
            self.assertEqual(result["portable_package"]["platform"], "linux-x86_64")

    def test_outer_hash_size_and_name_mismatches_fail_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            artifact = root / f"lawkb-windows-{COMMIT}.zip"
            payload, outer_hash = write_outer(artifact, "windows")
            with self.assertRaisesRegex(ArtifactVerificationError, "size mismatch"):
                verify_release_artifact(
                    artifact,
                    platform="windows",
                    commit=COMMIT,
                    expected_sha256=outer_hash,
                    expected_size=len(payload) + 1,
                )
            with self.assertRaisesRegex(ArtifactVerificationError, "SHA-256 mismatch"):
                verify_release_artifact(
                    artifact,
                    platform="windows",
                    commit=COMMIT,
                    expected_sha256="0" * 64,
                )
            with self.assertRaisesRegex(ArtifactVerificationError, "artifact name"):
                verify_release_artifact(
                    artifact,
                    platform="windows",
                    commit="b" * 40,
                    expected_sha256=outer_hash,
                )

    def test_sidecar_mismatch_and_unexpected_outer_file_fail(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            tampered = root / f"lawkb-windows-{COMMIT}.zip"
            _, tampered_hash = write_outer(tampered, "windows", tamper_sidecar=True)
            with self.assertRaisesRegex(ArtifactVerificationError, "inner archive SHA-256"):
                verify_release_artifact(
                    tampered,
                    platform="windows",
                    commit=COMMIT,
                    expected_sha256=tampered_hash,
                )
            extra = root / "extra" / f"lawkb-windows-{COMMIT}.zip"
            extra.parent.mkdir()
            _, extra_hash = write_outer(extra, "windows", unexpected_file=True)
            with self.assertRaisesRegex(ArtifactVerificationError, "unexpected file"):
                verify_release_artifact(
                    extra,
                    platform="windows",
                    commit=COMMIT,
                    expected_sha256=extra_hash,
                )

    def test_outer_path_traversal_is_rejected_before_writing(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            artifact = root / "traversal.zip"
            with zipfile.ZipFile(artifact, "w") as archive:
                archive.writestr("../escape.txt", "bad")
            with self.assertRaisesRegex(ArtifactVerificationError, "unsafe path"):
                verify_release_artifact(
                    artifact,
                    platform="windows",
                    commit=COMMIT,
                    expected_sha256=hashlib.sha256(artifact.read_bytes()).hexdigest(),
                    artifact_name=f"lawkb-windows-{COMMIT}",
                )
            self.assertFalse((root / "escape.txt").exists())

    def test_outer_symlink_and_encrypted_members_are_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            symlink = root / "symlink.zip"
            with zipfile.ZipFile(symlink, "w") as archive:
                info = zipfile.ZipInfo("link")
                info.create_system = 3
                info.external_attr = (0o120777 << 16)
                archive.writestr(info, "target")
            with self.assertRaisesRegex(ArtifactVerificationError, "link or special"):
                verify_release_artifact(
                    symlink,
                    platform="windows",
                    commit=COMMIT,
                    expected_sha256=hashlib.sha256(symlink.read_bytes()).hexdigest(),
                    artifact_name=f"lawkb-windows-{COMMIT}",
                )
            # Python cannot create encrypted members, so patch the flag in a real
            # outer artifact (both local and central headers) and assert that
            # inspection rejects it up front.
            valid = root / f"lawkb-windows-{COMMIT}.zip"
            write_outer(valid, "windows")
            raw = bytearray(valid.read_bytes())
            with zipfile.ZipFile(io.BytesIO(raw)) as archive:
                target = archive.getinfo(archive.infolist()[0].filename)
                local_offset = target.header_offset + 6
                name_length = target.filename.encode("utf-8")
            raw[local_offset] |= 1
            central_offset = raw.find(b"PK\x01\x02")
            while central_offset >= 0:
                central_name_length = int.from_bytes(
                    raw[central_offset + 28 : central_offset + 30], "little"
                )
                if raw[
                    central_offset + 46 : central_offset + 46 + central_name_length
                ] == name_length:
                    raw[central_offset + 8] |= 1
                    break
                central_offset = raw.find(b"PK\x01\x02", central_offset + 4)
            valid.write_bytes(raw)
            with self.assertRaisesRegex(ArtifactVerificationError, "encrypted member"):
                verify_release_artifact(
                    valid,
                    platform="windows",
                    commit=COMMIT,
                    expected_sha256=hashlib.sha256(raw).hexdigest(),
                )

    def test_inner_tar_link_member_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            archive_path = root / "bad.tar.gz"
            with tarfile.open(archive_path, "w:gz") as archive:
                info = tarfile.TarInfo("package/link")
                info.type = tarfile.SYMTYPE
                info.linkname = "/etc/passwd"
                archive.addfile(info)
            with self.assertRaisesRegex(ArtifactVerificationError, "link or special"):
                extract_tar_gz_safely(archive_path, root / "out", "test archive")

    def test_undeclared_inner_file_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            package_root = root / "lawkb-v0.1.0-windows-x86_64"
            write_package(package_root, "windows", extra_file=True)
            inner = root / "inner.zip"
            write_inner_zip(package_root, inner)
            outer = root / f"lawkb-windows-{COMMIT}.zip"
            inner_hash = hashlib.sha256(inner.read_bytes()).hexdigest()
            with zipfile.ZipFile(outer, "w") as archive:
                archive.write(inner, inner.name)
                archive.writestr(f"{inner.name}.sha256", f"{inner_hash}  {inner.name}\n")
                archive.write(
                    package_root / "release-manifest.json",
                    f"{package_root.name}/release-manifest.json",
                )
            with self.assertRaisesRegex(
                ArtifactVerificationError, "undeclared file"
            ):
                verify_release_artifact(
                    outer,
                    platform="windows",
                    commit=COMMIT,
                    expected_sha256=hashlib.sha256(outer.read_bytes()).hexdigest(),
                )


if __name__ == "__main__":
    unittest.main()
