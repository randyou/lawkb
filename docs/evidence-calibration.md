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
  (`cls-normalized-v1`), hybrid evidence is sufficient when an exact match is
  present, the nearest dense neighbour (`dense_rank=1`) has cosine similarity
  at least `0.605`, or a returned candidate has strong deterministic textual
  overlap with the query;
- if the dense arm falls back to BM25 (`retrieval_mode=lexical_only`), the
  lexical rule remains in force;
- missing similarity, a mismatched model, or a dense anchor below the
  threshold returns `evidence_status=insufficient` and blocks generation.

For calibrated hybrid models, a lexical n-gram hit alone is not sufficient.
This matters because short Chinese n-gram matches can occur on unrelated
provisions. The retrieval results remain visible for human inspection, while
the generation gate refuses to turn them into an answer.

## Strong textual overlap fallback

When the dense anchor is below `0.605`, a calibrated hybrid query can still be
admitted by **two independent textual signals** rather than a single keyword:

- candidate text is the concatenation of `document_title`, block `title`, and
  the stored `excerpt`;
- Chinese matching uses contiguous CJK bigrams, excludes function-character
  pairs and a fixed list of generic legal/question bigrams, and requires at
  least two matched bigrams, at least two **non-overlapping matched runs**, and
  coverage of at least 15% of the query's distinctive bigrams;
- Latin matching lowercases ASCII alphanumeric words, removes short/stop
  words, and requires at least three matched content words covering at least
  60% of query content words.

This rule admits paraphrases that preserve multiple independent concepts while
rejecting a single shared legal term such as "许可证" or "法律". It does not
grant answer permission to a candidate solely because LanceDB's n-gram FTS
listed it.

Exact title matching also strips only trailing parenthetical annotations when
comparing titles (for example, a year or revision qualifier). The stored title
is otherwise unchanged; if that base-title match selects multiple versions,
the existing ambiguity notice remains visible and authority/date filters
continue to apply.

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

## Synthetic acceptance (post-hoc exploratory)

The first synthetic acceptance run used the dense/exact rule and reported
answerable sufficient `2/6`. Inspecting that result motivated the
deterministic strong-textual-overlap fallback. The later 6/6 rerun below is
therefore a post-hoc exploratory regression check, not an untouched frozen
holdout and not the primary acceptance evidence.

- 8 queries: 6 answerable, 2 empty/unindexed;
- MRR `1.000000`, Hit@1 `1.000000`, Hit@3/5 `1.000000`, nDCG@5 `1.000000`;
- top-5 metadata-filter violations: `0`;
- answerable queries marked sufficient: 6/6 (`1.000000`);
- safe refusal on empty queries (`evidence_status=insufficient`): 2/2
  (`1.000000`);
- strict empty-ranked-result success: 0/2 (`0.000000`).

The acceptance set is small and synthetic. The strict empty-ranked-result
metric remains zero because candidates stay visible for human inspection;
safety is represented by `refusal_success=1.0` blocking generation.

## Independent frozen real-law holdout

After the final rule was frozen, `china-laws-acceptance-v1` was run once with
new output paths and retained labels. It contains five different effective
national laws, 16 queries (12 answerable, 4 no-answer), and a pre-run query
checksum. Results:

| Metric | Hash | BGE |
|---|---:|---:|
| MRR | 0.875000 | 0.958333 |
| Hit@5 | 0.916667 | 1.000000 |
| Answerable sufficient | 12/12 | 12/12 |
| Safe refusal | 3/4 | 4/4 |
| Filter violations | 0 | 0 |

The earlier rule accepted one nonexistent-law probe under BGE; the final
textual fallback rejected all four BGE no-answer probes. The hash baseline
still accepts one. See
[`china-laws-acceptance-finalrule-summary.md`](../reports/eval/china-laws-acceptance-finalrule-summary.md).
This independent holdout is small and must be expanded before release sign-off.

The exploratory synthetic artifacts are:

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
- Four negative probes and the 16-query real holdout are too small to estimate
  a formal false-positive rate.
- The strong-overlap rule is deterministic and conservative, but it is a
  heuristic; a representative frozen real-law evaluator and more adversarial
  negatives are still required for release.
- Do not claim release-quality Q&A from the synthetic acceptance MRR alone.
- The real holdout is small and smoke-sized, not a statistically representative
  legal benchmark or a desktop steady-state latency study.

