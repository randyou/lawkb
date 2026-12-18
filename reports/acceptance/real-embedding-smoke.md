# Real local embedding worker acceptance smoke

Date: 2026-12-19
Platform: Windows, Rust GNU host (`x86_64-pc-windows-gnu`)
Branch: `feature/real-embedding-worker`

## Result

Passed for a real local Chinese semantic-embedding vertical slice. The default
CLI linked no ONNX Runtime dependency; an opt-in worker build loaded a pinned,
hash-verified BGE model pack through dynamic ONNX Runtime, embedded passages in
a batch, built and published a 512-dimensional LanceDB generation, and executed
hybrid queries through the same model identity.

This establishes the runtime and integration path for `VAL-03` / `ING-03`. It
does not close either node: acceptance-split quality, realistic legal-corpus
recall, cross-platform runtime packaging, and P95 measurements remain open.

## Pinned model package

The package was staged outside Git under `.tmp` and was not committed:

| Field | Value |
|---|---|
| Base model | `BAAI/bge-small-zh-v1.5` (MIT) |
| ONNX conversion | `Qdrant/bge-small-zh-v1.5` (MIT) |
| Conversion revision | `46fbe35fd4374a00fee7de77dfddaeb6dd6a2c59` |
| Vector | 512 dimensions, CLS pooling, L2 normalized |
| Query prefix | `为这个句子生成表示以用于检索相关文章：` |
| Input limit | 512 tokens |
| Runtime | `fastembed 8.0.0`, `ort 2.0.0-rc.15`, ONNX Runtime 1.31.0 CPU |

Artifact sizes and SHA-256:

| File | Bytes | SHA-256 |
|---|---:|---|
| `model.onnx` | 94781076 | `1294ea4b6331115a353d81f96b85e8c8d7fdcc284453d5b2fab5b016230aad38` |
| `config.json` | 739 | `9088751d39abbf86ec3d19ffca92ad62ad19075f7e59712e6c71217fa125d1d3` |
| `tokenizer.json` | 439125 | `48cea5d44424912a6fd1ea647bf4fe50b55ab8b1e5879c3275f80e339e8fae26` |
| `tokenizer_config.json` | 367 | `e6f3b96db926a37d4039995fbf5ad17de158dfb8f6343d607e4dbaad18d75f5a` |
| `special_tokens_map.json` | 125 | `b6d346be366a7d1d48332dbc9fdf3bf8960b5d879522b7799ddba59e76237ee3` |

The sidecar `embedding-pack.json` declares those exact hashes/sizes and the
query prefix. The prefix is applied only to queries; passages are embedded
without it.

## Build and boundary evidence

Commands:

```powershell
cargo build -p lawkb-worker --features fastembed-embeddings
cargo build -p lawkb-cli
```

- The worker build links the optional `fastembed`/ORT adapter.
- The normal `lawkb-cli` build does not link ONNX Runtime or include model
  weights in the repository.
- ORT dynamic loading reads the official ONNX Runtime 1.31.0
  `onnxruntime.dll` via `ORT_DYLIB_PATH` during this smoke.
- `tools/check_dependency_directions.py` reports valid architecture
  directions.

## End-to-end synthetic smoke

Three self-authored Markdown laws with eight parsed blocks were imported via
`import-corpus` in one batch. Observed:

- exit code `0`, three imported, zero failed, eight blocks created;
- one generation published: `f1b9dd57-b5bd-5728-9070-06751e476900`;
- active index status:

```json
{
  "embedding_fingerprint": "BAAI/bge-small-zh-v1.5@1.0.0-qdrant-46fbe35f:fastembed-8.0.0-ort-dynamic-cpu:aa8a96c766c6:512",
  "tokenizer_fingerprint": "fastembed-tokenizer-json:48cea5d44424912a:512"
}
```

Two paraphrase queries were run through the packaged worker:

| Query | Mode | Evidence | Top dense rank | Top hit |
|---|---|---|---:|---|
| 离职之前最少要提前多少天通知单位 | hybrid | insufficient | 1 | 劳动合同解除，提前三十日书面通知 |
| 敏感资料必须经过本人明确答应才能处理吗 | hybrid | insufficient | 1 | 敏感个人信息单独同意 |

Both queries had no lexical rank, so the relevant clause was reached by the
real BGE dense arm. They correctly remain `insufficient` under the existing
evidence gate because dense-only neighbours are not sufficient legal evidence.

On this development machine, cold CLI import/index with three documents took
about 4.6 seconds, and each cold CLI query about 3.5 seconds including model
load. The worker caches the loaded ONNX session for later batches/queries in
the same process. CLI process-per-command cold starts are not desktop steady
state and are not release P95 evidence.

## Mismatched-model safety

A follow-up query against the 512-dimensional BGE generation while omitting
`--embedding-pack` initially exposed a dimension error. The retrieval path was
then changed to compare the active generation's stored embedding and tokenizer
fingerprints with the configured model before sending any vector to LanceDB.

Re-running the same mismatch now exits `0` and returns:

```text
mode=lexical_only
embedding unavailable (... configured model uses local-hash-char-ngram-v1:256 ...); using BM25 lexical-only retrieval
```

It no longer queries the 512-dimensional vector column with a 256-dimensional
hash vector. A dedicated engine test covers this regression.

## Automated verification

- `cargo test -p lawkb-engine`: 41 passed.
- `cargo test -p lawkb-app -p lawkb-cli -p lawkb-worker`: app 11, CLI 7,
  worker 22 passed (unit + client + protocol).
- `cargo test -p lawkb-worker --features fastembed-embeddings`: 22 passed.
- Default and feature Clippy with `--all-targets -- -D warnings`: passed.
- `cargo fmt --all -- --check`: passed.
- Python tools test suite: 9 passed.
- Dependency-direction check: passed.

## Remaining limits

- The three-document synthetic smoke is not a retrieval-quality benchmark.
  A real legal evaluation set and acceptance split must compare BGE against
  the hashing baseline before claiming improved legal retrieval quality.
- The model was not exercised on macOS/Linux, MSVC, GPU providers, or with
  independently redistributed model/license notices.
- CLI commands load the model per process. A long-lived daemon/service is
  needed if cold CLI latency becomes a release requirement.
- ONNX Runtime is a separately installed native DLL in this smoke; signed
  offline packaging and DLL/model-file manifests remain release work.
