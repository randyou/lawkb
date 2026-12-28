"""Windows real-window regression for compact settings path controls.

Usage on a separate, non-active QA desktop:
    private-dock-desktop.py tools/smoke_settings_path_layout_windows.py BIN_DIR REPORT_JSON

Uses a synthetic workspace and GPUI's driver; does not invoke file pickers,
submit changed paths, access the OS clipboard, or switch desktops.
"""
from pathlib import Path
from ctypes import byref
from ctypes import wintypes as W
import hashlib
import json
import os
import sys
import tempfile
import traceback

from smoke_reader_zoom import prepare_reader
from smoke_resize_focus_windows import (
    Driver, K, U, client, desktop_name, inside, name_of_desktop, own_window,
)


def run(binaries, out, capture=None):
    qa = desktop_name(K.GetCurrentThreadId())
    assert qa == os.environ["LAWKB_QA_DESKTOP"]
    active = U.OpenInputDesktop(0, False, 1)
    assert active, "Cannot verify the active desktop"
    try:
        assert name_of_desktop(active) != qa, "Never run this test on the active desktop"
    finally:
        U.CloseDesktop(active)

    rows, failures, frames = [], [], []
    error = None
    binary_hash = hashlib.sha256((binaries / "lawkb-desktop.exe").read_bytes()).hexdigest()
    try:
        with tempfile.TemporaryDirectory(prefix="lawkb-path-layout-") as name:
            root = Path(name)
            exe, env, mod, _, setup = prepare_reader(binaries, root)
            env["GPUI_KIT_DRIVER_SIZE"] = "1440x920"
            with Driver(exe, env, root) as d:
                hwnd = None
                d.cmd("wait 600")
                hwnd = own_window(d.p.pid)
                pid = W.DWORD()
                tid = U.GetWindowThreadProcessId(hwnd, byref(pid))
                assert pid.value == d.p.pid and desktop_name(tid) == qa

                def check(label, ok, observed=None):
                    rows.append(dict(check=label, ok=bool(ok), observed=observed))
                    if not ok:
                        failures.append(label)

                def cmd(action):
                    return d.cmd(action)

                def find(selector):
                    return cmd("find " + json.dumps(selector, ensure_ascii=False))["elements"]

                def get(selector):
                    matches = find(selector)
                    assert len(matches) == 1, (selector, matches)
                    return matches[0]

                def click(selector):
                    # At 200%/short height the whole settings page scrolls;
                    # reveal a requested control using the actual window.
                    for _ in range(5):
                        item = get(selector)
                        w, h = client(hwnd)
                        if inside(item, w, h):
                            break
                        b = item["bounds"]
                        delta = 950 if b["y"] < 0 else -950
                        cmd(f"scroll {w // 2} {h // 2} 0 {delta}")
                        cmd("wait 160")
                    cmd("click " + json.dumps(selector, ensure_ascii=False))
                    cmd("wait 160")

                def resize(w, h):
                    cmd(f"resize {w} {h}")
                    cmd("wait 450")
                    check(f"same native window is {w}x{h}", client(hwnd) == (w, h), client(hwnd))

                def set_field(selector, text):
                    click(selector)
                    cmd(f"key {mod}-a")
                    cmd("type " + json.dumps(text, ensure_ascii=False))
                    cmd(f"key {mod}-a")

                def choose(category):
                    if find("id:settings-category-select"):
                        click("id:settings-category-select")
                    click("label:" + category)
                    cmd("wait 250")

                def frame(tag):
                    if capture is not None:
                        cmd("wait 250")
                        frames.append(capture(d.p.pid, tag))

                def field(label, selector, expected, compact=False, scale=1, focus=True):
                    item = get(selector)
                    w, h = client(hwnd)
                    b = item["bounds"]
                    horizontal = b["x"] >= 0 and b["x"] + b["width"] <= w + 1
                    # Prototype compact settings use 1.5rem sheet insets. A
                    # vertical scrollbar may take a few additional pixels.
                    minimum = w - 2 * (24 * scale) - 18 if compact else 260
                    check(label, horizontal and b["width"] >= minimum
                          and item["value"] == expected
                          and (not focus or item["focused"] and inside(item, w, h)),
                          dict(input=item, client=[w, h], min_width=minimum))
                    return item

                def buttons(prefix, selectors):
                    w, h = client(hwnd)
                    bounds = [get(selector)["bounds"] for selector in selectors]
                    if len(bounds) > 1:
                        check(prefix + " compact related actions share one row without overlap",
                              max(r["y"] for r in bounds) - min(r["y"] for r in bounds) <= 1
                              and all(a["x"] + a["width"] <= b["x"] + 1
                                      for a, b in zip(bounds, bounds[1:])),
                              bounds)
                    for selector in selectors:
                        item = get(selector)
                        b = item["bounds"]
                        check(prefix + " " + selector + " horizontal and enabled",
                              b["x"] >= 0 and b["x"] + b["width"] <= w + 1
                              and not item["disabled"], item)
                        cmd("key tab")
                        cmd("wait 180")
                        focused = get(selector)
                        check(prefix + " " + selector + " keyboard reachable",
                              focused["focused"] and inside(focused, w, h), focused)

                for action in setup.strip().splitlines():
                    cmd(action)

                workspace = str(root / "workspace")
                workspace_draft = str(root / "workspace-draft")
                article = str(root / "sample.md")
                article_draft = str(root / "sample-draft.md")
                embedding = str(root / "embedding-draft")
                embedding_draft = str(root / "embedding-draft-selected")
                for selector, current, replacement, actions, tag in (
                    ("id:workspace-input", workspace, workspace_draft,
                     ("id:pick-workspace", "id:open"), "workspace"),
                    ("id:import-input", article, article_draft,
                     ("id:pick-import", "id:import", "id:rebuild"), "import"),
                    ("id:embedding-pack-input", embedding, embedding_draft,
                     ("id:pick-embedding-pack",), "embedding"),
                ):
                    if tag == "embedding":
                        choose("模型与生成")
                    set_field(selector, current)
                    field(tag + " wide selected", selector, current)
                    resize(780, 860)
                    field(tag + " 780 full width, focus/value intact", selector, current, True)
                    frame(tag + "-780")
                    buttons(tag + " 780", actions)
                    set_field(selector, current)
                    resize(760, 520)
                    field(tag + " 760 full width, focus/value intact", selector, current, True)
                    frame(tag + "-760")
                    buttons(tag + " 760", actions)
                    set_field(selector, current)
                    resize(1440, 920)
                    field(tag + " wide focus/value restored", selector, current)
                    cmd("type " + json.dumps(replacement, ensure_ascii=False))
                    field(tag + " preserved selection replaces full draft", selector, replacement)

                # Zoom the same native window through the actual settings page.
                # Saving only the isolated UI preference does not apply/open any draft path.
                choose("界面与无障碍")
                click("id:zoom-select")
                click("label:200%")
                cmd(f"key {mod}-s")
                cmd("wait 350")
                check("actual native window remains 1440x920", client(hwnd) == (1440, 920),
                      client(hwnd))
                choose("工作区与资料")
                for selector, expected, actions, tag in (
                    ("id:workspace-input", workspace_draft,
                     ("id:pick-workspace", "id:open"), "workspace"),
                    ("id:import-input", article_draft,
                     ("id:pick-import", "id:import", "id:rebuild"), "import"),
                    ("id:embedding-pack-input", embedding_draft,
                     ("id:pick-embedding-pack",), "embedding"),
                ):
                    if tag == "embedding":
                        choose("模型与生成")
                    field(tag + " 200% saved draft/full horizontal width", selector,
                          expected, True, 2, False)
                    click(selector)
                    field(tag + " 200% focused viewport", selector, expected, True, 2)
                    frame(tag + "-1440-200pct")
                    buttons(tag + " 200%", actions)

                choose("界面与无障碍")
                prefs = json.loads((root / "preferences" / "desktop.ui.json").read_text(encoding="utf-8"))
                check("200% setting persisted through category navigation",
                      prefs["zoom_percent"] == 200, prefs)
                saved_workspace = json.loads(
                    (root / "preferences" / "desktop.preferences.json").read_text(encoding="utf-8")
                )
                check("draft path edits did not open a different workspace",
                      saved_workspace["workspace"] == workspace, saved_workspace)
    except Exception:
        error = traceback.format_exc()
        raise
    finally:
        out.write_text(json.dumps({
            "binary": binary_hash, "rows": rows, "failures": failures,
            "exception": error, "screenshots": frames,
        }, ensure_ascii=False, indent=2), encoding="utf-8")
    assert not failures, failures
    print(f"PASS: {len(rows)} same-window settings path layout/focus/value checks")


if __name__ == "__main__":
    run(Path(sys.argv[1]), Path(sys.argv[2]))
