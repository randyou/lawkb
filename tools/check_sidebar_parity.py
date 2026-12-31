"""Check the approved compact wordmark and left toolbar, only for 96-DPI Windows captures."""
import argparse
import hashlib
import json
from pathlib import Path

from PIL import Image, ImageChops, ImageStat


def sha256(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()



def footer_metrics(reference, actual):
    if reference.size != (1440, 920) or actual.size != reference.size:
        raise ValueError("Footer comparison requires a 1440x920 client")
    area = (0, 848, 260, 920)
    diff = ImageChops.difference(reference.convert("RGB").crop(area),
                                 actual.convert("RGB").crop(area))
    r, g, b = diff.split()
    histogram = ImageChops.lighter(r, ImageChops.lighter(g, b)).histogram()
    return 100 * sum(histogram[9:]) / sum(histogram), sum(ImageStat.Stat(diff).mean) / 3


def check_footer(design, capture):
    manifest = json.loads((capture / "report.json").read_text("utf-8"))
    rows = manifest["screens"]
    for name, size in (("1440x920.png", [1440, 920]), ("780x860.png", [780, 860])):
        row, = (r for r in rows if r["image"] == name)
        file = capture / name
        if row["dpi"] != 96 or row["size"] != size or sha256(file) != row["sha256"]:
            raise ValueError(f"{name}: unexpected capture geometry or digest")
        with Image.open(file) as image:
            if list(image.size) != size:
                raise ValueError(f"{name}: actual PNG dimensions mismatch")
    with Image.open(design / "01-chat.png") as reference, Image.open(capture / "1440x920.png") as actual:
        pct, mae = footer_metrics(reference, actual)
    if pct > 4.5 or mae > 5.2:
        raise ValueError(f"Rail footer regressed: delta>8 {pct:.4f}%, MAE {mae:.4f}")
    print(f"PASS rail footer delta>8 {pct:.4f}% MAE {mae:.4f}; verified narrow capture integrity")


def check(design, capture, brand):
    if sha256(design / "01-chat.png") != "b0ce54efaf8a97165b6f480dc95849b12f44639bc3ac5c3e7a0b1a794ac01013":
        raise ValueError("01-chat.png is not the v0.2.0 reference")
    manifest = json.loads((capture / "capture.json").read_text("utf-8"))
    root = design.parent.parent.parent
    for name in ("logo-compact.svg", "logo-compact-reverse.svg"):
        if sha256(root / "assets" / "brand" / name) != sha256(brand / name):
            raise ValueError(f"{name}: native logo differs from prototype asset")
    def photo(name):
        row, = (x for x in manifest["capture_results"] if x["image"] == name)
        f = capture / name
        if row["dpi"] != 96 or row["size"] != [1440, 920] or sha256(f) != row["sha256"]:
            raise ValueError(f"{name}: unexpected capture geometry or digest")
        with Image.open(f) as image:
            if image.size != (1440, 920):
                raise ValueError(f"{name}: image geometry mismatch")
            return image.convert("RGB")
    light = photo("light.png")
    dark = photo("dark.png")
    contrast = photo("contrast.png")
    reference = Image.open(design / "01-chat.png").convert("RGB")
    if reference.size != light.size:
        raise ValueError("Reference geometry mismatch")
    for label, image, colors in (
        ("light", light, ((18,100,82),(29,43,41))),
        ("dark", dark, ((255,255,255),)),
        ("contrast", contrast, ((18,100,82),(29,43,41))),
    ):
        region = image.crop((10, 10, 152, 62))
        histogram = {rgb: count for count, rgb in region.getcolors(142*52)}
        if any(histogram.get(rgb, 0) < 200 for rgb in colors):
            raise ValueError(f"{label}: expected wordmark color or opacity absent")
    diff = ImageChops.difference(reference.crop((0,0,260,185)), light.crop((0,0,260,185)))
    r, g, b = diff.split()
    hist = ImageChops.lighter(ImageChops.lighter(r, g), b).histogram()
    pct = 100*sum(hist[9:])/sum(hist)
    mae = sum(ImageStat.Stat(diff).mean)/3
    if pct > 7.0 or mae > 6.6:
        raise ValueError(f"Rail header regressed: delta>8 {pct:.4f}%, MAE {mae:.4f}")
    print(f"PASS rail header delta>8 {pct:.4f}% MAE {mae:.4f}; all 3 themes")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("design", type=Path)
    p.add_argument("capture", type=Path)
    p.add_argument("brand", type=Path)
    p.add_argument("--footer-capture", type=Path, help="optional native settings/footer capture directory")
    a = p.parse_args()
    check(a.design.resolve(), a.capture.resolve(), a.brand.resolve())

    if a.footer_capture:
        check_footer(a.design.resolve(), a.footer_capture.resolve())
