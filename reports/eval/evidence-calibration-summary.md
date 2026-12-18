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
was `0.5845`. The one-shot frozen synthetic acceptance run then produced:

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

The acceptance run was not used to choose the rule's thresholds. Its candidate
visibility remains non-empty for empty queries, so strict empty-ranked success
is zero; safe refusal is measured by `evidence_status=insufficient` blocking
generation and is 1.0. The eight-query acceptance set is small and synthetic,
so it does not establish real-law false-positive rates or release-quality Q&A.
See [`docs/evidence-calibration.md`](../../docs/evidence-calibration.md).

