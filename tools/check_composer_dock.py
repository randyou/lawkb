"""Verify the composer border against approved screenshots and short-window behavior."""
import argparse
import hashlib
import json
from pathlib import Path

from PIL import Image


def border(image, center, color):
    # Scan a broad central stretch, not a button, text or a rounded corner.
    xs = range(center - 200, center + 201, 10)
    ys = [y for y in range(image.height // 2, image.height)
          if all(image.getpixel((x, y)) == color for x in xs)]
    if len(ys) != 2:
        raise ValueError(f"Expected two long horizontal edges, found {ys}")
    return ys


def load_png(path, size, digest=None):
    if digest:
        with path.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                raise ValueError(f"Wrong screenshot digest: {path.name}")
    with Image.open(path) as img:
        if img.size != size:
            raise ValueError(f"{path.name}: {img.size} is not {size}")
        return img.convert("RGB")


def check(design, capture):
    data = json.loads((capture / "receipt.json").read_text("utf8"))
    rows = {v["case"]: v for v in data["cases"]}
    if set(rows) != {"wide", "compact", "short", "contrast200"}:
        raise ValueError("Missing native window sizes")
    result = {}
    for name, row in rows.items():
        shot = row["capture"]
        size = tuple(map(int, row["size"].split("x")))
        if shot["dpi"] != 96 or tuple(shot["size"]) != size:
            raise ValueError(f"{name}: client coordinates are not 96-DPI pixels")
        image = load_png(capture / shot["image"], size, shot["sha256"])
        q, s = row["query"], row["send"]
        mid = round(q["x"] + q["width"] / 2)
        color = (0, 0, 0) if name == "contrast200" else (119, 137, 131)
        seen = border(image, mid, color)
        pos = {"native_y": seen}
        if name in ("compact", "wide"):
            ref = "04-compact.png" if name == "compact" else "01-chat.png"
            center = 390 if name == "compact" else 663
            pos["design_y"] = border(load_png(design / ref, size), center, color)
            if pos["design_y"] != seen:
                raise ValueError(f"{name}: renderer {seen} differs from prototype {pos['design_y']}")
            if name == "compact":
                # Neither fixture has a docked reader in this compact case.
                line = (seen[0] + seen[1]) // 2
                refs = load_png(design / ref, size)
                bounds = lambda im: [x for x in range(im.width) if im.getpixel((x, line)) == color]
                xs, ref_xs = bounds(image), bounds(refs)
                if not xs or not ref_xs or [xs[0], xs[-1]] != [ref_xs[0], ref_xs[-1]]:
                    raise ValueError("Compact left or right edge differs from approved screenshot")
                pos["native_x"] = [xs[0], xs[-1]]
        short = name in ("short", "contrast200")
        draft = row["four_lines_query"]
        if not (row["empty_disabled"] and row["typed_enabled"] and row["tab_to_send"]
                and row["draft_value"].splitlines() == ["合成第1行", "第2行", "第3行", "第4行"]):
            raise ValueError(f"{name}: submit, focus or multiline editing failed")
        if (short and (q != draft or q["height"] > (59 if name == "contrast200" else 30))
                or not short and draft["height"] <= q["height"]):
            raise ValueError(f"{name}: incorrect multiline viewport behavior")
        if not (seen[0] < q["y"] < s["y"] and s["y"] + s["height"] <= seen[1] < size[1]):
            raise ValueError(f"{name}: input or submit is clipped")
        pos["viewport_heights_empty_four_lines"] = [q["height"], draft["height"]]
        result[name] = pos
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("design", type=Path)
    parser.add_argument("capture", type=Path)
    args = parser.parse_args()
    print(json.dumps(check(args.design, args.capture), indent=2))
