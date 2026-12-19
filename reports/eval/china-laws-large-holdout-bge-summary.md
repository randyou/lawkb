# `china-laws` Frozen Acceptance Evaluation

Date: 2026-12-19  
System: `hybrid_bge`  
Corpus upstream revision(s): `5c7becc96df4c72597793ea5bbbdefda11626081`  
Queries: `queries.jsonl` (35 frozen-acceptance rows)
Query file SHA-256: `cb6d0fdce605fbb0985021296e11dc3ae1075682749c5f8624858fc673017f94`

## Index and configuration

- Imported documents: 10
- Imported blocks: 2293
- Active generation: `1f741a15-1b45-523b-8cd8-ea4cc0718139`
- Embedding fingerprint: `BAAI/bge-small-zh-v1.5@1.0.0-qdrant-46fbe35f:fastembed-8.0.0-ort-dynamic-cpu:aa8a96c766c6:512`
- Tokenizer fingerprint: `fastembed-tokenizer-json:48cea5d44424912a:512`
- Local embedding pack enabled: true
- Query limit: 5; as-of: `2026-12-18`
- Authority policy: effective
- Hard filters: {"exclude_tags": ["us", "california", "foreign", "repealed", "historical"], "include_tags": ["cn"], "jurisdiction": "cn", "source_id": null}

## Overall

| Metric | Value |
|---|---:|
| MRR | 0.853333 |
| Hit@1 | 0.720000 |
| Hit@3 | 1.000000 |
| Hit@5 | 1.000000 |
| Recall@1 | 0.720000 |
| Recall@3 | 1.000000 |
| Recall@5 | 1.000000 |
| nDCG@5 | 0.891423 |
| Filter violations in top 5 | 0 |
| Answerable queries marked sufficient | 1.000000 |
| Strict empty-rank success@5 | 0.000000 |
| Safe refusal success@5 | 0.500000 |
| Process-inclusive latency p50 (ms) | 4077.160 |
| Process-inclusive latency p95 (ms) | 8256.527 |

## By category

| Category | Queries | MRR | Hit@1 | Hit@5 | Sufficient | Safe refusal |
|---|---:|---:|---:|---:|---:|---:|
| colloquial | 17 | 0.813725 | 0.647059 | 1.000000 | 1.000000 | 0.000000 |
| exact_article | 2 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |
| negation_exception | 3 | 0.833333 | 0.666667 | 1.000000 | 1.000000 | 0.000000 |
| no_answer | 10 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 0.500000 |
| number_normalization | 3 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |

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
