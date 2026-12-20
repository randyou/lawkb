# macOS community runtime acceptance with BGE and GPUI

Date: 2026-12-20  
Workflow run: `50642670678`  
Source commit: `561cb376040bc3df65295232f5011c1f743b15ff`  
Branch: `feature/macos-community-runtime-smoke`  
Runner: GitHub Actions `macos-latest`, arm64  
Result: **passed** for the hosted clean-macOS runner scope below

## What passed

`.github/workflows/macos-community-runtime.yml` built the real release CLI,
`fastembed-embeddings` worker, and GPUI desktop from Rust sources, downloaded
hash-pinned BGE and ONNX Runtime resources, created an ephemeral self-signed
identity, signed the three binaries plus app bundle, and produced a portable
tar.gz, `LawKB.app`, and un-notarized UDZO DMG. Every job step completed
successfully, including resource verification, community package verification,
deep/strict codesign verification, DMG mount verification, packaged CLI BGE
smoke, and GPUI/second-instance smoke.

This is the first macOS CI result that exercises a complete real GPUI release
binary and real BGE inference rather than Mach-O fixtures or a synthetic
embedding pack.

## Pinned resources

- BGE pack: `BAAI/bge-small-zh-v1.5`, revision
  `46fbe35fd4374a00fee7de77dfddaeb6dd6a2c59`, model SHA-256
  `1294ea4b6331115a353d81f96b85e8c8d7fdcc284453d5b2fab5b016230aad38`.
- ONNX Runtime archive: `onnxruntime-osx-arm64-1.31.0.tgz`, 36,549,009 bytes,
  SHA-256 `1031b36dd3bdaa8d976a6130d9cf2a05e9be320b93ae804f8427b91dc3432afc`.
- Extracted `libonnxruntime.1.31.0.dylib`: 44,830,288 bytes, raw SHA-256
  `2a50a63e7f41f8d4d551d3ee47248df3864f6540109fce8ad520ca3b51af4b70`,
  validated as 64-bit little-endian arm64 Mach-O before packaging.

The generic packager now builds `lawkb-worker` with
`fastembed-embeddings` whenever an embedding pack is requested. Previously it
built the worker without that feature, which would have left the Mac app with
resources but no working BGE worker.

## Package and signing evidence

The portable archive is 259,789,183 bytes with SHA-256
`bda4f2b32fec12af7a8801ab9c49553b544a3e3f04d5588d07b15979cd51cc22`.
`verify_release_package.py --mode community` accepted 10 components, 18 files,
and 13 declared artifacts with `signed=true`.

The app bundle tree SHA-256 is
`cb6baddf6f950541d1ef05beabfd062598413b6a47ce8978fef8e0f0c9a2dcf8` and
contains the configured self-signed authority `LawKB Community Release` for:

| Bundle executable | Signed SHA-256 |
|---|---|
| `Contents/MacOS/lawkb-cli` | `44d3338c7cef100c1df54a43d4aa5ba636c3c260f5bbde6ab540a9e270aeaf25` |
| `Contents/MacOS/lawkb-worker` | `0994ffced948754ade4cb82349f23627b24e3b5d844e34139af3a585ec1574d1` |
| `Contents/MacOS/lawkb-desktop` | `d32a7d259a0c73d6b197f240db228d3dce963813722cea3fd4e8c652315a58d9` |
| `Contents/MacOS/libonnxruntime.dylib` | `d0b2570a38985af40f4663a7b9fc9d01e5a7c33bc7943aac4086c6f70487f300` |

The certificate/identity hashes are
`326479f6f491ff094d40a82352bb1ec168a34c39fc09f8ad44ef3e1268590c83` and
`c8dc1bf7e726e340ad79ddb35d38611a3a4be092`. Deep/strict `codesign` and DMG
mount re-verification passed. The DMG is 289,078,927 bytes with SHA-256
`912c079dc7217d264f49100d63009ce60c9f50844006db63074442f00ca8733c`.

Signing remains explicitly untrusted/self-signed: `notarized=false`,
`timestamped=false`, `full_chain_trusted=false`, and the temporary private key
or keychain is removed by the packaging script.

## Isolated CLI and BGE smoke

`tools/smoke_macos_release.py` extracted the portable archive into a new work
directory with isolated `HOME`, `TMPDIR`, XDG paths, `PATH=/usr/bin:/bin`, and
without `ORT_DYLIB_PATH`, `LAWKB_WORKER_BIN`, or `LAWKB_EMBEDDING_PACK`.

The packaged CLI completed:

1. fresh workspace initialization;
2. import of the self-authored five-block Chinese fixture and publication of
   index generation `1872ef5a-25bc-5114-955e-2a2e624b9d65`;
3. automatic selection of the bundled BGE fingerprint
   `BAAI/bge-small-zh-v1.5@1.0.0-qdrant-46fbe35f:fastembed-8.0.0-ort-dynamic-cpu:aa8a96c766c6:512`
   and tokenizer `fastembed-tokenizer-json:48cea5d44424912a:512`;
4. `mode=hybrid`, `evidence_status=sufficient`, five hits, top result containing
   `提前三十日`, with dense rank/similarity retained;
5. authoritative `show` containing the expected labor text;
6. backup, restore into a new workspace, index rebuild, and restored hybrid
   search with sufficient evidence.

This proves that the self-signed portable artifact discovers and runs its
adjacent arm64 ONNX Runtime and BGE pack without development environment
overrides. It is a synthetic integration smoke, not a legal-accuracy benchmark.

## GPUI and single-instance smoke

The packaged `LawKB.app/Contents/MacOS/lawkb-desktop` was launched directly in
an isolated user environment. Its startup log recorded:

```text
entering desktop main
GPUI event loop entered
GPUI initialization completed
GPUI window creation requested
GPUI window opened
```

The first process stayed alive after opening the window. A second process
using the same isolated instance lock exited `0`, logged that the existing
process owned the lock, and recorded `existing desktop activation was
unavailable`. Window activation/raise is currently implemented only for
Windows, so macOS focus restoration is not claimed.

## Limits and remaining work

- This is a GitHub-hosted arm64 macOS VM, not a physical clean Mac, GPU
  performance run, or manual UI acceptance.
- The self-signed identity is ephemeral per package invocation; Gatekeeper
  public trust and notarization are intentionally not claimed.
- macOS second-instance rejection works, but non-Windows activation/focus
  remains unavailable and is recorded explicitly.
- `production-embedding-model-pack` and full offline-release sign-off remain
  visible warning gates in the package manifest; this smoke does not clear
  final redistribution review or representative legal evaluation.

## Reproduction

The run is manually dispatchable and also triggers on relevant changes to the
macOS feature branch/main paths:

```bash
gh workflow run macos-community-runtime.yml \
  --repo randyou/lawkb \
  --ref feature/macos-community-runtime-smoke \
  -f version=0.1.0-community.1
```
