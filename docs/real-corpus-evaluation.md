# Real-Corpus Development and Frozen Acceptance Evaluation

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

A separate fixture, `tests/fixtures/china-laws-acceptance-v1/`, is reserved for
explicit frozen holdout execution:

- five different national laws, all marked `有效` at the pinned revision;
- 16 queries: 12 answerable and four no-answer probes;
- query split `acceptance`, with no tuning rows mixed in;
- frozen query file SHA-256
  `169ac091b2620240da1efbf8fd5089a725bdbf1e34cfaabe6b25ac1c570a4acd`;
- expected file sizes/hashes and the freeze note are in `manifest.json`.

The labels for this holdout were frozen before any retrieval run. They must
not be changed after observing rankings or metrics.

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

## Run frozen acceptance

Prepare a corpus root containing only the five files declared by
`tests/fixtures/china-laws-acceptance-v1/manifest.json`, then run each system
with a distinct results path:

```powershell
python tools/run_real_corpus_eval.py `
  --cli target/debug/lawkb-cli.exe `
  --worker target/debug/lawkb-worker.exe `
  --corpus-root D:\LegalData\china-laws-acceptance `
  --queries tests/fixtures/china-laws-acceptance-v1/queries.jsonl `
  --system-name hybrid_hash `
  --results reports/eval/china-laws-acceptance-frozen-hash.jsonl `
  --run-frozen-acceptance `
  --generated-date 2026-12-19
```

For the BGE run, pass `--embedding-pack`, `--ort-dylib`, and the opt-in worker
as in the development example, with a second `--results` path. Acceptance
execution is fail-closed:

1. the runner locates the sibling `manifest.json`, verifies
   `query_file_sha256`, `query_count`, `query_split`, and revision;
2. every declared law file must match its exact size and SHA-256, and the
   imported path set must exactly match the manifest;
3. omitting `--run-frozen-acceptance` fails before any retrieval;
4. existing results/report/summary paths are never overwritten;
5. an exclusive `<results>.acceptance.lock` is created and retained as
   evidence, so the same result path cannot be run twice.

The lock files are local operational evidence and are ignored by Git;
committed result/report files carry the frozen query checksum and index/model
fingerprints instead.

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

## Current evidence

The 2026-12-19 hash vs BGE comparison is recorded in
`reports/eval/china-laws-development-smoke-summary.md`. It passed the smoke
mechanics and showed improved answerable-query ranking for BGE, while the
unanswerable query still returned hits. Those results are development evidence,
not a release quality gate.

The first frozen acceptance evaluation used five laws and 465 blocks. Its
combined report is `reports/eval/china-laws-acceptance-frozen-summary.md`:

- hash baseline: MRR `0.875000`, Hit@5 `0.916667`, answerable sufficient
  `12/12`, safe refusal `3/4`, filter violations `0`;
- BGE: MRR `0.958333`, Hit@5 `1.000000`, answerable sufficient `12/12`, safe
  refusal `3/4`, filter violations `0`;
- both systems incorrectly accepted the plausible-looking nonexistent
  `中华人民共和国星际航行税法第3条` probe as sufficient;
- cold CLI latency p95 was about `0.30s` for hash and `4.37s` for BGE.

That first run demonstrated a real BGE ranking benefit without filter
regressions, but it did not close the refusal gate because the BGE rule then
accepted the nonexistent-law probe.

After the deterministic strong-textual-overlap fallback was added and frozen,
the same query labels and file hashes were run once into new result paths:
`reports/eval/china-laws-acceptance-finalrule-summary.md`.

- hash baseline: unchanged ranking under the lexical rule, safe refusal still
  `3/4`;
- BGE: MRR `0.958333`, Hit@5 `1.000000`, answerable sufficient `12/12`, safe
  refusal `4/4`, filter violations `0`, cold P95 about `3.91s`;
- the final BGE rule rejects all four no-answer probes, including the
  nonexistent-law probe; candidates stay visible and strict empty ranking is
  still `0/4`.

This is stronger acceptance evidence for BGE, but five laws and sixteen
queries are still a smoke-sized holdout, not a release-quality statistical
benchmark.

### Large frozen holdout

A second independent fixture, `china-laws-large-holdout-v1`, froze ten
different effective national laws and 35 queries (25 answerable, 10
no-answer/adversarial) before any retrieval run. It imported 2293 blocks:

- hash: MRR `0.846667`, Hit@1 `0.760000`, Hit@5 `0.960000`, answerable
  sufficient `25/25`, safe refusal `2/10`, filter violations `0`;
- BGE: MRR `0.853333`, Hit@1 `0.720000`, Hit@5 `1.000000`, answerable
  sufficient `25/25`, safe refusal `5/10`, filter violations `0`;
- BGE improved Hit@5 and number normalization, but was not uniformly better at
  top-rank precision and still accepted five adversarial no-answer probes.

The combined report is
`reports/eval/china-laws-large-holdout-summary.md`. This larger holdout makes
the remaining refusal false-positive rate explicit: BGE safe refusal is
materially better than hash, but `5/10` is not release-ready.

### Refusal policy v2 independent holdout

The observed large holdout was treated as contaminated for tuning and was not
rerun. After freezing the v2 evidence policy, a new fixture,
`china-laws-refusal-v2-holdout`, pinned twelve effective national laws disjoint
from both earlier fixtures and 36 queries: 24 answerable and 12 adversarial
no-answer probes. It imported 1,416 blocks. Hash and BGE were each run once
after the canonical query checksum was frozen:

- hash: MRR `0.861111`, Hit@1 `0.791667`, Hit@5 `0.958333`, answerable
  sufficient `24/24`, safe refusal `12/12`, filter violations `0`;
- BGE: MRR `0.888889`, Hit@1 `0.791667`, Hit@3/5 `1.000000`, answerable
  sufficient `24/24`, safe refusal `12/12`, filter violations `0`;
- cold-process P95 was about `0.29s` for hash and `3.97s` for BGE.

The adversarial rows cover fabricated titles with/without explicit citation,
missing articles and `之一` subsections, generic Chinese/English questions,
foreign-jurisdiction traps, and an invented celestial permit forum. Notices
explain the guard or threshold that refused each row. See
[`china-laws-refusal-v2-holdout-summary.md`](../reports/eval/china-laws-refusal-v2-holdout-summary.md)
and [`evidence-calibration.md`](evidence-calibration.md). The fixture is still
smoke-sized and project-authored; Hit@1 shows that ranking and final answer
quality remain separate work.

### Ranking alias post-change regression and new holdout

After the BM25-only legal alias/phrase expansion was frozen, the previously
observed five-law set was rerun only as a post-change regression. BGE reached
MRR/Hit@1/Hit@5 `1.0/1.0/1.0`, answerable sufficient `12/12`, and safe refusal
`4/4`; Hash reached MRR/Hit@1/Hit@5 `0.916667/0.833333/1.0`, answerable
sufficient `12/12`, safe refusal `4/4`.

`china-laws-ranking-holdout-v1` then pinned a newer upstream revision and
eight effective laws absent from all earlier fixtures. Its 40 untouched
labels (30 answerable, 10 no-answer/adversarial) were run once: Hash MRR
`0.811111`, Hit@5 `0.866667`, answerable sufficient `28/30`, safe refusal
`8/10`; BGE MRR `0.827778`, Hit@5 `0.900000`, answerable sufficient `29/30`,
safe refusal `8/10`. Both missed or refused some new-law paraphrases and
both falsely admitted two impossible Mars scenarios. Those observations were
not used to alter the frozen ranking rule in place. They motivated a
separately frozen refusal-v3 update, after which this observed set was rerun
only as a post-change regression. See
[`ranking-regression-v1-summary.md`](../reports/eval/ranking-regression-v1-summary.md).

### Refusal-v3 generalization development and independent holdout

The v3 update added a tunable impossible/fictional scenario guard and
BM25-only enumeration phrase expansion. Development used
`china-laws-generalization-dev-v1`: eight additional effective laws, 42
tuning rows (32 answerable, 10 adversarial). Its final results were:

- hash: MRR `0.835938`, Hit@1 `0.781250`, Hit@5 `0.906250`, answerable
  sufficient `32/32`, safe refusal `10/10`, filter violations `0`;
- BGE: MRR `0.963542`, Hit@1 `0.937500`, Hit@5 `1.000000`, answerable
  sufficient `32/32`, safe refusal `10/10`, filter violations `0`;
- cold-process P95 was about `0.28s` for hash and `2.48s` for BGE.

After freezing those rules, `china-laws-generalization-holdout-v1` pinned
eight different effective laws and 34 untouched rows (24 answerable, 10
adversarial). Hash and BGE were each run once:

- hash: MRR `0.916667`, Hit@1 `0.875000`, Hit@5 `1.000000`, nDCG@5
  `0.937500`, answerable sufficient `24/24`, safe refusal `10/10`, filter
  violations `0`;
- BGE: MRR `0.972222`, Hit@1 `0.958333`, Hit@5 `1.000000`, nDCG@5 `0.979167`,
  answerable sufficient `24/24`, safe refusal `10/10`, filter violations `0`;
- cold-process P50/P95 was `233ms / 276ms` for hash and
  `2,377ms / 2,602ms` for BGE.

The ten adversarial rows cover five impossible/fictional scenarios attached
to real laws, foreign jurisdiction, a fabricated law, a missing article, and
generic Chinese/English questions. All were refused with explanatory notices.
The earlier forty-query ranking holdout was also rerun as a **post-change
regression**, not a clean holdout: both Mars false positives closed and safe
refusal reached `10/10` under both backends. The old twelve-law v2 refusal
set was not rerun because the newer upstream files did not match its pinned
hashes. See
[`refusal-v3-generalization-summary.md`](../reports/eval/refusal-v3-generalization-summary.md)
and [`evidence-calibration.md`](evidence-calibration.md). These fixtures are
project-authored and smoke-sized; they do not replace expert review or a
representative legal benchmark.
