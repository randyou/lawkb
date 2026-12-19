# Known Limitations and Rollback Guide

## Current Release Boundary

Verified development baseline:

- Windows workspace tests, CLI smoke, SQLite/LanceDB authority/index flows,
  worker subprocess parsing, backups, credentials/profile logic, and
  FXC-backed GPUI release build/window startup.
- Core CI and native GPUI build checks pass on Linux/macOS/Windows, but native
  installers, signing/notarization, and platform release acceptance remain
  pending.

Not production-complete:

- `local-hash-char-ngram-v1` remains the no-download default; the verified
  BGE Chinese pack is opt-in and has development, exploratory synthetic, and
  small frozen real-corpus acceptance evidence. Under the final BGE evidence
  rule the real holdout reached 12/12 answerable sufficient and 4/4 safe
  refusal; the hash baseline still accepts one nonexistent-law probe. A
  representative frozen legal benchmark and adversarial negative set are still
  missing;
- embedded `llama.cpp` was compiled and exercised with a real GGUF model on
  Windows GNU, but MSVC/macOS/Linux, general chat templates, and release
  packaging remain open;
- no OCR pipeline and no layout-aware/encrypted PDF support; import accepts
  UTF-8 `.md`/`.txt`, worker-extracted `.docx`/`.html`/`.htm`, and text-layer
  `.pdf`, with the scope and limits documented in
  [document-parsing.md](document-parsing.md);
- no source synchronization, multi-user service, phone/web UI, auto-update,
  signed installer, macOS notarization, or completed Linux/macOS release;
- Windows and Linux/macOS packaging produce unsigned portable directories and
  archives by default; cross-platform verification rejects mismatched or
  undeclared model/runtime files, while signing/notarization hooks require
  external credentials and do not replace installer acceptance;
- synthetic acceptance results do not meet release-quality retrieval gates.

## Safe Failure Modes

- Worker failure: authority import is not partially written.
- Embedding failure: automatic search falls back to real BM25-only and reports
  `LexicalOnly`; explicit lexical-only behaves the same.
- Dense-only result: marked insufficient evidence and blocked before model use.
- Model failure/no consent: local search and reading remain available.
- Index failure: authoritative import stays safe and the generation is
  pending/failed; recovery must not activate an unverified table.
- Metadata-filter upgrade: a pre-v4 active LanceDB generation can still serve
  unfiltered queries, but filtered queries require `index rebuild`/`resume`
  before the new metadata columns exist.
- Active generation: cleanup code must never remove it.

## Rollback Procedure

1. Stop the desktop app/CLI and wait for workers to exit.
2. Keep the current workspace unchanged for diagnosis.
3. Restore the last known-good authority backup to a new directory.
4. Open the restored directory with the previous release.
5. Rebuild the index and run a known search fixture.
6. Copy notes/exports only from the preserved workspace after inspection.

Do not:

- replace a newer SQLite schema with older code in place;
- delete `objects/` to “reset” an index;
- copy an active index generation to another machine;
- store API keys in the workspace or backup;
- add the raw model file without verifying its manifest/hash/license.

## Recovery Commands and APIs

The CLI exposes backup restore and index rebuild. Desktop maintenance exposes
generation recovery and retired cleanup with lease/report visibility. Engine
callers may invoke generation recovery before resuming pending import/index
work. A cleanup warning means a lease or inconsistency prevented deletion; it
does not authorize force deletion of an active generation.

