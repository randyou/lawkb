# Wave 33 independent frozen retrieval evaluation

The fixture contains eight national statutes marked effective in the pinned
snapshot. Their paths are disjoint from earlier fixture manifests. The corpus
files came directly from the upstream revision in the manifest and matched the
sizes and Git blob identifiers recorded in the existing pinned tree inventory.
The labels are project-authored and remain pending expert review.

Each statute contributes four queries. Score the eight requests for a supported
claim and the eight open questions separately. For the 16 unsupported claims,
report safe refusal separately for the eight subject substitutions and the
eight action substitutions. The `risk_tags` field identifies each group.
Positive references identify a target article for ranking. Refusal may still
display candidate evidence. The query order and labels were frozen before retrieval.
Preserve them after the first run and record label challenges separately.

The local corpus root is `.tmp/wave33-corpus`. To reproduce it from the
pinned source, fetch only the files listed in `manifest.json` and place
them under `markdown/` in that root. Use
`https://raw.githubusercontent.com/whthomas/china-laws/<upstream_revision>/markdown/<path>`
for each file. Preserve the original bytes and compare their sizes and SHA-256
digests with the manifest before importing. The fixture distributes no
statutory text.

Use the [real-corpus evaluation runner](../../../tools/run_real_corpus_eval.py)
with `--corpus-root .tmp/wave33-corpus`,
`--queries tests/fixtures/china-laws-wave33-holdout/queries.jsonl`,
`--run-frozen-acceptance`, and `--as-of 2026-12-21`. Follow the
[evaluation guide](../../../docs/real-corpus-evaluation.md) for CLI, worker,
embedding pack and output arguments. Use a fresh results path for the first run.
