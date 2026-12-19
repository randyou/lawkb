# Windows self-signed NSIS installer smoke

Date: 2026-12-19  
Base commit: `03e00cd`  
Tool: NSIS `3.13` installed from the official `NSIS.NSIS` winget package  
Input package ZIP SHA-256:
`401c14a5b57e85eed3c4261bbddada6a6123a93ab2972c8f6026200ae43839c7`

## Result

Passed for a local, self-signed per-user NSIS acceptance installer. This is
not a public-CA signed production installer.

| Item | Value |
|---|---|
| Installer | `lawkb-v0.1.0-acceptance.1-windows-x64-setup.exe` |
| Installer bytes | `311,465,304` |
| Installer SHA-256 | `e6b6f41e93f1acf96e09f10a6cbab87133728b94679bab598b84baf7368f2b73` |
| Payload files | `17` |
| Payload bytes | `968,116,925` |
| Payload tree SHA-256 | `f38acd29e6bba58b137429fe631225fb38348c6738ee993e23f4e55ac256aa1a` |
| Authenticode signer | `CN=LawKB Local Acceptance` |
| Signer thumbprint | `BAA5C6958FB91A275C27162334178B625E48080F` |
| Timestamped / public chain | no / no |

The generated `.manifest.json` records installer size/hash, payload tree hash
and file count, signing evidence, and preservation boundaries. The `.sha256`
sidecar matches the installer.

## Installer behavior

- Default per-user install root: `%LOCALAPPDATA%\Programs\LawKB`.
- Payload lives under the dedicated `app` subdirectory.
- Creates Start Menu and desktop shortcuts on normal installs.
- Writes HKCU uninstall metadata and supports silent `/S` installation.
- `-SelfSign` signs the installer itself with the local acceptance
  certificate; packaged executables already carry their own signatures.
- Upgrade replaces only the dedicated `app` directory. The user is told to
  close a running desktop before interactive upgrade.
- Uninstall removes `app`, installer/uninstaller, shortcuts and registry
  entries; workspaces and content outside `app` are not targeted.

## Actual smoke

The final signed portable ZIP was expanded into a fresh directory and its
package verifier passed. The installer was built from that verified payload,
then signed and installed silently to:

```text
.tmp\installer-smoke\install
```

Observed results:

1. Installer exit code `0`; `install\app`, `uninstall.exe`, and the app
   directories/files were created.
2. A sentinel file placed at `install\workspace-sentinel.txt` before install
   remained present.
3. Installed `app\verify-package.ps1` passed with 9 components, 17 files, and
   12 declared artifacts.
4. Installed `app\bin\lawkb-desktop.exe` remained Authenticode-signed with the
   expected self-signed thumbprint.
5. Installed desktop startup log recorded `GPUI window opened`.
6. Launching the installed desktop a second time kept the first alive; the
   second exited `0` and logged `existing desktop activation requested`.
7. Silent uninstall exited `0`; `install\app` and `uninstall.exe` were removed,
   the desktop shortcut was removed, and `workspace-sentinel.txt` remained.

`scripts/test-windows-installer.ps1` additionally passed a self-contained
fixture: tampered package rejection, version mismatch rejection, unsigned
development installer build, silent install, installed payload verification,
silent uninstall, and sentinel preservation outside `app`.

The values in the table are the final v3/UX rebuild. It was produced with
`-SelfSign` without manually supplying a thumbprint, installed silently,
verified, startup-smoked (`GPUI window opened`), and uninstalled; the sentinel
outside `app` remained. This run also verified the fix for the default
certificate argument-binding path.

## Limits

- The installer certificate is self-signed and untimestamped. Production
  release still requires a publicly trusted Authenticode certificate and
  RFC 3161 timestamp.
- The automatically generated uninstaller is not separately Authenticode
  signed; the installer and packaged application binaries are signed.
- This was tested on the build machine, not a clean Windows VM. SmartScreen
  reputation, public-CA trust, clean-machine startup, and upgrade-over-running
  app behavior remain release gates.
- MSI was not built; NSIS is the selected first installer path. No automatic
  updater is included.
- Large NSIS LZMA compression is intentionally slow (about four minutes for
  the current bundled ONNX payload); this build-time cost does not affect
  install or runtime startup.
