# CI release artifact acceptance

Date: 2026-12-19  
Repository: `randyou/lawkb`  
Workflow run: `50423495796`  
Workflow commit: `65b85952f32bdda0736eee937d062fcabe1e0a66`

## Result

Passed for the three downloaded GitHub Actions artifacts. This closes the
integrity question left open by
[`release-artifacts-ci-smoke.md`](release-artifacts-ci-smoke.md): the evidence
below was produced from the actual uploaded downloads rather than from the
builder workspace.

The repeatable verifier is `tools/verify_release_artifact.py`, with focused
tests in `tools/test_verify_release_artifact.py`. It verifies the outer
artifact size and SHA-256 against the GitHub API digest, inspects archive
member paths/types before extraction, checks the inner `.sha256` sidecar,
compares the uploaded manifest copy with the manifest inside the archive,
invokes the existing package verifier over every declared file and hash, and
rejects undeclared files, optional model/runtime components, and unexpected
outer files. The CI packages intentionally use the built-in offline hash
embedding path; BGE weights, ONNX Runtime, and GGUF models are not included.

| Platform | GitHub artifact name | Runner | Outer bytes | Outer SHA-256 |
|---|---|---|---:|---|
| Linux | `lawkb-linux-65b85952f32bdda0736eee937d062fcabe1e0a66` | Ubuntu x64 | 230,782,918 | `7cccaf92e6ecd85ec8858e0310eb3b5c5ca9dd10d4afbe130b773d3dee921d19` |
| Windows | `lawkb-windows-65b85952f32bdda0736eee937d062fcabe1e0a66` | Windows x64 | 198,494,469 | `db92029e687ed6acc15a612d7f1ae71f29e7de0eb1d3e6e96f6a463d8650c89e` |
| macOS | `lawkb-macos-65b85952f32bdda0736eee937d062fcabe1e0a66` | macOS arm64 | 195,019,933 | `5ff06d01321a20263a86e4e798a7260ed501fa3a7961796af3dd68ec8f1f5578` |

## Inner archives and manifests

Every outer artifact contained exactly one portable archive, its matching
`.sha256` sidecar, and one byte-identical copy of `release-manifest.json`.

| Platform id | Inner archive | Inner bytes | Inner SHA-256 |
|---|---|---:|---|
| `linux-x86_64` | `lawkb-v0.1.0-dev-linux-x86_64.tar.gz` | 231,566,780 | `535a1266ebc3bf7f3782848c5c4c4582da7b4b430ff898c5ee1b0c908e625cdf` |
| `windows-x86_64` | `lawkb-v0.1.0-dev-windows-x86_64.zip` | 198,941,119 | `5d3ab10ce21d3855e86c72d901da0854da63fc7b5c876f51c620fd0ae5cbe80f` |
| `macos-arm64` | `lawkb-v0.1.0-dev-macos-arm64.tar.gz` | 195,380,418 | `f0d9e824b21ee62dfda4c432035981ba51d65acc2bc47fd20a0876fb249ca701` |

Each manifest reports profile `release`, platform matching the archive,
five declared components (three binaries plus two built-in model/tokenizer
components), and `signed=false`, `notarized=false`. The manifests explicitly
set `semantic_embedding_pack`, `onnx_runtime`, and
`embedded_generation_model` to `false`. The archive verifier found eight
files per package: the three binaries, four fixed release documents/scripts,
and `release-manifest.json`; every declared file matched its recorded size
and SHA-256. No extra file, symlink, hard link, special file, encrypted
member, unsafe path, or undeclared model was present.

## Windows runtime smoke

The Windows outer artifact and its inner portable archive were extracted to a
new, non-committed directory outside the repository. The packaged release
`lawkb-cli.exe` was then run with the adjacent packaged
`lawkb-worker.exe`; no workspace build artifact was substituted. Seven
commands exited with code 0:

1. initialize a fresh workspace;
2. import a generated synthetic Markdown fixture with metadata and build/publish
   its index;
3. search the indexed fixture and receive sufficient evidence with a hit;
4. create a backup;
5. restore that backup into a fresh workspace;
6. rebuild the restored workspace index; and
7. search the restored workspace and again receive sufficient evidence with a
   hit.

This is a packaged CLI/worker smoke on the development Windows machine, not a
clean-VM installer test and not a GPUI desktop UI startup test.

## Reproduction

After downloading an artifact during its retention window (the run artifacts
expire on 2027-01-18), run the verifier with the API-reported digest and size:

```powershell
python tools/verify_release_artifact.py `
  .tmp/artifacts/run-50423495796/lawkb-windows-65b85952f32bdda0736eee937d062fcabe1e0a66.zip `
  --platform windows `
  --commit 65b85952f32bdda0736eee937d062fcabe1e0a66 `
  --expected-sha256 db92029e687ed6acc15a612d7f1ae71f29e7de0eb1d3e6e96f6a463d8650c89e `
  --expected-size 198494469 `
  --work-dir .tmp/artifacts/run-50423495796/verified-windows `
  --windows-smoke `
  --json-out .tmp/artifacts/run-50423495796/windows-summary.json
```

Use `--platform linux` with the Linux digest/size above and `--platform macos`
with the macOS digest/size for the structural/hash checks. Omit
`--windows-smoke` and choose new empty `--work-dir` paths for those two
artifacts. The artifacts, extracted packages, and downloaded binaries are not
committed to Git.

Validation run for this report:

```powershell
python tools/test_verify_release_artifact.py -v
python -m unittest discover -s tools -p "test_*.py"
```

## Limits and release meaning

- Linux and macOS were verified structurally and cryptographically on Windows;
  their binaries were not launched on those operating systems. The macOS
  package is arm64, while Windows and Linux are x86_64.
- All three packages are unsigned and unnotarized and make no MSI/NSIS,
  `.app`, Linux installer, or updater claim. Their manifests retain blocking
  signing/platform-acceptance gates.
- The Windows smoke used a generated fixture and the default built-in hash
  retrieval path. It did not exercise a large legal corpus, semantic BGE
  search, an LLM provider, OCR, or the desktop GUI.
- The downloaded bytes demonstrate that the already-built workflow artifacts
  are intact and that the Windows CLI/worker pair starts. They do not replace
  clean-machine testing, code signing, notarization, signed tag publication,
  or a final installer acceptance pass.
