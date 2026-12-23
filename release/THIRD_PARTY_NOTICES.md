# Third-party and data notices

## lawkb

The lawkb workspace is licensed under the MIT License as declared in
`Cargo.toml`. The full MIT license text is in the package root `LICENSE`.

## Core runtime libraries

- SQLite, embedded through `rusqlite`: public-domain SQLite.
- LanceDB 0.42.1 / Lance 15.0.0: Apache-2.0.
- GPUI Kit 1.0.0: Apache-2.0.
- Rust dependencies listed in the source `Cargo.lock`: under the licenses
  declared by their respective crates.
- DOCX/HTML/PDF extraction uses `zip`, `roxmltree`, `html2text`, and
  `pdf-extract` under their permissive MIT / Apache-2.0 licenses.

The locked Cargo dependency graph is enumerated with declared licenses,
sources, checksums, and dependency edges in `release/sbom.cdx.json`. See
[`docs/sbom-and-licenses.md`](../docs/sbom-and-licenses.md) for regeneration
and the release-asset notice requirements that the Rust SBOM does not cover.

## Optional runtime and model resources

Optional files are included only when declared in `release-manifest.json`.
The manifest records the file-level SHA-256, license, and source/version
metadata supplied during packaging.

- ONNX Runtime, when present: MIT, Microsoft Corporation.
- BGE embedding pack, when present: the base/ONNX conversion licenses recorded
  in its `embedding-pack.json` identify MIT for the pinned release. See the
  accompanying provenance and license texts for tokenizer attribution, the
  matching Chinese BERT vocabulary and Eigen source availability.
- GGUF model, when present: the license recorded in its sidecar model manifest.

The `china-laws` adapter is optional and never bundles upstream legal texts.
Upstream scripts/documentation are MIT; its legal-text data originates from
public government sources, is outside that MIT grant, is described upstream
for study/research, and must not be redistributed or used commercially without
reviewing the applicable source terms.
