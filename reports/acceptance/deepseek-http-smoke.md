# DeepSeek OpenAI-compatible smoke acceptance

Date: 2026-12-19  
Platform: Windows, `lawkb-cli` development build  
Provider path: `lawkb-llm` OpenAI-compatible HTTP/SSE adapter

## Result

Passed for the consent-gated remote generation integration. A real
`deepseek-chat` request streamed a Chinese draft, cited only evidence from the
retrieved set, and kept the independently retrieved source list separate.

This smoke result proves transport, consent, evidence packaging, citation-ID
validation, and output plumbing. It does **not** prove legal correctness or
general model quality.

## Environment and privacy

The operator supplied `DEEPSEEK_BASE_URL` and `DEEPSEEK_API_KEY` in the Windows
user environment. The test child process read them without printing or writing
the key. No profile or credential was persisted by this smoke test, and only
the synthetic document described below was sent.

## Test workspace

An isolated workspace under `.tmp/deepseek-smoke-dated` imported a synthetic,
explicitly fictional Markdown document with:

```text
status=effective
effective_from=2020-01-01
source_id=deepseek-smoke
```

The document states three invented rules and is not legal authority. Hybrid
search for `单独同意` returned `mode=hybrid`, `evidence_status=sufficient`, and
the relevant exception among its top hits. The explicit effective date was
required because the default search filter is fail-closed for applicability.

## Positive request

The request ran with:

```powershell
lawkb-cli.exe --workspace .tmp/deepseek-smoke-dated ask `
  "什么情况下处理敏感演示数据不需要单独同意？" `
  --endpoint $env:DEEPSEEK_BASE_URL `
  --model deepseek-chat `
  --api-key-env LAWKB_API_KEY `
  --timeout-seconds 90 `
  --evidence-limit 2 `
  --consent-remote
```

The process exited with code 0. The streamed draft answered that the fictional
rule's exception applies when necessary to perform a statutory duty, cited
`[E1]`, and cited `[E2]` for the separate purpose/necessity explanation. It
also stated that the supplied evidence covered only one exception and advised
checking the complete text. The CLI then printed the independently retrieved
sources with their block IDs.

The API key did not appear in the command output or workspace artifacts.

## Consent negative check

Running the same command without `--consent-remote` exited with code 1 and
returned:

```text
remote generation requires explicit --consent-remote after reviewing endpoint/model
```

No remote request is made on that failure path.

## Remaining limits

- The smoke corpus was synthetic and tiny. Real legal-corpus evaluation,
  jurisdiction/tag filtering, answer correctness, and latency percentiles
  remain release validation work.
- A one-provider live smoke does not replace deterministic HTTP/SSE fixture
  tests or tests for cancellation, malformed streams, or provider outages.
- Remote providers remain optional and require explicit consent; offline
  retrieval and local search continue without any generation profile.
