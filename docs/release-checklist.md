# Release and Offline Packaging Checklist

This checklist separates what is verified in the repository from what a signed
distribution must still prove. It must not be used to claim that an unverified
platform or model is shipped.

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

The current example is expected to fail release mode because final model-pack
redistribution approval, public-CA/Developer ID signing and notarization,
clean-machine full-product validation, and rollback sign-off remain
unresolved. Before a real release:

1. replace `artifact: null` with packaged relative paths, sizes, and SHA-256;
2. mark only tested platforms `verified` and attach evidence;
3. freeze the embedding model/runtime/license and remove the blocking
   `production-embedding-model-pack` entry;
4. include dictionary/parser/runtime files required by that model;
5. keep optional embedded generation separate if it is not part of the package;
6. run `--mode release` successfully against a staging release directory.

Model weights, dictionaries, native libraries, and binaries are not stored in
Git. They must be versioned and checksummed as release inputs.

## 3. Build and Package

- CLI: build `lawkb-cli` and `lawkb-worker` for the target.
- Desktop: build `lawkb-desktop --features gpui-ui`.
- Windows portable package: run `scripts/package-windows.ps1` and then the
  packaged `verify-package.ps1`; see
  [offline-packaging.md](offline-packaging.md). The generated package and
  manifest are deliberately unsigned/fail-closed for release mode. The
  self-signed per-user NSIS local-acceptance installer can then be built with
  `scripts/build-windows-installer.ps1`; use
  `scripts/test-windows-clean-profile.ps1` for isolated-profile install,
  packaged BGE/backup/GPUI/single-instance, no-console-window, and uninstall
  preservation evidence. It is not a clean-VM or public-CA result.
- Cross-platform portable package: on Linux/macOS run
  `scripts/package-unix.sh --profile release` (or
  `python3 tools/package_release.py --platform ...` with explicit binaries),
  then run the packaged `python3 verify-package.py .`. Production wrappers must
  pass `--sign-command` (and macOS `--notarize-command`) and are expected to
  use `--require-signed` / `--require-notarized`.
- Windows shaders: expose Microsoft's x64 `fxc.exe` as `GPUI_FXC_PATH` or use
  the repository helper, which searches `PATH` and the Windows SDK. DXC is not
  runtime-compatible: its DXIL output makes D3D11 `CreateVertexShader` fail
  with `E_INVALIDARG`, leaving a live process with no window.
- Linux: `scripts/package-linux-official.sh` assembles a portable tar.gz and
  unsigned `.deb` from bounded build, GPUI, worker, BGE, and ONNX Runtime
  inputs. `linux-official-package.yml` captures an Ubuntu x64 extracted-package
  smoke and Xvfb/software-Vulkan window startup; a clean physical desktop or
  Wayland acceptance run remains required. See
  [linux-packaging.md](linux-packaging.md).
- macOS local acceptance may use `scripts/package-macos-self-signed.sh` to
  produce the portable tar.gz plus a self-signed `LawKB.app` and un-notarized
  DMG with deep `codesign` and mounted-image evidence; production still
  requires Developer ID signing/notarization, a clean-Mac GPUI/BGE startup
  acceptance on real hardware, and removal of all local-acceptance trust
  caveats.
- Confirm the installed CLI can locate `lawkb-worker` through an adjacent
  binary or `LAWKB_WORKER_BIN`.
- Verify the deterministic Cargo SBOM with
  `python tools/generate_sbom.py --check`; attach platform manifests and
  notices for ONNX Runtime, model weights/tokenizer, optional GGUF, and system
  runtime files. Then sign binaries and the installer with release credentials.
- Build the Windows per-user NSIS installer from the verified portable
  package with `scripts/build-windows-installer.ps1`; validate silent install,
  installed payload verification, shortcuts, uninstall preservation, desktop
  startup, and single-instance activation. Self-signing is acceptable only for
  local acceptance.

The repository has no MSI, automatic updater, public-CA Windows signing key,
or provisioned Apple Developer ID/notarization credentials. The Windows NSIS
installer and macOS `.app`/DMG workflow produce explicitly self-signed local
acceptance artifacts; Linux tar.gz/deb and default portable frontends remain
unsigned. External wrapper hooks record signed/notarized status without placing
secrets in package files.

## 4. Offline Acceptance

### Unsigned CI release artifacts

`release-packages.yml` is manually dispatchable and runs for `v*` tags. It
builds release `lawkb-cli`, default `lawkb-worker`, and GPUI
`lawkb-desktop` on Ubuntu, macOS, and Windows, assembles their portable
archives with `tools/package_release.py`, verifies each archive hash, and
uploads artifacts for 30 days. A `v*` tag also publishes the verified unsigned
archives and `.sha256` sidecars to a GitHub Release.
Package jobs use a 180-minute timeout to cover cold release builds on hosted
runners; a 60-minute timeout was too short for the Windows/macOS matrix jobs.

These artifacts do not contain model weights, ONNX Runtime, or a code-signing
identity. Artifact download is not a substitute for clean-machine offline
acceptance.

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
  real GGUF smoke passed; macOS/Linux and signed packaging remain open.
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

