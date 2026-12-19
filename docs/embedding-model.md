# Offline embedding model packs

`lawkb` keeps the deterministic `local-hash-char-ngram-v1` embedder as a
no-download, no-native-library baseline. A production semantic embedder is
opt-in and uses a verified local model pack; model weights are never downloaded
implicitly during import, indexing, or search.

## Selected Chinese embedding baseline

The first production candidate is:

- Base model: `BAAI/bge-small-zh-v1.5`, MIT licensed by BAAI.
- Pinned ONNX conversion: `Qdrant/bge-small-zh-v1.5`, MIT licensed, revision
  `46fbe35fd4374a00fee7de77dfddaeb6dd6a2c59`.
- Output: 512-dimensional sentence vector, CLS pooling, L2 normalized.
- Input limit: 512 tokens.
- Rust runtime: `fastembed 8.0.0` with `ort 2.0.0-rc.15` dynamic loading and
  ONNX Runtime 1.31.0, CPU execution provider.

The model and conversion are not stored in this repository. A pack prepared
from that pinned conversion uses this local layout:

```text
model-pack/
  embedding-pack.json
  model.onnx
  config.json
  special_tokens_map.json
  tokenizer.json
  tokenizer_config.json
```

The 2026-12-19 real-worker smoke, timings, hashes, and remaining limits are in
[the local embedding smoke report](../reports/acceptance/real-embedding-smoke.md).

`embedding-pack.json` records:

- manifest format version;
- stable model ID and version;
- vector dimension and maximum input tokens;
- preprocessing and runtime identifiers;
- license;
- every artifact's relative path, byte size, and SHA-256.

The manifest reader rejects missing or symlinked manifest files, missing or
symlinked artifacts, path traversal, wrong sizes or hashes, duplicate paths,
incomplete metadata, zero dimensions, and any pack missing one of the five
required model/tokenizer files.

Example identity for the selected baseline:

```json
{
  "format_version": 1,
  "id": "BAAI/bge-small-zh-v1.5",
  "version": "1.0.0-qdrant-46fbe35f",
  "dimension": 512,
  "max_input_tokens": 512,
  "preprocessing": "cls-normalized-v1",
  "query_prefix": "为这个句子生成表示以用于检索相关文章：",
  "runtime": "fastembed-8.0.0-ort-dynamic-cpu",
  "license": "MIT",
  "files": [
    {
      "path": "model.onnx",
      "sha256": "<sha256 of the pinned ONNX bytes>",
      "size": 94781076
    }
  ]
}
```

The actual manifest must list all five files. For the pinned revision above,
the ONNX file SHA-256 is
`1294ea4b6331115a353d81f96b85e8c8d7fdcc284453d5b2fab5b016230aad38`.
The optional `query_prefix` is applied only to query embeddings, not passage
embeddings; it is covered by the manifest hash and pack fingerprint.

## Evidence threshold

The pinned BGE Chinese pack is the only pack currently calibrated for
answerable evidence. In hybrid mode, evidence is sufficient for an exact
match, a nearest dense neighbour at cosine similarity `0.605` or above, or a
candidate with the calibrated strong-textual-overlap signal described in
[evidence-calibration.md](evidence-calibration.md). Raw n-gram FTS rank alone
does not grant answer permission to a calibrated hybrid result. Lexical-only
fallback and uncalibrated models keep the exact/lexical gate. See
[evidence-calibration.md](evidence-calibration.md) for tuning/development
calibration and the independent real-law holdout. Because the textual
fallback was expanded after the first synthetic acceptance result, that
synthetic rerun is exploratory rather than a clean holdout. The separately
frozen five-law real holdout was run once under the final rule: BGE reached
answerable sufficient `12/12`, safe refusal `4/4`, MRR `0.958333`, and Hit@5
`1.0`; hash reached `12/12` answerable and `3/4` safe refusal. These small
samples do not establish release-quality rates or Q&A.

Thresholds, margins, and tuning lexicons are app-owned runtime values in
[`config/evidence-policy.json`](../config/evidence-policy.json), loaded from
the package without recompilation. JSON overrides select a numeric threshold
only for the named calibrated embedding model; the hash embedding remains
uncalibrated regardless of configuration. See
[evidence-policy-config.md](evidence-policy-config.md).

## Build and runtime boundary

The ONNX model executes only inside `lawkb-worker`. The default workspace and
release do not compile `fastembed` or link ONNX Runtime into the CLI/desktop
process. Build the opt-in worker:

```powershell
cargo build -p lawkb-worker --features fastembed-embeddings
cargo build -p lawkb-cli
```

Because this build uses ORT dynamic loading, install the official Microsoft
ONNX Runtime 1.31.0 runtime library separately. Put `onnxruntime.dll` beside
`lawkb-worker.exe` (or set `ORT_DYLIB_PATH` to its absolute path) before
starting the worker.

Keep the feature-enabled worker when invoking the CLI. On Windows the
packaging script performs these two builds separately when
`-EmbeddingPack` is supplied, so the packaged worker cannot be replaced by a
non-fastembed build.

Enable the verified pack explicitly:

```powershell
lawkb-cli.exe --workspace .\data `
  --embedding-pack D:\LegalModels\bge-small-zh-v1.5 `
  index rebuild

lawkb-cli.exe --workspace .\data index status
lawkb-cli.exe --workspace .\data search "劳动合同解除通知期" --json
```

The equivalent environment-only setting for CLI or desktop is:

```powershell
$env:LAWKB_EMBEDDING_PACK = "D:\LegalModels\bge-small-zh-v1.5"
```

`--embedding-pack` takes precedence over the environment variable. The
packaged CLI and desktop also look for `models/embedding/embedding-pack.json`
beside their package root and discover a verified bundled pack automatically;
explicit arguments and the environment variable take precedence over that
app resource.

## Persistent-worker benchmark

The reusable example keeps one `KbApp`, one loaded worker, and one ONNX session
for the full benchmark instead of paying CLI/model cold-start cost per query:

```powershell
$env:LAWKB_WORKER_BIN = "D:\path\to\fastembed-enabled\lawkb-worker.exe"
$env:ORT_DYLIB_PATH = "D:\path\to\onnxruntime.dll"
cargo run -p lawkb-app --example retrieval_latency -- `
  --workspace .tmp\steady-benchmark `
  --docs D:\LegalCorpora\sample\markdown `
  --queries tests\fixtures\china-laws-acceptance-v1\queries.jsonl `
  --embedding-pack D:\LegalModels\bge-small-zh-v1.5 `
  --iterations 10 --warmup-passes 2 --limit 5 `
  --as-of 2026-12-18
```

The command requires a fresh workspace and prints a JSON report containing
cold open/import/index timings, first-query and warm p50/p95/p99 latency,
workspace/index size, model fingerprints, and evidence-status counts. The
2026-12-19 Windows release-profile result (three runs, 160 warm samples each;
median per-run `p50 116 ms`, `p95 314 ms`, `p99 441 ms`, with observed tail
variance) is recorded in
[desktop-steady-bge-release.md](../reports/acceptance/desktop-steady-bge-release.md).
The earlier debug-profile baseline is retained in
[desktop-steady-bge.md](../reports/acceptance/desktop-steady-bge.md).

The BM25 branch expands established Chinese legal abbreviations and phrasing
while retaining the original query, for example `电商` → `电子商务`,
`兴趣推荐` → `兴趣爱好 消费习惯`, and `非个性化选项` → `不针对其个人特征的选项`.
It also appends statutory list wording for generic enumeration questions:
`哪些情形` / `哪些情况` / `何种情形` → `有下列情形之一`, and `哪些行为` →
`有下列行为之一`. Dense query embedding is unchanged. This keeps a
semantically correct dense neighbour from being pushed below a merely
word-overlapping statute by lexical rank fusion.

The alias design raised the old five-law post-change BGE MRR to `1.0`, but
the newer eight-law ranking holdout exposed paraphrased-law ranking and
impossible-scenario gaps; see
[`ranking-regression-v1-summary.md`](../reports/eval/ranking-regression-v1-summary.md).
After adding the enumeration phrases and the refusal-v3 impossible-scenario
guard, the untouched generalization holdout reached:

| Metric | Hash | BGE |
|---|---:|---:|
| MRR | 0.916667 | 0.972222 |
| Hit@1 | 0.875000 | 0.958333 |
| Hit@5 | 1.000000 | 1.000000 |
| nDCG@5 | 0.937500 | 0.979167 |

The fixture is a project-authored 34-query, eight-law smoke holdout; its
single enumeration query means the lexical expansion's broad generalization
is not yet established. Development and post-change regression details are in
[`refusal-v3-generalization-summary.md`](../reports/eval/refusal-v3-generalization-summary.md).

## Worker behavior and limits

- The app sends at most 32 input texts per worker job and batches them for
  `fastembed`; the worker protocol accepts at most 512 texts, 8 MiB of input,
  and a batch size of 1–128.
- The worker verifies the pack once when it first loads that model root, then
  keeps the loaded ONNX session in memory for later batches and queries. Keep a
  pack directory immutable while a worker process is using it.
- Vector count, dimension, finiteness, model identity, embedding fingerprint,
  and pack fingerprint are checked before vectors enter an index generation.
- Generation identity includes the model identity, dimension, runtime, pack
  hash prefix, and tokenizer fingerprint. Switching model packs therefore
  plans a different generation instead of silently mixing vector spaces.
- If no pack is configured, `local-hash-char-ngram-v1` remains the default. If
  a configured model is unavailable during search, or its identity/tokenizer
  differs from the active generation, search never sends a mismatched vector
  to LanceDB: it degrades explicitly to lexical-only with a notice. A failed
  index build stays `pending` instead of publishing a partial or mixed
  generation.

## Remaining validation gates

Windows debug- and release-profile persistent-worker latency and disk
measurements are captured above, but the selected pack still needs RAM
measurements and repeatable Windows/macOS/Linux results. The release run also
shows meaningful p95/p99 variance on one host, so those tails are not a
cross-platform guarantee. GPU execution providers, model download automation,
model redistribution notices, and final model packaging remain separate work;
no model weights are bundled by this repository.

