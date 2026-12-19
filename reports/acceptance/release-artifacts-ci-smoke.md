# Cross-platform release artifact CI smoke

Date: 2026-12-19  
Repository commit: `65b85952f32bdda0736eee937d062fcabe1e0a66`  
Workflow: `.github/workflows/release-packages.yml` via `workflow_dispatch`

## Result

Passed. All three package jobs built release CLI/worker binaries and the GPUI
desktop feature, assembled and hashed unsigned portable archives, verified
their `.sha256` sidecars, and uploaded 30-day Actions artifacts.

This is unsigned portable packaging evidence, not a signed/notarized installer
or clean-machine final release acceptance.

## Timeout finding and fix

The first dispatch (`50415690281`) used a 60-minute package-job timeout:
Ubuntu completed successfully in 49m21s, while Windows and macOS were
cancelled by the runner limit rather than by compiler errors. The workflow
timeout was raised to 180 minutes and re-dispatched.

## Successful run

Run `50423495796`, version `0.1.0-dev`:

| Runner | Result | Duration | Artifact | Size |
|---|---|---:|---|---:|
| Ubuntu Linux | success | 3m39s (warm cache) | `lawkb-linux-65b85952f32bdda0736eee937d062fcabe1e0a66` | 220.1 MiB |
| Windows | success | 68m04s | `lawkb-windows-65b85952f32bdda0736eee937d062fcabe1e0a66` | 189.3 MiB |
| macOS | success | 83m12s | `lawkb-macos-65b85952f32bdda0736eee937d062fcabe1e0a66` | 186.0 MiB |

Workflow artifact-service ZIP digests:

- Linux: `sha256:7cccaf92e6ecd85ec8858e0310eb3b5c5ca9dd10d4afbe130b773d3dee921d19`
- Windows: `sha256:db92029e687ed6acc15a612d7f1ae71f29e7de0eb1d3e6e96f6a463d8650c89e`
- macOS: `sha256:5ff06d01321a20263a86e4e798a7260ed501fa3a7961796af3dd68ec8f1f5578`

Artifacts expire on 2027-01-18. Each upload contains the portable archive,
its sidecar SHA-256 file, and `release-manifest.json`; no model weights or ONNX
Runtime DLL are included by default. The tag-only GitHub Release publishing job
was correctly skipped for this manual dispatch.

## Remaining limits

- No Authenticode/codesign/notarization credentials were used; artifacts are
  unsigned.
- No MSI/NSIS, `.app` bundle, Linux installer, or auto-updater is produced.
- The workflow confirms build/package integrity, not desktop UI startup or
  offline acceptance on clean macOS/Linux machines.
