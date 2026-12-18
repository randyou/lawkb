# `china-laws` Final-Rule Frozen Acceptance

Date: 2026-12-19  
Fixture: `tests/fixtures/china-laws-acceptance-v1`  
Upstream revision: `5c7becc96df4c72597793ea5bbbdefda11626081`  
Query file SHA-256: `169ac091b2620240da1efbf8fd5089a725bdbf1e34cfaabe6b25ac1c570a4acd`

## Provenance

The 16-query file (12 answerable, 4 no-answer), its expected article keys, and
the five law-file hashes were frozen before the initial acceptance run. The
first run exposed one nonexistent-law false positive for the calibrated BGE
rule. The strong-textual-overlap fallback was then developed using tuning and
negative-probe evidence, and this independent real holdout was run once under
that final frozen rule with new output paths. Labels and queries were unchanged.

The synthetic acceptance rerun is not treated as an untouched holdout because
the first synthetic acceptance result informed the later textual fallback.
Only this separately frozen real-law holdout is used as final-rule acceptance
evidence here.

## Results

5 effective national laws, 465 imported blocks, top-5 retrieval:

| Metric | Hash | BGE |
|---|---:|---:|
| MRR | 0.875000 | 0.958333 |
| Hit@1 | 0.833333 | 0.916667 |
| Hit@3 | 0.916667 | 1.000000 |
| Hit@5 | 0.916667 | 1.000000 |
| nDCG@5 | 0.885911 | 0.969244 |
| Answerable sufficient | 12/12 | 12/12 |
| Safe refusal | 3/4 | 4/4 |
| Strict empty-rank success | 0/4 | 0/4 |
| Filter violations | 0 | 0 |
| Cold process P95 | 250.130 ms | 3907.149 ms |

The final BGE rule rejects all four no-answer probes, including the nonexistent
`中华人民共和国星际航行税法第3条`. The hash baseline still accepts one
no-answer probe because its uncalibrated lexical rule treats that match as
sufficient.

## Limits

- Five laws and sixteen queries are an independent smoke-sized holdout, not a
  statistically representative benchmark of Chinese law.
- Candidates remain visible for empty queries; safe refusal means
  `evidence_status=insufficient` blocks generation. Strict empty rankings stay
  at zero.
- Latency includes one cold CLI process and BGE model load per query; it is not
  desktop steady-state P95.
- More adversarial negative probes and a larger pre-frozen legal benchmark are
  still required for release sign-off.

Artifacts:

- `reports/eval/china-laws-acceptance-finalrule-hash.*`
- `reports/eval/china-laws-acceptance-finalrule-bge.*`
- Previous pre-fallback run: `reports/eval/china-laws-acceptance-frozen-*`
