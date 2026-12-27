"""Offline GPUI driver smoke. Run after building desktop (driver), CLI and worker."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading

ROOT = Path(__file__).resolve().parents[1]
QUESTION = "第一条 资料管理员应当登记借阅记录。"


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def stage(source, dest, product):
    dest.mkdir()
    suffix = ".exe" if os.name == "nt" else ""
    for name in [product, "worker"]:
        filename = f"lawkb-{name}{suffix}"
        shutil.copy2(source / filename, dest / filename)
    return dest / f"lawkb-{product}{suffix}"


def smoke(binaries, root):
    cli = stage(binaries, root / "cli", "cli")
    desktop = stage(binaries, root / "desktop", "desktop")
    env = {
        k: v for k, v in os.environ.items()
        if not k.upper().startswith(("LAWKB_", "GPUI_KIT_DRIVER", "ORT_"))
    }
    env["PATH"] = os.defpath
    if os.name == "nt":
        env["PATH"] = os.path.join(os.environ["SystemRoot"], "System32")
    workspace = root / "workspace"
    article = root / "sample.md"
    article.write_text(f"# 样例资料管理办法\n\n{QUESTION}\n", encoding="utf-8")
    for args in [["init"], ["import", article], ["index", "rebuild"]]:
        subprocess.run(
            [cli, "--workspace", workspace, *args], env=env, cwd=cli.parent,
            timeout=90, stdout=subprocess.DEVNULL, check=True,
        )

    query = subprocess.check_output(
        [cli, "--workspace", workspace, "search", QUESTION, "--authority", "all", "--json"],
        env=env, cwd=cli.parent, timeout=60,
    )
    result = json.loads(query)
    require(result["evidence_status"] == "sufficient" and len(result["hits"]) == 2,
            "Expected two candidates before changing the desktop limit")

    # The desktop must import and index by itself, without a CLI-prepared library.
    workspace = root / "desktop-workspace"
    workspace.mkdir()
    log = root / "startup.log"
    env.update(
        LAWKB_DRIVER_CONFIG_DIR=str(root / "preferences"),
        LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "desktop.lock"),
        LAWKB_DESKTOP_STARTUP_LOG=str(log),
        GPUI_KIT_DRIVER="stdin",
        GPUI_KIT_DRIVER_SIZE="1200x800",
    )
    if os.name == "nt":
        with subprocess.Popen(
            [desktop], cwd=desktop.parent, env=env, stdin=subprocess.PIPE,
            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
        ) as child:
            try:
                uia = subprocess.run(
                    ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "RemoteSigned", "-File",
                     ROOT / "scripts/test-desktop-uia.ps1", "-DesktopProcessId", str(child.pid)],
                    check=False, timeout=40, capture_output=True,
                )
            finally:
                try:
                    _, child_stderr = child.communicate(timeout=8)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
                    raise
            if uia.stdout:
                print(uia.stdout.decode("utf-8", errors="replace"), end="")
            startup = log.read_text(encoding="utf-8", errors="replace")[-2500:] if log.is_file() else "<missing>"
            require(uia.returncode == 0 and child.returncode == 0,
                    f"UIA exit={uia.returncode}, desktop={child.returncode}; "
                    f"UIA stderr={uia.stderr.decode('utf-8', errors='replace')[-1800:]!r}; "
                    f"desktop stderr={child_stderr.decode('utf-8', errors='replace')[-1800:]!r}; "
                    f"startup={startup!r}")
    mac = os.sys.platform == "darwin"
    mod = "cmd" if mac else "ctrl"
    back = "cmd-[" if mac else "alt-left"
    reduce_limit = "click label:减少一条\n" * 9
    script = f"""wait 350
find label:输入法律问题
click label:设置
wait 200
find id:workspace-input
find label:输入法律问题
type {json.dumps(str(workspace), ensure_ascii=False)}
click label:打开工作区
wait 1200
click id:import-input
type {json.dumps(str(article), ensure_ascii=False)}
click label:导入并索引
wait 2200
click label:检索调优
wait 200
{reduce_limit}click label:返回对话
click label:输入法律问题
type {QUESTION}
key shift-enter
wait 700
key enter
wait 1200
key f6
wait 120
find "label:原文 1"
key enter
wait 500
key escape
wait 150
find "label:原文 1"
click label:输入法律问题
key {mod}-a
key {mod}-,
wait 200
find id:workspace-input
key {back}
wait 200
find label:输入法律问题
find id:workspace-input
type 追问
wait 150
find label:输入法律问题
key {mod}-,
wait 150
key escape
wait 150
find label:输入法律问题
quit
"""
    result = subprocess.run(
        [desktop], input=script.encode(), cwd=desktop.parent, env=env,
        capture_output=True, timeout=60,
    )
    require(log.exists(), "Desktop did not start")
    messages = log.read_text(encoding="utf-8")
    require("GPUI window opened" in messages, "No native window")
    replies = [json.loads(s) for s in result.stdout.splitlines() if s.startswith(b'{"')]
    for i, reply in enumerate(replies):
        require(reply.get("ok"), f"Driver command {i + 1} failed: {reply.get('error')}")
    require(result.returncode == 0, f"Desktop exit {result.returncode}")
    snapshots = [r["elements"] for r in replies if "elements" in r]
    require(len(snapshots) == 10, "Missing driver responses. Is the driver feature enabled?")
    for i, elements in enumerate(snapshots):
        if i in (2, 7):
            require(not elements, f"Inactive page still exposed at {i}")
        else:
            require(len(elements) == 1 and elements[0]["visible"], f"Expected one visible control at {i}")
    for i in (1, 3, 4, 5, 6):
        require(snapshots[i][0]["focused"], f"Lost focus at {i}")
    require("Document imported and indexed" in messages, "Desktop import did not complete")
    require(messages.count("desktop status: 1 results") == 1, "Expected one search returning one result")
    require("Showing " + QUESTION in messages, "Expected original block was not loaded")
    require(snapshots[6][0]["value"] == QUESTION + "\n", "Lost draft")
    require(snapshots[8][0]["value"] == "追问", "Lost input selection")
    prefs = root / "preferences" / "desktop.preferences.json"
    saved = json.loads(prefs.read_bytes())
    require(saved == {"schema_version": 1, "workspace": str(workspace)}, "Unexpected workspace preference")
    restart_log = root / "restart.log"
    env["LAWKB_DESKTOP_STARTUP_LOG"] = str(restart_log)
    resume = f"""wait 1400
click label:设置
wait 150
find id:workspace-input
click label:返回对话
click label:输入法律问题
type {QUESTION}
key enter
wait 1500
find "label:原文 2"
"""
    # Synchronize on the rendered second citation, then replace the file
    # while the same workspace and process are still running.
    with subprocess.Popen(
        [desktop], cwd=desktop.parent, env=env, stdin=subprocess.PIPE,
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
    ) as restarted:
        timeout = threading.Timer(60, restarted.kill)
        timeout.start()
        try:
            restarted.stdin.write(resume.encode())
            restarted.stdin.flush()
            until_save = []
            for line in restarted.stdout:
                if not line.startswith(b'{"'):
                    continue
                reply = json.loads(line)
                require(reply.get("ok"), "Restart driver command failed")
                if "elements" in reply:
                    until_save.append(reply["elements"])
                    if len(until_save) == 2:
                        break
            require(len(until_save) == 2 and len(until_save[1]) == 1, "Missing second citation")
            tuning = prefs.with_name("tuning.user.json")
            draft = tuning.with_suffix(".tmp")
            policy = json.loads((ROOT / "config/evidence-policy.json").read_bytes())
            draft.write_text(json.dumps({
                "schema_version": 1, "base_policy_id": policy["id"],
                "overrides": {"/search/result_limit": 1, "/search/evidence_limit": 1},
            }), encoding="utf-8")
            draft.replace(tuning)
            tail, _ = restarted.communicate(
                'click label:输入法律问题\nkey enter\nwait 1500\nfind "label:原文 2"\nquit\n'.encode(),
                timeout=20,
            )
        finally:
            timeout.cancel()
            if restarted.poll() is None:
                restarted.kill()
    require(restarted.returncode == 0, "Restart failed")
    responses = [json.loads(line) for line in tail.splitlines() if line.startswith(b'{"')]
    require(all(r.get("ok") for r in responses), "Restart driver command failed")
    require([r["elements"] for r in responses if "elements" in r] == [[]], "Unexpected second citation after save")
    fields = until_save[0]
    require(len(fields) == 1 and fields[0].get("value") == str(workspace), "Saved path missing")
    resumed = restart_log.read_text(encoding="utf-8")
    require("desktop status: Workspace ready" in resumed, "Workspace did not reopen")
    require("desktop status: 2 results" in resumed, "Cannot search after automatic reopen")
    require("desktop status: 1 results" in resumed, "Next search ignored the saved limit")
    print("PASS: saved workspace, restart and live tuning change")
    print("PASS: isolated CLI/desktop, search, original text, page isolation, focus, draft, selection")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, default=ROOT / "target/debug")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="lawkb-navigation-") as directory:
        smoke(options.bin_dir.resolve(), Path(directory))
