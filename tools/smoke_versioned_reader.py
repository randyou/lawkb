"""Native offline regression with real imported version records and synthetic text.

Two same-title authority records have different explicit version identities and
status/effectivity dates. This tests display and binding, not work aggregation
or the correctness of real legal advice. Run with desktop driver, CLI and worker.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from smoke_chat_sessions import drive
from smoke_desktop_navigation import ROOT, require, stage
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


def driver_checks(exe, env, workspace, expected, root, size, appearance, contrast, zoom):
    prefs = profile(root, workspace, appearance, contrast, zoom)
    run_env = dict(env, LAWKB_DRIVER_CONFIG_DIR=str(prefs), LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "lock"),
                   LAWKB_DESKTOP_STARTUP_LOG=str(root / "startup.log"), GPUI_KIT_DRIVER="stdin",
                   GPUI_KIT_DRIVER_SIZE=size)
    scroll = "scroll 800 500 0 -400\nwait 200\n" if zoom == 200 else ""
    rows = drive(exe, run_env, f"""wait 800
click label:输入法律问题
type {QUERY}
key enter
wait 3600
find role:label
{scroll}click label:展开检索详情
wait 250
find label:收起检索详情
find role:label
click label:收起检索详情
wait 250
find label:展开检索详情
click label:输入法律问题
key f6
wait 250
find "label:原文 1"
key enter
wait 600
find role:label
click id:reader-next
wait 600
find role:label
click id:reader-previous
wait 400
find role:label
key escape
wait 300
find "label:原文 1"
quit
""")
    require(len(rows) == 9, f"Expected nine snapshots, got {len(rows)}")
    collapsed, expand_btn, expanded, collapse_btn, focus, first, second, previous, returned = rows
    assert_citation_versions(collapsed, expected)
    assert_citation_versions(expanded, expected, expanded=True)
    require(len(expand_btn) == len(collapse_btn) == 1, "Detail did not toggle")
    require(len(focus) == len(returned) == 1 and focus[0].get("focused") and returned[0].get("focused"),
            "Version citation must be keyboard-reachable and regain focus on Escape")
    for actual, record in ((first, expected[0]), (second, expected[1]), (previous, expected[0])):
        assert_reader_version(actual, record)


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
        require(result.returncode == 0 and child.returncode == 0,
                f"Native version UIA failed: {result.stderr.decode('utf-8', errors='replace')[-1800:]} "
                f"{stderr.decode('utf-8', errors='replace')[-1200:]}")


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
    if os.name == "nt":
        for directory, binary in ((cli.parent, cli), (exe.parent, exe)):
            remove_staged_exe(binary)
            remove_staged_exe(directory / "lawkb-worker.exe")
    print("PASS: actual versioned authority records, current-only retrieval, explicit statuses/IDs, light/dark/200%, exact reader paging and keyboard focus")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, default=ROOT / "target/debug")
    parser.add_argument("--native-uia", action="store_true", help="Also exercise real Windows UIA")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="lawkb-versions-") as directory:
        smoke(args.bin_dir.resolve(), Path(directory), args.native_uia)
