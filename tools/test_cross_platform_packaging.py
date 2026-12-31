#!/usr/bin/env python3
"""Tests for cross-platform offline package assembly and verification."""

from __future__ import annotations

import hashlib
import contextlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock
import zipfile


REPO = Path(__file__).resolve().parents[1]
PACKAGE_TOOL = REPO / "tools" / "package_release.py"
VERIFY_TOOL = REPO / "tools" / "verify_release_package.py"
sys.path.insert(0, str(REPO / "tools"))

from check_release_manifest import validate_manifest
import package_release
from verify_release_package import VerificationError, verify_package
import io
import build_linux_deb
import package_macos_app_dmg
import plistlib


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    digest.update(path.read_bytes())
    return digest.hexdigest()


def write_file(path: Path, payload: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(payload)


def run_package(
    *arguments: str,
    cwd: Path,
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(PACKAGE_TOOL), *arguments],
        cwd=cwd,
        check=False,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )


def verify(package_dir: Path, *extra: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [
            sys.executable,
            str(package_dir / "verify-package.py"),
            str(package_dir),
            *extra,
        ],
        check=False,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )


class CrossPlatformPackagingTests(unittest.TestCase):
    def test_windows_gpui_shader_compiler(self):
        for compiler in ("dxc", r"C:\tools\DXC.EXE", "sdk/x64/dxc.exe"):
            with self.subTest(compiler=compiler), self.assertRaisesRegex(
                package_release.PackagingError, "fxc.exe"
            ):
                package_release.check_windows_fxc({"GPUI_FXC_PATH": compiler})
        for env in ({}, {"GPUI_FXC_PATH": "sdk/x64/fxc.exe"}):
            expected = env.copy()
            package_release.check_windows_fxc(env)
            self.assertEqual(env, expected)

    @mock.patch("package_release.subprocess.run")
    def test_embedding_pack_build_enables_fastembed_worker(self, run) -> None:
        args = SimpleNamespace(
            profile="release",
            platform="macos",
            embedding_pack=Path("embedding-pack"),
        )
        package_release.build_binaries(Path("repo"), args, {})
        commands = [call.args[0] for call in run.call_args_list]
        self.assertEqual(
            commands[0],
            ["cargo", "build", "-p", "lawkb-cli", "--release"],
        )
        self.assertEqual(
            commands[1],
            [
                "cargo",
                "build",
                "-p",
                "lawkb-worker",
                "--release",
                "--features",
                "fastembed-embeddings",
            ],
        )
        self.assertEqual(
            commands[2],
            [
                "cargo",
                "build",
                "-p",
                "lawkb-desktop",
                "--features",
                "gpui-ui",
                "--release",
            ],
        )

    @mock.patch("package_release.subprocess.run")
    def test_cli_split_build_does_not_build_desktop_or_gpui(self, run):
        package_release.build_binaries(Path("repo"), SimpleNamespace(
            product="cli", profile="debug", platform="windows", embedding_pack=Path("pack")
        ), {})
        self.assertEqual([call.args[0] for call in run.call_args_list], [
            ["cargo","build","-p","lawkb-cli"],
            ["cargo","build","-p","lawkb-worker","--features","fastembed-embeddings"],
        ])

    @mock.patch("package_release.subprocess.run")
    def test_windows_release_codegen_for_split_products(self, run):
        key = "CARGO_PROFILE_RELEASE_CODEGEN_UNITS"
        for platform, profile, override, expected in (
            ("windows", "release", None, "1"),
            ("windows", "release", "8", "8"),
            ("windows", "debug", None, None),
            ("linux", "release", None, None),
            ("macos", "release", None, None),
        ):
            for product in ("desktop", "cli"):
                with self.subTest(platform=platform, profile=profile, product=product, override=override):
                    run.reset_mock()
                    env = {"CARGO_TARGET_DIR": "target", "GPUI_FXC_PATH": "fxc.exe"}
                    if override is not None:
                        env[key] = override
                    args = SimpleNamespace(
                        product=product, profile=profile, platform=platform,
                        candidate=profile == "release", embedding_pack=Path("pack"),
                    )
                    package_release.build_binaries(Path("repo"), args, env)
                    self.assertEqual(env.get(key), override)
                    self.assertEqual(run.call_count, 2)
                    for call in run.call_args_list:
                        self.assertEqual(call.kwargs["env"].get(key), expected)
                        self.assertEqual(call.kwargs["env"]["CARGO_TARGET_DIR"], "target")

    def test_internal_candidate_is_pinned_and_cannot_pass_release(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            pack, ort = self.make_embedding_inputs(root, "linux")
            target = root / "target"
            version = package_release.workspace_version(REPO)
            for product in ("cli", "desktop"):
                args = ["package_release.py", "--candidate", "--product", product,
                        "--embedding-pack", str(pack), "--onnx-runtime-lib", str(ort),
                        "--output-root", str(root / "dist")]
                for name in (product, "worker"):
                    write_file(target / "release" / f"lawkb-{name}", name.encode())
                with (mock.patch.object(sys, "argv", args),
                      mock.patch.dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_BUILD_TARGET=""),
                      mock.patch.object(package_release, "detect_platform", return_value="linux"),
                      mock.patch.object(package_release, "detect_arch", return_value="x86_64"),
                      mock.patch.object(package_release, "candidate_commit", return_value="a" * 40),
                      mock.patch.object(package_release.subprocess, "run") as run,
                      contextlib.redirect_stdout(io.StringIO())):
                    self.assertEqual(package_release.main(), 0)
                builds = [c.args[0] for c in run.call_args_list if c.args[0][0] == "cargo"]
                self.assertEqual(len(builds), 2)
                self.assertTrue(all("--locked" in cmd and "--release" in cmd for cmd in builds))
                package = root / "dist" / f"lawkb-{product}-v{version}-linux-x86_64"
                verify_package(package, mode="candidate")
                manifest = package / "release-manifest.json"
                data = json.loads(manifest.read_bytes())
                self.assertEqual(data["package"]["source_commit"], "a" * 40)
                for mode in ("development", "portable", "community", "release"):
                    with self.assertRaises(VerificationError):
                        verify_package(package, mode=mode)
                for key, bad in (("source_commit", "unknown"), ("profile", "debug"),
                                 ("version", "1.2.3"), ("distribution_channel", "development-split")):
                    altered = dict(data, package={**data["package"], key: bad})
                    manifest.write_text(json.dumps(altered), encoding="utf8")
                    with self.assertRaises(VerificationError):
                        verify_package(package, mode="candidate")
                import hashlib

                portable = json.loads(json.dumps(data))
                portable["package"].update(distribution_channel="portable-split",
                                           distribution_policy="unsigned-portable-v1",
                                           candidate_sha256="b" * 64)
                portable["portable_sha256"] = {
                    path.relative_to(package).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
                    for path in package.rglob("*") if path.is_file() and path != manifest
                }
                manifest.write_text(json.dumps(portable), encoding="utf8")
                with self.assertRaisesRegex(VerificationError, "release decisions"):
                    verify_package(package, mode="portable")
                for item in portable["unresolved_release_inputs"]:
                    if item["blocking_release"] or item["status"] == "pending":
                        item.update(status="resolved", blocking_release=False, reason="test decision")
                manifest.write_text(json.dumps(portable), encoding="utf8")
                verify_package(package, mode="portable")
                with self.assertRaises(VerificationError):
                    verify_package(package, mode="release")
                portable["portable_sha256"]["README.md"] = "0" * 64
                manifest.write_text(json.dumps(portable), encoding="utf8")
                with self.assertRaisesRegex(VerificationError, "digest mismatch"):
                    verify_package(package, mode="portable")
                data["unresolved_release_inputs"] = []
                manifest.write_text(json.dumps(data), encoding="utf8")
                with self.assertRaisesRegex(VerificationError, "pending release gate"):
                    verify_package(package, mode="candidate")

    def test_candidate_rejects_unsafe_build_inputs(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            pack, ort = self.make_embedding_inputs(root, "linux")
            args = ["--candidate", "--product", "cli", "--embedding-pack", str(pack),
                    "--onnx-runtime-lib", str(ort), "--output-root", str(root / "dist")]
            for extra, message in ((["--skip-build"], "release build"),
                                   (["--profile", "debug"], "release build"),
                                   (["--cli", str(ort)], "prebuilt"),
                                   (["--version", "9.0.0"], "match the workspace")):
                result = run_package(*args, *extra, cwd=root)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)
            self.assertFalse((root / "dist").exists())

    def test_split_products_have_isolated_payloads_on_three_platforms(self):
        for platform in ("windows", "linux", "macos"):
            with self.subTest(platform=platform), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                cli, worker, desktop = self.make_binaries(root)
                pack, ort = self.make_embedding_inputs(root, platform)
                suffix = ".exe" if platform == "windows" else ""
                packages = {}
                for product, binary in (("cli",cli),("desktop",desktop)):
                    args=["--platform",platform,"--arch","x86_64","--version","0.1.0",
                          "--product",product,"--profile","debug","--skip-build","--do-not-archive",
                          "--output-root",str(root/"dist"),"--"+product,str(binary),
                          "--worker",str(worker),"--embedding-pack",str(pack),"--onnx-runtime-lib",str(ort)]
                    result=run_package(*args,cwd=root)
                    self.assertEqual(result.returncode,0,result.stderr)
                    package=root/"dist"/f"lawkb-{product}-v0.1.0-{platform}-x86_64"
                    packages[product]=package
                    self.assertTrue((package/"bin"/f"lawkb-{product}{suffix}").is_file())
                    other="desktop" if product=="cli" else "cli"
                    self.assertFalse((package/"bin"/f"lawkb-{other}{suffix}").exists())
                    self.assertEqual((package/"bin"/f"lawkb-worker{suffix}").read_bytes(),worker.read_bytes())
                    self.assertTrue((package/"bin"/ort.name).is_file())
                    self.assertEqual(verify(package).returncode,0)
                    self.assertNotEqual(verify(package,"--mode","release").returncode,0)
                    self.assertNotEqual(run_package(*args,cwd=root).returncode,0)
                    self.assertEqual(verify(package).returncode,0)
                if platform=="macos":
                    staged=package_macos_app_dmg.create_split_app_bundle(packages["desktop"],root/"mac-app")
                    app=staged["app"]
                    info=plistlib.loads((app/"Contents"/"Info.plist").read_bytes())
                    self.assertEqual(info["CFBundleIconFile"],"LawKB.icns")
                    self.assertEqual(info["CFBundleIdentifier"],package_macos_app_dmg.BUNDLE_IDENTIFIER+".desktop")
                    self.assertFalse((app/"Contents"/"MacOS"/"lawkb-cli").exists())
                    self.assertEqual((app/"Contents"/"Resources"/"LawKB.icns").read_bytes(),
                                     (REPO/"assets"/"brand"/"lawkb.icns").read_bytes())
                    self.assertTrue((app/"Contents"/"MacOS"/"lawkb-product.json").is_file())
                    self.assertFalse(staged["signed"])
                if platform=="linux":
                    # Windows fixture verifies planned symlink targets without requiring Windows
                    # Developer Mode; Linux runs native symlinks.
                    links={}
                    def record_link(path,target,*args,**kwargs):
                        links[path.name]=target
                        path.write_text(target,encoding="utf8")
                    with mock.patch.object(Path,"symlink_to",record_link) if os.name=="nt" else contextlib.nullcontext():
                        for product in ("cli","desktop"):
                            staging=build_linux_deb.stage_split_debian_product(packages[product],root/f"deb-{product}")
                            control=(staging/"DEBIAN"/"control").read_text(encoding="utf8")
                            self.assertIn(f"Package: lawkb-{product}",control)
                            self.assertIn("Conflicts: lawkb",control)
                            self.assertTrue((staging/"usr"/"lib"/f"lawkb-{product}"/"bin"/"lawkb-worker").exists())
                            if product=="desktop":
                                icon=staging/"usr"/"share"/"icons"/"hicolor"/"scalable"/"apps"/"lawkb-desktop.svg"
                                self.assertEqual(icon.read_bytes(),(REPO/"release"/"lawkb.svg").read_bytes())
                                self.assertIn("Icon=lawkb-desktop",(staging/"usr"/"share"/"applications"/"lawkb-desktop.desktop").read_text(encoding="utf8"))
                            else:
                                self.assertNotIn("libvulkan1",control)
                                self.assertFalse((staging/"usr"/"share"/"applications").exists())
                                self.assertFalse((staging/"usr"/"bin"/"lawkb-desktop").exists())
                    if os.name=="nt":
                        self.assertEqual(links,{"lawkb":"../lib/lawkb-cli/bin/lawkb-cli",
                                                "lawkb-desktop":"../lib/lawkb-desktop/bin/lawkb-desktop"})
                # Simulated removal of one independent root cannot remove or break the other.
                shutil.rmtree(packages["desktop"])
                self.assertEqual(verify(packages["cli"]).returncode,0)
                stolen=packages["cli"]/"bin"/f"lawkb-desktop{suffix}"
                write_file(stolen,b"foreign")
                self.assertNotEqual(verify(packages["cli"]).returncode,0)
                stolen.unlink()
                (packages["cli"]/"bin"/ort.name).unlink()
                self.assertNotEqual(verify(packages["cli"]).returncode,0)

    def test_split_assembly_rejects_missing_runtime_other_binary_and_publishing(self):
        with tempfile.TemporaryDirectory() as raw:
            root=Path(raw)
            cli,worker,desktop=self.make_binaries(root)
            pack,ort=self.make_embedding_inputs(root,"windows")
            common=["--platform","windows","--arch","x86_64","--product","cli","--skip-build",
                    "--output-root",str(root/"dist"),"--cli",str(cli),"--worker",str(worker)]
            for more in (
                [],
                ["--embedding-pack",str(pack),"--onnx-runtime-lib",str(ort),"--desktop",str(desktop)],
                ["--embedding-pack",str(pack),"--onnx-runtime-lib",str(ort),"--require-signed"],
            ):
                self.assertNotEqual(run_package(*common,*more,cwd=root).returncode,0)
            self.assertFalse((root/"dist").exists())

    def make_binaries(self, root: Path) -> tuple[Path, Path, Path]:
        cli = root / "inputs" / "cli.bin"
        worker = root / "inputs" / "worker.bin"
        desktop = root / "inputs" / "desktop.bin"
        write_file(cli, b"dummy-lawkb-cli")
        write_file(worker, b"dummy-lawkb-worker")
        write_file(desktop, b"dummy-lawkb-desktop")
        return cli, worker, desktop

    def package_default(
        self,
        root: Path,
        platform: str,
        *,
        arch: str = "x86_64",
        extra: list[str] | None = None,
    ) -> tuple[Path, dict]:
        cli, worker, desktop = self.make_binaries(root)
        output = root / "dist"
        arguments = [
            "--platform",
            platform,
            "--arch",
            arch,
            "--version",
            "0.1.0",
            "--profile",
            "debug",
            "--skip-build",
            "--output-root",
            str(output),
            "--cli",
            str(cli),
            "--worker",
            str(worker),
            "--desktop",
            str(desktop),
        ]
        if extra:
            arguments.extend(extra)
        completed = run_package(*arguments, cwd=root)
        self.assertEqual(
            completed.returncode,
            0,
            msg=f"stdout={completed.stdout}\nstderr={completed.stderr}",
        )
        package_dir = output / f"lawkb-v0.1.0-{platform}-{arch}"
        manifest = json.loads(
            (package_dir / "release-manifest.json").read_text(encoding="utf-8")
        )
        return package_dir, manifest

    def make_embedding_inputs(
        self,
        root: Path,
        platform: str,
    ) -> tuple[Path, Path]:
        pack = root / "embedding-pack"
        write_file(pack / "model.onnx", b"dummy-onnx-model")
        write_file(pack / "tokenizer.json", b"dummy-tokenizer")
        manifest = {
            "format_version": 1,
            "id": "smoke/embedding",
            "version": "1.0.0",
            "dimension": 2,
            "max_input_tokens": 32,
            "preprocessing": "smoke",
            "runtime": "smoke-runtime",
            "license": "MIT",
            "files": [
                {
                    "path": "model.onnx",
                    "sha256": sha256(pack / "model.onnx"),
                    "size": (pack / "model.onnx").stat().st_size,
                },
                {
                    "path": "tokenizer.json",
                    "sha256": sha256(pack / "tokenizer.json"),
                    "size": (pack / "tokenizer.json").stat().st_size,
                },
            ],
        }
        write_file(
            pack / "embedding-pack.json",
            (json.dumps(manifest, indent=2) + "\n").encode(),
        )
        onnx_names = {
            "windows": "onnxruntime.dll",
            "linux": "libonnxruntime.so",
            "macos": "libonnxruntime.dylib",
        }
        onnx = root / "runtime" / onnx_names[platform]
        write_file(onnx, b"dummy-onnx-runtime")
        return pack, onnx

    def make_embedded_inputs(
        self,
        root: Path,
        platform: str,
    ) -> tuple[Path, Path, Path, Path]:
        model = root / "models" / "tiny.gguf"
        write_file(model, b"GGUF-smoke")
        sidecar = {
            "format_version": 1,
            "model_id": "smoke/tiny",
            "file": model.name,
            "sha256": sha256(model),
            "size_bytes": model.stat().st_size,
            "license": "MIT",
            "context_size": 512,
            "max_tokens": 16,
            "quantization": "Q4_K_M",
        }
        model_manifest = Path(f"{model}.manifest.json")
        write_file(
            model_manifest,
            (json.dumps(sidecar, indent=2) + "\n").encode(),
        )
        worker = root / "inputs" / "embedded-worker.bin"
        write_file(worker, b"dummy-embedded-worker")
        runtime = root / "embedded-runtime"
        runtime.mkdir()
        names = {
            "windows": ("ggml-base.dll", "libllama.dll"),
            "linux": ("libggml.so", "libllama.so"),
            "macos": ("libggml.dylib", "libllama.dylib"),
        }[platform]
        for index, name in enumerate(names):
            write_file(runtime / name, f"dummy-runtime-{index}".encode())
        return model, model_manifest, worker, runtime

    def test_default_package_layout_and_archives_for_all_platforms(self) -> None:
        for platform_name, arch, suffix in [
            ("windows", "x86_64", ".zip"),
            ("linux", "x86_64", ".tar.gz"),
            ("macos", "arm64", ".tar.gz"),
        ]:
            with self.subTest(platform=platform_name), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                package_dir, manifest = self.package_default(
                    root,
                    platform_name,
                    arch=arch,
                )
                self.assertEqual(
                    manifest["package"]["platform"],
                    f"{platform_name}-{arch}",
                )
                self.assertFalse(manifest["package"]["signed"])
                self.assertEqual(manifest["package"]["signature_status"], "unsigned")
                self.assertEqual(
                    manifest["package"]["notarization_status"],
                    "not-run" if platform_name == "macos" else "not-applicable",
                )
                binary_suffix = ".exe" if platform_name == "windows" else ""
                for component in manifest["components"]:
                    if component["id"] in {
                        "lawkb-cli",
                        "lawkb-worker",
                        "lawkb-desktop",
                    }:
                        self.assertEqual(
                            component["artifact"],
                            f"bin/{component['id']}{binary_suffix}",
                        )
                        self.assertEqual(component["license"], "MIT")
                archive = root / "dist" / f"{package_dir.name}{suffix}"
                self.assertTrue(archive.is_file())
                sidecar = root / "dist" / f"{archive.name}.sha256"
                self.assertEqual(
                    sidecar.read_text(encoding="ascii").split()[0],
                    sha256(archive),
                )
                if platform_name == "windows":
                    with zipfile.ZipFile(archive) as output:
                        names = output.namelist()
                else:
                    with tarfile.open(archive, "r:gz") as output:
                        names = output.getnames()
                self.assertIn(
                    f"{package_dir.name}/bin/lawkb-cli{binary_suffix}",
                    names,
                )
                self.assertIn(
                    f"{package_dir.name}/config/evidence-policy.json",
                    names,
                )
                components = {
                    item["id"]: item for item in manifest["components"]
                }
                self.assertEqual(
                    components["evidence-policy"]["artifact"],
                    "config/evidence-policy.json",
                )
                self.assertEqual(
                    components["evidence-policy"]["kind"], "configuration"
                )
                self.assertEqual(components["evidence-policy"]["license"], "MIT")
                self.assertFalse(any(".." in Path(name).parts for name in names))
                checked = verify(package_dir)
                self.assertEqual(
                    checked.returncode,
                    0,
                    msg=checked.stdout + checked.stderr,
                )
                errors, _warnings = validate_manifest(
                    manifest,
                    root=package_dir,
                    mode="development",
                )
                self.assertEqual(errors, [])

    def test_community_release_policy_is_platform_specific(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            windows, manifest = self.package_default(root, "windows")
            package = manifest["package"]
            self.assertEqual(package["distribution_policy"], "community-self-signed-v1")
            self.assertEqual(package["release_artifact"], "portable-zip")
            self.assertEqual(package["artifact_signing"], "none")
            signing_gap = next(
                item
                for item in manifest["unresolved_release_inputs"]
                if item["id"] == "windows-code-signing"
            )
            self.assertEqual(signing_gap["status"], "resolved")
            self.assertFalse(signing_gap["blocking_release"])
            checked = verify(windows, "--mode", "community")
            self.assertEqual(checked.returncode, 0, msg=checked.stderr)

        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            unsigned_linux, _manifest = self.package_default(root, "linux")
            rejected = verify(unsigned_linux, "--mode", "community")
            self.assertNotEqual(rejected.returncode, 0)
            self.assertIn("OpenPGP detached signatures", rejected.stderr)

        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            signed_linux, manifest = self.package_default(
                root,
                "linux",
                extra=["--linux-external-self-signed"],
            )
            self.assertEqual(
                manifest["package"]["artifact_signing"],
                "self-signed-openpgp-detached",
            )
            signing_gap = next(
                item
                for item in manifest["unresolved_release_inputs"]
                if item["id"] == "linux-code-signing"
            )
            self.assertEqual(signing_gap["status"], "resolved")
            self.assertFalse(signing_gap["blocking_release"])
            checked = verify(signed_linux, "--mode", "community")
            self.assertEqual(checked.returncode, 0, msg=checked.stderr)

        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            unsigned_macos, _manifest = self.package_default(
                root, "macos", arch="arm64"
            )
            rejected = verify(unsigned_macos, "--mode", "community")
            self.assertNotEqual(rejected.returncode, 0)
            self.assertIn("self-signed codesign evidence", rejected.stderr)

    def test_optional_embedding_pack_and_tamper_rejection(self) -> None:
        for platform_name, arch in [
            ("windows", "x86_64"),
            ("linux", "x86_64"),
            ("macos", "arm64"),
        ]:
            with self.subTest(platform=platform_name), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                pack, onnx = self.make_embedding_inputs(root, platform_name)
                package_dir, manifest = self.package_default(
                    root,
                    platform_name,
                    arch=arch,
                    extra=[
                        "--embedding-pack",
                        str(pack),
                        "--onnx-runtime-lib",
                        str(onnx),
                    ],
                )
                self.assertTrue(manifest["package"]["optional_resources"]["onnx_runtime"])
                components = {item["id"]: item for item in manifest["components"]}
                self.assertIn("semantic-embedding-pack", components)
                self.assertIn("onnxruntime-cpu", components)
                self.assertEqual(len(components["semantic-embedding-pack"]["files"]), 2)
                model_file = package_dir / "models" / "embedding" / "model.onnx"
                original = model_file.read_bytes()
                model_file.write_bytes(original + b"tamper")
                failed = verify(package_dir)
                self.assertNotEqual(failed.returncode, 0)
                self.assertIn("mismatch", (failed.stdout + failed.stderr).lower())

    def test_embedded_model_and_runtime_for_all_platforms(self) -> None:
        for platform_name, arch in [
            ("windows", "x86_64"),
            ("linux", "x86_64"),
            ("macos", "arm64"),
        ]:
            with self.subTest(platform=platform_name), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                model, manifest_path, worker, runtime = self.make_embedded_inputs(
                    root,
                    platform_name,
                )
                package_dir, manifest = self.package_default(
                    root,
                    platform_name,
                    arch=arch,
                    extra=[
                        "--embedded-model",
                        str(model),
                        "--embedded-model-manifest",
                        str(manifest_path),
                        "--embedded-worker",
                        str(worker),
                        "--embedded-runtime-dir",
                        str(runtime),
                    ],
                )
                components = {item["id"]: item for item in manifest["components"]}
                self.assertIn("embedded-generation-model", components)
                self.assertIn("embedded-llama-runtime", components)
                self.assertTrue(
                    manifest["package"]["optional_resources"][
                        "embedded_generation_model"
                    ]
                )
                self.assertEqual(
                    components["lawkb-worker"]["size"],
                    worker.stat().st_size,
                )
                checked = verify(package_dir)
                self.assertEqual(checked.returncode, 0, msg=checked.stderr)

    def test_tamper_and_undeclared_model_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            package_dir, _manifest = self.package_default(root, "linux")
            cli = package_dir / "bin" / "lawkb-cli"
            cli.write_bytes(cli.read_bytes() + b"tamper")
            tampered = verify(package_dir)
            self.assertNotEqual(tampered.returncode, 0)

            package_dir, _manifest = self.package_default(
                root / "second",
                "linux",
            )
            extra = package_dir / "models" / "smuggled.onnx"
            write_file(extra, b"undeclared-model")
            injected = verify(package_dir)
            self.assertNotEqual(injected.returncode, 0)
            self.assertIn("undeclared", (injected.stdout + injected.stderr).lower())

            package_dir, _manifest = self.package_default(
                root / "config-tamper",
                "linux",
            )
            policy = package_dir / "config" / "evidence-policy.json"
            policy.write_text(
                policy.read_text(encoding="utf-8") + "\n",
                encoding="utf-8",
            )
            tampered_policy = verify(package_dir)
            self.assertNotEqual(tampered_policy.returncode, 0)
            self.assertIn(
                "mismatch",
                (tampered_policy.stdout + tampered_policy.stderr).lower(),
            )
            policy.unlink()
            missing_policy = verify(package_dir)
            self.assertNotEqual(missing_policy.returncode, 0)
            self.assertIn(
                "missing",
                (missing_policy.stdout + missing_policy.stderr).lower(),
            )

    def test_windows_powershell_verifier_is_accepted_but_a_verifier_is_required(self):
        with tempfile.TemporaryDirectory() as raw:
            package_dir, _manifest = self.package_default(Path(raw), "windows")
            python_verifier = package_dir / "verify-package.py"
            powershell_verifier = package_dir / "verify-package.ps1"
            python_verifier.rename(powershell_verifier)
            checked = subprocess.run(
                [sys.executable, str(VERIFY_TOOL), str(package_dir)],
                check=False,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            self.assertEqual(checked.returncode, 0, msg=checked.stderr)

            powershell_verifier.unlink()
            missing = subprocess.run(
                [sys.executable, str(VERIFY_TOOL), str(package_dir)],
                check=False,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            self.assertNotEqual(missing.returncode, 0)
            self.assertIn(
                "verify-package.py or verify-package.ps1",
                (missing.stdout + missing.stderr).lower(),
            )

    def test_signing_and_notarization_hooks_without_secret_output(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            cli, worker, desktop = self.make_binaries(root)
            hook = root / "hook.py"
            hook.write_text(
                "import pathlib, sys\n"
                "log = pathlib.Path(sys.argv[1])\n"
                "with log.open('a', encoding='utf-8') as stream:\n"
                "    for item in sys.argv[2:]:\n"
                "        stream.write(item + '\\n')\n",
                encoding="utf-8",
            )
            sign_log = root / "sign.log"
            notary_log = root / "notary.log"
            completed = run_package(
                "--platform",
                "macos",
                "--arch",
                "arm64",
                "--version",
                "0.1.0",
                "--profile",
                "debug",
                "--skip-build",
                "--output-root",
                str(root / "dist"),
                "--cli",
                str(cli),
                "--worker",
                str(worker),
                "--desktop",
                str(desktop),
                "--sign-command",
                sys.executable,
                "--sign-arg",
                str(hook),
                "--sign-arg",
                str(sign_log),
                "--notarize-command",
                sys.executable,
                "--notarize-arg",
                str(hook),
                "--notarize-arg",
                str(notary_log),
                "--require-signed",
                "--require-notarized",
                cwd=root,
            )
            self.assertEqual(completed.returncode, 0, msg=completed.stderr)
            package_dir = root / "dist" / "lawkb-v0.1.0-macos-arm64"
            manifest = json.loads(
                (package_dir / "release-manifest.json").read_text(encoding="utf-8")
            )
            self.assertTrue(manifest["package"]["signed"])
            self.assertEqual(manifest["package"]["signature_status"], "signed-hook")
            self.assertEqual(
                manifest["package"]["notarization_status"],
                "hook-configured-post-archive",
            )
            signed_targets = sign_log.read_text(encoding="utf-8").splitlines()
            self.assertEqual(len(signed_targets), 3)
            self.assertTrue(all(Path(item).is_file() for item in signed_targets))
            archive = root / "dist" / "lawkb-v0.1.0-macos-arm64.tar.gz"
            attestation = root / "dist" / f"{archive.name}.notarization.json"
            payload = json.loads(attestation.read_text(encoding="utf-8"))
            self.assertEqual(payload["status"], "hook-succeeded")
            self.assertEqual(payload["archive_sha256"], sha256(archive))
            self.assertEqual(
                Path(notary_log.read_text(encoding="utf-8").strip()).resolve(),
                archive.resolve(),
            )
            checked = verify(package_dir, "--require-signed")
            self.assertEqual(checked.returncode, 0, msg=checked.stderr)

    def test_unsafe_pack_path_and_failed_hook_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            pack, onnx = self.make_embedding_inputs(root, "linux")
            pack_manifest_path = pack / "embedding-pack.json"
            pack_manifest = json.loads(pack_manifest_path.read_text(encoding="utf-8"))
            pack_manifest["files"][0]["path"] = "../escape.onnx"
            pack_manifest_path.write_text(
                json.dumps(pack_manifest, indent=2) + "\n",
                encoding="utf-8",
            )
            cli, worker, desktop = self.make_binaries(root)
            failed_pack = run_package(
                "--platform",
                "linux",
                "--arch",
                "x86_64",
                "--version",
                "0.1.0",
                "--profile",
                "debug",
                "--skip-build",
                "--output-root",
                str(root / "dist"),
                "--cli",
                str(cli),
                "--worker",
                str(worker),
                "--desktop",
                str(desktop),
                "--embedding-pack",
                str(pack),
                "--onnx-runtime-lib",
                str(onnx),
                cwd=root,
            )
            self.assertNotEqual(failed_pack.returncode, 0)
            self.assertIn("unsafe", failed_pack.stderr.lower())

            failing_hook = root / "fail-hook.py"
            failing_hook.write_text(
                "import sys\n"
                "print('SECRET_SHOULD_NOT_LEAK')\n"
                "print('SECRET_SHOULD_NOT_LEAK', file=sys.stderr)\n"
                "raise SystemExit(3)\n",
                encoding="utf-8",
            )
            failed_sign = run_package(
                "--platform",
                "linux",
                "--arch",
                "x86_64",
                "--version",
                "0.1.0",
                "--profile",
                "debug",
                "--skip-build",
                "--output-root",
                str(root / "failed-dist"),
                "--cli",
                str(cli),
                "--worker",
                str(worker),
                "--desktop",
                str(desktop),
                "--sign-command",
                sys.executable,
                "--sign-arg",
                str(failing_hook),
                cwd=root,
            )
            self.assertNotEqual(failed_sign.returncode, 0)
            self.assertIn("exit code 3", failed_sign.stderr)
            self.assertNotIn("SECRET", failed_sign.stdout + failed_sign.stderr)
            self.assertFalse(
                (root / "failed-dist" / "lawkb-v0.1.0-linux-x86_64.tar.gz").exists()
            )

    def test_symlink_binary_input_is_rejected_when_supported(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            _cli, worker, desktop = self.make_binaries(root)
            link = root / "inputs" / "cli-link.bin"
            try:
                os.symlink(_cli, link)
            except (OSError, NotImplementedError):
                self.skipTest("symlink creation is not permitted on this host")
            completed = run_package(
                "--platform",
                "linux",
                "--arch",
                "x86_64",
                "--version",
                "0.1.0",
                "--profile",
                "debug",
                "--skip-build",
                "--output-root",
                str(root / "dist"),
                "--cli",
                str(link),
                "--worker",
                str(worker),
                "--desktop",
                str(desktop),
                cwd=root,
            )
            self.assertNotEqual(completed.returncode, 0)
            self.assertIn("symlink", completed.stderr.lower())

    def test_symlink_file_error_is_explicit_without_host_privilege(self) -> None:
        with tempfile.TemporaryDirectory() as raw:
            path = Path(raw) / "binary"
            path.write_bytes(b"fixture")
            with mock.patch.object(Path, "is_symlink", return_value=True):
                with self.assertRaisesRegex(
                    package_release.PackagingError, "symlink"
                ):
                    package_release.regular_file(path, "cli binary")

    def test_unix_wrapper_has_valid_shell_syntax(self) -> None:
        candidates = [
            shutil.which("bash"),
            r"C:\Program Files\Git\bin\bash.exe",
            r"C:\Program Files\Git\usr\bin\bash.exe",
        ]
        bash = next(
            (candidate for candidate in candidates if candidate and Path(candidate).is_file()),
            None,
        )
        if bash is None:
            self.skipTest("bash is not available")
        completed = subprocess.run(
            [bash, "-n", str(REPO / "scripts" / "package-unix.sh")],
            check=False,
            capture_output=True,
            text=True,
        )
        self.assertEqual(completed.returncode, 0, msg=completed.stderr)


if __name__ == "__main__":
    unittest.main()
