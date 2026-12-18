# Cross-platform offline packaging smoke

Date: 2026-12-19  
Platform: Windows host; synthetic package fixtures for Windows, Linux, and macOS

## Result

Passed for package assembly, archive creation, integrity verification, tamper
rejection, optional model/runtime declarations, and external signing hooks.
The existing PowerShell Windows package smoke still passes unchanged.

This is packaging-plumbing evidence with synthetic binaries. It is not a
signed release or proof that a Linux/macOS binary was built on this host.

## Covered by automated tests

- Default packages for `windows-x86_64`, `linux-x86_64`, and
  `macos-arm64`:
  - platform-specific binary names;
  - portable `release-manifest.json`;
  - `.zip` or `.tar.gz` archive and SHA-256 sidecar;
  - no implicit model weights or ONNX Runtime;
  - package-local Python verifier and core release-manifest validation.
- Explicit BGE embedding pack + platform ONNX Runtime library:
  - manifest-declared file sizes and SHA-256;
  - rejection after model tampering.
- Optional GGUF/embedded-worker/runtime package:
  - platform runtime patterns for `.dll`, `.so`, and `.dylib`;
  - matching sidecar, model, worker replacement, and runtime declarations.
- Tampering and package-boundary tests:
  - modified packaged binary rejected;
  - undeclared model file rejected;
  - unsafe embedding-pack path rejected;
  - symlinked input binary represented in the test suite; host policy skipped
    the actual symlink case on this Windows runner.
- Signing and notarization hooks:
  - external hook receives the three packaged binaries;
  - failed hook exits non-zero and prevents archive finalization;
  - success records `signed=true` and `signed-hook`;
  - macOS post-archive notarization writes an external attestation sidecar
    bound to the archive SHA-256;
  - hook output is suppressed and secrets are not written to package files.

## Commands run

```powershell
python -m unittest discover -s tools -p "test_*.py" -v
powershell -NoProfile -ExecutionPolicy Bypass `
  -File scripts/test-package-windows.ps1
```

Observed: Python suite passed 27 tests (one host-policy symlink skip at the
time of the run); existing Windows package smoke printed
`package smoke tests passed`. The shell wrapper passed `bash -n`.

## Remaining limits

- No real Windows certificate, macOS signing identity, or notarization
  credentials were provisioned.
- No MSI/NSIS installer, macOS `.app` bundle/stapling workflow, or auto-updater
  is produced by this slice.
- Actual Linux/macOS release binaries and clean-machine desktop startup still
  require platform CI/runtime acceptance.
- The macOS notarization attestation is a post-archive sidecar; final release
  evidence must promote it rather than mutating the notarized archive.
