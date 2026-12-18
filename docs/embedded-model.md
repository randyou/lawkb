# Optional embedded `llama.cpp` worker backend

The default build does not compile or link `llama.cpp`. Enable the feature only
in a distribution that deliberately ships native inference support:

```powershell
cargo build -p lawkb-worker --features embedded-llama
```

Building the native dependency requires CMake, a C++ toolchain, and `libclang`
for bindgen (`LIBCLANG_PATH` when it is not auto-discovered). Model weights are
never downloaded by this crate and are not stored in Git.

## Model package

Place a GGUF file and a sidecar named `<model-file>.manifest.json` in the same
directory:

```json
{
  "format_version": 1,
  "model_id": "replace-with-reviewed-model",
  "file": "small.gguf",
  "sha256": "<hex sha256 of the GGUF bytes>",
  "size_bytes": 123456789,
  "license": "replace-with-upstream-license",
  "context_size": 4096,
  "max_tokens": 512,
  "quantization": "Q4_K_M"
}
```

The worker checks the plain file name, size, SHA-256, context limit, output
limit, and non-empty model/license identifiers before loading native code.
Cancel is checked between decoded tokens; the parent client can also kill a
stuck worker and report a structured timeout.

## Worker protocol

Request:

```json
{
  "type": "generate",
  "protocol_version": 1,
  "job_id": "42",
  "model_path": "C:\\models\\small.gguf",
  "prompt": "question and quoted evidence",
  "max_tokens": 128
}
```

The worker emits `generation_started`, zero or more `generation_delta`, and one
`generation_completed` frame. Validation or backend failures are returned as
structured `error` frames. The current adapter uses a deterministic
temperature 0.2/greedy sampler and does not implement chat templates; callers
must supply the already-formatted prompt, and this limitation should be
resolved before a general-purpose model pack is released.

