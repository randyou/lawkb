"""Native driver check: a blank prompt never opens settings or launches a search."""
import argparse
import os
from pathlib import Path
import sys
import tempfile

from smoke_chat_sessions import drive
from smoke_desktop_navigation import require, stage


def check(binaries, root, size):
    desktop = stage(binaries, root / "bin", "desktop")
    prefs = root / "prefs"
    prefs.mkdir()
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith(("LAWKB_", "GPUI_KIT_DRIVER", "ORT_"))}
    env.update(PATH=os.path.join(os.environ["SystemRoot"], "System32") if os.name == "nt" else os.defpath,
               LAWKB_DRIVER_CONFIG_DIR=str(prefs), LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "lock"),
               LAWKB_DESKTOP_STARTUP_LOG=str(root / "start.log"), GPUI_KIT_DRIVER="stdin",
               GPUI_KIT_DRIVER_SIZE=size, HF_HUB_OFFLINE="1", TRANSFORMERS_OFFLINE="1")
    mod = "cmd" if sys.platform == "darwin" else "ctrl"
    # Exercise both real submission paths with the same guidance and draft assertions.
    submit = "key enter" if size == "1440x920" else "click id:search"
    script = ["wait 600", "find id:search", "click label:输入法律问题", "key enter", "wait 180",
              "find label:输入法律问题", "find label:返回对话", "key space", "wait 120", "find id:search",
              "key enter", "wait 120", "find label:返回对话", "type 合成问题", "wait 120", "find id:search",
              submit, "wait 200", "find label:返回对话", "click label:返回对话",
              "wait 200", "find id:search", "click label:输入法律问题", f"key {mod}-a",
              "key backspace", "wait 120", "find id:search", "quit"]
    rows = drive(desktop, env, "\n".join(script) + "\n")
    require(len(rows) == 9, "Missing driver observations")
    blank, query, empty_settings, whitespace, space_settings, typed, setup, returned, cleared = rows
    def one(match):
        require(len(match) == 1 and match[0].get("visible"), "Expected exactly one visible control")
        return match[0]
    require(one(blank)["disabled"] and one(whitespace)["disabled"] and one(cleared)["disabled"],
            "Empty, whitespace and cleared drafts must disable send")
    require(one(query) and not empty_settings and not space_settings, "Blank Enter opened settings")
    require(not one(typed)["disabled"] and one(setup) and not one(returned)["disabled"],
            "A meaningful draft must still open missing-library guidance and survive navigation")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, required=True)
    args = parser.parse_args()
    for size in ("1440x920", "780x860"):
        with tempfile.TemporaryDirectory(prefix="lawkb-compose-") as tmp:
            check(args.bin_dir.resolve(), Path(tmp), size)
        print(f"PASS {size}: empty, whitespace, valid, guided setup, return, clear")
