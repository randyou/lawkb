from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "lawkb_run_cli_eval", Path(__file__).with_name("run_cli_eval.py")
)
assert SPEC and SPEC.loader
runner = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = runner
SPEC.loader.exec_module(runner)


class RunCliEvalTests(unittest.TestCase):
    def test_jurisdiction_is_derived_from_fixture_tags(self) -> None:
        self.assertEqual(runner.jurisdiction_for(["cn", "national"]), "cn")
        self.assertEqual(runner.jurisdiction_for(["us", "california"]), "us")
        self.assertIsNone(runner.jurisdiction_for(["synthetic"]))

    def test_search_command_maps_forbidden_tags_to_hard_exclusions(self) -> None:
        query = {
            "query": "notice period",
            "forbidden_tags": ["us", "california"],
        }
        command = runner.search_command(
            Path("lawkb"),
            Path("workspace"),
            query,
            limit=5,
            as_of="2026-12-18",
        )
        pairs = list(zip(command, command[1:]))
        self.assertIn(("--exclude-tag", "us"), pairs)
        self.assertIn(("--exclude-tag", "california"), pairs)
        self.assertIn("--authority", command)
        self.assertIn("all", command)

    def test_no_forbidden_tags_adds_no_exclusions(self) -> None:
        command = runner.search_command(
            Path("lawkb"),
            Path("workspace"),
            {"query": "article two", "forbidden_tags": []},
            limit=3,
            as_of="2026-12-18",
        )
        self.assertNotIn("--exclude-tag", command)

    def test_evidence_policy_is_explicit_and_global(self) -> None:
        command = runner.search_command(
            Path("lawkb"),
            Path("workspace"),
            {"query": "article two", "forbidden_tags": []},
            limit=3,
            as_of="2026-12-18",
            evidence_policy=Path("config/evidence-policy.json"),
        )
        self.assertIn(
            ("--evidence-policy", str(Path("config/evidence-policy.json"))),
            list(zip(command, command[1:])),
        )
        self.assertLess(
            command.index("--evidence-policy"), command.index("search")
        )


if __name__ == "__main__":
    unittest.main()
