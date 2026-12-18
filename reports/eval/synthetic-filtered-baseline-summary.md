# Synthetic Hybrid Retrieval — Metadata-Filtered Baseline

Date: 2026-12-19  
Fixture: `tests/fixtures/legal-kb-v1`  
Runner: `tools/run_cli_eval.py` -> real `lawkb-cli` + managed worker + LanceDB  
Model: `local-hash-char-ngram-v1` (plumbing baseline, not a semantic model)

## Change under test

This run uses the real hard-filter path:

- fixture `jurisdiction` and `tags` are stored during `lawkb import`;
- each query's `forbidden_tags` becomes repeated `--exclude-tag` flags;
- LanceDB `only_if` filtering runs against both lexical and dense candidate
  arms before limits, followed by a SQLite authority check;
- filtered responses expose a `metadata filters applied` notice.

The acceptance split was not used to tune weights or query text. This run
archives the result of the filter feature against the frozen synthetic set.

## Results

Overall (16 queries):

| Metric | Before | After |
|---|---:|---:|
| MRR | `0.791667` | `0.839286` |
| Hit@1 | `0.714286` | `0.785714` |
| Hit@3 | `0.857143` | `0.857143` |
| Hit@5 | `0.928571` | `0.928571` |
| Filter violations at top 5 | `8` | `0` |
| Empty-query success at top 5 | `0.0` | `0.0` |
| Process-inclusive latency p50 / p95 | `192.144 / 223.213 ms` | `170.951 / 203.480 ms` |

Reserved acceptance split (8 queries):

| Metric | Before | After |
|---|---:|---:|
| MRR | `0.625` | `0.708333` |
| Hit@1 | `0.5` | `0.666667` |
| Hit@3 | `0.666667` | `0.666667` |
| Hit@5 | `0.833333` | `0.833333` |
| Filter violations at top 5 | `7` | `0` |
| Empty-query success at top 5 | `0.0` | `0.0` |

## Interpretation

The feature closes the measured jurisdiction/source-tag violation gap: both
tuning and acceptance reports now record zero top-5 violations, including the
explicit Chinese/foreign jurisdiction queries and the historical-version
query.

This is still not a release-quality retrieval result:

- the hashing embedding remains a plumbing baseline and still misses the
  paraphrased case ranking;
- empty-query success remains `0`: no-answer queries still receive dense
  neighbours, and the evaluation runner has not yet implemented a calibrated
  no-answer threshold;
- the synthetic fixture is too small to establish performance percentiles or
  real legal-corpus recall;
- metadata quality depends on the importer supplying correct jurisdiction and
  tags; a wrong tag can only be as good as its source metadata.

Do not tune explicitly on the acceptance split. Any future ranking or model
change should be compared against both the original and filtered baselines
with the same frozen fixture and fingerprints.

Artifacts:

- `reports/eval/synthetic-filtered-baseline.jsonl`
- `reports/eval/synthetic-filtered-baseline-report.json`
- Original baseline: `reports/eval/synthetic-baseline-summary.md`
