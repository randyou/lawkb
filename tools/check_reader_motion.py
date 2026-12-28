"""Validate a Windows 1440x920, 96-DPI reader-transition capture, not frame rate."""
import argparse
import hashlib
import json
import re
import sys
from pathlib import Path


class InvalidCapture(ValueError):
    pass


def require(value, message):
    if not value:
        raise InvalidCapture(message)


def summarize(capture):
    require(isinstance(capture, dict), "expected an object")
    require(capture.get("failures") == [], "driver capture contains errors")
    digest = capture.get("binary_sha256")
    require(isinstance(digest, str) and re.fullmatch(r"[0-9a-f]{64}", digest),
            "missing lowercase driver SHA-256")
    screenshots = capture.get("capture_results")
    require(isinstance(screenshots, list), "missing endpoint screenshots")
    for name in ("chat-synthetic-retrieved.png", "chat-synthetic-reader.png"):
        matches = [s for s in screenshots if isinstance(s, dict) and s.get("image") == name]
        require(len(matches) == 1 and matches[0].get("dpi") == 96
                and matches[0].get("size") == [1440, 920], f"{name}: expected 1440x920 at 96 DPI")
    report = {"driver_sha256": digest, "transitions": {}, "warnings": []}
    for kind, start, end in (("open", 502, 315), ("close", 315, 502), ("reopen", 502, 315)):
        samples = capture.get(kind)
        require(isinstance(samples, list) and len(samples) >= 4, f"{kind}: insufficient samples")
        require(all(isinstance(s, list) and len(s) == 4 and
                    all(type(v) is int for v in s) for s in samples), f"{kind}: invalid sample")
        times = [s[0] for s in samples]
        left = [s[1] for s in samples]
        require(all(b > a for a, b in zip(times, times[1:])), f"{kind}: invalid timestamps")
        require(all(s[2] - s[1] + 1 == 696 for s in samples), f"{kind}: composer width drift")
        require(abs(left[0]-start) <= 1 and abs(left[-1]-end) <= 1, f"{kind}: wrong endpoints")
        sign = 1 if end > start else -1
        steps = [(b-a)*sign for a,b in zip(left,left[1:])]
        require(min(steps) >= 0, f"{kind}: reverse motion")
        require(len(set(left)) >= 4, f"{kind}: too few distinct positions")
        gap = max(b-a for a,b in zip(times,times[1:]))
        report["transitions"][kind] = {
            "samples":len(samples), "distinct_x":len(set(left)), "composer_width_px":696,
            "max_sampled_step_px":max(steps), "max_interval_ms":gap,
        }
        if gap > 100:
            report["warnings"].append(f"{kind}: {gap} ms sample gap; no continuous frame-rate claim")
        if max(steps) > 56:
            report["warnings"].append(f"{kind}: large sampled displacement {max(steps)} px")
    return report


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("--driver", type=Path, help="verify the exact binary; never executes it")
    args = parser.parse_args(argv)
    try:
        data = json.loads(args.manifest.read_text(encoding="utf-8-sig"))
        report = summarize(data)
        for source in data["capture_results"]:
            # Only the two captures used by this fixture are required.
            name = source.get("image")
            if name not in ("chat-synthetic-retrieved.png", "chat-synthetic-reader.png"):
                continue
            with (args.manifest.parent / name).open("rb") as f:
                require(hashlib.file_digest(f, "sha256").hexdigest() == source.get("sha256"),
                        f"{name}: screenshot digest mismatch")
        if args.driver:
            with args.driver.open("rb") as f:
                require(hashlib.file_digest(f, "sha256").hexdigest() == report["driver_sha256"],
                        "driver digest mismatch")
        print(json.dumps(report, indent=2))
        return 0
    except (InvalidCapture, OSError, ValueError, TypeError, AttributeError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
