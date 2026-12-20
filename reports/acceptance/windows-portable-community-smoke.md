# Windows portable community ZIP smoke

Date: 2026-12-20  
Policy: `community-self-signed-v1`  
Source artifact: `community-release` run `50491579814`, commit `0f1b741`  
Artifact: `lawkb-v0.1.0-community.1-windows-x64.zip`  
Artifact size: `210,164,066` bytes  
Artifact SHA-256: `a1d744c7a69a7cacd1b913a55db2f5f0622e4df8d219f9a740a0dcf2bd8e50f2`

## Result

The published Windows portable ZIP passed a fresh-profile smoke executed by
`scripts/test-windows-portable-community.ps1`. The script verifies the ZIP
sidecar, expands the actual archive, validates the extracted package with both
the packaged PowerShell verifier and repository Python `--mode community`
verifier, then runs the packaged CLI/worker and GPUI desktop with an isolated
temporary profile.

The manifest confirms:

- `distribution_policy=community-self-signed-v1`;
- `release_artifact=portable-zip`;
- `signed=false`, `signature_status=unsigned`;
- six components and no `semantic-embedding-pack` or `onnxruntime-cpu`;
- no NSIS installer is present or published by the Windows community job.

## CLI, worker, and desktop evidence

- The minimal child PATH contains only Windows system directories; Cargo,
  Rust, FXC, Python, and Git are not visible, and worker/embedding/ORT override
  variables are absent.
- CLI initialization succeeded, imported five authoritative blocks, and
  published one index generation.
- `index status` selected `local-hash-char-ngram-v1:256` with tokenizer
  `ngram-v1`; no optional BGE/ORT model was claimed.
- The Chinese labour-contract query returned five hits with
  `mode=hybrid`, `evidence_status=sufficient`, and the expected notice-period
  clause at rank 1.
- `show --json` returned the authoritative block text containing the expected
  `提前三十日` phrase.
- Backup creation, restore into a new workspace, index rebuild, and restored
  search all succeeded; restored search again reported `hybrid` and
  `sufficient` with five hits.
- The desktop binary is `IMAGE_SUBSYSTEM_WINDOWS_GUI (2)`. A real GPUI window
  opened, the first process remained alive, the second-instance process exited
  `0`, and the first instance recorded an activation request.
- The 20 ms Win32 window probe observed no visible console windows from the
  portable desktop or CLI/worker flow.

The complete sanitized machine evidence is in
`reports/acceptance/windows-portable-community-evidence.json`; command logs
are written only to the diagnostic directory supplied by the caller.

## Hosted Windows runner result

Manual `community-release` run `50642723830` on branch commit `94b3af7`
completed the new Windows job successfully, including build, portable ZIP
assembly, `--mode community` verification, extracted-ZIP smoke, diagnostic
upload, and package upload.

- Hosted artifact: `lawkb-v0.1.0-community.2-windows-x64.zip`
- Hosted ZIP size: `210,164,060` bytes
- Hosted ZIP SHA-256: `587dac65c28c1497d9f86868065f341de91fbaf1e8ba58331399e1681fafe544`
- Hosted diagnostics artifact ID: `17373066811`
- Hosted evidence file:
  `reports/acceptance/windows-portable-community-hosted-evidence.json`

The hosted runner observed the same package policy, hash-fallback fingerprint,
five-block sufficient search, authoritative `show`, backup/restore/rebuild,
and restored search. It also opened a real GPUI window, kept the first process
alive while the second exited `0`, observed the first-instance activation
request, and found no visible console window; `-AllowUnavailableDesktop` was
therefore not needed to mask a headless limitation in this run.

## Hosted runner integration

`.github/workflows/community-release.yml` now runs the same smoke immediately
after assembling the Windows portable ZIP and uploads the evidence/command
logs as `lawkb-windows-portable-smoke-<sha>`. The workflow passes
`-AllowUnavailableDesktop` so a hosted runner without an observable desktop
still records that limitation while keeping the mandatory CLI/worker/backup
smoke fail-closed.

## Limits

- This validates the Windows portable artifact/policy; it does not replace
  clean Windows/macOS/Linux VM matrices for every platform.
- The current Windows community ZIP is deliberately unsigned and excludes
  optional BGE/ONNX Runtime resources; its tested mode is deterministic hash
  fallback. Authenticode and NSIS are not release inputs under the approved
  community policy.
