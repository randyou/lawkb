"""Actual session rail regression: short/high-zoom viewport, native keyboard
navigation, local drafts, reading position, and history confirmation.

Uses an isolated synthetic workspace and test preferences. No real clipboard,
model service, or production user workspace is used.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile

from smoke_desktop_navigation import ROOT, require, stage
from smoke_versioned_reader import VersionDriver, QUERY, make_environment, prepare_library, profile
from smoke_settings_center import remove_staged_exe


def check_rail(driver, workspace, zoom, record=lambda *_: None, capture=lambda *_: None):
    cmd = driver.command
    width, height = driver.viewport()
    modifier = "cmd" if sys.platform == "darwin" else "ctrl"
    first, second = QUERY, QUERY.removeprefix("第一条 ")
    first_draft, second_draft = "首会话未提交合成草稿", "次会话未提交合成草稿"
    archive = workspace / ".lawkb-desktop" / "history.json"
    require(not archive.exists(), "Test requires a fresh synthetic history")
    text = "label:输入法律问题"
    search = "id:find-chat"

    def find(selector):
        return cmd("find " + json.dumps(selector, ensure_ascii=False))

    def one(selector):
        rows = find(selector)
        require(len(rows) == 1, f"Expected one {selector}: {rows}")
        return rows[0]

    def inside(element, clip=None):
        b = element["bounds"]
        if not element.get("visible"):
            return False
        left, top, right, bottom = 0, 0, width, height
        if clip:
            cb = clip["bounds"]
            left, top = max(left, cb["x"]), max(top, cb["y"])
            right, bottom = min(right, cb["x"] + cb["width"]), min(bottom, cb["y"] + cb["height"])
        return (left <= b["x"] and top <= b["y"] and
                b["x"] + b["width"] <= right + 1 and b["y"] + b["height"] <= bottom + 1)

    def click(selector):
        cmd("click " + json.dumps(selector, ensure_ascii=False))
        cmd("wait 180")

    def key(command):
        cmd("key " + command)
        cmd("wait 280")

    def type_into(selector, value):
        click(selector)
        key(modifier + "-a")
        if value:
            cmd("type " + json.dumps(value, ensure_ascii=False))
        else:
            key("backspace")
        cmd("wait 200")
        require(one(selector)["value"] == value, f"Draft did not match for {selector}")

    def query(question):
        type_into(text, question)
        key("enter")
        for _ in range(60):
            cmd("wait 100")
            if find("label:原文 1") and find("label:原文 2"):
                return
        raise RuntimeError("Synthetic real versioned retrieval did not complete")

    def open_rail():
        opener = find("label:展开会话栏")
        if opener and opener[0]["visible"]:
            click("label:展开会话栏")
        field = one(search)
        # Docked rail might have retained its manual outer offset, unlike the
        # overlay which focuses the search on opening.
        rail = one("id:chat-sessions")
        for _ in range(8):
            if inside(field, rail):
                break
            b = rail["bounds"]
            cmd(f"scroll {int(b['x']+20)} {height//2} 0 420")
            cmd("wait 180")
            field = one(search)
        require(inside(field, rail), f"Search must be reachable: {field}")
        return rail

    def filter_to(value):
        open_rail()
        type_into(search, value)

    def row(title):
        matches = [e for e in find("role:treeitem") if e.get("label") in (title, "当前会话："+title)]
        require(len(matches) == 1, f"Expected precise row {title}: {matches}")
        return matches[0]

    def row_visible(title):
        item = row(title)
        require(inside(item, one("id:chat-list")) and inside(item, one("id:chat-sessions")),
                f"Keyboard target clipped: {title}, {item}")
        return item

    def menu():
        key("tab")
        tree = one("role:tree")
        require(tree.get("focused"), f"Tab did not enter native session tree: {tree}")

    def focus_visible(selector):
        control = one(selector)
        require(control.get("focused") and inside(control, one("id:chat-sessions")),
                f"Focused rail control must be fully visible: {selector} {control}")
        return control

    # A true retrieval and a scrolled original result in each of two sessions.
    query(first)
    type_into(text, first_draft)
    initial_y = one("label:原文 1")["bounds"]["y"]
    field = one(text)["bounds"]
    x = round(field["x"] + field["width"]/2)
    y = round((64*zoom/100+field["y"]-18*zoom/100)/2)
    cmd(f"scroll {x} {y} 0 -300")
    cmd("wait 300")
    original_y = one("label:原文 1")["bounds"]["y"]
    require(initial_y != original_y, "Fixture must have a genuinely scrolled first result")
    key(modifier + "-n")
    query(second)
    type_into(text, second_draft)
    filter_to(first)
    require(len(find("role:treeitem")) == 1, "Exact search must isolate first session")
    first_row = row_visible(first)
    record("filtered-first", {"row": first_row, "rail": one("id:chat-sessions"),
                              "list": one("id:chat-list"), "before_scroll": initial_y,
                              "parked_y": original_y})
    capture("filtered-first")
    menu()
    key("enter")
    require(one(text)["value"] == first_draft and one(text)["focused"], "Keyboard return lost first draft or focus")
    restored = one("label:原文 1")["bounds"]["y"]
    require(abs(restored-original_y) <= 1, f"Reading position changed, {original_y}->{restored}")
    record("restored-first", {"draft": first_draft, "parked_y": original_y, "restored_y": restored})
    require(not archive.exists(), "Session changes must not persist history by default")

    # Several more independent local drafts stress actual native list viewport.
    for i in range(3, 8):
        key(modifier + "-n")
        type_into(text, f"会话{i}未提交合成草稿")
    filter_to("")
    rows = find("role:treeitem")
    require(len(rows) >= 7, f"Seven real sessions expected: {rows}")
    menu()
    key("end")
    end_row = row_visible(first)
    record("keyboard-end", {"target": end_row, "list": one("id:chat-list")})
    capture("keyboard-end")
    key("enter")
    require(one(text)["value"] == first_draft, "End selected wrong session")
    require(abs(one("label:原文 1")["bounds"]["y"]-original_y) <= 1,
            "End did not restore parked conversation scroll")
    filter_to("")
    menu()
    key("home")
    latest = row_visible("新对话 7")
    record("keyboard-home", {"target": latest, "list": one("id:chat-list")})
    key("enter")
    require(one(text)["value"] == "会话7未提交合成草稿", "Home selected wrong session")

    # A no-hit filter must show its empty state; reset without losing prior drafts.
    filter_to("合成不存在的会话检索词 ZZZ")
    no_rows = find("role:treeitem")
    empty_labels = [item for item in find("role:label")
                    if (item.get("label") or item.get("value")) == "没有匹配的会话"]
    record("no-match", {"rows": no_rows, "empty": empty_labels, "filter": one(search)["value"]})
    require(not no_rows and empty_labels, "Invalid filter rendered a real row or missed the empty-state label")
    filter_to(second)
    menu()
    key("home")
    row_visible(second)
    key("enter")
    require(one(text)["value"] == second_draft, "Filtered second session lost draft")
    require(not archive.exists(), "Browsing sessions enabled history")

    # A short rail's outer scrollbar must also respond to a user's wheel
    # while the search retains focus; the focus reveal must not snap it back.
    filter_to("")
    if not inside(one("label:设置"), one("id:chat-sessions")):
        before_outer = one(search)["bounds"]["y"]
        rail_bounds = one("id:chat-sessions")["bounds"]
        cmd(f"scroll {int(rail_bounds['x']+20)} 200 0 -420")
        cmd("wait 500")
        after_outer = one(search)["bounds"]["y"]
        cmd("wait 400")
        require(after_outer < before_outer and one(search)["bounds"]["y"] == after_outer,
                "Manual rail scroll did not move or snapped back on unchanged focus")
        record("outer-manual-scroll", {"before": before_outer, "after": after_outer})
        # Return to the visible search via the real wheel before keyboard checks.
        cmd(f"scroll {int(rail_bounds['x']+20)} 200 0 420")
        cmd("wait 250")
        require(inside(one(search), one("id:chat-sessions")), "Wheel return to search failed")

    # Tab through the native menu and all footer actions without a manual scroll.
    menu()
    key("tab")
    enabled = focus_visible("label:在此工作区保存历史")
    key("tab")
    clear = focus_visible("label:清除会话历史")
    key("tab")
    settings = focus_visible("label:设置")
    record("footer-tab", {"enable": enabled, "clear": clear, "settings": settings})
    capture("footer-tab")
    # Open settings without changing local config, and return to the exact draft.
    key("enter")
    require(find("label:返回对话") and not find(search), "Settings page isolation failed")
    click("label:返回对话")
    require(one(text)["value"] == second_draft, "Settings return lost draft")

    # No hidden default write; clear confirmation must be reachable and cancel
    # cannot clear sessions, then opt-in must persist only submitted history.
    filter_to("")
    menu()
    key("tab")
    focus_visible("label:在此工作区保存历史")
    key("tab")
    focus_visible("label:清除会话历史")
    key("enter")
    require(find("label:确认清除历史") and find("label:取消清除"), "No clear confirmation")
    warning = [x for x in find("role:label") if "确认清除当前工作区历史" in (x.get("value") or "")]
    cancel = focus_visible("label:取消清除")
    require(len(warning) == 1 and inside(warning[0], one("id:chat-sessions")),
            f"Irreversible-action warning not fully readable before confirmation: {warning}")
    record("clear-initial", {"confirm": one("label:确认清除历史"), "cancel": cancel,
                             "warning": warning[0]})
    capture("clear-initial")
    key("tab")
    confirm = focus_visible("label:确认清除历史")
    record("clear-confirm-focused", confirm)
    capture("clear-confirm")
    key("shift-tab")
    focus_visible("label:取消清除")
    key("enter")
    focus_visible("label:清除会话历史")
    require(not find("label:取消清除") and not archive.exists(), "Cancel changed local history")
    filter_to("")
    menu()
    key("tab")
    focus_visible("label:在此工作区保存历史")
    key("enter")
    for _ in range(30):
        cmd("wait 100")
        if archive.is_file():
            break
    require(archive.is_file(), "Explicit opt-in did not create history")
    raw = archive.read_text(encoding="utf-8")
    data = json.loads(raw)
    require(len(data["sessions"]) == 7 and first_draft not in raw and second_draft not in raw
            and "会话7未提交合成草稿" not in raw, "Opt-in history leaked an unsubmitted draft")
    record("history-confirmation", {"cancel": cancel, "explicit_opt_in_sessions": len(data["sessions"]),
                                    "private_drafts_not_persisted": True})
    # Close overlay through Escape without affecting current conversation.
    if width < 864*zoom/100:
        open_rail()
        key("escape")
        require(not find(search) and one(text)["focused"], "Closing rail lost composer focus")
    require(one(text)["value"] == second_draft, "Footer operations changed current local draft")

    # Explicit persistent history now exists. Repeated Enter must activate
    # safe Cancel, and Escape cancels without clearing or rewriting this file.
    filter_to("")
    menu()
    key("tab")
    focus_visible("label:清除会话历史")
    key("enter")
    focus_visible("label:取消清除")
    key("enter")
    focus_visible("label:清除会话历史")
    require(archive.read_text(encoding="utf-8") == raw, "Repeated Enter deleted or rewrote the archive")
    key("enter")
    focus_visible("label:取消清除")
    key("escape")
    focus_visible("label:清除会话历史")
    require(archive.read_text(encoding="utf-8") == raw, "Escape changed the existing archive")
    key("enter")
    focus_visible("label:取消清除")
    key("tab")
    focus_visible("label:确认清除历史")
    # Only this distinct, explicitly focused Confirm may delete this isolated file.
    key("enter")
    for _ in range(20):
        cmd("wait 100")
        if not archive.exists():
            break
    require(not archive.exists() and one(text)["value"] == "" and one(text)["focused"],
            "Explicit synthetic clear did not reset archive and return composer focus")
    record("safe-clear", {"repeat_enter": "cancel, unchanged bytes", "escape": "unchanged bytes",
                          "explicit_confirm": "synthetic archive removed, composer focused"})


def smoke(binaries, root):
    cli = stage(binaries, root / "cli", "cli")
    exe = stage(binaries, root / "desktop", "desktop")
    for tool in (cli, exe):
        shutil.copyfile(ROOT / "config/evidence-policy.json", tool.parent / "evidence-policy.json")
    env = make_environment()
    workspace, _ = prepare_library(cli, root, env)
    prefs = profile(root / "short", workspace, "dark", True, 200)
    run = dict(env, GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE="760x640",
               LAWKB_DRIVER_CONFIG_DIR=str(prefs), LAWKB_DESKTOP_INSTANCE_LOCK=str(root/"lock"),
               LAWKB_DESKTOP_STARTUP_LOG=str(root/"startup.log"))
    with VersionDriver(exe, run, root) as driver:
        driver.command("wait 700")
        check_rail(driver, workspace, 200)
    if os.name == "nt":
        for tool in (cli, exe):
            remove_staged_exe(tool)
            remove_staged_exe(tool.parent/"lawkb-worker.exe")
    print("PASS: native short session list, Home/End/Tab, drafts and reading position, history confirmation/privacy")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, default=ROOT/"target/debug")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="lawkb-short-session-") as directory:
        smoke(args.bin_dir.resolve(), Path(directory))
