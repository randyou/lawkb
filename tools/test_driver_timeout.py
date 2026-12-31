from pathlib import Path
import subprocess
from unittest import TestCase
from unittest.mock import patch

from smoke_chat_sessions import drive


class DriverTimeoutTest(TestCase):
    def test_timeouts_fail_without_exposing_inputs(self):
        for options, limit in (({}, 60), ({"timeout": 240}, 240)):
            for output, count in ((None, 0), (b'{"ok":true}', 1)):
                error = subprocess.TimeoutExpired(["private"], limit, output=output)
                with patch("smoke_chat_sessions.subprocess.run", side_effect=error) as run:
                    with self.assertRaises(RuntimeError) as failure:
                        drive(Path("private"), {}, "wait 100\ntype secret", **options)
                    self.assertEqual(run.call_args.kwargs["timeout"], limit)
                    self.assertEqual(str(failure.exception),
                                     f"Desktop driver timed out after {limit}s, captured replies={count}/2")
