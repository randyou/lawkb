# China laws ranking holdout v1

This frozen acceptance fixture was authored after the current lexical legal
alias expansion was fixed and before any retrieval run against this corpus.
It pins a newer upstream revision and selects eight effective national laws
that do not occur in the earlier five-law, ten-law, or twelve-law fixtures.

It contains 40 queries: 30 answerable labels across exact article, number
normalization, and colloquial wording, plus ten no-answer/adversarial probes
covering fabricated instruments, foreign jurisdiction, impossible scenarios,
missing articles, generic input, and English input.

No legal text is bundled. `manifest.json` pins each law file's size and
SHA-256 and the canonical query checksum. Labels and checksums must not be
changed after observing retrieval results.
