# `china-laws` Large Frozen Holdout — 2026-12-19

Fixture: `tests/fixtures/china-laws-large-holdout-v1`  
System labels: `hybrid_hash`, `hybrid_bge`  
Query file SHA-256: `cb6d0fdce605fbb0985021296e11dc3ae1075682749c5f8624858fc673017f94`

## Provenance

Ten effective national laws and 35 queries (25 answerable, 10 no-answer) were
selected and frozen before either retrieval system was run. The corpus and
expected article labels were not changed after observing rankings. The ten law
files total 2293 imported blocks; their texts and the BGE model remain external
to this repository.

## Overall

| Metric | Hash | BGE |
|---|---:|---:|
| MRR | 0.846667 | 0.853333 |
| Hit@1 | 0.760000 | 0.720000 |
| Hit@3 | 0.960000 | 1.000000 |
| Hit@5 | 0.960000 | 1.000000 |
| nDCG@5 | 0.875712 | 0.891423 |
| Answerable sufficient | 25/25 | 25/25 |
| Safe refusal | 2/10 | 5/10 |
| Strict empty-rank success | 0/10 | 0/10 |
| Filter violations | 0 | 0 |
| Cold process P50 | 290.144 ms | 4077.160 ms |
| Cold process P95 | 676.535 ms | 8256.527 ms |

## Category observations

- BGE reached Hit@5 `1.0` and improved the number-normalization category to
  MRR/Hit@1 `1.0`; hash missed two answerable items from top 5.
- Hash had higher Hit@1 (`0.76` vs `0.72`) and colloquial MRR (`0.863` vs
  `0.814`), so BGE is not uniformly better at top-rank precision.
- BGE improved safe refusal from `2/10` to `5/10`, but accepted five adversarial
  no-answer probes, including fabricated-law/generic-term traps. This is not
  release-ready refusal performance.
- Safely refused queries still return human-inspection candidates, so strict
  empty-ranking success remains zero for both systems.

## Limits

- This is a smoke-sized independent holdout, not a statistically representative
  benchmark of Chinese law.
- The corpus sample does not cover all legal categories, layouts, document
  formats, or dated versions.
- Latency includes one new CLI process and, for BGE, model load per query; it is
  not desktop steady-state performance.
- Results were not used to tune the evidence rule or query labels.

Artifacts:

- `reports/eval/china-laws-large-holdout-hash.*`
- `reports/eval/china-laws-large-holdout-bge.*`
