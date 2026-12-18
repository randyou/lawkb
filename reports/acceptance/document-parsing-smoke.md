# Offline DOCX/HTML parsing smoke acceptance

Date: 2026-12-19
Platform: Windows, Rust GNU host
Branch: `feature/offline-document-parser`

## Result

Passed for a minimal offline DOCX/HTML ingestion slice. Files are read and
extracted in the managed worker, original bytes remain the authority object,
and the CLI can import and index both formats.

This is not PDF/OCR completion and does not replace realistic legal-document
evaluation.

## Implementation baseline

- Worker protocol adds versioned `parse_file` and `file_success` frames while
  preserving `parse_text`.
- DOCX uses `zip 9.10.0` + `roxmltree 0.20`; HTML uses `html2text 0.17.4`.
- `lawkb-app` invokes the worker, re-reads the source, checks the worker's
  SHA-256, and passes original bytes plus extracted blocks to the engine.
- The engine stores the original bytes in the content-addressed object store.
- Worker parser version: `lawkb-document-extract-v1`.

`docling.rs 2.114.0` was evaluated first and rejected for this minimal build:
with default features disabled its pure format stack expanded the worker
dependency tree from 33 to 298 normal dependency lines and made the first
clean test build exceed ten minutes. The chosen slice has 88 dependency-tree
lines. Its Windows debug worker executable measured `9,975,094` bytes versus
`3,649,333` bytes before the change; release/installer measurements remain
separate packaging work.

## Bounded-resource controls

- input file maximum: 32 MiB;
- extracted text maximum: 16 million Unicode scalar values;
- DOCX maximum: 4,096 archive entries, 16 MiB per entry, 64 MiB total
  uncompressed, compression ratio at most 100:1, and 16 MiB for
  `word/document.xml`;
- archive paths are normalized only for matching and reject absolute paths,
  drive/colon paths, `.` and `..` components;
- XML DTDs remain disabled by `roxmltree` defaults;
- HTML must be UTF-8 and is rendered offline; scripts/styles and remote images
  are not fetched;
- test coverage includes corrupt archive, oversized input, high-compression
  bomb, unsafe archive path, unsupported extension, and cancellation.

## CLI end-to-end smoke

Synthetic fixtures were created under ignored `.tmp/` and were not committed.
The HTML fixture SHA-256 was
`6bc087d10a9be7a604a4bed18f900dd4ab229ae0b0ad504286be5e087bf0f1d0`.
The generated DOCX fixture SHA-256 was
`6bc50a6cd360271c7aca2ba15c903a19f53b8c4b4f63d09a1f878d39b67918ce`.

Observed:

- HTML `import --index`: exit 0, 3 blocks, generation published, returned
  `object_hash` exactly equal to the HTML SHA-256.
- DOCX `import --index`: exit 0, 3 blocks, generation published, returned
  `object_hash` exactly equal to the DOCX SHA-256.
- Search `预告通知 三十日`: `mode=hybrid`, `evidence_status=sufficient`, with
  the DOCX `第一条 书面通知` block ranked first.
- Re-importing the same DOCX with `--index`: `duplicate=true`,
  `reused_existing=true`.
- `.html --inline-parser`: exit 1 with an explicit message that the inline
  parser supports only `.md`/`.txt`.
- Corrupt DOCX and unsafe archive path are rejected as structured invalid
  input without changing authority state.

## Automated verification

- `cargo test -p lawkb-worker`: 10 library, 4 client, and 8 protocol tests
  passed.
- `cargo test -p lawkb-engine -p lawkb-app -p lawkb-cli`: 40 engine, 7 app
  unit, 3 app contract, and 7 CLI tests passed.
- `cargo clippy -p lawkb-worker -p lawkb-engine -p lawkb-app -p lawkb-cli --all-targets -- -D warnings`:
  passed.
- `cargo fmt --all -- --check`: passed.
- dependency-direction checker and 9 Python tool tests: passed.

## Remaining work

- PDF text layers, layout, tables, and OCR remain unimplemented.
- No desktop file-picker wiring yet; the worker/app/CLI contract is ready for
  it.
- No manual correction overlay; extracted blocks are immutable revision input.
- Headers/footers, footnotes, comments, tracked deletions, equations, and
  embedded attachments are not imported.
- Release binary/package size, three-platform native packaging, and realistic
  Chinese legal-document evaluation remain outstanding.
