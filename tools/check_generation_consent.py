"""Validate Windows native loopback generation consent QA (synthetic fixture only)."""
import argparse
import hashlib
import json
from pathlib import Path
from urllib.parse import urlsplit

from PIL import Image


def verify_screenshots(folder, node):
    if isinstance(node, list):
        for item in node:
            verify_screenshots(folder, item)
    elif isinstance(node, dict):
        if "image" in node and "sha256" in node:
            f = folder / node["image"]
            if f.parent != folder or node["dpi"] != 96:
                raise ValueError("Unexpected image path or DPI")
            with f.open("rb") as stream:
                if hashlib.file_digest(stream, "sha256").hexdigest() != node["sha256"]:
                    raise ValueError(f"{f.name}: wrong image digest")
            with Image.open(f) as image:
                if image.size != tuple(node["size"]) or image.size != (1440, 920):
                    raise ValueError("Unexpected capture geometry")
        else:
            for value in node.values():
                verify_screenshots(folder, value)


def check_initial_layout(checks):
    """The short single-source fixture must fit above the dock at 1440 x 920."""
    for name in ("answer-preview-target", "answer-preview-query", "answer-preview-evidence-1",
                 "ask-consent", "ask", "dismiss-preview"):
        b = checks.get("initial_" + name)
        if not b or not (0 <= b["x"] < b["x"] + b["width"] <= 1440
                         and 64 <= b["y"] < b["y"] + b["height"] <= 750):
            raise ValueError(f"Missing or clipped preview control: {name}")


def check(folder, *, require_layout=False):
    r = json.loads((folder / "receipt.json").read_text("utf8"))
    c, req = r["checks"], r["requests"]
    if require_layout or "initial_ask-consent" in c:
        check_initial_layout(c)
    endpoint = urlsplit(r["endpoint"])
    if endpoint.scheme != "http" or endpoint.hostname != "127.0.0.1" or endpoint.path != "/v1":
        raise ValueError("QA requires the synthetic loopback endpoint")
    preview = c["preview"]
    if (preview["requests"] or preview["connections"] or not preview["confirm"][0]["disabled"]
            or preview["consent"][0]["checked"]):
        raise ValueError("No separation between preview and approval")
    for tag in ("consent_cancel_zero", "scope_change_zero", "model_change_zero"):
        if c[tag] != {"connections": 0, "requests": 0}:
            raise ValueError(f"Unexpected pre-approval connection: {tag}")
    modes = ["success", "stall", "drop", "retry", "quiet"]
    if len(req) != len(modes) or r["accepted_connections"] != ["127.0.0.1"] * len(modes):
        raise ValueError("Wrong number of HTTP connections")
    observations = [c["first_send"], c["stall_started"]["wire"], c["drop"]["wire"],
                    c["retry"]["wire"], c["early_stop_state"]["wire"]]
    for i, (call, obs, mode) in enumerate(zip(req, observations, modes)):
        if call["mode"] != mode or call["path"] != "/v1/chat/completions" or call["has_authorization"]:
            raise ValueError(f"Unexpected HTTP request at {i}")
        wire = call["wire"]
        content = wire["messages"][1]["content"]
        approved = obs["approved_scope"]
        reviewed_question = approved["query"].split("\n", 1)[1]
        reviewed_evidence = approved["evidence"].split("\n", 1)[1]
        if (obs["request_index"] != i or wire["model"] != "qa-local-mock" or not wire["stream"]
                or r["endpoint"] not in approved["target"] or reviewed_question not in content
                or reviewed_evidence not in content or content.count("<evidence id=") != 1):
            raise ValueError(f"Payload differs from the displayed approved scope: {i}")
        if ("ALLOW_MOCK_EVIDENCE" not in content or any(marker in content for marker in
                ("DENY_MOCK_EVIDENCE", "EXPIRED_MOCK_EVIDENCE", "合成完整草稿", "迟到内容不得出现"))):
            raise ValueError(f"Excluded evidence or unselected draft was sent: {i}")
    success = c["completed_state"]
    if (success["heading"] != "模型草稿 · 需人工核验" or not success["verified_sources_section"]
            or "[E1]" not in success["draft"] or "[E99]" in success["draft"]
            or "[unverified citation removed]" not in success["draft"]):
        raise ValueError("Wrong completed citation state")
    for name, heading, draft in (
            ("stopped_state", "生成已停止", "停止试验的未完成片段"),
            ("dropped_state", "生成失败", "断流试验的未完成片段")):
        state = c[name]
        if (state["heading"] != heading or state["draft"] != draft
                or state["verified_sources_section"] or "不作为法律回答" not in state["status"]):
            raise ValueError(f"Incorrect interrupted generation state: {name}")
    early = c["early_stop_state"]["state"]
    if early["heading"] != "生成已停止" or early["draft"] is not None or early["verified_sources_section"]:
        raise ValueError("Stop before first token must remain visible without a fabricated draft")
    if (c["retried_state"]["draft"] != "合成重试完成 [E1]" or
            not c["retried_state"]["verified_sources_section"] or not c["no_history_default"]
            or not c["stop_original_available"] or not c["drop_original_available"]):
        raise ValueError("Retry, local evidence or default private history is broken")
    if c["stop"]["stop_button_present"] or c["drop"]["stop_button_present"] or c["stop"]["source_buttons"] or c["drop"]["source_buttons"]:
        raise ValueError("Interrupted attempt exposed a success-only control")
    if not any("stream ended before the [DONE] marker" in l for l in c["drop"]["log"]):
        raise ValueError("Missing real truncated SSE error")
    verify_screenshots(folder, c)
    return {"zero_before_approval": True, "model_change_revoked": True,
            "authorized_loopback_requests": len(req), "approved_excerpts_exact": True,
            "excluded_evidence_not_transmitted": True, "late_completion_ignored": True,
            "stopped_partial_and_early": True, "truncated_sse_not_success": True,
            "retry_success": True, "loopback_only": True}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path)
    parser.add_argument("--require-layout", action="store_true")
    args = parser.parse_args()
    print(json.dumps(check(args.capture.resolve(), require_layout=args.require_layout), ensure_ascii=False, indent=2))
