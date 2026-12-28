"""Long original text and note focus at 200% zoom with an isolated GPUI driver."""
import argparse
import json
import os
from pathlib import Path
import sys
import tempfile

from smoke_chat_sessions import drive
from smoke_desktop_navigation import ROOT, require, stage


def prepare_reader(binaries, root):
    exe = stage(binaries, root / "desktop", "desktop")
    workspace = root / "workspace"
    workspace.mkdir()
    article = root / "sample.md"
    query = "第一条 合成测试资料用于验证本地检索和原文定位。"
    article.write_text(
        "# 合成测试条款（非真实法律）\n\n" + query
        + "".join(f"第{i}项仅供界面验收，不得作为真实法律依据。" for i in range(1, 25))
        + "\n\n第二条 合成测试资料不包含任何个人信息。"
        + "".join(f"第{i}项仅供原文滚动测试，不得作为真实法律依据。" for i in range(1, 25)),
        encoding="utf-8",
    )
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith(("LAWKB_", "GPUI_KIT_DRIVER", "ORT_"))}
    env["PATH"] = os.path.join(os.environ["SystemRoot"], "System32") if os.name == "nt" else os.defpath
    env.update(LAWKB_DRIVER_CONFIG_DIR=str(root / "preferences"),
               LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "desktop.lock"),
               LAWKB_DESKTOP_STARTUP_LOG=str(root / "startup.log"),
               HF_HUB_OFFLINE="1", TRANSFORMERS_OFFLINE="1",
               GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="780x860")
    mod = "cmd" if sys.platform == "darwin" else "ctrl"
    setup = f"""wait 600
click label:设置
wait 200
click id:workspace-input
type {json.dumps(str(workspace), ensure_ascii=False)}
click label:打开工作区
wait 1100
click id:import-input
type {json.dumps(str(article), ensure_ascii=False)}
click label:导入并索引
wait 2100
"""
    return exe, env, mod, query, setup


def smoke(binaries, root):
    exe, env, mod, query, setup = prepare_reader(binaries, root)
    bottom = "scroll 620 410 0 -1600\nwait 120\n" * 4
    rows = drive(exe, env, setup + f"""click id:settings-category-select
click label:界面与无障碍
wait 200
click id:zoom-select
click label:200%
wait 240
key {mod}-s
wait 350
click label:返回对话
click label:输入法律问题
type {query}
key enter
wait 3700
scroll 390 410 0 -495
wait 250
click "label:原文 1"
wait 700
find id:copy-authoritative-text
{bottom}click id:open-note-editor
wait 350
find id:note-input
find id:create-note
type 甲条草稿
click id:reader-next
wait 700
find id:note-input
find id:copy-authoritative-text
{bottom}click id:note-input
type 乙条草稿
click id:reader-previous
wait 700
find id:note-input
find id:copy-authoritative-text
click id:reader-next
wait 700
find id:note-input
key escape
wait 350
find "label:原文 1"
quit
""")
    require(len(rows) == 9 and all(len(row) == 1 for row in rows), "Missing reader controls")
    first, editor, save, empty, second, draft_a, back, draft_b, citation = (row[0] for row in rows)
    for control in (editor, save, citation):
        b = control["bounds"]
        require(control["visible"] and 0 <= b["x"] and b["x"] + b["width"] <= 780
                and 128 <= b["y"] and b["y"] + b["height"] <= 860,
                f"Control outside viewport: {b}")
    require(editor["focused"] and citation["focused"], "Note or return focus was lost")
    require(first["bounds"]["y"] > 860 and second["bounds"]["y"] > 860
            and first["bounds"]["y"] == back["bounds"]["y"], "Scroll position not reset")
    require([x["value"] for x in (empty, draft_a, draft_b)] == ["", "甲条草稿", "乙条草稿"],
            "Draft leaked between original texts")
    print("PASS: 200% long reader, visible note focus, paging, isolated drafts, Escape")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, default=ROOT / "target/debug")
    with tempfile.TemporaryDirectory(prefix="lawkb-reader-") as directory:
        smoke(parser.parse_args().bin_dir.resolve(), Path(directory))
