#!/usr/bin/env python3
"""Exercise a real self-signed macOS community package with BGE and GPUI."""

from __future__ import annotations

import argparse
from datetime import UTC, datetime
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import time
from typing import Any

from smoke_linux_release import (
    SmokeError,
    clean_environment,
    exercise_cli,
    run_process,
    safe_extract_tar,
    verify_sidecar,
)


def validate_runtime_manifest(manifest: dict[str, Any]) -> None:
    package = manifest.get("package", {})
    if package.get("signature_status") != "self-signed-community-release":
        raise SmokeError("macOS package is not a self-signed community release")
    resources = package.get("optional_resources", {})
    if resources.get("semantic_embedding_pack") is not True:
        raise SmokeError("macOS community package does not include the BGE pack")
    if resources.get("onnx_runtime") is not True:
        raise SmokeError("macOS community package does not include ONNX Runtime")
    components = {item.get("id") for item in manifest.get("components", [])}
    for required in ("semantic-embedding-pack", "onnxruntime-cpu"):
        if required not in components:
            raise SmokeError(f"macOS package is missing component: {required}")


def run_community_verify(
    package_dir: Path,
    clean_root: Path,
    env: dict[str, str],
) -> str:
    verifier = Path(__file__).resolve().with_name("verify_release_package.py")
    completed = run_process(
        [sys.executable, str(verifier), str(package_dir), "--mode", "community"],
        env=env,
        cwd=clean_root,
        timeout=120,
    )
    return completed.stdout.strip()


def startup_log_text(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8", errors="replace")
    except FileNotFoundError:
        return ""


def stop_process(process: subprocess.Popen[str]) -> None:
    if process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=10)


def exercise_desktop(
    app: Path,
    clean_root: Path,
    env: dict[str, str],
) -> dict[str, Any]:
    executable = app / "Contents" / "MacOS" / "lawkb-desktop"
    if not executable.is_file() or not (executable.stat().st_mode & 0o111):
        raise SmokeError(f"packaged desktop executable is missing: {executable}")
    log = clean_root / "desktop-startup.log"
    lock = clean_root / "desktop.instance.lock"
    desktop_env = {
        **env,
        "LAWKB_DESKTOP_STARTUP_LOG": str(log),
        "LAWKB_DESKTOP_INSTANCE_LOCK": str(lock),
    }
    for key in ("USER", "LOGNAME"):
        value = os.environ.get(key)
        if value:
            desktop_env[key] = value
    process = subprocess.Popen(
        [str(executable)],
        cwd=clean_root,
        env=desktop_env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        text=True,
        start_new_session=True,
    )
    failure = ""
    try:
        deadline = time.monotonic() + 90
        text = ""
        while time.monotonic() < deadline:
            text = startup_log_text(log)
            if "GPUI window opened" in text:
                break
            if "GPUI window creation failed" in text:
                failure = "GPUI reported window creation failure"
                break
            if process.poll() is not None:
                failure = f"desktop exited before opening a window: {process.returncode}"
                break
            time.sleep(0.25)
        else:
            failure = "timed out waiting for GPUI window opened"
        if failure:
            raise SmokeError(f"macOS desktop window smoke failed: {failure}\n{text[-4000:]}")
        time.sleep(1)
        if process.poll() is not None:
            raise SmokeError("macOS desktop exited immediately after opening its window")

        second = subprocess.run(
            [str(executable)],
            cwd=clean_root,
            env=desktop_env,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=30,
            check=False,
        )
        text = startup_log_text(log)
        if second.returncode != 0:
            raise SmokeError(
                f"second macOS desktop process exited {second.returncode}: "
                f"{second.stderr[-2000:]}"
            )
        if "another LawKB desktop instance is already running" not in text:
            raise SmokeError("second desktop process did not observe the active instance")
        if "existing desktop activation" not in text:
            raise SmokeError("second desktop process did not record activation handling")
        return {
            "window_opened": True,
            "startup_log": text.splitlines()[-20:],
            "second_instance_exit_code": second.returncode,
            "second_instance_rejected": True,
            "activation_requested": "existing desktop activation requested" in text,
            "activation_unavailable": "existing desktop activation was unavailable" in text,
        }
    finally:
        stop_process(process)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--work-dir", type=Path, required=True)
    parser.add_argument("--evidence-out", type=Path, required=True)
    parser.add_argument("--skip-desktop", action="store_true")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    started = time.monotonic()
    work = args.work_dir.expanduser().resolve()
    if work.exists():
        print(f"smoke failed: work directory must be new: {work}", file=sys.stderr)
        return 1
    try:
        archive = args.archive.expanduser().resolve()
        app = args.app.expanduser().resolve()
        archive_summary = verify_sidecar(archive)
        work.mkdir(parents=True)
        package_dir = safe_extract_tar(archive, work / "extracted")
        clean_root = work / "clean-user"
        env = clean_environment(clean_root)
        manifest = json.loads(
            (package_dir / "release-manifest.json").read_text(encoding="utf-8")
        )
        validate_runtime_manifest(manifest)
        verify_output = run_community_verify(package_dir, clean_root, env)
        cli = exercise_cli(package_dir, clean_root, env)
        desktop = (
            {"skipped": True, "reason": "--skip-desktop was requested"}
            if args.skip_desktop
            else exercise_desktop(app, clean_root, env)
        )
        evidence = {
            "schema_version": 1,
            "generated_at": datetime.now(UTC).isoformat(),
            "duration_seconds": round(time.monotonic() - started, 3),
            "archive": archive_summary,
            "community_verifier_output": verify_output,
            "clean_user_environment": True,
            "cli_worker_bge": cli,
            "desktop": desktop,
            "signature": {"status": "self-signed-community-release"},
        }
        output = args.evidence_out.expanduser().resolve()
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_text(
            json.dumps(evidence, indent=2, ensure_ascii=False) + "\n",
            encoding="utf-8",
            newline="\n",
        )
        print(json.dumps({"evidence": str(output), **cli}, ensure_ascii=False))
        return 0
    except (OSError, subprocess.SubprocessError, tarfile.TarError, SmokeError) as error:
        print(f"macOS release smoke failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
