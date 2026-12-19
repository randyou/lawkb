# Debug-profile persistent-worker BGE retrieval benchmark

Date: 2026-12-19  
Platform: Windows 11 (build 26100), x86_64 GNU Rust toolchain  
CPU: Intel Core i9-12900H, 14 cores / 20 logical processors  
Memory: 15.7 GiB installed

## Scope

This benchmark measures the warm in-process retrieval path used by the desktop
application facade: one `KbApp` keeps one `WorkerEmbedding` and one loaded BGE
worker for import, indexing, warm-up, and all measured queries. It is the
historical debug-profile baseline and remains closer to desktop steady state
than the CLI evaluation, which starts a new process and reloads the model for
every query. The release-profile benchmark is archived separately in
[`desktop-steady-bge-release.md`](desktop-steady-bge-release.md).

It does not measure GPUI rendering, embedding a user question through a remote
LLM, or generated-answer latency.

## Configuration

- Corpus: five effective national laws, 465 parsed blocks;
- Queries: 16 frozen acceptance queries, limit 5;
- Iterations: 10 full query passes after two warm-up passes;
- Warm samples: 160;
- Model: `BAAI/bge-small-zh-v1.5`, 512 dimensions;
- Embedding fingerprint:
  `BAAI/bge-small-zh-v1.5@1.0.0-qdrant-46fbe35f:fastembed-8.0.0-ort-dynamic-cpu:aa8a96c766c6:512`;
- Tokenizer: `fastembed-tokenizer-json:48cea5d44424912a:512`;
- Runtime: debug benchmark executable, managed worker built with
  `fastembed-embeddings`, ONNX Runtime 1.31.0 CPU provider.

## Results

| Measurement | Value |
|---|---:|
| Open workspace and spawn embedding worker | 1326.402 ms |
| Import five documents through managed parser | 112.402 ms |
| Cold BGE index build for 465 blocks | 17160.630 ms |
| First query after index build | 333.309 ms |
| Two warm-up passes (32 queries) | 10345.454 ms |
| Warm p50 | 239.127 ms |
| Warm p95 | 366.421 ms |
| Warm p99 | 421.728 ms |
| Warm minimum / maximum | 110.231 / 504.316 ms |
| Workspace size | 6,454,093 bytes |
| Index size | 1,467,702 bytes |
| Hits over measured passes | 800 |
| Sufficient / insufficient outcomes | 120 / 40 |

The result file is `reports/acceptance/desktop-steady-bge.json`.

## Interpretation and limits

- Warm p95 `366 ms` is about one tenth of the CLI cold-start acceptance p95
  (`3.91 s`) on the same machine, confirming that persistent worker/model reuse
  removes most process and model-load overhead.
- The measured path still includes query embedding, BM25, dense retrieval,
  RRF fusion, SQLite canonical block resolution, and result construction.
- Both the benchmark executable and managed worker used the debug profile for
  this historical baseline. See the
  [release-profile report](desktop-steady-bge-release.md) for the optimized
  build and its observed run-to-run variance.
- GPU providers, macOS/Linux measurements, memory high-water marks, and a
  full GPUI interaction benchmark remain outstanding.
- Five laws are a small sample; larger corpus scaling and concurrent UI
  activity are not covered by this measurement.
