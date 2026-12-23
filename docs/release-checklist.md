# Release and Offline Packaging Checklist

This checklist separates what is verified from what a final release must still
prove. The approved community signing policy is explicit: Windows publishes
the portable ZIP only, macOS publishes self-signed app/DMG artifacts, and
Linux publishes self-signed OpenPGP artifacts. It does not claim public-CA
Authenticode, Apple Developer ID, or notarization.

## 1. Source and CI Gates

Run from a clean checkout of the release tag:

```powershell
cargo fmt --all -- --check
python tools/check_dependency_directions.py
cargo fetch --locked
python tools/generate_sbom.py --check
cargo test --workspace --offline
cargo clippy --workspace --all-targets --offline -- -D warnings
python -m unittest discover -s tools -p "test_*.py" -v
```

The core CI workflow performs these checks on Ubuntu, macOS, and Windows. A
green local Windows run does not replace observing the matrix result.

## 2. Release Inventory

`release/manifest.dev.json` is an auditable development inventory, not a signed
artifact manifest.

```powershell
python tools/check_release_manifest.py release/manifest.dev.json --mode development
```

Development mode intentionally reports unresolved items as warnings. Release
mode is fail-closed:

```powershell
python tools/check_release_manifest.py release/manifest.dev.json --mode release
```

Signing and notarization are closed by the community policy. The current
example is still expected to fail strict `--mode release` because final
model-pack redistribution approval, clean-machine full-product validation, and
rollback sign-off remain unresolved. Before a final release:

1. replace `artifact: null` with packaged relative paths, sizes, and SHA-256;
2. mark only tested platforms `verified` and attach evidence;
3. freeze the embedding model/runtime/license and remove the blocking
   `production-embedding-model-pack` entry;
4. include dictionary/parser/runtime files required by that model;
5. keep optional embedded generation separate if it is not part of the package;
6. run `--mode release` successfully against a staging release directory.

For community tags, `python tools/verify_release_package.py <dir> --mode
community` enforces the platform signature policy while keeping the remaining
non-signing release blockers visible as warnings.

Model weights, dictionaries, native libraries, and binaries are not stored in
Git. They must be versioned and checksummed as release inputs.

### Pinned community.6 inventories

The [per-platform acceptance inventories](../release/community.6/) reference the
immutable manifest hashes in the [hosted profile](../reports/acceptance/rc1-community6-profile.json).
They are specific to community.6 and schema 4. The source inventory stays
unchanged. Never replace a manifest inside a distributed or signed archive.

After checking that [run 51264797507](https://github.com/randyou/lawkb/actions/runs/51264797507)
succeeded, use a fresh output directory to reproduce the inventory. GitHub
retains the input artifacts for a limited period.

```powershell
gh run download 51264797507 --repo randyou/lawkb --pattern "offline-*" --dir .tmp/offline-evidence
python tools/rc_inventory.py .tmp/offline-evidence --commit ba4d26ff525a007b96f35ea0458c1e6c6d9e8f0a --run 51264797507 --output .tmp/offline-inventory
python tools/check_release_manifest.py .tmp/offline-inventory/manifest.windows-x86_64.json --mode release --root .tmp/extracted-windows-package
```

Use the corresponding extracted root for each platform. The workflow checks
component bytes before exporting evidence. The generator validates those
records and manifest structure without accessing binaries. Strict validation
is expected to reject the pending model redistribution decision. Repeat the
full verification against the actual RC archives before distribution.

## 3. Build and Package

- CLI: build `lawkb-cli` and `lawkb-worker` for the target.
- Desktop: build `lawkb-desktop --features gpui-ui`.
- Windows portable package: run `scripts/package-windows.ps1` and then the
  packaged `verify-package.ps1`; see
  [offline-packaging.md](offline-packaging.md). Community policy publishes
  **only the portable ZIP**; it does not publish the local-acceptance NSIS
  installer. The installer scripts remain diagnostic/clean-profile tools, not
  release inputs.
- Windows shaders: expose Microsoft's x64 `fxc.exe` as `GPUI_FXC_PATH` or use
  the repository helper, which searches `PATH` and the Windows SDK. DXC is not
  runtime-compatible: its DXIL output makes D3D11 `CreateVertexShader` fail
  with `E_INVALIDARG`, leaving a live process with no window.
- Linux: `scripts/package-linux-official.sh` assembles a portable tar.gz and
  `.deb`, passes `--external-self-signed`, then
  `tools/sign_linux_self_signed_release.py` creates ephemeral OpenPGP
  detached `.asc` signatures, `SHA256SUMS`, exported public key, and signing
  evidence. `linux-official-package.yml` captures Ubuntu x64 package/BGE/Xvfb
  smoke; OpenPGP verification and hosted ephemeral root install/use/remove are
  now covered. Physical desktop/GPU performance, window activation, and
  cross-version upgrade/downgrade remain required. See
  [linux-packaging.md](linux-packaging.md).
- macOS community releases use `scripts/package-macos-self-signed.sh` to
  produce the portable tar.gz plus a self-signed `LawKB.app` and un-notarized
  DMG with deep `codesign`, mounted-image, and public-certificate evidence.
  No Developer ID or notarization is required by this policy; Gatekeeper may
  still warn. `community-release.yml` now fetches pinned BGE/ORT, builds the
  self-signed app/DMG, and runs the packaged CLI backup/restore plus GPUI
  window/second-instance smoke on its arm64 runner before upload; the separate
  runtime workflow is manual/feature-only. Physical Mac/GPU and focus-restore
  remain open.
- Confirm the installed CLI can locate `lawkb-worker` through an adjacent
  binary or `LAWKB_WORKER_BIN`.
- Verify the deterministic Cargo SBOM with
  `python tools/generate_sbom.py --check`; attach platform manifests and
  notices for ONNX Runtime, model weights/tokenizer, optional GGUF, and system
  runtime files. Apply the platform community signing policy described above.

The repository does not publish an MSI or NSIS installer and has no automatic
updater. Windows public artifacts are portable ZIPs; macOS app/DMG and Linux
tar.gz/deb use explicit self-signed community evidence without public trust.

## 4. Offline Acceptance

### Community tag release artifacts

`community-release.yml` runs for `v*` tags and manual dispatch. It builds:

- Windows: unsigned portable ZIP only, verified with `--mode community`;
- macOS: self-signed portable tar.gz, `LawKB.app`, and un-notarized DMG with
  bundle/DMG evidence;
- Linux: hash-pinned BGE/ORT tar.gz and `.deb`, smoke-tested, then signed with
  ephemeral self-signed OpenPGP detached signatures, public key, `SHA256SUMS`,
  and signing evidence.

The legacy unsigned `release-packages.yml` no longer triggers on tags and is
only a manual diagnostic. These community artifacts are not a substitute for
clean-machine offline acceptance.

Separate acceptance evidence is recorded in:

- `reports/acceptance/windows-clean-machine-smoke.md` and
  `reports/acceptance/windows-clean-profile-evidence.json` for the build-host
  isolated-profile NSIS flow (not a clean VM);
- `reports/acceptance/macos-self-signed-packaging.md` for the arm64 macOS
  bundle/DMG mechanics run with Mach-O and embedding fixtures (not full
  GPUI/BGE on a clean Mac);
- `docs/linux-packaging.md` for the Ubuntu x64 official tar.gz/deb build,
  extracted-package BGE/backup/Xvfb-window smoke, and Linux limits;
  exact artifact hashes and downloaded evidence are in
  `reports/acceptance/linux-official-package.md`.

On each claimed platform, disconnect networking and verify:

1. initialize a workspace;
2. import `.md`/`.txt` through the adjacent worker;
3. build and search an index;
4. open results and read original objects;
5. create/edit a note and show its anchor/review state;
6. create and restore an authority backup into a new directory;
7. rebuild the index after restore;
8. start the desktop app and exercise import/search/read/backup;
9. verify no implicit model download occurs.

The no-download default uses `local-hash-char-ngram-v1`. A verified BGE
Chinese pack can be enabled explicitly; passing smoke tests does not establish
that either option meets final semantic/refusal quality gates.

Run the checksum-frozen real-law holdout exactly once for each candidate
system using `tools/run_real_corpus_eval.py ... --run-frozen-acceptance` as
documented in [real-corpus-evaluation.md](real-corpus-evaluation.md). The
2026-12-19 five-law run under the final BGE rule reached answerable sufficient
`12/12` and safe refusal `4/4`; the hash baseline remained `3/4`. Do not clear
the release gate by editing acceptance labels, and keep expanding the
independent frozen sample and adversarial negatives.

## 5. Optional Model Resources

- Embedding packs follow `docs/embedding-model.md`; file hashes, license,
  dimension, preprocessing, and runtime must be fixed.
- Embedded GGUF packs follow `docs/embedded-model.md`.
- `embedded-llama` remains default-off. Windows GNU native build/tests and a
  real GGUF smoke passed; broader native cross-platform packaging remains open.
- `scripts/package-windows.ps1` and `tools/package_release.py` reject
  embedding/ONNX/GGUF files without matching manifests, hashes, licenses, and
  required runtime declarations.
- Keys are stored in the OS credential store or environment variables, not in
  workspace backup/manifests.

## 6. Upgrade, Rollback, and Incident Response

Before upgrading, create an authority backup. Never use a raw directory copy
while import or index work is running.

If a new binary cannot open or migrate a workspace:

1. stop the app and any worker;
2. preserve the failed workspace and migration logs;
3. restore the pre-upgrade authority backup into a new directory;
4. open the restored directory and rebuild the derived index;
5. do not downgrade the SQLite database in place or delete authoritative
   objects.

If retrieval is unavailable, keep authority browsing available. Do not present
dense-only neighbours as sufficient evidence. An index failure must remain
`pending` or `failed`; use recovery/cleanup only on non-active generations.

