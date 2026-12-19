# Ranking evaluation after lexical legal-alias expansion

Date: 2026-12-19

The ranking rule was frozen at `main@0ef1039`: BM25 retains the original
query and appends full forms for a small set of generic Chinese legal
abbreviations and statutory phrases. Dense query embedding is unchanged.
No query-expansion or evidence-policy value was changed after either run
below.

## Existing five-law set: post-change regression only

This set was already observed before the alias change. Re-running it verifies
that the intended ranking fix and old behavior did not regress; it is not a
new clean holdout.

| Metric | Hash v1 | Hash after alias | BGE v1 | BGE after alias |
|---|---:|---:|---:|---:|
| MRR | 0.875000 | 0.916667 | 0.958333 | 1.000000 |
| Hit@1 | 0.833333 | 0.833333 | 0.916667 | 1.000000 |
| Hit@5 | 0.916667 | 1.000000 | 1.000000 | 1.000000 |
| Answerable sufficient | — | 1.000000 | — | 1.000000 |
| Safe refusal | 3/4 | 1.000000 | 1.000000 | 1.000000 |
| Filter violations top-5 | 0 | 0 | 0 | 0 |

The target query
`电商按兴趣推荐商品时是否要给消费者非个性化选项` moved from BGE rank 2 /
Hash lower rank to rank 1 as the relevant statutory wording was added to the
lexical branch. The other four expected targets remained first.

Artifacts:

- `ranking-five-post-change-hash.{jsonl,json,md}`
- `ranking-five-post-change-bge.{jsonl,json,md}`

## New frozen holdout v1

Fixture: `tests/fixtures/china-laws-ranking-holdout-v1`

Upstream revision:
`2b6c33a75773795d9f6201bb90894bdbce1d872e`.
The eight effective laws are absent from the earlier 5-law, 10-law, and
12-law fixtures. Forty queries (30 answerable, 10 no-answer/adversarial) were
authored after the alias rule was frozen and before retrieval. Each system
ran once into a new output path under the acceptance lock.

| Metric | Hash | BGE |
|---|---:|---:|
| MRR | 0.811111 | 0.827778 |
| Hit@1 | 0.766667 | 0.766667 |
| Hit@3 | 0.866667 | 0.900000 |
| Hit@5 | 0.866667 | 0.900000 |
| nDCG@5 | 0.825395 | 0.846426 |
| Answerable sufficient | 28/30 | 29/30 |
| Safe refusal | 8/10 | 8/10 |
| Filter violations top-5 | 0 | 0 |
| Cold-process P50 | 242ms | 2322ms |
| Cold-process P95 | 283ms | 2531ms |

The BGE run was slightly better than Hash on MRR and reach, but both exposed
real generalization gaps in new laws:

- `哪些情形按假药论处` targets 药品管理法第九十八条; neither model put it
  in top five and both marked evidence insufficient.
- Hash missed all three colloquial 2025 海商法 target articles in top five
  (船舶优先权、共同海损、赔偿责任限制). BGE found the limitation article
  but missed the other two.
- Both models ranked 安全生产法第四条 second for the all-staff safety
  responsibility question; BGE also ranked the major-hazard reporting
  target (第四十一条) second.
- Both falsely admitted two impossible Mars scenarios
  (`火星殖民区疫苗追溯…` and `…火星重力应急演练…`) as sufficient evidence.

These observations are intentionally **not** used to tune the just-frozen
policy. The fixture remains an untouched acceptance result. Closing these
gaps requires a generally motivated policy change, followed by a new unseen
holdout; this set would then become a post-change regression.

## Limits

- Query labels are project-authored, not a random population sample or legal
  expert adjudication.
- Eight laws and forty queries are smoke/acceptance sized.
- Latency is cold CLI subprocess latency including model startup.
- Text and model weights remain external to Git.
- The older 12-law refusal-v2 holdout was not rerun for this report: files
  from the newly cloned upstream revision did not have the raw byte hashes
  pinned by that old manifest, and substituting different bytes would invalidate
  its acceptance checksum. It remains a historical observed set, not evidence
  for the changed ranking rule.
