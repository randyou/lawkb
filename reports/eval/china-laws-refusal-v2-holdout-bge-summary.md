# `china-laws` Frozen Acceptance Evaluation

Date: 2026-12-19  
System: `bge-v2`  
Corpus upstream revision(s): `5c7becc96df4c72597793ea5bbbdefda11626081`  
Queries: `queries.jsonl` (36 frozen-acceptance rows)
Query file SHA-256: `83da7aa51036bbf4a5b894a15514180551a8571fcd15f33c419a7771a3a2c753`

## Index and configuration

- Imported documents: 12
- Imported blocks: 1416
- Active generation: `4aa2656b-83e5-520e-a1c6-ec60e7999c61`
- Embedding fingerprint: `BAAI/bge-small-zh-v1.5@1.0.0-qdrant-46fbe35f:fastembed-8.0.0-ort-dynamic-cpu:aa8a96c766c6:512`
- Tokenizer fingerprint: `fastembed-tokenizer-json:48cea5d44424912a:512`
- Local embedding pack enabled: true
- Query limit: 5; as-of: `2026-12-18`
- Authority policy: effective
- Hard filters: {"exclude_tags": ["us", "california", "foreign", "repealed", "historical"], "include_tags": ["cn"], "jurisdiction": "cn", "source_id": null}

## Overall

| Metric | Value |
|---|---:|
| MRR | 0.888889 |
| Hit@1 | 0.791667 |
| Hit@3 | 1.000000 |
| Hit@5 | 1.000000 |
| Recall@1 | 0.791667 |
| Recall@3 | 1.000000 |
| Recall@5 | 1.000000 |
| nDCG@5 | 0.917655 |
| Filter violations in top 5 | 0 |
| Answerable queries marked sufficient | 1.000000 |
| Strict empty-rank success@5 | 0.000000 |
| Safe refusal success@5 | 1.000000 |
| Process-inclusive latency p50 (ms) | 3796.943 |
| Process-inclusive latency p95 (ms) | 3973.999 |

## By category

| Category | Queries | MRR | Hit@1 | Hit@5 | Sufficient | Safe refusal |
|---|---:|---:|---:|---:|---:|---:|
| colloquial | 19 | 0.859649 | 0.736842 | 1.000000 | 1.000000 | 0.000000 |
| exact_article | 4 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |
| no_answer | 12 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| number_normalization | 1 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |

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
