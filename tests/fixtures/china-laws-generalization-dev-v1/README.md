# China laws refusal and ranking development set v1

This development-only fixture supports the refusal-v3 work. It pins eight
effective national laws from upstream revision
`2b6c33a75773795d9f6201bb90894bdbce1d872e` that do not occur in the earlier
five-law, ten-law, twelve-law, or ranking-holdout-v1 law sets.

The 42 project-authored labels contain 32 answerable queries and ten
no-answer/adversarial probes. They cover exact citations, colloquial wording,
enumeration questions, negation, foreign jurisdiction, missing articles,
generic input, and fictional or extraterrestrial scenarios attached to real
law names. All rows are marked `tuning` and may be used to design general
policy rules; this fixture is not release acceptance evidence.

No legal text is bundled. The operator supplies the pinned upstream Markdown
files locally. `manifest.json` records their sizes and SHA-256 hashes.
