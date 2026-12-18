#!/usr/bin/env python3
"""Deterministic offline evaluator for retrieval ranking JSONL files."""

from __future__ import annotations

import argparse
import json
import math
import sys
from collections import defaultdict
from pathlib import Path
from typing import Any

SCHEMA_VERSION = 1
VALID_SPLITS = {"tuning", "acceptance"}


class EvalError(ValueError):
    """Input data does not satisfy the evaluation contract."""


def _require_string(record: dict[str, Any], key: str, label: str) -> str:
    value = record.get(key)
    if not isinstance(value, str) or not value.strip():
        raise EvalError(f"{label}: {key!r} must be a non-empty string")
    return value


def _require_string_list(record: dict[str, Any], key: str, label: str) -> list[str]:
    value = record.get(key)
    if not isinstance(value, list) or any(
        not isinstance(item, str) or not item for item in value
    ):
        raise EvalError(f"{label}: {key!r} must be an array of non-empty strings")
    if len(set(value)) != len(value):
        raise EvalError(f"{label}: {key!r} contains duplicates")
    return value


def _require_bool(record: dict[str, Any], key: str, label: str) -> bool:
    value = record.get(key)
    if not isinstance(value, bool):
        raise EvalError(f"{label}: {key!r} must be a boolean")
    return value


def _read_jsonl(path: Path) -> list[dict[str, Any]]:
    records: list[dict[str, Any]] = []
    try:
        lines = path.read_text(encoding="utf-8-sig").splitlines()
    except OSError as error:
        raise EvalError(f"cannot read {path}: {error}") from error
    for line_number, raw in enumerate(lines, start=1):
        if not raw.strip():
            continue
        try:
            record = json.loads(raw)
        except json.JSONDecodeError as error:
            raise EvalError(f"{path}:{line_number}: invalid JSON: {error}") from error
        if not isinstance(record, dict):
            raise EvalError(f"{path}:{line_number}: each line must be a JSON object")
        if record.get("schema_version") != SCHEMA_VERSION:
            raise EvalError(
                f"{path}:{line_number}: schema_version must be {SCHEMA_VERSION}"
            )
        records.append(record)
    return records


def load_queries(path: Path) -> list[dict[str, Any]]:
    queries = _read_jsonl(path)
    seen: set[str] = set()
    normalized: list[dict[str, Any]] = []
    for index, record in enumerate(queries, start=1):
        label = f"{path} query #{index}"
        query_id = _require_string(record, "query_id", label)
        if query_id in seen:
            raise EvalError(f"{path}: duplicate query_id {query_id!r}")
        seen.add(query_id)
        split = _require_string(record, "split", label)
        if split not in VALID_SPLITS:
            raise EvalError(f"{label}: split must be one of {sorted(VALID_SPLITS)}")
        expected_ids = _require_string_list(record, "expected_ids", label)
        forbidden_tags = _require_string_list(record, "forbidden_tags", label)
        expect_empty = _require_bool(record, "expect_empty", label)
        if expect_empty and expected_ids:
            raise EvalError(f"{label}: empty queries cannot have expected_ids")
        if not expect_empty and not expected_ids:
            raise EvalError(f"{label}: answerable queries need expected_ids")
        normalized.append(
            {
                "query_id": query_id,
                "split": split,
                "category": _require_string(record, "category", label),
                "query": _require_string(record, "query", label),
                "expected_ids": expected_ids,
                "forbidden_tags": forbidden_tags,
                "expect_empty": expect_empty,
                "risk_tags": _require_string_list(record, "risk_tags", label),
                "notes": str(record.get("notes", "")),
            }
        )
    if not normalized:
        raise EvalError(f"{path}: no queries")
    return normalized


def load_results(
    path: Path, known_query_ids: set[str]
) -> dict[str, dict[str, Any]]:
    records = _read_jsonl(path)
    results: dict[str, dict[str, Any]] = {}
    for index, record in enumerate(records, start=1):
        label = f"{path} result #{index}"
        query_id = _require_string(record, "query_id", label)
        if query_id not in known_query_ids:
            raise EvalError(f"{label}: unknown query_id {query_id!r}")
        if query_id in results:
            raise EvalError(f"{label}: duplicate result for {query_id!r}")
        systems = record.get("systems")
        if not isinstance(systems, dict) or not systems:
            raise EvalError(f"{label}: systems must be a non-empty object")
        normalized_systems: dict[str, dict[str, Any]] = {}
        for system_name, payload in systems.items():
            if not isinstance(system_name, str) or not system_name:
                raise EvalError(f"{label}: system names must be non-empty strings")
            system_label = f"{label} system {system_name!r}"
            if not isinstance(payload, dict):
                raise EvalError(f"{system_label}: payload must be an object")
            ranked = payload.get("ranked")
            if not isinstance(ranked, list):
                raise EvalError(f"{system_label}: ranked must be an array")
            normalized_ranked: list[dict[str, Any]] = []
            for rank, item in enumerate(ranked, start=1):
                item_label = f"{system_label} rank {rank}"
                if not isinstance(item, dict):
                    raise EvalError(f"{item_label}: ranked item must be an object")
                ids: dict[str, str] = {}
                for id_key in ("work_id", "version_id", "block_id"):
                    if id_key in item:
                        ids[id_key] = _require_string(item, id_key, item_label)
                tags = item.get("tags", [])
                if not isinstance(tags, list) or any(
                    not isinstance(tag, str) or not tag for tag in tags
                ):
                    raise EvalError(
                        f"{item_label}: tags must be an array of non-empty strings"
                    )
                dense_rank = item.get("dense_rank")
                if dense_rank is not None and (
                    isinstance(dense_rank, bool)
                    or not isinstance(dense_rank, int)
                    or dense_rank <= 0
                ):
                    raise EvalError(
                        f"{item_label}: dense_rank must be a positive integer"
                    )
                lexical_rank = item.get("lexical_rank")
                if lexical_rank is not None and (
                    isinstance(lexical_rank, bool)
                    or not isinstance(lexical_rank, int)
                    or lexical_rank <= 0
                ):
                    raise EvalError(
                        f"{item_label}: lexical_rank must be a positive integer"
                    )
                dense_similarity = item.get("dense_similarity")
                if dense_similarity is not None and (
                    isinstance(dense_similarity, bool)
                    or not isinstance(dense_similarity, (int, float))
                    or not math.isfinite(dense_similarity)
                ):
                    raise EvalError(
                        f"{item_label}: dense_similarity must be a finite number"
                    )
                fused_score = item.get("fused_score")
                if fused_score is not None and (
                    isinstance(fused_score, bool)
                    or not isinstance(fused_score, (int, float))
                    or not math.isfinite(fused_score)
                ):
                    raise EvalError(
                        f"{item_label}: fused_score must be a finite number"
                    )
                normalized_ranked.append(
                    {
                        "ids": set(ids.values()),
                        "tags": set(tags),
                        "exact_match": bool(item.get("exact_match", False)),
                        "lexical_rank": lexical_rank,
                        "dense_rank": dense_rank,
                        "dense_similarity": (
                            float(dense_similarity)
                            if dense_similarity is not None
                            else None
                        ),
                        "fused_score": (
                            float(fused_score) if fused_score is not None else None
                        ),
                    }
                )
            latency = payload.get("latency_ms")
            if latency is not None and (
                isinstance(latency, bool)
                or not isinstance(latency, (int, float))
                or not math.isfinite(latency)
                or latency < 0
            ):
                raise EvalError(
                    f"{system_label}: latency_ms must be a non-negative finite number"
                )
            evidence_status = payload.get("evidence_status")
            if evidence_status is not None and evidence_status not in {
                "sufficient",
                "insufficient",
            }:
                raise EvalError(
                    f"{system_label}: evidence_status must be sufficient or insufficient"
                )
            notices = payload.get("notices", [])
            if not isinstance(notices, list) or any(
                not isinstance(notice, str) for notice in notices
            ):
                raise EvalError(f"{system_label}: notices must be an array of strings")
            normalized_systems[system_name] = {
                "ranked": normalized_ranked,
                "latency_ms": float(latency) if latency is not None else None,
                "evidence_status": evidence_status,
                "notices": notices,
            }
        results[query_id] = {
            "systems": normalized_systems,
            "fingerprint": canonical_fingerprint(record.get("fingerprint")),
        }
    return results


def canonical_fingerprint(value: Any) -> str | None:
    if value is None:
        return None
    if isinstance(value, str):
        return value
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def _round(value: float) -> float:
    return round(value, 6)


def _mean(total: float, count: int) -> float:
    return _round(total / count) if count else 0.0


def _ndcg(ranked: list[dict[str, Any]], expected: set[str], k: int) -> float:
    ideal_count = min(len(expected), k)
    if ideal_count == 0:
        return 0.0
    dcg = 0.0
    for position, item in enumerate(ranked[:k], start=1):
        if item["ids"] & expected:
            dcg += 1.0 / math.log2(position + 1)
    ideal = sum(1.0 / math.log2(position + 1) for position in range(1, ideal_count + 1))
    return dcg / ideal


def _percentile(values: list[float], percentile: float) -> float | None:
    if not values:
        return None
    ordered = sorted(values)
    index = max(0, math.ceil(percentile * len(ordered)) - 1)
    return _round(ordered[index])


def _evaluate_group(
    selected_queries: list[dict[str, Any]],
    results: dict[str, dict[str, Any]],
    system: str,
    k_values: list[int],
) -> dict[str, Any]:
    answerable = [query for query in selected_queries if not query["expect_empty"]]
    empty_queries = [query for query in selected_queries if query["expect_empty"]]
    max_k = max(k_values)
    per_k: dict[str, dict[str, float]] = {
        str(k): {"recall": 0.0, "hit_rate": 0.0, "ndcg": 0.0, "empty_success": 0.0}
        for k in k_values
    }
    recall_sums = {k: 0.0 for k in k_values}
    hit_sums = {k: 0.0 for k in k_values}
    ndcg_sums = {k: 0.0 for k in k_values}
    empty_success = {k: 0.0 for k in k_values}
    refusal_success = 0.0
    answerable_sufficient = 0.0
    reciprocal_rank_sum = 0.0
    filter_violations = 0
    missing_results = 0

    for query in selected_queries:
        record = results.get(query["query_id"])
        system_payload = record["systems"].get(system) if record else None
        if system_payload is None:
            missing_results += 1
            ranked: list[dict[str, Any]] = []
            evidence_status = None
        else:
            ranked = system_payload["ranked"]
            evidence_status = system_payload.get("evidence_status")
        expected = set(query["expected_ids"])
        forbidden = set(query["forbidden_tags"])
        top_max = ranked[:max_k]
        filter_violations += sum(
            1 for item in top_max if item["tags"] & forbidden
        )

        if query["expect_empty"]:
            if evidence_status == "insufficient":
                refusal_success += 1.0
            for k in k_values:
                if not ranked[:k]:
                    empty_success[k] += 1.0
            continue

        if evidence_status == "sufficient":
            answerable_sufficient += 1.0

        for k in k_values:
            relevant = sum(1 for item in ranked[:k] if item["ids"] & expected)
            recall_sums[k] += relevant / len(expected)
            hit_sums[k] += 1.0 if relevant else 0.0
            ndcg_sums[k] += _ndcg(ranked, expected, k)
        first_relevant = next(
            (
                rank
                for rank, item in enumerate(ranked, start=1)
                if item["ids"] & expected
            ),
            None,
        )
        if first_relevant is not None:
            reciprocal_rank_sum += 1.0 / first_relevant

    for k in k_values:
        per_k[str(k)] = {
            "recall": _mean(recall_sums[k], len(answerable)),
            "hit_rate": _mean(hit_sums[k], len(answerable)),
            "ndcg": _mean(ndcg_sums[k], len(answerable)),
            "empty_success": _mean(empty_success[k], len(empty_queries)),
            "strict_empty_rank_success": _mean(empty_success[k], len(empty_queries)),
            "refusal_success": _mean(refusal_success, len(empty_queries)),
        }
    latencies = [
        results[query["query_id"]]["systems"][system]["latency_ms"]
        for query in selected_queries
        if query["query_id"] in results
        and system in results[query["query_id"]]["systems"]
        and results[query["query_id"]]["systems"][system]["latency_ms"] is not None
    ]
    return {
        "query_count": len(selected_queries),
        "answerable_query_count": len(answerable),
        "empty_query_count": len(empty_queries),
        "missing_results": missing_results,
        "mrr": _mean(reciprocal_rank_sum, len(answerable)),
        "answerable_sufficient_success": _mean(
            answerable_sufficient, len(answerable)
        ),
        "empty_refusal_success": _mean(refusal_success, len(empty_queries)),
        "filter_violations_top_max_k": filter_violations,
        "at_k": per_k,
        "latency_ms": {
            "samples": len(latencies),
            "p50": _percentile(latencies, 0.50),
            "p95": _percentile(latencies, 0.95),
        },
    }


def evaluate(
    queries: list[dict[str, Any]],
    results: dict[str, dict[str, Any]],
    k_values: list[int],
    split: str = "all",
    systems: list[str] | None = None,
) -> dict[str, Any]:
    if not k_values or any(isinstance(k, bool) or not isinstance(k, int) or k <= 0 for k in k_values):
        raise EvalError("k values must be positive integers")
    ordered_k = sorted(set(k_values))
    if split not in {"all", "tuning", "acceptance"}:
        raise EvalError("split must be all, tuning, or acceptance")
    selected = [query for query in queries if split == "all" or query["split"] == split]
    if not selected:
        raise EvalError(f"no queries selected for split {split!r}")

    discovered = sorted(
        {system for query in selected for system in results.get(query["query_id"], {}).get("systems", {})}
    )
    selected_systems = sorted(set(systems)) if systems else discovered
    if not selected_systems:
        raise EvalError("no systems are available in the selected results")
    missing_requested = sorted(set(selected_systems) - set(discovered))
    if missing_requested:
        raise EvalError(f"requested systems are absent from results: {missing_requested}")

    system_reports: dict[str, Any] = {}
    for system in selected_systems:
        by_split = {
            name: _evaluate_group(
                [query for query in selected if query["split"] == name],
                results,
                system,
                ordered_k,
            )
            for name in sorted({query["split"] for query in selected})
        }
        by_category = {
            name: _evaluate_group(
                [query for query in selected if query["category"] == name],
                results,
                system,
                ordered_k,
            )
            for name in sorted({query["category"] for query in selected})
        }
        system_reports[system] = {
            "overall": _evaluate_group(selected, results, system, ordered_k),
            "by_split": by_split,
            "by_category": by_category,
        }

    fingerprints = sorted(
        {
            result["fingerprint"]
            for result in results.values()
            if result["fingerprint"] is not None
        }
    )
    return {
        "schema_version": SCHEMA_VERSION,
        "k_values": ordered_k,
        "split": split,
        "query_counts": {
            "selected": len(selected),
            "by_split": {
                name: sum(1 for query in selected if query["split"] == name)
                for name in sorted({query["split"] for query in selected})
            },
            "by_category": {
                name: sum(1 for query in selected if query["category"] == name)
                for name in sorted({query["category"] for query in selected})
            },
        },
        "systems": system_reports,
        "fingerprints": fingerprints,
    }


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Evaluate JSONL legal retrieval rankings with deterministic metrics."
    )
    parser.add_argument("--queries", type=Path, required=True)
    parser.add_argument("--results", type=Path, required=True)
    parser.add_argument(
        "--split", choices=("all", "tuning", "acceptance"), default="all"
    )
    parser.add_argument("--system", action="append", dest="systems")
    parser.add_argument("--k", type=int, nargs="+", default=[1, 3, 5])
    parser.add_argument("--output", type=Path)
    return parser.parse_args(argv)


def run(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    try:
        queries = load_queries(args.queries)
        results = load_results(
            args.results, {query["query_id"] for query in queries}
        )
        report = evaluate(
            queries, results, args.k, split=args.split, systems=args.systems
        )
    except EvalError as error:
        print(f"evaluation error: {error}", file=sys.stderr)
        return 2
    rendered = json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(rendered, encoding="utf-8", newline="\n")
    else:
        sys.stdout.write(rendered)
    return 0


if __name__ == "__main__":
    raise SystemExit(run())

