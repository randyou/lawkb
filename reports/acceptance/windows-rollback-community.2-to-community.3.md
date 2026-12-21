# Windows x64 rollback drill — community.2 to community.3

**Passed on 2026-12-21.** This drill covers a change of embedding provider
between two hosted portable builds with SQLite schema 4. It does not establish
compatibility across schema versions, native installers or other operating systems.

| Phase | Hosted ZIP | Model | Authoritative blocks | First expected hit |
|---|---|---|---:|---|
| Original | [community.2](https://github.com/randyou/lawkb/actions/runs/50705991576) | Hash, 256 dimensions | 5 | Rank 1 |
| Upgrade from backup | [community.3](https://github.com/randyou/lawkb/actions/runs/50739804917) | BGE, 512 dimensions | 5 | Rank 1 |
| Rollback from pre-upgrade backup | community.2 | Hash, 256 dimensions | 5 | Rank 1 |

The [recorded result](windows-rollback-community.2-to-community.3.json) includes
both hosted ZIP hashes, the active embedding fingerprints and data digests.
The local build with the same community.3 version has a different digest.

## Reproduce

Use Windows x64, Python 3.11 or later and the extracted workflow artifacts.
From the repository root, adjust only the two ZIP paths as needed.

```powershell
python tools/smoke_windows_rollback.py `
  .tmp/accept28/win/lawkb-v0.1.0-community.2-windows-x64.zip `
  .tmp/accept29/win/lawkb-v0.1.0-community.3-windows-x64.zip
```

The script pins both ZIP hashes before executing binaries. It uses temporary
profiles, an isolated PATH and a copy of the repository's labour-contract
fixture. It accepts no workspace path. Exit code zero indicates success.

## Checks and recovery boundary

1. The old CLI imported the fixture and backed up revision 1. The backup
   excluded the generated index. The new CLI restored to a fresh directory,
   rebuilt the index, returned a dense match and backed up the upgraded copy.
2. Source object hashes and sizes were unchanged. All five `show --json`
   records matched across stages, including text, IDs and metadata. Each query
   returned hybrid results with sufficient evidence.
3. Appending bytes to a disposable copy of the SQLite backup triggered a
   checksum or size rejection before a destination appeared. Restoring over the
   upgraded workspace also failed. A repeat query confirmed it remained usable.
4. The old CLI restored the untouched pre-upgrade backup into a third directory
   and rebuilt the hash index. The rollback and original workspaces returned
   identical records and the same top hit.

For a real rollback, stop all writers and preserve the upgraded workspace and
its separate backup. Use the [rollback procedure](../../docs/limitations-and-rollback.md#rollback-procedure).
Restoring the pre-upgrade snapshot excludes later edits. Reconcile those
separately before retiring the upgraded copy. This drill did not perform an
in-place downgrade or test recovery of later edits.
