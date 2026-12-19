#!/usr/bin/env python3
"""Materialize synthetic fixtures, run the local lawkb CLI, and emit eval results.

This is a plumbing/baseline runner. Its metrics measure retrieval plumbing on
synthetic labels; they are not evidence of legal answer quality.
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
from typing import Any


def read_jsonl(path: Path) -> list[dict[str, Any]]:
    return [
        json.loads(line)
        for line in path.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]


def run(command: list[str], env: dict[str, str], cwd: Path) -> str:
    completed = subprocess.run(
        command,
        cwd=cwd,
        env=env,
        check=False,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if completed.returncode != 0:
        raise RuntimeError(
            f"command failed ({completed.returncode}): {' '.join(command)}\n"
            f"{completed.stderr.strip()}"
        )
    return completed.stdout


def compact(value: str) -> str:
    return re.sub(r"\s+", "", value)


def jurisdiction_for(tags: list[str]) -> str | None:
    if "cn" in tags:
        return "cn"
    if "us" in tags:
        return "us"
    return None


def search_command(
    cli: Path,
    workspace: Path,
    query: dict[str, Any],
    limit: int,
    as_of: str,
    embedding_pack: Path | None = None,
    evidence_policy: Path | None = None,
) -> list[str]:
    command = [str(cli), "--workspace", str(workspace)]
    if embedding_pack is not None:
        command.extend(["--embedding-pack", str(embedding_pack)])
    if evidence_policy is not None:
        command.extend(["--evidence-policy", str(evidence_policy)])
    command.extend([
        "search",
        query["query"],
        "--limit",
        str(limit),
        "--authority",
        "all",
        "--as-of",
        as_of,
        "--json",
    ])
    for tag in query["forbidden_tags"]:
        command.extend(["--exclude-tag", tag])
    return command


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--worker", type=Path)
    parser.add_argument(
        "--fixtures",
        type=Path,
        default=Path("tests/fixtures/legal-kb-v1"),
    )
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--limit", type=int, default=5)
    parser.add_argument("--as-of", default="2026-12-18")
    parser.add_argument("--embedding-pack", type=Path)
    parser.add_argument("--evidence-policy", type=Path)
    parser.add_argument(
        "--split", choices=("all", "tuning", "acceptance"), default="all"
    )
    args = parser.parse_args()

    cli = args.cli.resolve()
    worker = (
        args.worker.resolve()
        if args.worker
        else cli.with_name("lawkb-worker.exe" if os.name == "nt" else "lawkb-worker")
    )
    fixtures = args.fixtures.resolve()
    embedding_pack = args.embedding_pack.resolve() if args.embedding_pack else None
    evidence_policy = (
        args.evidence_policy.resolve() if args.evidence_policy else None
    )
    if evidence_policy is not None and not evidence_policy.is_file():
        raise RuntimeError(
            f"evidence policy file does not exist: {evidence_policy}"
        )
    documents = read_jsonl(fixtures / "documents.jsonl")
    queries = read_jsonl(fixtures / "queries.jsonl")
    if args.split != "all":
        queries = [query for query in queries if query["split"] == args.split]
        if not queries:
            raise RuntimeError(f"no queries found for split {args.split!r}")

    env = os.environ.copy()
    env["LAWKB_WORKER_BIN"] = str(worker)
    records: list[dict[str, Any]] = []

    with tempfile.TemporaryDirectory(prefix="lawkb-eval-") as temporary:
        temp = Path(temporary)
        workspace = temp / "library"
        run([str(cli), "--workspace", str(workspace), "init"], env, temp)

        version_to_work: dict[str, str] = {}
        fixture_blocks: dict[str, list[dict[str, Any]]] = {}
        generation_id = "unknown"

        for version_id in dict.fromkeys(doc["version_id"] for doc in documents):
            blocks = [doc for doc in documents if doc["version_id"] == version_id]
            tags = set(blocks[0].get("tags", []))
            if "unindexed" in tags:
                continue
            source_path = temp / f"{version_id}.txt"
            source_path.write_text(
                "\n\n".join(block["text"] for block in blocks),
                encoding="utf-8",
            )
            status = "repealed-or-amended" if "repealed" in tags else "effective"
            if "historical" in tags:
                effective_from, effective_to = "1900-01-01", "2010-12-31"
            elif "foreign" in tags:
                effective_from, effective_to = "1900-01-01", "2099-12-31"
            else:
                effective_from, effective_to = "1900-01-01", "2099-12-31"
            command = [
                str(cli),
                "--workspace",
                str(workspace),
                "import",
                str(source_path),
                "--kind",
                "case" if "reference-case" in tags else "regulation",
                "--title",
                blocks[0]["title"],
                "--external-version-id",
                version_id,
                "--status",
                status,
                "--effective-from",
                effective_from,
                "--effective-to",
                effective_to,
            ]
            jurisdiction = jurisdiction_for(blocks[0].get("tags", []))
            if jurisdiction:
                command.extend(["--jurisdiction", jurisdiction])
                command.extend(["--source-id", f"{jurisdiction}-fixtures"])
            for tag in sorted(tags):
                command.extend(["--tag", tag])
            imported = json.loads(run(command, env, temp))
            version_to_work[imported["version_id"]] = blocks[0]["work_id"]
            fixture_blocks[imported["version_id"]] = blocks

        index_command = [str(cli), "--workspace", str(workspace)]
        if embedding_pack is not None:
            index_command.extend(["--embedding-pack", str(embedding_pack)])
        index_command.extend(["index", "rebuild"])
        generation_id = run(index_command, env, temp).strip()
        index_status = json.loads(
            run(
                [str(cli), "--workspace", str(workspace), "index", "status"],
                env,
                temp,
            )
        )

        for query in queries:
            started = time.perf_counter()
            outcome = json.loads(
                run(
                    search_command(
                        cli,
                        workspace,
                        query,
                        args.limit,
                        args.as_of,
                        embedding_pack,
                        evidence_policy,
                    ),
                    env,
                    temp,
                )
            )
            latency_ms = round((time.perf_counter() - started) * 1000.0, 3)
            ranked = []
            for hit in outcome["hits"]:
                version_id = hit["version_id"]
                matched = next(
                    (
                        block
                        for block in fixture_blocks.get(version_id, [])
                        if compact(block["text"]) in compact(hit["excerpt"])
                    ),
                    None,
                )
                ranked.append(
                    {
                        "work_id": version_to_work.get(version_id),
                        "version_id": (
                            matched["version_id"]
                            if matched
                            else next(
                                (
                                    block["version_id"]
                                    for block in documents
                                    if block["version_id"] == version_id
                                ),
                                version_id,
                            )
                        ),
                        "block_id": matched.get("block_id") if matched else None,
                        "tags": matched.get("tags", []) if matched else [],
                        "exact_match": hit.get("exact_match", False),
                        "lexical_rank": hit.get("lexical_rank"),
                        "dense_rank": hit.get("dense_rank"),
                        "dense_similarity": hit.get("dense_similarity"),
                        "fused_score": hit.get("fused_score"),
                    }
                )
            records.append(
                {
                    "schema_version": 1,
                    "query_id": query["query_id"],
                    "fingerprint": {
                        "index_generation_id": generation_id,
                        "embedding_model": index_status["embedding_fingerprint"],
                        "runner": "cli-filtered-v2",
                    },
                    "systems": {
                        "hybrid_baseline": {
                            "latency_ms": latency_ms,
                            "ranked": ranked,
                            "evidence_status": outcome.get("evidence_status"),
                            "notices": outcome.get("notices", []),
                        }
                    },
                }
            )

    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("w", encoding="utf-8", newline="\n") as output:
        for record in records:
            output.write(json.dumps(record, ensure_ascii=False) + "\n")
    print(f"wrote {len(records)} query results to {args.output}")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except RuntimeError as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1)
