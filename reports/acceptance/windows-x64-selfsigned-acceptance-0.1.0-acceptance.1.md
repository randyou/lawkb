# Windows x64 self-signed acceptance package 0.1.0-acceptance.1

Date: 2026-12-19  
Source commits include `d5ae691` (package), `72f1ec7` (GUI subsystem), `da97b3d` (FXC/DXBC), `b308d1a` (compact window), `ec90fff` (worker/results/single-instance), `44ee846` (ranking/refusal/focus), `7979c07` (desktop pickers/backup restore), `8dece74` (NSIS installer), and `6e64e92` (refusal/retrieval generalization v3).
Platform: Windows 11 x86_64, GNU Rust toolchain  
Package profile: `release`

## Result

The first local Windows acceptance package was built successfully with the
real BGE-small Chinese ONNX pack and ONNX Runtime 1.31.0 bundled. It is a
portable ZIP for acceptance; it is self-signed and is not a public-CA or
notarized production release.

| Artifact | Value |
|---|---|
| ZIP | `dist/lawkb-v0.1.0-acceptance.1-windows-x64.zip` |
| ZIP bytes | `314,010,003` |
| ZIP SHA-256 | `401c14a5b57e85eed3c4261bbddada6a6123a93ab2972c8f6026200ae43839c7` |
| Expanded package bytes | `968,116,925` |
| Release label | `0.1.0-acceptance.1-windows-x64-release-self-signed` |

The ZIP and expanded directory are build outputs under the ignored `dist/`
directory and are not committed to Git.

## Contents and integrity

Both the packaged PowerShell verifier and the generic Python verifier accept
the expanded package: 9 components, 17 files, 12 declared artifacts, signed
true, notarized false, one declared native runtime. The ZIP was also expanded
to a fresh directory and its packaged verifier passed there.

| Component | Bytes | SHA-256 |
|---|---:|---|
| `bin/lawkb-cli.exe` | 392,509,512 | `9677766100aeb9524590e2a6adde60501c1f13823340af93d259ab9f05cfbb3a` |
| `bin/lawkb-worker.exe` | 12,514,120 | `3cdd04ab2cec6d2e3e787be9ec5856204ebc53287a13ccfd0cf60fb78ef9378a` |
| `bin/lawkb-desktop.exe` | 450,567,032 | `53b72215f3bb1d2fef4068b037753302e5fe8e499b647cd237e677cf6710acaa` |
| `config/evidence-policy.json` | 7,191 | `75d32a395278bffb9385acc3881fcbe5a2ffe8c3c3ae3d31283d54624e84373b` |
| `bin/onnxruntime.dll` | 17,253,176 | `0c42dc4e278f0968fdf9ebf1b1e54a74c657a9942e70803e453c91993451cf4c` |
| `models/embedding/embedding-pack.json` | 1,101 | `cdd062b84db707215f0cf7a819580efb00cef1a8129881119e92b03470ef61d7` |
| `trust/lawkb-self-signed.cer` | 1,046 | `ead09fa33a757f31a8fda9a7874ae7ddeced63f1ba037f646d4e7ad63d382ab8` |

The embedding pack contains the five files declared by
`embedding-pack.json`, including the 94,781,076-byte model with SHA-256
`1294ea4b6331115a353d81f96b85e8c8d7fdcc284453d5b2fab5b016230aad38`.
Undeclared development files from the source directory were not copied.

## Authenticode self-signature

`scripts/sign-windows-self-signed.ps1` created or reused a non-exportable
RSA-3072/SHA-256 code-signing certificate in `Cert:\CurrentUser\My` and used
the official Microsoft Windows SDK BuildTools `signtool.exe` with SHA-256.
No private key was exported or written into the package.

- Subject: `CN=LawKB Local Acceptance`
- SHA-1 thumbprint: `BAA5C6958FB91A275C27162334178B625E48080F`
- Public certificate SHA-256:
  `ead09fa33a757f31a8fda9a7874ae7ddeced63f1ba037f646d4e7ad63d382ab8`
- Valid through: 2028-12-18 (UTC)
- Timestamped: no
- Full public chain trusted: no

All three packaged executables report `SignatureType=Authenticode`, the
expected signer thumbprint, and `Status=UnknownError`. The status message is
the expected self-signed chain termination: the root is not trusted by the
test machine. Import `trust/lawkb-self-signed.cer` only into a test machine's
trusted publishers/root store when local trust is desired.

## Runtime smoke

The following runtime checks used the extracted release package with
`LAWKB_EMBEDDING_PACK`, `LAWKB_EVIDENCE_POLICY`, `ORT_DYLIB_PATH`, and
`LAWKB_WORKER_BIN` unset.

1. `lawkb-cli.exe init` succeeded.
2. Import of a generated five-block Chinese labour-law fixture with `--index`
   succeeded and published generation
   `1872ef5a-25bc-5114-955e-2a2e624b9d65`.
3. `index status` reported the calibrated BGE embedding fingerprint,
   `fastembed` tokenizer fingerprint, 512 dimensions, and five expected items.
   This proves the packaged CLI discovered `models/embedding` and the adjacent
   `onnxruntime.dll` without configuration variables.
4. Search for `劳动合同解除需要提前多久通知` returned `mode=hybrid`,
   `evidence_status=sufficient`, five hits, dense-anchor cosine `0.7977`, and
   the evidence-policy override notice for the packaged
   `lawkb-refusal-v2` SHA-256
   `ac5d921d943ebacc142c22928b3a48b5e109159469de82616097e5e31e8f791c`.
5. Backup creation, restore into a new workspace, index rebuild, and search
   after restore all succeeded. The restored search again returned
   `mode=hybrid`, `evidence_status=sufficient`, and five hits.
6. `lawkb-desktop.exe` PE optional header reports
   `IMAGE_SUBSYSTEM_WINDOWS_GUI (2)`: release launches as a native Windows GUI
   application and does not allocate or inherit Windows Terminal. The explicit
   window title is `LawKB · 离线法律知识库`. With
   `LAWKB_DESKTOP_STARTUP_LOG` enabled, the packaged signed executable logged
   event-loop entry, initialization completion, window request, and
   `GPUI window opened`. The initial window is centered at `1200×800` logical
   pixels with a `760×520` minimum; the main page scrolls vertically for the
   compact layout. Interactive UI acceptance remains for the user.
7. The final signed desktop was launched twice against the same per-user
   single-instance lock: the first stayed alive, while the second exited 0
   within five seconds and logged `another LawKB desktop instance is already
   running` followed by `existing desktop activation requested`. The second
   process reads the owner PID, restores the visible window, briefly raises it
   through the topmost/non-topmost pair, calls `BringWindowToTop` and
   `SetForegroundWindow`, then exits. The lock is an OS file lock and is
   released automatically when the first process exits.

## Build and source validation

The release build compiled the CLI, a worker with
`fastembed-embeddings`, and the GPUI desktop. Desktop linking emitted a GNU
ld warning, `.rsrc merge failure: multiple non-default manifests`, but
produced the executable and passed the startup smoke above.

Validation passed:

- `cargo fmt --all -- --check`
- `cargo test -p lawkb-engine -p lawkb-app -p lawkb-cli -p lawkb-worker`
- `cargo clippy -p lawkb-engine -p lawkb-app -p lawkb-cli -p lawkb-worker --all-targets -- -D warnings`
- `cargo check -p lawkb-desktop --features gpui-ui`
- `cargo clippy -p lawkb-engine -p lawkb-worker -p lawkb-desktop --features lawkb-desktop/driver --all-targets -- -D warnings`
- `python -m unittest discover -s tools -p "test_*.py"` — 49 passed, one
  existing platform condition skipped
- dependency-direction check
- `scripts/test-package-windows.ps1` — package smoke tests passed

The new packaging behavior is that a declared `models/embedding` pack is
discovered automatically by both packaged CLI and desktop, explicit
`--embedding-pack`/`LAWKB_EMBEDDING_PACK` still wins, and invalid discovered
manifest content fails instead of silently switching models. The Windows
packaging script builds the worker with `fastembed-embeddings` whenever an
embedding pack and ONNX Runtime are supplied.

## Ranking, refusal, and window activation acceptance

- Query `电商按兴趣推荐商品时是否要给消费者非个性化选项` previously ranked
  consumer-protection article 38 first. The lexical branch now expands legal
  abbreviations and statutory phrasing without changing dense embedding:
  `电商→电子商务`, `兴趣推荐→兴趣爱好 消费习惯`, and
  `非个性化选项→不针对其个人特征的选项`. Both the packaged CLI over the
  five-law corpus and a real GPUI desktop run over a two-law workspace now put
  电子商务法第十八条 first and load its authoritative text. The other four
  expected law queries retain their previous first-ranked target.
- `火星基地噪声排放标准是多少分贝` remains `evidence_status=insufficient` in
  the backend, but the desktop now renders a refusal panel only. A real GPUI
  driver run recorded status `证据不足：无法回答，已阻止生成`, found zero
  candidate buttons, and found no note/action attached to an unrelated
  candidate. Ranked candidates remain available to CLI/evaluation audit
  output; they are not presented as desktop answers.

## Later release-candidate integration

- The desktop path picker/backup-restore feature (`7979c07`) was merged and
  exercised through real GPUI driver backups/restores in its dedicated
  acceptance report. The final package was rebuilt with that UI.
- Refusal/retrieval generalization v3 (`6e64e92`) added a configurable
  impossible/fictional-scenario lexicon and general enumeration-question
  lexical expansion. On a new unseen eight-law/34-query holdout, Hash and BGE
  each reached answerable sufficient `24/24`, safe refusal `10/10`, and Hit@5
  `1.0`; BGE MRR/Hit@1 was `0.972222/0.958333`. The detailed results and
  limits are in `reports/eval/refusal-v3-generalization-summary.md`.
- The final signed package was rebuilt after these merges. A fresh packaged
  CLI query for the e-commerce non-personalized-option question ranked
  电子商务法第十八条 first; both `火星殖民区疫苗追溯…` and
   `火星基地噪声排放标准…` returned `insufficient` with the generalized
  impossible-scenario notice.
- The corresponding rebuilt NSIS installer is recorded in
  `reports/acceptance/windows-installer-selfsigned-smoke.md`; the installer
  default-certificate signing path was corrected after an automation smoke
  exposed a PowerShell argument-binding bug.

## Limits and acceptance boundary

- Self-signing is for local acceptance only. Public-CA Authenticode,
  timestamping, MSI/NSIS packaging, clean-VM acceptance, macOS/Linux
  signatures/notarization, and final model redistribution approval remain
  release gates.
- The packaged GUI was startup-smoked but not driven through import, index,
  search, settings, or notes by an interactive GUI harness.
- The first local acceptance ZIP accidentally linked desktop as
  `IMAGE_SUBSYSTEM_WINDOWS_CUI (3)`. Launching it occupied a black Windows
  Terminal. Commit `72f1ec7` changes release Windows desktop builds to the GUI
  subsystem and sets an explicit title; the final package was rebuilt,
  re-signed, and re-verified after that fix.
- After fixing the subsystem, startup diagnostics exposed the second failure:
  `Creating DirectX render pipelines: 参数错误 (0x80070057)`. The build had
  treated `dxc.exe` as an FXC replacement, but DXC emitted DXIL while GPUI's
  D3D11 renderer calls `CreateVertexShader` with the `.cso` bytes and requires
  traditional FXC DXBC. Commit `da97b3d` rejects DXC, locates Microsoft x64
  `fxc.exe`, rebuilds shaders with `SHEX/RDEF` DXBC, adds optional startup
  diagnostics, and updates Windows CI to select FXC. The final signed package
  logged `GPUI window opened`.
- The compact-window follow-up (`b308d1a`) replaces GPUI's
  `1536×1095` default with the centered `1200×800` initial size and makes the
  main surface vertically scrollable. The final package was rebuilt,
  re-signed, re-verified, and startup-smoked after this layout change.
- The worker-spawn correction (`ec90fff`) adds Windows `CREATE_NO_WINDOW`.
  Opening a workspace/rebuilding BGE now starts `lawkb-worker.exe` without a
  visible console or another Windows Terminal tab.
- The compact layout initially collapsed the results flex row to zero height.
  The results/reader split now has a `520px` minimum height. A real GPUI
  driver run with `--features driver` opened the `1200×800` window, typed a
  workspace, opened it, imported the consumer-protection law, searched the
  seven-day return question, received 10 results, scrolled the main page,
  clicked result `1`, loaded 消费者权益保护法第二十五条 as authoritative text,
  created a note, and exposed its `Append revision` action. The startup log
  recorded `Showing 第二十五条…` and a saved note revision UUID.
- A separate packaged-CLI acceptance run imported all five laws into 465
  blocks with active BGE generation
  `9dd61c1a-2273-58a2-9e91-d497912be7b0`; five valid queries returned
  `mode=hybrid` with sufficient evidence and correct target articles within
  top five; fabricated-space-law and Mars-noise queries returned
  `insufficient`; backup, restore, BGE index rebuild, and restored hybrid
  search all succeeded.
- BGE/ORT enable real semantic hybrid retrieval; no GGUF generation model is
  included, and OCR remains excluded.
- The model and runtime are resolved from the app package. User-facing data
  backup excludes derived indexes and models as designed; restoring requires
  rebuilding the derived index.
