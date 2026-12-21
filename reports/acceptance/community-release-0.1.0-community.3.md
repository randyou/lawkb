# Community preview engineering acceptance — 0.1.0-community.3

On 2026-12-21, [community-release](https://github.com/randyou/lawkb/actions/runs/50739804917)
passed all three packaging jobs in 8m 14s for `main@9dbfc74ac91cdef8091098105cf87e5437925306`.
Manual dispatch skipped publication. [Core](https://github.com/randyou/lawkb/actions/runs/50739791774),
[desktop](https://github.com/randyou/lawkb/actions/runs/50739791776) and
[package smoke](https://github.com/randyou/lawkb/actions/runs/50739792016) passed on the same commit.

## Download verification

The downloaded GitHub archives matched their API SHA-256 digests (Windows
17411474609, macOS 17412796001, Linux 17412238255). Each inner package
matched its checksum file. Windows and macOS runtime evidence also matched
the ZIP and tar digests respectively.

| Hosted package | Bytes | SHA-256 |
|---|---:|---|
| `lawkb-v0.1.0-community.3-windows-x64.zip` | 271589100 | `f7bc7cfbfe67c8a40f5490031fe3f72b783812298e33755361d1015d76c8506d` |
| `lawkb-v0.1.0-community.3-macos-arm64.dmg` | 289078908 | `3a24a98a63963d2038190f3b30e16aed54b2d1ae86f8e6312486e2b8d3e8f313` |
| `lawkb-v0.1.0-community.3-macos-arm64.tar.gz` | 259789173 | `4dfb8a772806147779324b97da7e4b5820dcd15f057725c6c6d5d14f2ed9d9bd` |
| `lawkb-v0.1.0-community.3-linux-x86_64.tar.gz` | 298127703 | `ccdd8f49eab6f645c42cca430d6f2141eb2d073bc78b6f992c783919dd395f30` |
| `lawkb_0.1.0~community.3_amd64.deb` | 201166570 | `10a7457f23824a8b9e83c7c574c3ecbfcc8bc23556bfa04d6fae3dcf01b7deaf` |

## Runtime checks

All three runners reported the same embedding fingerprint:

`BAAI/bge-small-zh-v1.5@1.0.0-qdrant-46fbe35f:fastembed-8.0.0-ort-dynamic-cpu:aa8a96c766c6:512`

- Windows evidence 17412008889 and a second local run on the downloaded ZIP
  with `-RequireBge` confirmed dense matches before and after restore,
  unchanged model fingerprint, expected phrase at rank 1 and GPUI window
  opening. Search used the CLI and worker. GUI search was outside this test.
  The [local build](windows-bge-community.3.json) shares the version but has
  a different checksum. Use the table above for the hosted artifact.
- macOS evidence 17411667962 recorded sufficient evidence after restoration
  and an open GPUI window. Bundle and DMG evidence records BGE and ORT,
  deep signature verification, disk image verification and mounted codesign.
- Linux deb lifecycle evidence records removal with no system residual paths
  and a preserved user sentinel. A fresh local GPG keyring verified the tar,
  deb, release evidence and SHA256SUMS signatures with bundled fingerprint
  `C5B0C034EE9C2C23417FFFE72EB25BD1E108D9EC`. All manifest hashes matched.

The Windows ZIP is unsigned. macOS and Linux use community self-signing.
These checks cover engineering readiness only. Redistribution approval,
legal expert review, clean-machine performance and cross-version rollback
remain separate. No RC tag or GitHub Release was created.
