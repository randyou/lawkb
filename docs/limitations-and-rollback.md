# Known Limitations and Rollback Guide

## Current Release Boundary

Verified development baseline:

- Workspace tests, CLI smoke, SQLite/LanceDB authority/index flows, worker
  subprocess parsing, backup/restore, credentials/profile logic, and the
  FXC-backed Windows GPUI release build/window startup pass.
- Windows x64 has a local-acceptance self-signed per-user NSIS installer and
  clean-profile harness evidence covering silent install, installed payload
  verification, packaged BGE hybrid search, backup/restore, GPUI window
  startup, second-instance activation, no visible console windows, and
  uninstall while preserving the user workspace. This is not a clean Windows
  VM or a publicly trusted signed release.
- macOS packaging can produce a self-signed portable archive plus a standard
  `LawKB.app` and un-notarized UDZO DMG; the real arm64 runner verifies
  per-Mach-O and deep bundle signatures, strict codesign checks, and mounted
  DMG tree equality. That runner uses compiled Mach-O and embedding fixtures,
  so it does not establish full GPUI/BGE startup on a clean Mac or Apple
  notarization.
- The Linux x64 official package workflow builds an unsigned portable tar.gz
  and `.deb` with pinned BGE/ONNX Runtime resources. On Ubuntu runner it
  verified both package payloads and completed packaged CLI/worker BGE hybrid
  search, backup/restore/rebuild, GPUI window creation under Xvfb/software
  Vulkan, and rejection of a second process. Linux window activation, physical
  desktop/GPU behavior, and a root package install/upgrade/uninstall
  transaction remain unverified.
- Core CI and native GPUI build checks pass on Linux/macOS/Windows. The
  deterministic CycloneDX SBOM covers the locked Cargo graph; runtime/model
  assets remain governed by their platform package manifests and notices.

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
- no source synchronization, multi-user service, phone/web UI, automatic
  updater, MSI, or clean-VM/clean-Mac full-product acceptance;
- no public-CA Windows signing/timestamp or Apple Developer ID/notarization;
  the Windows NSIS installer, macOS `.app`/DMG, and Linux acceptance packages
  are local/community-acceptance artifacts until those gates and final
  resource-license review are complete;
- Windows and Linux/macOS packaging produce unsigned portable directories and
  archives by default; optional self-signed local wrappers are explicitly
  marked non-production. Cross-platform verification rejects mismatched or
  undeclared model/runtime files, while signing/notarization hooks require
  external credentials and do not replace clean-machine acceptance;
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

