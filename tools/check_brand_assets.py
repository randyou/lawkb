"""Check brand assets and all desktop icon layers. Requires Pillow."""

from pathlib import Path
from xml.etree import ElementTree
import unittest

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
BRAND = ROOT / "assets" / "brand"
SIZES = (16, 20, 24, 32, 40, 48, 64, 96, 128, 256, 512, 1024)


class BrandAssets(unittest.TestCase):
    def test_vector_sources(self):
        for asset in BRAND.glob("*.svg"):
            with self.subTest(asset=asset.name):
                root = ElementTree.parse(asset).getroot()
                self.assertEqual(root.get("aria-label"), "LawKB")
                self.assertIn("viewBox", root.attrib)
                # Self-contained outlines with no linked fonts or nested images.
                for tag in root.iter():
                    self.assertIn(tag.tag.split("}")[-1], {"svg", "g", "rect", "path"})
        self.assertEqual(
            (BRAND / "app-icon.svg").read_text(encoding="utf-8"),
            (ROOT / "release/lawkb.svg").read_text(encoding="utf-8"),
        )

    def test_dimensions(self):
        images = {
            "og-image.png": (1200, 630),
            "apple-touch-icon.png": (180, 180),
            "apple-source-1024.png": (1024, 1024),
            "favicon-32.png": (32, 32),
            "logo.png": (1472, 320),
            "logo-reverse.png": (1472, 320),
            "mark-green.png": (768, 640),
            "mark-reverse.png": (768, 640),
        }
        images.update({f"png/lawkb-{n}.png": (n, n) for n in SIZES})
        for name, size in images.items():
            with self.subTest(name=name), Image.open(BRAND / name) as image:
                self.assertEqual(image.size, size)
                alpha = image.convert("RGBA").getchannel("A").getextrema()
                self.assertEqual(alpha[1], 255)
                if name.startswith(("apple-", "og-")):
                    self.assertEqual(alpha[0], 255)
                else:
                    self.assertLess(alpha[0], 16)

    def check_layer(self, image, size):
        with Image.open(BRAND / f"png/lawkb-{size}.png") as expected:
            self.assertEqual(image.size, (size, size))
            self.assertEqual(
                image.convert("RGBA").tobytes(), expected.convert("RGBA").tobytes()
            )

    def test_ico(self):
        for name, sizes in (("lawkb.ico", SIZES[:10]), ("favicon.ico", (16, 32, 48))):
            with Image.open(BRAND / name) as icon:
                self.assertEqual(icon.ico.sizes(), {(n, n) for n in sizes})
                for n in sizes:
                    with self.subTest(file=name, size=n):
                        self.check_layer(icon.ico.getimage((n, n)), n)

    def test_icns(self):
        sizes = {(n, n, scale) for n in (16, 32, 128, 256, 512) for scale in (1, 2)}
        sizes.add((64, 64, 1))
        with Image.open(BRAND / "lawkb.icns") as icon:
            self.assertEqual(set(icon.info["sizes"]), sizes)
            for size in sizes:
                with self.subTest(size=size):
                    self.check_layer(icon.icns.getimage(size), size[0] * size[2])


if __name__ == "__main__":
    unittest.main()
