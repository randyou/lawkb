# `china-laws` Development Smoke Queries v1

This directory contains a deliberately small **development smoke** query set
for a user-provided local checkout of
[`whthomas/china-laws`](https://github.com/whthomas/china-laws). It is not a
frozen release acceptance set and its metrics must not be presented as legal
answer quality.

The fixture stores queries and expected `(relative path, article key)` targets,
but does not copy statute text. The authoritative upstream revision used for
the first smoke is:

`5c7becc96df4c72597793ea5bbbdefda11626081`

`manifest.json` records the same revision, data boundary, file sizes, and
SHA-256 checksums in machine-readable form.

Selected files when that smoke is run:

- `法律/中华人民共和国个人信息保护法.md` — 28,532 bytes, SHA-256
  `d62d20d9840354ee76e418dcd0c388f70ba6b8af18dfa8b69e5e6fea4256da74`
- `法律/中华人民共和国劳动合同法.md` — 37,577 bytes, SHA-256
  `4fee16b8af2555bf797e06c0fdb84578412e5bdc4ce9ff243a142dd3dc7563df`
- `法律/中华人民共和国专利法.md` — 34,192 bytes, SHA-256
  `a00e1cd542bbc9c8ab5b30d1cfc8f65d160b52639e5f49c1868022dfbaeb94e0`
- `法律/中华人民共和国民法典.md` — 330,946 bytes, SHA-256
  `fa9be5952883aa5f666489a70e5786b019f3ab5848b2312f439b529ff9346ea8`

The downloader or operator prepares those files outside Git. Upstream's MIT
license covers its scripts and documentation, not the legal-text data; see
`docs/china-laws-corpus-import.md`.

## Query record

| Field | Meaning |
|---|---|
| `query_id` | Unique stable smoke identifier |
| `split` | The evaluator currently accepts `tuning` or `acceptance`; all rows here are `tuning` and explicitly non-release |
| `category` | Metric grouping |
| `query` | Query sent to `lawkb search` |
| `expected_refs` | Expected upstream relative Markdown path and article key |
| `expect_empty` | Whether the smoke expects no result |
| `filters` | Jurisdiction, required tags, and excluded tags sent as hard CLI filters |
| `authority` / `as_of` | Applicability filter and evaluation date |
| `risk_tags` | Failure modes being probed |
| `corpus_revision` | Pinned upstream Git revision for provenance |

The runner converts a hit's `version_id` back to the imported Markdown path and
extracts its leading article key from the block title. This avoids embedding
generated UUIDs in the committed query file.

Run with `tools/run_real_corpus_eval.py`; see `docs/real-corpus-evaluation.md`.
