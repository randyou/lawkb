#!/usr/bin/env python3
"""Exercise the extracted Linux release package in an isolated user environment."""

from __future__ import annotations

import argparse
from datetime import UTC, datetime
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import shutil
import signal
import subprocess
import sys
import tarfile
import time
from typing import Any


class SmokeError(RuntimeError):
    pass


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def verify_sidecar(path: Path) -> dict[str, object]:
    sidecar = path.with_name(f"{path.name}.sha256")
    if not sidecar.is_file():
        raise SmokeError(f"missing SHA-256 sidecar: {sidecar.name}")
    parts = sidecar.read_text(encoding="utf-8").strip().split()
    if len(parts) != 2 or parts[1] != path.name:
        raise SmokeError(f"invalid SHA-256 sidecar format: {sidecar.name}")
    actual = sha256_file(path)
    if parts[0].lower() != actual:
        raise SmokeError(f"SHA-256 sidecar mismatch for {path.name}")
    return {
        "name": path.name,
        "size_bytes": path.stat().st_size,
        "sha256": actual,
        "sidecar_verified": True,
    }


def safe_extract_tar(archive: Path, destination: Path) -> Path:
    destination.mkdir(parents=True, exist_ok=False)
    roots: set[str] = set()
    with tarfile.open(archive, "r:gz") as bundle:
        members = bundle.getmembers()
        if not members:
            raise SmokeError("portable archive is empty")
        for member in members:
            name = member.name.rstrip("/")
            path = PurePosixPath(name)
            if (
                not name
                or path.is_absolute()
                or "\\" in name
                or any(part in {"", ".", ".."} for part in path.parts)
            ):
                raise SmokeError(f"unsafe archive path: {member.name}")
            roots.add(path.parts[0])
            if not (member.isdir() or member.isfile()):
                raise SmokeError(
                    f"portable archive contains non-regular member: {member.name}"
                )
        if len(roots) != 1:
            raise SmokeError(
                f"portable archive must have one top-level directory, got {sorted(roots)}"
            )
        root_name = next(iter(roots))
        # Paths, member types, and the single top-level root were checked above.
        # The fully-trusted filter preserves executable mode bits, which the
        # strict data filter strips even for a safe release archive.
        if hasattr(tarfile, "fully_trusted_filter"):
            bundle.extractall(destination, filter="fully_trusted")
        else:
            bundle.extractall(destination)
    root = destination / root_name
    if not root.is_dir():
        raise SmokeError("portable archive did not extract its top-level directory")
    return root


def run_process(
    command: list[str],
    *,
    env: dict[str, str],
    cwd: Path,
    timeout: int = 180,
) -> subprocess.CompletedProcess[str]:
    completed = subprocess.run(
        command,
        cwd=cwd,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=timeout,
        check=False,
    )
    if completed.returncode != 0:
        raise SmokeError(
            f"command failed ({completed.returncode}): {' '.join(command)}\n"
            f"stdout:\n{completed.stdout[-4000:]}\n"
            f"stderr:\n{completed.stderr[-4000:]}"
        )
    return completed


def run_verify(package_dir: Path, cwd: Path, env: dict[str, str]) -> str:
    completed = run_process(
        [sys.executable, str(package_dir / "verify-package.py"), str(package_dir)],
        env=env,
        cwd=cwd,
        timeout=120,
    )
    return completed.stdout.strip()


def clean_environment(root: Path) -> dict[str, str]:
    home = root / "home"
    tmp = root / "tmp"
    runtime = root / "runtime"
    state = root / "state"
    cache = root / "cache"
    for directory in (home, tmp, runtime, state, cache):
        directory.mkdir(parents=True, exist_ok=True)
    runtime.chmod(0o700)
    return {
        "PATH": "/usr/bin:/bin",
        "HOME": str(home),
        "TMPDIR": str(tmp),
        "TMP": str(tmp),
        "TEMP": str(tmp),
        "XDG_RUNTIME_DIR": str(runtime),
        "XDG_STATE_HOME": str(state),
        "XDG_CACHE_HOME": str(cache),
        "LANG": "C.UTF-8",
        "LC_ALL": "C.UTF-8",
    }


FIXTURE = """第一条 用人单位解除劳动合同，应当提前三十日以书面形式通知劳动者，并依法支付经济补偿。
第二条 劳动者提前三十日以书面形式通知用人单位，可以解除劳动合同。
第三条 处理敏感个人信息应当取得个人的单独同意。
第四条 电子商务经营者根据消费者的兴趣爱好、消费习惯等特征向其提供搜索结果的，应当同时提供不针对其个人特征的选项。
第五条 经营者不得作虚假或者引人误解的商业宣传。
"""


def json_output(completed: subprocess.CompletedProcess[str]) -> dict[str, Any]:
    try:
        value = json.loads(completed.stdout)
    except json.JSONDecodeError as error:
        raise SmokeError(f"command did not return JSON: {error}") from error
    if not isinstance(value, dict):
        raise SmokeError("command JSON output is not an object")
    return value


def exercise_cli(
    package_dir: Path,
    clean_root: Path,
    env: dict[str, str],
) -> dict[str, Any]:
    cli = package_dir / "bin" / "lawkb-cli"
    if not cli.is_file() or not os.access(cli, os.X_OK):
        raise SmokeError("packaged lawkb-cli is missing or not executable")
    version = run_process([str(cli), "--version"], env=env, cwd=clean_root).stdout.strip()
    workspace = clean_root / "workspace"
    restored = clean_root / "restored"
    backup = clean_root / "backup"
    fixture = clean_root / "fixture.md"
    fixture.write_text(FIXTURE, encoding="utf-8", newline="\n")

    run_process([str(cli), "--workspace", str(workspace), "init"], env=env, cwd=clean_root)
    imported = json_output(
        run_process(
            [
                str(cli),
                "--workspace",
                str(workspace),
                "import",
                str(fixture),
                "--title",
                "中华人民共和国示范法",
                "--kind",
                "regulation",
                "--source-id",
                "linux-smoke",
                "--jurisdiction",
                "cn",
                "--tag",
                "cn",
                "--status",
                "effective",
                "--effective-from",
                "2020-01-01",
                "--index",
            ],
            env=env,
            cwd=clean_root,
            timeout=240,
        )
    )
    if imported.get("import", {}).get("blocks_created") != 5:
        raise SmokeError(f"expected five imported blocks: {imported}")
    if imported.get("index", {}).get("status") != "published":
        raise SmokeError(f"expected a published index: {imported}")

    status = json_output(
        run_process(
            [str(cli), "--workspace", str(workspace), "index", "status"],
            env=env,
            cwd=clean_root,
        )
    )
    embedding = str(status.get("embedding_fingerprint", ""))
    tokenizer = str(status.get("tokenizer_fingerprint", ""))
    if "BAAI/bge-small-zh-v1.5" not in embedding or ":512" not in embedding:
        raise SmokeError(f"packaged BGE model was not selected: {embedding}")
    if not tokenizer.startswith("fastembed-tokenizer-json:"):
        raise SmokeError(f"packaged tokenizer was not selected: {tokenizer}")
    if int(status.get("expected_items", 0)) != 5:
        raise SmokeError(f"unexpected indexed item count: {status}")

    def search(workspace_path: Path) -> dict[str, Any]:
        return json_output(
            run_process(
                [
                    str(cli),
                    "--workspace",
                    str(workspace_path),
                    "search",
                    "劳动合同解除需要提前多久通知",
                    "--as-of",
                    "2026-12-19",
                    "--authority",
                    "effective",
                    "--jurisdiction",
                    "cn",
                    "--tag",
                    "cn",
                    "--limit",
                    "5",
                    "--json",
                ],
                env=env,
                cwd=clean_root,
                timeout=240,
            )
        )

    search_result = search(workspace)
    _validate_search(search_result)
    first_block_id = search_result["hits"][0]["block_id"]
    shown = json_output(
        run_process(
            [
                str(cli),
                "--workspace",
                str(workspace),
                "show",
                str(first_block_id),
                "--json",
            ],
            env=env,
            cwd=clean_root,
        )
    )
    if "提前三十日" not in str(shown.get("text", "")):
        raise SmokeError("show did not return the expected authoritative block text")

    run_process(
        [
            str(cli),
            "--workspace",
            str(workspace),
            "backup",
            "create",
            str(backup),
        ],
        env=env,
        cwd=clean_root,
    )
    run_process(
        [
            str(cli),
            "--workspace",
            str(restored),
            "backup",
            "restore",
            str(backup),
        ],
        env=env,
        cwd=clean_root,
    )
    run_process(
        [str(cli), "--workspace", str(restored), "index", "rebuild"],
        env=env,
        cwd=clean_root,
        timeout=240,
    )
    restored_search = search(restored)
    _validate_search(restored_search)

    top = search_result["hits"][0]
    return {
        "version_output": version,
        "environment": {
            "PATH": env["PATH"],
            "ORT_DYLIB_PATH_set": "ORT_DYLIB_PATH" in env,
            "LAWKB_WORKER_BIN_set": "LAWKB_WORKER_BIN" in env,
            "LAWKB_EMBEDDING_PACK_set": "LAWKB_EMBEDDING_PACK" in env,
            "HOME_isolated": str(clean_root / "home"),
        },
        "import": {
            "blocks_created": 5,
            "index_status": imported["index"]["status"],
            "generation_id": imported["index"]["generation_id"],
        },
        "index_status": {
            "embedding_fingerprint": embedding,
            "tokenizer_fingerprint": tokenizer,
            "expected_items": status["expected_items"],
        },
        "search": {
            "mode": search_result["mode"],
            "evidence_status": search_result["evidence_status"],
            "hit_count": len(search_result["hits"]),
            "top_title": top["title"],
            "dense_rank": top["dense_rank"],
            "dense_similarity": top["dense_similarity"],
        },
        "authority_show": {"matched_expected_text": True},
        "backup_restore": {
            "created": True,
            "restored": True,
            "index_rebuilt": True,
            "restored_search_mode": restored_search["mode"],
            "restored_evidence_status": restored_search["evidence_status"],
        },
        "notices": search_result.get("notices", []),
    }


def _validate_search(result: dict[str, Any]) -> None:
    if result.get("mode") != "hybrid":
        raise SmokeError(f"expected hybrid retrieval, got {result.get('mode')}")
    if result.get("evidence_status") != "sufficient":
        raise SmokeError(
            f"expected sufficient evidence, got {result.get('evidence_status')}"
        )
    hits = result.get("hits")
    if not isinstance(hits, list) or not hits:
        raise SmokeError("hybrid search returned no hits")
    if "提前三十日" not in str(hits[0].get("excerpt", "")):
        raise SmokeError("hybrid search did not rank the expected labor clause first")
    if not any(isinstance(hit.get("dense_similarity"), (int, float)) for hit in hits):
        raise SmokeError("hybrid search results contain no dense-arm similarity")


def exercise_deb(
    deb: Path,
    tar_package: Path,
    work: Path,
    env: dict[str, str],
) -> dict[str, object]:
    archive = verify_sidecar(deb)
    dpkg = shutil.which("dpkg-deb")
    if dpkg is None:
        raise SmokeError("dpkg-deb is required to inspect the Linux .deb package")
    extracted = work / "deb-extracted"
    run_process(
        [dpkg, "--extract", str(deb), str(extracted)],
        env=env,
        cwd=work,
        timeout=120,
    )
    installed = extracted / "usr" / "lib" / "lawkb"
    verifier_output = run_verify(installed, work, env)
    symlinks: dict[str, str] = {}
    for command, binary in (
        ("lawkb", "lawkb-cli"),
        ("lawkb-desktop", "lawkb-desktop"),
    ):
        link = extracted / "usr" / "bin" / command
        expected = f"../lib/lawkb/bin/{binary}"
        if not link.is_symlink() or os.readlink(link) != expected:
            raise SmokeError(f"unexpected /usr/bin/{command} symlink")
        symlinks[command] = os.readlink(link)
    desktop_entry = extracted / "usr" / "share" / "applications" / "lawkb.desktop"
    if not desktop_entry.is_file() or "/usr/bin/lawkb-desktop" not in desktop_entry.read_text(
        encoding="utf-8"
    ):
        raise SmokeError("Debian desktop entry is missing or invalid")
    for relative in (
        "bin/lawkb-cli",
        "bin/lawkb-worker",
        "bin/lawkb-desktop",
        "bin/libonnxruntime.so",
        "models/embedding/model.onnx",
        "config/evidence-policy.json",
    ):
        left = tar_package / relative
        right = installed / relative
        if sha256_file(left) != sha256_file(right):
            raise SmokeError(f"Debian payload differs from portable package: {relative}")
    return {
        **archive,
        "verifier_output": verifier_output,
        "command_symlinks": symlinks,
        "desktop_entry_verified": True,
        "payload_matches_portable_package": True,
    }


def exercise_desktop(
    package_dir: Path,
    clean_root: Path,
    env: dict[str, str],
) -> dict[str, Any]:
    desktop = package_dir / "bin" / "lawkb-desktop"
    if not desktop.is_file() or not os.access(desktop, os.X_OK):
        raise SmokeError("packaged lawkb-desktop is missing or not executable")
    xvfb_run = shutil.which("xvfb-run")
    if xvfb_run is None:
        raise SmokeError("xvfb-run is required for the Linux desktop window smoke")
    log = clean_root / "desktop-startup.log"
    desktop_env = {
        **env,
        "LAWKB_DESKTOP_STARTUP_LOG": str(log),
        "LIBGL_ALWAYS_SOFTWARE": "1",
    }
    command = [
        xvfb_run,
        "-a",
        "-s",
        "-screen 0 1280x960x24",
        str(desktop),
    ]
    process = subprocess.Popen(
        command,
        cwd=clean_root,
        env=desktop_env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
        start_new_session=True,
    )
    opened = False
    deadline = time.monotonic() + 75
    failure = None
    try:
        while time.monotonic() < deadline:
            text = log.read_text(encoding="utf-8") if log.exists() else ""
            if "GPUI window opened" in text:
                opened = True
                break
            if "GPUI window creation failed" in text:
                failure = next(
                    line
                    for line in text.splitlines()
                    if "GPUI window creation failed" in line
                )
                break
            if process.poll() is not None:
                failure = f"desktop exited before opening a window: {process.returncode}"
                break
            time.sleep(0.25)
        if not opened:
            output = ""
            if process.poll() is not None:
                output = process.stdout.read() if process.stdout else ""
            raise SmokeError(
                f"Linux desktop window smoke failed: {failure or 'timed out'}\n{output[-4000:]}"
            )
        if process.poll() is not None:
            raise SmokeError("desktop exited immediately after opening its window")
        first_log_length = len(log.read_text(encoding="utf-8"))
        second = run_process(
            [str(desktop)],
            env=desktop_env,
            cwd=clean_root,
            timeout=20,
        )
        appended = log.read_text(encoding="utf-8")[first_log_length:]
        if "another LawKB desktop instance is already running" not in appended:
            raise SmokeError("second desktop instance did not report the active instance")
        if "existing desktop activation" not in appended:
            raise SmokeError("second desktop instance did not record activation handling")
        activation_unavailable = "existing desktop activation was unavailable" in appended
        return {
            "xvfb_headless": True,
            "window_opened": True,
            "single_instance_second_exit_code": second.returncode,
            "single_instance_rejected_second_process": True,
            "single_instance_activation_requested": not activation_unavailable,
            "single_instance_activation_unavailable_on_linux": activation_unavailable,
            "startup_log": [
                line.split(" ", 1)[1]
                for line in log.read_text(encoding="utf-8").splitlines()
                if " " in line
            ],
        }
    finally:
        if process.poll() is None:
            try:
                os.killpg(process.pid, signal.SIGTERM)
                process.wait(timeout=10)
            except (ProcessLookupError, subprocess.TimeoutExpired):
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                process.wait(timeout=10)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--deb", type=Path)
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
        archive_summary = verify_sidecar(archive)
        work.mkdir(parents=True)
        extracted = work / "extracted"
        package_dir = safe_extract_tar(archive, extracted)
        clean_root = work / "clean-user"
        env = clean_environment(clean_root)
        tar_verification = run_verify(package_dir, clean_root, env)
        cli = exercise_cli(package_dir, clean_root, env)
        deb = None
        if args.deb is not None:
            deb = exercise_deb(args.deb.expanduser().resolve(), package_dir, work, env)
        desktop: dict[str, object]
        if args.skip_desktop:
            desktop = {"skipped": True, "reason": "--skip-desktop was requested"}
        else:
            desktop = exercise_desktop(package_dir, clean_root, env)
        evidence = {
            "schema_version": 1,
            "generated_at": datetime.now(UTC).isoformat(),
            "duration_seconds": round(time.monotonic() - started, 3),
            "archive": archive_summary,
            "portable_verifier_output": tar_verification,
            "clean_user_environment": True,
            "cli_worker_bge": cli,
            "debian": deb,
            "desktop": desktop,
            "signature": {
                "status": "unsigned",
                "checksum_is_code_signature": False,
            },
        }
        evidence_path = args.evidence_out.expanduser().resolve()
        evidence_path.parent.mkdir(parents=True, exist_ok=True)
        evidence_path.write_text(
            json.dumps(evidence, indent=2, ensure_ascii=False) + "\n",
            encoding="utf-8",
            newline="\n",
        )
        print(json.dumps({"evidence": str(evidence_path), **evidence["cli_worker_bge"]}, ensure_ascii=False))
        return 0
    except (OSError, subprocess.SubprocessError, tarfile.TarError, SmokeError) as error:
        print(f"Linux release smoke failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
