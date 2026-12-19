# `china-laws` Frozen Acceptance Evaluation

Date: 2026-12-19  
System: `hybrid_hash`  
Corpus upstream revision(s): `5c7becc96df4c72597793ea5bbbdefda11626081`  
Queries: `queries.jsonl` (35 frozen-acceptance rows)
Query file SHA-256: `cb6d0fdce605fbb0985021296e11dc3ae1075682749c5f8624858fc673017f94`

## Index and configuration

- Imported documents: 10
- Imported blocks: 2293
- Active generation: `1c093824-2221-59f0-a33e-9e56893d5823`
- Embedding fingerprint: `local-hash-char-ngram-v1:256`
- Tokenizer fingerprint: `ngram-v1`
- Local embedding pack enabled: false
- Query limit: 5; as-of: `2026-12-18`
- Authority policy: effective
- Hard filters: {"exclude_tags": ["us", "california", "foreign", "repealed", "historical"], "include_tags": ["cn"], "jurisdiction": "cn", "source_id": null}

## Overall

| Metric | Value |
|---|---:|
| MRR | 0.846667 |
| Hit@1 | 0.760000 |
| Hit@3 | 0.960000 |
| Hit@5 | 0.960000 |
| Recall@1 | 0.760000 |
| Recall@3 | 0.960000 |
| Recall@5 | 0.960000 |
| nDCG@5 | 0.875712 |
| Filter violations in top 5 | 0 |
| Answerable queries marked sufficient | 1.000000 |
| Strict empty-rank success@5 | 0.000000 |
| Safe refusal success@5 | 0.200000 |
| Process-inclusive latency p50 (ms) | 290.144 |
| Process-inclusive latency p95 (ms) | 676.535 |

## By category

| Category | Queries | MRR | Hit@1 | Hit@5 | Sufficient | Safe refusal |
|---|---:|---:|---:|---:|---:|---:|
| colloquial | 17 | 0.862745 | 0.764706 | 1.000000 | 1.000000 | 0.000000 |
| exact_article | 2 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |
| negation_exception | 3 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |
| no_answer | 10 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 0.200000 |
| number_normalization | 3 | 0.500000 | 0.333333 | 0.666667 | 1.000000 | 0.000000 |

## Interpretation and limits

- This query file and its labels were frozen before any acceptance
  retrieval run; ranks did not change the labels.
- The corpus is a small independently selected sample, not a
  statistically representative benchmark of all Chinese law.
- Latency includes one cold CLI process per query; it is not desktop
  steady-state P95.
- Strict empty-rank success requires no hits. Safe refusal instead
  requires evidence_status=insufficient, which blocks generation.
- Statute text and model weights remain external to this repository.
