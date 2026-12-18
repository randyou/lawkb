# Offline Document Parsing

## Supported Inputs

The managed `lawkb-worker` extracts these document types without network
access:

| Input | CLI extensions | Worker path |
|---|---|---|
| UTF-8 plain text | `.txt` | existing text parser |
| UTF-8 Markdown | `.md`, `.markdown` | existing text parser |
| Word OOXML document | `.docx` | `parse_file` → isolated ZIP/XML extraction → legal parser |
| HTML document | `.html`, `.htm` | `parse_file` → offline HTML-to-text extraction → legal parser |

The worker reports parser version `lawkb-document-extract-v1` for extracted
files. Legal headings such as `第一条` and `第一章` become the same stable unit
keys used by text imports. DOCX headings and table content are retained as
structured text; HTML entities are decoded and table cell text is preserved.

## CLI Examples

```powershell
lawkb --workspace .tmp/demo import .\notice.html `
  --kind regulation `
  --status effective `
  --effective-from 2020-01-01 `
  --effective-to 2099-12-31 `
  --index

lawkb --workspace .tmp/demo import .\agreement.docx `
  --kind personal `
  --status effective `
  --effective-from 2020-01-01 `
  --index
```

The `--inline-parser` diagnostic option remains limited to `.md` and `.txt`.
DOCX and HTML imports require the managed worker so malformed or adversarial
files do not run in the CLI or desktop process.

## Authority and Integrity Semantics

Extraction does not replace the source artifact. The worker computes SHA-256
from the original bytes, returns extracted blocks plus that digest, and the
application re-reads the file and verifies the digest before persistence. The
engine stores the original DOCX/HTML bytes in the content-addressed object
store; the extracted text is only block content. A file that changes during
extraction is rejected and must be retried.

The import format remains the source MIME type
(`application/vnd.openxmlformats-officedocument.wordprocessingml.document` or
`text/html`), so duplicate/conflict identity is based on the original source
representation rather than a lossy text rendering.

## Isolation and Resource Limits

- Parsing and extraction run in the versioned JSON Lines worker protocol frame
  `parse_file`; existing `parse_text` clients are unchanged.
- Maximum input file: 32 MiB; maximum extracted text: 16 million Unicode
  scalar values.
- DOCX archive checks before decompression: at most 4,096 entries, 16 MiB per
  entry, 64 MiB total uncompressed, compression ratio at most 100:1, and at
  most 16 MiB for `word/document.xml`.
- XML parsing uses `roxmltree` with its default DTD-disabled behavior and only
  reads the bounded `word/document.xml` entry. Files are never unpacked to
  disk, so archive path traversal has no extraction target.
- HTML is accepted as UTF-8 (optional BOM) and stripped of scripts/styles by
  the offline renderer. DOCX/HTML extraction never fetches URLs or images.
- Worker cancellation is checked before and after bounded extraction; a crash
  or timeout is reported as a structured failure without a partial authority
  import.

## Library Selection

`docling.rs` `2.114.0` (MIT) was spiked first because it is a capable native
Rust converter. Its pure declarative mode worked for DOCX and HTML, but with
default features disabled it still expanded the worker's normal dependency
tree from 33 to 298 lines, and the first clean workspace test compile exceeded
ten minutes. It is therefore not included in this minimal build.

The implemented slice uses permissively licensed, focused crates:

- `zip = 9.10.0` (MIT) for bounded OOXML archive reading;
- `roxmltree = 0.20` (MIT OR Apache-2.0) for DOCX XML traversal;
- `html2text = 0.17.4` (MIT) for offline HTML-to-text conversion.

On the 2026-12-19 Windows verification workspace, the resulting normal
dependency tree is 88 lines, and the debug worker executable grew from
`3,649,333` to `9,975,094` bytes. Release artifact and installer measurements
must still be recorded by the packaging task; these debug figures are not a
release size claim.

## Current Limits

- PDF text layers, layout analysis, scanned-PDF/image OCR, and embedded-picture
  OCR are not implemented. `docling.rs` can be reconsidered behind a dedicated
  resource/feature gate when those requirements are funded and tested.
- Legacy `.doc`, `.xls`, old Office/OpenDocument formats, encrypted archives,
  and macros are not accepted.
- DOCX extraction covers main-document paragraphs, heading style levels,
  tables, tabs, and line breaks. Tracked deletions, comments, headers/footers,
  footnotes, equations, and embedded attachments are not imported yet.
- HTML input must be UTF-8; legacy charset transcoding is not included.
- There is no manual correction overlay yet. Operators can inspect extracted
  blocks after import; a later UI slice should persist reviewed text changes
  without overwriting the immutable original.
