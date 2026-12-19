# Refusal policy v2 independent frozen holdout

Date: 2026-12-19

`china-laws-refusal-v2-holdout` was frozen after the v2 rule and thresholds
were fixed and before any retrieval. It contains 12 effective national laws
disjoint from the earlier five-law and ten-law fixtures, 1,416 imported blocks,
and 36 queries: 24 answerable and 12 no-answer/adversarial. The canonical
query-file SHA-256 is
`83da7aa51036bbf4a5b894a15514180551a8571fcd15f33c419a7771a3a2c753`.

Hash and BGE were each run once into new result paths. No labels, rules, or
thresholds were changed after observing rankings.

| Metric | Hash v2 | BGE v2 |
|---|---:|---:|
| MRR | 0.861111 | 0.888889 |
| Hit@1 | 0.791667 | 0.791667 |
| Hit@3 | 0.958333 | 1.000000 |
| Hit@5 | 0.958333 | 1.000000 |
| nDCG@5 | 0.885911 | 0.917655 |
| Answerable queries sufficient | 24/24 | 24/24 |
| Safe refusal on adversarial queries | 12/12 | 12/12 |
| Strict empty ranking | 0/12 | 0/12 |
| Filter violations in top 5 | 0 | 0 |
| Cold-process latency P50 | 238ms | 3,797ms |
| Cold-process latency P95 | 291ms | 3,974ms |

Both models kept candidates visible for inspection and blocked generation via
`evidence_status=insufficient`; this is why strict empty ranking is zero by
design and safe refusal is one. BGE ranked every expected target within top
five, while its top-one accuracy was 19/24. Hash missed one expected target
within top five. The evidence gate therefore does not substitute for continued
ranking and answer-quality work.

The 12 refusals exercised fabricated national law with article, quoted and
natural-language fabricated titles, missing articles in two real laws, a
missing `之一` subsection, generic Chinese and English questions, New York/UK/
Hong Kong jurisdiction traps, and an invented extraterrestrial permit forum.
Notices identified unresolved references, generic queries, jurisdiction
mismatch, and below-threshold dense similarity as applicable.

## Reproduction artifacts

- Fixture and checksums:
  `tests/fixtures/china-laws-refusal-v2-holdout/`
- Hash:
  `reports/eval/china-laws-refusal-v2-holdout-hash.jsonl`,
  `reports/eval/china-laws-refusal-v2-holdout-hash-report.json`,
  `reports/eval/china-laws-refusal-v2-holdout-hash-summary.md`
- BGE:
  `reports/eval/china-laws-refusal-v2-holdout-bge.jsonl`,
  `reports/eval/china-laws-refusal-v2-holdout-bge-report.json`,
  `reports/eval/china-laws-refusal-v2-holdout-bge-summary.md`
- Policy:
  `docs/evidence-calibration.md`

## Limits

- The query labels were authored for this project; they are not a random
  population sample or a substitute for legal-expert review.
- The fixture is smoke/acceptance sized. Twelve adversarial probes demonstrate
  the explicit guardrails but cannot bound false-positive rates for unseen
  attacks.
- The earlier observed ten-law holdout was not rerun and was not used to tune
  v2; its v1 result remains historical motivation only.
- Latencies are cold CLI subprocess measurements that include model startup
  and do not represent desktop steady-state or release-profile performance.
