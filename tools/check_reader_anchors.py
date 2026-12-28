"""Validate docked reader geometry, page scroll resets and revision-bound drafts."""
import argparse
import hashlib
import json
from pathlib import Path

from PIL import Image


def receipt(folder):
    return json.loads((folder / "receipt.json").read_text("utf8"))


def pixels(folder, row):
    shot = row["shot"]
    f = folder / shot["image"]
    if f.parent != folder or shot["dpi"] != 96:
        raise ValueError("Expected captured app client pixels at 96 DPI")
    with f.open("rb") as h:
        if hashlib.file_digest(h, "sha256").hexdigest() != shot["sha256"]:
            raise ValueError(f"{f.name}: screenshot SHA mismatch")
    with Image.open(f) as im:
        if im.size != tuple(shot["size"]):
            raise ValueError("Screenshot size mismatch")
        return im.convert("RGB")


def geometry(im):
    if im.size != (1440, 920):
        raise ValueError("Expected 1440x920")
    divider, paper, edge = (223, 229, 227), (251, 252, 251), (119, 137, 131)
    y = 300
    boundaries = [
        x for x in range(900, 1400) if im.getpixel((x, y)) == divider
        and im.getpixel((x + 1, y)) == paper
        and all(im.getpixel((x, t)) == divider for t in (100, 500, 700))
    ]
    if len(boundaries) != 1:
        raise ValueError(f"Reader boundary not found: {boundaries}")
    reader_left = boundaries[0]
    xs = [x for x in range(300, 1030) if im.getpixel((x, 795)) == edge]
    mid = (xs[0] + xs[-1]) // 2
    ys = [y for y in range(715, 910) if im.getpixel((mid, y)) == edge]
    if len(ys) != 2:
        raise ValueError(f"Expected two composer edges, saw {ys}")
    return {"reader_left": reader_left, "column_x_edges": [xs[0], xs[-1]], "composer_y": ys}


def check(prototype, anchor_dir, scroll_dir, note_dir):
    anchor = receipt(anchor_dir)
    scroll = receipt(scroll_dir)
    note = receipt(note_dir)
    if len({v["driver_sha256"] for v in (anchor, scroll, note)}) != 1:
        raise ValueError("Receipts are not from the same driver")
    with Image.open(prototype) as im:
        target = geometry(im.convert("RGB"))
    states = anchor["states"]
    assert set(states) == {"closed", "open1", "next", "previous", "closed2", "reopen"}
    positions = {}
    for tag in ("open1", "next", "previous", "reopen"):
        row = states[tag]
        positions[tag] = geometry(pixels(anchor_dir, row))
        if positions[tag] != target:
            raise ValueError(f"{tag}: native geometry differs from prototype")
        if row["cite1"]["x"] != target["column_x_edges"][0]:
            raise ValueError("Conversation is not aligned to composer")
        if row["input"] != states["open1"]["input"] or row["cite1"] != states["open1"]["cite1"]:
            raise ValueError(f"{tag}: paging changed conversation geometry")
    if states["closed"]["input"] != states["closed2"]["input"]:
        raise ValueError("Closing reader did not restore conversation geometry")
    values = {}
    for tag, row in scroll["states"].items():
        im = pixels(scroll_dir, row)
        # Same synthetic source cover across all runs (not compared to unrelated legal text).
        count = sum(im.getpixel((x, y)) == (225, 240, 235)
                    for x in range(1094, 1190) for y in range(95, 160))
        if count != row["cover_pixels"]:
            raise ValueError(f"{tag}: recorded cover count mismatch")
        values[tag] = count
    for tag in ("open1", "next", "previous", "toggle2"):
        if values[tag] < 1000 or not scroll["states"][tag]["reader_toggle"]:
            raise ValueError(f"{tag}: reader did not return to cover")
    for tag in ("scrolled1", "scrolled2", "scrolled3"):
        if values[tag] > 50:
            raise ValueError(f"{tag}: negative scroll/closed state not reproduced")
    closed = pixels(scroll_dir, scroll["states"]["toggle1"])
    if (scroll["states"]["toggle1"]["reader_toggle"]
            or all(closed.getpixel((1066, y)) == (223, 229, 227) for y in (80, 300, 500))):
        raise ValueError("Toolbar did not close reader")
    if not scroll["states"]["toggle1"]["cite1"]["focused"]:
        raise ValueError("Closing from toolbar did not return to original citation")
    drafts = {tag: row["note_draft"] for tag, row in note["states"].items()}
    expected = {"draft1": "A条未保存草稿", "next_empty": "",
                "prev_preserved": "A条未保存草稿", "next_preserved": "B条未保存草稿"}
    if drafts != expected:
        raise ValueError(f"Drafts crossed a citation or were lost: {drafts}")
    return {"prototype": target, "native": positions, "cover_pixels": values,
            "drafts": drafts}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("prototype", "anchors", "scroll", "notes"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    print(json.dumps(check(args.prototype, args.anchors, args.scroll, args.notes),
                     ensure_ascii=False, indent=2))
