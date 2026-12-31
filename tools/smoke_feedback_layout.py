"""Verify feedback in the live desktop driver, not a prototype or a real reader."""
import argparse
import json
import os
import sys
import tempfile
from pathlib import Path

from smoke_desktop_navigation import require, stage
from smoke_chat_sessions import drive


def check(binaries, root, width, height):
    exe = stage(binaries, root / "desktop", "desktop")
    prefs = root / "prefs"
    prefs.mkdir()
    env = {k: v for k, v in os.environ.items()
           if not k.upper().startswith(("LAWKB_", "GPUI_KIT_DRIVER", "ORT_"))}
    env.update(PATH=os.path.join(os.environ["SystemRoot"], "System32") if os.name == "nt" else os.defpath,
               LAWKB_DRIVER_CONFIG_DIR=str(prefs), LAWKB_DESKTOP_INSTANCE_LOCK=str(root / "lock"),
               LAWKB_DESKTOP_STARTUP_LOG=str(root / "start.log"), GPUI_KIT_DRIVER="stdin",
               GPUI_KIT_DRIVER_SIZE=f"{width}x{height}", HF_HUB_OFFLINE="1", TRANSFORMERS_OFFLINE="1")
    mod = "cmd" if sys.platform == "darwin" else "ctrl"
    settings_ids = ("appearance-select", "zoom-select", "save-settings", "settings-search")
    chat_ids = ("search", "switch-page")
    script = ["wait 600", "click label:设置", "wait 180"]
    if width <= 800:
        script += ["click id:settings-category-select"]
    script += ["click label:界面与无障碍", "wait 180", "click label:减少动态效果", "wait 150"]
    snap = lambda ids: [f"find id:{name}" for name in ids]
    script += snap(settings_ids) + [f"key {mod}-s", "wait 150"] + snap(settings_ids)
    script += ["wait 3600"] + snap(settings_ids) + ["click label:返回对话", "wait 300"]
    script += snap(chat_ids) + [f"key {mod}-n", "wait 150"] + snap(chat_ids)
    script += ["wait 3600"] + snap(chat_ids) + ["quit"]
    sets = drive(exe, env, "\n".join(script) + "\n")
    def rect(rows):
        require(len(rows) == 1 and rows[0].get("visible"), "Geometry probe is missing or ambiguous")
        value = rows[0]["bounds"]
        return tuple(value[k] for k in ("x", "y", "width", "height"))
    def stable(rows, ids):
        chunks = [[rect(v) for v in rows[i:i+len(ids)]] for i in range(0, len(rows), len(ids))]
        require(len(chunks) == 3 and chunks[0] == chunks[1] == chunks[2],
                f"{width}x{height} control bounds changed across feedback: {ids}: {chunks}")
    require(len(sets) == 3*(len(settings_ids)+len(chat_ids)), "Missing driver observations")
    stable(sets[:3*len(settings_ids)], settings_ids)
    stable(sets[3*len(settings_ids):], chat_ids)

    # A clear-confirm dialog may resize the rail while it is intentionally open.
    # Compare the same single-session rail before, after success and after toast expiry.
    work = root / "synthetic-history"
    work.mkdir()
    fresh = root / "history-prefs"
    fresh.mkdir()
    history_env = dict(env, LAWKB_DRIVER_CONFIG_DIR=str(fresh))
    rail_ids = ("clear-local-history", "switch-page", "enable-local-history", "find-chat")
    seq = ["wait 500", "click label:设置", "wait 180", "click id:workspace-input",
           "type " + json.dumps(str(work), ensure_ascii=False), "click label:打开工作区",
           "wait 1300", "click label:返回对话", "wait 250"]
    if width <= 800:
        seq += ["click label:展开会话栏", "wait 200"]
    seq += snap(rail_ids) + ["click label:清除会话历史", "wait 120", "find label:取消清除",
                              "click label:确认清除历史", "wait 220"] + snap(rail_ids)
    seq += ["wait 3600"] + snap(rail_ids) + ["quit"]
    observations = drive(exe, history_env, "\n".join(seq) + "\n")
    require(len(observations) == 3*len(rail_ids)+1, "Missing clear-history observations")
    confirm = observations.pop(len(rail_ids))
    require(len(confirm) == 1 and confirm[0].get("visible"), "Destructive confirmation is absent")
    stable(observations, rail_ids)
    require(not (work / ".lawkb-desktop" / "history.json").exists(), "History unexpectedly persisted")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--bin-dir", type=Path, required=True)
    args = p.parse_args()
    for w, h in ((1440, 920), (780, 860)):
        with tempfile.TemporaryDirectory(prefix="lawkb-feedback-") as raw:
            check(args.bin_dir.resolve(), Path(raw), w, h)
        print(f"PASS: {w}x{h} settings save, new chat and history clear did not shift measured controls")
