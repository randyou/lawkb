# Legal KB Evaluation Fixture v1

This directory is a small, fully synthetic fixture for retrieval development. It does
not contain real court documents, personal data, or authoritative legal text. All
instrument names, article wording, case summaries, and results are invented for tests
and must never be presented as legal authority.

## Files

- `documents.jsonl`: document versions and block-level identifiers.
- `queries.jsonl`: frozen tuning/acceptance queries with expected IDs and forbidden
  tags.
- `result.schema.json`: the ranking-result input accepted by `tools/eval.py`.

## Query fields

| Field | Meaning |
|---|---|
| `schema_version` | Fixture schema version; currently `1`. |
| `query_id` | Stable unique identifier. |
| `split` | `tuning` or `acceptance`. Acceptance rows are reserved for final checks. |
| `category` | Metric grouping such as exact article, temporal, or no-answer. |
| `query` | Query sent to each retrieval system. |
| `expected_ids` | Any matching work, version, or block ID counts as relevant. |
| `forbidden_tags` | Tags that must be excluded during retrieval; `run_cli_eval.py` maps them to repeated `--exclude-tag` flags, and `eval.py` still counts any returned item carrying one as a violation. |
| `expect_empty` | True for unanswerable or explicitly unindexed queries. |
| `risk_tags` | Failure modes this query is intended to probe. |
| `notes` | Human-readable intent; never used for scoring. |

## Result input

`tools/eval.py` reads JSON Lines with one record per query:

```json
{
  "schema_version": 1,
  "query_id": "q-tune-001",
  "fingerprint": {
    "index_generation_id": "generation-1",
    "embedding_model": "synthetic-embedding-v1"
  },
  "systems": {
    "bm25": {
      "latency_ms": 8.2,
      "ranked": [
        {
          "work_id": "demo-work-employment-current",
          "version_id": "demo-version-employment-current",
          "block_id": "demo-block-employment-current-art-1",
          "tags": ["cn", "effective"]
        }
      ]
    },
    "rrf": {
      "latency_ms": 11.4,
      "ranked": []
    }
  }
}
```

An item may expose `work_id`, `version_id`, and/or `block_id`; all present IDs are
checked against `expected_ids`. Missing systems are treated as empty rankings and
counted in `missing_results`.

Run:

```powershell
python tools/eval.py --queries tests/fixtures/legal-kb-v1/queries.jsonl `
  --results path/to/results.jsonl --split all --k 1 3 5 --output report.json
```

The report includes grouped Recall@k, Hit@k, MRR, binary nDCG@k, filter violations,
empty-query success rate, missing results, and optional latency percentiles. The tool
does not determine whether a legal answer is correct; those labels must be created
and reviewed separately.

