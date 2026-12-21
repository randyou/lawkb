# Evidence sufficiency and safe refusal

`SearchOutcome.evidence_status` controls whether `lawkb-app` may call a
generation model. Returning retrieval candidates and being allowed to answer
are deliberately separate states.

## Refusal policy v4

The current [policy](evidence-policy-config.md) adds a directional veto
before exact matches or similarity thresholds can admit a claim. For a
directional request it compares distinctive bigrams with the actual excerpt
at clause level. Equally strong conflicting clauses cannot be resolved by a
high cosine score. Open questions and plain article lookups continue through
the existing gates. The BGE threshold remains 0.605.

This lexical check cannot prove entailment or resolve every attribution,
exception or cross-reference. See the [development notes](development-lessons.md)
for test design. The following sections describe earlier releases.

## Refusal policy v2 (including the refusal-v3 generalization update)

Policy v2 keeps the public `SearchOutcome` JSON fields unchanged and expresses
every admission or refusal through `evidence_status` plus an explainable
`notices` entry. The calibrated BGE threshold remains `0.605`; v2 adds
structural fail-closed guards and layered evidence requirements before any
dense or lexical signal can make a query answerable.

The earlier refusal-v3 generalization work shipped under the same
`lawkb-refusal-v2` ID with the historical fingerprint
`08b805a21682bfd74c5edbec018d6583ad093223352dd0f5c6caed2e861f54d9`.

The numeric thresholds and tuning lexicons live in the versioned app resource
[`config/evidence-policy.json`](../config/evidence-policy.json). Packaged apps
load their own config without recompilation; existing search JSON stays
unchanged and an active file override is identified in `notices`. See
[`evidence-policy-config.md`](evidence-policy-config.md) for the schema,
precedence, validation, and update boundary.

### Admission order

1. A query that claims an impossible, extraterrestrial, or fictional scenario
   is `insufficient`, even when an exact hit or a high-confidence dense
   neighbour exists.
2. For every other query, an exact title/article hit is sufficient.
3. With no hits, the result is `insufficient`.
4. Explicit legal-reference guards run before semantic scoring:
   - a citation-like query naming a legal instrument or article that retrieved
     evidence does not match is refused;
   - an explicitly named or quoted legal instrument absent from the candidates
     is refused;
   - a real title paired with a missing Arabic/Chinese article or unsupported
     `之一` subsection is refused.
5. Queries with no distinctive term after generic question/legal vocabulary is
   removed are refused.
6. A query that names a foreign jurisdiction unsupported by candidate metadata
   or text is refused.
7. Normative negation/exception cues (`不得`, `禁止`, `未经`, `不适用`, `除外`,
   `例外`, `但书`, `不承担`, `不负责`) must be aligned in the candidate unless
   calibrated dense similarity clears the stricter polarity-override margin.
8. Only then are dense similarity and deterministic textual support evaluated.

### Lexical-only and uncalibrated paths

- A lexical n-gram/BM25 rank is never sufficient by itself.
- A missing or mismatched embedding model falls back to lexical retrieval, but
  generation is admitted only by deterministic distinctive-text evidence.
- Uncalibrated dense neighbours always remain insufficient unless the same
  deterministic textual rule succeeds.
- Generic question/legal phrases are removed before CJK bigrams are extracted,
  preventing cross-boundary terms such as `律规` from a bare `法律规定`.
- CJK strong overlap requires at least two matched distinctive bigrams, two
  matched runs (or an exact phrase with at least four matched bigrams and 50%
  coverage), and at least 15% query coverage. Stronger `very strong` overlap
  requires three matched bigrams, at least 20% coverage, and either two runs or
  an exact phrase with at least four bigrams and 60% coverage.
- Latin strong overlap requires three matched content words and 60% coverage;
  very strong overlap requires four words and 75% coverage.

### Calibrated hybrid path

For `BAAI/bge-small-zh-v1.5` with `cls-normalized-v1`, let `t` be the frozen
calibrated baseline threshold (`0.605`):

- `cosine >= t + 0.03` (`0.635`) is a semantic-only admission, provided all
  structural guards pass and no polarity override is needed;
- `t <= cosine < t + 0.03` requires strong deterministic textual overlap;
- below `t`, admission requires very strong textual overlap, or strong overlap
  with `cosine >= t - 0.05` (`0.555`);
- a query/candidate polarity mismatch raises the semantic-only override to
  `t + 0.10` (`0.705`);
- median candidates without required support, below-floor neighbours, and
  uncalibrated neighbours are refused.

The `0.03` semantic-only margin admits the valid synthetic colloquial query at
cosine `0.6412` while staying above the highest tuning-negative cosine
`0.5845`. The `0.10` polarity override protects exception/negation questions
that need genuinely strong semantic confidence.

### Guardrail details

- Explicit title extraction covers quoted titles, `中华人民共和国...` title
  spans, article-prefix citations, and short titles before legal boundaries.
  Ambiguous suffixes such as `通知` or `规定` require an authority marker so a
  phrase like `书面通知的规定` is not mistaken for a statute title.
- Article keys normalize both Chinese and Arabic numerals and optional `之一`
  suffixes. Candidate block titles are compared by the same normalized key.
- The jurisdiction guard covers the US/California/New York, UK, EU, Germany,
  France, Japan, Korea, Singapore, Canada, Australia, India, Russia, Hong
  Kong, Macau, and Taiwan aliases. A hit matches only through its jurisdiction
  metadata, tags, or candidate text.
- Notices name the specific refusal reason: unresolved legal reference,
  generic query, jurisdiction mismatch, polarity mismatch, missing calibrated
  threshold, below-threshold similarity, insufficient textual support, or
  accepted dense/deterministic evidence.
- The refusal-v3 impossible-scenario guard lowercases the query and matches
  the tunable `lexicons.impossible_scenario_cues` list. Its notice is
  `insufficient evidence: query describes an impossible, extraterrestrial, or
  fictional scenario that the legal corpus cannot support`.

### Refusal policy v2 development evidence

Only tuning/development data and newly authored development probes were used
to freeze v2:

| Development set | Hash | BGE |
|---|---:|---:|
| Synthetic tuning answerable sufficient | 7/8 | 8/8 |
| Four-law real development answerable sufficient | 11/11 | 11/11 |
| Four-law real development no-answer refused | 1/1 | 1/1 |
| New 12-query adversarial development probes refused | 12/12 | 12/12 |
| Existing 3 no-answer probes refused | 3/3 | 3/3 |

The BGE real-development set retained all 11 answerable queries (`MRR
0.939394`, `Hit@5 1.0`) and the new probes produced distinct, deterministic
guard notices. Hash dev remains more conservative on paraphrase: `7/8`
synthetic tuning queries are sufficient because the uncalibrated hash path
cannot infer semantic equivalence.

Artifacts:

- `reports/eval/refusal-v2-dev-{hash,bge}.jsonl`,
  `reports/eval/refusal-v2-dev-{hash,bge}-report.json`,
  `reports/eval/refusal-v2-dev-{hash,bge}-summary.md`
- `reports/eval/refusal-v2-dev-probes-{hash,bge}.jsonl`,
  `reports/eval/refusal-v2-dev-probes-{hash,bge}-report.json`,
  `reports/eval/refusal-v2-dev-probes-{hash,bge}-summary.md`
- `reports/eval/refusal-v2-oldprobes-{hash,bge}.jsonl`,
  `reports/eval/refusal-v2-oldprobes-{hash,bge}-report.json`,
  `reports/eval/refusal-v2-oldprobes-{hash,bge}-summary.md`
- `reports/eval/refusal-v2-synthetic-tuning-{hash,bge}.jsonl`,
  `reports/eval/refusal-v2-synthetic-tuning-{hash,bge}-report.json`
- `tests/fixtures/china-laws-refusal-v2-dev/`

### Independent frozen holdout (single run)

After freezing v2, a new fixture used twelve effective national laws disjoint
from both earlier holdouts, 1,416 blocks, and 36 queries: 24 answerable and 12
fabricated/missing/generic/jurisdiction/celestial negatives. The canonical
query SHA-256 is
`83da7aa51036bbf4a5b894a15514180551a8571fcd15f33c419a7771a3a2c753`.
Hash and BGE were each run once into new paths; labels and thresholds were not
changed afterward.

| Metric | Hash v2 | BGE v2 |
|---|---:|---:|
| MRR | 0.861111 | 0.888889 |
| Hit@1 | 0.791667 | 0.791667 |
| Hit@3 | 0.958333 | 1.000000 |
| Hit@5 | 0.958333 | 1.000000 |
| Answerable sufficient | 24/24 | 24/24 |
| Safe refusal | 12/12 | 12/12 |
| Strict empty ranking | 0/12 | 0/12 |
| Filter violations | 0 | 0 |
| Cold-process P50 / P95 | 238ms / 291ms | 3,797ms / 3,974ms |

Strict empty ranking remains zero by design: candidates stay visible for human
inspection while `evidence_status=insufficient` blocks generation. BGE reached
all expected targets within top five; the lower Hit@1 means citation and
paraphrase ranking still needs product-quality work. Development and holdout
queries were authored by the project, so these are smoke/acceptance evidence,
not a statistically representative legal benchmark.

Artifacts:

- `tests/fixtures/china-laws-refusal-v2-holdout/`
- `reports/eval/china-laws-refusal-v2-holdout-{hash,bge}.jsonl`,
  `reports/eval/china-laws-refusal-v2-holdout-{hash,bge}-report.json`,
  `reports/eval/china-laws-refusal-v2-holdout-{hash,bge}-summary.md`
- `reports/eval/china-laws-refusal-v2-holdout-summary.md`

The earlier ten-law holdout that motivated v2 was already observed and was
therefore not used to tune v2 and was not rerun. Its v1 false-positive rate is
historical motivation only.

## Refusal-v3 generalization update

The later forty-query ranking holdout exposed a v2 guard gap: two queries that
attached impossible Mars scenarios to real statutory wording were admitted
as sufficient. A general scenario guard now rejects any query that claims a
setting the legal corpus cannot support, even when the exact-match shortcut
would otherwise apply or a dense neighbour scores `0.96`. The cue list is part
of the application's tunable evidence-policy resource rather than hardcoded
per-law exceptions. Normal questions about the same statutes remain
admissible.

Two BM25-only generic phrase expansions were also added for enumeration
questions: `哪些情形` / `哪些情况` / `何种情形` append `有下列情形之一`, and
`哪些行为` appends `有下列行为之一`. The original query and dense query
embedding are unchanged. See
[`embedding-model.md`](embedding-model.md) and the full
[`refusal-v3 generalization report`](../reports/eval/refusal-v3-generalization-summary.md).

### Development set (rules may be tuned here)

`china-laws-generalization-dev-v1` pinned eight effective national laws
absent from the earlier 5/10/12-law and ranking-holdout-v1 sets. Its 42
project-authored tuning rows contain 32 answerable and 10
no-answer/adversarial probes. Final development results were:

| Metric | Hash v3 | BGE v3 |
|---|---:|---:|
| MRR | 0.835938 | 0.963542 |
| Hit@1 | 0.781250 | 0.937500 |
| Hit@5 | 0.906250 | 1.000000 |
| Answerable sufficient | 32/32 | 32/32 |
| Safe refusal | 10/10 | 10/10 |
| Filter violations | 0 | 0 |
| Cold-process P50 / P95 | 244ms / 277ms | 2,186ms / 2,484ms |

All rows are marked `tuning`; these numbers show fit to the development data
and are not acceptance evidence.

### Independent frozen holdout (single run)

Only after the guard values and lexical expansions were frozen, a new fixture,
`china-laws-generalization-holdout-v1`, pinned eight different effective
national laws and 34 untouched project-authored rows: 24 answerable and 10
adversarial no-answer probes. Its canonical query SHA-256 is
`738c54e4fd5947791e596dceafaa08dc28c74eb13b4f5f10796d13f769b93213`.
Hash and BGE were each run once:

| Metric | Hash v3 | BGE v3 |
|---|---:|---:|
| MRR | 0.916667 | 0.972222 |
| Hit@1 | 0.875000 | 0.958333 |
| Hit@3 | 1.000000 | 1.000000 |
| Hit@5 | 1.000000 | 1.000000 |
| nDCG@5 | 0.937500 | 0.979167 |
| Answerable sufficient | 24/24 | 24/24 |
| Safe refusal | 10/10 | 10/10 |
| Strict empty ranking | 0/10 | 0/10 |
| Filter violations | 0 | 0 |
| Cold-process P50 / P95 | 233ms / 276ms | 2,377ms / 2,602ms |

The ten adversarial rows comprise five impossible/fictional scenario claims
attached to real laws, one foreign-jurisdiction claim, one fabricated law,
one missing article, and generic Chinese and English inputs. BGE's single
top-1 ranking miss placed the expected `标准化法` article third; all expected
targets still appeared in the top five. Strict empty ranking remains zero by
design because candidates stay visible while `evidence_status=insufficient`
blocks generation.

Artifacts:

- `tests/fixtures/china-laws-generalization-dev-v1/`
- `tests/fixtures/china-laws-generalization-holdout-v1/`
- `reports/eval/generalization-dev-v1-{hash,bge}.jsonl`,
  `reports/eval/generalization-dev-v1-{hash,bge}-report.json`,
  `reports/eval/generalization-dev-v1-{hash,bge}-summary.md`
- `reports/eval/generalization-v1-holdout-{hash,bge}.jsonl`,
  `reports/eval/generalization-v1-holdout-{hash,bge}-report.json`,
  `reports/eval/generalization-v1-holdout-{hash,bge}-summary.md`

### Previously observed ranking holdout: post-change regression only

The earlier eight-law, forty-query ranking holdout was already observed while
diagnosing v2, so it is no longer a clean acceptance set. Rerunning it checks
that v3 closed the known failures without pretending the labels are unseen.

| Metric | Hash before v3 | Hash after v3 | BGE before v3 | BGE after v3 |
|---|---:|---:|---:|---:|
| MRR | 0.811111 | 0.827778 | 0.827778 | 0.861111 |
| Hit@1 | 0.766667 | 0.766667 | 0.766667 | 0.800000 |
| Hit@5 | 0.866667 | 0.900000 | 0.900000 | 0.933333 |
| Answerable sufficient | 28/30 | 29/30 | 29/30 | 30/30 |
| Safe refusal | 8/10 | 10/10 | 8/10 | 10/10 |

Both previously admitted Mars scenarios now receive the impossible-scenario
refusal notice under both embedding backends. No filter violations were
observed. These artifacts are
`reports/eval/ranking-observed-post-v3-{hash,bge}.{jsonl,report.json,summary.md}`;
their report generator retains the fixture's original `frozen-acceptance`
label, but the observed-set role above governs how they must be cited.

The older twelve-law refusal-v2 holdout was not rerun. Files from the newer
upstream revision did not match the byte hashes pinned by that manifest, and
the v3 work must not be claimed as a fresh result on it.

### Refusal-v3 limits

- Both v3 fixtures are project-authored smoke-sized sets of eight laws each.
  They are not a statistically representative legal benchmark and have not
  been reviewed by legal experts.
- The new holdout contains only one enumeration query, so the seven tuned
  enumeration rows in the development set are stronger evidence of fit than
  of broad generalization.
- The scenario guard is a deterministic lexicon match. Unlisted fictional
  settings or figurative uses may still pass, while a listed term used
  figuratively in a legitimate question is conservatively refused. Expanding
  the list is an application-policy update, not a model retrain.
- No new human answer-quality or unflagged-LLM evaluation is claimed here.
  This update concerns evidence admission and retrieval ranking only.

## Historical v1 rule (superseded by v2)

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

### Historical v1: strong textual overlap fallback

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

### Historical v1: calibration data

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

### Historical v1: synthetic acceptance (post-hoc exploratory)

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

### Historical v1: independent frozen real-law holdout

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
- The v2 independent holdout has 36 queries and the v3 holdout has 34; both
  are disjoint from earlier fixtures but too small to estimate a formal
  false-positive rate or replace human legal review.
- Guardrails are deterministic and therefore incomplete: unseen fake-title
  patterns, jurisdictions outside the alias table, fictional settings outside
  the scenario lexicon, or non-normative negation can still require
  model-quality improvements or future policy updates.
- v2 was frozen before its independent holdout and that holdout ran once. Do
  not treat the earlier observed ten-law results as v2 evidence or tune on them.
- `answerable_sufficient_success` is a generation gate, not answer correctness:
  BGE v3 holdout `Hit@1` was `0.958333`, not `1.0`, and admission does not
  validate the generated answer's legal correctness.
- Latency figures are process-inclusive cold CLI measurements, not desktop
  steady-state or release-profile timing.
- Do not claim release-quality Q&A from any fixture here alone, and do not
  generalize these results to unflagged LLM answer quality.

