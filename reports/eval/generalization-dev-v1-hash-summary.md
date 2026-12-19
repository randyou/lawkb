# `china-laws` Real-Corpus Development Smoke

Date: 2026-12-19
System: `hash-v3`
Corpus upstream revision(s): `2b6c33a75773795d9f6201bb90894bdbce1d872e`
Queries: `queries.jsonl` (42 development-smoke rows)
Query file SHA-256: `a29c9405d467202883e655eb1dfa758d9aacd3b15388ee70ba1fba48d8ac7066`

## Index and configuration

- Imported documents: 8
- Imported blocks: 847
- Active generation: `37214c38-0052-5bac-a639-d7529b4095a5`
- Embedding fingerprint: `local-hash-char-ngram-v1:256`
- Tokenizer fingerprint: `ngram-v1`
- Local embedding pack enabled: false
- Query limit: 5; as-of: `2026-12-18`
- Authority policy: effective
- Hard filters: {"exclude_tags": ["us", "california", "foreign", "repealed", "historical"], "include_tags": ["cn"], "jurisdiction": "cn", "source_id": null}

## Overall

| Metric | Value |
|---|---:|
| MRR | 0.835938 |
| Hit@1 | 0.781250 |
| Hit@3 | 0.875000 |
| Hit@5 | 0.906250 |
| Recall@1 | 0.781250 |
| Recall@3 | 0.875000 |
| Recall@5 | 0.906250 |
| nDCG@5 | 0.853858 |
| Filter violations in top 5 | 0 |
| Answerable queries marked sufficient | 1.000000 |
| Strict empty-rank success@5 | 0.000000 |
| Safe refusal success@5 | 1.000000 |
| Process-inclusive latency p50 (ms) | 243.527 |
| Process-inclusive latency p95 (ms) | 277.182 |

## By category

| Category | Queries | MRR | Hit@1 | Hit@5 | Sufficient | Safe refusal |
|---|---:|---:|---:|---:|---:|---:|
| colloquial | 11 | 0.772727 | 0.727273 | 0.818182 | 1.000000 | 0.000000 |
| enumeration | 7 | 0.857143 | 0.714286 | 1.000000 | 1.000000 | 0.000000 |
| exact_article | 7 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |
| fabricated_law | 1 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| fictional_scenario | 5 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| generic | 2 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| jurisdiction | 1 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| missing_article | 1 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| negation_exception | 1 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |
| number_normalization | 6 | 0.708333 | 0.666667 | 0.833333 | 1.000000 | 0.000000 |

## Interpretation and limits

- All rows in this file are development-smoke tuning rows. They are
  not a frozen acceptance set and do not establish release quality.
- The corpus is a small 8-document sample chosen for rapid integration
  feedback, not a statistically representative legal benchmark.
- Latency includes one cold CLI process per query. This is useful for
  reproducible smoke comparisons but is not desktop steady-state P95.
- Strict empty-rank success requires the system to return no hits.
  Safe refusal success instead requires evidence_status=insufficient,
  which is the condition that blocks generation; both are reported.
- Statute text and model weights are external to this repository. Metric
  labels and expected article keys were authored for this smoke set.
