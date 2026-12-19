# `china-laws` Frozen Acceptance Evaluation

Date: 2026-12-19  
System: `rank_v1_hash`  
Corpus upstream revision(s): `2b6c33a75773795d9f6201bb90894bdbce1d872e`  
Queries: `queries.jsonl` (40 frozen-acceptance rows)
Query file SHA-256: `2e8392b8cd50583c1dec883e65f270aef3841c407c84404254ad931907771519`

## Index and configuration

- Imported documents: 8
- Imported blocks: 1670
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
| MRR | 0.811111 |
| Hit@1 | 0.766667 |
| Hit@3 | 0.866667 |
| Hit@5 | 0.866667 |
| Recall@1 | 0.766667 |
| Recall@3 | 0.866667 |
| Recall@5 | 0.866667 |
| nDCG@5 | 0.825395 |
| Filter violations in top 5 | 0 |
| Answerable queries marked sufficient | 0.933333 |
| Strict empty-rank success@5 | 0.000000 |
| Safe refusal success@5 | 0.800000 |
| Process-inclusive latency p50 (ms) | 241.537 |
| Process-inclusive latency p95 (ms) | 282.673 |

## By category

| Category | Queries | MRR | Hit@1 | Hit@5 | Sufficient | Safe refusal |
|---|---:|---:|---:|---:|---:|---:|
| colloquial | 24 | 0.784722 | 0.750000 | 0.833333 | 0.916667 | 0.000000 |
| exact_article | 3 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |
| no_answer | 10 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 0.800000 |
| number_normalization | 3 | 0.833333 | 0.666667 | 1.000000 | 1.000000 | 0.000000 |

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
