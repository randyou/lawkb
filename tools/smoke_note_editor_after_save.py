"""At 200%, a saved note must not move the focused editor outside the reader.
Uses a new synthetic versioned library and verifies two separate saved notes.
"""
import argparse
from contextlib import closing
import os
from pathlib import Path
import shutil
import sqlite3
import sys
import tempfile

from smoke_chat_sessions import NativeDriver
from smoke_desktop_navigation import ROOT, require, stage
from smoke_settings_center import remove_staged_exe
from smoke_versioned_reader import QUERY, make_environment, prepare_library, profile


def smoke(binaries, root):
    cli = stage(binaries, root / "cli", "cli")
    exe = stage(binaries, root / "desktop", "desktop")
    for tool in (cli, exe):
        shutil.copyfile(ROOT / "config/evidence-policy.json", tool.parent / "evidence-policy.json")
    env = make_environment()
    workspace, _ = prepare_library(cli, root, env)
    prefs = profile(root / "app", workspace, "light", True, 200)
    run_env = dict(env, LAWKB_DRIVER_CONFIG_DIR=str(prefs), LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "lock"),
                   LAWKB_DESKTOP_STARTUP_LOG=str(root / "startup.log"), GPUI_KIT_DRIVER="stdin",
                   GPUI_KIT_DRIVER_SIZE="1440x920")
    mod = "cmd" if sys.platform == "darwin" else "ctrl"
    with NativeDriver(exe, run_env, root) as driver:
        driver.run(f"""wait 900
click label:输入法律问题
type {QUERY}
key enter
wait 3600
key f6
key enter
wait 650
""")
        width, height = driver.viewport()
        # Inside the right-hand drawer even when the host clamps the window.
        x, y = int(width - 340), int(height * .65)
        driver.run(f"scroll {x} {y} 0 -1600\nwait 150\n" * 4)
        rows = driver.run(f"""click id:open-note-editor
wait 300
type 合成笔记一
find id:note-input
find id:create-note
click id:create-note
wait 650
find id:note-input
find id:create-note
find label:追加修订
click id:note-input
key {mod}-a
type 合成笔记二
click id:create-note
wait 650
find id:note-input
find id:create-note
find label:追加修订
""")
    require(len(rows) == 8, f"Expected eight before/after snapshots, got {len(rows)}")
    before_input, before_save, first_input, first_save, first_notes, second_input, second_save, second_notes = rows
    for stage_name, controls in (("before", (before_input, before_save)),
                                  ("after first", (first_input, first_save)),
                                  ("after second", (second_input, second_save))):
        require(all(len(items) == 1 for items in controls), f"Missing note controls {stage_name}")
        require(any(items[0].get("focused") for items in controls), f"Editor focus lost {stage_name}")
        for items in controls:
            element = items[0]
            bounds = element["bounds"]
            require(element["visible"] and 0 <= bounds["x"] and bounds["x"] + bounds["width"] <= width
                    and 128 <= bounds["y"] and bounds["y"] + bounds["height"] <= height,
                    f"Focused note editor/save outside viewport {stage_name}: {bounds}")
    require(len(first_notes) == 1 and len(second_notes) == 2, "Expected distinct saved-note revision controls")
    with closing(sqlite3.connect((workspace / "library.sqlite3").resolve().as_uri() + "?mode=ro", uri=True)) as db:
        revisions = db.execute("SELECT note_id, body FROM note_revisions").fetchall()
    require(len(revisions) == 2 and len({note_id for note_id, _ in revisions}) == 2
            and {body for _, body in revisions} == {"合成笔记一", "合成笔记二"},
            "Both separately saved notes must have been persisted without duplication")
    if os.name == "nt":
        for tool in (cli, exe):
            remove_staged_exe(tool)
            remove_staged_exe(tool.with_name("lawkb-worker.exe"))
    print("PASS: 200% note editor/save remains visible and focused after both distinct persisted notes")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, default=ROOT / "target/debug")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="lawkb-note-viewport-") as directory:
        smoke(args.bin_dir.resolve(), Path(directory))
