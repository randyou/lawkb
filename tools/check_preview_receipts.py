"""Offline checks for the two-source Windows preview receipts. Never issue requests."""
import argparse
import hashlib
import json
from copy import deepcopy
from pathlib import Path

# Frozen synthetic fixture + complete authorized request from the f4bb7e4 control.
CONTROL = "7f2a352e12cddafcd833e8de4070f441b27fd67e08777fd775b28d624ea9157d"


def require(condition, rule):
    if not condition:
        raise ValueError(rule)


def inside(box, width, top, bottom):
    return (0 <= box["x"] < box["x"] + box["width"] <= width
            and top <= box["y"] < box["y"] + box["height"] <= bottom)


def validate(folder, mode, data, driver, require_hint=False):
    large = mode in ("zoom", "keyboard")
    width, height = (1440, 920) if mode in ("wide", "resize") else (780, 860)
    display = data["display"]
    require(data["driver_sha256"] == driver, "driver")
    require(display == dict(size=f"{width}x{height}", appearance="light",
                            contrast=large, zoom=200 if large else 100), "display")
    payload = json.dumps([data["fixture"], data["requests"]], sort_keys=True).encode()
    require(hashlib.sha256(payload).hexdigest() == CONTROL, "fixture or wire")
    checks = data["checks"]
    for stage in ("preview-first", "preview-recreated"):
        item = checks[stage]
        require(item["connections"] == item["requests"] == 0, "premature connection")
        require(item["checked"] is False and item["enabled"] is False, "consent reset")
        top, bottom = item["viewport"]
        require(0 <= top < bottom <= height, "viewport")
        title, target = (item[k]["bounds"] for k in ("heading", "target"))
        require(len(item["contexts"]) == (4 if large else 1), "history")
        last = item["contexts"][-1]["bounds"]
        require(last["y"] + last["height"] <= title["y"], "history order")
        if require_hint:
            hint = item["scroll_hint"]
            if large:
                require(hint and hint["visible"] and hint["value"] == "向下滚动", "missing hint")
                box = hint["bounds"]
                require(inside(box, width, top, bottom)
                        and title["x"] + title["width"] <= box["x"]
                        and box["y"] + box["height"] <= target["y"], "hint bounds")
            else:
                require(hint is None, "unexpected hint")
        boxes = [title, target]
        if mode != "keyboard":
            query, first, second, protocol, consent, cancel, send = item["order"]
            boxes.extend([query, first, second, protocol, consent])
            for button in (cancel, send):
                require(button["height"] == (72 if large else 36), "button size")
                require(button["y"] >= consent["y"] + consent["height"], "action order")
                if not large:
                    require(button["y"] + button["height"] <= bottom, "clipped actions")
                require(0 <= button["x"] < button["x"] + button["width"] <= width, "action width")
        for a, b in zip(boxes, boxes[1:]):
            require(a["y"] + a["height"] <= b["y"], "reading order")
        for box in boxes[:2]:
            require(top <= box["y"] < box["y"] + box["height"] <= bottom, "destination")
    scroll = checks["manual_scroll"]
    require(scroll["first"]["y"] != scroll["manual"]["y"]
            and scroll["manual"] == scroll["stable"], "manual scroll")
    if mode == "resize":
        steps = checks["resizes"]
        require(len(steps) == 2, "resize count")
        for step, height in zip(steps, (520, 920)):
            require(step["size"] == [1440, height] and step["connections"] == 0, "resize state")
            require(step["focus"] and step["heading"] == scroll["stable"], "resize position")
            hint = step["hint"]
            if height == 520:
                require(hint and hint["visible"] and hint["value"] == "向下滚动"
                        and inside(hint["bounds"], 1440, *step["viewport"]), "resize hint")
            else:
                require(hint is None, "stale hint")
    if mode == "keyboard":
        switch = checks["session_switch"]
        require(switch["preview_cleared"] and switch["requests"] == switch["connections"] == 0,
                "session reset")
        keys = checks["keyboard"]
        require([x["sel"] for x in keys] == ["id:dismiss-preview", "id:ask-consent",
                                               "id:dismiss-preview", "id:ask"], "tab order")
        require(all(x["element"]["focused"] and x["element"]["visible"] for x in keys), "focus")
        for step in keys:
            top, bottom = step["viewport"]
            require(0 <= top < bottom <= height and inside(step["element"]["bounds"], width, top, bottom),
                    "clipped focus")
    approved = checks["approved"]
    require(approved["consent"]["checked"] and not approved["ask"]["disabled"]
            and approved["connections"] == approved["requests"] == 0, "approval")
    require(checks["complete"]["requests"] == 1, "send count")
    for stage in ("preview-first", "preview-recreated", "approved", "complete"):
        shot = checks[stage + "-shot"] if stage.startswith("preview-") else checks[stage]["shot"]
        name = stage + ".png"
        require(shot["image"] == name and shot["size"] == [width, height], "image geometry")
        require(hashlib.sha256((folder / name).read_bytes()).hexdigest() == shot["sha256"], "image hash")


def negatives(folder, data, driver):
    # Exercise real receipts in memory without changing any evidence on disk.
    cases = [
        ("driver", lambda d: d.update(driver_sha256="wrong")),
        ("fixture or wire", lambda d: d.update(requests=[])),
        ("premature connection", lambda d: d["checks"]["preview-recreated"].update(connections=1)),
        ("clipped actions", lambda d: d["checks"]["preview-first"]["order"][-1].update(y=900)),
        ("manual scroll", lambda d: d["checks"]["manual_scroll"]["stable"].update(y=999)),
        ("image hash", lambda d: d["checks"]["complete"]["shot"].update(sha256="wrong")),
    ]
    for expected, mutate in cases:
        bad = deepcopy(data)
        mutate(bad)
        try:
            validate(folder, "wide", bad, driver)
        except ValueError as error:
            if str(error) == expected:
                continue
            raise
        raise RuntimeError(f"Missed negative case: {expected}")
    from tempfile import TemporaryDirectory
    with TemporaryDirectory() as empty:
        try:
            validate(Path(empty), "wide", data, driver)
        except FileNotFoundError:
            pass
        else:
            raise RuntimeError("Missing screenshot accepted")
    print(f"{len(cases) + 1} negative cases rejected")


def keyboard_negatives(folder, data, driver):
    cases = [
        ("clipped focus", lambda c: c["keyboard"][-1]["element"]["bounds"].update(y=650)),
        ("missing hint", lambda c: c["preview-recreated"].update(scroll_hint=None)),
        ("hint bounds", lambda c: c["preview-first"]["scroll_hint"]["bounds"].update(x=0)),
    ]
    for rule, mutate in cases:
        bad = deepcopy(data)
        mutate(bad["checks"])
        try:
            validate(folder, "keyboard", bad, driver, require_hint=True)
        except ValueError as error:
            if str(error) == rule:
                continue
            raise
        raise RuntimeError(f"Missed negative case: {rule}")
    print(f"{len(cases)} hint and focus negative cases rejected")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("prefix", type=Path, help="Folder prefix without -wide, -narrow, -zoom, -keyboard")
    parser.add_argument("--driver-sha256", required=True)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--require-hint", action="store_true", help="Require scroll_hint in first and recreated receipts")
    parser.add_argument("--resize", action="store_true", help="Check a fifth same-window resize receipt")
    args = parser.parse_args()
    if len(args.driver_sha256) != 64 or any(c not in "0123456789abcdef" for c in args.driver_sha256):
        parser.error("Expected a lowercase SHA-256 digest from the tested driver")
    modes = ["wide", "narrow", "zoom", "keyboard"]
    if args.resize:
        modes.append("resize")
    for mode in modes:
        folder = args.prefix.with_name(args.prefix.name + "-" + mode)
        try:
            data = json.loads((folder / "receipt.json").read_text(encoding="utf8"))
            validate(folder, mode, data, args.driver_sha256, args.require_hint)
            if mode == "keyboard" and args.self_test and args.require_hint:
                keyboard_negatives(folder, data, args.driver_sha256)
            if mode == "wide" and args.self_test:
                negatives(folder, data, args.driver_sha256)
        except (ValueError, KeyError, OSError, TypeError, IndexError) as error:
            raise SystemExit(f"{mode}: {error}") from error
        print(f"{mode} PASS")


if __name__ == "__main__":
    main()
