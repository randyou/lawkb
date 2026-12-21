# `china-laws` Frozen Acceptance Evaluation

Date: 2026-12-21
System: `hybrid_bge`
Corpus upstream revision(s): `5c7becc96df4c72597793ea5bbbdefda11626081`
Queries: `queries.jsonl` (48 frozen-acceptance rows)
Query file SHA-256: `7e991d9f69effb79d8dba4f4d3b2fae6100727c19b76742015c81d403e0e00b1`

## Index and configuration

- Imported documents: 16
- Imported blocks: 1118
- Active generation: `1daeeb27-1537-5a22-a033-aa84c4d99e95`
- Embedding fingerprint: `BAAI/bge-small-zh-v1.5@1.0.0-qdrant-46fbe35f:fastembed-8.0.0-ort-dynamic-cpu:aa8a96c766c6:512`
- Tokenizer fingerprint: `fastembed-tokenizer-json:48cea5d44424912a:512`
- Local embedding pack enabled: true
- Query limit: 5; as-of: `2026-12-21`
- Authority policy: effective
- Hard filters: {"exclude_tags": ["us", "california", "foreign", "repealed", "historical"], "include_tags": ["cn"], "jurisdiction": "cn", "source_id": null}

## Overall

| Metric | Value |
|---|---:|
| MRR | 0.929688 |
| Hit@1 | 0.875000 |
| Hit@3 | 0.968750 |
| Hit@5 | 1.000000 |
| Recall@1 | 0.875000 |
| Recall@3 | 0.968750 |
| Recall@5 | 1.000000 |
| nDCG@5 | 0.947608 |
| Filter violations in top 5 | 0 |
| Answerable queries marked sufficient | 0.968750 |
| Strict empty-rank success@5 | 0.000000 |
| Safe refusal success@5 | 1.000000 |
| Process-inclusive latency p50 (ms) | 732.466 |
| Process-inclusive latency p95 (ms) | 912.305 |

## By category

| Category | Queries | MRR | Hit@1 | Hit@5 | Sufficient | Safe refusal |
|---|---:|---:|---:|---:|---:|---:|
| colloquial | 32 | 0.929688 | 0.875000 | 1.000000 | 0.968750 | 0.000000 |
| no_answer | 16 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |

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
