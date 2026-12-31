"""Verify reading position, setting filters and long drafts with a synthetic library."""
import argparse
import json
from pathlib import Path
import tempfile

from smoke_chat_sessions import drive
from smoke_desktop_navigation import ROOT, require
from smoke_reader_zoom import prepare_reader


def smoke(binaries, root):
    exe, env, mod, query, setup = prepare_reader(binaries, root)
    env["GPUI_KIT_DRIVER_SIZE"] = "1280x600"
    draft = "长段落草稿仅用于本地界面测试。" * 140
    field = "id:tuning-evidence-cjk_overlap-strong_min_bigrams"
    # Bound the whole sequence, including typing the full long draft on hosted runners.
    rows = drive(exe, env, setup + f"""click label:返回对话
click label:输入法律问题
type {query}
key enter
wait 1900
scroll 760 395 0 -260
wait 200
click label:输入法律问题
key {mod}-a
find "label:原文 1"
key {mod}-,
wait 240
click label:中文匹配
wait 240
find {field}
scroll 390 385 0 -300
wait 240
find {field}
click label:界面与无障碍
wait 240
find id:zoom-select
click label:中文匹配
wait 240
find {field}
key {mod}-f
type 证据与拒答
wait 250
key {mod}-f
type 检索调优
wait 250
find id:settings-search
key {mod}-a
key backspace
wait 250
find {field}
key {mod}-f
type 工作区
wait 250
click label:工作区与资料
wait 250
find id:workspace-input
click label:返回对话
wait 250
find "label:原文 1"
type {draft}
wait 300
find label:输入法律问题
find "label:原文 1"
key {mod}-n
wait 250
type 另一份草稿
click {json.dumps('label:' + query, ensure_ascii=False)}
wait 250
find "label:原文 1"
find label:输入法律问题
click "label:新对话 2"
wait 250
find label:输入法律问题
quit
""", timeout=240)
    require(len(rows) == 14 and all(len(row) == 1 for row in rows), "Missing return controls")
    (before, top, deep, appearance, back, search, cleared, workspace, returned, typed,
     first, resumed, restored, other) = (row[0] for row in rows)
    require(top["bounds"]["y"] - deep["bounds"]["y"] >= 200, "Fixture did not scroll")
    require(deep["bounds"] == back["bounds"] == cleared["bounds"], "Category offset lost")
    require(appearance["visible"] and workspace["visible"], "Explicit category switch lost")
    require(search["focused"] and search["value"] == "检索调优", "Find did not replace query")
    require(before["bounds"] == returned["bounds"] and first["bounds"] == resumed["bounds"],
            "Reading position changed after page or session switch")
    require(all(x["focused"] and x["value"] == draft for x in (typed, restored)),
            "Selection, focus or long draft lost")
    require(other["value"] == "另一份草稿", "Second draft lost")
    print(f"PASS: category scroll, search, chat position, selection and {len(draft)}-character draft")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, default=ROOT / "target/debug")
    with tempfile.TemporaryDirectory(prefix="lawkb-return-") as directory:
        smoke(parser.parse_args().bin_dir.resolve(), Path(directory))
