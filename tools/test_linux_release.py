from __future__ import annotations

import hashlib
import io
import os
from pathlib import Path
import stat
import tarfile
import tempfile
import unittest

import build_linux_deb
import prepare_linux_release_resources as resources
import smoke_linux_release as smoke


class PrepareLinuxResourcesTests(unittest.TestCase):
    def test_embedding_manifest_is_pinned_and_complete(self) -> None:
        manifest = resources.embedding_manifest()
        self.assertEqual(manifest["id"], "BAAI/bge-small-zh-v1.5")
        self.assertEqual(manifest["dimension"], 512)
        self.assertEqual(manifest["license"], "MIT")
        files = {item["path"]: item for item in manifest["files"]}
        self.assertEqual(
            set(files),
            {
                "model.onnx",
                "config.json",
                "special_tokens_map.json",
                "tokenizer.json",
                "tokenizer_config.json",
            },
        )
        self.assertEqual(
            files["model.onnx"]["sha256"],
            "1294ea4b6331115a353d81f96b85e8c8d7fdcc284453d5b2fab5b016230aad38",
        )

    def test_download_verified_reuses_valid_file_and_rejects_bad_download(self) -> None:
        payload = b"verified resource"
        digest = hashlib.sha256(payload).hexdigest()
        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / "resource.bin"
            calls = 0

            def opener(_request: object, timeout: int = 0) -> io.BytesIO:
                nonlocal calls
                calls += 1
                self.assertEqual(timeout, 60)
                return io.BytesIO(payload)

            resources.download_verified(
                "https://example.invalid/resource",
                target,
                len(payload),
                digest,
                opener=opener,
                attempts=1,
            )
            self.assertEqual(target.read_bytes(), payload)
            resources.download_verified(
                "https://example.invalid/resource",
                target,
                len(payload),
                digest,
                opener=opener,
                attempts=1,
            )
            self.assertEqual(calls, 1)

            bad = Path(directory) / "bad.bin"
            with self.assertRaises(resources.ResourceError):
                resources.download_verified(
                    "https://example.invalid/resource",
                    bad,
                    len(payload),
                    "0" * 64,
                    opener=opener,
                    attempts=1,
                )
            self.assertFalse(bad.exists())

    def test_onnxruntime_member_extraction_uses_regular_library(self) -> None:
        payload = b"elf-onnxruntime-library"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            archive = root / "runtime.tgz"
            with tarfile.open(archive, "w:gz") as bundle:
                info = tarfile.TarInfo(
                    f"onnxruntime-linux-x64-1.31.0/lib/libonnxruntime.so.{resources.ORT_VERSION}"
                )
                info.size = len(payload)
                info.mode = 0o755
                bundle.addfile(info, io.BytesIO(payload))
                link = tarfile.TarInfo(
                    "onnxruntime-linux-x64-1.31.0/lib/libonnxruntime.so"
                )
                link.type = tarfile.SYMTYPE
                link.linkname = "libonnxruntime.so.1.31.0"
                bundle.addfile(link)

            destination = root / "libonnxruntime.so"
            resources.extract_onnxruntime_member(archive, destination)
            self.assertEqual(destination.read_bytes(), payload)
            self.assertTrue(destination.is_file())
            self.assertFalse(destination.is_symlink())


class DebianStagingTests(unittest.TestCase):
    def _fixture_package(self, root: Path) -> Path:
        package = root / "package"
        for relative, payload in {
            "bin/lawkb-cli": b"cli",
            "bin/lawkb-worker": b"worker",
            "bin/lawkb-desktop": b"desktop",
            "bin/libonnxruntime.so": b"ort",
            "config/evidence-policy.json": b"{}\n",
            "models/embedding/embedding-pack.json": b"{}\n",
            "release-manifest.json": b"{}\n",
            "verify-package.py": b"# verifier\n",
        }.items():
            path = package / relative
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(payload)
        return package

    def test_debian_version_uses_tilde_for_semver_prerelease(self) -> None:
        self.assertEqual(
            build_linux_deb.debian_version("0.1.0-acceptance.1"),
            "0.1.0~acceptance.1",
        )
        with self.assertRaises(build_linux_deb.DebianPackageError):
            build_linux_deb.debian_version("not a version")

    @unittest.skipIf(
        os.name == "nt",
        "Debian staging uses POSIX symlinks; this test runs on the Linux CI runner",
    )
    def test_staging_contains_launchers_desktop_entry_and_control(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            package = self._fixture_package(root)
            icon = root / "lawkb.svg"
            icon.write_text("<svg/>", encoding="utf-8")
            staging = root / "stage"
            build_linux_deb.stage_debian_package(
                package, staging, "0.1.0-linux-acceptance.1", icon
            )

            installed = staging / "usr" / "lib" / "lawkb"
            self.assertEqual(installed.joinpath("bin/lawkb-cli").read_bytes(), b"cli")
            self.assertEqual(
                stat.S_IMODE(installed.joinpath("bin/lawkb-desktop").stat().st_mode),
                0o755,
            )
            launcher = staging / "usr" / "bin" / "lawkb"
            self.assertTrue(launcher.is_symlink())
            self.assertEqual(
                launcher.readlink().as_posix(), "../lib/lawkb/bin/lawkb-cli"
            )
            desktop = staging / "usr/share/applications/lawkb.desktop"
            self.assertIn("Exec=/usr/bin/lawkb-desktop", desktop.read_text())
            control = staging / "DEBIAN" / "control"
            text = control.read_text()
            self.assertIn("Package: lawkb", text)
            self.assertIn("Version: 0.1.0~linux~acceptance.1", text)
            self.assertIn("Architecture: amd64", text)
            self.assertIn("libvulkan1", text)
            self.assertTrue(
                staging.joinpath("usr/share/icons/hicolor/scalable/apps/lawkb.svg").is_file()
            )

    def test_tree_digest_changes_when_payload_changes(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            target = root / "tree"
            target.mkdir()
            (target / "one").write_bytes(b"one")
            first = build_linux_deb.tree_sha256(target)
            (target / "one").write_bytes(b"two")
            second = build_linux_deb.tree_sha256(target)
            self.assertNotEqual(first, second)


class SmokeLinuxReleaseTests(unittest.TestCase):
    def test_clean_environment_contains_no_development_overrides(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            env = smoke.clean_environment(Path(directory))
            self.assertEqual(env["PATH"], "/usr/bin:/bin")
            for key in (
                "ORT_DYLIB_PATH",
                "LAWKB_WORKER_BIN",
                "LAWKB_EMBEDDING_PACK",
                "PYTHONPATH",
                "CARGO_HOME",
            ):
                self.assertNotIn(key, env)
            if os.name != "nt":
                self.assertEqual(
                    stat.S_IMODE(Path(env["XDG_RUNTIME_DIR"]).stat().st_mode), 0o700
                )

    def test_safe_extract_accepts_one_root_and_rejects_links(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            archive = root / "portable.tar.gz"
            with tarfile.open(archive, "w:gz") as bundle:
                info = tarfile.TarInfo("lawkb-v0.1.0-linux-x86_64/README.md")
                payload = b"safe"
                info.size = len(payload)
                bundle.addfile(info, io.BytesIO(payload))
                executable = tarfile.TarInfo("lawkb-v0.1.0-linux-x86_64/bin/tool")
                executable.size = len(payload)
                executable.mode = 0o755
                bundle.addfile(executable, io.BytesIO(payload))
            package = smoke.safe_extract_tar(archive, root / "extract")
            self.assertEqual((package / "README.md").read_bytes(), b"safe")
            if os.name != "nt":
                self.assertTrue(os.access(package / "bin/tool", os.X_OK))

            linked = root / "linked.tar.gz"
            with tarfile.open(linked, "w:gz") as bundle:
                info = tarfile.TarInfo("lawkb-v0.1.0-linux-x86_64/link")
                info.type = tarfile.SYMTYPE
                info.linkname = "../../outside"
                bundle.addfile(info)
            with self.assertRaises(smoke.SmokeError):
                smoke.safe_extract_tar(linked, root / "linked-extract")

    def test_sidecar_verification_detects_tampering(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            artifact = root / "artifact.tar.gz"
            artifact.write_bytes(b"artifact")
            digest = hashlib.sha256(b"artifact").hexdigest()
            artifact.with_name(f"{artifact.name}.sha256").write_text(
                f"{digest}  {artifact.name}\n", encoding="utf-8"
            )
            summary = smoke.verify_sidecar(artifact)
            self.assertTrue(summary["sidecar_verified"])
            artifact.write_bytes(b"tampered")
            with self.assertRaises(smoke.SmokeError):
                smoke.verify_sidecar(artifact)


class LinuxWorkflowTests(unittest.TestCase):
    def test_workflow_builds_verifies_and_smokes_official_assets(self) -> None:
        repo = Path(__file__).resolve().parent.parent
        workflow = (repo / ".github/workflows/linux-official-package.yml").read_text(
            encoding="utf-8"
        )
        for expected in (
            "workflow_dispatch:",
            "feature/linux-official-package",
            "timeout-minutes: 240",
            "prepare_linux_release_resources.py",
            "package-linux-official.sh",
            "smoke_linux_release.py",
            "xvfb",
            "dist/*.deb",
            "Upload Linux official packages",
        ):
            self.assertIn(expected, workflow)
        self.assertNotIn("contents: write", workflow)

    def test_official_packager_requires_worker_bge_feature(self) -> None:
        repo = Path(__file__).resolve().parent.parent
        source = (repo / "tools/package_linux_official.py").read_text(encoding="utf-8")
        self.assertIn('"--features",\n            "fastembed-embeddings"', source)
        self.assertIn('"--features",\n            "gpui-ui"', source)


if __name__ == "__main__":
    unittest.main()
