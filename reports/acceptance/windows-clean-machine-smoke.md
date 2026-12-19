# Windows clean-profile installer acceptance smoke

Date: 2026-12-19

Base commit: `91332a9`

Scope: **clean profile and clean install directory on the build host**, not a
clean Windows VM.

## Result

Passed against the existing self-signed per-user NSIS installer. The test
installer remains local acceptance material: its self-signed Authenticode chain
is not publicly trusted and it is not timestamped.

| Item | Value |
|---|---|
| Installer | `lawkb-v0.1.0-acceptance.1-windows-x64-setup.exe` |
| Installer bytes | `311,465,304` |
| Installer SHA-256 | `e6b6f41e93f1acf96e09f10a6cbab87133728b94679bab598b84baf7368f2b73` |
| Payload version | `0.1.0-acceptance.1` |
| Payload tree SHA-256 | `f38acd29e6bba58b137429fe631225fb38348c6738ee993e23f4e55ac256aa1a` |
| Authenticode status | `UnknownError` (expected untrusted self-signed chain) |
| Signer | `CN=LawKB Local Acceptance` |
| Signer thumbprint | `BAA5C6958FB91A275C27162334178B625E48080F` |
| Machine-readable evidence | `reports/acceptance/windows-clean-profile-evidence.json` |

The run installed into a new temporary directory with NSIS `/D=`, verified the
installed payload, ran the packaged CLI/worker with an isolated profile
environment, started the packaged GPUI desktop twice, uninstalled silently, and
verified that user data outside the installation `app` directory survived.

## Isolation boundary

`scripts/test-windows-clean-profile.ps1` creates a unique temporary work root
and runs the installer and packaged processes with:

- `USERPROFILE` and `HOME` under the temporary work root;
- `APPDATA`, `LOCALAPPDATA`, `TEMP`, and `TMP` under that isolated profile;
- `PATH` restricted to `%SystemRoot%\System32;%SystemRoot%`;
- `LAWKB_WORKER_BIN`, `LAWKB_EMBEDDING_PACK`, `LAWKB_EVIDENCE_POLICY`,
  `ORT_DYLIB_PATH`, Cargo/Rust, Python, and FXC variables removed;
- config and desktop single-instance paths redirected under the temporary
  work root.

Before execution, the script asserts that `cargo.exe`, `rustc.exe`, `fxc.exe`,
`python.exe`, `python3.exe`, and `git.exe` are not resolvable from the child
`PATH`. The recorded run found zero visible development tools.

The installer is per-user NSIS and cannot virtualize the current user's HKCU
registry hive. The harness therefore refuses to start if LawKB uninstall
metadata, either LawKB shortcut, or the default per-user install directory
already exists. On completion or failure it removes only the temporary
install's registry key, shortcuts whose target is inside that temporary
install, and the validated `lawkb-clean-profile-*` temporary directory.
Shortcuts created during this run followed the isolated environment and were
found at:

```text
<isolated-profile>\home\Desktop\LawKB.lnk
<isolated-profile>\home\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\LawKB\LawKB.lnk
```

No shortcut was written to the signed-in user's normal shell folders in this
run. The preflight guard protects a machine with an existing real LawKB
installation from being modified by this smoke.

## Observed results

1. Silent installer exit code was `0`; the installed payload verifier passed
   and the HKCU uninstall metadata pointed at the temporary install root.
2. Both expected shortcut targets resolved to the temporary
   `app\bin\lawkb-desktop.exe`. The default
   `%LOCALAPPDATA%\Programs\LawKB` directory was never created.
3. The packaged CLI discovered the adjacent `models\embedding` pack,
   `bin\onnxruntime.dll`, and worker without override variables. `index status`
   reported `bge-small-zh-v1.5`, `fastembed-8.0.0-ort-dynamic-cpu`, and 512
   dimensions.
4. A UTF-8 Chinese labour-contract fixture produced five authoritative blocks
   and BGE generation `1872ef5a-25bc-5114-955e-2a2e624b9d65`. The query in
   `tests/fixtures/windows-clean-profile/query.txt` returned
   `mode=hybrid`, `evidence_status=sufficient`, and five hits. Article 37
   (`第三十七条`) ranked first and contained the expected notice-period phrase.
5. CLI backup creation, restore into a new workspace, index rebuild, and
   restored search all exited `0`. The restored search again returned
   `mode=hybrid`, `evidence_status=sufficient`, and five hits.
6. `lawkb-desktop.exe` is `IMAGE_SUBSYSTEM_WINDOWS_GUI (2)` and opened a
   visible `Zed::Window` titled `LawKB · 离线法律知识库`. Startup diagnostics
   recorded loop entry, initialization completion, and `GPUI window opened`.
7. A second installed desktop launch exited `0`, kept the first process alive,
   and logged that the existing instance observed the owner PID and requested
   foreground activation.
8. A native Win32 window probe sampled every 20 ms using Toolhelp process
   snapshots, `EnumWindows`, and visible-window checks. It observed zero
   visible windows owned by `lawkb-cli.exe` or its worker/console-host children
   during init/import/index/search/backup/restore. During desktop testing it
   observed the expected GUI window and zero visible console windows
   (`ConsoleWindowClass`, `CASCADIA_HOSTING_WINDOW_CLASS`, or
   `PseudoConsoleWindow`).
9. Silent uninstall exited `0` and removed `app`, uninstall registry metadata,
   and both shortcuts. The sentinel outside `app`, the isolated user workspace,
   and the restored user workspace remained present. The temporary work
   directory was then removed.

## Automated coverage

- `python -m unittest tools.test_windows_clean_profile -v` checks the ASCII-safe
  Windows PowerShell 5 script, native probe source, UTF-8 fixture/query, and
  recorded evidence invariants (6 tests).
- `.github/workflows/package-smoke.yml` parses the PowerShell script and
  compiles the C# window/PE probe on `windows-latest`.
- Run the full acceptance against a local installer:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass `
  -File scripts/test-windows-clean-profile.ps1 `
  -InstallerPath .\dist\windows-installer\lawkb-v0.1.0-acceptance.1-windows-x64-setup.exe `
  -EvidencePath .\reports\acceptance\windows-clean-profile-evidence.json
```

Use `-KeepWorkDir` only for diagnosis; it preserves the generated logs and
workspaces in the unique temporary work directory and reports its path.

## Limits and release boundary

- This run used the build host with an isolated profile environment and a
  fresh temporary installation. It is **not** a clean Windows VM or
  clean-machine acceptance.
- Windows Sandbox and Hyper-V are not enabled/available to this non-elevated
  session, so a disposable VM could not be run.
- The HKCU uninstall key is real per-user registry state during the run. The
  preflight guard and post-run key verification keep the acceptance bounded,
  but a true clean VM remains the release gate.
- The self-signed installer is not public-CA trusted and the automatically
  generated uninstaller is not separately Authenticode-signed.
- The installed GPUI app was checked for real startup, visible window, and
  single-instance activation. Interactive import/search/read/note UI was
  exercised by the separate GPUI driver acceptance report.
- No MSI, automatic updater, SmartScreen reputation, or upgrade-over-running
  installer behavior is claimed.
