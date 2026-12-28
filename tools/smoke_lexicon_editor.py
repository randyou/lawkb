"""Native GPUI lexicon editor: drafts, ordered chips and advanced JSON."""
import json
import sys

from smoke_chat_sessions import NativeDriver
from smoke_desktop_navigation import require


def check_lexicon_editor(exe, env, root):
    """Only edit an isolated profile. No model or network is involved."""
    mod = "cmd" if sys.platform == "darwin" else "ctrl"
    path = "/evidence/lexicons/generic_legal_bigrams"
    profile = root / "lexicon-profile"
    profile.mkdir()
    config = profile / "tuning.user.json"
    with NativeDriver(exe, dict(env, LAWKB_DRIVER_CONFIG_DIR=str(profile)), root) as d:
        cmd = d.command

        def element(selector):
            hits = cmd("find " + selector)
            require(len(hits) == 1, f"Expected one {selector}, found {len(hits)}")
            return hits[0]

        def hit(selector):
            w, h = d.viewport()
            for _ in range(18):
                b = element(selector)["bounds"]
                middle = b["y"] + b["height"] / 2
                if 100 < middle < h - 92:
                    cmd("click " + selector)
                    cmd("wait 120")
                    return
                step = max(80, min(420, round(abs(middle - h / 2))))
                cmd(f"scroll {round(w*.65)} {h//2} 0 {-step if middle > h/2 else step}")
                cmd("wait 140")
            raise RuntimeError(f"Could not reveal {selector} in {w} x {h}")

        cmd("wait 550")
        cmd("click label:设置")
        cmd("wait 200")
        if cmd("find id:settings-category-select"):
            cmd("click id:settings-category-select")
        cmd("click label:词表与主张方向")
        cmd("wait 220")
        add = element('"label:新增 词表 · 法律通用二元组"')
        idx = add["path"][-1].split("-")[-1]
        raw = '"label:词表 · 法律通用二元组 高级 JSON"'
        add = f"id:term-add-{idx}"
        toggle = f"id:toggle-json-{idx}"
        insert = f"id:add-term-{idx}"
        def chip(n, op):
            return f"id:term-{idx}-{n}-{op}"
        require(not cmd("find " + raw), "Advanced JSON unexpectedly displaced normal controls")
        first = element(chip(0, "remove"))["label"].removeprefix("删除词条 ")
        second = element(chip(1, "remove"))["label"].removeprefix("删除词条 ")
        require(first != second and element(chip(0, "up"))["disabled"], "Invalid order guard")
        hit(chip(0, "down"))
        require(element(chip(1, "remove"))["label"] == "删除词条 " + first, "Move down failed")
        hit(chip(1, "up"))
        require(element(chip(0, "remove"))["label"] == "删除词条 " + first, "Move up failed")

        summary = f"id:list-summary-{idx}"
        original = element(summary)["value"]
        hit(add)
        cmd("type " + first)
        hit(insert)
        require(element(summary)["value"] == original and element(add)["focused"],
                "Duplicate input changed the list or lost focus")
        cmd(f"key {mod}-a")
        cmd("type 验收")
        hit(insert)
        require(element(add)["focused"] and element(add)["value"] == ""
                and element(summary)["value"] != original, "Add did not retain input focus")
        require(not config.exists(), "Unsaved edits reached disk")
        hit(toggle)
        draft = json.loads(element(raw)["value"])
        require(draft[-1] == "验收" and draft[:2] == [first, second], "Raw editor lost ordered draft")
        hit(toggle)
        require(not cmd("find " + raw), "Collapse kept advanced editor in the focus tree")
        hit(chip(0, "remove"))
        cmd(f"key {mod}-s")
        cmd("wait 350")
        saved = json.loads(config.read_bytes())["overrides"][path]
        require(saved == draft[1:], "Saved override does not match the visible ordered draft")
        hit(toggle)
        hit(raw)
        cmd(f"key {mod}-a")
        cmd("type [")
        cmd(f"key {mod}-s")
        cmd("wait 300")
        error = element(raw)
        require(error["value"] == "[" and error["focused"], "Invalid JSON lost text/focus")
        require(json.loads(config.read_bytes())["overrides"][path] == saved, "Invalid JSON persisted")
    print("PASS: lexicon ordering, duplicate guard, focus, advanced draft and validated persistence")
