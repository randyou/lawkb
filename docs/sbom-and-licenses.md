# SBOM and Third-Party License Inventory

`release/sbom.cdx.json` is a deterministic CycloneDX 1.5 inventory of every
Cargo package in the locked dependency graph. It records the declared license
expression, Cargo source, checksum when available, package URL, and direct
dependency edges for all six LawKB workspace crates.

Regenerate or verify it from the repository root:

```powershell
python tools/generate_sbom.py
python tools/generate_sbom.py --check
python -m unittest tools.test_generate_sbom
```

The generator invokes `cargo metadata --format-version 1 --locked --offline`, so
a stale lockfile or uncached dependency fails instead of silently changing the
inventory. The serial number is derived from the normalized SBOM content; no
wall-clock timestamp is embedded, which makes `--check` suitable for CI.

## v0.2 Windows desktop resource build inventory

The Windows desktop icon build adds `embed-resource` 3.0.12 (MIT) and six
newly resolved transitive Cargo packages. Regeneration increases the locked
inventory from 650 to 657 components with no removals. The seven declarations
are MIT or MIT OR Apache-2.0; these are recorded supplier declarations, not
independent legal approval. The generator, lockfile and reproducibility check
remain the source of truth. Build dependencies are not extra shipped runtime
components merely because they appear in this inventory.

## Scope and Release Gate

This SBOM covers Rust crates, including target-specific and development
dependencies resolved from `Cargo.lock`. It is not a legal approval or a
complete product bill of materials by itself. A signed release must attach the
platform package manifest for:

- ONNX Runtime shared libraries and their third-party notices;
- the selected BGE model files, tokenizer assets, hashes, and upstream license;
- optional GGUF model files and the `llama.cpp` native runtime;
- MSVC/MinGW or other system runtime components redistributed in the package;
- JavaScript or other build-time assets if a future frontend adds them.

Declared Cargo license expressions are retained verbatim in each component's
`lawkb:cargo:license-declared` property. Legacy slash-separated alternatives
are normalized to SPDX `OR` only in the CycloneDX `licenses.expression` field.
An unresolved runtime/model asset remains a release blocker until its version,
hash, license, and redistribution notice are recorded in the platform manifest.
