# Desktop path pickers and backup/restore smoke

Date: 2026-12-19  
Base revision: `0ef1039`  
Platform: Windows 11 x86_64  
Feature branch: `feature/desktop-pickers-backup`

## Result

Passed. The GPUI desktop now exposes native folder/file prompt buttons for
workspace, embedding pack, and import paths, and a visible **Backup and
restore** panel. Backup creates a unique authority-only directory; restore
creates a separate workspace, rebuilds its derived index, and switches the
active desktop session without overwriting the source workspace.

## Picker coverage

A real `--features driver` window at `1200×800` found these visible buttons
with stable ids and labels:

| Element id | Visible label |
|---|---|
| `pick-workspace` | `选择文件夹…` |
| `pick-embedding-pack` | `选择文件夹…` |
| `pick-import` | `选择文件…` |
| `pick-backup-parent` | `选择文件夹…` |
| `pick-restore-source` | `选择备份…` |
| `pick-restore-parent` | `选择文件夹…` |

The buttons use GPUI's platform `prompt_for_paths` API with single-selection
options. Cancellation leaves the existing input unchanged. The native Windows
file dialog does not expose an extension filter through GPUI's cross-platform
`PathPromptOptions`, so the selected import path is validated in application
code before it is accepted; `.md`, `.markdown`, and `.txt` are accepted and
other extensions receive a visible failure.

The real GPUI driver can click application controls, but it cannot drive a
native OS modal dialog without an external desktop-automation dependency.
Therefore the modal selection itself was not simulated in the real-window
run. Folder/file validation and accepted/rejected paths are covered by the
view unit test, and typed paths remain supported as the deterministic driver
input path.

## Real backup and restore run

The driver opened a new workspace, imported `smoke-labor.md`, entered the
backup parent through its stable input id, and clicked `创建备份`.

Observed state:

- command/status: `Creating backup...` → `Backup created`;
- generated backup:
  `.tmp\desktop-ux-driver\backups\lawkb-backup-1797673387`;
- backup database: 159,744 bytes, one referenced object;
- recorded database SHA-256:
  `b77a98e0eff280d2659624601f0166ac9dca6f1ddc27be4b58e1c11887659beb`;
- `backup-result` accessibility label contained the generated path, byte
  count, object count, and full SHA-256.

A second real driver run opened the same workspace, entered that backup and
an existing restore parent, and clicked `恢复并重建索引`.

Observed state:

- command/status: `Restoring backup and rebuilding index...` →
  `Backup restored and index rebuilt: f5398234-86f3-5c43-b10e-db4f3de2705e`;
- restored workspace:
  `.tmp\desktop-ux-driver\restore\lawkb-restored-1797673595`;
- `restore-result` accessibility label reported one restored object, the
  backup and restored paths, generation
  `f5398234-86f3-5c43-b10e-db4f3de2705e`, and embedding
  `local-hash-char-ngram-v1:256`;
- the original `.tmp\desktop-ux-driver\workspace` remained present;
- searching `劳动合同解除` in the newly restored active session returned two
  results.

The same smoke was rerun after stripping Windows verbatim `\\?\` prefixes from
the restored destination construction; the app now displays a normal
drive-letter path.

## Automated validation

- `cargo test -p lawkb-desktop --features driver`: 16 passed.
- Service tests verify backup creation, new-directory restore, post-restore
  index rebuild, restored search, retained original workspace, and rejection
  of a restore parent inside the active workspace without session loss.
- Presenter tests verify backup summaries, restored generation/identity,
  search clearing, and rebuild-state update.
- View tests verify `.md`/`.txt` acceptance, unsupported-extension rejection,
  and directory validation.
- Rust formatting and Clippy are checked before feature commit.

## Boundaries

- Backup is synchronous in the background service; there is no separate
  cancel button while a filesystem backup/restore is running.
- Backup output directories use UTC Unix timestamps and a numeric suffix when
  two requests occur in the same second.
- Restore always creates a new workspace. It does not replace or delete the
  active workspace and does not restore derived indexes from the backup.
- This is a desktop affordance for the existing engine backup contract, not a
  new cloud sync or automatic scheduled-backup feature.
