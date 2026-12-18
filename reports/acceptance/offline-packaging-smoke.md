# Windows offline packaging smoke acceptance

Date: 2026-12-19  
Platform: Windows, Rust GNU host  
Branch: `feature/offline-release-packaging`

## Result

Passed for unsigned portable package assembly, integrity verification, tamper
rejection, optional resource declaration, and an offline CLI run from the
assembled directory.

This is not a signed installer or final distribution acceptance.

## Synthetic boundary tests

`scripts/test-package-windows.ps1` created dummy CLI/worker/desktop binaries
and a complete optional resource set:

- a hash-verified synthetic embedding pack and ONNX Runtime DLL;
- an embedded-llama worker, GGUF sidecar manifest, and `ggml`/`llama` runtime
  DLLs;
- package directory, ZIP, and ZIP SHA-256 sidecar.

Observed:

- `package smoke tests passed`;
- generated manifest passed `tools/check_release_manifest.py --mode development`;
- appending bytes to a packaged binary caused verification failure;
- adding an undeclared model file caused verification failure.

## Real-artifact package

An ignored development package was assembled from the existing Windows debug
CLI, worker, and desktop binaries with `-SkipBuild -DoNotZip`:

- package size: `1,442,930,250` bytes;
- `verify-release-package.ps1`: passed;
- five manifest components and all file hashes verified.

The packaged CLI was then run without the source-tree worker on `PATH`:

- `init`: exit `0`;
- `import --index`: exit `0`, generation published;
- `search --json`: exit `0`, `mode=hybrid`, `evidence_status=sufficient`,
  2 hits.

## Optional BGE/ONNX package

An ignored package including the verified MIT BGE Chinese model and official
ONNX Runtime 1.31.0 DLL was assembled from dummy host binaries:

- package size: `112,511,613` bytes;
- five embedding-pack files and the runtime DLL declared and hash-verified;
- package ZIP SHA-256:
  `7b7e84d0469bd602185b46fcd6a5eec768ffe7807bd154745e809737ce4eca72`;
- default package path remains free of model weights/runtime DLLs.

## Remaining limits

- No code signing, timestamping, MSI/NSIS installer, or auto-updater.
- Real release binaries and cross-platform packages are not produced here.
- The development package manifest is deliberately fail-closed for release
  mode: signing, Linux/macOS validation, and final model/acceptance evidence
  remain unresolved.
- A packaged desktop process was copied and hash-checked but not started in
  this packaging smoke; its Windows DXC build/startup evidence is separate.
