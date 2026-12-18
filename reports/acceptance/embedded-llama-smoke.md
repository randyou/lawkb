# Embedded `llama.cpp` smoke acceptance

Date: 2026-12-19  
Platform: Windows, Rust GNU host (`x86_64-pc-windows-gnu`)  
Crate: `lawkb-worker 0.1.0`, optional feature `embedded-llama`

## Result

Passed for native integration. The feature compiled, linked, ran its tests,
loaded a real GGUF package with manifest integrity validation, streamed
generation frames, and stopped on the model's end-of-generation token.

This evidence does **not** claim Chinese legal-answer quality, release
readiness for the default build, or permissive redistribution of the model.

## Toolchain

- Rust/Cargo: project toolchain at `main` on the date above.
- LLVM/libclang: LLVM 22.1.8, `C:\Program Files\LLVM\bin`.
- C/C++ compiler: WinLibs MinGW-w64 GCC 16.2.0 (UCRT, POSIX threads).
- Native dependency: `llama-cpp-sys-2 0.1.161`.
- Build helper: `scripts/check-embedded-llama.ps1`.

The helper supplies GCC's implicit system include paths to bindgen, selects
the Windows 10 API level required by the vendored C++ sources, and enables the
upstream supported shared-library mode on Windows GNU. Shared mode avoids the
crate's static archive ordering failure and publishes the required DLLs beside
the built worker.

## Verification commands

```powershell
.\scripts\check-embedded-llama.ps1 -Command check
.\scripts\check-embedded-llama.ps1 -Command clippy
.\scripts\check-embedded-llama.ps1 -Command test
.\scripts\check-embedded-llama.ps1 -Command build
```

Observed results:

- `check`: passed.
- `clippy --all-targets -- -D warnings`: passed.
- `test --all-targets`: passed, including 7 library tests, 3 client tests,
  and 6 protocol tests.
- `build`: passed and published `ggml*.dll` / `llama*.dll` beside
  `target\debug\lawkb-worker.exe`.

## Real GGUF package

The local smoke-only model was downloaded outside Git and was not committed or
packaged:

| Field | Value |
|---|---|
| Upstream | `unsloth/SmolLM2-135M-Instruct-GGUF` |
| Pinned revision | `9e6855bc4be717fca1ef21360a1db4b29d5c559a` |
| Base model | `HuggingFaceTB/SmolLM2-135M-Instruct` |
| License | Apache-2.0 |
| File | `SmolLM2-135M-Instruct-Q4_K_M.gguf` |
| Size | `105454144` bytes |
| SHA-256 | `ed5fa30c487b282ec156c29062f1222e5c20875a944ac98289dbd242e947f747` |
| Quantization | `Q4_K_M` |

The sidecar manifest declared `format_version=1`, `context_size=4096`,
`max_tokens=32`, and the exact file/size/hash/license above. The worker
validated it before loading the model.

## Stream smoke

Request sent as one JSONL `generate` frame (job `smoke-2`, prompt
`Answer with only the number: 2+2=`, `max_tokens=8`). Captured stdout:

```json
{"type":"generation_started","protocol_version":1,"job_id":"smoke-2","model_id":"embedded-llama"}
{"type":"generation_delta","protocol_version":1,"job_id":"smoke-2","text":"4"}
{"type":"generation_delta","protocol_version":1,"job_id":"smoke-2","text":"."}
{"type":"generation_completed","protocol_version":1,"job_id":"smoke-2","generated_tokens":2,"finish_reason":"stop"}
```

The process exited with code 0. Native `llama.cpp` diagnostic logging goes to
stderr; only the versioned protocol frames are written to stdout.

## Remaining limits

- The smoke model is English-oriented and tiny; it validates mechanics, not
  Chinese legal knowledge or hallucination behavior.
- Request prompts are raw text; general chat-template handling is still not
  implemented.
- The Windows helper currently stages DLLs for local verification. Signed
  installers, license notices, and a reviewed model/resource pack remain release
  work.
- Native feature validation on MSVC, macOS, and Linux is still outstanding.
- The default workspace build and default release remain feature-off; the
  optional embedded model must not block a lexical/hybrid v0.1 release.
