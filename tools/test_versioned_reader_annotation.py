from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path
import os
import re
import unittest
from unittest.mock import patch

import smoke_versioned_reader as reader


class VersionedReaderAnnotation(unittest.TestCase):
    def test_fixed_context_and_original_exception(self):
        # Neither the supplied error nor native paths are safe for public annotations.
        error = RuntimeError("private absolute path and token\n::warning::untrusted")
        for actions, runner, enabled in (("true", "Windows", True), ("false", "Windows", False),
                                        ("true", "Linux", False), ("true", "macOS", False)):
            with self.subTest(actions=actions, runner=runner):
                output = StringIO()
                with patch.dict(os.environ, {"GITHUB_ACTIONS": actions, "RUNNER_OS": runner}), redirect_stdout(output):
                    with self.assertRaises(RuntimeError) as caught, reader.annotate_windows_ci_failure():
                        with patch.object(reader.subprocess, "check_output", side_effect=error):
                            reader.prepare_library(Path("unused.exe"), Path("."), {})
                self.assertIs(caught.exception, error)
                if enabled:
                    match = re.fullmatch(r"::error file=tools/smoke_versioned_reader\.py,line=(\d+),"
                                         r"title=Versioned citation smoke::Windows stage: fixture\n", output.getvalue())
                    self.assertIsNotNone(match, output.getvalue())
                    source = Path(reader.__file__).read_text(encoding="utf-8").splitlines()
                    self.assertIn("return subprocess.check_output(", source[int(match[1]) - 1])
                else:
                    self.assertEqual(output.getvalue(), "")

    def test_success_is_silent(self):
        output = StringIO()
        with patch.dict(os.environ, {"GITHUB_ACTIONS": "true", "RUNNER_OS": "Windows"}), redirect_stdout(output):
            with reader.annotate_windows_ci_failure():
                pass
        self.assertEqual(output.getvalue(), "")

class ResultScrollTests(unittest.TestCase):
    start = "search scroll 4 0 0 false\n"
    instant = "search scroll 4 instant -151.25\n"

    def test_interruption_requires_motion_from_the_same_turn(self):
        for tail in ("", "4 60 0 false", "4 145 -10 false", "4 90 -100 true", "5 25 -30 false"):
            with self.subTest(tail=tail):
                self.assertFalse(reader.scroll_ready(self.start + "search scroll " + tail, False))
        self.assertTrue(reader.scroll_ready(self.start + "search scroll 4 68 -45.3 false", False))

    def test_reduced_motion_requires_exactly_one_real_jump(self):
        self.assertFalse(reader.scroll_ready("", True))
        self.assertTrue(reader.scroll_ready(self.instant, True))
        self.assertFalse(reader.scroll_ready(self.instant * 2, True))
        with self.assertRaises(RuntimeError):
            reader.scroll_ready(self.start + self.instant, True)
        with self.assertRaises(RuntimeError):
            reader.scroll_ready(self.instant, False)
