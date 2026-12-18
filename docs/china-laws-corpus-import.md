# Importing a Local `china-laws` Checkout

`lawkb import-corpus` is an optional adapter for Markdown checkouts produced by
[whthomas/china-laws](https://github.com/whthomas/china-laws). It is intended
for a user who has prepared the corpus locally under terms acceptable to that
user. `lawkb` never downloads the corpus automatically and never bundles its
full text in this repository.

## License and Data Boundary

The upstream repository states that its scripts and documentation are MIT
licensed, while the legal-text data comes from public government sources and
is outside that MIT grant. Its README also says the data is for study and
research and must not be used commercially, and that official publications
prevail for formal citations.

Before importing a checkout, confirm that your intended use and local copy
follow the upstream and source-site terms. Keep the corpus outside this Git
repository, for example under `D:\LegalCorpora\china-laws`; do not add its
32,000+ Markdown files to `lawkb` commits. Tests in this repository use only
small synthetic fixtures whose metadata imitates the documented layout.
The 2026-12-19 two-document integration smoke and its exact limits are in
[the corpus import smoke report](../reports/acceptance/china-laws-import-smoke.md).

## Expected Layout

Point the command at either the repository root that contains `markdown/`, or
directly at `markdown/`:

```text
china-laws/
├── markdown/
│   ├── 法律/
│   │   └── 中华人民共和国民法典.md
│   └── 地方性法规/
│       └── 北京市/
│           └── example.md
├── README.md
└── script/
```

Only `.md` and `.markdown` files are scanned. Files are processed in a
deterministic relative-path order. Directory symlinks are not followed, so the
scan stays within the selected tree. Each file must start with flat YAML
frontmatter:

```markdown
---
id: "stable-upstream-id"
title: "示例法规"
type: "法律"
status: "有效"
effective_date: "2025-01-01 00:00:00"
url: "https://example.invalid/detail"
---

# 示例法规

第一条 ...
```

The built-in frontmatter reader accepts the flat `key: value` subset used by
`china-laws` and plain or single/double-quoted scalars. Nested mappings, lists,
block scalars, duplicate keys, missing delimiters, and malformed dates fail
the individual file explicitly; they are not guessed.

## Field Mapping

| Upstream field | `lawkb` handling |
|---|---|
| `id` (required) | `external_version_id`, giving each source record its stable identity |
| `title` (required) | document title |
| `type` | `regulation` for legal categories; text containing 案例/裁判文书/判决书 becomes `case`; 个人 becomes `personal_document` |
| `status` | `有效` → `effective`; `尚未生效` → `not_yet_effective`; `已修改`/`已废止` → `repealed_or_amended`; empty → `unknown`; `7` or other values → `unknown` with a warning |
| `effective_date` | `effective_from`; the optional `YYYY-MM-DD 00:00:00` time suffix is accepted, but `publish` is never substituted for this date. An effective/not-yet-effective record without this date imports with a warning because effective-only search will not return it |
| `repealed_date` | when valid and later than `effective_date`, `effective_to` is the preceding day because the upstream field is the repeal's effective date |
| `url` | `source_url` when non-empty |
| `repealed_by` | reported as a warning; the current authority schema has no field for this cross-reference |
| `office`, `publish` | accepted in the input but not persisted by the current authority model |

The frontmatter is removed before the document body is parsed, stored as the
immutable object, and indexed. Frontmatter therefore does not become
searchable legal text.

## Commands

Build the worker and CLI first so production imports use the article-aware
managed parser:

```powershell
cargo build -p lawkb-worker -p lawkb-cli

# Validate and report; this does not create or modify a workspace.
.\target\debug\lawkb-cli.exe --workspace D:\LawData\demo `
  import-corpus D:\LegalCorpora\china-laws --dry-run

# Batch-import all valid files, then build/publish one index generation.
.\target\debug\lawkb-cli.exe --workspace D:\LawData\demo `
  import-corpus D:\LegalCorpora\china-laws --index

# Complete machine-readable audit, including one result per discovered file.
.\target\debug\lawkb-cli.exe --workspace D:\LawData\demo `
  import-corpus D:\LegalCorpora\china-laws --json
```

`--source-id` overrides the default `china-laws`. `--index` runs
`resume_index` once after the batch rather than rebuilding for every file.
Repeating the same command is idempotent: unchanged files are reported as
duplicates and an up-to-date generation is reused.

For diagnostics on machines without the worker executable, `--inline-parser`
selects the small built-in paragraph splitter. It does not recognize the
worker's article hierarchy as accurately and should not be the normal bulk
import path.

## Failure and Audit Behavior

- Each malformed file is recorded as `failed` with its relative path and
  reason; valid files in the same batch still import.
- Engine validation errors for one document are recorded per file. Workspace
  lock, storage, corruption, and worker availability errors abort the batch
  instead of being hidden as thousands of file failures.
- The report contains discovered/parsed/imported/duplicate/failed counts,
  newly created block count, index disposition when requested, per-file
  warnings, and the full per-file result under `--json`.
- If any file failed, the command prints the report and exits non-zero so
  scripts cannot mistake a partial import for a clean run.

## Current Limits

- This adapter imports local Markdown only; it does not run the upstream
  crawler or refresh statuses from the official database.
- It does not download official Word/PDF originals and does not automate
  `repealed_by` resolution.
- `office` and `publish` are not yet first-class metadata in the authority
  schema; preserve the original checkout if those fields are needed for audit.
- A full 32,000-file import has not yet been benchmarked as part of the
  release acceptance suite. Run `--dry-run` first and monitor disk/time before
  a first full import.
- The importer copies normalized search metadata to the authority record:
  `jurisdiction=cn`, `cn`, `national` or `local`, `province:<name>` for local
  regulations, and `type:<type>` when supplied. This metadata is available to
  the hard filters documented in [retrieval-filters.md](retrieval-filters.md).
