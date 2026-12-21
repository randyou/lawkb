# Configurable evidence policy

Evidence-gate tuning is an **application resource**, not a user preference.
The canonical defaults live in
[`config/evidence-policy.json`](../config/evidence-policy.json) and are both:

- compiled into a standalone/development binary as its fallback; and
- copied into every portable package as `config/evidence-policy.json`, with
  its own SHA-256 and size in `release-manifest.json`.

Model profiles and embedding-pack choices remain user configuration. The
evidence policy follows the app package so an update can replace tuned values
as one verified, auditable release resource.

## Runtime lookup

CLI and desktop share the same `KbApp` loader. In order of precedence, it uses:

1. an explicit `--evidence-policy FILE` CLI argument or
   `KbApp::open_configured(..., Some(FILE))`;
2. `LAWKB_EVIDENCE_POLICY` for development and evaluation runs;
3. `evidence-policy.json` beside the running executable; or
4. `<package-root>/config/evidence-policy.json`.

If none exists, the binary uses the copy compiled from the same repository
file. Explicit paths and environment paths that are missing, unreadable, or
invalid fail closed; they do not fall back. Portable packages are verified
with the configuration file required, so a normal packaged release uses step
4. No user-profile settings path is consulted.

Editing a valid packaged app resource and restarting the CLI/desktop changes
the gate without rebuilding binaries. It is not a live file watcher; an
already-running desktop keeps its parsed policy. Long-lived integrations can
call `KbApp::configure_evidence_policy(None)` to reload using the same
precedence. Replacing the portable package replaces its config as well.

When an external file is active, search `notices` includes:

```text
evidence policy override: <id> sha256:<canonical-fingerprint> source=<path>
```

`KbApp::configured_evidence_policy_id`,
`configured_evidence_policy_fingerprint`, and `evidence_policy_origin` expose
the same state to integrations. The fingerprint is the SHA-256 of compact
serialized parsed values, so JSON whitespace does not change it but any
effective id, threshold, margin, or lexicon value does.

The shipped policy is `lawkb-refusal-v4`. Its canonical fingerprint is
`ee58f238d9d17c0cd7d58ac0e96854eac5d4ad1bd14c61e877fc913477afd56c`.
The direction check runs before exact and dense admission. It can veto
generation but cannot turn insufficient evidence into sufficient evidence.

## What can be tuned

The JSON schema version is `1`. Unknown fields are rejected.

- `dense.model_thresholds`: calibrated cosine thresholds keyed by embedding
  model id. The default pins
  `BAAI/bge-small-zh-v1.5` to `0.605`. `semantic_only_margin`,
  `polarity_override_margin`, and `textual_floor_margin` tune the layered
  evidence decisions around that base.
- `cjk_overlap` and `latin_overlap`: minimum matched units, runs, and
  percentage coverage for strong and very-strong deterministic text support.
- `title_parsing`: title length bounds, legal-title suffix/authority markers,
  context-stripping markers, and invalid generic-title phrases.
- `lexicons`: CJK function characters, generic legal bigrams, Latin stop
  words, human-language cues, polarity/exception cues, legal-title
  boundaries/suffixes, foreign jurisdiction code/alias groups, and
  `impossible_scenario_cues` for queries that claim an impossible,
  extraterrestrial, or fictional setting. The default cue list contains ten
  lowercased Chinese terms such as `火星`, `星际`, `月球`, and `永动机`; an
  older policy JSON that omits this field inherits the same compiled default
  list before validation.
- `lexicons.claim_direction` groups expressions for permissions, prohibitions,
  duties, exemptions, open questions, universal claims and exceptions.
  An older file omitting the entire section inherits the compiled vocabulary.
  Partial sections, ambiguous duplicates and entries shorter than two
  characters fail validation. An old policy ID alone cannot reproduce the old
  engine. Record the binary version and effective fingerprint together.

Core fail-closed flow stays in code: exact/fabricated title checks, unresolved
article references, generic-query rejection, impossible-scenario rejection,
jurisdiction mismatch, polarity mismatch, calibrated-only dense admission, and
the final evidence decision cannot be switched off through this file. The
scenario guard runs before the exact-match shortcut and before dense
admission, so no ranking signal can override it. The loader also rejects
wrong schema versions, non-finite or out-of-range thresholds, contradictory
strong/very-strong values, duplicate terms/codes, malformed identifiers,
scenario cues shorter than two characters or not lowercased, and oversized
lists/strings.

An override threshold applies only when the embedding adapter reports the
model as calibrated. In particular, the deterministic hash embedding cannot
become semantically calibrated by editing JSON. Policy changes affect the
evidence gate, not the LanceDB generation fingerprint or index content.

## Try a tuning without rebuilding

For a one-off CLI evaluation, keep the candidate file outside the repository
and pass it explicitly:

```powershell
lawkb --workspace .\data `
  --evidence-policy .\tuning\evidence-policy-candidate.json `
  search "需要测试的问题" --authority effective --json
```

`tools/run_cli_eval.py` and `tools/run_real_corpus_eval.py` forward the same
`--evidence-policy FILE` option into their CLI runs, so candidate evaluations
can be reproduced explicitly rather than depending on which file happens to
sit beside a developer binary. The CLI notice (including policy id and
fingerprint) is retained in each real-corpus result row.

For a packaged app, edit `config/evidence-policy.json` and restart. For a
development binary, either use the flags above or put `evidence-policy.json`
beside the running executable; copying the file is sufficient because policy
values are parsed at runtime. Set a distinct `id` for experimental policies so
notices cannot be confused with the frozen `lawkb-refusal-v2` baseline.

Tuning does not waive acceptance discipline. The independent frozen holdout
must remain untouched while iterating; tune only on development data, freeze
the values, then run a new independent holdout once. Keep a copy of the
accepted JSON; the app update channel is responsible for shipping that exact
file hash.

## Validation and packaging

The Rust policy tests cover schema/range/lexicon rejection, canonical
fingerprint stability, runtime file resolution, and proof that a validated
threshold or lexicon change alters a decision without recompilation. Python
and PowerShell packaging tests require `config/evidence-policy.json`,
declare its hash/size as an `evidence-policy` configuration component, and
reject tampered or missing resources. See
[`offline-packaging.md`](offline-packaging.md) for archive layout.
