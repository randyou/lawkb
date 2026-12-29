"""Native GPUI lexicon editor: drafts, ordered chips and advanced JSON."""
import json
import sys

from smoke_chat_sessions import NativeDriver
from smoke_desktop_navigation import require
from smoke_settings_navigation import select_category


def check_lexicon_editor(exe, env, root, *, zoom_percent=100):
    """Only edit an isolated profile. No model or network is involved."""
    mod = "cmd" if sys.platform == "darwin" else "ctrl"
    path = "/evidence/lexicons/generic_legal_bigrams"
    profile = root / "lexicon-profile"
    profile.mkdir()
    if zoom_percent != 100:
        (profile / "desktop.ui.json").write_text(json.dumps(dict(
            schema_version=1, appearance="light", high_contrast=True,
            zoom_percent=zoom_percent, reduce_motion=True, announce_summary=True,
        )), encoding="utf-8")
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
        select_category(d, "词表与主张方向")
        add = element('"label:新增 词表 · 法律通用二元组"')
        idx = add["path"][-1].split("-")[-1]
        raw = '"label:词表 · 法律通用二元组 高级 JSON"'
        add = f"id:term-add-{idx}"
        toggle = f"id:toggle-json-{idx}"
        insert = f"id:add-term-{idx}"
        def chip(n, op):
            return f"id:term-{idx}-{n}-{op}"
        closed = element(toggle)
        require(closed["role"] == "button" and closed.get("expanded") is False
                and closed["bounds"]["height"] >= 24 and closed["bounds"]["width"] >= 24,
                "Advanced JSON disclosure lost its collapsed semantics or minimum target")
        require(not cmd("find " + raw), "Advanced JSON unexpectedly displaced normal controls")
        first = element(chip(0, "remove"))["label"].removeprefix("删除词条 ")
        second = element(chip(1, "remove"))["label"].removeprefix("删除词条 ")
        require(first != second and element(chip(0, "up"))["disabled"], "Invalid order guard")
        controls = [element(chip(0, op))["bounds"] for op in ("up", "down", "remove")]
        require(all(b["width"] >= 24 and b["height"] >= 24 for b in controls),
                "Lexicon chip control fell below the minimum target")
        require(all(b["x"] - (a["x"] + a["width"]) >= 7
                    for a, b in zip(controls, controls[1:])),
                "Lexicon chip controls lost their independent spacing")
        hit(add)
        cmd("key tab")
        require(element(insert)["focused"], "Keyboard did not advance to Add")
        cmd("key tab")
        require(element(chip(0, "down"))["focused"], "Keyboard did not skip disabled Up")
        cmd("key enter")
        cmd("wait 120")
        require(element(chip(1, "remove"))["label"] == "删除词条 " + first, "Keyboard move down failed")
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
        cmd("key tab")
        require(element(insert)["focused"], "Keyboard could not reach Add after editing")
        cmd("key enter")
        cmd("wait 120")
        require(element(add)["focused"] and element(add)["value"] == ""
                and element(summary)["value"] != original, "Add did not retain input focus")
        require(not config.exists(), "Unsaved edits reached disk")
        # Exercise a ten-character term using real text measurement rather
        # than assuming CJK text has a fixed advance on every platform.
        long_term = "合成测试词条甲乙丙丁"
        hit(add)
        cmd("type " + long_term)
        hit(insert)
        labels = [e for e in cmd("find role:label")
                  if e["path"][-1].startswith(f"term-label-{idx}-")]
        long_label = next(e for e in labels if e["value"] == long_term)
        long_index = int(long_label["path"][-1].split("-")[-1])
        first_bounds = element(f"id:term-label-{idx}-0")["bounds"]
        long_bounds = long_label["bounds"]
        if element(summary)["bounds"]["width"] >= 260 * zoom_percent / 100:
            require(long_bounds["height"] <= first_bounds["height"] + 2
                    and long_bounds["width"] > first_bounds["width"],
                    "Long lexicon term wrapped despite sufficient room")
        long_controls = [element(chip(long_index, op))["bounds"]
                         for op in ("up", "down", "remove")]
        require(all(b["width"] >= 24 and b["height"] >= 24 for b in long_controls)
                and long_controls[0]["x"] >= long_bounds["x"] + long_bounds["width"] + 7
                and all(b["x"] - (a["x"] + a["width"]) >= 7
                        for a, b in zip(long_controls, long_controls[1:])),
                "Long lexicon term overlapped or shrank independent controls")
        require(not config.exists(), "Long unsaved term reached disk")
        hit(toggle)
        require(element(toggle).get("expanded") is True,
                "Advanced JSON disclosure did not report expanded state")
        draft = json.loads(element(raw)["value"])
        require(draft[-2:] == ["验收", long_term] and draft[:2] == [first, second],
                "Raw editor lost ordered draft")
        # GPUI buttons intentionally do not acquire focus on pointer press.
        hit(toggle)
        require(element(toggle).get("expanded") is False and not cmd("find " + raw),
                "Pointer collapse kept advanced editor in the focus tree")
        # The next field's input follows the collapsed disclosure in tab order.
        # Approach backward to avoid traversing three controls per dictionary term.
        summary_rows = sorted(
            (e for e in cmd("find role:label") if e["path"][-1].startswith("list-summary-")),
            key=lambda e: e["bounds"]["y"],
        )
        current = next(i for i, e in enumerate(summary_rows) if e["path"][-1] == f"list-summary-{idx}")
        next_idx = summary_rows[current + 1]["path"][-1].split("-")[-1]
        hit(f"id:term-add-{next_idx}")
        cmd("key shift-tab")
        cmd("wait 100")
        require(element(toggle)["focused"], "Keyboard did not reach the disclosure")
        cmd("key enter")
        cmd("wait 120")
        require(element(toggle)["focused"] and element(toggle).get("expanded") is True
                and json.loads(element(raw)["value"]) == draft,
                "Keyboard reopening lost the draft or disclosure focus")
        cmd("key space")
        cmd("wait 120")
        require(element(toggle)["focused"] and element(toggle).get("expanded") is False
                and not cmd("find " + raw), "Keyboard collapse lost focus, state or editor removal")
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
