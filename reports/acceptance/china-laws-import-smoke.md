# Local `china-laws` import smoke acceptance

Date: 2026-12-19  
Platform: Windows, `lawkb-cli` / `lawkb-worker` development build  
Feature branch: `feature/china-laws-corpus-import`

## Result

Passed for a two-document, non-bundled sample from the optional
`whthomas/china-laws` Markdown layout. The importer stripped frontmatter,
mapped source identity/status/effective dates, parsed article structure through
the managed worker, published one generation for the batch, and returned an
exact-law query from the real sample.

This is integration evidence, not a full-corpus performance or retrieval-quality
benchmark. Only synthetic fixtures are committed to this repository.

## Sample provenance and handling

The smoke used a local checkout at upstream commit
`5c7becc96df4c72597793ea5bbbdefda11626081` and two files kept outside Git:

| File under `markdown/法律/` | Bytes |
|---|---:|
| `中华人民共和国个人信息保护法.md` | 28939 |
| `中华人民共和国专利法（2008）.md` | 31031 |

The upstream repository's MIT `LICENSE` covers its scripts and documentation;
its README separately states that legal-text data comes from public government
sources, is outside the MIT grant, is for study/research, and must not be used
commercially. The local sample was used only for this smoke test and was not
copied into source control or packaged.

## Commands and observations

Dry run against the local checkout root:

```powershell
lawkb-cli.exe --workspace .tmp\corpus-verify import-corpus <local-checkout> `
  --dry-run --json
```

- exit code `0`;
- `discovered=2`, `parsed=2`, `failed=0`;
- no workspace was created or modified by dry-run.

Batch import with one final index publication:

```powershell
lawkb-cli.exe --workspace .tmp\corpus-verify import-corpus <local-checkout> `
  --index --json
```

- exit code `0`;
- `imported=2`, `duplicates=0`, `failed=0`;
- `blocks_created=190`;
- index disposition `published`;
- active generation:
  `a2e68280-3e05-52d2-8349-7c1261e0e313`, version `2`,
  `expected_items=190`.

Search smoke:

```powershell
lawkb-cli.exe --workspace .tmp\corpus-verify search `
  "个人信息保护法 第四十七条" --limit 3 --json
```

- exit code `0`;
- `mode=hybrid`, `evidence_status=sufficient`;
- top hit was Article 47 of the Personal Information Protection Law with
  `authority_status=effective`.

The importer test separately verifies repeated execution is idempotent and
reuses an up-to-date generation.

## Remaining limits

- Only two documents were exercised locally; the 32,000+ corpus has not been
  timed for import, memory, disk, or indexing P95.
- The importer records warnings for unsupported source fields such as
  `repealed_by`, `office`, and `publish`; it does not silently invent values.
- Upstream status text and dates require source-quality monitoring. Formal
  citations still need official-source verification.
- Real-corpus relevance, answer accuracy, jurisdiction filtering, and
  recall/refusal thresholds remain release validation work.
