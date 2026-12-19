# Linux x64 official package and Ubuntu runner acceptance

Date: 2026-12-19  
Workflow run: `50480383132`  
Workflow commit: `949a0e47c4183585bfff333d73e385f9f1f6acaa`  
Branch: `feature/linux-official-package`  
Runner: GitHub Actions `ubuntu-latest`, x64  
Result: **passed** for the Ubuntu x64 extracted-package acceptance scope below

## What passed

The `linux-official-package` workflow completed successfully after a cold
release build. It downloaded hash-pinned external resources, compiled the CLI,
the BGE-enabled worker, and the GPUI desktop, assembled both a portable
tar.gz and an unsigned Debian package, and exercised the resulting files in a
new directory outside the repository.

The package is explicitly unsigned. SHA-256 sidecars and the recorded package
tree hash establish integrity only; they are not code signatures or publisher
identity. No GPG signature is claimed.

## Published artifacts

Downloaded from run `50480383132` and re-hashed locally:

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `lawkb-v0.1.0-linux-acceptance.1-linux-x86_64.tar.gz` | 298,128,217 | `9be9f096b90e6d645191f7e24ff701cda1a92628e9ed12f2587839a417810404` |
| `lawkb_0.1.0~linux~acceptance.1_amd64.deb` | 201,060,646 | `dc0b2c555ff5eaa9f076e96023d50a2f9e56eaa7e7eebd68bcd521a83d8335f1` |

The downloaded sidecars matched the files and matched
`linux-release-evidence.json`. The recorded deterministic package-tree digest
is `4e11c449364fe9bcc5f9f406d6d0ea49c2d5d39f6dd96e38e98de4353ac2661a`.
The GitHub artifact `lawkb-linux-official-949a0e47c4183585bfff333d73e385f9f1f6acaa`
is 498,204,226 bytes with API digest
`sha256:53ec823b851a4c7d0d055442fcdd2ddfd2b4e346527e0d35b9315d645217ff06`.

## Embedded resources

The portable package declares and the packaged verifier accepted eight
components, 16 files, and 11 declared artifacts:

- the three Linux ELF executables: `lawkb-cli`, `lawkb-worker`, and
  `lawkb-desktop`;
- app-owned `config/evidence-policy.json`;
- the pinned `BAAI/bge-small-zh-v1.5` model pack:
  - model ID `BAAI/bge-small-zh-v1.5`, version `1.0.0-qdrant-46fbe35f`;
  - model SHA-256
    `1294ea4b6331115a353d81f96b85e8c8d7fdcc284453d5b2fab5b016230aad38`;
  - `embedding-pack.json` SHA-256
    `cdd062b84db707215f0cf7a819580efb00cef1a8129881119e92b03470ef61d7`;
- Microsoft ONNX Runtime 1.31.0 CPU `libonnxruntime.so`, SHA-256
  `469849977cb60744ea160927e1a3a0643fd4c55c0aff743251c6d293402e334e`;
- project license, third-party notices, release manifest, README, and the
  self-contained Python verifier.

The ONNX Runtime upstream archive was 11,408,003 bytes with SHA-256
`cc5c72baf5ae5c8238a6841f0897227be2d02826b9cf98eaf02fdefaeeb03a57`.
The resource downloader validates every pinned BGE and ONNX Runtime byte before
assembly. The worker was compiled with `fastembed-embeddings`; the normal CLI
and desktop remain free of linked ONNX Runtime dependencies.

The packaged verifier reported that platform `linux-x86_64` is still
`pending` for final distribution acceptance, code signing is pending,
acceptance/packaging release inputs remain pending, and the expected
PDF/OCR and optional embedded-llama items remain excluded. Those warnings were
preserved in the evidence rather than promoted to release-ready status.

## Extracted CLI and BGE smoke

`tools/smoke_linux_release.py` unpacked the tar.gz into a new work directory
and used a minimal user environment:

- `PATH=/usr/bin:/bin`;
- isolated `HOME`, `TMPDIR`, `XDG_RUNTIME_DIR`, `XDG_STATE_HOME`, and
  `XDG_CACHE_HOME`;
- `ORT_DYLIB_PATH`, `LAWKB_WORKER_BIN`, `LAWKB_EMBEDDING_PACK`, `PYTHONPATH`,
  and Cargo/Rust development overrides absent.

The extracted portable verifier passed. The packaged CLI then completed the
following using only adjacent package files:

1. initialized a fresh workspace;
2. imported a self-authored five-block Chinese fixture and published one
   index generation, `1872ef5a-25bc-5114-955e-2a2e624b9d65`;
3. `index status` reported the real BGE embedding fingerprint
   `BAAI/bge-small-zh-v1.5@1.0.0-qdrant-46fbe35f:fastembed-8.0.0-ort-dynamic-cpu:aa8a96c766c6:512`,
   fastembed tokenizer fingerprint
   `fastembed-tokenizer-json:48cea5d44424912a:512`, and five expected items;
4. searched `劳动合同解除需要提前多久通知` with `--as-of 2026-12-19`,
   authority/jurisdiction/tag filters, and received `mode=hybrid`,
   `evidence_status=sufficient`, and five hits. The fused top hit was
   `第二条 劳动者提前三十日以书面形式通知用人单位，可以解除劳动合同。`;
   the result retained mixed lexical/dense ranks, including a dense similarity
   of `0.7823551893234253` on the top fused hit;
5. loaded the top block with `show --json` and matched the expected
   `提前三十日` authoritative text;
6. created a backup, restored it into a fresh workspace, rebuilt the restored
   index, and repeated hybrid search with sufficient evidence.

This proves that the release artifact discovers and runs the bundled model and
ONNX Runtime without development environment overrides. It is a synthetic
integration smoke, not a claim about legal-answer accuracy or production
recall/refusal rates.

## Debian package structure smoke

The unsigned `.deb` was extracted with `dpkg-deb --extract`. Its inner Python
verifier passed, and the smoke checked:

- `/usr/bin/lawkb` is a symlink to
  `../lib/lawkb/bin/lawkb-cli`;
- `/usr/bin/lawkb-desktop` is a symlink to
  `../lib/lawkb/bin/lawkb-desktop`;
- `/usr/share/applications/lawkb.desktop` points to
  `/usr/bin/lawkb-desktop`;
- the CLI, worker, desktop, ONNX Runtime, BGE model, and app-owned policy hashes
  in `/usr/lib/lawkb` match the portable tar.gz payload.

The workflow did not perform a system-level `dpkg -i`/uninstall transaction and
does not label the `.deb` as CA-signed or clean-VM validated.

## Headless GPUI window and single-instance smoke

The extracted release `lawkb-desktop` was launched under `xvfb-run` with Xvfb
and Mesa software Vulkan. Its startup log recorded:

```text
entering desktop main
GPUI event loop entered
GPUI initialization completed
GPUI window creation requested
GPUI window opened
```

The first process remained alive after opening its window. A second process
using the same isolated `XDG_RUNTIME_DIR` exited with code `0` and logged that
another instance was already running. Because window activation/raise is
currently implemented only for Windows, the Linux process logged
`existing desktop activation was unavailable`; this is recorded as the actual
Linux behavior and is not claimed as focus restoration.

This is a real packaged GPUI window startup in a headless Ubuntu runner. It is
not a live Wayland session, physical desktop, clean desktop VM, GPU performance
test, or substitute for manual UI coverage.

## Alignment with build constraints and remaining work

The workflow uses a 240-minute timeout because the fully cold release build
reported by this run completed in roughly 71 minutes from job start to job
completion. It preserves the project's FXC/DXC rule on Windows and uses native
Linux prerequisites for GPUI on Ubuntu.

Still open before a production Linux distribution claim:

- package/DEB signing and trusted publisher identity;
- clean-machine offline install/upgrade/uninstall acceptance;
- live X11/Wayland and physical hardware desktop acceptance;
- GPU/frame-time/memory measurements;
- legal/license review of redistributed BGE and ONNX Runtime assets, final SBOM
  and release notes;
- implementation or explicit platform policy for raising an existing desktop
  window on non-Windows systems.

The complete Python suite on the development Windows host passed 65 tests with
two expected platform skips; the POSIX-specific Debian staging test executes
on the Linux runner. The official Linux workflow itself completed all package,
verification, retrieval, backup/restore, and GPUI window steps successfully.

## Reproduction

The workflow can be rerun from the branch or dispatched manually:

```bash
gh workflow run linux-official-package.yml \
  --repo randyou/lawkb \
  --ref feature/linux-official-package \
  -f version=0.1.0-linux-acceptance.1
```

Local commands are documented in
[docs/linux-packaging.md](../../docs/linux-packaging.md). Build outputs,
downloaded model weights/runtime libraries, and smoke work directories are
ignored by Git and were not committed.
