# macOS self-signed packaging and local acceptance boundary

Date: 2026-12-19  
Implementation host: Windows x86_64  
Target: macOS arm64/x86_64 portable package

## Result

The repository now has a reproducible macOS self-signed packaging path for
local acceptance and community preview. It intentionally does not claim Apple
Developer ID trust, Gatekeeper approval, or notarization.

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
- `.github/workflows/macos-selfsigned-smoke.yml`: runs the real flow on a
  `macos-14` runner with three compiled Mach-O fixtures and uploads only the
  archive checksum plus `release-manifest.json`.

No private key, `.pem`, `.p12`, keychain, or password is copied into a
package. The package carries only `trust/lawkb-self-signed.cer` (public DER)
and `trust/lawkb-self-signed-evidence.json` (sanitized audit data).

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

- `python -m unittest discover -s tools -p "test_*.py"`: 54 passed, one
  existing platform condition skipped.
- New tests cover codesign detail parsing, sanitized evidence writing,
  certificate DER checks, hook-driven `package_release.py` integration,
  manifest fields, verifier acceptance in development mode, fail-closed
  rejection in production mode, tampered signed-binary hash rejection, and
  platform/flag validation.
- `bash -n scripts/package-macos-self-signed.sh` passed.
- `bash -n scripts/sign-macos-self-signed.sh` passed.

## Real macOS verification status

The current execution host is Windows and cannot execute Apple
`security`/`codesign`. The workflow above is the real macOS validation step;
until a macOS run is observed, this report does not claim that OpenSSL import,
key partition, codesign identity selection, or Gatekeeper behavior has passed
on Apple infrastructure.

The workflow compiles real Mach-O fixtures on `macos-14`, creates the
self-signed identity, signs and verifies all three binaries, runs the package
verifier, inspects manifest fields and forbidden private-key artifacts, and
confirms production release mode rejects the self-signed package.

## Limits

- No Apple Developer ID, notarization ticket, `.app` bundle, DMG, installer,
  or automatic updater is produced.
- The certificate is ephemeral per invocation, so each rebuild has a new
  identity unless a future option reuses an explicit acceptance identity.
- Gatekeeper/public trust is false by design. Users must not represent this
  package as a publicly trusted macOS release.
- Full GPUI/desktop and bundled BGE package acceptance on clean macOS hardware
  remains separate from this signing smoke.
