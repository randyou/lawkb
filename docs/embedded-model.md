# Optional embedded `llama.cpp` worker backend

The default build does not compile or link `llama.cpp`. Enable the feature only
in a distribution that deliberately ships native inference support:

```powershell
cargo build -p lawkb-worker --features embedded-llama
```

Building the native dependency requires CMake, a C++ toolchain, and `libclang`
for bindgen (`LIBCLANG_PATH` when it is not auto-discovered). Model weights are
never downloaded by this crate and are not stored in Git.

On Windows with the GNU Rust toolchain, `llama.cpp`'s vendored C++ sources also
need the MinGW C headers and a Windows 10 API-level compile definition. The
repository helper configures those values for the current process and keeps the
native feature opt-in:

```powershell
.\scripts\check-embedded-llama.ps1 -Command check
.\scripts\check-embedded-llama.ps1 -Command test
.\scripts\check-embedded-llama.ps1 -Command clippy
```

The helper expects `gcc.exe` (WinLibs/MinGW-w64) on `PATH` and finds LLVM under
`C:\Program Files\LLVM\bin` unless `LIBCLANG_PATH` is already set. It does not
download model files or enable the feature in the default build. On Windows
GNU it uses `llama.cpp`'s shared-library mode to avoid the crate's static
archive ordering issue; a distributable build must keep the generated
`ggml*.dll` / `llama*.dll` runtime files beside the executable. The helper
publishes those DLLs into `target\debug` or `target\release` after a build.

The native feature was compile-checked, linted, tested, built, and exercised
with a real GGUF model on Windows GNU on 2026-12-19. The reproducible evidence
and the exact pinned test model/hash are recorded in
[the embedded smoke report](../reports/acceptance/embedded-llama-smoke.md).
That smoke result proves native integration only; it does not establish
Chinese legal-answer quality, and it does not add the feature or any model
weights to the default distribution.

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

