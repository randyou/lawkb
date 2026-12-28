"""Compare 96-DPI, 100% light chat captures with the approved prototype."""
import argparse
from pathlib import Path

from PIL import Image


def anchors(path):
    with Image.open(path) as image:
        if image.size != (1440, 920):
            raise ValueError("Expected a 1440x920 client capture")
        image = image.convert("RGB")
    pixel = image.getpixel
    selected = (225, 240, 235)
    # Sample the row fill, avoiding the glyphs, focus accent and variable title.
    rows = [y for y in range(190, 290) if pixel((230, y)) == selected]
    paper = pixel((1430, 110))
    cover = [x for x in range(1070, 1430) if pixel((x, 110)) != paper]
    if not rows or not cover:
        raise ValueError("Expected a selected session and open source reader")
    return (min(rows), max(rows) + 1, min(cover), max(cover) + 1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path)
    args = parser.parse_args()
    reference = Path(__file__).resolve().parents[1] / "docs/design/v0.2.0/01-chat.png"
    expected = anchors(reference)
    actual = anchors(args.capture)
    if actual != expected:
        raise SystemExit(f"Row and cover boundaries {actual} differ from prototype {expected}")
    print(f"PASS selected row y and reader cover x (exclusive ends): {actual}")
