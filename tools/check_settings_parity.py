"""Check Windows 96 DPI settings regressions with Pillow. Not release sign-off."""
import argparse
import hashlib
import json
from pathlib import Path

from PIL import Image, ImageChops, ImageStat

# Reference, capture, maximum percentage above 8, maximum MAE, reference SHA-256.
CASES = (
    ("02-settings.png", "settings-evidence-edited.png", 3.5, 2.8,
     "c44bea96cee33c7c45207f6909b9c0188fb32e9c5119023613ef4da0f2e62542"),
    ("03-accessibility.png", "settings-contrast.png", 3.4, 3.8,
     "1ae5ad18463cc14e9151acae779a499753f59e348c0ba896682592a13e34816d"),
    ("05-zoom.png", "settings-zoom.png", 4.7, 5.4,
     "d57c4025707e8f01ec9996e1aeb07d7a49c9b39f3b2b70cb580d0eb479350a71"),
)


def load(path, digest):
    if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
        raise ValueError(f"{path.name}: SHA-256 mismatch")
    with Image.open(path) as image:
        return image.convert("RGB")


def check(design, capture):
    manifest = json.loads((capture / "capture.json").read_text(encoding="utf-8"))
    print("driver", manifest["binary_sha256"])
    passed = True
    for ref, name, max_pct, max_mae, digest in CASES:
        item, = (x for x in manifest["capture_results"] if x["image"] == name)
        expected = load(design / ref, digest)
        actual = load(capture / name, item["sha256"])
        if (item["dpi"] != 96 or tuple(item["size"]) != actual.size
                or actual.size != expected.size):
            raise ValueError(f"{name}: expected 96 DPI and {expected.size}")
        diff = ImageChops.difference(expected, actual)
        r, g, b = diff.split()
        histogram = ImageChops.lighter(ImageChops.lighter(r, g), b).histogram()
        pct = 100 * sum(histogram[9:]) / sum(histogram)
        mae = sum(ImageStat.Stat(diff).mean) / 3
        ok = pct <= max_pct and mae <= max_mae
        print(ref, f"delta>8={pct:.4f}% MAE={mae:.4f}", "PASS" if ok else "FAIL")
        passed &= ok
    return passed


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("design", type=Path)
    parser.add_argument("capture", type=Path)
    args = parser.parse_args()
    try:
        raise SystemExit(0 if check(args.design, args.capture) else 1)
    except (KeyError, ValueError, OSError, TypeError) as error:
        parser.error(str(error))
