# Retrieval metadata filters

`lawkb` stores structured source metadata in the SQLite authority record and
denormalizes it into the derived LanceDB generation so hard filters run during
recall rather than after a top-k list has already been truncated.

## Imported metadata

Each imported document may carry:

| Field | Meaning |
|---|---|
| `source_id` | Stable source collection identifier, such as `china-laws` or `manual` |
| `source_kind` | `regulation`, `case`, or `personal_document` (CLI spelling: `regulation`, `case`, or `personal`) |
| `jurisdiction` | Normalized authority/forum label such as `cn`, `us`, or `us-ca` |
| `tags` | Normalized structured labels such as `cn`, `national`, `local`, `effective`, `foreign`, or `data` |

Jurisdiction values and tags are trimmed, lower-cased, sorted, and de-duplicated.
Tags reject empty values, control characters, `|`, and values longer than 64
characters. `source_id` is trimmed and matched case-insensitively through the
normalized filter input; the authority identity keeps its original stored form.

Single-file import accepts:

```powershell
lawkb --workspace .tmp/demo import .\rule.md `
  --source-id china-laws `
  --jurisdiction cn `
  --tag cn `
  --tag national `
  --status effective `
  --effective-from 2020-01-01 `
  --index
```

The optional `import-corpus` command derives `jurisdiction=cn` and structured
tags from the local `china-laws` tree (`cn`, `national` or `local`,
`province:<name>` for local regulations, and `type:<type>` when present).

## Search filters

`SearchFilters` supports:

- exact `source_kind`;
- exact `source_id`;
- exact normalized `jurisdiction`;
- all tags in `include_tags`;
- no tag in `exclude_tags`.

CLI mapping:

| CLI flag | Filter |
|---|---|
| `--jurisdiction cn` | `jurisdiction = "cn"` |
| `--source-id china-laws` | `source_id = "china-laws"` |
| `--kind regulation` | `source_kind = "regulation"` |
| `--tag cn --tag national` | require both `cn` and `national` |
| `--exclude-tag us --exclude-tag california` | exclude any hit carrying either tag |

Example:

```powershell
lawkb --workspace .tmp/laws search "预告通知期" `
  --jurisdiction cn `
  --tag cn `
  --exclude-tag us `
  --exclude-tag california `
  --authority effective `
  --as-of 2026-12-18 `
  --explain `
  --json
```

Every filtered result includes a notice beginning with
`metadata filters applied:` so `--json` and `--explain` show the effective
constraints. Conflicting constraints such as requiring and excluding the same
tag return an invalid-input error.

## Index generations and upgrades

The authoritative schema is SQLite v4 (`legal_versions.jurisdiction` and
`legal_versions.tags`). Existing v3 workspaces migrate automatically; legacy
rows receive `jurisdiction = NULL` and `tags = []`.

New generations include `source_kind`, `source_id`, `jurisdiction`, and tags
in the LanceDB table and use a metadata-aware generation identity. An older
active generation remains usable for unfiltered queries, but a filtered query
fails clearly with a rebuild instruction because that table lacks the filter
columns. Run `lawkb index rebuild` (or `index resume`) once after upgrading.

## Evaluation wiring

`tools/run_cli_eval.py` now imports each synthetic fixture document with its
fixture tags and jurisdiction, then maps every query's `forbidden_tags` to
repeated `--exclude-tag` arguments. Filter violations reported by `tools/eval.py`
therefore measure failures of a real hard-filter path, not only a post-hoc
scoring mismatch.
