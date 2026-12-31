"""Exercise native settings focus reveal on the real scroll containers.

Only synthetic preferences and driver keys. Never changes the system clipboard.
"""
import json
import sys

from smoke_chat_sessions import NativeDriver
from smoke_desktop_navigation import require
from smoke_settings_navigation import select_category


def check_settings_focus(exe, env, root, *, size="1440x920", zoom=200):
    profile = root / f"focus-{size}-{zoom}"
    profile.mkdir()
    (profile / "desktop.ui.json").write_text(json.dumps(dict(
        schema_version=1, appearance="light", zoom_percent=zoom,
        high_contrast=zoom == 200, reduce_motion=True, announce_summary=True,
    )), encoding="utf-8")
    mod = "cmd" if sys.platform == "darwin" else "ctrl"
    with NativeDriver(exe, dict(env, GPUI_KIT_DRIVER_SIZE=size,
                               LAWKB_DRIVER_CONFIG_DIR=str(profile)), root) as d:
        cmd = d.command

        def element(selector):
            hits = cmd("find " + selector)
            require(len(hits) == 1, f"Expected one {selector}: {hits}")
            return hits[0]

        def in_view(e):
            w, h = d.viewport()
            b = e["bounds"]
            return (e["visible"] and b["x"] >= -1 and b["y"] >= -1
                    and b["x"] + b["width"] <= w + 1
                    and b["y"] + b["height"] <= h + 1)

        d.run("wait 550\nclick label:设置\nwait 220")
        select_category(d, "词表与主张方向")
        d.run(f"key {mod}-f\nkey {mod}-a\ntype polarity_cues\nwait 220")
        rows = [e for e in cmd("find role:label")
                if e["path"][-1].startswith("list-summary-")]
        require(len(rows) == 1 and "/evidence/lexicons/polarity_cues" in rows[0]["value"],
                "The focus fixture must filter to a single list field")
        idx = rows[0]["path"][-1].split("-")[-1]
        toggle = f"id:toggle-json-{idx}"
        add = f"id:term-add-{idx}"
        raw = '"label:词表 · 方向提示词 高级 JSON"'
        initial = element(toggle)
        # F6 must reveal the actual input; do not manually scroll to it.
        d.run("key f6\nwait 250")
        require(element(add)["focused"] and in_view(element(add)),
                f"Settings F6 focused an offscreen input: {element(add)}")
        saw = []
        for _ in range(35):
            d.run("key tab\nwait 100")
            focused = [e for e in cmd("find role:button") if e["focused"]]
            require(len(focused) == 1 and not focused[0]["disabled"] and in_view(focused[0]),
                    f"Tab focused a disabled or offscreen settings button: {focused}")
            saw.append(focused[0]["path"][-1])
            if element(toggle)["focused"]:
                break
        else:
            raise RuntimeError("Cannot keyboard-focus the disclosure")
        e = element(toggle)
        require(e.get("expanded") is False and in_view(e)
                and f"term-{idx}-0-up" not in saw and f"term-{idx}-8-down" not in saw,
                f"Tab reached disabled controls or failed to reveal the disclosure: {e}")
        # The actual focus target is 24px wide/high (scaled), not a guessed row.
        require(e["bounds"]["height"] >= 24 and e["bounds"]["width"] >= 24,
                "Disclosure lost its minimum target")
        d.run("key enter\nwait 200")
        require(element(toggle)["focused"] and element(toggle).get("expanded") is True
                and in_view(element(toggle)), "Opening JSON moved focus out of view")
        d.run("key space\nwait 220")
        require(element(toggle)["focused"] and element(toggle).get("expanded") is False
                and in_view(element(toggle)), "Closing JSON moved focus out of view")
        # An explicit user scroll may choose to hide the existing focus. No
        # repeated reveal may pull it back unless the focus really changes.
        w, h = d.viewport()
        d.run(f"scroll {int(w * .68)} {h // 2} 0 2000\nwait 300")
        manually = element(toggle)
        cmd("wait 350")
        require(manually["focused"] and element(toggle)["bounds"] == manually["bounds"],
                "Focus reveal fought an explicit manual scroll")
        d.run("key shift-tab\nwait 220")
        previous = element(f"id:term-{idx}-8-remove")
        require(previous["focused"] and in_view(previous), "Reverse Tab did not reveal prior control")
        d.run("key tab\nwait 220")
        require(element(toggle)["focused"] and in_view(element(toggle)),
                "Returning to disclosure did not reveal its focus")
        d.run("key enter\nwait 220")
        # The newly mounted editor is the next keyboard stop, and a potentially
        # taller target; the minimum scroll must reveal it without changing draft.
        d.run("key tab\nwait 250")
        editor = element(raw)
        require(editor["focused"] and editor["visible"],
                f"Tab entered an offscreen JSON editor: {editor}")
        draft = editor["value"]
        # Shift+Tab in an editable multiline widget may be handled by it; use
        # the exact focused disclosure through a separate filter/search cycle next.
        d.run(f"key {mod}-f\nkey {mod}-a\nkey backspace\nwait 250")
        require(not (profile / "tuning.user.json").exists(),
                "Revealing focus or expanding JSON changed persistent settings")
        require(json.loads(draft), "Synthetic raw draft lost its contents")
        print(f"PASS: settings focus reveal {size} {zoom}% initial y={initial['bounds']['y']} "
              f"final y={e['bounds']['y']}; F6, disabled controls, Tab/Enter, raw editor")


def check_dark_transfer_focus(exe, env, root):
    """Check the short settings page without invoking import, export or reset."""
    profile = root / "dark-transfer"
    profile.mkdir()
    (profile / "desktop.ui.json").write_text(json.dumps(dict(
        schema_version=1, appearance="dark", zoom_percent=200,
        high_contrast=False, reduce_motion=True, announce_summary=True,
    )), encoding="utf-8")
    stops = ("tuning-transfer-path", "preview-import-tuning", "export-tuning",
             "reveal-tuning-dir", "toggle-tuning-json", "reset-all-tuning",
             "discard-settings", "save-settings")
    with NativeDriver(exe, dict(env, GPUI_KIT_DRIVER_SIZE="760x640",
                               LAWKB_DRIVER_CONFIG_DIR=str(profile)), root) as d:
        d.run("wait 850\nclick label:设置\nwait 300")
        def walk(targets, key):
            for target in targets:
                d.run(f"key {key}\nwait 280")
                hits = d.command("find id:" + target)
                require(len(hits) == 1, f"Expected one {target}, got {hits}")
                row = hits[0]
                b = row["bounds"]
                require(row["focused"] and row["visible"] and not row["disabled"]
                        and 0 <= b["x"] < b["x"] + b["width"] <= width
                        and 0 <= b["y"] < b["y"] + b["height"] <= height,
                        f"{key} did not fully reveal {target}: {row}")

        width, height = d.viewport()
        select_category(d, "调优配置")
        require(d.command("find id:save-settings")[0]["disabled"], "Clean Save is actionable")
        walk(stops[:-1], "tab")
        d.run("key tab\nwait 280")
        require(not d.command("find id:save-settings")[0]["focused"], "Tab stopped on clean Save")
        walk(reversed(stops[:-1]), "shift-tab")

        # Keep the original eight-stop regression for a genuine unsaved draft.
        # Editing an endpoint neither connects to a model nor saves its settings.
        mod = "cmd" if sys.platform == "darwin" else "ctrl"
        # The compact category selector scrolls with the page. Reveal it via
        # search before switching categories after either long Tab sequence.
        d.run(f"key {mod}-f\nwait 250")
        select_category(d, "模型与生成")
        d.run("key f6\nwait 240")
        for _ in range(8):
            endpoint = d.command("find id:model-endpoint")[0]
            if endpoint["focused"]:
                break
            d.run("key tab\nwait 250")
        else:
            raise RuntimeError("Tab did not reach the model endpoint")
        bounds = endpoint["bounds"]
        require(endpoint["visible"] and 0 <= bounds["y"]
                and bounds["y"] + bounds["height"] <= height,
                f"Focused endpoint is outside the viewport: {bounds}")
        d.run(f"key {mod}-a\ntype https://example.invalid/v1\nwait 200\n"
              f"key {mod}-f\nwait 250")
        select_category(d, "调优配置")
        require(not d.command("find id:save-settings")[0]["disabled"], "Draft Save is disabled")
        walk(stops, "tab")
        walk(reversed(stops[:-1]), "shift-tab")
    require(not (profile / "tuning.user.json").exists(), "Focus navigation saved tuning")
    require(not (profile / "desktop.model.json").exists(), "Focus navigation saved the model")
    print("PASS: dark compact transfer and footer focus in both directions; clean Save skipped, dirty Save reachable")
