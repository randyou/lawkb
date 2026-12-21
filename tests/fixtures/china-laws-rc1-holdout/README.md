# RC1 frozen retrieval evaluation

The project authored 45 probes across 15 statutes marked effective in the
pinned upstream snapshot. The statute files do not overlap earlier manifests.
Labels are provisional until independent review. Do not tune on this set.

The first import rejected one additional repealed file before retrieval.
It produced no ranking. Only the 15 manifest files were supplied on retry,
with the original query SHA-256 unchanged. The runner used the explicit
2026-12-21 date on every query. The summary date was corrected because the
original renderer showed the fallback date instead.

The [results](../../../reports/eval/rc1-holdout-bge-summary.md) were collected
using the Windows ZIP from community run 50739804917 and its bundled worker,
embedding pack, ORT and evidence policy. Use the same arguments as below
with a new output path for a **regression** run only:

```powershell
python tools/run_real_corpus_eval.py --cli "$pkg/bin/lawkb-cli.exe" `
  --worker "$pkg/bin/lawkb-worker.exe" --embedding-pack "$pkg/models/embedding" `
  --ort-dylib "$pkg/bin/onnxruntime.dll" --evidence-policy "$pkg/config/evidence-policy.json" `
  --corpus-root $corpus --queries tests/fixtures/china-laws-rc1-holdout/queries.jsonl `
  --run-frozen-acceptance --results .tmp/regression/rc1.jsonl
```
