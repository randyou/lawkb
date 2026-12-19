# Release-profile persistent-worker BGE retrieval benchmark

Date: 2026-12-19  
Source revision at execution: `eec8db8a1c0baea06664394b026d3b26cf535013`  
Platform: Windows 11 build 26100, x86_64 GNU Rust toolchain  
CPU: Intel Core i9-12900H, 14 cores / 20 logical processors  
Memory: 15.75 GiB installed

## Scope

This is the release-profile counterpart to the earlier debug-worker
[`desktop-steady-bge.md`](desktop-steady-bge.md) baseline. It measures the
desktop application facade with one `KbApp` keeping one release-profile
`WorkerEmbedding` and one loaded BGE worker across import, cold indexing,
warm-up, and all measured queries.

It does not measure GPUI rendering, remote question embedding, generated-answer
latency, process memory high-water marks, GPU execution providers, or
macOS/Linux results.

## Build and configuration

The measured binaries were built with:

```powershell
cargo build --release --locked -p lawkb-worker --features fastembed-embeddings
cargo build --release --locked -p lawkb-app --example retrieval_latency
```

- Worker: release profile, `fastembed-embeddings`, 12,512,510 bytes, SHA-256
  `4a042e8519cee14f0b8175c7f3753823ce8748e70c1d6f21baeb0138f749f1d7`;
- Benchmark example: release profile, 390,579,100 bytes, SHA-256
  `9eea0e9f4e8b5e840b334fe751ea67a7c9fbb4d8b3a2af702bc9904151d4a53b`;
- Corpus: five effective national laws, 465 parsed blocks;
- Queries: 16 frozen acceptance queries, `limit=5`, `as-of=2026-12-18`;
- Iterations: 10 full query passes after two warm-up passes, 160 warm samples
  per run;
- Fresh benchmark workspace for each of three independent cold-start runs;
- Model: `BAAI/bge-small-zh-v1.5`, 512 dimensions, `model.onnx` SHA-256
  `1294ea4b6331115a353d81f96b85e8c8d7fdcc284453d5b2fab5b016230aad38`;
- Runtime: ONNX Runtime 1.31.0 CPU provider, DLL SHA-256
  `0c42dc4e278f0968fdf9ebf1b1e54a74c657a9942e70803e453c91993451cf4c`;
- Embedding fingerprint:
  `BAAI/bge-small-zh-v1.5@1.0.0-qdrant-46fbe35f:fastembed-8.0.0-ort-dynamic-cpu:aa8a96c766c6:512`;
- Tokenizer fingerprint: `fastembed-tokenizer-json:48cea5d44424912a:512`.

## Results

All timings are milliseconds unless stated otherwise.

| Measurement | Run 1 | Run 2 | Run 3 | Median |
|---|---:|---:|---:|---:|
| Open workspace and spawn embedding worker | 2061.631 | 170.964 | 191.356 | 191.356 |
| Import five documents through managed parser | 161.799 | 96.700 | 114.306 | 114.306 |
| Cold BGE index build for 465 blocks | 26905.871 | 19238.232 | 17188.776 | 19238.232 |
| First query after index build | 118.182 | 544.413 | 74.222 | 118.182 |
| Two warm-up passes (32 queries) | 6211.950 | 5043.691 | 4127.288 | 5043.691 |
| Warm p50 | 116.328 | 111.877 | 122.525 | 116.328 |
| Warm p95 | 479.362 | 314.224 | 237.680 | 314.224 |
| Warm p99 | 696.880 | 441.241 | 374.169 | 441.241 |
| Warm minimum / maximum | 56.493 / 803.013 | 58.018 / 539.457 | 44.680 / 380.751 | 56.493 / 539.457 |
| Workspace size | 6,454,092 B | 6,454,093 B | 6,454,093 B | 6,454,093 B |
| Index size | 1,467,701 B | 1,467,702 B | 1,467,702 B | 1,467,702 B |
| Hits over measured passes | 800 | 800 | 800 | 800 |
| Sufficient / insufficient outcomes | 120 / 40 | 120 / 40 | 120 / 40 | 120 / 40 |

The machine-readable result is
`reports/acceptance/desktop-steady-bge-release.json`. Its summary uses the
median and range of the three per-run metrics; it does not pool the 480 warm
samples.

## Interpretation and limits

- Across three independent cold-start runs, the median per-run warm p50 / p95 /
  p99 was `116.3 / 314.2 / 441.2 ms`. The corresponding across-run ranges were
  `111.9-122.5 / 237.7-479.4 / 374.2-696.9 ms`; run 1 had the slowest cold
  index and warm tail, so the best run should not be reported as the headline.
- Against the debug baseline (`p50 239.1 ms`, `p95 366.4 ms`, `p99 421.7 ms`),
  the release median p50 was 51% lower and median p95 was 14% lower, while
  median p99 was 5% higher. The tail measurements overlap and are sensitive to
  host activity; this run does not establish a release p99 win.
- The measured warm path includes query embedding, BM25, dense retrieval, RRF
  fusion, SQLite canonical block resolution, and result construction.
- All three runs produced generation
  `9dd61c1a-2273-58a2-9e91-d497912be7b0`, identical model/tokenizer
  fingerprints, 800 hits, and `120/40` sufficient/insufficient outcomes.
- This is one Windows x86_64 machine and a five-law, 465-block corpus. RAM,
  larger-corpus scaling, concurrent GPUI activity, GPU providers,
  macOS/Linux, signing, and clean-machine packaged execution remain separate
  acceptance work.
