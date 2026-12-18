# Offline PDF text-layer smoke acceptance

Date: 2026-12-19  
Platform: Windows, Rust GNU host  
Branch: `feature/pdf-text-parser`

## Result

Passed for a bounded PDF text-layer extraction slice. PDF parsing runs inside
the managed worker; the original PDF bytes remain the content-addressed
authority object, while extracted text is normalized into legal blocks by the
existing parser.

This is not OCR or general layout-aware PDF support.

## Dependency choice

- `pdf-extract = 0.12.1` (MIT) with its pure-Rust PDF text/ToUnicode path;
- `flate2 = 1.1` (MIT OR Apache-2.0) for bounded preflight decompression;
- `euclid = 0.20.5` resolves to `0.20.14` (MIT / Apache-2.0).

No external PDF executable, browser, cloud service, or network fetch is used.
The worker limits input to 32 MiB, 50,000 PDF objects, 10,000 pages, a 32 MiB
per-stream decoded ceiling, a 128 MiB total decoded ceiling, and the existing
16-million-character extracted-text cap. Encrypted PDFs, unsupported filter
chains, malformed input, and image-only/no-text pages fail explicitly.

## Synthetic fixtures

Only self-authored fixtures under ignored `.tmp/` were used:

| Fixture | Bytes | SHA-256 |
|---|---:|---|
| `notice.pdf` | 653 | `06c18ae2f1e99e58ff16a08bf9f9a19e4a8f29916eac3d14001eaadbb071d6e0` |
| `chinese.pdf` | 1451 | `80b12b246ac6239ef738768d3af1949c5f6d1148f9f2853d2a3907d6aa9e18fa` |
| `corrupt.pdf` | 24 | `f3f8600b5dd2ab73de544365e4e2e1408b18b58846c48ef531fe342fdca628e1` |

## CLI smoke

Observed through the real CLI, managed worker, SQLite authority store, and
LanceDB index:

- `notice.pdf`: exit `0`, 2 blocks, returned object hash exactly equal to the
  PDF SHA-256, index published.
- `chinese.pdf`: exit `0`, 1 block, returned object hash exactly equal to the
  PDF SHA-256, index published.
- searching `notice` returned the notice article and body with sufficient
  evidence.
- `corrupt.pdf`: exit `1` with structured `invalid input` explaining the
  malformed cross-reference table; no authority import occurred.

## Automated checks

- worker: 17 library, 5 client, and 10 protocol tests passed;
- engine: 46 tests passed;
- app: 8 unit and 3 contract tests passed;
- CLI: 9 tests passed;
- affected-package clippy with `-D warnings`, formatting, dependency
  directions, and Python tool tests passed.

## Remaining limits

- Scanned/image-only PDFs require OCR, which is not implemented.
- Encrypted PDFs and filter chains other than uncompressed/FlateDecode are
  rejected.
- Layout-aware merged-cell tables, annotations, forms, embedded pictures, and
  equations are not modeled.
- Real Chinese legal-PDF coverage, release binary size, cross-platform native
  packaging, and performance P95 remain release validation work.
