# lawkb User Guide

`lawkb` is a local-first legal knowledge base for organizing documents you are
authorized to use. Generated text is a draft and is not a substitute for review
by a qualified professional.

## Local Workspace

A workspace contains:

- `library.sqlite3`: authority records, revisions, notes, tombstones, tasks,
  index-generation metadata;
- `objects/`: immutable SHA-256 original objects;
- `index/`: derived LanceDB tables that may be rebuilt;
- `cache/`, `models/`: disposable or externally managed resources;
- `library.lock`: writer exclusion.

Backups exclude credentials, caches, models, and derived indexes.

## CLI Workflow

Build the worker and CLI:

```powershell
cargo build -p lawkb-worker -p lawkb-cli
```

When binaries are packaged separately, set `LAWKB_WORKER_BIN` if the worker is
not adjacent to the CLI.

```powershell
lawkb --workspace .tmp/demo init
lawkb --workspace .tmp/demo import .\rule.md `
  --kind regulation `
  --external-version-id rule-v1 `
  --status effective `
  --effective-from 2020-01-01 `
  --effective-to 2099-12-31 `
  --jurisdiction cn `
  --tag cn `
  --tag national `
  --index
```

The same `import` command accepts `.docx`, `.html`, `.htm`, and text-layer
`.pdf` through the
managed worker. The original bytes remain the immutable source object while
the extracted paragraphs, legal headings, and table text are indexed. The
inline parser option applies only to `.md` and `.txt`. See
[the document parsing guide](document-parsing.md) for limits and security
bounds.

`--index` runs import, candidate-generation build, verification, and publish.
If indexing fails, the authority import stays pending and can be resumed:

```powershell
lawkb --workspace .tmp/demo index resume
```

### Batch Import an Optional `china-laws` Checkout

If you maintain a local checkout of
[`whthomas/china-laws`](https://github.com/whthomas/china-laws), `lawkb` can
import its Markdown files without downloading the repository:

```powershell
lawkb --workspace .tmp/laws import-corpus D:\LegalCorpora\china-laws --dry-run
lawkb --workspace .tmp/laws import-corpus D:\LegalCorpora\china-laws --index
```

The command recursively reads `markdown/`, strips YAML frontmatter from the
searchable/indexed body, preserves stable upstream IDs and authority metadata,
continues past malformed individual files, and reports failures with a
non-zero exit. `--index` builds/publishes one generation after the whole
batch. The upstream legal-text data is outside its MIT script/doc license and
is not redistributed by this project; read
[`china-laws-corpus-import.md`](china-laws-corpus-import.md) before importing.

Search:

```powershell
lawkb --workspace .tmp/demo search "提示 合同 解除" `
  --authority effective --as-of 2026-12-18 --explain

lawkb --workspace .tmp/demo search "提示 合同 解除" `
  --authority all --retrieval lexical-only --json

lawkb --workspace .tmp/demo search "提示 合同 解除" `
  --jurisdiction cn --tag national --exclude-tag us --exclude-tag california `
  --authority all --json
```

The output reports `Hybrid`, `ExactOnly`, or `LexicalOnly`. Dense-only
neighbours are insufficient evidence and cannot pass the model-answer gate.
Jurisdiction, source id/kind, required tags, and excluded tags are hard
metadata filters applied during candidate recall; filtered output includes a
`metadata filters applied` notice. See
[`retrieval-filters.md`](retrieval-filters.md) for normalization and upgrade
details.

Packaged CLI/desktop builds load evidence-gate tuning from their app-owned
`config/evidence-policy.json`. To try a candidate file without rebuilding or
changing user settings, pass a global `--evidence-policy FILE` before the
subcommand. Validation, precedence, fingerprint notices, and the tuning
boundary are documented in
[`evidence-policy-config.md`](evidence-policy-config.md).

### Optional semantic embedding pack

The default build uses the local hashing embedder. To use the verified
512-dimensional BGE Chinese model, build the optional worker feature and place
the official ONNX Runtime 1.31.0 `onnxruntime.dll` beside `lawkb-worker.exe`
(or set `ORT_DYLIB_PATH`):

```powershell
cargo build -p lawkb-worker --features fastembed-embeddings
cargo build -p lawkb-cli

lawkb-cli.exe --workspace .tmp\demo `
  --embedding-pack D:\LegalModels\bge-small-zh-v1.5 index rebuild
lawkb-cli.exe --workspace .tmp\demo `
  --embedding-pack D:\LegalModels\bge-small-zh-v1.5 index status
```

`LAWKB_EMBEDDING_PACK` provides the same configuration for the CLI or desktop.
Model weights are never committed or downloaded by `lawkb`. See
[`embedding-model.md`](embedding-model.md) for the pinned model revision,
manifest, license, and packaging boundary.

For a long-lived desktop-like worker measurement, run the
`lawkb-app` example `retrieval_latency` with a fresh workspace:

```powershell
$env:LAWKB_WORKER_BIN = "D:\path\to\fastembed-enabled\lawkb-worker.exe"
$env:ORT_DYLIB_PATH = "D:\path\to\onnxruntime.dll"
cargo run -p lawkb-app --example retrieval_latency -- `
  --workspace .tmp\steady-benchmark `
  --docs D:\LegalCorpora\sample\markdown `
  --queries tests\fixtures\china-laws-acceptance-v1\queries.jsonl `
  --embedding-pack D:\LegalModels\bge-small-zh-v1.5 `
  --iterations 10 --warmup-passes 2 --limit 5 --as-of 2026-12-18
```

It separates cold open/import/index timings from warm p50/p95/p99 retrieval
latency and reports model fingerprints plus workspace/index sizes. The
2026-12-19 Windows release-profile result (three runs, 160 warm samples each)
and limits are in
[`reports/acceptance/desktop-steady-bge-release.md`](../reports/acceptance/desktop-steady-bge-release.md).
The earlier debug-profile baseline is in
[`reports/acceptance/desktop-steady-bge.md`](../reports/acceptance/desktop-steady-bge.md).

## Real-Corpus Development and Frozen Acceptance Evaluation

`tools/run_real_corpus_eval.py` runs a small, reproducible evaluation against
locally prepared `china-laws` files. It imports the selected files with the
same batch workflow, applies jurisdiction/tag/time filters, and emits results
and reports without storing statute text. The development fixture is for
iteration; the separate acceptance fixture requires a frozen manifest checksum,
`--run-frozen-acceptance`, exact corpus hashes, and non-overwriting outputs.
See [`real-corpus-evaluation.md`](real-corpus-evaluation.md) for commands,
artifact semantics, the five-law and ten-law frozen fixtures, and the current
hash-vs-BGE results.

## Notes and Maintenance in Desktop

Build GPUI on Windows with Microsoft's x64 `fxc.exe`. The helper discovers it
from `PATH` or the Windows SDK; `dxc.exe` is rejected because its DXIL shader
output cannot be consumed by GPUI's D3D11 renderer.

```powershell
.\scripts\build-desktop.ps1
.\target\debug\lawkb-desktop.exe
```

Release builds use the Windows GUI subsystem. To diagnose a launch that has a
live process but no window, set `LAWKB_DESKTOP_STARTUP_LOG` to a file path
before launch; the log records event-loop entry and whether `open_window`
succeeded or returned its DirectX error.

The initial window is centered at `1200×800` logical pixels, with a
`760×520` minimum. The main page scrolls vertically so the compact initial
window does not clip the lower search, reading, and note areas.

The desktop is single-instance: a second launch acquires no lock, reads the
first process PID, and exits without starting another window or worker. On
Windows it restores, raises, and activates the first instance's visible
window before exiting. The lock is an OS file lock under the per-user local
runtime directory and is released automatically when the first process exits.
On Windows the managed worker is spawned with
`CREATE_NO_WINDOW`, so opening a workspace or rebuilding BGE does not open a
black console window.

After a search, scroll the main page to the `检索结果` / `权威原文` split.
The results of each search remain independently scrollable and are kept at a
usable minimum height even when the compact window is shorter than the
configuration panels above them.

An `insufficient` evidence result is rendered as a clear refusal panel. The
desktop hides ranked candidates and does not load authoritative text for that
query, so an unrelated nearest neighbour cannot look like an answer. The
backend still returns candidates to CLI/evaluation callers for audit and
threshold analysis.

For repeatable UI automation, build with `--features driver`; the key inputs
and status expose stable accessibility ids such as `workspace-input`,
`import-input`, `query-input`, `note-input`, and `desktop-status`.

The desktop can open a workspace, import, search/read, create immutable note
revisions, show anchor/review state, and recover/clean generations. The
maintenance screen distinguishes active, pending, verified, failed, and retired
generations and reports leases that prevent cleanup.

The optional **Embedding model pack** field accepts a local directory containing
the verified `embedding-pack.json` and model/tokenizer files; leave it empty to
use `LAWKB_EMBEDDING_PACK`, a verified pack bundled at `models/embedding`, or
the deterministic hashing default. Enter the workspace and pack path, then
click open. An invalid pack is reported without
replacing the currently open workspace/search session. Switching to a model
whose fingerprint differs from the active index shows a rebuild-required
warning; click **Rebuild index** before searching that generation.

Search supports optional metadata filters for jurisdiction, source ID, required
tags, and excluded tags. Separate multiple tags with commas, semicolons, or
newlines; **Clear filters** resets those inputs before the next search. Filter
conditions are passed through `lawkb-app` to the same hard-filter path used by
the CLI and appear in the result notices.

The workspace, embedding-pack, and import rows have native folder/file picker
buttons; typed paths remain available for automation and unusual layouts.
Import selection rejects files outside `.md`, `.markdown`, and `.txt` before
changing the field. Cancelling a picker leaves the existing value untouched.

The **Backup and restore** panel creates a unique `lawkb-backup-<timestamp>`
directory under the selected existing parent folder. Restore reads a selected
backup and creates a separate `lawkb-restored-<timestamp>` workspace under its
selected parent, then opens that workspace and rebuilds its derived index.
Restore never overwrites the currently active workspace; invalid parents or
failed rebuilds keep the previous session visible.

## Optional Model Generation

Direct environment-key profile:

```powershell
$env:LAWKB_API_KEY = "<approved-key>"
lawkb --workspace .tmp/demo ask "问题" `
  --endpoint "https://<approved-endpoint>/v1" `
  --model "<model>" `
  --consent-remote
```

Stored OS credential and non-secret profile:

```powershell
lawkb models credential set approved_key --from-env LAWKB_API_KEY
lawkb models add approved `
  --endpoint "https://<approved-endpoint>/v1" `
  --model "<model>" `
  --credential-ref approved_key
lawkb --workspace .tmp/demo ask "问题" `
  --profile approved `
  --consent-remote
```

The profile file never contains the key. Remote use is fail-closed without
explicit consent and is never switched to another provider automatically.
The consent, streaming, evidence boundary, and DeepSeek-compatible path have a
recorded real-provider smoke result in
[the DeepSeek smoke report](../reports/acceptance/deepseek-http-smoke.md).

## Backup and Restore

The desktop **Backup and restore** panel performs the same authority backup,
new-directory restore, and post-restore index rebuild described below. The CLI
form remains available for scripts:

```powershell
lawkb --workspace .tmp/demo backup create .tmp/demo-backup
lawkb --workspace .tmp/restored backup restore .tmp/demo-backup
lawkb --workspace .tmp/restored index rebuild
```

## Offline Packages

On Windows, create a portable package from the workspace:

```powershell
.\scripts\package-windows.ps1 -Profile release
```

The package declares every binary and optional resource by size and SHA-256.
Verify it before running:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass `
  -File .\dist\lawkb-v0.1.0-windows-x64\verify-package.ps1 `
  -PackageDir .\dist\lawkb-v0.1.0-windows-x64
```

The default package contains no model weights or ONNX Runtime DLL. Pass
`-EmbeddingPack` and `-OnnxRuntimeDll` together to include the verified Chinese
embedding resources; the script then builds the worker with
`fastembed-embeddings`, and the packaged CLI/desktop discover
`models/embedding` automatically. Alternatively, pass `-EmbeddedModelPath`
with an embedded-enabled worker and runtime directory for optional GGUF
generation. `-SelfSign -SignToolPath <path>` performs explicit local
Authenticode diagnostic signing and records that it is self-signed. Community
Windows releases publish the portable ZIP only. See
[offline-packaging.md](offline-packaging.md) for the full layout, boundaries,
and the community signing policy.

On Linux x86_64 (substitute the matching platform/arch directory on other
hosts), use the cross-platform packager and its contained Python verifier:

```sh
./scripts/package-unix.sh --profile release
python3 dist/lawkb-v0.1.0-linux-x86_64/verify-package.py \
  dist/lawkb-v0.1.0-linux-x86_64
```

The packager supports `--skip-build` with explicit binary paths, optional
BGE/ONNX and GGUF resources, and `--sign-command`/`--notarize-command` hooks.
It never stores credentials in the package or prints hook output.

For the reproducible Linux community bundle with the verified BGE model, ONNX
Runtime, GPUI desktop, portable tar.gz, `.deb`, and self-signed OpenPGP
signatures, use:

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

The packaged CLI, worker, and desktop need no environment override for the
adjacent model/runtime files. See
[linux-packaging.md](linux-packaging.md) for installed paths, Ubuntu runner
smoke coverage, OpenPGP verification, and clean-machine limits.

On macOS, create the self-signed community package and app/DMG:

```sh
./scripts/package-macos-self-signed.sh \
  --version 0.1.0-acceptance.1 \
  --embedding-pack /path/to/bge-pack \
  --onnx-runtime-lib /path/to/libonnxruntime.dylib
```

This uses a temporary self-signed code-signing identity, exports only the
public certificate in `trust/lawkb-self-signed.cer`, and prunes the private
key/keychain on exit. Community policy publishes this self-signed format; it
does not claim Developer ID or notarization, and Gatekeeper may require
explicit per-machine approval. See
[offline-packaging.md](offline-packaging.md).

For local Windows installer diagnostics, install NSIS and build from the
verified portable package:

```powershell
.\scripts\build-windows-installer.ps1 `
  -PackageDir .\dist\lawkb-v0.1.0-acceptance.1-windows-x64 `
  -Version 0.1.0-acceptance.1 `
  -OutputDir .\dist
```

The installer creates Start Menu/desktop shortcuts and an uninstaller.
Uninstalling preserves user workspaces, backups, and APPDATA preferences.
Add `-SelfSign -SignToolPath <signtool.exe>` for a local acceptance installer;
this NSIS artifact is not published under the community policy and no
public-CA or timestamp requirement remains.

Restore always targets a new directory. The restored authority is readable,
but no old derived index is trusted.

See [limitations and rollback](limitations-and-rollback.md) before relying on a
release.

