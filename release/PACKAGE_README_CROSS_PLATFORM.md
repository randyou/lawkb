# lawkb {{VERSION}} offline package for {{PLATFORM}}

This is an **unsigned development package** built from profile `{{PROFILE}}`.
It is hash-verified at assembly time and is not a signed or notarized release.

## Contents

- `bin/`: CLI, managed worker, desktop application, and any explicitly
  declared runtime library (Windows binaries use `.exe`);
- `config/evidence-policy.json`: versioned app-owned evidence-gate tuning
  loaded automatically by the CLI and desktop app;
- `models/embedding/` and `bin/onnxruntime.*`: only when a verified semantic
  embedding pack was supplied explicitly;
- `models/embedded/`: only when an embedded GGUF package was supplied
  explicitly;
- `release-manifest.json`: file sizes, SHA-256 hashes, licenses, signing state,
  and optional-resource declarations;
- `verify-package.py`: cross-platform offline integrity verifier;
- `LICENSE` and `THIRD_PARTY_NOTICES.md`: MIT project license, third-party
  notices, and external-data boundaries.

The default package contains no downloaded model weights or ONNX Runtime
library.

## Verify

```sh
{{VERIFY_COMMAND}}
```

Reject the package if verification fails. A development package reports
expected release warnings for pending signing, notarization, and final
acceptance.

## Run

On Linux/macOS:

```sh
./bin/lawkb-cli --workspace ./data init
./bin/lawkb-cli --workspace ./data import ./document.md \
  --status effective --effective-from 2020-01-01 --index
./bin/lawkb-cli --workspace ./data search "your query" --explain
./bin/lawkb-desktop
```

On Windows, use `.exe` suffixes and the corresponding PowerShell invocation.
Keep the worker beside the CLI/desktop binary; the launcher resolves it
locally without checking out or rebuilding the source tree.

The packaged `config/evidence-policy.json` is an application resource, not a
user preference. Edit or replace it and restart the app/CLI process to try a
validated tuning without rebuilding; an update replaces it with the package
version. Invalid selected configuration fails closed. For one-off development
evaluation, `--evidence-policy FILE` or `LAWKB_EVIDENCE_POLICY` selects an
explicit file without persisting it.

## Optional local models

When a verified pack is declared in `release-manifest.json` and packaged at
`models/embedding`, the CLI/desktop automatically discovers it. Explicit
selection still takes precedence:

- set `LAWKB_EMBEDDING_PACK` to override the packaged `models/embedding`;
- point `ORT_DYLIB_PATH` at `bin/onnxruntime.dll`,
  `bin/libonnxruntime.so`, or `bin/libonnxruntime.dylib` when the worker cannot
  discover the adjacent runtime library;
- use `--embedding-pack` for an explicit CLI indexing/search selection;
- packaged GGUF files require the matching embedded-enabled worker and
  runtime libraries declared in `release-manifest.json`.

Switching the embedding model requires rebuilding the local index generation.
Review the license recorded for every optional model/runtime before
redistributing it.

## Archive and rollback

The sibling archive is `{{ARCHIVE}}`; its SHA-256 is recorded in
`{{ARCHIVE}}.sha256`. Notarization, when requested, is recorded in
`{{ARCHIVE}}.notarization.json` after the archive hook succeeds.

To roll back an update, stop the app, retain the authority data directory,
restore the previous verified package, and rebuild only the derived index.
Never delete the authoritative workspace to recover from an index failure.
