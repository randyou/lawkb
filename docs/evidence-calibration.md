# Evidence sufficiency and safe refusal

`SearchOutcome.evidence_status` controls whether `lawkb-app` may call a
generation model. Returning retrieval candidates and being allowed to answer
are deliberately separate states.

## Frozen rule

The default deterministic hashing embedder and any uncalibrated model remain
fail-closed for dense-only matches:

- an exact legal match is always sufficient;
- lexical-only retrieval is sufficient when a lexical match exists;
- an uncalibrated hybrid model's dense neighbours do not become answerable
  evidence without a lexical/exact match;
- for the verified `BAAI/bge-small-zh-v1.5` normalizer
  (`cls-normalized-v1`), hybrid evidence is sufficient only when the nearest
  dense neighbour (`dense_rank=1`) has cosine similarity at least `0.605`, or
  an exact match is present;
- if the dense arm falls back to BM25 (`retrieval_mode=lexical_only`), the
  lexical rule remains in force;
- missing similarity, a mismatched model, or a dense anchor below the
  threshold returns `evidence_status=insufficient` and blocks generation.

For calibrated hybrid models, a lexical n-gram hit alone is not sufficient.
This matters because short Chinese n-gram matches can occur on unrelated
provisions. The retrieval results remain visible for human inspection, while
the generation gate refuses to turn them into an answer.

The rule is bound to the verified BGE model ID and preprocessing value in
`lawkb-app/src/embedding.rs`. Other embedding packs do not inherit this
threshold. `SearchHit.dense_similarity` exposes the cosine similarity of
returned hybrid hits; the evidence notices also report the nearest-neighbour
similarity and threshold or the fail-closed reason.

## Calibration data

Only tuning/development data was used to choose `0.605`:

- 8 synthetic tuning queries with the BGE pack;
- the 12-row real `china-laws` development smoke set;
- 3 explicit unanswerable probe queries, plus the existing Mars no-answer
  development query.

There were 19 answerable tuning/development queries and 4 empty/no-answer
queries. The lowest visible dense anchor among answerable queries was `0.6117`
(`q-tune-jurisdiction`); the highest dense anchor among the no-answer queries
was `0.5845` (Mars land-registration query). The chosen `0.605` threshold
leaves margins of `+0.0067` on the observed answerable side and `-0.0205` on
the observed negative side.

Observed results with the frozen rule:

- synthetic tuning: 8/8 answerable queries marked sufficient;
- real-corpus development smoke: 11/11 answerable queries marked sufficient,
  1/1 Mars query refused;
- negative probes: 3/3 refused;
- combined tuning/development: 19/19 answerable sufficient, 4/4 empty queries
  refused.

The negative probes are stored separately in
`tests/fixtures/china-laws-eval-v1/no-answer-probes.jsonl`; they are not part
of the release acceptance set.

## One-shot synthetic acceptance archive

After the rule was frozen, the synthetic acceptance split was run once with
the BGE pack. It was not used to change the threshold.

- 8 queries: 6 answerable, 2 empty/unindexed;
- MRR `0.888889`, Hit@1 `0.833333`, Hit@3/5 `1.000000`, nDCG@5 `0.916667`;
- top-5 metadata-filter violations: `0`;
- answerable queries marked sufficient: 2/6 (`0.333333`);
- safe refusal on empty queries (`evidence_status=insufficient`): 2/2
  (`1.000000`);
- strict empty-ranked-result success: 0/2 (`0.000000`).

The low answerable sufficiency coverage is a real product limitation: the
gate refuses generation on four answerable synthetic acceptance questions
(`q-acc-exact-article-arabic`, `q-acc-colloquial-case`, `q-acc-historical`,
and `q-acc-jurisdiction-foreign`). This is conservative and prevents unsafe
generation, but it means the validation gate is not closed. The frozen
artifacts are:

- `reports/eval/synthetic-bge-tuning-calibration.jsonl`
- `reports/eval/synthetic-bge-tuning-calibration-report.json`
- `reports/eval/synthetic-bge-acceptance-frozen.jsonl`
- `reports/eval/synthetic-bge-acceptance-frozen-report.json`
- `reports/eval/china-laws-calibration-bge.jsonl`
- `reports/eval/no-answer-probes-bge.jsonl`

## Metric semantics

Evaluation reports retain both refusal dimensions:

- `strict_empty_rank_success` / legacy `empty_success`: the system returned an
  empty ranking for an `expect_empty` query;
- `refusal_success` / `empty_refusal_success`: the system returned candidates
  with `evidence_status=insufficient`, so generation is blocked.

`answerable_sufficient_success` measures how often answerable queries may
reach the generation model. Safe refusal and answer coverage must be read
together.

## Limits

- The threshold is calibrated only for the pinned BGE Chinese model pack and
  its preprocessing. A different model requires its own tuning set and gate.
- Four negative probes are too few to estimate a formal false-positive rate.
- The synthetic acceptance run exposed conservative answer-refusal coverage;
  do not claim release-quality Q&A from the ranking MRR alone.
- Real-corpus evaluation here remains a small development smoke, not a frozen
  representative legal benchmark or a desktop steady-state latency study.

