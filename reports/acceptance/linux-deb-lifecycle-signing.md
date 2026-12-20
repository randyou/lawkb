# Linux community signature verification and Debian package lifecycle

Date: 2026-12-20
Branch: `feature/linux-deb-lifecycle-smoke`
Validated source: `e922efc`
Fast acceptance run: `50643239705` (Ubuntu x64, workflow_dispatch)
Targeted job result: **passed**

The overall workflow conclusion is `cancelled` because the unrelated
`cross-platform-package-smoke (macos-latest)` job was cancelled. The
`linux-deb-lifecycle-smoke` job itself completed with `success`, and its
evidence artifact was uploaded successfully before the workflow ended.

## What passed

The manual acceptance job downloaded the published Linux community artifact from
run `50491579814`, generated fresh ephemeral self-signed OpenPGP detached
signatures for those downloaded artifacts with the corrected signer into
`signing-verified/`, and then verified them in a new keyring. It checked all detached signatures,
fingerprints, artifact sizes and SHA-256 values, and `SHA256SUMS` before
touching the package manager.

The recorded signing fingerprint is
`36B6BF41B948C0B792952139231F061A07A98DBE`. The four verified records are the
portable tar.gz, Debian package, release evidence, and `SHA256SUMS`. Public-key
SHA-256 is
`229741893b3934c69f1bb10fdc93c9d30fa5a76cfc2e673a575a58e77bc5469e`.
The evidence keeps `public_trust_established=false`; GPG VALIDSIG proves
self-signature consistency, not a third-party identity chain.

Artifact hashes during the accepted run:

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `lawkb-v0.1.0-community.1-linux-x86_64.tar.gz` | 298,127,777 | `d71859b1fc12b9fbd7ec185cea0717205d47c04d344e93f30c064fd1e2ebbc0a` |
| `lawkb_0.1.0~community.1_amd64.deb` | 201,169,006 | `27e75428b0e1e3705f0354b1e9dfc9ca261290dc4fe4fb7a52bc9c32fec2cad7` |

The ephemeral GitHub runner then performed a real package-manager lifecycle:

1. confirmed `lawkb` and all target system paths were absent before install;
2. installed the `.deb` with `sudo apt-get install -y --no-install-recommends`;
3. verified installed version `0.1.0~community.1`, `/usr/bin/lawkb` and
   `/usr/bin/lawkb-desktop` symlinks, desktop entry, icon, and the installed
   `/usr/lib/lawkb` tree with `verify_release_package.py --mode community`;
4. ran the installed CLI with minimal environment and no
   `ORT_DYLIB_PATH`/`LAWKB_WORKER_BIN`/`LAWKB_EMBEDDING_PACK` overrides: five
   blocks imported, BGE 512-dimensional fingerprint selected, `mode=hybrid`
   with sufficient evidence, authoritative text shown, backup/restore/rebuild
   and restored hybrid search passed;
5. removed the package with `sudo dpkg -r lawkb`, confirmed the system paths and
   package state were absent, and verified a user-data sentinel outside the
   package was byte-for-byte preserved.

The machine-readable evidence is attached to run `50643239705` as
`lawkb-linux-deb-lifecycle-evidence` (`linux-deb-lifecycle.json`, 4,396 bytes).

## Defect found and fixed

The first fast run `50642653567` failed before lifecycle execution because the
signer placed tar.gz/deb/evidence `.asc` files beside `dist/` artifacts while
the upload workflow collected only `dist/signing/*`. The published artifact
therefore lacked three detached signatures even though the signer had verified
them locally before upload.

Commit `9aab656` changed the signer to write every detached signature into the
signing directory. Commit `e922efc` run `50643239705` re-signed the downloaded
artifact into an isolated `signing-verified/` directory and proved that all four
signatures are present, uploaded-format compatible, independently verifiable,
and sufficient for the Debian lifecycle. The next `community-release.yml` tag
or manual run will use the corrected signer directly in `dist/signing/`.

## Safety boundary and remaining limits

- System installation is only allowed on Linux when `GITHUB_ACTIONS=true` and
  the explicit `--lifecycle-ephemeral-ci` flag is supplied. It refuses a host
  where LawKB or any target system path already exists.
- The job installs dependencies through apt on an ephemeral hosted runner and
  removes `lawkb` in a `finally` path even if installed CLI verification fails.
- This covers same-version install/use/remove. Upgrade over an older installed
  version, downgrade rejection, power-loss/file-system failure, physical GPU
  startup, and real-user workstation acceptance remain open.
- The existing Linux artifact from run `50491579814` still lacks the three root
  `.asc` files in its uploaded copy; the corrected branch proves the fixed
  signer by re-signing that artifact and a new community workflow run is needed
  to publish the repaired artifact set.
