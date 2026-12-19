# macOS self-signed packaging and local acceptance boundary

Date: 2026-12-19  
Implementation host: Windows x86_64  
Target: macOS arm64/x86_64 portable package

## Result

The repository now has a reproducible macOS self-signed packaging path for
local acceptance and community preview. It produces the verified portable
`.tar.gz`, a standard `LawKB.app`, and an un-notarized DMG. It intentionally
does not claim Apple Developer ID trust, Gatekeeper approval, or notarization.

Added:

- `scripts/package-macos-self-signed.sh`: creates an ephemeral RSA-3072 /
  SHA-256 code-signing identity in a password-protected temporary keychain,
  calls `tools/package_release.py`, and removes the keychain/private material
  on exit;
- `scripts/sign-macos-self-signed.sh`: signs CLI, worker, and desktop with
  `/usr/bin/codesign`, then invokes strict verification/evidence collection;
- `tools/write_macos_self_signed_evidence.py`: verifies each Mach-O with
  `codesign --verify --strict`, collects `CDHash`/identifier and signed file
  hash/size, and writes sanitized evidence;
- `tools/package_macos_app_dmg.py`: builds `LawKB.app` from the verified
  portable package, places app-owned configuration/embedding resources in
  `Contents/Resources`, signs every file in `Contents/MacOS` and the bundle,
  verifies with `codesign --verify --deep --strict`, creates a UDZO DMG with
  `hdiutil`, and verifies the mounted app bundle and tree hash;
- `.github/workflows/macos-selfsigned-smoke.yml`: runs the real flow on a
  `macos-latest` runner with four compiled Mach-O fixtures plus a synthetic
  embedding pack, verifies the portable archive and mounted DMG, and uploads
  checksums, the portable manifest, and sanitized bundle/DMG evidence.

No private key, `.pem`, `.p12`, keychain, or password is copied into a
package. The package carries only `trust/lawkb-self-signed.cer` (public DER)
and `trust/lawkb-self-signed-evidence.json` (sanitized audit data).

## App bundle and DMG layout

`LawKB.app` uses bundle identifier `io.github.randyou.lawkb` and executable
`lawkb-desktop`. Its layout is:

- `Contents/Info.plist` with the numeric bundle version, full LawKB package
  version, minimum macOS version, and display metadata;
- `Contents/MacOS/lawkb-cli`, `lawkb-worker`, `lawkb-desktop`, and optional
  `libonnxruntime.dylib`;
- `Contents/Resources/config/evidence-policy.json`;
- `Contents/Resources/models/embedding` when the verified pack was supplied;
- `Contents/Resources/LICENSE`, `THIRD_PARTY_NOTICES.md`, `README.md`, and the
  public certificate under `trust/`.

The CLI/desktop resource resolvers now recognize the bundle's
`Contents/Resources/config` and `Contents/Resources/models/embedding` paths,
so packaged app-owned tuning and BGE packs are discovered without rebuilding.
The managed worker client also sets `ORT_DYLIB_PATH` to the adjacent verified
runtime when the user has not supplied an explicit value. Rust tests cover the
bundle resource paths and adjacent runtime lookup.

The app container and DMG are written beside the portable package as
`lawkb-v<version>-macos-<arch>-app/LawKB.app` and
`lawkb-v<version>-macos-<arch>.dmg`. `SHA256SUMS`, README and
`app-evidence.json` are included in the DMG staging directory. The outer
`lawkb-v<version>-macos-<arch>-app-dmg-evidence.json` records:

- bundle identifier, numeric/full version, architecture, every file hash, and
  the canonical bundle tree SHA-256;
- `codesign` authority, identifier, CDHash and team identifier for every
  Mach-O in `Contents/MacOS`;
- certificate/identity hashes and explicit `notarized=false`,
  `timestamped=false`, `full_chain_trusted=false`;
- DMG size, SHA-256, `hdiutil verify`, mount-time bundle tree equality and
  mount-time codesign verification.

## Manifest and verifier behavior

For this mode the package manifest records:

- `signed=true`;
- `signature_status=self-signed-local-acceptance`;
- `notarized=false`, `signature_timestamped=false`,
  `signature_full_chain_trusted=false`;
- `code_signature_verified=true`;
- certificate subject, identity hash, and DER certificate SHA-256;
- signed hashes/sizes plus codesign `CDHash` and identifier for all three
  binaries;
- required configuration components for public certificate and signing
  evidence.

Development verification checks the evidence, certificate hash, and every
signed binary hash/size. Production `--mode release` always rejects this
signature status and continues to require Developer ID signing and
notarization. The `macos-code-signing` release input remains pending and
blocking in self-signed manifests.

The packaged README explicitly warns that Gatekeeper may block first launch.
It recommends `codesign --verify/-dv`, per-test-machine certificate trust or
quarantine removal only when appropriate, and never globally disabling
Gatekeeper.

## Windows-side verification performed

- `python -m unittest discover -s tools -p "test_*.py"`: 58 passed, one
  existing platform condition skipped.
- New tests cover the standard bundle layout and plist, offscreen resources,
  bundle tree hashing, codesign authority/identifier/timestamp parsing,
  sanitized bundle/DMG evidence, identity mismatch rejection, codesign detail
  parsing, sanitized binary evidence, certificate DER checks, hook-driven
  `package_release.py` integration, manifest fields, development/production
  verifier behavior, tampered signed-binary rejection, and platform/flag
  validation.
- `bash -n scripts/package-macos-self-signed.sh` passed.
- `bash -n scripts/sign-macos-self-signed.sh` passed.
- `cargo test -p lawkb-app --lib`: 17 passed, including the two macOS bundle
  resource discovery tests.
- `cargo test -p lawkb-worker --lib client::tests`: 1 passed for adjacent ONNX
  Runtime discovery.
- `cargo clippy -p lawkb-app -p lawkb-worker --lib -- -D warnings` passed.
- `cargo fmt --all -- --check` passed.

## Real macOS verification status

The original portable-only `macos-selfsigned-smoke` workflow succeeded in run
`50476132796` on GitHub's `macos-latest` arm64 runner at source revision
`2bb19e0f56dec9f8b01f924f0a898da0c8e6bf16`. It compiled three real Mach-O
fixtures, created and unlocked a temporary keychain, imported the
RSA-3072/SHA-256 code-signing identity, added the keychain to the user search
list, signed all three binaries with `/usr/bin/codesign`, passed
`codesign --verify --strict`, packaged and re-verified the tar.gz, asserted
self-signed manifest/evidence fields and absence of private-key artifacts, and
confirmed production `--mode release` rejects the self-signed package.

The expanded bundle/DMG workflow succeeded in run `50483211351` on
`macos-latest` arm64 at source revision
`61d57fdc4473e4ee23aaf1c66e8e08a9aa961a94`. It compiled three executable
Mach-O fixtures plus a Mach-O `libonnxruntime.dylib`, created and signed the
standard bundle, signed the bundle itself, passed deep/strict codesign
verification, executed the bundled CLI fixture, created and verified the UDZO
DMG, attached it read-only, re-verified the mounted bundle, and confirmed the
portable self-signed package is still rejected by production release mode.

The archived evidence from that run records:

- bundle tree SHA-256
  `8ecbd36ecd97cc328c6d5c5077e96c0af88ed589c71e0120b97801512e70e855`
  across 15 bundle files;
- four signed Mach-O entries: CLI (`lawkb-cli`), worker (`lawkb-worker`),
  desktop bundle (`io.github.randyou.lawkb`) and runtime
  (`libonnxruntime`);
- self-signed authority `LawKB Local Acceptance`, `TeamIdentifier=not set`,
  certificate SHA-256
  `105fee3257c09766334c021c45acce683a4a00f8adafbb9acceb0029c9218bcc`;
- synthetic smoke DMG size 44,229 bytes and SHA-256
  `8418f39db515606e9d201bcffee2641db727b543ebb453cfa6ee3567fc42d8d8`
  (fixture artifact, not the production distribution).

An initial diagnostic run `50483075667` failed only because the unit test
compared an unresolved `/var/...` temporary path with macOS's canonical
`/private/var/...` result. The assertion now normalizes the expected path.

## Limits

- No Apple Developer ID, notarization ticket, Apple-notarized DMG, or automatic
  updater is produced. The self-signed app/DMG is for local acceptance and
  community review only.
- The certificate is ephemeral per invocation, so each rebuild has a new
  identity unless a future option reuses an explicit acceptance identity.
- Gatekeeper/public trust is false by design. Users must not represent this
  package as a publicly trusted macOS release.
- The real macOS run uses compiled Mach-O fixtures and a synthetic embedding
  pack to validate packaging/signing mechanics. It is not a full GPUI release
  build, real BGE inference, or clean-Mac desktop startup acceptance; those
  remain separate release gates.
