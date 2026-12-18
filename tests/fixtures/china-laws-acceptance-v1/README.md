# `china-laws` Frozen Acceptance Queries v1

This directory is an independently selected frozen acceptance fixture for a
user-provided local checkout of
[`whthomas/china-laws`](https://github.com/whthomas/china-laws).

The fixture stores queries, expected `(relative path, article key)` targets,
negative probes, and provenance hashes. It does not copy statute text.

## Freeze contract

- Upstream revision: `5c7becc96df4c72597793ea5bbbdefda11626081`
- Query count: 16 (12 answerable, 4 no-answer)
- Query split: `acceptance`
- Frozen on: 2026-12-19
- Query file SHA-256:
  `169ac091b2620240da1efbf8fd5089a725bdbf1e34cfaabe6b25ac1c570a4acd`

`manifest.json` was committed before any acceptance retrieval run. Labels and
thresholds must not be changed after observing acceptance ranks.

The five selected upstream laws are all marked `有效` at the pinned revision:

- `法律/中华人民共和国消费者权益保护法.md`
- `法律/中华人民共和国电子商务法.md`
- `法律/中华人民共和国数据安全法.md`
- `法律/中华人民共和国著作权法.md`
- `法律/中华人民共和国行政处罚法.md`

The operator prepares these files in a local corpus root outside Git. The
runner verifies their byte sizes and SHA-256 values against `manifest.json`
before importing. Extra or missing Markdown files are rejected.

Upstream scripts and documentation are MIT licensed; legal-text data is
outside that grant and is supplied locally by the operator. The data is not
bundled or relicensed by `lawkb`.

## Running

Acceptance execution is fail-closed:

1. a sibling `manifest.json` with a matching `query_file_sha256` is required;
2. `--run-frozen-acceptance` is required;
3. results/report/summary must not already exist;
4. an exclusive `<results>.acceptance.lock` file prevents a second run for
   the same result path and persists as attempt evidence.

Run the hashing baseline and BGE configurations once each with distinct
results paths. See `docs/real-corpus-evaluation.md` for the exact commands.
