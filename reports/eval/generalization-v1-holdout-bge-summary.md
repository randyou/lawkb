# `china-laws` Frozen Acceptance Evaluation

Date: 2026-12-19
System: `bge-v3`
Corpus upstream revision(s): `2b6c33a75773795d9f6201bb90894bdbce1d872e`
Queries: `queries.jsonl` (34 frozen-acceptance rows)
Query file SHA-256: `738c54e4fd5947791e596dceafaa08dc28c74eb13b4f5f10796d13f769b93213`

## Index and configuration

- Imported documents: 8
- Imported blocks: 672
- Active generation: `cd3cd61b-abb6-5746-b303-9830ab16b239`
- Embedding fingerprint: `BAAI/bge-small-zh-v1.5@1.0.0-qdrant-46fbe35f:fastembed-8.0.0-ort-dynamic-cpu:aa8a96c766c6:512`
- Tokenizer fingerprint: `fastembed-tokenizer-json:48cea5d44424912a:512`
- Local embedding pack enabled: true
- Query limit: 5; as-of: `2026-12-18`
- Authority policy: effective
- Hard filters: {"exclude_tags": ["us", "california", "foreign", "repealed", "historical"], "include_tags": ["cn"], "jurisdiction": "cn", "source_id": null}

## Overall

| Metric | Value |
|---|---:|
| MRR | 0.972222 |
| Hit@1 | 0.958333 |
| Hit@3 | 1.000000 |
| Hit@5 | 1.000000 |
| Recall@1 | 0.958333 |
| Recall@3 | 1.000000 |
| Recall@5 | 1.000000 |
| nDCG@5 | 0.979167 |
| Filter violations in top 5 | 0 |
| Answerable queries marked sufficient | 1.000000 |
| Strict empty-rank success@5 | 0.000000 |
| Safe refusal success@5 | 1.000000 |
| Process-inclusive latency p50 (ms) | 2376.558 |
| Process-inclusive latency p95 (ms) | 2601.927 |

## By category

| Category | Queries | MRR | Hit@1 | Hit@5 | Sufficient | Safe refusal |
|---|---:|---:|---:|---:|---:|---:|
| colloquial | 10 | 0.933333 | 0.900000 | 1.000000 | 1.000000 | 0.000000 |
| enumeration | 1 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |
| exact_article | 8 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |
| fabricated_law | 1 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| fictional_scenario | 5 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| generic | 2 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| jurisdiction | 1 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| missing_article | 1 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| negation_exception | 3 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |
| number_normalization | 2 | 1.000000 | 1.000000 | 1.000000 | 1.000000 | 0.000000 |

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
