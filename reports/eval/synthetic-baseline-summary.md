# Synthetic Hybrid Retrieval Baseline

Date: 2026-12-18  
Fixture: `tests/fixtures/legal-kb-v1`  
Runner: `tools/run_cli_eval.py` -> real `lawkb-cli` + managed worker + LanceDB  
Model: `local-hash-char-ngram-v1` (plumbing baseline, not a semantic model)

## Result

The run produced results for all 16 synthetic queries. Overall:

- MRR: `0.792`
- Hit@1 / Hit@3 / Hit@5: `0.714 / 0.857 / 0.929`
- Filter violations at top 5: `8`
- Empty-query success (`no_answer`, `unindexed`): `0`
- Process-inclusive latency: p50 `192 ms`, p95 `223 ms` on this machine

Acceptance split only:

- MRR: `0.625`
- Hit@1 / Hit@3 / Hit@5: `0.500 / 0.667 / 0.833`
- Filter violations at top 5: `7`
- Empty-query success: `0`

## Interpretation

This is a negative/baseline result, not a release-quality retrieval score. It confirms that the real pipeline works end to end and surfaces the intended gaps:

- the hashing embedding is not a semantic replacement and misses the paraphrased case query;
- jurisdiction, source tags and historical applicability are not yet uniform retrieval filters;
- dense retrieval returns neighbours for no-answer queries, so an evidence sufficiency threshold is required before generation;
- exact/temporal logic needs integration with fixture-level jurisdiction/version tags.

Do not tune against the acceptance split. Tuning may use the tuning split; any future hybrid model/fusion change must be compared against this baseline with the full query fingerprint and a pre-agreed pass condition.

Artifacts:

- `reports/eval/synthetic-baseline.jsonl`
- `reports/eval/synthetic-baseline-report.json`

