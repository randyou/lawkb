from __future__ import annotations

import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("lawkb_eval", Path(__file__).with_name("eval.py"))
assert SPEC and SPEC.loader
eval_module = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = eval_module
SPEC.loader.exec_module(eval_module)


class EvalTests(unittest.TestCase):
    def test_fixture_splits_are_disjoint_and_complete(self) -> None:
        queries = eval_module.load_queries(
            ROOT / "tests/fixtures/legal-kb-v1/queries.jsonl"
        )
        self.assertEqual(len(queries), 16)
        tuning = {query["query_id"] for query in queries if query["split"] == "tuning"}
        acceptance = {
            query["query_id"] for query in queries if query["split"] == "acceptance"
        }
        self.assertEqual(len(tuning), 8)
        self.assertEqual(len(acceptance), 8)
        self.assertTrue(tuning.isdisjoint(acceptance))
        self.assertEqual(sum(1 for query in queries if query["expect_empty"]), 2)

    def test_metrics_filter_and_missing_results(self) -> None:
        queries = [
            {
                "query_id": "q1",
                "split": "tuning",
                "category": "exact",
                "query": "alpha",
                "expected_ids": ["a", "b"],
                "forbidden_tags": ["wrong"],
                "expect_empty": False,
                "risk_tags": [],
                "notes": "",
            },
            {
                "query_id": "q2",
                "split": "tuning",
                "category": "empty",
                "query": "nothing",
                "expected_ids": [],
                "forbidden_tags": [],
                "expect_empty": True,
                "risk_tags": [],
                "notes": "",
            },
        ]
        results = {
            "q1": {
                "fingerprint": "fp-1",
                "systems": {
                    "rrf": {
                        "latency_ms": 10.0,
                        "ranked": [
                            {"ids": {"x"}, "tags": {"wrong"}},
                            {"ids": {"a"}, "tags": set()},
                            {"ids": {"b"}, "tags": set()},
                        ],
                    },
                    "bm25": {
                        "latency_ms": 5.0,
                        "ranked": [],
                    },
                },
            }
        }
        report = eval_module.evaluate(queries, results, [1, 2])
        rrf = report["systems"]["rrf"]["overall"]
        self.assertEqual(rrf["at_k"]["1"]["recall"], 0.0)
        self.assertEqual(rrf["at_k"]["2"]["recall"], 0.5)
        self.assertEqual(rrf["mrr"], 0.5)
        self.assertEqual(rrf["filter_violations_top_max_k"], 1)
        self.assertEqual(rrf["missing_results"], 1)
        self.assertEqual(rrf["at_k"]["1"]["empty_success"], 1.0)
        bm25 = report["systems"]["bm25"]["overall"]
        self.assertEqual(bm25["missing_results"], 1)
        self.assertEqual(bm25["at_k"]["2"]["recall"], 0.0)
        self.assertEqual(report["fingerprints"], ["fp-1"])

    def test_refusal_success_is_distinct_from_strict_empty_rank(self) -> None:
        queries = [
            {
                "query_id": "answerable",
                "split": "tuning",
                "category": "semantic",
                "query": "alpha",
                "expected_ids": ["a"],
                "forbidden_tags": [],
                "expect_empty": False,
                "risk_tags": [],
                "notes": "",
            },
            {
                "query_id": "no-answer",
                "split": "tuning",
                "category": "no_answer",
                "query": "mars",
                "expected_ids": [],
                "forbidden_tags": [],
                "expect_empty": True,
                "risk_tags": [],
                "notes": "",
            },
        ]
        results = {
            "answerable": {
                "fingerprint": None,
                "systems": {
                    "rrf": {
                        "latency_ms": 1.0,
                        "ranked": [
                            {
                                "ids": {"a"},
                                "tags": set(),
                                "dense_rank": 1,
                                "dense_similarity": 0.84,
                                "fused_score": 0.03,
                            }
                        ],
                        "evidence_status": "sufficient",
                        "notices": [],
                    }
                },
            },
            "no-answer": {
                "fingerprint": None,
                "systems": {
                    "rrf": {
                        "latency_ms": 1.0,
                        "ranked": [
                            {
                                "ids": {"x"},
                                "tags": set(),
                                "dense_rank": 1,
                                "dense_similarity": 0.41,
                                "fused_score": 0.02,
                            }
                        ],
                        "evidence_status": "insufficient",
                        "notices": ["insufficient evidence: dense below threshold"],
                    }
                },
            },
        }
        report = eval_module.evaluate(queries, results, [1, 3])
        overall = report["systems"]["rrf"]["overall"]
        self.assertEqual(overall["answerable_sufficient_success"], 1.0)
        self.assertEqual(overall["empty_refusal_success"], 1.0)
        self.assertEqual(overall["at_k"]["1"]["strict_empty_rank_success"], 0.0)
        self.assertEqual(overall["at_k"]["1"]["refusal_success"], 1.0)
        self.assertEqual(overall["at_k"]["1"]["empty_success"], 0.0)

    def test_cli_is_stable_and_rejects_malformed_lines(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            temp = Path(directory)
            queries = temp / "queries.jsonl"
            results = temp / "results.jsonl"
            output = temp / "report.json"
            queries.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "query_id": "q1",
                        "split": "tuning",
                        "category": "exact",
                        "query": "alpha",
                        "expected_ids": ["a"],
                        "forbidden_tags": [],
                        "expect_empty": False,
                        "risk_tags": [],
                    }
                )
                + "\n",
                encoding="utf-8",
            )
            results.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "query_id": "q1",
                        "systems": {
                            "rrf": {
                                "ranked": [{"block_id": "a", "tags": []}]
                            }
                        },
                    }
                )
                + "\n",
                encoding="utf-8",
            )
            completed = subprocess.run(
                [
                    sys.executable,
                    str(ROOT / "tools/eval.py"),
                    "--queries",
                    str(queries),
                    "--results",
                    str(results),
                    "--k",
                    "1",
                    "--output",
                    str(output),
                ],
                check=True,
                capture_output=True,
                text=True,
            )
            self.assertEqual(completed.stdout, "")
            first = output.read_text(encoding="utf-8")
            subprocess.run(
                [
                    sys.executable,
                    str(ROOT / "tools/eval.py"),
                    "--queries",
                    str(queries),
                    "--results",
                    str(results),
                    "--k",
                    "1",
                    "--output",
                    str(output),
                ],
                check=True,
            )
            self.assertEqual(output.read_text(encoding="utf-8"), first)
            results.write_text("{not json}\n", encoding="utf-8")
            failed = subprocess.run(
                [
                    sys.executable,
                    str(ROOT / "tools/eval.py"),
                    "--queries",
                    str(queries),
                    "--results",
                    str(results),
                ],
                check=False,
                capture_output=True,
                text=True,
            )
            self.assertEqual(failed.returncode, 2)
            self.assertIn("invalid JSON", failed.stderr)


if __name__ == "__main__":
    unittest.main()

