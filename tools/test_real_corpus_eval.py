from __future__ import annotations

import importlib.util
import hashlib
import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "lawkb_real_corpus_eval",
    Path(__file__).with_name("run_real_corpus_eval.py"),
)
assert SPEC and SPEC.loader
runner = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = runner
SPEC.loader.exec_module(runner)


class RealCorpusEvalTests(unittest.TestCase):
    def test_fixture_is_a_small_development_smoke(self) -> None:
        queries = runner.load_query_specs(
            ROOT / "tests/fixtures/china-laws-eval-v1/queries.jsonl"
        )
        manifest = json.loads(
            (ROOT / "tests/fixtures/china-laws-eval-v1/manifest.json").read_text(
                encoding="utf-8"
            )
        )
        self.assertEqual(len(queries), 12)
        self.assertTrue(all(query["split"] == "tuning" for query in queries))
        self.assertEqual(sum(1 for query in queries if query["expect_empty"]), 1)
        self.assertEqual(
            {query["corpus_revision"] for query in queries},
            {"5c7becc96df4c72597793ea5bbbdefda11626081"},
        )
        self.assertEqual(
            manifest["upstream_revision"],
            "5c7becc96df4c72597793ea5bbbdefda11626081",
        )
        self.assertFalse(manifest["data_bundled"])
        self.assertEqual(len(manifest["files"]), 4)
        manifest_paths = {item["path"] for item in manifest["files"]}
        for query in queries:
            self.assertNotIn("expected_text", query)
            self.assertNotIn("expected_excerpt", query)
            self.assertEqual(query["filters"]["jurisdiction"], "cn")
            self.assertIn("cn", query["filters"]["include_tags"])
            for ref in query["expected_refs"]:
                self.assertIn(ref["path"], manifest_paths)

    def test_frozen_acceptance_fixture_is_pinned_and_not_bundled(self) -> None:
        fixture = ROOT / "tests/fixtures/china-laws-acceptance-v1"
        queries_path = fixture / "queries.jsonl"
        queries = runner.load_query_specs(queries_path)
        manifest = runner.load_fixture_manifest(fixture / "manifest.json")
        self.assertTrue(
            runner.validate_queries_against_manifest(queries_path, queries, manifest)
        )
        self.assertEqual(len(queries), 16)
        self.assertTrue(all(query["split"] == "acceptance" for query in queries))
        self.assertEqual(sum(1 for query in queries if query["expect_empty"]), 4)
        self.assertEqual(len(manifest["files"]), 5)
        self.assertFalse(manifest["data_bundled"])
        self.assertEqual(
            manifest["query_file_sha256"],
            runner.sha256_canonical_jsonl(queries_path),
        )
        manifest_paths = {item["path"] for item in manifest["files"]}
        for query in queries:
            self.assertNotIn("expected_text", query)
            self.assertNotIn("expected_excerpt", query)
            self.assertEqual(query["filters"]["jurisdiction"], "cn")
            for ref in query["expected_refs"]:
                self.assertIn(ref["path"], manifest_paths)

    def test_large_frozen_holdout_fixture_is_pinned_and_not_bundled(self) -> None:
        fixture = ROOT / "tests/fixtures/china-laws-large-holdout-v1"
        queries_path = fixture / "queries.jsonl"
        queries = runner.load_query_specs(queries_path)
        manifest = runner.load_fixture_manifest(fixture / "manifest.json")
        self.assertTrue(
            runner.validate_queries_against_manifest(queries_path, queries, manifest)
        )
        self.assertEqual(len(queries), 35)
        self.assertEqual(sum(1 for query in queries if not query["expect_empty"]), 25)
        self.assertEqual(sum(1 for query in queries if query["expect_empty"]), 10)
        self.assertEqual(len(manifest["files"]), 10)
        self.assertFalse(manifest["data_bundled"])
        self.assertEqual(
            manifest["query_file_sha256"],
            runner.sha256_canonical_jsonl(queries_path),
        )
        manifest_paths = {item["path"] for item in manifest["files"]}
        for query in queries:
            self.assertNotIn("expected_text", query)
            self.assertNotIn("expected_excerpt", query)
            for ref in query["expected_refs"]:
                self.assertIn(ref["path"], manifest_paths)

    def test_frozen_query_tamper_and_manifest_errors_are_rejected(self) -> None:
        query_path, corpus_root, _cli, _root = self._write_frozen_fixture()
        manifest_path = query_path.with_name("manifest.json")
        manifest = runner.load_fixture_manifest(manifest_path)
        with self.assertRaisesRegex(runner.RunnerError, "checksum mismatch"):
            query_path.write_text(
                query_path.read_text(encoding="utf-8") + "\n", encoding="utf-8"
            )
            runner.validate_queries_against_manifest(
                query_path, runner.load_query_specs(query_path), manifest
            )

        manifest["data_bundled"] = True
        bad_manifest = query_path.with_name("bad-manifest.json")
        bad_manifest.write_text(json.dumps(manifest), encoding="utf-8")
        with self.assertRaisesRegex(runner.RunnerError, "data_bundled"):
            runner.load_fixture_manifest(bad_manifest)

        corpus_file = corpus_root / "markdown" / "法律" / "a.md"
        corpus_file.write_bytes(b"changed")
        manifest = runner.load_fixture_manifest(manifest_path)
        with self.assertRaisesRegex(runner.RunnerError, "size mismatch"):
            runner.validate_corpus_manifest(manifest, corpus_root)

    def test_frozen_query_checksum_accepts_git_crlf_checkout(self) -> None:
        query_path, _corpus_root, _cli, _root = self._write_frozen_fixture()
        manifest_path = query_path.with_name("manifest.json")
        manifest = runner.load_fixture_manifest(manifest_path)
        query_path.write_bytes(
            query_path.read_bytes()
            .replace(b"\r\n", b"\n")
            .replace(b"\n", b"\r\n")
        )
        self.assertTrue(
            runner.validate_queries_against_manifest(
                query_path, runner.load_query_specs(query_path), manifest
            )
        )

    def test_acceptance_requires_explicit_unlock_and_refuses_existing_artifacts(self) -> None:
        query_path, corpus_root, cli, root = self._write_frozen_fixture()
        results = root / "results.jsonl"
        base_args = [
            "--cli",
            str(cli),
            "--corpus-root",
            str(corpus_root),
            "--queries",
            str(query_path),
            "--results",
            str(results),
        ]
        with self.assertRaisesRegex(
            runner.RunnerError, "require explicit --run-frozen-acceptance"
        ):
            runner.run(runner.parse_args(base_args))

        results.write_text("existing\n", encoding="utf-8")
        with self.assertRaisesRegex(runner.RunnerError, "refusing to overwrite"):
            runner.run(runner.parse_args([*base_args, "--run-frozen-acceptance"]))
        self.assertFalse(
            results.with_name(results.name + ".acceptance.lock").exists()
        )

    def test_acceptance_lock_is_exclusive_and_corpus_paths_match_manifest(self) -> None:
        _query_path, _corpus_root, _cli, root = self._write_frozen_fixture()
        results = root / "run.jsonl"
        lock = runner.acquire_acceptance_lock(results, "hybrid_hash", "a" * 64)
        self.assertTrue(lock.is_file())
        with self.assertRaisesRegex(runner.RunnerError, "lock already exists"):
            runner.acquire_acceptance_lock(results, "hybrid_hash", "a" * 64)

        manifest = {
            "files": [{"path": "法律/a.md", "size": 1, "sha256": "b" * 64}]
        }
        with self.assertRaisesRegex(runner.RunnerError, "does not match fixture manifest"):
            runner.validate_imported_manifest_paths(
                manifest,
                {"法律/a.md": {}, "法律/extra.md": {}},
            )

    def _write_temp_query(self, value: dict) -> Path:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        path = Path(directory.name) / "queries.jsonl"
        path.write_text(
            json.dumps(value, ensure_ascii=False) + "\n", encoding="utf-8"
        )
        return path

    def _base_query(self) -> dict:
        return {
            "schema_version": 1,
            "query_id": "q1",
            "split": "tuning",
            "category": "exact",
            "query": "alpha",
            "expected_refs": [{"path": "法律/a.md", "unit_key": "第一条"}],
            "expect_empty": False,
            "filters": {
                "jurisdiction": "cn",
                "include_tags": ["cn"],
                "exclude_tags": ["us"],
            },
            "authority": "effective",
            "as_of": "2026-12-18",
            "risk_tags": [],
            "notes": "",
            "corpus_revision": "abc123",
        }

    def _write_frozen_fixture(self) -> tuple[Path, Path, Path, Path]:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        queries_dir = root / "fixture"
        queries_dir.mkdir()
        query_path = queries_dir / "queries.jsonl"
        query = self._base_query()
        query["split"] = "acceptance"
        query_path.write_text(
            json.dumps(query, ensure_ascii=False) + "\n",
            encoding="utf-8",
            newline="\n",
        )
        corpus_root = root / "corpus"
        corpus_file = corpus_root / "markdown" / "法律" / "a.md"
        corpus_file.parent.mkdir(parents=True)
        corpus_file.write_bytes(b"test legal text")
        manifest = {
            "schema_version": 1,
            "kind": "frozen-acceptance",
            "frozen_on": "2026-12-19",
            "upstream_repository": "https://example.invalid/laws",
            "upstream_revision": "abc123",
            "data_bundled": False,
            "license_note": "test",
            "query_file": "queries.jsonl",
            "query_file_sha256": runner.sha256_canonical_jsonl(query_path),
            "query_count": 1,
            "query_split": "acceptance",
            "selection_note": "test",
            "files": [
                {
                    "path": "法律/a.md",
                    "size": corpus_file.stat().st_size,
                    "sha256": hashlib.sha256(corpus_file.read_bytes()).hexdigest(),
                }
            ],
        }
        (queries_dir / "manifest.json").write_text(
            json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8"
        )
        cli = root / "lawkb-cli.exe"
        cli.write_bytes(b"not executed")
        return query_path, corpus_root, cli, root

    def test_query_validation_rejects_ambiguous_or_invalid_rows(self) -> None:
        value = self._base_query()
        value["expect_empty"] = True
        with self.assertRaisesRegex(runner.RunnerError, "empty queries"):
            runner.load_query_specs(self._write_temp_query(value))

        value = self._base_query()
        value["filters"]["exclude_tags"] = ["CN"]
        value["filters"]["include_tags"] = ["cn"]
        with self.assertRaisesRegex(runner.RunnerError, "include and exclude"):
            runner.load_query_specs(self._write_temp_query(value))

        value = self._base_query()
        value["as_of"] = "2026-02-30"
        with self.assertRaisesRegex(runner.RunnerError, "invalid as_of"):
            runner.load_query_specs(self._write_temp_query(value))

        value = self._base_query()
        value["expected_refs"] = [{"path": "../escape.md", "unit_key": "第一条"}]
        with self.assertRaisesRegex(runner.RunnerError, "relative corpus path"):
            runner.load_query_specs(self._write_temp_query(value))

    def test_article_keys_and_synthetic_ids_are_unicode_normalized(self) -> None:
        self.assertEqual(
            runner.extract_article_key(
                {"title": "第四十七条　有下列情形之一的，应当删除。", "excerpt": ""}
            ),
            "第四十七条",
        )
        self.assertEqual(
            runner.extract_article_key(
                {"title": "", "excerpt": "第４７条　个人享有权利。\n\n正文"}
            ),
            "第47条",
        )
        self.assertEqual(
            runner.extract_article_key(
                {"title": "第五章　其他规定", "excerpt": "第五章　其他规定"}
            ),
            None,
        )
        self.assertEqual(
            runner.synthetic_block_id(r"法律\示例.md", "第 四十七条"),
            "法律/示例.md::第四十七条",
        )

    def test_import_mapping_and_rank_item_match_expected_block(self) -> None:
        import_report = {
            "failed": 0,
            "files": [
                {
                    "path": "法律/示例.md",
                    "title": "示例法",
                    "status": "imported",
                    "work_id": "work-1",
                    "version_id": "version-1",
                }
            ],
        }
        path_to_document, version_to_path = runner.imported_documents(import_report)
        query = runner.load_query_specs(
            ROOT / "tests/fixtures/china-laws-eval-v1/queries.jsonl"
        )[0]
        with self.assertRaisesRegex(runner.RunnerError, "were not imported"):
            runner.validate_expected_refs([query], path_to_document)
        mapped_query = {
            **query,
            "expected_refs": [
                {"path": "法律/示例.md", "unit_key": "第四十七条"}
            ],
        }
        runner.validate_expected_refs([mapped_query], path_to_document)
        self.assertEqual(runner.resolve_expected_ids(mapped_query), [
            "法律/示例.md::第四十七条"
        ])
        item = runner.ranking_item(
            {
                "version_id": "version-1",
                "block_id": "uuid",
                "title": "第四十七条　应当删除。",
                "tags": ["cn", "national"],
            },
            path_to_document,
            version_to_path,
        )
        self.assertEqual(item["block_id"], "法律/示例.md::第四十七条")
        self.assertEqual(item["unit_key"], "第四十七条")
        self.assertEqual(item["work_id"], "work-1")

    def test_search_command_carries_pack_filters_and_authority(self) -> None:
        query = runner.load_query_specs(
            ROOT / "tests/fixtures/china-laws-eval-v1/queries.jsonl"
        )[0]
        pack = Path("D:/models/bge")
        command = runner.build_search_command(
            Path("lawkb-cli.exe"), Path("ws"), query, 5, pack
        )
        self.assertEqual(command[:4], [
            "lawkb-cli.exe",
            "--workspace",
            "ws",
            "--embedding-pack",
        ])
        self.assertIn(str(pack), command)
        self.assertLess(command.index("--embedding-pack"), command.index("search"))
        self.assertEqual(command[command.index("--jurisdiction") + 1], "cn")
        self.assertEqual(command[command.index("--authority") + 1], "effective")
        self.assertEqual(command[command.index("--as-of") + 1], "2026-12-18")
        self.assertEqual(command.count("--tag"), 1)
        self.assertEqual(command.count("--exclude-tag"), 5)
        self.assertEqual(command[-1], "--json")

    def test_search_command_carries_explicit_evidence_policy(self) -> None:
        query = runner.load_query_specs(
            ROOT / "tests/fixtures/china-laws-eval-v1/queries.jsonl"
        )[0]
        policy = Path("config/evidence-policy.json")
        command = runner.build_search_command(
            Path("lawkb-cli"),
            Path("ws"),
            query,
            5,
            None,
            policy,
        )
        self.assertEqual(
            command[command.index("--evidence-policy") + 1], str(policy)
        )
        self.assertLess(
            command.index("--evidence-policy"), command.index("search")
        )

    def test_summary_contains_reproducible_metrics_and_limit_notice(self) -> None:
        evaluated = {
            "k_values": [1, 3, 5],
            "systems": {
                "hybrid_bge": {
                    "overall": {
                        "query_count": 12,
                        "mrr": 0.75,
                        "answerable_sufficient_success": 0.9,
                        "filter_violations_top_max_k": 0,
                        "at_k": {
                            "1": {
                                "hit_rate": 0.6,
                                "recall": 0.6,
                                "ndcg": 0.6,
                                "empty_success": 0.0,
                                "strict_empty_rank_success": 0.0,
                                "refusal_success": 1.0,
                            },
                            "3": {
                                "hit_rate": 0.8,
                                "recall": 0.8,
                                "ndcg": 0.8,
                                "empty_success": 0.0,
                                "strict_empty_rank_success": 0.0,
                                "refusal_success": 1.0,
                            },
                            "5": {
                                "hit_rate": 0.9,
                                "recall": 0.9,
                                "ndcg": 0.9,
                                "empty_success": 0.0,
                                "strict_empty_rank_success": 0.0,
                                "refusal_success": 1.0,
                            },
                        },
                        "latency_ms": {"p50": 12.5, "p95": 20.0},
                    },
                    "by_category": {
                        "colloquial": {
                            "query_count": 6,
                            "mrr": 0.7,
                            "answerable_sufficient_success": 0.8,
                            "at_k": {
                                "1": {
                                    "hit_rate": 0.5,
                                    "recall": 0.5,
                                    "ndcg": 0.5,
                                    "empty_success": 0.0,
                                    "strict_empty_rank_success": 0.0,
                                    "refusal_success": 0.0,
                                },
                                "3": {
                                    "hit_rate": 0.8,
                                    "recall": 0.8,
                                    "ndcg": 0.8,
                                    "empty_success": 0.0,
                                    "strict_empty_rank_success": 0.0,
                                    "refusal_success": 0.0,
                                },
                                "5": {
                                    "hit_rate": 0.9,
                                    "recall": 0.9,
                                    "ndcg": 0.9,
                                    "empty_success": 0.0,
                                    "strict_empty_rank_success": 0.0,
                                    "refusal_success": 0.0,
                                },
                            },
                        }
                    },
                }
            },
        }
        metadata = {
            "generated_date": "2026-12-19",
            "corpus_revisions": ["abc123"],
            "query_file": "queries.jsonl",
            "document_count": 4,
            "blocks_created": 1800,
            "index_generation_id": "gen-1",
            "embedding_fingerprint": "embed-fp",
            "tokenizer_fingerprint": "tok-fp",
            "embedding_pack_enabled": True,
            "limit": 5,
            "as_of": "2026-12-18",
            "authority_policies": ["effective"],
            "filter_summary": '{"jurisdiction":"cn"}',
        }
        summary = runner.build_summary(evaluated, metadata, "hybrid_bge")
        self.assertIn("Real-Corpus Development Smoke", summary)
        self.assertIn("0.750000", summary)
        self.assertIn("gen-1", summary)
        self.assertIn("not a frozen acceptance set", summary)
        self.assertIn("small 4-document sample", summary)
        self.assertIn("not desktop steady-state P95", summary)
        self.assertEqual(
            summary,
            runner.build_summary(evaluated, metadata, "hybrid_bge"),
        )

    def test_summary_labels_frozen_acceptance_separately(self) -> None:
        at_k = {
            str(k): {
                "hit_rate": 0.5,
                "recall": 0.5,
                "ndcg": 0.5,
                "empty_success": 0.0,
                "strict_empty_rank_success": 0.0,
                "refusal_success": 1.0,
            }
            for k in (1, 3, 5)
        }
        evaluated = {
            "k_values": [1, 3, 5],
            "systems": {
                "hybrid_bge": {
                    "overall": {
                        "query_count": 16,
                        "mrr": 0.5,
                        "answerable_sufficient_success": 0.75,
                        "filter_violations_top_max_k": 0,
                        "at_k": at_k,
                        "latency_ms": {"p50": 12.5, "p95": 20.0},
                    },
                    "by_category": {},
                }
            },
        }
        metadata = {
            "fixture_kind": "frozen-acceptance",
            "generated_date": "2026-12-19",
            "corpus_revisions": ["abc123"],
            "query_file": "queries.jsonl",
            "query_file_sha256": "a" * 64,
            "document_count": 5,
            "blocks_created": 500,
            "index_generation_id": "gen-1",
            "embedding_fingerprint": "embed-fp",
            "tokenizer_fingerprint": "tok-fp",
            "embedding_pack_enabled": True,
            "limit": 5,
            "as_of": "2026-12-18",
            "authority_policies": ["effective"],
            "filter_summary": '{"jurisdiction":"cn"}',
        }
        summary = runner.build_summary(evaluated, metadata, "hybrid_bge")
        self.assertIn("Frozen Acceptance Evaluation", summary)
        self.assertIn("16 frozen-acceptance rows", summary)
        self.assertIn("Query file SHA-256", summary)
        self.assertIn("frozen before any acceptance", summary)
        self.assertNotIn("development-smoke tuning rows", summary)


if __name__ == "__main__":
    unittest.main()
