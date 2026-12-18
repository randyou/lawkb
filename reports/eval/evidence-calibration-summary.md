# Evidence Gate Calibration — 2026-12-19

Frozen rule for the pinned `BAAI/bge-small-zh-v1.5` pack
(`cls-normalized-v1`): hybrid evidence is sufficient when an exact title/article
match exists, the nearest dense neighbour has cosine similarity >= `0.605`, or
a returned candidate has strong deterministic textual overlap with the query.

The textual fallback requires two non-overlapping matched CJK phrase runs
(at least two distinctive bigrams, 15% query coverage, generic legal/question
bigrams excluded) or at least three Latin content words covering 60% of query
content words. It considers document title + block title + excerpt. Exact title
matching tolerates trailing parenthetical edition/revision annotations while
retaining ambiguity notices for multiple matching versions.

Uncalibrated models and lexical-only fallback keep the prior exact/lexical
rule. Calibration used only 19 answerable tuning/development queries and 4
empty/no-answer queries:

| Dataset | Answerable sufficient | Empty/refusal |
|---|---:|---:|
| Synthetic tuning (8) | 8/8 | n/a |
| Real `china-laws` development smoke (12) | 11/11 | 1/1 |
| Explicit negative probes (3) | n/a | 3/3 |
| Combined tuning/development (23) | 19/19 | 4/4 |

The lowest answerable dense anchor was `0.6117`; the highest no-answer anchor
was `0.5845`. The first synthetic acceptance run exposed answer coverage
weaknesses and informed the deterministic strong-overlap fallback; the later
rerun below is therefore a **post-hoc exploratory check, not an untouched
holdout**.

| Metric | Value |
|---|---:|
| Acceptance queries | 8 (6 answerable, 2 empty/unindexed) |
| MRR | 1.000000 |
| Hit@1 | 1.000000 |
| Hit@3 / Hit@5 | 1.000000 / 1.000000 |
| nDCG@5 | 1.000000 |
| Top-5 filter violations | 0 |
| Answerable sufficient coverage | 1.000000 (6/6) |
| Safe refusal success | 1.000000 (2/2) |
| Strict empty-rank success | 0.000000 (0/2) |

Candidate visibility remains non-empty for empty queries, so strict
empty-ranked success is zero; safe refusal is measured by
`evidence_status=insufficient` blocking generation and is 1.0.

After the final rule was frozen, the independent 16-query real-law holdout was
run once: BGE reached MRR `0.958333`, Hit@5 `1.0`, answerable sufficient
`12/12`, and safe refusal `4/4`; the hash baseline reached MRR `0.875` and
safe refusal `3/4`. This fixed the earlier BGE nonexistent-law false positive,
but remains a small benchmark rather than release sign-off. See
[`china-laws-acceptance-finalrule-summary.md`](china-laws-acceptance-finalrule-summary.md)
and [`docs/evidence-calibration.md`](../../docs/evidence-calibration.md).

