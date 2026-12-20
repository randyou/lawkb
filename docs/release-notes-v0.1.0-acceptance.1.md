# LawKB 0.1.0-acceptance.1 release notes

Date: 2026-12-19

## Release status

This is an **acceptance snapshot** used to evaluate the offline desktop/CLI
workflow, hybrid retrieval, evidence refusal, and rollback behavior. The
approved community signing policy closes the formal signing/notarization gate:
Windows publishes portable ZIP only, macOS publishes self-signed app/DMG
artifacts, and Linux publishes self-signed OpenPGP artifacts. Public
Authenticode/Developer ID trust is not claimed. Clean-machine full-product
acceptance, developer legal review of broader evaluation data, and final
redistribution approval for optional model/runtime assets remain open gates.

## Community validation update (2026-12-20)

- Re-downloading manual `community-release` run `50491579814` verified the
  Windows portable ZIP and macOS self-signed tar/app/DMG hashes and evidence,
  but exposed a Linux upload omission: three detached `.asc` files were written
  outside `dist/signing/*`. The signer now places all four required `.asc`
  files in `dist/signing/`; a replacement Linux run and future tag must use
  this fixed path.
- The hosted Windows runner now expands the published portable ZIP and runs
  CLI/worker/backup/GPUI/second-instance/no-console-window smoke before upload.
- The `community-release.yml` macOS job and the manual macOS runtime workflow
  now include the hash-pinned BGE pack and ONNX Runtime, verify the self-signed
  app/DMG, run packaged BGE hybrid and backup/restore, and observe a real GPUI
  window plus second-instance exit before publishing tag artifacts.
- The Linux workflow verifies all OpenPGP signatures in a fresh keyring and
  exercises ephemeral root `.deb` install, installed BGE smoke, removal, and
  user-sentinel preservation. Cross-version upgrade/downgrade and physical
  GPU/window-raise behavior remain open.

## Included capabilities

- Offline workspace with immutable source objects, SQLite authority metadata,
  revisions, notes, tombstones, backup, staged restore, and index rebuild.
- Hybrid retrieval using deterministic BM25 + dense vectors with RRF, fixed
  generation leases, metadata filters, exact lookup, and explicit fallback to
  real lexical-only search when dense retrieval is unavailable.
- GPUI desktop and CLI on the shared application layer: open workspace, import,
  index, search, inspect authoritative text, notes, model setup, maintenance,
  backup, and restore.
- Text/Markdown input plus worker extraction for DOCX, HTML, and text-layer
  PDF; OCR, encrypted PDFs, and complex layout reconstruction are excluded.
- Optional local BGE-small Chinese ONNX embedding pack and ONNX Runtime with
  app-owned configuration under `config/evidence-policy.json`.
- Pluggable answer generation: local/offline workspace remains usable without
  a model; DeepSeek/OpenAI-compatible endpoints require explicit consent;
  `embedded-llama` remains an experimental default-off feature.
- Evidence gating and safe refusal. Development and frozen smoke results are
  recorded in `reports/eval/`; they are project-authored acceptance sets, not
  a substitute for representative expert-reviewed legal benchmarks.

## Platform acceptance status

### Windows x64

The acceptance ZIP contains the release CLI, BGE-enabled worker, GPUI desktop,
verified BGE/ONNX Runtime resources, app-owned policy configuration, manifest,
notices, and standalone verifiers.

| Artifact | Size (bytes) | SHA-256 |
|---|---:|---|
| Portable acceptance ZIP | 314,010,003 | `401c14a5b57e85eed3c4261bbddada6a6123a93ab2972c8f6026200ae43839c7` |
| Per-user NSIS installer (diagnostic only; not published) | 311,465,304 | `e6b6f41e93f1acf96e09f10a6cbab87133728b94679bab598b84baf7368f2b73` |

The installer is Authenticode self-signed with an ephemeral/local acceptance
certificate, has no trusted timestamp, and its auto-generated uninstaller is
not separately signed. Clean-profile evidence covers silent install, installed
payload verification, packaged BGE hybrid search, backup/restore/rebuild,
visible GPUI window startup, second-instance activation, zero observed visible
console windows, and uninstall while preserving user data. The registry and
shortcut effects were written under an isolated profile with a temporary real
HKCU uninstall key; this is not a clean Windows VM. Under the community policy,
only the portable ZIP is published and NSIS remains a local diagnostic tool.

Reports:

- `reports/acceptance/windows-x64-selfsigned-acceptance-0.1.0-acceptance.1.md`
- `reports/acceptance/windows-installer-selfsigned-smoke.md`
- `reports/acceptance/windows-clean-machine-smoke.md`

### macOS

The self-signed local packaging path produces the portable archive, a standard
`LawKB.app`, and an un-notarized UDZO DMG. Bundle resources are discovered from
`Contents/Resources`; `Contents/MacOS` contains the three binaries plus
`libonnxruntime.dylib` for the app layout. The real arm64 `macos-latest`
workflow creates an ephemeral RSA-3072/SHA-256 identity, signs every Mach-O
and the total bundle, passes `codesign --verify --deep --strict`, verifies the
DMG after read-only mount, and verifies the self-signed package with the
community release policy. The signing status is
`self-signed-community-release`; no public trust is implied.

The runner evidence uses compiled Mach-O fixtures and a synthetic embedding
pack to validate packaging/signing mechanics; a full GPUI+BGE build and
clean-Mac desktop launch are not yet verified. No Apple Developer ID,
notarization ticket, or Gatekeeper public trust is claimed. First launch may
require explicit per-machine trust or quarantine handling; do not disable
Gatekeeper globally.

Report and evidence:

- `reports/acceptance/macos-self-signed-packaging.md`
- macOS workflow run `50483211351`

### Linux x64

The dedicated Ubuntu x64 workflow (`50480383132`, source revision `949a0e47`)
built the release CLI, BGE-enabled worker, and GPUI desktop; downloaded and
hash-verified the pinned BGE/ONNX Runtime resources; and produced a portable
archive plus a Debian package. This earlier acceptance run predates the
community OpenPGP signing step; `community-release.yml` now adds ephemeral
self-signed detached signatures, `SHA256SUMS`, public key, and signing evidence.

| Artifact | Size (bytes) | SHA-256 |
|---|---:|---|
| Portable tar.gz | 298,128,217 | `9be9f096b90e6d645191f7e24ff701cda1a92628e9ed12f2587839a417810404` |
| `.deb` (acceptance snapshot before community signing) | 201,060,646 | `dc0b2c555ff5eaa9f076e96023d50a2f9e56eaa7e7eebd68bcd521a83d8335f1` |

The packaged tree has 8 manifest components, 16 files, and 11 declared
artifacts. Both packaged verifiers passed and the `.deb` payload hashes match
the portable tree. With `PATH=/usr/bin:/bin` and no worker/embedding/runtime
override variables, the extracted package imported five authoritative blocks,
selected the bundled 512-dimensional BGE fingerprint, returned `mode=hybrid`
with five sufficient hits, displayed the expected authoritative text, and
completed backup, restore, rebuild, and restored hybrid search.

Under Xvfb with Mesa software Vulkan, the packaged GPUI process logged
`GPUI window opened`; a second process exited `0` while reporting the existing
instance. Linux activation is currently recorded as unavailable rather than
claiming the first window was focused. The `.deb` is not installed by a root
package transaction in this workflow. Checksums are integrity evidence; the
community pipeline signs final artifacts separately with a self-signed
OpenPGP key. This is a hosted-runner/software-display
acceptance, not a clean desktop VM, physical Wayland session, or GPU
performance result. See `docs/linux-packaging.md` and
`reports/acceptance/linux-official-package.md`.

## Supply chain and license inventory

- `release/sbom.cdx.json` is a deterministic CycloneDX 1.5 inventory of all
  locked Cargo packages (650 components at this snapshot), including declared
  license expressions, source/checksum where available, package URLs, and
  direct dependency edges.
- `python tools/generate_sbom.py --check` is enforced in three-platform core
  CI; line-ending normalization prevents Windows checkout differences from
  producing false drift.
- The Cargo SBOM does not replace package manifests for ONNX Runtime, BGE
  weights/tokenizer assets, optional GGUF/`llama.cpp`, or system runtime
  libraries. See `docs/sbom-and-licenses.md` and `release/THIRD_PARTY_NOTICES.md`.
- Checksums prove integrity; macOS codesign and Linux OpenPGP signatures under
  the community policy are self-signed evidence, not third-party identity or
  reputation. The source and curated notices are under the repository MIT
  license, while third-party assets remain under their own terms.

## Important limitations

- Published community artifacts do not claim public-CA Windows
  Authenticode/timestamp or Apple Developer ID/notarization; there is no MSI,
  automatic updater, or true clean Windows/macOS VM acceptance yet.
- No OCR, encrypted/complex PDF layout reconstruction, automatic source
  synchronization, multi-user service, or phone/web UI.
- `embedded-llama` is experimental/default-off and excluded from the default
  package; Windows GNU build and real GGUF smoke exist, while broader native
  platform packaging remains open.
- Retrieval/refusal quality evidence is small and self-authored. Do not treat
  smoke/acceptance scores as a formal legal-advice accuracy or miss-rate claim.
- Linux package acceptance uses a hosted Ubuntu runner, Xvfb, and software
  Vulkan; it does not establish a physical desktop/GPU distribution or a
  root-installed `.deb` upgrade/uninstall transaction.

## Upgrade and rollback

Create an authority backup before upgrading. Stop the desktop/CLI and workers,
open the new version on a copy if validating a migration, and never downgrade
a newer SQLite schema in place. If migration or startup fails, preserve the
failed workspace and restore the pre-upgrade authority backup into a new
directory with the previous binary; rebuild the derived index and run a known
search fixture before resuming work.

Detailed recovery boundaries and commands are in
`docs/limitations-and-rollback.md` and `docs/release-checklist.md`.
