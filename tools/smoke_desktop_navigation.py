"""Offline GPUI driver smoke. Run after building desktop (driver), CLI and worker."""

import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import tempfile
import threading

ROOT = Path(__file__).resolve().parents[1]
QUESTION = "第一条 资料管理员应当登记借阅记录。"


def require(condition, message):
    if not condition:
        raise RuntimeError(message)



def uia_note_persistence(workspace):
    """Inspect only the two exact synthetic UIA note markers in the test library."""
    expected = ("隔离 UIA 合成笔记 1\n第二行  保留空格", "隔离 UIA 合成笔记 2\n第二行  保留空格")
    try:
        with closing(sqlite3.connect((workspace / "library.sqlite3").resolve().as_uri() + "?mode=ro", uri=True)) as db:
            rows = db.execute("SELECT note_id, body FROM note_revisions WHERE body IN (?, ?)", expected).fetchall()
    except sqlite3.Error as error:
        return {"ok": False, "read_error": str(error)}
    counts = [sum(body == value for _, body in rows) for value in expected]
    distinct = len({note_id for note_id, _ in rows})
    return {"ok": counts == [1, 1] and distinct == 2, "synthetic_marker_counts": counts, "distinct_notes": distinct}


def stage(source, dest, product):
    dest.mkdir()
    suffix = ".exe" if os.name == "nt" else ""
    for name in [product, "worker"]:
        filename = f"lawkb-{name}{suffix}"
        shutil.copy2(source / filename, dest / filename)
    return dest / f"lawkb-{product}{suffix}"


def check_reader_drawer(desktop, env, policy_notice):
    # The first and last enabled buttons change with paging and note editing.
    # Cross each boundary, including Shift+Tab from the reader's F6 destination.
    identity = policy_notice.split(" source=", 1)[0]
    policy_id, fingerprint = identity.removeprefix("evidence policy override: ").split(" sha256:")
    require(len(fingerprint) == 64, "Expected a canonical SHA-256 policy fingerprint")
    policy_label = f"证据策略：{policy_id} · SHA-256 {fingerprint}"
    commands = [
        "wait 1400", "click label:输入法律问题", f"type {QUESTION}",
        "key enter", "wait 1500", "find role:label", 'find "label:原文 1"',
        "click label:展开检索详情", "wait 200", "find role:label",
        "click label:收起检索详情", "wait 200", "find role:label", 'find "label:原文 1"',
        'click "label:原文 1"', "wait 500",
    ]
    steps = [
        ("key shift-tab", "label:关闭原文"),
        ("key shift-tab", "label:下一条引用"),
        ("key shift-tab", "label:记笔记"),
        ("key tab", "label:下一条引用"),
        ("key f6\nwait 150\nkey shift-tab", "label:关闭原文"),
        ("click label:下一条引用\nwait 500\nclick label:记笔记", "label:条文笔记"),
        ("type 笔记草稿\nkey tab", "label:保存笔记"),
        ("key tab", "label:上一条引用"),
        ("key escape", '"label:原文 1"'),
        ('key enter\nwait 500\nkey shift-tab', 'label:关闭原文'),
        ("key escape", '"label:原文 1"'),
        ("click label:法条原文\nwait 160\nkey escape", "label:法条原文"),
    ]
    for action, selector in steps:
        commands.extend([action, "wait 160", f"find {selector}"])
    commands.append("quit")
    result = subprocess.run(
        [desktop], input=("\n".join(commands) + "\n").encode(), cwd=desktop.parent,
        env=dict(env, GPUI_KIT_DRIVER_SIZE="780x860"), capture_output=True, timeout=60,
    )
    require(result.returncode == 0, f"Compact reader exited with {result.returncode}")
    replies = [json.loads(line) for line in result.stdout.splitlines() if line.startswith(b'{"')]
    for index, reply in enumerate(replies):
        require(reply.get("ok"), f"Reader command {index + 1} failed: {reply.get('error')}")
    snapshots = [reply["elements"] for reply in replies if "elements" in reply]
    require(len(snapshots) == 5 + len(steps), "Missing retrieval or compact reader snapshots")
    hidden, before, detail, closed, after = snapshots[:5]

    # GPUI's Label carries its accessible text as a value, not an ARIA label.
    def texts(elements):
        return [e.get("value") or e.get("label") or "" for e in elements]

    collapsed, expanded, recollapsed = map(texts, (hidden, detail, closed))
    require(policy_label not in collapsed and policy_label not in recollapsed,
            "Routine policy diagnostic escaped collapsed details")
    require(not any("evidence policy override:" in t or "evidence-policy.json" in t
                    for t in collapsed + expanded + recollapsed),
            "Policy file path leaked into chat")
    require(expanded.count(policy_label) == 1,
            "Expanded retrieval details must retain policy ID and SHA-256")
    require(len(before) == 1 and len(after) == 1 and before[0]["bounds"] == after[0]["bounds"],
            "Closing detail changed the citation geometry")
    bounds = before[0]["bounds"]
    require(bounds["width"] > 400 and 44 <= bounds["height"] <= 48,
            f"Expected a full-width citation button at default zoom: {bounds}")
    require(any("版本 " in text and "节选" in text and "来源 " in text for text in expanded),
            "Expanded citations must expose the source, version and excerpt status")
    print("PASS: packaged policy metadata stays in retrieval details without its local file path")
    for (_, selector), matches in zip(steps, snapshots[5:]):
        require(len(matches) == 1 and matches[0].get("focused"),
                f"Expected compact reader focus at {selector}")
    log = Path(env["LAWKB_DESKTOP_STARTUP_LOG"]).read_text(encoding="utf-8")
    require("drawer focus wrapped: reader reverse" in log and
            "drawer focus wrapped: reader forward" in log,
            "Reader endpoints must wrap before the platform Tab action")
    print("PASS: reader focus loop, paging, notes and return to both openers")


def smoke(binaries, root, long_workspace=False):
    cli = stage(binaries, root / "cli", "cli")
    desktop = stage(binaries, root / "desktop", "desktop")
    # Reproduce the ordinary package's policy resolution, rather than testing
    # only the embedded development default. Preserve its CLI audit contract.
    for product in (cli, desktop):
        shutil.copyfile(ROOT / "config" / "evidence-policy.json",
                        product.parent / "evidence-policy.json")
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
    policy_notices = [n for n in result["notices"] if n.startswith("evidence policy override: ")]
    require(len(policy_notices) == 1 and " source=" in policy_notices[0]
            and "evidence-policy.json" in policy_notices[0],
            "CLI must retain its original policy source audit notice")

    # Use a distinct isolated profile for real UIA on the two existing synthetic
    # CLI candidates. The following driver scenario still imports its own library.
    uia_workspace = workspace
    # The desktop must import and index by itself, without a CLI-prepared library.
    workspace = root / "desktop-workspace"
    if long_workspace:
        while len(str(workspace)) < 285:
            workspace /= "workspace-depth-0123456789"
    # Only fixture creation/cleanup uses extended paths. Pass a normal path to LawKB.
    fixture = Path("\\\\?\\" + str(workspace)) if long_workspace and os.name == "nt" else workspace
    fixture.mkdir(parents=True)
    log = root / "startup.log"
    env.update(
        LAWKB_DRIVER_CONFIG_DIR=str(root / "preferences"),
        LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "desktop.lock"),
        LAWKB_DESKTOP_STARTUP_LOG=str(log),
        GPUI_KIT_DRIVER="stdin",
        GPUI_KIT_DRIVER_SIZE="1200x800",
    )
    if os.name == "nt":
        # Derive independent full source expectations from the CLI, not from
        # snippets shown in the chat. The native test checks both citations.
        expected = [
            json.loads(subprocess.check_output(
                [cli, "--workspace", uia_workspace, "show", hit["block_id"], "--json"],
                env=env, cwd=cli.parent, timeout=60,
            ))
            for hit in result["hits"]
        ]
        reader_expectations = root / "reader-expectations.json"
        reader_expectations.write_text(json.dumps(expected, ensure_ascii=False), encoding="utf-8")
        uia_preferences = root / "uia-preferences"
        uia_preferences.mkdir()
        (uia_preferences / "desktop.preferences.json").write_text(json.dumps({
            "schema_version": 1, "workspace": str(uia_workspace),
        }), encoding="utf-8")
        uia_log = root / "uia-startup.log"
        uia_env = dict(env, LAWKB_DRIVER_CONFIG_DIR=str(uia_preferences),
                       LAWKB_DESKTOP_STARTUP_LOG=str(uia_log),
                       LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "uia-desktop.lock"))
        with subprocess.Popen(
            [desktop], cwd=desktop.parent, env=uia_env, stdin=subprocess.PIPE,
            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
        ) as child:
            try:
                uia = subprocess.run(
                    ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "RemoteSigned", "-File",
                     ROOT / "scripts/test-desktop-uia.ps1", "-DesktopProcessId", str(child.pid),
                     "-MultiEvidenceQuery", QUESTION, "-ReaderExpectationsPath", str(reader_expectations)],
                    check=False, timeout=100, capture_output=True,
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
            startup = uia_log.read_text(encoding="utf-8", errors="replace")[-2500:] if uia_log.is_file() else "<missing>"
            persistence = uia_note_persistence(uia_workspace)
            require(uia.returncode == 0 and child.returncode == 0 and persistence["ok"],
                    f"UIA exit={uia.returncode}, desktop={child.returncode}; "
                    f"UIA stderr={uia.stderr.decode('utf-8', errors='replace')[-1800:]!r}; "
                    f"desktop stderr={child_stderr.decode('utf-8', errors='replace')[-1800:]!r}; "
                    f"startup={startup!r}; synthetic note persistence={persistence}")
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
    if "Document imported and indexed" not in messages:
        if "Windows 索引路径可能过长" in messages:
            raise RuntimeError("Workspace import persisted but Lance index write failed on a long Windows path")
        raise RuntimeError("Desktop import or indexing did not complete")
    require(len(snapshots) == 10, "Missing driver responses. Is the driver feature enabled?")
    for i, elements in enumerate(snapshots):
        if i in (2, 7):
            require(not elements, f"Inactive page still exposed at {i}")
        else:
            require(len(elements) == 1 and elements[0]["visible"], f"Expected one visible control at {i}")
    for i in (1, 3, 4, 5, 6):
        require(snapshots[i][0]["focused"], f"Lost focus at {i}")
    require(messages.count("desktop status: 1 results") == 1, "Expected one search returning one result")
    require("Showing " + QUESTION in messages, "Expected original block was not loaded")
    require(snapshots[6][0]["value"] == QUESTION + "\n", "Lost draft")
    require(snapshots[8][0]["value"] == "追问", "Lost input selection")
    prefs = root / "preferences" / "desktop.preferences.json"
    saved = json.loads(prefs.read_bytes())
    require(saved == {"schema_version": 1, "workspace": str(workspace)}, "Unexpected workspace preference")
    check_reader_drawer(desktop, dict(env, LAWKB_DESKTOP_STARTUP_LOG=str(root / "reader.log")),
                        policy_notices[0])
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
    parser.add_argument("--long-workspace", action="store_true",
                        help="Exercise a workspace path longer than 284 characters")
    options = parser.parse_args()
    temp = tempfile.gettempdir()
    if options.long_workspace and os.name == "nt":
        temp = "\\\\?\\" + temp
    with tempfile.TemporaryDirectory(prefix="lawkb-navigation-", dir=temp) as directory:
        root = Path(directory.removeprefix("\\\\?\\"))
        smoke(options.bin_dir.resolve(), root, options.long_workspace)
