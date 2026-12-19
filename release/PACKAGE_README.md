# lawkb {{VERSION}} offline package for Windows x64

This is an **unsigned development package**. It was assembled from profile
`{{PROFILE}}` and hash-verified by the packaging script. It is not a signed
release and does not imply production acceptance.

## Contents

- `bin\lawkb-cli.exe`: offline local-library CLI;
- `bin\lawkb-worker.exe`: isolated parsing and optional model worker;
- `bin\lawkb-desktop.exe`: GPUI desktop application;
- `config\evidence-policy.json`: versioned app-owned evidence-gate tuning;
- `release-manifest.json`: file sizes, SHA-256 hashes, licenses and package
  configuration;
- `verify-package.ps1`: offline integrity and package-boundary verification;
- `LICENSE` and `THIRD_PARTY_NOTICES.md`: license and provenance notices.

Optional resources are present only when declared in `release-manifest.json`.
The default package contains no downloaded model weights or ONNX Runtime DLL.

## Start the desktop app

```powershell
.\bin\lawkb-desktop.exe
```

## Start with the CLI

```powershell
.\bin\lawkb-cli.exe --workspace .\data init
.\bin\lawkb-cli.exe --workspace .\data import .\document.md `
  --status effective --effective-from 2020-01-01 --index
.\bin\lawkb-cli.exe --workspace .\data search "您的检索问题" --json
.\bin\lawkb-cli.exe --workspace .\data backup create .\backup
```

Keep `lawkb-cli.exe`, `lawkb-worker.exe`, and any runtime DLLs in the same
`bin` directory. The CLI does not download the worker or any model.

The packaged `config\evidence-policy.json` belongs to the application and is
replaced when the package is updated. Edit it and restart the CLI/desktop to
try a validated tuning without rebuilding. Invalid selected configuration
fails closed. For one-off development evaluation, use `--evidence-policy FILE`
or `LAWKB_EVIDENCE_POLICY`; these do not persist a user preference.

## Optional Chinese semantic embedding pack

If the package includes `models\embedding\embedding-pack.json` and
`bin\onnxruntime.dll`, enable it explicitly:

```powershell
$env:ORT_DYLIB_PATH = (Resolve-Path .\bin\onnxruntime.dll).Path
.\bin\lawkb-cli.exe --workspace .\data `
  --embedding-pack .\models\embedding index rebuild
.\bin\lawkb-cli.exe --workspace .\data `
  --embedding-pack .\models\embedding search "劳动合同解除通知期" --json
```

Without the pack the deterministic hashing baseline remains available. Never
copy an ONNX Runtime DLL or model pack into the package without declaring and
verifying it in `release-manifest.json`.

## Verify before use

```powershell
powershell -NoProfile -ExecutionPolicy Bypass `
  -File .\verify-package.ps1 -PackageDir .
```

The verifier checks every declared artifact, required documentation, safe
relative paths, model-pack file hashes/licenses, and rejects undeclared
binaries, DLLs, or model files.

## Important limits

- The package is unsigned; obtain it through a channel you trust.
- PDF support is text-layer only. OCR is not included.
- `embedded-llama` and a GGUF pack appear only when explicitly packaged with an
  embedded-enabled worker and declared runtime DLLs.
- Model weights and ONNX Runtime are not automatically downloaded at runtime.
- Linux/macOS installers, code signing, notarization, and final legal-text
  acceptance remain release gates.
