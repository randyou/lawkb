# `china-laws` Real-Corpus Development Smoke — Hash vs BGE

Date: 2026-12-19  
Upstream revision: `5c7becc96df4c72597793ea5bbbdefda11626081`  
Runner: `tools/run_real_corpus_eval.py` → real CLI + managed worker + LanceDB  
Query set: `tests/fixtures/china-laws-eval-v1/queries.jsonl`

## Scope

This is a small **development smoke**, not a release acceptance set.
Four national laws were prepared outside Git:

- 中华人民共和国个人信息保护法
- 中华人民共和国劳动合同法
- 中华人民共和国专利法
- 中华人民共和国民法典

They produced 1,834 blocks. All 12 queries are marked `tuning`; 11 are
answerable and one is explicitly unanswerable. Queries carry explicit
`jurisdiction=cn` and `cn` tag filters plus excluded foreign/repealed tags,
effective-only authority filtering, and `as_of=2026-12-18`.

Neither statute text nor model weights are committed. The result files contain
IDs, document paths, article keys, and tags only.

## Overall comparison

| Metric | Hash baseline | BGE small zh v1.5 | Delta |
|---|---:|---:|---:|
| MRR | `0.818182` | `0.939394` | `+0.121212` |
| Hit@1 | `0.818182` | `0.909091` | `+0.090909` |
| Hit@3 | `0.818182` | `1.000000` | `+0.181818` |
| Hit@5 | `0.818182` | `1.000000` | `+0.181818` |
| Recall@5 | `0.818182` | `1.000000` | `+0.181818` |
| nDCG@5 | `0.818182` | `0.954545` | `+0.136363` |
| Filter violations in top 5 | `0` | `0` | `0` |
| Unanswerable-query success@5 | `0.000000` | `0.000000` | `0` |
| Process-inclusive latency p50 | `241.075 ms` | `3848.368 ms` | `+3607.293 ms` |
| Process-inclusive latency p95 | `296.655 ms` | `4186.149 ms` | `+3889.494 ms` |

The BGE generation fingerprint was:

`BAAI/bge-small-zh-v1.5@1.0.0-qdrant-46fbe35f:fastembed-8.0.0-ort-dynamic-cpu:aa8a96c766c6:512`

The hash baseline generation fingerprint was:

`local-hash-char-ngram-v1:256`

## Query-level observations

- Exact Chinese article queries and the normalized Arabic article-number query
  were rank 1 in both systems.
- `q-smoke-labor-notice-paraphrase` (colloquial resignation notice) was absent
  from the hash top 5 and reached rank 3 with BGE. It still did not reach top 1.
- `q-smoke-civil-privacy-paraphrase` was absent from the hash top 5 and reached
  rank 1 with BGE.
- The unanswerable Mars query returned five hits under both systems. The
  existing evidence-status gate is not a calibrated retrieval-level refusal
  threshold.
- All returned hits satisfied the hard jurisdiction/tag filters.

## Interpretation and limits

- The gain is promising for the selected smoke cases, but the corpus and query
  set are too small and author-selected to establish general legal retrieval
  quality or release acceptance.
- The latency row is process-inclusive: every CLI query is a cold process and
  reloads the local model/runtime. It is not desktop steady-state latency.
- The hash baseline still has zero-download, zero-native-runtime value as a
  fallback; the BGE pack is opt-in.
- No tuning was performed on this smoke set after observing its metrics. A
  larger independently reviewed corpus and query split are still required.

## Artifacts

- `china-laws-development-smoke-hash.jsonl`
- `china-laws-development-smoke-hash-report.json`
- `china-laws-development-smoke-hash-summary.md`
- `china-laws-development-smoke-bge.jsonl`
- `china-laws-development-smoke-bge-report.json`
- `china-laws-development-smoke-bge-summary.md`
