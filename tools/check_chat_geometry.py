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


def citation_metrics(path):
    """Compare repeated row pitch, independent of the answer length above it."""
    with Image.open(path) as image:
        pixel = image.convert("RGB").getpixel
        rules = [
            y for y in range(400, 690)
            if all(pixel((x, y)) == (223, 229, 227) for x in (318, 420, 620, 999))
        ]
        if len(rules) < 2:
            raise ValueError("Expected two or more collapsed citation rows")
        return sorted({b - a for a, b in zip(rules, rules[1:])}), pixel((1130, 210))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path)
    parser.add_argument("--citations", action="store_true",
                        help="Also check the synthetic multi-hit fixture with details closed")
    args = parser.parse_args()
    reference = Path(__file__).resolve().parents[1] / "docs/design/v0.2.0/01-chat.png"
    expected = anchors(reference)
    actual = anchors(args.capture)
    if actual != expected:
        raise SystemExit(f"Row and cover boundaries {actual} differ from prototype {expected}")
    print(f"PASS selected row y and reader cover x (exclusive ends): {actual}")
    if args.citations:
        expected = citation_metrics(reference)
        actual = citation_metrics(args.capture)
        if actual != expected:
            raise SystemExit(f"Citation spacing or cover color {actual} differs from {expected}")
        print(f"PASS citation spacing and cover RGB: {actual}")
