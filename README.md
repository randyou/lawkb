<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/logo-reverse.svg">
    <img src="assets/brand/logo.svg" alt="LawKB" width="238">
  </picture>
</h1>

面向个人的本地优先法律知识库，支持混合检索、离线文档解析、可插拔本地/云端生成模型以及 GPUI 桌面端与 CLI。

An offline, local-first legal knowledge base for individuals, with hybrid retrieval, local document parsing, pluggable local or remote generation models, a GPUI desktop app, and a CLI.

## Current State

Working on `main`:

- SQLite authority store with versioned identities, immutable object storage, deterministic IDs, import idempotency, and source-conflict preservation.
- LanceDB Embedded hybrid retrieval with BM25 (`ngram` tokenizer), vector retrieval, built-in RRF fusion, deterministic tie-breaking, explicit/automatic lexical-only degradation, and evidence sufficiency gating.
- Hard source metadata filters for `source_id`, `source_kind`, normalized jurisdiction, required tags, and excluded tags, applied during candidate recall and wired into synthetic evaluation.
- Rust CLI for `init`, managed-worker `import`, frontmatter-aware batch `import-corpus` for a local `china-laws` checkout, `index rebuild|resume|status|verify`, hybrid or effective-only `search --explain`, `show`, `ask`, and verified `backup create|restore`.
- Consent-gated `ask` flow in `lawkb-app`/`lawkb-cli`, backed by the safe OpenAI-compatible HTTP/SSE adapter in `lawkb-llm`. Calls require an explicit `--consent-remote`; evidence is sent as untrusted quoted material; only retrieved evidence IDs are retained in final citations.
- Immutable note revisions, stable legal-unit anchors, quote disambiguation, tombstones, restore, and object-GC protection in `lawkb-engine`.
- Authority-only backup directories with SQLite snapshot, referenced object hashes, strict restore validation, and forced post-restore index rebuild.
- Managed `lawkb-worker` subprocess parsing with timeout, cancellation, crash recovery, and no partial SQLite imports on failure.
- Exact legal-name/article lookup with numeric normalization, ambiguity reporting, `as_of`, and authority/effective-date filtering. Missing dates and unknown/conflicting status never count as effective.
- Synthetic legal evaluation fixtures and a standard-library Python evaluator in `tests/fixtures` and `tools/eval.py`.
- A reproducible real-corpus evaluator (`tools/run_real_corpus_eval.py`) with a development smoke fixture and two checksum-frozen acceptance fixtures (5 laws/16 queries and 10 laws/35 queries) for user-supplied local `china-laws` files; it compares hash/BGE retrieval without committing statute text. See [the real-corpus evaluation guide](docs/real-corpus-evaluation.md).
- Opt-in GPUI desktop shell (`--features gpui-ui`) with a local managed task service, workspace/import/index/search/read screens, presenter tests, and a Windows FXC build helper.

Important limits:

- `LocalHashEmbedding` is a deterministic offline character-n-gram baseline. It exercises the real hybrid pipeline but is not the final semantic embedding model.
- CLI import accepts UTF-8 `.md`/`.txt`, `.docx`, `.html`/`.htm`, and text-layer `.pdf`. DOCX/HTML/PDF extraction runs in the isolated worker with bounded input/decompression resources and preserves the original bytes as the authority object; see [the parsing guide](docs/document-parsing.md). The optional `import-corpus` adapter reads a locally prepared `china-laws` checkout without downloading or redistributing it.
- There is no source sync, credential UI, persistent Q&A, scanned-PDF/OCR pipeline, or bundled production model pack yet; the verified BGE pack remains an opt-in local resource.
- The large frozen holdout has ten laws and 35 queries: BGE reaches MRR `0.853` / Hit@5 `1.0` with safe refusal `5/10`, while hash reaches MRR `0.847` / Hit@5 `0.96` with safe refusal `2/10`. These smoke-sized samples and the remaining false positives are not release-ready.
- GPUI is opt-in because it is a large native build. Windows D3D11 shaders must be compiled with Microsoft's `fxc.exe`: DXC compiles successfully but emits DXIL, which D3D11 cannot consume, leaving a live process without a window. Other platforms use their native GPUI prerequisites.

## Quick Start

```powershell
cargo build -p lawkb-worker -p lawkb-cli

lawkb --workspace .tmp/demo init
lawkb --workspace .tmp/demo import .tmp/smoke-labor.md `
  --kind regulation `
  --external-version-id labor-v1 `
  --status effective `
  --effective-from 2020-01-01 `
  --effective-to 2099-12-31
lawkb --workspace .tmp/demo index rebuild
lawkb --workspace .tmp/demo search "劳动合同解除 经济补偿" --authority effective --as-of 2026-12-18 --explain
lawkb --workspace .tmp/demo search "劳动合同解除 经济补偿" --authority all --json
lawkb --workspace .tmp/demo search "劳动合同解除 经济补偿" --jurisdiction cn --exclude-tag foreign --json
lawkb --workspace .tmp/demo search "劳动合同解除 经济补偿" --retrieval lexical-only --explain

lawkb --workspace .tmp/demo backup create .tmp/demo-backup
lawkb --workspace .tmp/demo-restored backup restore .tmp/demo-backup
lawkb --workspace .tmp/demo-restored index rebuild
```

For a locally prepared `china-laws` checkout, validate first and then
batch-import with one index build:

```powershell
lawkb --workspace .tmp/laws import-corpus D:\LegalCorpora\china-laws --dry-run
lawkb --workspace .tmp/laws import-corpus D:\LegalCorpora\china-laws --index
```

The adapter strips YAML frontmatter from indexed text and maps the upstream
identifier, title, type, authority status, effective/repeal dates, and URL.
The upstream legal-text data is not MIT licensed or bundled here; see
[the corpus import guide](docs/china-laws-corpus-import.md) for the license
boundary, field mapping, and failure policy.

`import` uses the managed `lawkb-worker` process by default. It looks for
`LAWKB_WORKER_BIN`, an adjacent `lawkb-worker` executable, then `PATH`. A
missing or crashed worker fails visibly without partially modifying the
library. For diagnostics, `--inline-parser` explicitly selects the small
built-in parser; there is no automatic silent fallback.

For the idempotent authority-plus-index workflow, add `--index` to `import`.
The response contains both the authoritative `import` result and an `index`
disposition. A published generation is reused when the library revision and
embedding identity are already current. If embedding/index construction fails
after authority import succeeded, the disposition is `pending`, the imported
authority data remains safe and visible to recovery, and the same deterministic
generation can be resumed without appending duplicate index rows:

```powershell
lawkb --workspace .tmp/demo import .tmp/smoke-labor.md --index
lawkb --workspace .tmp/demo index resume
```

`search` defaults to automatic hybrid retrieval. If the configured embedding
model fails, it executes BM25-only retrieval and reports `mode=LexicalOnly`
plus a notice; no RRF score is fabricated. Dense-only neighbours are marked
`evidence=Insufficient` and are refused by the model-answer gate.

The first LanceDB build is large. The repository sets `debug = 0` for dev/test profiles to avoid multi-gigabyte Windows debug executables.

On Windows with Microsoft `fxc.exe` on `PATH`:

```powershell
$env:GPUI_FXC_PATH = (Get-Command fxc.exe).Source
.\scripts\build-desktop.ps1 -Release
.\target\release\lawkb-desktop.exe
```

Or use the helper without setting `GPUI_FXC_PATH`; it discovers x64 `fxc.exe`
from `PATH`, the Windows SDK, or an optional local extraction of Microsoft's
official Windows SDK NuGet package. It explicitly rejects `dxc.exe`:

```powershell
.\scripts\build-desktop.ps1
.\target\debug\lawkb-desktop.exe
```

Windows release builds use the GUI subsystem and do not occupy Windows
Terminal. For startup diagnosis, set `LAWKB_DESKTOP_STARTUP_LOG` to a file
path; GPUI event-loop entry and the `open_window` success/error are appended
without changing normal behavior.

Optional generation requires a real OpenAI-compatible endpoint/model, an API key in `LAWKB_API_KEY` when the endpoint needs one, and explicit consent. No paid call is made by the test suite:

```powershell
$env:LAWKB_API_KEY = "<your-key>"
lawkb --workspace .tmp/demo ask "劳动合同解除后是否应当支付经济补偿？" `
  --endpoint "https://<approved-endpoint>/v1" `
  --model "<model-id>" `
  --consent-remote
```

For repeat use, save a non-secret profile and place the API key in the operating-system credential store instead of passing it on the command line:

```powershell
$env:LAWKB_API_KEY = "<your-key>"
lawkb models credential set deepseek_main --from-env LAWKB_API_KEY
lawkb models add deepseek `
  --endpoint "https://<approved-endpoint>/v1" `
  --model "<model-id>" `
  --credential-ref deepseek_main
lawkb models list
lawkb --workspace .tmp/demo ask "劳动合同解除后是否应当支付经济补偿？" `
  --profile deepseek `
  --consent-remote
```

The profile file contains only the endpoint, model, timeout and credential reference. It never contains the API key. `models credential set <ref> --stdin` can read the secret from standard input when an environment variable is less convenient.

## Offline Packages

Community release policy is explicit: **Windows publishes portable ZIP only**,
**macOS publishes self-signed portable/app/DMG artifacts**, and **Linux
publishes tar.gz/deb with self-signed OpenPGP detached signatures**. These
artifacts do not claim public Authenticode, Apple Developer ID, or
notarization trust.

`scripts/package-windows.ps1` assembles a portable Windows package with CLI,
managed worker, desktop binary, license/notices, and a hash-verified
`release-manifest.json`. It also ships the app-owned
`config/evidence-policy.json`; this tuning resource can be edited to try
validated evidence-gate settings without rebuilding, and is replaced by app
updates. Optional BGE embedding/ONNX Runtime or GGUF resources are included
only when supplied and validated explicitly; the default package contains no
model weights or native runtime DLLs. When a verified embedding pack is
included, packaging builds the worker with `fastembed-embeddings`, and the
packaged CLI/desktop discover `models/embedding` automatically. The NSIS
installer and optional Windows `-SelfSign` flow are local diagnostics only;
neither is published by the community release workflow. See
[docs/evidence-policy-config.md](docs/evidence-policy-config.md).

```powershell
.\scripts\package-windows.ps1 -Profile release
powershell -NoProfile -ExecutionPolicy Bypass `
  -File .\dist\lawkb-v0.1.0-windows-x64\verify-package.ps1 `
  -PackageDir .\dist\lawkb-v0.1.0-windows-x64
```

See [docs/offline-packaging.md](docs/offline-packaging.md) for the package
layout, optional resource rules, tamper checks, and community signing policy.

Linux and macOS can use the generic cross-platform packager for development:

```sh
./scripts/package-unix.sh --profile release
python3 dist/lawkb-v0.1.0-linux-x86_64/verify-package.py \
  dist/lawkb-v0.1.0-linux-x86_64
```

`tools/package_release.py` supports explicit binaries, optional verified model
resources, and external signing/notarization hooks. Default artifacts are
unsigned development packages.

For a self-signed Linux x64 community package that bundles the BGE model, ONNX
Runtime, GPUI desktop, CLI, and worker as both portable tar.gz and `.deb`, run:

```sh
python3 tools/prepare_linux_release_resources.py \
  --output-root .tmp/linux-release-resources
./scripts/package-linux-official.sh \
  --version 0.1.0-linux-acceptance.1 \
  --embedding-pack .tmp/linux-release-resources/embedding-pack \
  --onnx-runtime-lib .tmp/linux-release-resources/onnxruntime/libonnxruntime.so \
  --external-self-signed
python3 tools/sign_linux_self_signed_release.py \
  --dist dist --output-dir dist/signing
```

See [docs/linux-packaging.md](docs/linux-packaging.md) for the package layout,
OpenPGP verification, Ubuntu runner smoke, and clean-machine limits. macOS
self-signed app/DMG packaging is documented in
[docs/offline-packaging.md](docs/offline-packaging.md).

## Verification

```powershell
cargo test -p lawkb-engine --lib
cargo test -p lawkb-llm
cargo test -p lawkb-worker
cargo test --workspace --offline
cargo clippy --workspace --all-targets --offline -- -D warnings
python -m unittest discover -s tools -p "test_*.py" -v
```

See:

- [Architecture](docs/architecture/minimal-hybrid-kb-design.md)
- [Development roadmap](tasks/plan.md)
- [Detailed task list](tasks/todo.md)
- [Evaluation fixtures](tests/fixtures/legal-kb-v1/README.md)
- [SBOM and third-party license inventory](docs/sbom-and-licenses.md)
- [Community release and self-signed distribution policy](docs/community-release-policy.md)
- [0.1.0 community release notes](docs/release-notes-v0.1.0.md) · [Release verification](reports/acceptance/v0.1.0-readiness.md)
- [0.1.0-acceptance.1 release notes](docs/release-notes-v0.1.0-acceptance.1.md)

## License

Project source code and documentation are licensed under the
[MIT License](LICENSE). Third-party libraries, model weights, and optional
external corpora remain under their own licenses and terms. In particular,
legal texts obtained from `china-laws` are not bundled or relicensed by this
project; see [THIRD_PARTY_NOTICES.md](release/THIRD_PARTY_NOTICES.md).

