"""Check native Windows composer focus targets and outline pixels (96 DPI)."""
import argparse
import hashlib
import json
from pathlib import Path

from PIL import Image


def check(directory):
    payload = json.loads((directory / "receipt.json").read_text(encoding="utf-8"))
    cases = {case["name"]: case for case in payload["cases"]}
    if set(cases) != {"wide", "compact", "contrast200"}:
        raise ValueError("Expected wide, compact and high-contrast 200% observations")
    for name, case in cases.items():
        color = (0, 32, 186) if name == "contrast200" else (22, 93, 204)
        geom = None
        for state in ("typed", "tab", "blur"):
            obs = case[state]
            shot = obs["image"]
            file = directory / shot["image"]
            if file.parent != directory or shot["dpi"] != 96:
                raise ValueError("Unexpected native capture source")
            with file.open("rb") as stream:
                if hashlib.file_digest(stream, "sha256").hexdigest() != shot["sha256"]:
                    raise ValueError(f"{name}/{state}: PNG digest mismatch")
            with Image.open(file) as image:
                if image.size != tuple(shot["size"]):
                    raise ValueError("PNG geometry mismatch")
                crop = tuple(obs["crop"])
                if not (0 <= crop[0] < crop[2] <= image.width and 0 <= crop[1] < crop[3] <= image.height):
                    raise ValueError("Crop lies outside client bounds")
                view = image.convert("RGB").crop(crop)
                middle = view.width // 2
                ring_rows = [y for y in range(view.height) if view.getpixel((middle, y)) == color]
                pixels = dict((rgb, n) for n, rgb in view.getcolors(view.width * view.height)).get(color, 0)
                if state != "blur" and len(ring_rows) == 6:
                    border = (0, 0, 0) if name == "contrast200" else (119, 137, 131)
                    inner_top, inner_bottom = ring_rows[2], ring_rows[3]
                    if (view.getpixel((middle, inner_top + 3)) != border or
                            view.getpixel((middle, inner_bottom - 3)) != border or
                            any(view.getpixel((middle, y)) != (255, 255, 255)
                                for y in (inner_top+1, inner_top+2, inner_bottom-1, inner_bottom-2))):
                        raise ValueError(f"{name}/{state}: expected two clear pixels between outline and form border")
            if state == "blur":
                if ring_rows or pixels or obs["input_focused"] or obs["send_focused"]:
                    raise ValueError(f"{name}: outline or focus remained after leaving composer")
                continue
            now = (obs["query"], obs["send"])
            if geom is not None and now != geom:
                raise ValueError(f"{name}: tabbing changed control geometry")
            geom = now
            if bool(obs["input_focused"]) != (state == "typed") or bool(obs["send_focused"]) != (state == "tab"):
                raise ValueError(f"{name}/{state}: focus is on the wrong control")
            if len(ring_rows) != 6 or ring_rows[2] - ring_rows[0] != 2 or ring_rows[5] - ring_rows[3] != 2 or pixels < 1000:
                raise ValueError(f"{name}/{state}: expected two solid 3 px edges in the approved ring color")
        print(f"PASS {name}: 3 px outline, 2 px clearance and stable keyboard focus geometry")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture", type=Path)
    check(parser.parse_args().capture.resolve())
