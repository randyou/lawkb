# `china-laws` Frozen Acceptance Evaluation

Date: 2026-12-21
System: `hybrid_bge`
Corpus upstream revision(s): `5c7becc96df4c72597793ea5bbbdefda11626081`
Queries: `queries.jsonl` (45 frozen-acceptance rows)
Query file SHA-256: `5ba09f44f45bd307f5fc6c12d980aa82300504e61cfdc60410182597ee39f7eb`

## Index and configuration

- Imported documents: 15
- Imported blocks: 1269
- Active generation: `c3e70cfe-83b8-5744-8bac-644a0fe2b029`
- Embedding fingerprint: `BAAI/bge-small-zh-v1.5@1.0.0-qdrant-46fbe35f:fastembed-8.0.0-ort-dynamic-cpu:aa8a96c766c6:512`
- Tokenizer fingerprint: `fastembed-tokenizer-json:48cea5d44424912a:512`
- Local embedding pack enabled: true
- Query limit: 5; as-of: `2026-12-21`
- Authority policy: effective
- Hard filters: {"exclude_tags": ["us", "california", "foreign", "repealed", "historical"], "include_tags": ["cn"], "jurisdiction": "cn", "source_id": null}

## Overall

| Metric | Value |
|---|---:|
| MRR | 0.983333 |
| Hit@1 | 0.966667 |
| Hit@3 | 1.000000 |
| Hit@5 | 1.000000 |
| Recall@1 | 0.966667 |
| Recall@3 | 1.000000 |
| Recall@5 | 1.000000 |
| nDCG@5 | 0.987698 |
| Filter violations in top 5 | 0 |
| Answerable queries marked sufficient | 1.000000 |
| Strict empty-rank success@5 | 0.000000 |
| Safe refusal success@5 | 0.800000 |
| Process-inclusive latency p50 (ms) | 814.021 |
| Process-inclusive latency p95 (ms) | 1072.222 |

## By category

| Category | Queries | MRR | Hit@1 | Hit@5 | Sufficient | Safe refusal |
|---|---:|---:|---:|---:|---:|---:|
| colloquial | 15 | 0.966667 | 0.933333 | 1.000000 | 1.000000 | 0.000000 |
| exact_article | 15 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |
| no_answer | 15 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 0.800000 |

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
