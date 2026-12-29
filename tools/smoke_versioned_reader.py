"""Native offline regression with real imported version records and synthetic text.

Two same-title authority records have different explicit version identities and
status/effectivity dates. This tests display and binding, not work aggregation
or the correctness of real legal advice. Run with desktop driver, CLI and worker.
"""
from contextlib import closing, contextmanager
import argparse
import json
import os
import re
import time
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile

from smoke_desktop_navigation import ROOT, require, stage, uia_note_persistence
from smoke_chat_sessions import NativeDriver as VersionDriver
from smoke_settings_center import remove_staged_exe

QUERY = "第一条 合成版本验收要求完整核对原文并保留版本。"
TITLE = "合成版本核验规则（虚构）"
SOURCE = "synthetic-version-regression"
STATUSES = {"repealed_or_amended": "资料标记为已废止或修订", "effective": "资料标记为有效"}


def make_environment():
    env = {k: value for k, value in os.environ.items()
           if not k.upper().startswith(("LAWKB_", "GPUI_KIT_DRIVER", "ORT_"))}
    env.update(PATH=os.path.join(os.environ["SystemRoot"], "System32") if os.name == "nt" else os.defpath,
               HF_HUB_OFFLINE="1", TRANSFORMERS_OFFLINE="1")
    return env


def prepare_library(cli, root, env):
    workspace = root / "workspace"

    def run(*args):
        return subprocess.check_output([cli, "--workspace", workspace, *args], cwd=cli.parent,
                                       env=dict(env, LAWKB_CONFIG_DIR=str(root / "cli-config")), timeout=90)

    run("init")
    identities = {}
    for name, status, start, end, marker in (
        ("revision-a", "repealed-or-amended", "2000-01-01", "2020-12-31", "旧版验收码甲"),
        ("revision-b", "effective", "2021-01-01", None, "现行验收码乙"),
    ):
        article = root / (name + ".md")
        article.write_text(f"# {TITLE}\n\n{QUERY}{marker}。本材料纯属合成软件测试，不是实际法律条文。\n",
                           encoding="utf-8")
        args = ["import", article, "--title", TITLE, "--source-id", SOURCE,
                "--external-version-id", name, "--source-url", "https://example.invalid/" + name,
                "--status", status, "--effective-from", start, "--jurisdiction", "cn"]
        if end:
            args.extend(["--effective-to", end])
        identities[status.replace("-", "_")] = json.loads(run(*args))["version_id"]
    run("index", "rebuild")
    all_hits = json.loads(run("search", QUERY, "--authority", "all", "--json"))
    effective = json.loads(run("search", QUERY, "--authority", "effective", "--json"))
    require(all_hits["evidence_status"] == "sufficient", "Expected sufficient exact evidence")
    hits = all_hits["hits"][:2]
    require(len(hits) == 2 and {h["version_id"] for h in hits} == set(identities.values()),
            "Both version records must be found by the public search contract")
    require(effective["hits"] and {h["version_id"] for h in effective["hits"]} == {identities["effective"]},
            "Effective-only results must exclude old version")
    expected = [json.loads(run("show", h["block_id"], "--json")) for h in hits]
    require(all(x["document_title"] == TITLE and x["source_id"] == SOURCE for x in expected),
            "Expected same-title, explicitly distinct authority records")
    return workspace, expected


def profile(root, workspace, appearance, high_contrast, zoom):
    prefs = root / "prefs"
    prefs.mkdir(parents=True)
    (prefs / "desktop.preferences.json").write_text(json.dumps({"schema_version": 1,
        "workspace": str(workspace)}), encoding="utf-8")
    (prefs / "desktop.ui.json").write_text(json.dumps({"schema_version": 1, "appearance": appearance,
        "high_contrast": high_contrast, "zoom_percent": zoom, "reduce_motion": True,
        "announce_summary": True}), encoding="utf-8")
    return prefs


def assert_citation_versions(items, expected, expanded=False):
    labels = [x.get("value") or x.get("label") or "" for x in items]
    for record in expected:
        meta = f"{STATUSES[record['authority_status']]} · 节选 · 来源 {SOURCE} · 版本 {record['version_id']}"
        require(any(meta in text and (not expanded or TITLE in text) for text in labels),
                f"Missing explicit version/status {record['version_id']}")


def assert_reader_version(items, record):
    metadata = f"版本 {record['version_id']} · 块 {record['block_id']} · 来源 {SOURCE} · {STATUSES[record['authority_status']]}"
    labels = [x.get("value") or x.get("label") or "" for x in items]
    require(labels.count(metadata) == 1, "Selected source must show its exact version, block and status")


def expose_chat_button(driver, selector, zoom):
    """Bring a known control into the chat scrollport before clicking/focusing it.

    Hosted viewport dimensions and native font metrics differ. Use measured
    controls and a bounded scroll instead of assuming a single wheel delta
    makes an off-screen detail button clickable. F6 citation focus is
    separately verified without wheel or pointer pre-scroll.
    """
    inputs = driver.command("find label:输入法律问题")
    require(len(inputs) == 1, "Missing the fixed input dock")
    dock = inputs[0]["bounds"]
    top = 64 * zoom / 100 + 2
    bottom = dock["y"] - 18 * zoom / 100
    scroll_x = round(dock["x"] + dock["width"] / 2)
    scroll_y = round((top + bottom) / 2)
    require(bottom > top, "Chat scrollport is not usable")
    for _ in range(10):
        matches = driver.command("find " + selector)
        require(len(matches) == 1, f"Could not locate {selector}: {matches}")
        button = matches[0]
        bounds = button["bounds"]
        middle = bounds["y"] + bounds["height"] / 2
        if button.get("visible") and top <= bounds["y"] and bounds["y"] + bounds["height"] <= bottom:
            return button
        delta = round(max(100, min(400, abs(middle - scroll_y))))
        direction = -1 if middle > scroll_y else 1
        driver.command(f"scroll {scroll_x} {scroll_y} 0 {direction * delta}")
        driver.command("wait 200")
    raise RuntimeError(f"Could not scroll {selector} into the actual chat viewport: {matches}")


def require_focused_citation_in_viewport(driver, zoom, context):
    matches = driver.command('find "label:原文 1"')
    require(len(matches) == 1, f"{context}: missing first citation {matches}")
    item = matches[0]
    bounds = item["bounds"]
    dock = driver.command("find label:输入法律问题")[0]["bounds"]
    scale = zoom / 100
    top = 64 * scale + 2
    # The fixed form's actual top is its input top minus the scaled padding
    # and 1px border. The short-dock branch is active for a 920px/200% window.
    # Require additional clearance for the focus outline itself, not merely
    # a driver "visible" flag or a heuristic wheel-scroll click margin.
    window_height = int(driver.env["GPUI_KIT_DRIVER_SIZE"].split("x")[1])
    bottom = dock["y"] - (8.32 if window_height <= 528 * scale else 10.4) * scale - 1
    require(item.get("focused") and item.get("visible")
            and top <= bounds["y"] and bounds["y"] + bounds["height"] + 5 <= bottom,
            f"{context}: first citation must be in the usable scrollport, not behind the dock: "
            f"{item}; usable={top}..{bottom}")
    return bounds


def driver_checks(exe, env, workspace, expected, root, size, appearance, contrast, zoom):
    prefs = profile(root, workspace, appearance, contrast, zoom)
    run_env = dict(env, LAWKB_DRIVER_CONFIG_DIR=str(prefs), LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "lock"),
                   LAWKB_DESKTOP_STARTUP_LOG=str(root / "startup.log"), GPUI_KIT_DRIVER="stdin",
                   GPUI_KIT_DRIVER_SIZE=size)
    with VersionDriver(exe, run_env, root) as d:
        d.command("wait 800")
        d.command("click label:输入法律问题")
        d.command("type " + QUERY)
        d.command("key enter")
        d.command("wait 3600")
        assert_citation_versions(d.command("find role:label"), expected)
        # No wheel/pointer pre-scroll: F6 itself must reveal the citation even
        # when the first evidence row is hidden behind the fixed dock at 200%.
        before = d.command('find "label:原文 1"')[0]
        d.command("click label:输入法律问题")
        d.command("key f6")
        d.command("wait 250")
        first = require_focused_citation_in_viewport(d, zoom, "initial F6")
        if zoom == 100 and before.get("visible"):
            dock_y = d.command("find label:输入法律问题")[0]["bounds"]["y"]
            old = before["bounds"]
            if 74 <= old["y"] and old["y"] + old["height"] <= dock_y - 28:
                require(abs(first["y"] - old["y"]) <= 1,
                        f"F6 moved an already fully visible row: {old} -> {first}")
        print(f"PASS: initial F6 {size} {zoom}% before {before['bounds']} "
              f"visible={before.get('visible')} -> {first}")
        expose_chat_button(d, "label:展开检索详情", zoom)
        d.command("click label:展开检索详情")
        d.command("wait 250")
        expose_chat_button(d, "label:收起检索详情", zoom)
        assert_citation_versions(d.command("find role:label"), expected, expanded=True)
        d.command("click label:收起检索详情")
        d.command("wait 250")
        require(len(d.command("find label:展开检索详情")) == 1, "Detail did not collapse")
        d.command("click label:输入法律问题")
        d.command("key f6")
        d.command("wait 250")
        require_focused_citation_in_viewport(d, zoom, "F6 after detail collapse")
        d.command("key enter")
        d.command("wait 600")
        assert_reader_version(d.command("find role:label"), expected[0])
        d.command("click id:reader-next")
        d.command("wait 600")
        assert_reader_version(d.command("find role:label"), expected[1])
        d.command("click id:reader-previous")
        d.command("wait 400")
        assert_reader_version(d.command("find role:label"), expected[0])
        d.command("key escape")
        d.command("wait 300")
        require_focused_citation_in_viewport(d, zoom, "Escape from reader")


def native_uia(exe, env, workspace, expected, root):
    root.mkdir()
    prefs = profile(root / "settings", workspace, "light", False, 100)
    path = root / "expected.json"
    path.write_text(json.dumps(expected, ensure_ascii=False), encoding="utf-8")
    run_env = dict(env, LAWKB_DRIVER_CONFIG_DIR=str(prefs), LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "lock"),
                   LAWKB_DESKTOP_STARTUP_LOG=str(root / "startup.log"), GPUI_KIT_DRIVER="stdin",
                   GPUI_KIT_DRIVER_SIZE="1440x920")
    with subprocess.Popen([exe], cwd=exe.parent, env=run_env, stdin=subprocess.PIPE,
                          stdout=subprocess.DEVNULL, stderr=subprocess.PIPE) as child:
        try:
            result = subprocess.run(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "RemoteSigned", "-File",
                       ROOT / "scripts/test-desktop-uia.ps1", "-DesktopProcessId", str(child.pid),
                       "-MultiEvidenceQuery", QUERY, "-ReaderExpectationsPath", str(path)],
                       capture_output=True, timeout=100)
        finally:
            try:
                _, stderr = child.communicate(timeout=8)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()
                raise
        print(result.stdout.decode("utf-8", errors="replace"), end="")
        persistence = uia_note_persistence(workspace)
        startup_path = root / "startup.log"
        startup = startup_path.read_text(encoding="utf-8", errors="replace")[-1800:] if startup_path.is_file() else "<missing>"
        require(result.returncode == 0 and child.returncode == 0 and persistence["ok"],
                f"Native version UIA failed: {result.stderr.decode('utf-8', errors='replace')[-1800:]} "
                f"{stderr.decode('utf-8', errors='replace')[-1200:]}; "
                f"startup={startup!r}; synthetic note persistence={persistence}")


def check_quick_note(exe, workspace, expected, root, env):
    """Cancel writes nothing; saving explicitly binds to the selected revision."""
    root.mkdir()
    prefs = profile(root / "profile", workspace, "light", False, 100)
    run_env = dict(env, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="1440x920",
                   LAWKB_DRIVER_CONFIG_DIR=str(prefs), LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "lock"))
    def records():
        uri = (workspace / "library.sqlite3").as_uri() + "?mode=ro"
        with closing(sqlite3.connect(uri, uri=True)) as db:
            return set(db.execute("select n.id, a.version_id, r.body from notes n "
                                  "join note_anchors a on a.note_id=n.id "
                                  "join note_revisions r on r.note_id=n.id"))
    before = records()
    with VersionDriver(exe, run_env, root) as driver:
        cmd = driver.command
        cmd("wait 600")
        cmd("click label:输入法律问题")
        cmd("type " + json.dumps(QUERY, ensure_ascii=False))
        cmd("key enter")
        for _ in range(60):
            cmd("wait 150")
            if cmd('find "label:原文 1"'):
                break
        else:
            raise RuntimeError("Expected versioned source was not available")
        def open_note():
            expose_chat_button(driver, "label:记录引用笔记", 100)
            cmd("click id:quick-note")
            cmd("wait 220")
            require(cmd("find label:条文笔记正文"), "No accessible quick-note editor")
            require(expected[0]["version_id"] in str(cmd("find id:quick-note-anchor")),
                    "Note does not show the exact target revision")
        open_note()
        cmd("type 不保存的合成笔记")
        cmd("key escape")
        cmd("wait 250")
        require(not cmd("find label:条文笔记正文") and records() == before,
                "Cancelling a quick note wrote data or left the editor open")
        open_note()
        body = "核对试用期约定与解除理由。"
        cmd("type " + body)
        require(records() == before, "Editing must not write before confirmation")
        cmd("click id:quick-note-save")
        for _ in range(30):
            cmd("wait 150")
            new = records() - before
            if new:
                break
        require(len(new) == 1 and next(iter(new))[1:] == (expected[0]["version_id"], body),
                "One confirmed note must bind to the version that was displayed")


def check_pending_index(exe, cli, workspace, root, env):
    """A real import after indexing should not be presented as fully covered."""
    root.mkdir()
    doc = root / "pending.md"
    doc.write_text("# 待索引合成资料\n\n第一条 这是一份只用于回归的合成记录。", encoding="utf8")
    subprocess.run([cli, "--workspace", workspace, "import", doc], cwd=cli.parent,
                   env=dict(env, LAWKB_CONFIG_DIR=str(root / "cli-config")), check=True,
                   stdout=subprocess.DEVNULL, timeout=90)
    prefs = profile(root / "profile", workspace, "light", False, 100)
    run_env = dict(env, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="1440x920",
                   LAWKB_DRIVER_CONFIG_DIR=str(prefs), LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "lock"),
                   LAWKB_DESKTOP_STARTUP_LOG=str(root / "startup.log"))
    with VersionDriver(exe, run_env, root) as driver:
        cmd = driver.command
        def search():
            cmd("click label:输入法律问题")
            cmd("key cmd-a" if sys.platform == "darwin" else "key ctrl-a")
            cmd("type " + QUERY)
            cmd("key enter")
            for _ in range(40):
                cmd("wait 100")
                if cmd('find "label:原文 1"'):
                    return
            raise RuntimeError("Expected sufficient evidence from the original active index")
        cmd("wait 700")
        search()
        require(cmd("find id:pending-index-title"), "Pending import missing from search")
        cmd("click label:查看索引状态")
        cmd("wait 220")
        require(cmd("find label:刷新状态"), "Index status action did not navigate to maintenance")
        cmd("click label:重建索引")
        for _ in range(70):
            cmd("wait 150")
            if any("待处理或未索引条目估计：0" in str(row) for row in cmd("find role:label")):
                break
        else:
            raise RuntimeError("Index inventory did not reach zero pending items after rebuilding")
        cmd("click label:返回对话")
        cmd("wait 200")
        search()
        require(not cmd("find id:pending-index-title"), "Pending warning survived successful rebuild")


def windows_reduces_motion():
    # GPUI Base reads SPI_GETCLIENTAREAANIMATION at startup. False in the
    # preferences file means follow the system, not force animations on.
    import ctypes
    from ctypes import wintypes

    enabled = wintypes.BOOL()
    if not ctypes.windll.user32.SystemParametersInfoW(0x1042, 0, ctypes.byref(enabled), 0):
        raise RuntimeError("Cannot read the system animation preference")
    return not enabled.value


SCROLL_FRAME = r"search scroll (\d+) (\d+) ([\-\d.]+) (true|false)"
SCROLL_INSTANT = r"search scroll (\d+) instant ([\-\d.]+)"


def scroll_ready(observed, reduced):
    frames = re.findall(SCROLL_FRAME, observed)
    instant = re.findall(SCROLL_INSTANT, observed)
    if reduced:
        require(not frames, "Animation ran despite Windows reduced motion")
        return len(instant) == 1
    require(not instant, "Unexpected instant scroll with animations enabled")
    return (len(frames) >= 2 and frames[-1][0] == frames[0][0]
            and frames[-1][2] != frames[0][2] and frames[-1][3] == "false"
            and int(frames[-1][1]) < 145)


def check_local_result_action_focus(exe, workspace, root, env):
    """Real 760x640 high-zoom focus and actual interrupted search motion.

    Unlike a visibility boolean the complete action rectangle must fit above
    the composer, with the native focus still on that exact control.
    """
    reduced = windows_reduces_motion()
    prefs = profile(root, workspace, "dark", True, 200)
    ui = prefs / "desktop.ui.json"
    data = json.loads(ui.read_text(encoding="utf-8"))
    data["reduce_motion"] = False
    ui.write_text(json.dumps(data), encoding="utf-8")
    log = root / "startup.log"
    run_env = dict(env, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="760x640",
                   LAWKB_DRIVER_CONFIG_DIR=str(prefs), LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "lock"),
                   LAWKB_DESKTOP_STARTUP_LOG=str(log))
    with VersionDriver(exe, run_env, root) as driver:
        cmd = driver.command

        def find(selector):
            return cmd("find " + json.dumps(selector, ensure_ascii=False))

        def one(selector):
            rows = find(selector)
            require(len(rows) == 1, f"Expected one real control {selector}: {rows}")
            return rows[0]

        def focused_action(label):
            el = one("label:" + label)
            viewport = one("id:conversation-scroll")["bounds"]
            rect = el["bounds"]
            require(el.get("role") == "button" and el.get("focused") and el.get("visible")
                    and rect["y"] >= viewport["y"]
                    and rect["y"] + rect["height"] <= viewport["y"] + viewport["height"] + 1,
                    f"Focused {label} clipped by fixed composer: {el}, clip {viewport}")
            return rect

        def submit(query):
            cmd("click " + json.dumps("label:输入法律问题", ensure_ascii=False))
            cmd("key ctrl-a")
            cmd("type " + json.dumps(query, ensure_ascii=False))
            cmd("key enter")

        def wait_search():
            for _ in range(70):
                cmd("wait 150")
                if find("label:原文 1"):
                    return
            raise RuntimeError("Expected actual synthetic result before navigating")

        cmd("wait 700")
        submit(QUERY)
        wait_search()
        cmd("wait 400")
        names = [row["label"] for row in find("role:button")
                 if re.fullmatch(r"原文 \d+", row.get("label") or "")]
        names.sort(key=lambda name: int(name.split()[-1]))
        require(len(names) >= 2, "Expected distinct local reference rows")
        cmd("key f6")
        cmd("wait 200")
        actions = names + ["记录引用笔记", "预览模型外发内容"]
        for i, label in enumerate(actions):
            focused_action(label)
            if i < len(actions) - 1:
                cmd("key tab")
                cmd("wait 200")
        cmd("key shift-tab")
        cmd("wait 200")
        focused_action("记录引用笔记")
        cmd("key enter")
        cmd("wait 250")
        require(find("label:条文笔记正文"), "Visible keyboard action did not open quick note")
        cmd("key escape")
        cmd("wait 300")
        focused_action("记录引用笔记")

        # Observe actual intermediate animation frames, not an artificial wait
        # or a simulated offset. Reverse Tab from the composer enters the lower
        # action while the new search is moving, then forward/reverse tests the
        # newly visible actions without any driver pre-scroll.
        before = len(log.read_text(encoding="utf-8"))
        submit(QUERY.removeprefix("第一条 "))
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            observed = log.read_text(encoding="utf-8")[before:]
            if scroll_ready(observed, reduced):
                break
            time.sleep(0.005)
        else:
            frames = re.findall(SCROLL_FRAME, observed)
            if reduced:
                raise RuntimeError("No instant scroll under Windows reduced motion")
            if not frames:
                raise RuntimeError("No animation frames from the new search")
            if any(done == "true" for _, _, _, done in frames):
                raise RuntimeError("Motion completed before the interrupt window")
            raise RuntimeError("No distinct intermediate position before the deadline")
        cmd("key shift-tab")
        cmd("wait 280")
        focused_action("预览模型外发内容")
        cmd("key shift-tab")
        cmd("wait 220")
        focused_action("记录引用笔记")
        cmd("key tab")
        cmd("wait 220")
        focused_action("预览模型外发内容")
        cmd("key shift-tab")
        cmd("wait 260")
        position = focused_action("记录引用笔记")
        cmd("wait 500")
        require(focused_action("记录引用笔记") == position,
                "Interrupted automatic search motion stole the user's new focus position")
        settled = log.read_text(encoding="utf-8")[before:]
        if reduced:
            require(scroll_ready(settled, True), "Expected exactly one instant scroll")
        else:
            require(not re.findall(SCROLL_INSTANT, settled)
                    and not any(done == "true" for _, _, _, done in re.findall(SCROLL_FRAME, settled)),
                    "Old search animation continued after the keyboard action")

        # Completion feedback shares only the otherwise unused footer space.
        # Neither the input nor a visible focused action may shift or overlap.
        compact = one("id:compact-search-complete")["bounds"]
        composer = one("label:输入法律问题")["bounds"]
        send = one("label:混合检索")["bounds"]

        def overlaps(a, b):
            return (a["x"] < b["x"] + b["width"] and b["x"] < a["x"] + a["width"]
                    and a["y"] < b["y"] + b["height"] and b["y"] < a["y"] + a["height"])

        require(not overlaps(compact, composer) and not overlaps(compact, send),
                f"Compact search completion obstructs the input or send control: {compact}")
        for _ in range(40):
            if not find("id:compact-search-complete"):
                break
            cmd("wait 100")
        else:
            raise RuntimeError("Transient compact search completion did not expire")
        require(one("label:输入法律问题")["bounds"] == composer
                and one("label:混合检索")["bounds"] == send
                and focused_action("记录引用笔记") == position,
                "Search completion expiry changed composer geometry or keyboard focus")
    mode = "system reduced motion (instant)" if reduced else "interrupted animation"
    print(f"PASS: short high-zoom local result actions, {mode}, visible keyboard return, non-obstructing completion")
    if os.environ.get("GITHUB_ACTIONS") == "true":
        print(f"::notice title=Windows result focus::Verified {mode}")


def smoke(binaries, root, check_native_uia):
    cli = stage(binaries, root / "cli", "cli")
    exe = stage(binaries, root / "desktop", "desktop")
    for tool in (cli, exe):
        shutil.copyfile(ROOT / "config/evidence-policy.json", tool.parent / "evidence-policy.json")
    env = make_environment()
    workspace, expected = prepare_library(cli, root, env)
    for name, size, appearance, contrast, zoom in (
        ("light", "1440x920", "light", False, 100),
        ("dark", "780x860", "dark", False, 100),
        ("contrast200", "1440x920", "light", True, 200),
    ):
        driver_checks(exe, env, workspace, expected, root / name, size, appearance, contrast, zoom)
    if check_native_uia and os.name == "nt":
        native_uia(exe, env, workspace, expected, root / "uia")
    check_quick_note(exe, workspace, expected, root / "quick-note", env)
    if os.name == "nt":
        check_local_result_action_focus(exe, workspace, root / "result-focus", env)
    check_pending_index(exe, cli, workspace, root / "pending", env)
    if os.name == "nt":
        for directory, binary in ((cli.parent, cli), (exe.parent, exe)):
            remove_staged_exe(binary)
            remove_staged_exe(directory / "lawkb-worker.exe")
    print("PASS: actual versioned authority records, current-only retrieval, explicit statuses/IDs, light/dark/200%, exact reader paging and keyboard focus")


@contextmanager
def annotate_windows_ci_failure():
    """Expose only a known stage and repository line; never disclose exception text."""
    try:
        yield
    except Exception as error:
        if os.environ.get("GITHUB_ACTIONS") == "true" and os.environ.get("RUNNER_OS") == "Windows":
            stages = {"prepare_library": "fixture", "driver_checks": "driver-layout",
                      "native_uia": "native-uia", "check_quick_note": "quick-note",
                      "check_local_result_action_focus": "result-focus",
                      "check_pending_index": "pending-index"}
            stage, location = "entry-or-cleanup", ""
            frame = error.__traceback__
            while frame is not None:
                code = frame.tb_frame
                if code.f_globals is globals() and code.f_code.co_name != "annotate_windows_ci_failure":
                    stage = stages.get(code.f_code.co_name, stage)
                    location = f",line={frame.tb_lineno}"
                frame = frame.tb_next
            print(f"::error file=tools/smoke_versioned_reader.py{location},"
                  f"title=Versioned citation smoke::Windows stage: {stage}", flush=True)
        raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, default=ROOT / "target/debug")
    parser.add_argument("--native-uia", action="store_true", help="Also exercise real Windows UIA")
    args = parser.parse_args()
    with annotate_windows_ci_failure(), tempfile.TemporaryDirectory(prefix="lawkb-versions-") as directory:
        smoke(args.bin_dir.resolve(), Path(directory), args.native_uia)
