# Windows Offline Packaging

`scripts/package-windows.ps1` assembles an **unsigned development package**
from the CLI, managed worker, desktop binary, required documentation, and
release metadata. It never downloads a model or runtime DLL.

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
    LICENSE
    README.md
    THIRD_PARTY_NOTICES.md
    release-manifest.json
    verify-package.ps1
  lawkb-v<version>-windows-x64.zip
  lawkb-v<version>-windows-x64.zip.sha256
```

The default package excludes model weights and ONNX Runtime. It declares the
deterministic hashing baseline, CLI, worker, and desktop binaries with
file-level SHA-256 and size.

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

The script parses `embedding-pack.json`, requires a resolved license, rejects
unsafe/symlinked paths, and verifies every declared file's size and SHA-256
before copying it to `models\embedding`. The ONNX Runtime DLL is copied beside
the worker as `bin\onnxruntime.dll` and declared as its own runtime component.
The package remains explicit: users must still pass `--embedding-pack` or set
`LAWKB_EMBEDDING_PACK`.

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
- required binaries and documentation;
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

Release mode must keep failing until signing, final acceptance, Linux/macOS
validation, and final model/resource notices are approved.

## Remaining release work

- Code signing and timestamping are not implemented.
- No MSI/NSIS installer or auto-updater is produced; the package is a portable
  folder/ZIP.
- Linux/macOS desktop builds, installers, signing, and notarization remain
  outside this Windows packaging script.
- Debug binaries are much larger than release binaries and are only for smoke
  testing.
