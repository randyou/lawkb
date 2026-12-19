# `china-laws` large frozen holdout v1

This fixture freezes 35 queries (25 answerable and 10 no-answer) over ten
effective national laws from `whthomas/china-laws` commit
`5c7becc96df4c72597793ea5bbbdefda11626081`.

The repository contains only query labels and a provenance manifest with file
sizes/SHA-256 hashes. It does **not** bundle or redistribute the source statute
texts. Before running an evaluation, materialize the ten files listed in
`manifest.json` under a local `markdown/` tree. The upstream MIT license covers
scripts/documentation, not the legal-text data; see the upstream repository's
data-use notice.

`queries.jsonl` SHA-256 (canonical LF bytes):
`cb6d0fdce605fbb0985021296e11dc3ae1075682749c5f8624858fc673017f94`

Run once with the frozen acceptance lock, for example:

```powershell
python tools/run_real_corpus_eval.py `
  --cli .\target\debug\lawkb-cli.exe `
  --worker .\target\debug\lawkb-worker.exe `
  --corpus-root D:\LegalCorpora\china-laws-large-holdout `
  --queries tests\fixtures\china-laws-large-holdout-v1\queries.jsonl `
  --manifest tests\fixtures\china-laws-large-holdout-v1\manifest.json `
  --run-frozen-acceptance `
  --results reports\eval\china-laws-large-holdout-hash.jsonl `
  --report reports\eval\china-laws-large-holdout-hash-report.json `
  --summary reports\eval\china-laws-large-holdout-hash-summary.md
```

The query set and expected article labels must not be edited after observing
ranks. This is a smoke-sized independent holdout, not a statistical sample of
all Chinese law.
