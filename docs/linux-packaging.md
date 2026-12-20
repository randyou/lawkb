# Linux x64 official package

LawKB provides a Linux x64 community package built on Ubuntu. The official
workflow produces a portable tar.gz and a Debian package, then self-signs the
release artifacts with an ephemeral OpenPGP key. It bundles:

- `lawkb-cli`, `lawkb-worker`, and the GPUI `lawkb-desktop`;
- app-owned `config/evidence-policy.json`;
- the hash-pinned `BAAI/bge-small-zh-v1.5` ONNX model and tokenizer pack;
- Microsoft ONNX Runtime 1.31.0 CPU `libonnxruntime.so`;
- the license, third-party notices, release manifest, and Python verifier.

Model weights and native runtimes are not stored in Git. They are downloaded
outside the tracked worktree from fixed URLs and rejected unless their byte
size and SHA-256 exactly match the release pins. The worker is compiled with
`fastembed-embeddings`; that feature is what enables the verified local model
pack to run inside the managed worker.

## Build locally on Ubuntu x64

Install the GPUI build prerequisites listed in
`.github/workflows/linux-official-package.yml`, then run:

```sh
python3 tools/prepare_linux_release_resources.py \
  --output-root .tmp/linux-release-resources

./scripts/package-linux-official.sh \
  --version 0.1.0-linux-acceptance.1 \
  --profile release \
  --embedding-pack .tmp/linux-release-resources/embedding-pack \
  --onnx-runtime-lib .tmp/linux-release-resources/onnxruntime/libonnxruntime.so \
  --external-self-signed \
  --output-root dist

python3 tools/sign_linux_self_signed_release.py \
  --dist dist \
  --output-dir dist/signing
```

The resulting files are:

```text
dist/
  lawkb-v<version>-linux-x86_64/
    bin/lawkb-cli
    bin/lawkb-worker
    bin/lawkb-desktop
    bin/libonnxruntime.so
    config/evidence-policy.json
    models/embedding/
    release-manifest.json
    verify-package.py
    ...
  lawkb-v<version>-linux-x86_64.tar.gz
  lawkb-v<version>-linux-x86_64.tar.gz.sha256
  lawkb_<debian-version>_amd64.deb
  lawkb_<debian-version>_amd64.deb.sha256
  linux-release-evidence.json
  signing/
    lawkb-linux-release-public-key.asc
    SHA256SUMS
    SHA256SUMS.asc
    linux-self-signed-release.json
    *.asc
```

The `.deb` installs the portable tree under `/usr/lib/lawkb`, exposes
`/usr/bin/lawkb` and `/usr/bin/lawkb-desktop` as symlinks, and installs a
desktop entry and scalable application icon. User workspaces stay outside the
package. App-owned configuration and model resources remain under
`/usr/lib/lawkb` so a package upgrade replaces them with the version shipped
by that package.

The signer creates an ephemeral RSA-3072 OpenPGP key, exports only the armored
public key, signs the tar.gz, `.deb`, `SHA256SUMS`, and release evidence, then
verifies every signature in a fresh keyring. The private key/home is discarded.
`linux-self-signed-release.json` records fingerprint, subject, public-key hash,
artifact hashes/signature hashes, and explicit `ephemeral_key=true`,
`timestamped=false`, `public_trust_established=false`.

These detached signatures are self-signed community evidence, not a
third-party identity or reputation claim. SHA-256 sidecars remain integrity
check data.

## Ubuntu runner acceptance

`.github/workflows/linux-official-package.yml` runs on Ubuntu x64 with a
240-minute timeout. It:

1. downloads and hash-verifies the pinned BGE pack and ONNX Runtime archive;
2. builds the release CLI, BGE-enabled worker, and GPUI desktop;
3. assembles and verifies the portable archive and `.deb` and declares the
   external self-signed policy in the package manifest;
4. extracts them into a new directory outside the repository;
5. runs both packaged Python verifiers and compares `.deb` payload hashes with
   the portable package;
6. starts `lawkb-cli` with a minimal `/usr/bin:/bin` environment, with
   `ORT_DYLIB_PATH`, `LAWKB_WORKER_BIN`, and `LAWKB_EMBEDDING_PACK` absent;
7. imports the five-block Chinese fixture, publishes a real BGE/LanceDB index,
   checks the embedding fingerprint, runs hybrid search, reads the matching
   authoritative text, creates/restores a backup, rebuilds the restored index,
   and searches again;
8. starts the packaged GPUI desktop under Xvfb with Mesa's software Vulkan
   driver, confirms `GPUI window opened`, starts a second process against the
   same isolated runtime directory, and confirms it exits without replacing
   the first instance;
9. creates and verifies self-signed OpenPGP signatures and uploads the public
   key, detached signatures, checksums, and evidence with the packages;
10. re-imports the published public key into a fresh keyring, verifies every
    detached signature and `SHA256SUMS`, installs the `.deb` on the ephemeral
    runner, exercises the installed CLI with the bundled BGE model, removes
    the package, and checks that user-data sentinels survive and system files
    are removed.

`tools/smoke_linux_release.py` records the actual commands and outcomes in a
machine-readable smoke artifact. Its environment sets an isolated `HOME`,
`TMPDIR`, `XDG_RUNTIME_DIR`, `XDG_STATE_HOME`, and `XDG_CACHE_HOME`, so the
test does not read or write a real user profile.

## Scope and limits

- The runtime smoke runs on a hosted Ubuntu x64 runner. It is not a clean
  desktop VM, live Wayland session, or physical-machine acceptance.
- Xvfb and software Vulkan prove that the packaged GPUI process reaches a real
  window; they do not establish GPU performance, frame rate, or full manual UI
  coverage.
- Linux second-instance handling rejects the duplicate process. The current
  window-raise implementation is Windows-specific, so Linux logs activation as
  unavailable instead of claiming the existing window was focused.
- The Debian package carries an external self-signed OpenPGP signature. The
  ephemeral GitHub runner lifecycle covers real `apt-get` install, installed
  CLI/BGE use, and `dpkg -r` removal; it is still not a physical workstation,
  upgrade-over-old-version, or file-system power-loss test.
- Linux desktop runtime dependencies remain system libraries declared by the
  `.deb` control file. The portable tar.gz requires those same libraries to
  be installed by the user.
- Release completeness still requires a clean-machine offline run, legal and
  license review of redistributed model/runtime assets, SBOM/release notes,
  and the project's remaining platform acceptance gates.

The packaging implementation is `tools/package_linux_official.py`, with
resource preparation in `tools/prepare_linux_release_resources.py`, Debian
assembly in `tools/build_linux_deb.py`, self-signing in
`tools/sign_linux_self_signed_release.py`, and runtime acceptance in
`tools/smoke_linux_release.py`; published-signature and package-lifecycle
verification live in `tools/verify_linux_community_release.py`. Focused tests
live in `tools/test_linux_release.py`,
`tools/test_linux_self_signed_release.py`, and
`tools/test_verify_linux_community_release.py`.

The first observed Ubuntu runner result is recorded in
[reports/acceptance/linux-official-package.md](../reports/acceptance/linux-official-package.md).
