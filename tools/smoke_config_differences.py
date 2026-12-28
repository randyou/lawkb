"""Check that saved overrides, import previews and export data remain distinct."""
import json
import sys

from smoke_chat_sessions import NativeDriver
from smoke_desktop_navigation import require


def check_config_differences(exe, env, root):
    mod = "cmd" if sys.platform == "darwin" else "ctrl"
    profile = root / "difference-profile"
    profile.mkdir()
    result_path = "/search/result_limit"
    threshold = "/evidence/dense/model_thresholds/BAAI~1bge-small-zh-v1.5"
    initial = {"schema_version": 1, "base_policy_id": "lawkb-refusal-v4",
               "overrides": {result_path: 8, threshold: 0.625}}
    imported = dict(initial, overrides={result_path: 10, threshold: 0.625})
    # Returning to the real program default removes its override on save/export.
    canonical = dict(initial, overrides={threshold: 0.625})
    prefs = profile / "tuning.user.json"
    prefs.write_text(json.dumps(initial), encoding="utf-8")
    transfer = root / "preview-config.json"
    transfer.write_text(json.dumps(imported), encoding="utf-8")
    original = prefs.read_bytes()
    with NativeDriver(exe, dict(env, LAWKB_DRIVER_CONFIG_DIR=str(profile)), root) as d:
        c = d.command
        def by_id(name):
            return c("find id:" + name)
        def click(name):
            w, h = d.viewport()
            for _ in range(15):
                hits = by_id(name)
                require(len(hits) == 1, f"Missing {name}: {hits}")
                b = hits[0]["bounds"]
                y = b["y"] + b["height"] / 2
                if 104 < y < h - 80:
                    c("click id:" + name)
                    c("wait 150")
                    return
                step = max(80, min(450, round(abs(y-h/2))))
                c(f"scroll {round(w*.7)} {h//2} 0 {-step if y>h/2 else step}")
                c("wait 160")
            raise RuntimeError(f"Could not reveal {name}")
        def labels():
            return {e.get("value") or e.get("label") or "" for e in c("find role:label")}
        c("wait 600")
        c("click label:设置")
        c("wait 200")
        if by_id("settings-category-select"):
            c("click id:settings-category-select")
            c("wait 150")
            c("click label:调优配置")
            c("wait 200")
            require(by_id("settings-category-select")[0]["value"] == "调优配置", "Wrong settings category")
        else:
            c("click label:调优配置")
        c("wait 220")
        require(by_id("config-saved-heading") and not by_id("config-draft-heading"),
                "A clean profile must have no pending overrides")
        delta_labels = labels()
        require(any(v.endswith(" → 8") for v in delta_labels)
                and any(v.endswith(" → 0.625") for v in delta_labels),
                "Saved values are not individually visible")
        require(not by_id("config-json-saved"), "Raw JSON displaced the default summary")
        click("toggle-tuning-json")
        require(json.loads(by_id("config-json-saved")[0]["value"]) == initial
                and not by_id("config-json-text"), "Saved JSON is not an exact saved snapshot")
        click("toggle-tuning-json")
        click("tuning-transfer-path")
        c("type " + json.dumps(str(transfer), ensure_ascii=False))
        click("preview-import-tuning")
        require(prefs.read_bytes() == original and by_id("config-import-heading")
                and not by_id("config-draft-heading") and "8 → 10" in labels(),
                "Preview changed the live draft or hid the proposed differences")
        require(by_id("cancel-tuning-import")[0]["focused"], "Preview did not focus safe cancel")
        c(f"key {mod}-s")
        c("wait 150")
        require(prefs.read_bytes() == original and by_id("apply-tuning-import"),
                "Save committed an unaccepted import")
        c("key escape")
        c("wait 150")
        require(not by_id("apply-tuning-import") and not by_id("config-draft-heading")
                and by_id("tuning-transfer-path")[0]["focused"], "Escape did not discard the preview")

        click("preview-import-tuning")
        click("cancel-tuning-import")
        require(not by_id("config-draft-heading") and prefs.read_bytes()==original,
                "Cancel changed the saved file or current draft")

        click("preview-import-tuning")
        click("tuning-transfer-path")
        c(f"key {mod}-a")
        c("type " + json.dumps(str(root/"different.json"),ensure_ascii=False))
        click("apply-tuning-import")
        require(not by_id("config-draft-heading") and not by_id("apply-tuning-import")
                and prefs.read_bytes()==original, "An import survived a change of source path")
        click("tuning-transfer-path")
        c(f"key {mod}-a")
        c("type " + json.dumps(str(transfer),ensure_ascii=False))
        click("preview-import-tuning")
        transfer.write_text(" " * (1024*1024+5),encoding="utf-8")
        click("preview-import-tuning")
        require(not by_id("apply-tuning-import") and prefs.read_bytes()==original,
                "Oversized input left a stale confirmation armed")
        transfer.write_text(json.dumps(imported),encoding="utf-8")
        click("preview-import-tuning")
        transfer.write_text("{",encoding="utf-8")
        click("apply-tuning-import")
        require(by_id("config-draft-heading") and "8 → 10" in labels()
                and prefs.read_bytes()==original, "Apply re-read new data or prematurely wrote the file")

        click("toggle-tuning-json")
        actual_saved = json.loads(by_id("config-json-saved")[0]["value"])
        actual_draft = json.loads(by_id("config-json-text")[0]["value"])
        require(actual_saved == initial and actual_draft == canonical,
                f"Saved and preview JSON snapshots differ from fixtures: saved={actual_saved}, draft={actual_draft}, expected={canonical}")
        transfer.write_text("{", encoding="utf-8")
        click("preview-import-tuning")
        require(prefs.read_bytes() == original and "8 → 10" in labels(),
                "Invalid import modified the saved file or destroyed the pending draft")
        click("export-tuning")
        require(transfer.read_bytes() == b"{", "Export overwrote an existing file")
        c(f"key {mod}-s")
        c("wait 400")
        require(json.loads(prefs.read_bytes()) == canonical and not by_id("config-draft-heading")
                and json.loads(by_id("config-json-saved")[0]["value"]) == canonical,
                "Saving did not promote the preview to the saved snapshot")
    print("PASS: saved/draft identity, explicit import acceptance/cancel, stale path and oversize rejection, snapshot and no-overwrite export")


def check_unreadable_config(exe, env, root):
    """A corrupt tuning file remains untouched, and its warning survives navigation."""
    mod = "cmd" if sys.platform == "darwin" else "ctrl"
    profile = root / "broken-tuning-profile"
    profile.mkdir()
    prefs = profile / "tuning.user.json"
    original = b'{"schema_version": 1, "overrides": WRONG'
    prefs.write_bytes(original)
    with NativeDriver(exe, dict(env, LAWKB_DRIVER_CONFIG_DIR=str(profile)), root) as d:
        c = d.command
        def page(label):
            if c("find id:settings-category-select"):
                c("click id:settings-category-select")
                c("wait 130")
            c("click label:"+label)
            c("wait 200")
        c("wait 550")
        c("click label:设置")
        c("wait 200")
        for visit in range(2):
            page("调优配置")
            require(c("find id:config-unreadable-title")[0]["value"]=="无法读取调优文件"
                    and "已保留原件" in c("find id:config-unreadable-help")[0]["value"],
                    "Persistent error is missing on the configuration page")
            require(c("find id:config-unreadable-reason")[0]["value"].removeprefix("读取详情："),
                    "The warning lacks its actual load error")
            require(all(c("find id:"+name)[0]["disabled"] for name in
                        ("save-settings","preview-import-tuning","export-tuning")),
                    "Invalid configuration left a writing action available")
            require(not c("find id:reveal-tuning-dir")[0].get("disabled"), "Recovery location is inaccessible")
            c(f"key {mod}-s")
            c("wait 170")
            require(prefs.read_bytes()==original and not c("find id:config-draft-heading"),
                    "Save changed the invalid original or invented a draft")
            if visit==0:
                page("界面与无障碍")
        require(prefs.read_bytes()==original, "The original bytes changed across navigation")
    print("PASS: corrupt tuning warning persists across navigation, writes are disabled and original bytes are preserved")
