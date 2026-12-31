"""Check native ordinary Windows split-product isolation receipts."""
import argparse
import hashlib
import json
from pathlib import Path, PureWindowsPath

from PIL import Image


def verify_shots(folder, node):
    if isinstance(node, list):
        for val in node:
            verify_shots(folder, val)
    elif isinstance(node, dict):
        if "image" in node and "sha256" in node:
            f = folder / node["image"]
            if f.parent != folder or node["dpi"] != 96:
                raise ValueError("Expected the isolated 96-DPI app client")
            with f.open("rb") as stream:
                if hashlib.file_digest(stream, "sha256").hexdigest() != node["sha256"]:
                    raise ValueError(f"{f.name}: screenshot hash mismatch")
            with Image.open(f) as image:
                if image.size != tuple(node["size"]) or image.size != (1200, 800):
                    raise ValueError("Unexpected native client size")
        else:
            for val in node.values():
                verify_shots(folder, val)


def log_text(row):
    return "\n".join(row["log"])


def check(folder):
    r = json.loads((folder / "receipt.json").read_text("utf8"))
    c = r["checks"]
    for key, marker in (
            ("desktop2_auto_conflict", "another writer"),
            ("missing_worker_auto", "lawkb-worker.exe"),
            ("missing_ort_auto", "onnxruntime.dll")):
        log = log_text(c[key])
        if ("原路径已保留" not in log or marker not in log.lower()
                or "desktop status: Workspace ready" in log):
            raise ValueError(f"{key}: saved workspace failure lost its actual cause or erroneously opened")
    desktop = PureWindowsPath(r["desktop_package"])
    cli = PureWindowsPath(r["cli_package"])
    if desktop == cli:
        raise ValueError("Not separate products")
    worker = c["desktop_own_worker_ort"]
    for sample in (worker, c["desktop2_search_no_foreign_paths"]):
        if PureWindowsPath(sample["worker"]["path"]) != desktop / "bin/lawkb-worker.exe":
            raise ValueError("Desktop launched a foreign worker")
        if [PureWindowsPath(m) for m in sample["onnx_modules"]] != [desktop / "bin/onnxruntime.dll"]:
            raise ValueError("Desktop loaded a foreign/missing ORT module")
    if (PureWindowsPath(worker["poison_foreign_worker"]) != cli / "bin/lawkb-worker.exe"
            or PureWindowsPath(worker["poison_foreign_ort"]) != cli / "bin/onnxruntime.dll"):
        raise ValueError("Resource redirection negative control missing")
    if ("desktop status: Workspace ready" not in log_text(c["desktop_open_poisoned_env"])
            or "1 results" not in log_text(c["native_search"])
            or "ValuePattern" not in c["native_search"]["uia"]["stdout"]):
        raise ValueError("The ordinary app did not perform a native actual search")
    for key, expected_command in (
            ("same_workspace_cli_write_probe", "init"),
            ("same_workspace_cli_read_probe", "search")):
        case = c[key]
        if case["args"][0] != expected_command or case["exit"] != 1 or "another writer" not in case["stderr"].lower():
            raise ValueError("Workspace exclusive app lease conflict not enforced")
    if not c["different_workspace_cli"]["result_count"] or not c["different_workspace_cli"]["desktop_still_running"]:
        raise ValueError("Independent CLI on another library was not available")
    if ("another writer" not in log_text(c["desktop2_manual_conflict"]).lower()
            or "desktop status: Workspace ready" not in log_text(c["desktop2_after_first_exit"])
            or "1 results" not in log_text(c["desktop2_search_no_foreign_paths"])):
        raise ValueError("Second ordinary app did not refuse then recover")
    for key, resource in (("missing_worker_manual", "lawkb-worker.exe"),
                          ("missing_ort_manual", "onnxruntime.dll")):
        case = c[key]
        if (resource not in log_text(case).lower() or "desktop status: Workspace ready" in log_text(case)
                or not case["no_worker_started"]):
            raise ValueError("Missing own product resource did not fail closed")
    if (c["cli_after_desktops_exit"]["block"] != c["cli_baseline"]["block"]
            or c["packages_unchanged_data_usable"]["block"] != c["cli_baseline"]["block"]
            or not c["packages_unchanged_data_usable"]["package_digests_equal"]
            or not c["packages_unchanged_data_usable"]["real_profile_untouched"]):
        raise ValueError("Original package or synthetic workspace changed unexpectedly")
    verify_shots(folder, c)
    return {"ordinary_native_search": True,
            "desktop_uses_own_worker_and_ort": True,
            "same_workspace_cli_read_and_write_refused": True,
            "different_workspace_cli_succeeded": True,
            "second_desktop_conflict_then_recovery": True,
            "missing_worker_and_ort_fail_closed": True,
            "auto_reopen_preserves_cause": True,
            "synthetic_block_identity_preserved": True,
            "packages_unchanged": True}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path)
    args = parser.parse_args()
    print(json.dumps(check(args.capture.resolve()), indent=2))
