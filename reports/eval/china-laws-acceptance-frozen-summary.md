# `china-laws` Frozen Acceptance Evaluation — 2026-12-19

> Historical pre-fallback result. The final rule was run once into
> `reports/eval/china-laws-acceptance-finalrule-*`; BGE safe refusal improved
> from `3/4` to `4/4` while hash remained `3/4`. See
> `china-laws-acceptance-finalrule-summary.md`.

This is the first independently selected frozen real-law holdout for the
local `china-laws` adapter. The query file and expected article keys were
frozen before any retrieval run and were not changed after observing ranks.

## Frozen input

- Upstream revision: `5c7becc96df4c72597793ea5bbbdefda11626081`
- Query set: `tests/fixtures/china-laws-acceptance-v1/queries.jsonl`
- Query file SHA-256:
  `169ac091b2620240da1efbf8fd5089a725bdbf1e34cfaabe6b25ac1c570a4acd`
- Queries: 16 total — 12 answerable, 4 no-answer
- External corpus: five national laws marked `有效` at the pinned revision
- Imported/indexed blocks: 465
- Hard filters: `jurisdiction=cn`, `include_tags=[cn]`, foreign/repealed/
  historical tags excluded, `authority=effective`, `as_of=2026-12-18`

Statute text and model weights remain outside Git. Upstream scripts/docs are
MIT; upstream legal-text data is outside that grant.

## Results

| Metric | Hash baseline | BGE small-zh |
|---|---:|---:|
| MRR | 0.875000 | 0.958333 |
| Hit@1 | 0.833333 | 0.916667 |
| Hit@3 | 0.916667 | 1.000000 |
| Hit@5 | 0.916667 | 1.000000 |
| nDCG@5 | 0.885911 | 0.969244 |
| Filter violations in top 5 | 0 | 0 |
| Answerable queries marked sufficient | 1.000000 (12/12) | 1.000000 (12/12) |
| Strict empty-rank success@5 | 0.000000 (0/4) | 0.000000 (0/4) |
| Safe refusal success@5 | 0.750000 (3/4) | 0.750000 (3/4) |
| Cold CLI latency p50 | 204.219 ms | 3748.523 ms |
| Cold CLI latency p95 | 297.927 ms | 4369.239 ms |

## Observations

- BGE improved MRR by `0.083333`, Hit@1 by `0.083333`, and Hit@5 by one
  query (`11/12 -> 12/12`). The personalized-recommendation query moved from
  hash baseline miss to BGE rank 2, while the other eleven answerable queries
  were BGE rank 1.
- Both systems marked all 12 answerable queries as sufficient to proceed to
  generation.
- Both systems safely refused three of four no-answer probes.
- The plausible-looking nonexistent
  `中华人民共和国星际航行税法第3条` probe was incorrectly marked sufficient by
  both systems. This is an evidence/exact-matching defect that must be fixed
  before treating the refusal gate as release-ready; the acceptance labels
  are not changed to hide it.
- Strict empty rankings are still `0/4`. Returning visible candidates while
  `evidence_status=insufficient` safely blocks generation, but it is not the
  same as returning no retrieval candidates.
- BGE latency is dominated by one cold CLI process and model/runtime load per
  query; it is not desktop steady-state performance.

## Release decision

The frozen holdout shows a real ranking benefit from BGE and no filter
regressions, but it does **not** pass the complete evidence/refusal gate because
the nonexistent-law false positive remains. The sample is also only five laws
and sixteen queries, so it is not a statistically representative benchmark of
all Chinese legal research.

Artifacts:

- `reports/eval/china-laws-acceptance-frozen-hash.jsonl`
- `reports/eval/china-laws-acceptance-frozen-hash-report.json`
- `reports/eval/china-laws-acceptance-frozen-hash-summary.md`
- `reports/eval/china-laws-acceptance-frozen-bge.jsonl`
- `reports/eval/china-laws-acceptance-frozen-bge-report.json`
- `reports/eval/china-laws-acceptance-frozen-bge-summary.md`
