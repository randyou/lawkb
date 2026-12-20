# Known Limitations and Rollback Guide

## Current Release Boundary

Verified development baseline:

- Workspace tests, CLI smoke, SQLite/LanceDB authority/index flows, worker
  subprocess parsing, backup/restore, credentials/profile logic, and the
  FXC-backed Windows GPUI release build/window startup pass.
- Windows x64 community releases publish only the portable ZIP; Authenticode
  and the NSIS installer are not public release inputs. A local-acceptance
  self-signed per-user NSIS installer and clean-profile harness remain
  diagnostic evidence for silent install, packaged BGE hybrid search,
  backup/restore, GPUI startup, second-instance activation, console-window
  behavior, and uninstall preservation. They do not turn the NSIS package into
  a published artifact or establish clean-VM acceptance.
- macOS packaging produces a self-signed portable archive plus a standard
  `LawKB.app` and un-notarized UDZO DMG. The hosted arm64 runtime workflow
  builds the real release binaries with the pinned BGE pack and ONNX Runtime,
  verifies codesign/DMG, runs packaged BGE hybrid and backup/restore, and opens
  a real GPUI window with second-instance rejection. Physical Mac/GPU and
  focus-restore behavior remain unverified. Community policy publishes these
  explicitly self-signed, un-notarized artifacts without claiming Apple
  Developer ID or Gatekeeper public trust.
- The Linux x64 community workflow builds portable tar.gz and `.deb` artifacts
  with pinned BGE/ONNX Runtime resources, then signs the archive, Debian
  package, evidence manifest, and `SHA256SUMS` with an ephemeral self-signed
  OpenPGP key and exported public key. The Ubuntu runner smoke covers packaged
  CLI/worker BGE hybrid search, backup/restore/rebuild, GPUI window creation
  under Xvfb/software Vulkan, and rejection of a second process. Signatures do
  not claim a third-party trust chain; Linux window activation, physical
  desktop/GPU/focus-restore behavior and cross-version upgrade/downgrade remain
  unverified. Ephemeral root install, installed BGE smoke, removal, and
  sentinel preservation are verified by the hosted lifecycle job.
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
  updater, MSI, or physical clean Windows/macOS hardware acceptance;
- public-CA Windows signing/timestamp and Apple Developer ID/notarization are
  intentionally not claimed and are not blockers under the approved community
  policy. Windows publishes the portable ZIP only; macOS and Linux publish
  self-signed artifacts with public verification material. Users must not
  interpret these signatures as third-party identity or reputation;
- default development packaging remains unsigned; community release workflows
  apply the platform signing policy. Cross-platform verification rejects
  mismatched or undeclared model/runtime files, while self-signed trust does
  not replace clean-machine, rollback, or resource-license acceptance;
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

