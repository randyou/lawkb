# Evidence Gate Calibration — 2026-12-19

Rule: for the pinned `BAAI/bge-small-zh-v1.5` pack
(`cls-normalized-v1`), hybrid evidence is sufficient when an exact match
exists or the nearest dense neighbour has cosine similarity >= `0.605`.
Uncalibrated models and lexical-only fallback keep the prior exact/lexical
rule. Lexical n-gram hits alone no longer admit calibrated hybrid candidates.

Calibration used 19 answerable tuning/development queries and 4 empty/no-answer
queries:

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
| MRR | 0.888889 |
| Hit@1 | 0.833333 |
| Hit@3 / Hit@5 | 1.000000 / 1.000000 |
| nDCG@5 | 0.916667 |
| Top-5 filter violations | 0 |
| Answerable sufficient coverage | 0.333333 (2/6) |
| Safe refusal success | 1.000000 (2/2) |
| Strict empty-rank success | 0.000000 (0/2) |

The acceptance run was not used to retune the threshold. Its low answerable
sufficiency coverage is a real limitation: safe refusal works, but four
answerable synthetic questions would be refused generation. See
[`docs/evidence-calibration.md`](../../docs/evidence-calibration.md) for the
rule, artifacts, and limits.

