"""Check actual Windows feedback pictures and native geometry, not final accessibility sign-off."""
import argparse
import hashlib
import json
from pathlib import Path

from PIL import Image


def check(directory):
    d = Path(directory)
    r = json.loads((d / "report.json").read_text("utf-8"))
    w, h = map(int, r["viewport"].split("x"))
    samples = r["samples"]
    def rect(frame, ident):
        found = samples[frame][ident]
        if len(found) != 1 or not found[0]["visible"]:
            raise ValueError(f"{frame}: missing {ident}")
        return found[0]["bounds"]
    for group, frames, ids in [
        ("settings", ("settings-before", "settings-after", "settings-later"),
         ("appearance-select", "zoom-select", "save-settings", "settings-search")),
        ("chat", ("chat-before", "chat-during", "chat-later"), ("search", "switch-page")),
    ]:
        for key in ids:
            if not all(rect(frames[0], key) == rect(f, key) for f in frames):
                raise ValueError(f"{group}: {key} moved or resized when feedback changed")
    expected = {i["image"]: i for i in r["screens"]}
    for frame in ("chat-before", "chat-during", "chat-replaced", "chat-later"):
        f = d / (frame + ".png")
        row = expected[f.name]
        if row["size"] != [w, h] or row["dpi"] != 96:
            raise ValueError(f"{frame}: unsupported capture dimensions/DPI")
        with f.open("rb") as source:
            if hashlib.file_digest(source, "sha256").hexdigest() != row["sha256"]:
                raise ValueError(f"{frame}: capture hash does not match manifest")
        with Image.open(f) as im:
            im = im.convert("RGB")
            # Four pixels above the bottom inset is below text; the reference
            # ink fill forms a centered horizontal run without sampling glyphs.
            pixels = im.load()
            x, y = w//2, h-28
            ink = (29, 43, 41)
            lo = hi = x
            if pixels[x,y] == ink:
                while lo > 0 and pixels[lo-1,y] == ink: lo -= 1
                while hi < w-1 and pixels[hi+1,y] == ink: hi += 1
            painted = hi-lo >= 90 and abs((lo+hi)/2-x)<=1
            if painted != (frame in ("chat-during", "chat-replaced")):
                raise ValueError(f"{frame}: expected centered transient surface in the correct state")
    print(f"PASS {w}x{h}: stable controls, centered chat feedback, replacement timer, expiry")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory", type=Path)
    check(p.parse_args().directory)
