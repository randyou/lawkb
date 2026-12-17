# lawkb

Local-first legal knowledge base for personal use. The product is being built as a Rust workspace with an offline engine, CLI, optional pluggable generation models, and a GPUI Kit desktop client.

## Current State

Working on `main`:

- SQLite authority store with versioned identities, immutable object storage, deterministic IDs, import idempotency, and source-conflict preservation.
- LanceDB Embedded hybrid retrieval with BM25 (`ngram` tokenizer), vector retrieval, built-in RRF fusion, deterministic tie-breaking, and generation activation/retirement.
- Rust CLI for `init`, `import`, `index rebuild|status|verify`, hybrid `search --explain`, and `show`.
- Safe OpenAI-compatible HTTP/SSE adapter in `lawkb-llm`. It validates endpoints, refuses insecure remote HTTP, blocks redirects, redacts credentials, and has mock tests. It is not wired to `ask` yet.
- Isolated worker protocol and offline plain-text/Markdown parser in `lawkb-worker`. Import still uses the engine's simple text parser; worker integration is pending.
- Synthetic legal evaluation fixtures and a standard-library Python evaluator in `tests/fixtures` and `tools/eval.py`.

Important limits:

- `LocalHashEmbedding` is a deterministic offline character-n-gram baseline. It exercises the real hybrid pipeline but is not the final semantic embedding model.
- CLI import accepts UTF-8 `.md` and `.txt` only.
- There is no source sync, credential UI, persistent Q&A, PDF/OCR pipeline, or production model pack yet.
- GPUI desktop, notes/deletion hardening, and generation orchestration are being developed on feature branches.

## Quick Start

```powershell
cargo build -p lawkb-cli

lawkb --workspace .tmp/demo init
lawkb --workspace .tmp/demo import .tmp/smoke-labor.md `
  --kind regulation `
  --external-version-id labor-v1 `
  --status effective
lawkb --workspace .tmp/demo index rebuild
lawkb --workspace .tmp/demo search "劳动合同解除 经济补偿" --explain
lawkb --workspace .tmp/demo search "劳动合同解除 经济补偿" --json
```

The first LanceDB build is large. The repository sets `debug = 0` for dev/test profiles to avoid multi-gigabyte Windows debug executables.

## Verification

```powershell
cargo test -p lawkb-engine --lib
cargo test -p lawkb-llm
cargo test -p lawkb-worker
cargo clippy -p lawkb-engine --all-targets -- -D warnings
python -m unittest discover -s tools -p "test_*.py" -v
```

See:

- [Architecture](docs/architecture/minimal-hybrid-kb-design.md)
- [Development roadmap](tasks/plan.md)
- [Detailed task list](tasks/todo.md)
- [Evaluation fixtures](tests/fixtures/legal-kb-v1/README.md)

