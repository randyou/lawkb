# Community Release and Self-Signed Distribution Policy

Policy ID: `community-self-signed-v1`

LawKB does not currently have public-CA Windows credentials, an Apple Developer
ID, or notarization credentials. This is an explicit distribution decision,
not a hidden release step. The signing/notarization gate is closed under the
following policy:

| Platform | Published community artifacts | Signing policy |
|---|---|---|
| Windows x64 | Portable ZIP only | Unsigned portable build; Authenticode and NSIS are not public release inputs |
| macOS | Portable tar.gz, `LawKB.app`, un-notarized DMG | Ephemeral self-signed `codesign` identity with public certificate and evidence |
| Linux x64 | Portable tar.gz, `.deb`, checksums, evidence | Ephemeral self-signed OpenPGP detached signatures plus exported public key |

The policy does not claim public trust, publisher reputation, or third-party
identity. Windows SmartScreen and macOS Gatekeeper may warn. Users should
verify hashes and signatures and decide per device whether to trust the
self-signed identity.

## Windows

`community-release.yml` builds the release CLI, worker, and GPUI desktop and
packages the portable ZIP. It does not build or upload the NSIS installer.
The worker enables `fastembed-embeddings`. The ZIP includes the pinned
BGE-small-zh-v1.5 model under `models/embedding` and CPU ONNX Runtime 1.31.0
under `bin/onnxruntime.dll`. Keep both directories together after extraction.
The community smoke checks the 512-dimensional BGE fingerprint before and
after backup restoration. A local minimal build without these resources can
still be tested by omitting `-RequireBge`.

To reproduce the community build and test from the repository root:

```powershell
python tools/prepare_windows_release_resources.py --output-root .tmp/windows-release-resources
.\scripts\package-windows.ps1 -Version 0.1.0-community.3 -Profile release -OutputRoot dist `
  -EmbeddingPack .tmp/windows-release-resources/embedding-pack `
  -OnnxRuntimeDll .tmp/windows-release-resources/onnxruntime/onnxruntime.dll
.\scripts\test-windows-portable-community.ps1 -RequireBge `
  -ZipPath dist/lawkb-v0.1.0-community.3-windows-x64.zip -DiagnosticsDir .tmp/windows-bge-smoke
```

The existing NSIS/clean-profile material remains diagnostic evidence under
`reports/acceptance/windows-clean-machine-smoke.md`; it is not a published
artifact.

Verification after extraction:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass `
  -File .\verify-package.ps1 -PackageDir .
```

The package manifest records `distribution_policy=community-self-signed-v1`,
`release_artifact=portable-zip`, and marks `windows-code-signing` as excluded
rather than blocking.

## macOS

`scripts/package-macos-self-signed.sh` builds the signed portable tar.gz,
standard `LawKB.app`, and un-notarized DMG. It creates an ephemeral RSA-3072
identity in a temporary keychain, signs all three Mach-O binaries and the app
bundle, and removes the private key/keychain on exit. The package carries only
the public DER certificate and sanitized evidence.

```sh
codesign --verify --strict --verbose=2 LawKB.app/Contents/MacOS/lawkb-cli
codesign --verify --deep --strict --verbose=4 LawKB.app
codesign -dv --verbose=4 LawKB.app
```

The manifest/evidence uses `self-signed-community-release` and records
`notarized=false`, `timestamped=false`, and `full_chain_trusted=false`.
Gatekeeper may block first launch; do not disable Gatekeeper globally. Trust
the public certificate explicitly per device only after verifying the artifact
hash and evidence.

## Linux

`scripts/package-linux-official.sh --external-self-signed` builds the portable
tar.gz and `.deb` with pinned BGE/ONNX Runtime inputs.
`tools/sign_linux_self_signed_release.py` then creates an ephemeral RSA-3072
OpenPGP signing key, writes:

- `dist/signing/lawkb-linux-release-public-key.asc`
- `dist/signing/SHA256SUMS`
- armored detached `.asc` signatures for tar.gz, `.deb`, `SHA256SUMS`, and
  release evidence
- `dist/signing/linux-self-signed-release.json`

Verification in a fresh keyring:

```sh
gpg --homedir /tmp/lawkb-verify --import lawkb-linux-release-public-key.asc
gpg --homedir /tmp/lawkb-verify --verify \
  lawkb-v0.1.0-linux-x86_64.tar.gz.asc \
  lawkb-v0.1.0-linux-x86_64.tar.gz
gpg --homedir /tmp/lawkb-verify --verify SHA256SUMS.asc SHA256SUMS
sha256sum -c SHA256SUMS
```

The OpenPGP evidence records the key fingerprint, public-key hash, artifact
hashes, and `timestamped=false` / `public_trust_established=false`. The
ephemeral private key is discarded and never uploaded.

## Verification Modes

- `--mode development`: integrity and structural checks with warnings.
- `--mode community`: enforces the platform policy above while warning about
  remaining non-signing release gaps.
- `--mode release`: strict final gate; still requires clean-machine,
  representative legal review, resource redistribution approval, and rollback
  evidence.

Signing-policy closure does not close those remaining non-signing gates.

## Current acceptance evidence

- `reports/acceptance/community-release-0.1.0-community.1.md`: artifact
  re-download/hash audit and Linux signature-upload defect record;
- `reports/acceptance/windows-portable-community-smoke.md`: hosted Windows
  runner extracted-ZIP CLI/worker/GPUI smoke;
- `reports/acceptance/macos-community-runtime.md`: hosted arm64 real release
  with BGE, ONNX Runtime, self-signed app/DMG, CLI and GPUI smoke;
- `reports/acceptance/linux-deb-lifecycle-signing.md`: OpenPGP fresh-keyring
  verification and ephemeral root `.deb` install/use/remove lifecycle.
