"""M4 settings smoke using only the staged desktop, isolated preferences and no model.

Run on a native test session (Linux can use Xvfb). This is a driver test, not
a real screen-reader, contrast-measurement or platform IME acceptance.
"""
import argparse
import json
import os
from pathlib import Path
import tempfile
import time

from smoke_desktop_navigation import ROOT, require, stage
from smoke_settings_navigation import select_category
from smoke_chat_sessions import NativeDriver, drive, field_value


def remove_staged_exe(path):
    """Retry only a transient Windows sharing violation after the driver exited."""
    delays = iter((0.05, 0.1, 0.2, 0.4, 0.8, 1.6))
    while True:
        try:
            path.unlink(missing_ok=True)
            return
        except PermissionError as error:
            delay = next(delays, None)
            if getattr(error, "winerror", None) != 32 or delay is None:
                raise
            time.sleep(delay)


def check_minimum_welcome(exe, env, root):
    profile = root / "minimum-welcome"
    profile.mkdir()
    (profile / "desktop.ui.json").write_text(json.dumps(dict(
        schema_version=1, appearance="dark", zoom_percent=200,
        high_contrast=True, reduce_motion=True, announce_summary=True,
    )), encoding="utf-8")
    with NativeDriver(exe, dict(env, GPUI_KIT_DRIVER_SIZE="760x520",
                               LAWKB_DRIVER_CONFIG_DIR=str(profile)), root) as d:
        d.command("wait 850")
        buttons = d.command("find id:empty-library-settings")
        editors = d.command("find label:输入法律问题")
        require(len(buttons) == len(editors) == 1, "Missing welcome action or composer")
        button, editor = buttons[0], editors[0]
        width, height = d.viewport()
        box = button["bounds"]
        require(button["visible"] and editor["visible"]
                and 0 <= box["x"] < box["x"] + box["width"] <= width
                and 0 <= box["y"] < box["y"] + box["height"] <= editor["bounds"]["y"] <= height,
                f"Workspace action obscured at {width}x{height}: {box}, {editor['bounds']}")
        d.run("click id:empty-library-settings\nwait 400")
        require(any(x["visible"] for x in d.command("find id:settings-search")),
                "Workspace action did not open settings")
        # InvokePattern targets a control's center before it can scroll into view.
        # Do not tab to the action first: that would mask a clipped initial target.
        for target in ("workspace-input", "pick-workspace", "open"):
            nodes = d.command("find id:" + target)
            require(len(nodes) == 1, f"Expected one {target}")
            node = nodes[0]
            bounds = node["bounds"]
            require(node["visible"] and 0 <= bounds["y"] < bounds["y"] + bounds["height"] <= height
                    and 0 <= bounds["x"] < bounds["x"] + bounds["width"] <= width,
                    f"Workspace group clipped on entry: {target} {bounds}")
            if target == "workspace-input":
                require(node["focused"], "Workspace path lost initial focus")
        workspace = root / "合成 工作区"
        workspace.mkdir()
        d.command(f"type {workspace}")
        d.run("wait 200\nclick id:open")
        saved = profile / "desktop.preferences.json"
        deadline = time.monotonic() + 15
        while not saved.exists() and time.monotonic() < deadline:
            time.sleep(0.2)
        require(saved.exists() and Path(json.loads(saved.read_bytes())["workspace"]).samefile(workspace)
                and (workspace / "library.sqlite3").is_file(), "Workspace was not created and saved")
        d.run("wait 300\nkey escape\nwait 350")
        management = d.command("find id:empty-library-settings")
        require(len(management) == 1 and management[0]["label"] == "管理知识库"
                and management[0]["visible"], f"Missing empty library action: {management}")
        action = management[0]["bounds"]
        query = d.command("find label:输入法律问题")[0]
        require(query["focused"] and 0 <= action["y"] < action["y"] + action["height"]
                <= query["bounds"]["y"], "Empty library action obscured or Esc lost composer focus")
        d.command("type X")
        require(field_value(d.command("find label:输入法律问题")) == "X", "Composer did not receive input")
        d.run("click id:empty-library-settings\nwait 400")
        require(field_value(d.command("find id:workspace-input")) == str(workspace),
                "Manage library did not return to the current workspace")
    print("PASS: minimum welcome exposes workspace entry above composer at 200%")


def smoke(binaries, root, base_size):
    exe = stage(binaries, root / "desktop", "desktop")
    prefs = root / "preferences"
    prefs.mkdir()
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith(("LAWKB_", "GPUI_KIT_DRIVER", "ORT_"))}
    env["PATH"] = os.path.join(os.environ["SystemRoot"], "System32") if os.name == "nt" else os.defpath
    env.update(LAWKB_DRIVER_CONFIG_DIR=str(prefs),
               LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "lock"),
               LAWKB_DESKTOP_STARTUP_LOG=str(root / "startup.log"),
               GPUI_KIT_DRIVER="stdin", GPUI_KIT_DRIVER_SIZE=base_size)
    mod = "cmd" if os.sys.platform == "darwin" else "ctrl"
    tuning = prefs / "tuning.user.json"
    ui = prefs / "desktop.ui.json"
    model = prefs / "desktop.model.json"
    exported = root / "difference.json"

    def edit(key, value):
        target = key.rsplit("/", 1)[-1]
        ident = "tuning-" + key.lstrip("/").replace("/", "-")
        return (f"key {mod}-f\nkey {mod}-a\ntype {target}\nwait 200\n"
                f"click id:{ident}\nkey {mod}-a\ntype {value}\nwait 150\n")

    def open_settings():
        return "wait 500\nclick label:设置\nwait 250\n"

    # The visible presentation is Chinese, while technical names, path examples,
    # API environment variable names and safety conditions remain meaningful.
    with NativeDriver(exe, env, root) as d:
        d.run(open_settings())
        save = d.command("find id:save-settings")
        require(len(save) == 1 and save[0].get("disabled") is True,
                "Clean settings must not offer a save action")
        d.run(f"key {mod}-s\nwait 200")
        require(not any(path.exists() for path in (tuning, ui, model)),
                "A clean save shortcut created preference files")
        select_category(d, "工作区与资料")
        workspace = d.command("find role:label")
        clear_filters = d.command("find id:clear-filters")
        select_category(d, "模型与生成")
        models = d.command("find role:label")
        select_category(d, "索引与备份")
        index = d.command("find role:label")
    def label_text(elements):
        return "\n".join(str(e.get("value") or e.get("label") or "") for e in elements)
    workspace_text, model_text, index_text = map(label_text, (workspace, models, index))
    require(all(label in workspace_text for label in ("工作区目录", "导入文件", "元数据筛选（可选）", "包含标签", "排除标签"))
            and any(e.get("label") == "清除筛选" for e in clear_filters),
            "Workspace metadata controls are not localized")
    require({"外部模型生成", "可选", "保留对发送内容的控制"} <= set(model_text.splitlines()),
            "Model section needs separate heading, optional badge and privacy heading")
    require(all(label in model_text for label in ("本地嵌入模型", "模型服务地址", "模型 ID", "API 密钥环境变量名"))
            and "嵌入模型包（可选本地目录）" in model_text
            and "LAWKB_EMBEDDING_PACK" in model_text
            and "打开工作区以加载嵌入模型。" in model_text
            and "未明确同意时禁止外发生成" in model_text
            and "选中的本地证据、协议提示词和模型参数" in model_text
            and "API 密钥" in model_text,
            "Model UI localization lost the explicit external-send or local-model contract")
    require("备份与恢复" in index_text and "本地索引恢复" in index_text
            and "恢复始终创建新工作区并重建派生索引" in index_text,
            "Backup/index UI localization did not retain the restore safety guarantee")
    print("PASS: Chinese workspace, model/privacy and backup/index labels retain technical and safety details")

    # At the same width a short desktop can clip the last sidebar rows.
    # Revisit the first category too; navigation must scroll in both directions.
    for size in ("1200x620", "780x620"):
        with NativeDriver(exe, dict(env, GPUI_KIT_DRIVER_SIZE=size), root) as d:
            d.run(open_settings())
            def selected_tree():
                return [e for e in d.command("find role:treeitem") if e.get("selected")]
            def require_selected(label):
                rows = selected_tree()
                if not d.command("find role:treeitem"):
                    return  # compact navigation is the real combobox instead
                require(len(rows) == 1 and rows[0]["label"] == label and rows[0]["visible"]
                        and rows[0]["bounds"]["width"] >= 24
                        and rows[0]["bounds"]["height"] >= 24,
                        f"Sidebar selection or its hit target changed: {label}: {rows}")
            for category in ("索引与备份", "调优配置", "界面与无障碍"):
                select_category(d, category)
                require_selected(category)
            if d.command("find role:treeitem"):
                d.run(f"key {mod}-f\nwait 150\nkey tab\nwait 180")
                require(any(e["focused"] for e in d.command("find role:tree")),
                        "Sidebar tree lost keyboard focus")
                d.run("key end\nwait 250\nkey enter\nwait 200")
                # A short, virtualized sidebar may need Down to reveal its
                # remaining group. Never substitute a physical pointer scroll.
                for _ in range(12):
                    current = selected_tree()
                    if len(current) == 1 and current[0]["label"] == "调优配置" and current[0]["visible"]:
                        break
                    d.run("key down\nwait 120\nkey enter\nwait 150")
                require_selected("调优配置")
                d.run("key up\nwait 140\nkey enter\nwait 160")
                require_selected("索引与备份")
                d.run("key home\nwait 180\nkey enter\nwait 180")
                require_selected("界面与无障碍")

    from smoke_lexicon_editor import check_lexicon_editor
    check_lexicon_editor(exe, env, root)
    from smoke_settings_focus import check_dark_transfer_focus, check_settings_focus
    check_minimum_welcome(exe, env, root)
    check_settings_focus(exe, env, root)
    check_dark_transfer_focus(exe, env, root)
    from smoke_config_differences import check_config_differences, check_unreadable_config
    check_config_differences(exe, env, root)
    check_unreadable_config(exe, env, root)

    # The approved compact toolbar expands search to fill the normal narrow
    # row. The short or highly zoomed layout uses equal columns instead.
    # Confirm the final category is actually selected; a driver click on a
    # clipped popup item can return success without changing selection.
    for size, zoom in (("780x860", False), ("1440x920", True), ("1024x720", True),
                       ("780x860", True), ("780x520", True)):
        with NativeDriver(exe, dict(env, GPUI_KIT_DRIVER_SIZE=size), root) as driver:
            driver.run(open_settings())
            width, height = driver.viewport()
            if zoom:
                if width <= 960 or height <= 544:
                    driver.command("click id:settings-category-select")
                driver.run("""click label:界面与无障碍
click id:zoom-select
click label:200%
wait 250
""")
                # Zoom can legitimately reveal the focused control by scrolling
                # the whole page. Return to visible navigation using the real
                # search shortcut, not a click on an offscreen category.
                driver.run(f"key {mod}-f\nwait 250")
            search_box, category = driver.run("""find id:settings-search
find id:settings-category-select
click id:settings-category-select
wait 150
""")
            # A virtualized list cannot expose the last option on short displays.
            # Keep the direct pointer assertion whenever the full list should fit.
            if zoom and height < 860:
                driver.run(("key down\nwait 50\n" * 10) + "key enter")
            else:
                last_option = driver.command("find label:调优配置")
                require(any(e["visible"] for e in last_option),
                        f"Final category missing at {width}x{height}, zoom={zoom}")
                driver.command("click label:调优配置")
            driver.command("wait 250")
            selected = driver.command("find id:settings-category-select")
        for control in (search_box, category):
            require(len(control) == 1 and control[0]["visible"],
                    f"Compact navigation control unavailable: {size} zoom={zoom}")
        require(field_value(selected) == "调优配置",
                f"Last category was not actually selected: {size} zoom={zoom}")
        if os.name == "nt":
            if zoom and width <= 1344:
                # Two equal columns after 2 x 25.6 px padding and a 25.6 px gap.
                expected_search = expected_select = (width - 76.8) / 2
            elif zoom:
                expected_search, expected_select = (width - 89.6) / 2, 269.
            else:
                expected_search, expected_select = width - 253., 146.
            require(abs(search_box[0]["bounds"]["width"] - expected_search) <= 4
                    and abs(category[0]["bounds"]["width"] - expected_select) <= 4,
                    f"Compact navigation geometry differs from prototype: {size} "
                    f"zoom={zoom}; search={search_box}, category={category}")
            require(search_box[0]["bounds"]["x"] + search_box[0]["bounds"]["width"]
                    <= category[0]["bounds"]["x"], "Compact navigation fields overlap")

    initial = drive(exe, env, open_settings()
                    + edit("/search/result_limit", "8")
                    + edit("/search/evidence_limit", "9")
                    + f"key {mod}-s\nwait 250\nfind id:tuning-search-evidence_limit\nquit\n")
    require(field_value(initial[0]) == "9", "Rejected draft was not retained")
    require(not tuning.exists(), "Invalid cross-field draft was persisted")
    require(not ui.exists() and not model.exists(), "Default preferences produced a file")

    saved = drive(exe, env, open_settings()
                  + edit("/search/result_limit", "8")
                  + edit("/search/evidence_limit", "8")
                  + f"find id:save-settings\nkey {mod}-s\nwait 250\nfind id:tuning-search-evidence_limit\nfind id:save-settings\nquit\n")
    before, active_field, after = saved
    require(len(before) == len(after) == 1 and not before[0].get("disabled")
            and after[0].get("disabled") is True, "Save must be enabled only for an unsaved draft")
    require(field_value(active_field) == "8", "Save did not stay on active category")
    delta = json.loads(tuning.read_bytes())
    require(delta["overrides"] == {"/search/result_limit": 8, "/search/evidence_limit": 8},
            "Unexpected saved delta")

    # A pending confirmation is scoped to this page. Escape and cancellation
    # must preserve the draft, and navigation must not leave reset armed.
    checks = drive(exe, env, open_settings()
                   + edit("/search/result_limit", "10") + f"""
click label:还原全部调优预设
wait 150
find label:取消还原
key enter
wait 150
find id:tuning-search-result_limit
click label:还原全部调优预设
key escape
wait 150
find id:tuning-search-result_limit
click label:还原全部调优预设
key {mod}-f
key {mod}-a
type evidence
wait 250
find label:确认还原全部调优
find label:还原全部调优预设
quit
""")
    cancel = checks.pop(0)
    require(len(cancel) == 1 and cancel[0].get("focused"), "Confirmation must focus cancel")
    require([field_value(row) for row in checks[:2]] == ["10", "10"],
            "Cancelling reset lost the numeric draft")
    require(not checks[2] and len(checks[3]) == 1, "Reset stayed armed after navigation")
    require(json.loads(tuning.read_bytes()) == delta, "Cancelled reset changed the saved file")

    drive(exe, env, open_settings() + f"""key {mod}-f
key {mod}-a
type tuning
wait 200
click id:tuning-transfer-path
type {json.dumps(str(exported), ensure_ascii=False)}
click label:导出差异（不覆盖）
wait 200
click label:还原全部调优预设
click label:确认还原全部调优
wait 250
click label:撤销还原
wait 250
quit
""")
    require(json.loads(exported.read_bytes()) == delta, "Export differed from saved delta")
    require(json.loads(tuning.read_bytes()) == delta, "Reset/undo failed to restore exact overrides")

    drive(exe, env, open_settings() + f"""key {mod}-f
key {mod}-a
type appearance
wait 250
click id:appearance-select
click label:深色
click id:zoom-select
click label:200%
wait 250
key {mod}-s
wait 250
quit
""")
    preferences = json.loads(ui.read_bytes())
    require(preferences["appearance"] == "dark" and preferences["zoom_percent"] == 200,
            "Appearance/zoom persistence failed")
    require(json.loads(tuning.read_bytes()) == delta and not model.exists(),
            "Appearance write altered tuning or created model preferences")

    leave_checks = drive(exe, env, open_settings() + """click label:返回对话
wait 350
click label:设置
wait 250
click id:settings-category-select
click label:界面与无障碍
wait 200
click id:appearance-select
click label:浅色
click label:返回对话
wait 350
find label:继续编辑
find label:放弃并返回
key enter
wait 350
find id:appearance-select
click label:返回对话
wait 350
key shift-tab
wait 160
find label:放弃并返回
key escape
wait 350
find id:appearance-select
click label:返回对话
wait 350
click label:继续编辑
wait 350
find id:appearance-select
click label:返回对话
wait 350
click label:放弃并返回
wait 350
find label:设置
quit
""")
    keep, discard, enter_draft, focused_discard, escape_draft, click_draft, returned = leave_checks
    require(len(keep) == 1 and keep[0]["visible"] and keep[0]["focused"],
            f"Leave confirmation must initially focus the safe action: {keep}")
    require(len(discard) == 1 and discard[0]["visible"]
            and discard[0]["bounds"]["x"] < keep[0]["bounds"]["x"],
            "Discard must be to the left of the primary continue button")
    require(field_value(enter_draft) == "浅色", "Default Enter discarded appearance draft")
    require(len(focused_discard) == 1 and focused_discard[0]["focused"],
            "Reverse Tab must make the explicit discard action reachable")
    require(field_value(escape_draft) == "浅色", "Escape from discard lost appearance draft")
    require(field_value(click_draft) == "浅色", "Continue click discarded appearance draft")
    require(any(e["visible"] and e["role"] == "button" for e in returned),
            "Explicit discard did not return to conversation")
    require(json.loads(ui.read_bytes()) == preferences, "Discard wrote unsaved appearance")
    # drive() uses subprocess.run, so all five driver processes have exited.
    # Only remove stage() copies. Never touch the package or suppress cleanup errors.
    if os.name == "nt":
        remove_staged_exe(exe)
        remove_staged_exe(exe.with_name("lawkb-worker.exe"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, default=ROOT / "target/debug")
    parser.add_argument("--base-size", default="1200x900",
                        help="Requested native viewport for the general settings flow, e.g. 1200x620")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="lawkb-settings-smoke-") as directory:
        smoke(args.bin_dir.resolve(), Path(directory), args.base_size)
    print("PASS: compact toolbar geometry and category selection, lookup, invalid/valid cross-field drafts, save in place, export, reset cancel/focus/draft/navigation, undo, appearance isolation, leave confirmation")
