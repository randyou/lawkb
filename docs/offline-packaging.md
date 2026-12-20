# Offline Packaging

The repository provides two assembly frontends over the same package
boundaries:

- `scripts/package-windows.ps1` for the existing Windows portable package;
- `tools/package_release.py` (and `scripts/package-unix.sh`) for Windows,
  Linux, and macOS packages with an archive, SHA-256 sidecar, portable
  `release-manifest.json`, and a self-contained Python verifier.
- `scripts/package-linux-official.sh` for the Linux x64 acceptance bundle
  that pins/downloads BGE and ONNX Runtime inputs, builds tar.gz/deb, and
  attaches self-signed OpenPGP signatures through
  `tools/sign_linux_self_signed_release.py`; see
  [linux-packaging.md](linux-packaging.md).

Both assemble **unsigned development packages** by default from the CLI,
managed worker, desktop binary, required documentation, and release metadata.
They never download a model or runtime library. Community releases apply the
explicit platform policy in
[community-release-policy.md](community-release-policy.md).

## Cross-platform Python packager

From a Linux or macOS checkout, build the release binaries and package the
current host:

```sh
./scripts/package-unix.sh --profile release
```

The same tool can target another platform explicitly when cross-packaging
already-built binaries:

```sh
python3 tools/package_release.py \
  --platform linux --arch x86_64 --profile release

python3 tools/package_release.py \
  --platform macos --arch arm64 --profile release
```

The default builds `lawkb-cli`, `lawkb-worker`, and
`lawkb-desktop --features gpui-ui`; `--skip-build` accepts explicit
`--cli`/`--worker`/`--desktop` paths. Output layout:

```text
dist/
  lawkb-v<version>-<platform>-<arch>/
    bin/
      lawkb-cli[.exe]
      lawkb-worker[.exe]
      lawkb-desktop[.exe]
    config/
      evidence-policy.json
    LICENSE
    README.md
    THIRD_PARTY_NOTICES.md
    release-manifest.json
    verify-package.py
  lawkb-v<version>-<platform>-<arch>.zip        # Windows
  lawkb-v<version>-<platform>-<arch>.tar.gz     # Linux/macOS
  <archive>.sha256
```

Verify any assembled package with the packaged Python verifier:

```sh
python3 verify-package.py .
```

The Python assembly path supports the same explicit embedding pack, ONNX
Runtime, GGUF model, embedded-enabled worker, and platform runtime role. Use
`--embedding-pack` with `--onnx-runtime-lib`; the runtime filename must be
`onnxruntime.dll`, `libonnxruntime.so`, or `libonnxruntime.dylib` for its
platform.

## Signing and notarization hooks

The cross-platform packager never stores or prints credentials. Supply an
external wrapper command with `--sign-command/--sign-arg`; the command
receives the three packaged binary paths as final arguments. A non-zero exit
fails assembly before the manifest/archive is finalized.

For macOS, `--notarize-command/--notarize-arg` runs after archive creation
with the archive path appended. Its success is recorded in the external
`<archive>.notarization.json` attestation, not by mutating or invalidating the
already-created archive. `--require-signed` and `--require-notarized` make
missing hooks fail closed.

A wrapper is responsible for authenticating to the platform tooling, for
example `signtool.exe` + timestamp on Windows, `codesign` + `xcrun notarytool`
on macOS, or an optional GPG workflow on Linux. The wrapper inherits the
process environment and should read secret values from environment variables
or the OS credential store. Hook stdout/stderr is suppressed by the packager
to avoid accidental credential disclosure.

## Default package

Build release binaries and create the default package:

```powershell
.\scripts\package-windows.ps1 -Profile release
```

The default output is:

```text
dist/
  lawkb-v<version>-windows-x64/
    bin/
      lawkb-cli.exe
      lawkb-worker.exe
      lawkb-desktop.exe
    config/
      evidence-policy.json
    LICENSE
    README.md
    THIRD_PARTY_NOTICES.md
    release-manifest.json
    verify-package.ps1
  lawkb-v<version>-windows-x64.zip
  lawkb-v<version>-windows-x64.zip.sha256
```

The default package excludes model weights and ONNX Runtime. It declares the
deterministic hashing baseline, CLI, worker, desktop binaries, and the
app-owned `config/evidence-policy.json` tuning resource with file-level
SHA-256 and size. The policy is loaded relative to the packaged app; replacing
it during a package update supersedes the old tuning without sharing a user
settings file. See
[`evidence-policy-config.md`](evidence-policy-config.md).

For a faster packaging-only smoke using existing artifacts:

```powershell
.\scripts\package-windows.ps1 -Profile debug -SkipBuild `
  -OutputRoot .tmp\dist `
  -CliPath target\debug\lawkb-cli.exe `
  -WorkerPath target\debug\lawkb-worker.exe `
  -DesktopPath target\debug\lawkb-desktop.exe
```

## Optional verified BGE pack and ONNX Runtime

To include the verified local Chinese embedding pack, supply both the pack
directory and the official ONNX Runtime DLL:

```powershell
.\scripts\package-windows.ps1 -Profile release `
  -EmbeddingPack D:\LegalModels\bge-small-zh-v1.5 `
  -OnnxRuntimeDll D:\LegalRuntime\onnxruntime.dll
```

The script builds the worker with the `fastembed-embeddings` feature, parses
`embedding-pack.json`, requires a resolved license, rejects
unsafe/symlinked paths, and verifies every declared file's size and SHA-256
before copying it to `models\embedding`. The ONNX Runtime DLL is copied beside
the worker as `bin\onnxruntime.dll` and declared as its own runtime component.
When these declared files are present, the packaged CLI and desktop
automatically discover `models\embedding`; an explicit `--embedding-pack` or
`LAWKB_EMBEDDING_PACK` still takes precedence. A missing or invalid discovered
manifest is an error rather than a silent model switch.

### Windows local self-signed diagnostic

For a Windows acceptance build that signs binaries without pretending to have
public-CA credentials:

```powershell
.\scripts\package-windows.ps1 -Profile release `
  -Version 0.1.0-acceptance.1 `
  -EmbeddingPack D:\LegalModels\bge-small-zh-v1.5 `
  -OnnxRuntimeDll D:\LegalRuntime\onnxruntime.dll `
  -SelfSign `
  -SignToolPath C:\path\to\signtool.exe
```

The helper creates or reuses a non-exportable RSA-3072/SHA-256 code-signing
certificate in `Cert:\CurrentUser\My`, signs the three packaged executables
with SHA-256 Authenticode, and exports only the public certificate to
`trust\lawkb-self-signed.cer`. The manifest records `signed=true`,
`signature_status=self-signed-local-acceptance`, the subject, thumbprint and
certificate SHA-256. Under community policy, Windows publishes only the
unsigned portable ZIP; this self-signed NSIS flow remains a local diagnostic
and is not a public release input. `signtool.exe` comes from the Windows SDK
or the official `Microsoft.Windows.SDK.BuildTools` package.

Self-signed signatures deliberately report an untrusted-root chain until a
test machine explicitly imports the public certificate. Never export or
commit the private key. The package verifier checks that the signer
thumbprint and certificate file agree and rejects missing, mismatched or
hash-broken Authenticode signatures.

### macOS self-signed community release

The macOS self-signed path is the approved community release format; it does
not claim Apple Developer ID distribution. Run it on macOS:

```sh
./scripts/package-macos-self-signed.sh \
  --version 0.1.0-acceptance.1 \
  --embedding-pack /path/to/bge-pack \
  --onnx-runtime-lib /path/to/libonnxruntime.dylib
```

The script creates an ephemeral RSA-3072/SHA-256 code-signing identity in a
temporary password-protected keychain, signs `lawkb-cli`, `lawkb-worker`, and
`lawkb-desktop` with `/usr/bin/codesign`, verifies each signature strictly, and
records only sanitized evidence in
`trust/lawkb-self-signed-evidence.json`. Only the public DER certificate is
copied to `trust/lawkb-self-signed.cer`; private key, PKCS#12, keychain and
passwords stay in the temporary state directory and are removed on exit.

The same command produces the community release artifacts:

- the verified portable `lawkb-v<version>-macos-<arch>.tar.gz`; and
- a standard `LawKB.app` wrapped in an un-notarized
  `lawkb-v<version>-macos-<arch>.dmg`.

The bundle places `lawkb-cli`, `lawkb-worker`, `lawkb-desktop`, and the optional
`libonnxruntime.dylib` beside each other in `Contents/MacOS`. App-owned
`config/evidence-policy.json` and `models/embedding` are in
`Contents/Resources`, and the CLI/desktop resolve those bundle paths
automatically. When no explicit `ORT_DYLIB_PATH` is supplied, the managed
worker client points ONNX Runtime at the adjacent packaged dylib. The app also
contains `Info.plist`, `PkgInfo`, the project license, third-party notices,
README and public certificate. Each Mach-O in `Contents/MacOS` is signed with
`--timestamp=none`, followed by signing the whole bundle; verification uses
`codesign --verify --deep --strict` before and after mounting the DMG.

Sanitized bundle evidence is written beside the bundle and DMG as
`lawkb-v<version>-macos-<arch>-app-dmg-evidence.json`. It records the bundle
identifier/version, every bundle file hash, a canonical bundle tree SHA-256,
the code-signing authority/identifier/CDHash for each Mach-O, and the DMG
SHA-256 with `hdiutil`/mount verification flags. The DMG also contains its own
`app-evidence.json`, `SHA256SUMS`, README and the public certificate; no
private key or keychain is embedded.

The manifest records `signed=true`,
`signature_status=self-signed-community-release`, certificate/identity hashes,
and `notarized=false`, `signature_timestamped=false`,
`signature_full_chain_trusted=false`. `--mode community` enforces this policy.
It is self-signed evidence, not a publicly trusted macOS release, and does not
by itself prove clean-Mac GPUI/BGE startup.

Gatekeeper does not trust this certificate automatically. On a dedicated test
machine, inspect `codesign --verify --strict --verbose=2 <binary>` and
`codesign -dv --verbose=4 <binary>`, then explicitly trust the exported public
certificate or remove quarantine from extracted files if appropriate. Do not
disable Gatekeeper globally and do not treat this as a public-trust signature.

For a complete macOS arm64 community artifact, fetch the hash-pinned embedding
resources before packaging:

```sh
python3 tools/prepare_macos_release_resources.py \
  --output-root .tmp/macos-release-resources
```

The helper downloads the same pinned `BAAI/bge-small-zh-v1.5` pack used by the
Linux release and `onnxruntime-osx-arm64-1.31.0.tgz`, verifies the archive
SHA-256, extracts the regular `libonnxruntime.1.31.0.dylib` member, validates
its 64-bit arm64 Mach-O header, and emits `onnxruntime/libonnxruntime.dylib`.
Pass both outputs to `scripts/package-macos-self-signed.sh` with
`--embedding-pack` and `--onnx-runtime-lib`. When an embedding pack is supplied,
`tools/package_release.py` builds `lawkb-worker` with the
`fastembed-embeddings` feature so the packaged worker can actually load the
adjacent ONNX Runtime and BGE pack.

`.github/workflows/macos-community-runtime.yml` runs this complete path on the
self-signed macOS runner, verifies the app and community manifest, then invokes
`tools/smoke_macos_release.py` for isolated CLI BGE index/search/show/backup/
restore plus packaged GPUI window and second-instance checks.

### Windows NSIS installer (diagnostic only; not published)

With NSIS installed (`winget install --id NSIS.NSIS -e`), build a per-user
installer from an already verified and signed portable package for local
diagnostics. Community releases do not publish this installer:

```powershell
.\scripts\build-windows-installer.ps1 `
  -PackageDir .\dist\lawkb-v0.1.0-acceptance.1-windows-x64 `
  -Version 0.1.0-acceptance.1 `
  -OutputDir .\dist `
  -SelfSign `
  -SignToolPath C:\path\to\signtool.exe
```

The builder first runs the input package's `verify-package.ps1`, rejects a
version mismatch or unsigned package unless `-AllowUnsignedPackage` is passed
for a development fixture, and compiles `scripts/windows-installer.nsi`.
Installer output is `lawkb-v<version>-windows-x64-setup.exe` plus `.sha256`
and a machine-readable `.manifest.json` containing the installer hash and a
deterministic SHA-256 of the complete payload file tree.

The installer defaults to a per-user installation under
`%LOCALAPPDATA%\Programs\LawKB\app`, creates Start Menu and desktop shortcuts,
and writes an uninstall registry entry under HKCU. Silent installation is
supported for clean-machine tests:

```powershell
.\lawkb-v0.1.0-acceptance.1-windows-x64-setup.exe /S /D=D:\LawKB-Test\install
```

`/D=` must be last and the path should not contain spaces for NSIS silent
mode. Upgrades replace only the dedicated `app` subdirectory. The uninstaller
removes that subdirectory, shortcuts, and HKCU uninstall keys; it never
deletes workspaces, backups, `%APPDATA%` preferences, or files placed outside
`app`. Close a running desktop app before interactive upgrade.

`-SelfSign` also signs the installer with the local acceptance certificate and
writes a public `.cer`; this remains an untrusted, untimestamped local
acceptance artifact. `scripts/test-windows-installer.ps1` builds an unsigned
small fixture, checks tamper/version rejection, silently installs, re-verifies
the installed payload, silently uninstalls, and confirms a user sentinel
outside `app` survives.

## Optional GGUF pack and embedded worker

An embedded generation pack is accepted only when all four inputs are
provided:

```powershell
.\scripts\package-windows.ps1 -Profile release `
  -EmbeddedModelPath D:\LegalModels\tiny.gguf `
  -EmbeddedModelManifest D:\LegalModels\tiny.gguf.manifest.json `
  -EmbeddedWorkerPath D:\Builds\embedded\lawkb-worker.exe `
  -EmbeddedRuntimeDir D:\Builds\embedded\runtime
```

The sidecar manifest must match the GGUF file name, size, SHA-256, license,
context limit, and output limit. The directory must contain the `ggml*.dll`
and `*llama*.dll` runtime set. The script copies those DLLs beside the worker
and declares both the model and native runtime in the package manifest.

The default worker does not include `embedded-llama`; passing an ordinary
worker with a GGUF pack is rejected because `-EmbeddedWorkerPath` is required.

## Verification and tamper rejection

Every package includes `verify-package.ps1`:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass `
  -File .\verify-package.ps1 -PackageDir .
```

The verifier checks:

- all manifest components and model-pack files by size and SHA-256;
- required binaries, app evidence-policy configuration, and documentation;
- safe relative POSIX paths, symlink/reparse-point rejection, and package-root
  containment;
- every file in `embedding-pack.json`;
- rejection of undeclared binaries, DLLs, model files, or extra files;
- required runtime declarations for `onnxruntime.dll`, `ggml*.dll`, and
  `*llama*.dll`.

`scripts/test-package-windows.ps1` exercises a complete synthetic package with
all optional resource types and verifies that binary tampering and undeclared
model injection fail.

The package-local manifest is intentionally marked `signed=false`, platform
status `pending`, and blocking release inputs unresolved. Development checks
accept this state:

```powershell
python tools/check_release_manifest.py `
  .\dist\lawkb-v0.1.0-windows-x64\release-manifest.json `
  --root .\dist\lawkb-v0.1.0-windows-x64 `
  --mode development
```

For a portable Windows package, `--mode community` verifies the community
signing policy (unsigned portable ZIP, no installer) while retaining
clean-machine, evaluation, and resource-notice gaps as warnings. Strict
`--mode release` keeps failing until those non-signing gates are approved.

## CI release artifacts

`community-release.yml` is the tag/manual release workflow. It publishes the
Windows portable ZIP, macOS self-signed tar.gz/app/DMG, and Linux self-signed
OpenPGP tar.gz/deb artifacts described by the policy. The legacy
`release-packages.yml` is manual diagnostic only and no longer triggers on
tags. Community artifacts do not replace clean-machine offline acceptance.

## Remaining release work

- Public-CA credentials and notarization are intentionally not used; the
  community policy closes signing/notarization with explicit self-signed
  evidence and does not claim public trust.
- No MSI/NSIS installer or auto-updater is published; the Windows release is
  the portable ZIP.
- Clean-machine desktop startup, physical Linux desktop/GPU/activation checks,
  model/runtime redistribution approval, and final rollback acceptance remain
  pending.
- Debug binaries are much larger than release binaries and are only for smoke
  testing.
