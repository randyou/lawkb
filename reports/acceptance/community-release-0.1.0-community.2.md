# Community preview engineering acceptance — 0.1.0-community.2

On 2026-12-21, [run 50705991576](https://github.com/randyou/lawkb/actions/runs/50705991576)
tested `main@ec0a0823c35e2a7f657e11055b145c69550e5d17` via
`workflow_dispatch`. All three packaging jobs passed. The tag-only release job
was skipped. This closes the hosted build and artifact checks for this commit.

## Downloaded packages

All five SHA-256 values below were computed locally and matched the uploaded
sidecars. The Windows ZIP and macOS tar also matched the hosted runtime records.

| Package | Bytes | SHA-256 |
|---|---:|---|
| Windows x64 ZIP | 210164059 | `c4f32942457c46b508785ab922fd1ce49fec16b5c0507233847fe15cbfe2d0b3` |
| macOS arm64 tar.gz | 259789183 | `1ac8359fcd7210805ac2b7a431d5aea587e1cc7998519949f9bcfa2b093d6eee` |
| macOS arm64 DMG | 288653187 | `f3265b477e460da6fb884ebf62ea734302f6cb05d71b7812c81baf86aa1ec2c3` |
| Linux x86_64 tar.gz | 298127760 | `e021aa7980eeea82aa9c8544e419849225b45c2d252c87ca7b54de478f99cfa1` |
| Linux amd64 deb | 201172358 | `c2be31c8831daf8ac5f5fcc9d62d44e3ba7a84d8fa37c40b52daa037df92be3a` |

## Evidence by platform

- **Windows** — Artifact 17403116842 passed ZIP CRC checks. It contains the CLI,
  desktop and worker executables. Hosted evidence 17403326277 records successful
  package checks, import, search, backup, restore and desktop startup. A second
  launch requested activation and exited. The unsigned ZIP uses
  `local-hash-char-ngram-v1:256` and excludes BGE and ONNX Runtime.
- **macOS** — Artifact 17401667707 contains `models/embedding/model.onnx` and
  `bin/libonnxruntime.dylib` in the tar. Bundle evidence confirms both resources,
  deep signature verification, disk image verification and mounted codesign.
  The app is community self-signed and lacks notarization. Hosted evidence
  17401578959 records BGE small zh v1.5 (512 dimensions), sufficient evidence
  after backup restoration in hybrid mode, GPUI window opening and duplicate
  instance rejection.
- **Linux** — Artifact 17400049486 contains all four detached signatures in
  `signing/`, resolving the [previous upload omission](community-release-0.1.0-community.1.md).
  A fresh local GPG keyring with the bundled public key returned VALIDSIG for the
  tar, deb, `linux-release-evidence.json` and `SHA256SUMS`, all with fingerprint
  `FF76E3546B530C9D8D6E4347663EAAADFC9FF288`. All three manifest hashes matched.
  This verifies consistency with the bundled key, without establishing external
  trust. Git for Windows GPG required a relative home path, so these checks ran
  directly with GPG. Hosted deb evidence records successful removal, zero system
  residual paths and preservation of the user sentinel.

## Scope

Local Windows regression command: `python -m unittest discover -s tools -p "test_*release*.py"`.
42 passed and 2 Linux-only tests skipped (Debian staging and real GPG integration).
Runtime observations above come from hosted runners. Clean physical machines,
long-running performance, cross-version rollback and expert legal evaluation
remain outside this run. Before public distribution, review redistribution
permissions and document or resolve the Windows retrieval difference.
Recheck the actual tag assets when publishing.
