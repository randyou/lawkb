# Community release workflow acceptance: 0.1.0-community.1

Date: 2026-12-19  
Workflow run: `50491579814`  
Source revision: `0f1b741e6ef6bf8be0a0856143b91b42ae08fea7`  
Event: manual `workflow_dispatch` (the tag-only release job is skipped)  
Result: all three package jobs passed; one Linux upload omission was found by
redownloading the published Actions artifacts and is fixed separately.

## Job results

| Job | Result | Elapsed |
|---|---|---:|
| Windows portable | success | 109m 23s |
| macOS self-signed | success | 79m 40s |
| Linux self-signed | success | 60m 40s |
| GitHub Release publication | skipped (manual dispatch) | n/a |

The long durations are cold release builds of LanceDB/GPUI and are within the
180/240-minute job limits.

## Artifact re-download and hashes

All three Actions artifacts were downloaded outside Git and re-hashed locally.

| Platform artifact | Outer Actions digest | Inner artifacts |
|---|---|---|
| `lawkb-windows-portable-0f1b741...` | `sha256:c72511f55e93e54ea08fceade1e98bca8fb27799c89d9e396fa2642e26f3f42a` | portable ZIP only |
| `lawkb-macos-self-signed-0f1b741...` | `sha256:84cbdb92e1c4fcfcb03696e5078e8cbb7bd79bf8e4867cdd6d0b95ca73f2ee43` | tar.gz, DMG, sidecars, bundle/DMG evidence |
| `lawkb-linux-self-signed-0f1b741...` | `sha256:df9378ae68ddd59d47f51fa54889d842d5ea3984d84da8d24b066aee0291d4d3` | tar.gz, deb, public key, signing evidence, sidecars |

### Windows x64

- `lawkb-v0.1.0-community.1-windows-x64.zip`: 210,164,066 bytes,
  SHA-256 `a1d744c7a69a7cacd1b913a55db2f5f0622e4df8d219f9a740a0dcf2bd8e50f2`;
  matches the sidecar.
- Extracted package passed `verify_release_package.py --mode community`: 6
  components, 9 files, 4 declared artifacts.
- Manifest: `distribution_policy=community-self-signed-v1`,
  `release_artifact=portable-zip`, `signed=false`, `signature_status=unsigned`.
- No NSIS or installer artifact is present. The ZIP contains no optional BGE
  model or ONNX Runtime; this run validates the policy/package path, not the
  optional-resource runtime path.

### macOS arm64

- `lawkb-v0.1.0-community.1-macos-arm64.tar.gz`: 192,063,231 bytes,
  SHA-256 `74eb4ddd67a2c8bee6e8fa7538d292a9e89cd5d792b690b422e1c0198c9bd36c`;
  sidecar matched.
- `lawkb-v0.1.0-community.1-macos-arm64.dmg`: 215,051,019 bytes,
  SHA-256 `caa8570267e9a40de940d517f3741b341620863482ff1f34d22de690fece2a25`;
  sidecar matched.
- Bundle tree SHA-256:
  `4916b3f5129b42e65f554f1b22d1a9bcdabdcbed1142efa02b8e9692ed28a813`.
- Evidence mode is `self-signed-community-release`; Authority is
  `LawKB Community Release`, `team_identifier=not set`.
- All three Mach-O signatures were verified; bundle `deep_strict_verified=true`,
  DMG `hdiutil_verified=true`, mounted bundle tree matched, and mounted
  codesign verification passed.
- `timestamped=false`, `full_chain_trusted=false`, `notarized=false`.
- This artifact contains no optional BGE pack or ONNX Runtime
  (`embedding_pack_included=false`, `onnx_runtime_included=false`). It is not
  a macOS GPUI+BGE runtime acceptance result.

### Linux x64

- `lawkb-v0.1.0-community.1-linux-x86_64.tar.gz`: 298,127,777 bytes,
  SHA-256 `d71859b1fc12b9fbd7ec185cea0717205d47c04d344e93f30c064fd1e2ebbc0a`;
  sidecar matched.
- `lawkb_0.1.0~community.1_amd64.deb`: 201,169,006 bytes,
  SHA-256 `27e75428b0e1e3705f0354b1e9dfc9ca261290dc4fe4fb7a52bc9c32fec2cad7`;
  sidecar matched.
- `linux-release-evidence.json` records
  `signature.status=self-signed-community-release`,
  `scheme=openpgp-detached`, `public_trust_established=false`, and fingerprint
  `99559EE86232CB19E23FE5BA2F7EB649E6FE6866`.
- `linux-self-signed-release.json` records four signed files and fresh-keyring
  verification: tar.gz, deb, `linux-release-evidence.json`, `SHA256SUMS`.
- **Upload defect found:** the signer wrote tar/archive/evidence `.asc` files
  in the `dist/` root while the upload path selected only `dist/signing/*`.
  The downloaded run artifact contained `SHA256SUMS.asc` but omitted the other
  three detached signatures, even though the evidence recorded them.
- Fix `15344fd` places all four `.asc` files in `dist/signing/` and adds a
  regression test asserting every recorded signature exists in the uploaded
  directory and none is emitted only at the root. A new Linux workflow run is
  required before publishing a tag.

## Release boundary

This manual run deliberately skipped GitHub Release publication. No release,
tag, private signing key, or model/runtime artifact was uploaded to Git. A
future `v*` tag may publish only after the Linux signature-upload fix is merged
and a replacement run confirms all four detached signature files are present.
