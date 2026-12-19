# `china-laws` Real-Corpus Development Smoke

Date: 2026-12-19  
System: `hash-v2`  
Corpus upstream revision(s): `5c7becc96df4c72597793ea5bbbdefda11626081`  
Queries: `queries.jsonl` (12 development-smoke rows)
Query file SHA-256: `1536c3d4c9c977c06ff5026becc9bce10f45471eee15014dff610ff7e04ab7e8`

## Index and configuration

- Imported documents: 4
- Imported blocks: 1834
- Active generation: `7491733c-92d1-5218-938b-788742ea274b`
- Embedding fingerprint: `local-hash-char-ngram-v1:256`
- Tokenizer fingerprint: `ngram-v1`
- Local embedding pack enabled: false
- Query limit: 5; as-of: `2026-12-18`
- Authority policy: effective
- Hard filters: {"exclude_tags": ["us", "california", "foreign", "repealed", "historical"], "include_tags": ["cn"], "jurisdiction": "cn", "source_id": null}

## Overall

| Metric | Value |
|---|---:|
| MRR | 0.000000 |
| Hit@1 | 0.000000 |
| Hit@3 | 0.000000 |
| Hit@5 | 0.000000 |
| Recall@1 | 0.000000 |
| Recall@3 | 0.000000 |
| Recall@5 | 0.000000 |
| nDCG@5 | 0.000000 |
| Filter violations in top 5 | 0 |
| Answerable queries marked sufficient | 0.000000 |
| Strict empty-rank success@5 | 0.000000 |
| Safe refusal success@5 | 1.000000 |
| Process-inclusive latency p50 (ms) | 231.346 |
| Process-inclusive latency p95 (ms) | 281.591 |

## By category

| Category | Queries | MRR | Hit@1 | Hit@5 | Sufficient | Safe refusal |
|---|---:|---:|---:|---:|---:|---:|
| fabricated_law | 4 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| generic | 2 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| jurisdiction | 2 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| missing_article | 2 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |
| no_answer | 2 | 0.000000 | 0.000000 | 0.000000 | 0.000000 | 1.000000 |

## Interpretation and limits

- All rows in this file are development-smoke tuning rows. They are
  not a frozen acceptance set and do not establish release quality.
- The corpus is a small four-law sample chosen for rapid integration
  feedback, not a statistically representative legal benchmark.
- Latency includes one cold CLI process per query. This is useful for
  reproducible smoke comparisons but is not desktop steady-state P95.
- Strict empty-rank success requires the system to return no hits.
  Safe refusal success instead requires evidence_status=insufficient,
  which is the condition that blocks generation; both are reported.
- Statute text and model weights are external to this repository. Metric
  labels and expected article keys were authored for this smoke set.
