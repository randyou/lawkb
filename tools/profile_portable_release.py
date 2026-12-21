"""Exercise an extracted, verified community package with psutil 7.1.3."""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import subprocess
import tempfile
import threading
import time

import psutil


FIXTURE = Path(__file__).resolve().parents[1] / "tests/fixtures/windows-clean-profile"


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def rss_mib(pid):
    try:
        root = psutil.Process(pid)
        processes = [root, *root.children(recursive=True)]
    except psutil.NoSuchProcess:
        return 0
    total = 0
    for process in processes:
        try:
            total += process.memory_info().rss
        except psutil.NoSuchProcess:
            pass
    return round(total / 2**20, 2)


def profile(package, root, repetitions, seconds):
    suffix = ".exe" if os.name == "nt" else ""
    cli = package / "bin" / ("lawkb-cli" + suffix)
    desktop = package / "bin" / ("lawkb-desktop" + suffix)
    log = root / "startup.log"
    env = {k: v for k, v in os.environ.items()
           if not k.startswith("LAWKB_") and k != "ORT_DYLIB_PATH"}
    for key in ("HOME", "USERPROFILE", "LOCALAPPDATA", "APPDATA", "XDG_CONFIG_HOME",
                "XDG_CACHE_HOME", "XDG_DATA_HOME", "LAWKB_CONFIG_DIR"):
        env[key] = str(root / key)
        (root / key).mkdir()
    env["LAWKB_DESKTOP_INSTANCE_LOCK"] = str(root / "instance.lock")
    env["LAWKB_DESKTOP_STARTUP_LOG"] = str(log)
    query = (FIXTURE / "query.txt").read_text(encoding="utf-8").strip()
    phrase = (FIXTURE / "expected-phrase.txt").read_text(encoding="utf-8").strip()
    workspace = root / "workspace"

    def invoke(*args):
        start = time.perf_counter()
        peak = 0
        proc = subprocess.Popen([cli, "--workspace", workspace, *args], cwd=root,
                                env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        stop = threading.Event()

        def sample():
            nonlocal peak
            while not stop.is_set():
                peak = max(peak, rss_mib(proc.pid))
                stop.wait(0.025)

        thread = threading.Thread(target=sample)
        thread.start()
        try:
            output, err = proc.communicate(timeout=120)
            duration = round(1000 * (time.perf_counter() - start), 2)
        finally:
            stop.set()
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            thread.join()
        require(proc.returncode == 0, err.decode(errors="replace")[-500:])
        return output, duration, peak

    invoke("init")
    _, import_ms, import_peak = invoke(
        "import", FIXTURE / "labour-contract-law.md", "--title", "Labour Contract Law",
        "--kind", "regulation", "--source-id", "community-portable-smoke",
        "--external-version-id", "2026-12-19", "--status", "effective",
        "--effective-from", "2020-01-01", "--effective-to", "2099-12-31",
        "--jurisdiction", "cn", "--tag", "cn", "--tag", "community-portable-smoke", "--index")
    status = json.loads(invoke("index", "status")[0])
    fingerprint = status["embedding_fingerprint"]
    require(fingerprint.startswith("BAAI/bge-small-zh-v1.5@") and fingerprint.endswith(":512"),
            "BGE 512 not selected")
    start = time.perf_counter()
    proc = subprocess.Popen([desktop], env=env, cwd=root, stdout=subprocess.DEVNULL,
                            stderr=subprocess.DEVNULL)
    samples, latency, peaks = [], [], []
    try:
        while not log.exists() or "GPUI window opened" not in log.read_text(encoding="utf-8"):
            require(proc.poll() is None and time.perf_counter() - start < 60, "GPUI startup failed")
            time.sleep(.05)
        opened = time.perf_counter()
        for i in range(repetitions + 1):
            output, elapsed, peak = invoke(
                "search", query, "--limit", "5", "--json", "--explain", "--authority",
                "effective", "--as-of", "2026-12-19", "--jurisdiction", "cn")
            result = json.loads(output)
            top = result["hits"][0]
            require(result["mode"] == "hybrid" and result["evidence_status"] == "sufficient"
                    and phrase in top["excerpt"] and top["dense_rank"] > 0
                    and top["dense_similarity"] is not None, f"unexpected result {i}")
            require(peak > 0, "missing RSS samples")
            latency.append(elapsed)
            peaks.append(peak)
            samples.append(rss_mib(proc.pid))
        while time.perf_counter() - opened < seconds:
            time.sleep(1)
            samples.append(rss_mib(proc.pid))
        require(proc.poll() is None and min(samples) > 0, "desktop exited")
        observed = round(time.perf_counter() - opened, 2)
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=15)
    ordered = sorted(latency[1:])
    return {
        "timestamp_utc": datetime.now(timezone.utc).isoformat(),
        "platform": platform.platform(), "logical_cpu_count": psutil.cpu_count(),
        "physical_memory_mib": round(psutil.virtual_memory().total / 2**20),
        "psutil": psutil.__version__,
        "manifest_sha256": hashlib.sha256((package / "release-manifest.json").read_bytes()).hexdigest(),
        "embedding_fingerprint": fingerprint, "index_items": status["expected_items"],
        "import_index_ms": import_ms, "import_index_peak_tree_rss_mib": import_peak,
        "desktop_open_ms": round((opened - start) * 1000, 2), "desktop_seconds": observed,
        "desktop_tree_rss_mib": samples, "desktop_peak_tree_rss_mib": max(samples),
        "top_hit_checks_passed": len(latency), "first_search_ms": latency[0],
        "cli_p50_ms": ordered[math.ceil(repetitions * .5) - 1],
        "cli_p95_ms": ordered[math.ceil(repetitions * .95) - 1],
        "cli_ms_after_first": latency[1:], "cli_peak_tree_rss_mib": max(peaks),
        "cli_peak_tree_rss_mib_including_first": peaks,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--repetitions", type=int, default=50)
    parser.add_argument("--seconds", type=int, default=120)
    args = parser.parse_args()
    if args.repetitions < 1 or args.seconds < 1:
        parser.error("repetitions and seconds must be positive")
    with tempfile.TemporaryDirectory(prefix="lawkb-profile-") as temp:
        report = profile(args.package.resolve(), Path(temp), args.repetitions, args.seconds)
    args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
