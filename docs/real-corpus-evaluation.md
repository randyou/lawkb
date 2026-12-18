# Real-Corpus Evaluation Smoke

`tools/run_real_corpus_eval.py` exercises the real CLI, managed worker, and
LanceDB generation against a local Markdown checkout of
[`whthomas/china-laws`](https://github.com/whthomas/china-laws). It does not
download the corpus and never copies statute text into results or this
repository.

The included fixture is a **development smoke**, not release acceptance:

- queries and expected `(relative path, article key)` targets only;
- four national laws at pinned upstream revision
  `5c7becc96df4c72597793ea5bbbdefda11626081`;
- 12 small, author-selected development queries (11 answerable, one
  unanswerable);
- expected file sizes and SHA-256 values are recorded in
  `tests/fixtures/china-laws-eval-v1/README.md`.

## Prepare the external corpus

The operator is responsible for obtaining a local checkout under terms
acceptable to them. Clone or copy it outside Git, check out the pinned
revision, and select the files listed in the fixture README. One safe layout is
to place the selected Markdown files under:

```text
china-laws-eval/
└── markdown/
    └── 法律/
        ├── 中华人民共和国个人信息保护法.md
        ├── 中华人民共和国劳动合同法.md
        ├── 中华人民共和国专利法.md
        └── 中华人民共和国民法典.md
```

The upstream MIT license covers scripts/documentation; its README separately
states that legal-text data is outside MIT and is for study/research. See
`docs/china-laws-corpus-import.md`.

## Run with the hash baseline

```powershell
python tools/run_real_corpus_eval.py `
  --cli target/debug/lawkb-cli.exe `
  --worker target/debug/lawkb-worker.exe `
  --corpus-root D:\LegalData\china-laws-eval `
  --system-name hybrid_hash `
  --results reports/eval/china-laws-development-smoke-hash.jsonl
```

The runner initializes a temporary workspace, runs `import-corpus --json`,
publishes one index generation, executes each filtered query, and delegates
metrics to `tools/eval.py`. It writes the results JSONL plus a
`*-report.json` and `*-summary.md` beside it unless explicit paths are passed.

## Run with the local BGE worker

Build the opt-in worker and install the verified local model pack/ORT runtime
outside Git as described in `docs/embedding-model.md`, then pass:

```powershell
$env:ORT_DYLIB_PATH = "D:\LegalModels\onnxruntime\onnxruntime.dll"
python tools/run_real_corpus_eval.py `
  --cli target/debug/lawkb-cli.exe `
  --worker target/debug/lawkb-worker.exe `
  --corpus-root D:\LegalData\china-laws-eval `
  --embedding-pack D:\LegalModels\bge-small-zh-v1.5 `
  --ort-dylib $env:ORT_DYLIB_PATH `
  --system-name hybrid_bge `
  --results reports/eval/china-laws-development-smoke-bge.jsonl
```

`--embedding-pack` is attached only to index rebuild and search commands.
Imports stay model-independent, and one generation is published for the whole
batch.

## Result and metric rules

The runner maps each hit's `version_id` back to its imported relative Markdown
path and parses the leading article key from the block title. It emits a
stable internal block ID such as:

```text
法律/中华人民共和国个人信息保护法.md::第四十七条
```

That allows the expected targets to avoid generated UUIDs and avoids storing
article text in results. Exact-match hits, hybrid hits, and hard-filtered
results follow the same mapping.

Queries use `--jurisdiction`, repeatable `--tag`/`--exclude-tag`, effective
authority filtering, and an explicit `as_of`. Query `exclude_tags` are also
passed to `tools/eval.py` as forbidden tags, so hard-filter regressions are
visible.

Latency is collected by the runner around each complete CLI subprocess. It
therefore includes process startup and, for BGE, cold model/runtime loading.
Do not compare it to an in-process desktop p50/p95 or call it steady-state
release performance.

## Current smoke evidence

The 2026-12-19 hash vs BGE comparison is recorded in
`reports/eval/china-laws-development-smoke-summary.md`. It passed the smoke
mechanics and showed improved answerable-query ranking for BGE, while the
unanswerable query still returned hits. Those results are development evidence,
not a release quality gate.
