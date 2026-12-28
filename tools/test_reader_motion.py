import copy
import unittest

from check_reader_motion import InvalidCapture, summarize


def fixture():
    def section(points):
        return [[i * 16, x, x + 695, 255] for i, x in enumerate(points)]
    points = [502, 456, 410, 360, 315]
    return {"failures": [], "binary_sha256": "f"*64,
            "capture_results": [{"image": name, "dpi": 96, "size": [1440, 920]}
                                for name in ("chat-synthetic-retrieved.png", "chat-synthetic-reader.png")],
            "open": section(points), "close": section(points[::-1]), "reopen": section(points)}


class ReaderMotionTests(unittest.TestCase):
    def test_fixed_width_monotonic(self):
        self.assertEqual(summarize(fixture())["warnings"], [])

    def test_rejects_bounce_without_layout_shift(self):
        f = fixture()
        f["close"][2][1:3] = [340, 1035]
        with self.assertRaisesRegex(InvalidCapture, "reverse motion"):
            summarize(f)

    def test_rejects_width_changes(self):
        f = fixture()
        f["open"][2][2] += 1
        with self.assertRaisesRegex(InvalidCapture, "width drift"):
            summarize(f)

    def test_rejects_incomplete_animation(self):
        f = fixture()
        f["open"] = f["open"][:4]
        with self.assertRaisesRegex(InvalidCapture, "wrong endpoints"):
            summarize(f)

    def test_rejects_bad_geometry_and_capture_error(self):
        base = fixture()
        for change in ("dimensions", "errors", "non_monotonic_time"):
            with self.subTest(change=change):
                f = copy.deepcopy(base)
                if change == "dimensions":
                    f["capture_results"][0]["size"] = [780, 860]
                elif change == "errors":
                    f["failures"] = ["capture failed"]
                else:
                    f["reopen"][1][0] = 0
                with self.assertRaises(InvalidCapture):
                    summarize(f)

    def test_sampling_gap_is_separate_warning(self):
        f = fixture()
        f["open"][-1][0] += 140
        self.assertIn("sample gap", summarize(f)["warnings"][0])


if __name__ == "__main__":
    unittest.main()
