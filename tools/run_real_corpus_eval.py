#!/usr/bin/env python3
"""Run a development smoke evaluation against a local china-laws checkout.

The runner imports only user-provided Markdown files into a temporary
workspace, sends explicit filtered queries through the real CLI/worker/LanceDB
path, and delegates metric calculation to tools/eval.py. Legal-text data is
never copied into this repository.
"""

from __future__ import annotations

import argparse
import datetime as dt
import importlib.util
import json
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys
import tempfile
import time
import unicodedata
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_QUERIES = ROOT / "tests/fixtures/china-laws-eval-v1/queries.jsonl"
VALID_SPLITS = {"tuning", "acceptance"}
VALID_AUTHORITY = {"effective", "all"}
ARTICLE_HEADING = re.compile(
    r"^第(?:[0-9]+|[零〇○一二两三四五六七八九十百千万]+)条"
    r"(?:之(?:[0-9]+|[零〇○一二两三四五六七八九十]+))?"
)


class RunnerError(ValueError):
    """Input or runtime error that should be shown without a traceback."""


def load_eval_module() -> Any:
    path = Path(__file__).with_name("eval.py")
    spec = importlib.util.spec_from_file_location("lawkb_eval", path)
    if not spec or not spec.loader:
        raise RunnerError(f"could not load evaluator from {path}")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def compact(value: str) -> str:
    return "".join(unicodedata.normalize("NFKC", value).split())


def normalize_relative_path(value: str) -> str:
    normalized = value.replace("\\", "/")
    while normalized.startswith("./"):
        normalized = normalized[2:]
    if (
        not normalized
        or normalized.startswith("/")
        or ".." in PurePosixPath(normalized).parts
    ):
        raise RunnerError(f"expected a relative corpus path, got {value!r}")
    return normalized


def normalize_unit_key(value: str) -> str:
    normalized = compact(value)
    if not normalized:
        raise RunnerError("unit_key must not be empty")
    return normalized


def synthetic_block_id(path: str, unit_key: str) -> str:
    return f"{normalize_relative_path(path)}::{normalize_unit_key(unit_key)}"


def extract_article_key(hit: dict[str, Any]) -> str | None:
    candidates = []
    title = hit.get("title")
    if isinstance(title, str):
        candidates.append(title)
    excerpt = hit.get("excerpt")
    if isinstance(excerpt, str) and excerpt:
        candidates.append(excerpt.splitlines()[0])
    for candidate in candidates:
        normalized = compact(candidate)
        match = ARTICLE_HEADING.match(normalized)
        if match:
            return match.group(0)
    return None


def _read_jsonl(path: Path) -> list[dict[str, Any]]:
    try:
        lines = path.read_text(encoding="utf-8-sig").splitlines()
    except OSError as error:
        raise RunnerError(f"cannot read {path}: {error}") from error
    records: list[dict[str, Any]] = []
    for line_number, raw in enumerate(lines, start=1):
        if not raw.strip():
            continue
        try:
            record = json.loads(raw)
        except json.JSONDecodeError as error:
            raise RunnerError(f"{path}:{line_number}: invalid JSON: {error}") from error
        if not isinstance(record, dict):
            raise RunnerError(f"{path}:{line_number}: each line must be a JSON object")
        records.append(record)
    return records


def _required_string(record: dict[str, Any], key: str, label: str) -> str:
    value = record.get(key)
    if not isinstance(value, str) or not value.strip():
        raise RunnerError(f"{label}: {key!r} must be a non-empty string")
    return value.strip()


def _string_list(record: dict[str, Any], key: str, label: str) -> list[str]:
    value = record.get(key, [])
    if not isinstance(value, list) or any(
        not isinstance(item, str) or not item.strip() for item in value
    ):
        raise RunnerError(f"{label}: {key!r} must be an array of non-empty strings")
    if len(set(value)) != len(value):
        raise RunnerError(f"{label}: {key!r} contains duplicates")
    return list(value)


def _normalize_filters(value: Any, label: str) -> dict[str, Any]:
    if not isinstance(value, dict):
        raise RunnerError(f"{label}: filters must be an object")
    jurisdiction = value.get("jurisdiction")
    if jurisdiction is not None and (
        not isinstance(jurisdiction, str) or not jurisdiction.strip()
    ):
        raise RunnerError(f"{label}: filters.jurisdiction must be a non-empty string")
    source_id = value.get("source_id")
    if source_id is not None and (
        not isinstance(source_id, str) or not source_id.strip()
    ):
        raise RunnerError(f"{label}: filters.source_id must be a non-empty string")
    include_tags = [
        tag.strip().lower()
        for tag in _string_list(value, "include_tags", f"{label} filters")
    ]
    exclude_tags = [
        tag.strip().lower()
        for tag in _string_list(value, "exclude_tags", f"{label} filters")
    ]
    for name, tags in (("include_tags", include_tags), ("exclude_tags", exclude_tags)):
        if len(set(tags)) != len(tags):
            raise RunnerError(
                f"{label}: filters.{name} contains duplicate normalized tags"
            )
    overlap = sorted(set(include_tags) & set(exclude_tags))
    if overlap:
        raise RunnerError(f"{label}: filters both include and exclude tags {overlap}")
    return {
        "jurisdiction": (
            jurisdiction.strip().lower() if isinstance(jurisdiction, str) else None
        ),
        "source_id": source_id.strip() if isinstance(source_id, str) else None,
        "include_tags": include_tags,
        "exclude_tags": exclude_tags,
    }


def load_query_specs(path: Path) -> list[dict[str, Any]]:
    raw_records = _read_jsonl(path)
    if not raw_records:
        raise RunnerError(f"{path}: no queries")
    seen: set[str] = set()
    specs: list[dict[str, Any]] = []
    for index, record in enumerate(raw_records, start=1):
        label = f"{path} query #{index}"
        if record.get("schema_version") != 1:
            raise RunnerError(f"{label}: schema_version must be 1")
        query_id = _required_string(record, "query_id", label)
        if query_id in seen:
            raise RunnerError(f"{path}: duplicate query_id {query_id!r}")
        seen.add(query_id)
        split = _required_string(record, "split", label)
        if split not in VALID_SPLITS:
            raise RunnerError(f"{label}: split must be one of {sorted(VALID_SPLITS)}")
        category = _required_string(record, "category", label)
        query = _required_string(record, "query", label)
        corpus_revision = _required_string(record, "corpus_revision", label)
        expect_empty = record.get("expect_empty")
        if not isinstance(expect_empty, bool):
            raise RunnerError(f"{label}: expect_empty must be a boolean")
        raw_refs = record.get("expected_refs")
        if not isinstance(raw_refs, list):
            raise RunnerError(f"{label}: expected_refs must be an array")
        expected_refs: list[dict[str, str]] = []
        ref_pairs: set[tuple[str, str]] = set()
        for ref_index, ref in enumerate(raw_refs, start=1):
            ref_label = f"{label} expected ref #{ref_index}"
            if not isinstance(ref, dict):
                raise RunnerError(f"{ref_label}: expected an object")
            ref_path = normalize_relative_path(
                _required_string(ref, "path", ref_label)
            )
            unit_key = normalize_unit_key(_required_string(ref, "unit_key", ref_label))
            pair = (ref_path, unit_key)
            if pair in ref_pairs:
                raise RunnerError(f"{label}: duplicate expected ref {pair}")
            ref_pairs.add(pair)
            expected_refs.append({"path": ref_path, "unit_key": unit_key})
        if expect_empty and expected_refs:
            raise RunnerError(f"{label}: empty queries cannot have expected_refs")
        if not expect_empty and not expected_refs:
            raise RunnerError(f"{label}: answerable queries need expected_refs")
        filters = _normalize_filters(record.get("filters", {}), label)
        authority = str(record.get("authority", "effective")).strip()
        if authority not in VALID_AUTHORITY:
            raise RunnerError(
                f"{label}: authority must be one of {sorted(VALID_AUTHORITY)}"
            )
        as_of = record.get("as_of")
        if as_of is not None:
            if not isinstance(as_of, str):
                raise RunnerError(f"{label}: as_of must be YYYY-MM-DD")
            try:
                dt.date.fromisoformat(as_of)
            except ValueError as error:
                raise RunnerError(f"{label}: invalid as_of {as_of!r}") from error
        risk_tags = _string_list(record, "risk_tags", label)
        notes = record.get("notes", "")
        if not isinstance(notes, str):
            raise RunnerError(f"{label}: notes must be a string")
        specs.append(
            {
                "query_id": query_id,
                "split": split,
                "category": category,
                "query": query,
                "expected_refs": expected_refs,
                "expect_empty": expect_empty,
                "filters": filters,
                "authority": authority,
                "as_of": as_of,
                "risk_tags": risk_tags,
                "notes": notes,
                "corpus_revision": corpus_revision,
            }
        )
    return specs


def imported_documents(
    import_report: dict[str, Any],
) -> tuple[dict[str, dict[str, Any]], dict[str, str]]:
    if import_report.get("failed") != 0:
        raise RunnerError(
            f"corpus import reported {import_report.get('failed')} failed files"
        )
    files = import_report.get("files")
    if not isinstance(files, list):
        raise RunnerError("import report has no files array")
    path_to_document: dict[str, dict[str, Any]] = {}
    version_to_path: dict[str, str] = {}
    for item in files:
        if not isinstance(item, dict) or item.get("status") not in {
            "imported",
            "duplicate",
        }:
            continue
        path = normalize_relative_path(_required_string(item, "path", "import report"))
        version_id = _required_string(item, "version_id", f"import report {path}")
        work_id = _required_string(item, "work_id", f"import report {path}")
        title = _required_string(item, "title", f"import report {path}")
        if path in path_to_document:
            raise RunnerError(f"import report contains duplicate path {path!r}")
        path_to_document[path] = {
            "path": path,
            "version_id": version_id,
            "work_id": work_id,
            "title": title,
        }
        version_to_path[version_id] = path
    if not path_to_document:
        raise RunnerError("corpus import produced no readable documents")
    return path_to_document, version_to_path


def validate_expected_refs(
    specs: list[dict[str, Any]], path_to_document: dict[str, dict[str, Any]]
) -> None:
    missing: set[str] = set()
    for spec in specs:
        for ref in spec["expected_refs"]:
            if ref["path"] not in path_to_document:
                missing.add(ref["path"])
    if missing:
        raise RunnerError(
            "expected corpus paths were not imported: " + ", ".join(sorted(missing))
        )


def build_search_command(
    cli: Path,
    workspace: Path,
    spec: dict[str, Any],
    limit: int,
    embedding_pack: Path | None,
) -> list[str]:
    command = [str(cli), "--workspace", str(workspace)]
    if embedding_pack:
        command.extend(["--embedding-pack", str(embedding_pack)])
    command.extend(
        [
            "search",
            spec["query"],
            "--limit",
            str(limit),
            "--authority",
            spec["authority"],
            "--as-of",
            spec["as_of"],
        ]
    )
    filters = spec["filters"]
    if filters["jurisdiction"]:
        command.extend(["--jurisdiction", filters["jurisdiction"]])
    if filters["source_id"]:
        command.extend(["--source-id", filters["source_id"]])
    for tag in filters["include_tags"]:
        command.extend(["--tag", tag])
    for tag in filters["exclude_tags"]:
        command.extend(["--exclude-tag", tag])
    command.append("--json")
    return command


def run_command(
    command: list[str],
    env: dict[str, str],
    cwd: Path,
    timeout: int,
) -> str:
    try:
        completed = subprocess.run(
            command,
            cwd=cwd,
            env=env,
            check=False,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
        )
    except subprocess.TimeoutExpired as error:
        raise RunnerError(
            f"command timed out after {timeout}s: {' '.join(command)}"
        ) from error
    if completed.returncode != 0:
        raise RunnerError(
            f"command failed ({completed.returncode}): {' '.join(command)}\n"
            f"{completed.stderr.strip()}"
        )
    return completed.stdout


def resolve_expected_ids(spec: dict[str, Any]) -> list[str]:
    return [
        synthetic_block_id(ref["path"], ref["unit_key"])
        for ref in spec["expected_refs"]
    ]


def ranking_item(
    hit: dict[str, Any],
    path_to_document: dict[str, dict[str, Any]],
    version_to_path: dict[str, str],
) -> dict[str, Any]:
    version_id = hit.get("version_id")
    path = (
        version_to_path.get(version_id, f"unknown:{version_id}")
        if isinstance(version_id, str)
        else "unknown"
    )
    article_key = extract_article_key(hit)
    block_id = (
        synthetic_block_id(path, article_key)
        if article_key and path in path_to_document
        else f"{path}::block:{hit.get('block_id', 'missing')}"
    )
    document = path_to_document.get(path, {})
    tags = hit.get("tags", [])
    return {
        "work_id": document.get("work_id", f"unknown-work:{version_id}"),
        "version_id": version_id if isinstance(version_id, str) else "unknown",
        "block_id": block_id,
        "document_path": path,
        "unit_key": article_key,
        "tags": tags if isinstance(tags, list) else [],
        "exact_match": bool(hit.get("exact_match", False)),
        "lexical_rank": hit.get("lexical_rank"),
        "dense_rank": hit.get("dense_rank"),
        "dense_similarity": hit.get("dense_similarity"),
        "fused_score": hit.get("fused_score"),
    }


def _fmt(value: Any, digits: int = 6) -> str:
    if value is None:
        return "n/a"
    if isinstance(value, float):
        return f"{value:.{digits}f}"
    return str(value)


def build_summary(
    evaluated: dict[str, Any], metadata: dict[str, Any], system_name: str
) -> str:
    system = evaluated["systems"][system_name]
    overall = system["overall"]
    max_k = str(max(evaluated["k_values"]))
    at_k = overall["at_k"]
    revisions = ", ".join(f"`{value}`" for value in metadata["corpus_revisions"])
    lines = [
        "# `china-laws` Real-Corpus Development Smoke",
        "",
        f"Date: {metadata['generated_date']}  ",
        f"System: `{system_name}`  ",
        f"Corpus upstream revision(s): {revisions}  ",
        f"Queries: `{metadata['query_file']}` ({overall['query_count']} development-smoke rows)",
        "",
        "## Index and configuration",
        "",
        f"- Imported documents: {metadata['document_count']}",
        f"- Imported blocks: {metadata['blocks_created']}",
        f"- Active generation: `{metadata['index_generation_id']}`",
        f"- Embedding fingerprint: `{metadata['embedding_fingerprint']}`",
        f"- Tokenizer fingerprint: `{metadata['tokenizer_fingerprint']}`",
        f"- Local embedding pack enabled: {str(metadata['embedding_pack_enabled']).lower()}",
        f"- Query limit: {metadata['limit']}; as-of: `{metadata['as_of']}`",
        f"- Authority policy: {', '.join(metadata['authority_policies'])}",
        f"- Hard filters: {metadata['filter_summary']}",
        "",
        "## Overall",
        "",
        "| Metric | Value |",
        "|---|---:|",
        f"| MRR | {_fmt(overall['mrr'])} |",
    ]
    for k in evaluated["k_values"]:
        lines.append(
            f"| Hit@{k} | {_fmt(at_k[str(k)]['hit_rate'])} |"
        )
    for k in evaluated["k_values"]:
        lines.append(
            f"| Recall@{k} | {_fmt(at_k[str(k)]['recall'])} |"
        )
    lines.extend(
        [
            f"| nDCG@{max(evaluated['k_values'])} | {_fmt(at_k[str(max(evaluated['k_values']))]['ndcg'])} |",
            f"| Filter violations in top {max_k} | {overall['filter_violations_top_max_k']} |",
            f"| Answerable queries marked sufficient | {_fmt(overall['answerable_sufficient_success'])} |",
            f"| Strict empty-rank success@{max_k} | {_fmt(at_k[max_k]['strict_empty_rank_success'])} |",
            f"| Safe refusal success@{max_k} | {_fmt(at_k[max_k]['refusal_success'])} |",
            f"| Process-inclusive latency p50 (ms) | {_fmt(overall['latency_ms']['p50'], 3)} |",
            f"| Process-inclusive latency p95 (ms) | {_fmt(overall['latency_ms']['p95'], 3)} |",
            "",
            "## By category",
            "",
            f"| Category | Queries | MRR | Hit@1 | Hit@{max_k} | Sufficient | Safe refusal |",
            "|---|---:|---:|---:|---:|---:|---:|",
        ]
    )
    for category, payload in sorted(system["by_category"].items()):
        category_at_k = payload["at_k"]
        lines.append(
            f"| {category} | {payload['query_count']} | {_fmt(payload['mrr'])} | "
            f"{_fmt(category_at_k['1']['hit_rate'])} | "
            f"{_fmt(category_at_k[max_k]['hit_rate'])} | "
            f"{_fmt(payload['answerable_sufficient_success'])} | "
            f"{_fmt(category_at_k[max_k]['refusal_success'])} |"
        )
    lines.extend(
        [
            "",
            "## Interpretation and limits",
            "",
            "- All rows in this file are development-smoke tuning rows. They are",
            "  not a frozen acceptance set and do not establish release quality.",
            "- The corpus is a small four-law sample chosen for rapid integration",
            "  feedback, not a statistically representative legal benchmark.",
            "- Latency includes one cold CLI process per query. This is useful for",
            "  reproducible smoke comparisons but is not desktop steady-state P95.",
            "- Strict empty-rank success requires the system to return no hits.",
            "  Safe refusal success instead requires evidence_status=insufficient,",
            "  which is the condition that blocks generation; both are reported.",
            "- Statute text and model weights are external to this repository. Metric",
            "  labels and expected article keys were authored for this smoke set.",
            "",
        ]
    )
    return "\n".join(lines)


def _write_json(path: Path, value: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
        newline="\n",
    )


def _execute(
    args: argparse.Namespace,
    workspace: Path,
    cli: Path,
    queries: list[dict[str, Any]],
    env: dict[str, str],
    results_path: Path,
    report_path: Path,
    summary_path: Path,
) -> dict[str, Any]:
    for query in queries:
        if query["as_of"] is None:
            query["as_of"] = args.as_of
    run_command(
        [str(cli), "--workspace", str(workspace), "init"],
        env,
        workspace.parent,
        args.timeout,
    )
    import_output = run_command(
        [
            str(cli),
            "--workspace",
            str(workspace),
            "import-corpus",
            str(args.corpus_root.resolve()),
            "--json",
        ],
        env,
        workspace.parent,
        args.timeout,
    )
    try:
        import_report = json.loads(import_output)
    except json.JSONDecodeError as error:
        raise RunnerError(f"import-corpus did not return JSON: {error}") from error
    path_to_document, version_to_path = imported_documents(import_report)
    validate_expected_refs(queries, path_to_document)

    index_command = [str(cli), "--workspace", str(workspace)]
    if args.embedding_pack:
        index_command.extend(
            ["--embedding-pack", str(args.embedding_pack.resolve())]
        )
    index_command.extend(["index", "rebuild"])
    generation_id = run_command(
        index_command, env, workspace.parent, args.timeout
    ).strip()
    status_output = run_command(
        [str(cli), "--workspace", str(workspace), "index", "status"],
        env,
        workspace.parent,
        args.timeout,
    )
    try:
        index_status = json.loads(status_output)
    except json.JSONDecodeError as error:
        raise RunnerError(f"index status did not return JSON: {error}") from error
    if index_status.get("id") != generation_id:
        raise RunnerError(
            "active index generation does not match the freshly rebuilt generation"
        )

    system_name = args.system_name
    records: list[dict[str, Any]] = []
    resolved_queries: list[dict[str, Any]] = []
    for spec in queries:
        command = build_search_command(
            cli, workspace, spec, args.limit, args.embedding_pack
        )
        started = time.perf_counter()
        output = run_command(command, env, workspace.parent, args.timeout)
        latency_ms = round((time.perf_counter() - started) * 1000.0, 3)
        try:
            outcome = json.loads(output)
        except json.JSONDecodeError as error:
            raise RunnerError(f"search for {spec['query_id']} returned invalid JSON") from error
        hits = outcome.get("hits")
        if not isinstance(hits, list):
            raise RunnerError(f"search for {spec['query_id']} has no hits array")
        ranked = [
            ranking_item(hit, path_to_document, version_to_path)
            for hit in hits
            if isinstance(hit, dict)
        ]
        records.append(
            {
                "schema_version": 1,
                "query_id": spec["query_id"],
                "fingerprint": {
                    "index_generation_id": generation_id,
                    "embedding_model": index_status["embedding_fingerprint"],
                    "tokenizer": index_status["tokenizer_fingerprint"],
                    "system": system_name,
                    "runner": "china-laws-development-smoke-v1",
                },
                "systems": {
                    system_name: {
                        "latency_ms": latency_ms,
                        "ranked": ranked,
                        "evidence_status": outcome.get("evidence_status"),
                        "notices": outcome.get("notices", []),
                    }
                },
            }
        )
        resolved_queries.append(
            {
                "query_id": spec["query_id"],
                "split": spec["split"],
                "category": spec["category"],
                "query": spec["query"],
                "expected_ids": resolve_expected_ids(spec),
                "forbidden_tags": spec["filters"]["exclude_tags"],
                "expect_empty": spec["expect_empty"],
                "risk_tags": spec["risk_tags"],
                "notes": spec["notes"],
            }
        )

    results_path.parent.mkdir(parents=True, exist_ok=True)
    with results_path.open("w", encoding="utf-8", newline="\n") as output:
        for record in records:
            output.write(json.dumps(record, ensure_ascii=False) + "\n")

    eval_module = load_eval_module()
    loaded_results = eval_module.load_results(
        results_path, {query["query_id"] for query in resolved_queries}
    )
    evaluated = eval_module.evaluate(
        resolved_queries,
        loaded_results,
        args.k,
        split="all",
        systems=[system_name],
    )
    _write_json(report_path, evaluated)

    filter_texts = sorted(
        {
            json.dumps(query["filters"], ensure_ascii=False, sort_keys=True)
            for query in queries
        }
    )
    metadata = {
        "generated_date": args.generated_date or dt.datetime.now(dt.UTC).date().isoformat(),
        "corpus_revisions": sorted({query["corpus_revision"] for query in queries}),
        "query_file": args.queries.name,
        "document_count": len(path_to_document),
        "blocks_created": import_report.get("blocks_created", 0),
        "index_generation_id": generation_id,
        "embedding_fingerprint": index_status["embedding_fingerprint"],
        "tokenizer_fingerprint": index_status["tokenizer_fingerprint"],
        "embedding_pack_enabled": bool(args.embedding_pack),
        "limit": args.limit,
        "as_of": args.as_of,
        "authority_policies": sorted({query["authority"] for query in queries}),
        "filter_summary": "; ".join(filter_texts),
    }
    summary_path.parent.mkdir(parents=True, exist_ok=True)
    summary_path.write_text(
        build_summary(evaluated, metadata, system_name),
        encoding="utf-8",
        newline="\n",
    )
    return evaluated


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=(
            "Run a development smoke evaluation against a local china-laws "
            "Markdown checkout. No corpus text is downloaded or committed."
        )
    )
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--worker", type=Path)
    parser.add_argument("--corpus-root", type=Path, required=True)
    parser.add_argument("--queries", type=Path, default=DEFAULT_QUERIES)
    parser.add_argument("--embedding-pack", type=Path)
    parser.add_argument("--ort-dylib", type=Path)
    parser.add_argument("--workspace", type=Path)
    parser.add_argument("--results", type=Path, required=True)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--summary", type=Path)
    parser.add_argument("--system-name")
    parser.add_argument("--limit", type=int, default=5)
    parser.add_argument("--k", type=int, nargs="+", default=[1, 3, 5])
    parser.add_argument("--as-of", default="2026-12-18")
    parser.add_argument("--timeout", type=int, default=240)
    parser.add_argument("--generated-date")
    return parser.parse_args(argv)


def run(args: argparse.Namespace) -> dict[str, Any]:
    cli = args.cli.resolve()
    if not cli.is_file():
        raise RunnerError(f"CLI executable does not exist: {cli}")
    if not args.corpus_root.is_dir():
        raise RunnerError(f"corpus root is not a directory: {args.corpus_root}")
    queries_path = args.queries.resolve()
    queries = load_query_specs(queries_path)
    if args.limit <= 0:
        raise RunnerError("limit must be positive")
    if args.timeout <= 0:
        raise RunnerError("timeout must be positive")
    if not args.embedding_pack:
        args.embedding_pack = None
    elif not args.embedding_pack.resolve().is_dir():
        raise RunnerError(
            f"embedding pack directory does not exist: {args.embedding_pack}"
        )
    else:
        args.embedding_pack = args.embedding_pack.resolve()
    if args.worker:
        args.worker = args.worker.resolve()
        if not args.worker.is_file():
            raise RunnerError(f"worker executable does not exist: {args.worker}")
    if args.ort_dylib:
        args.ort_dylib = args.ort_dylib.resolve()
        if not args.ort_dylib.is_file():
            raise RunnerError(f"ORT library does not exist: {args.ort_dylib}")

    system_name = args.system_name or (
        "hybrid_bge" if args.embedding_pack else "hybrid_hash"
    )
    args.system_name = system_name
    results_path = args.results.resolve()
    report_path = (
        args.report.resolve()
        if args.report
        else results_path.with_name(results_path.stem + "-report.json")
    )
    summary_path = (
        args.summary.resolve()
        if args.summary
        else results_path.with_name(results_path.stem + "-summary.md")
    )
    env = os.environ.copy()
    if args.worker:
        env["LAWKB_WORKER_BIN"] = str(args.worker)
    if args.ort_dylib:
        env["ORT_DYLIB_PATH"] = str(args.ort_dylib)

    if args.workspace:
        workspace = args.workspace.resolve()
        workspace.mkdir(parents=True, exist_ok=True)
        return _execute(
            args,
            workspace,
            cli,
            queries,
            env,
            results_path,
            report_path,
            summary_path,
        )
    with tempfile.TemporaryDirectory(prefix="lawkb-real-eval-") as temporary:
        workspace = Path(temporary) / "library"
        return _execute(
            args,
            workspace,
            cli,
            queries,
            env,
            results_path,
            report_path,
            summary_path,
        )


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    try:
        evaluated = run(args)
    except RunnerError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    system = evaluated["systems"][args.system_name]["overall"]
    print(
        f"wrote {system['query_count']} development-smoke results to "
        f"{args.results.resolve()}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
