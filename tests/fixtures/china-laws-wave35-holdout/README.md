# Wave 35 independent frozen retrieval evaluation

The fixture covers eight national statutes marked effective in the pinned
snapshot. Their paths are disjoint from prior fixture manifests. The local
corpus files match the pinned tree inventory by byte size and Git blob ID.

Each statute contributes one long supported claim, one long subject mismatch,
one long action mismatch, one open question, and one explicit citation. The three claims in each
group share context. Each mismatch changes one claim component. The
`risk_tags` field identifies the five groups so results can be reported
separately. Positive references identify a target article for ranking.

The project-authored labels remain pending expert review. Query order and
labels were frozen before retrieval. Preserve them after the first run and
record label challenges separately.

The local corpus root is `.tmp/wave35-corpus`. To reproduce it, fetch only
the files listed in `manifest.json` from
`https://raw.githubusercontent.com/whthomas/china-laws/<upstream_revision>/markdown/<path>`.
Save each under `markdown/<path>` in the corpus root and compare its original
byte size and SHA-256 with the manifest. The fixture distributes no statutory
text.

Use the [real-corpus evaluation runner](../../../tools/run_real_corpus_eval.py)
with `--corpus-root .tmp/wave35-corpus`,
`--queries tests/fixtures/china-laws-wave35-holdout/queries.jsonl`,
`--run-frozen-acceptance`, and `--as-of 2026-12-21`. Follow the
[evaluation guide](../../../docs/real-corpus-evaluation.md) for the CLI,
worker, embedding pack and output arguments. Use a fresh results path for
the first run.
