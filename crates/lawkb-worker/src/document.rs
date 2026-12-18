use std::fs::File;
use std::io::{Cursor, Read};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use euclid::vec2;
use flate2::read::ZlibDecoder;
use pdf_extract::{Document, MediaBox, Object, OutputDev, OutputError, Transform};
use roxmltree::{Document as XmlDocument, Node as XmlNode};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::parser::{ParseError, ParsedDocument, legal_heading, parse_text};
use crate::protocol::ErrorCode;

pub const DOCUMENT_PARSER_VERSION: &str = "lawkb-document-extract-v2";
pub const MAX_INPUT_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_EXTRACTED_CHARACTERS: usize = 16 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 4_096;
const MAX_ZIP_ENTRY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ZIP_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ZIP_COMPRESSION_RATIO: u64 = 100;
const MAX_DOCUMENT_XML_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PDF_OBJECTS: usize = 50_000;
const MAX_PDF_PAGES: usize = 10_000;
const MAX_PDF_STREAM_BYTES: usize = 32 * 1024 * 1024;
const MAX_PDF_TOTAL_STREAM_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug)]
pub struct ParsedFile {
    pub document: ParsedDocument,
    pub source_sha256: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SupportedFormat {
    Docx,
    Html,
    Pdf,
}

/// Extracts a DOCX, HTML, or text-layer PDF inside the managed worker and passes the
/// resulting Markdown through the existing legal-structure parser.
///
/// The original source bytes are never replaced by extracted text. The worker
/// reports their SHA-256 so the application can verify the immutable object it
/// stores after extraction.
pub fn parse_file(
    path: &Path,
    mut cancelled: impl FnMut() -> bool,
) -> Result<ParsedFile, ParseError> {
    if cancelled() {
        return Err(cancelled_error());
    }
    if path.as_os_str().is_empty() {
        return Err(invalid("document path must not be empty"));
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| invalid(format!("cannot resolve document path: {error}")))?;
    let format = supported_format(&canonical)?;
    let metadata = std::fs::metadata(&canonical)
        .map_err(|error| invalid(format!("cannot inspect document: {error}")))?;
    if !metadata.is_file() {
        return Err(invalid("document path must point to a regular file"));
    }
    if metadata.len() > MAX_INPUT_BYTES {
        return Err(invalid(format!(
            "document is {} bytes; maximum supported input is {MAX_INPUT_BYTES} bytes",
            metadata.len()
        )));
    }

    let file = File::open(&canonical)
        .map_err(|error| invalid(format!("cannot open document: {error}")))?;
    let mut bytes = Vec::new();
    file.take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| invalid(format!("cannot read document: {error}")))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_INPUT_BYTES {
        return Err(invalid(format!(
            "document exceeds the {MAX_INPUT_BYTES}-byte input limit"
        )));
    }
    if bytes.is_empty() {
        return Err(invalid("document file is empty"));
    }
    let source_sha256 = hex::encode(Sha256::digest(&bytes));
    if cancelled() {
        return Err(cancelled_error());
    }

    let markdown = match format {
        SupportedFormat::Docx => extract_docx_markdown(&bytes)?,
        SupportedFormat::Html => extract_html_markdown(&bytes)?,
        SupportedFormat::Pdf => extract_pdf_markdown(&bytes, &mut cancelled)?,
    };
    if cancelled() {
        return Err(cancelled_error());
    }
    let markdown = normalize_legal_markdown_headings(&markdown);
    if markdown.chars().count() > MAX_EXTRACTED_CHARACTERS {
        return Err(invalid(format!(
            "extracted text exceeds the {MAX_EXTRACTED_CHARACTERS}-character limit"
        )));
    }
    let document = parse_text(&markdown, Some(DOCUMENT_PARSER_VERSION), &mut cancelled)?;
    Ok(ParsedFile {
        document,
        source_sha256,
    })
}

fn supported_format(path: &Path) -> Result<SupportedFormat, ParseError> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("docx") => Ok(SupportedFormat::Docx),
        Some("html" | "htm") => Ok(SupportedFormat::Html),
        Some("pdf") => Ok(SupportedFormat::Pdf),
        Some(other) => Err(invalid(format!(
            "unsupported document extension '.{other}'; expected .docx, .html, .htm, or .pdf"
        ))),
        None => Err(invalid(
            "document must have a .docx, .html, .htm, or .pdf extension",
        )),
    }
}

fn extract_docx_markdown(bytes: &[u8]) -> Result<String, ParseError> {
    if !bytes.starts_with(b"PK\x03\x04")
        && !bytes.starts_with(b"PK\x05\x06")
        && !bytes.starts_with(b"PK\x07\x08")
    {
        return Err(invalid(
            "document extraction failed: file is not a ZIP archive",
        ));
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| invalid(format!("document extraction failed: {error}")))?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(invalid(format!(
            "document extraction failed: archive has more than {MAX_ZIP_ENTRIES} entries"
        )));
    }
    let mut total_uncompressed = 0_u64;
    let mut document_index = None;
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|error| invalid(format!("document extraction failed: {error}")))?;
        let uncompressed = entry.size();
        let compressed = entry.compressed_size();
        if uncompressed > MAX_ZIP_ENTRY_BYTES {
            return Err(invalid(format!(
                "document extraction failed: archive entry exceeds {MAX_ZIP_ENTRY_BYTES} bytes"
            )));
        }
        total_uncompressed = total_uncompressed
            .checked_add(uncompressed)
            .ok_or_else(|| invalid("document extraction failed: archive size overflow"))?;
        if total_uncompressed > MAX_ZIP_TOTAL_BYTES {
            return Err(invalid(format!(
                "document extraction failed: archive expands beyond {MAX_ZIP_TOTAL_BYTES} bytes"
            )));
        }
        if uncompressed > 0
            && (compressed == 0
                || uncompressed > compressed.saturating_mul(MAX_ZIP_COMPRESSION_RATIO))
        {
            return Err(invalid(format!(
                "document extraction failed: archive compression ratio exceeds {MAX_ZIP_COMPRESSION_RATIO}:1"
            )));
        }
        let entry_name = entry
            .name()
            .map_err(|error| invalid(format!("document extraction failed: {error}")))?;
        let normalized_name = entry_name.replace('\\', "/");
        if normalized_name.starts_with('/')
            || normalized_name.contains(':')
            || normalized_name
                .split('/')
                .any(|component| matches!(component, "." | ".."))
        {
            return Err(invalid(
                "document extraction failed: archive contains an unsafe entry path",
            ));
        }
        if normalized_name == "word/document.xml" {
            document_index = Some(index);
        }
    }
    let document_index = document_index
        .ok_or_else(|| invalid("document extraction failed: word/document.xml is missing"))?;
    let mut entry = archive
        .by_index(document_index)
        .map_err(|error| invalid(format!("document extraction failed: {error}")))?;
    let mut xml = Vec::new();
    entry
        .by_ref()
        .take(MAX_DOCUMENT_XML_BYTES + 1)
        .read_to_end(&mut xml)
        .map_err(|error| invalid(format!("document extraction failed: {error}")))?;
    if u64::try_from(xml.len()).unwrap_or(u64::MAX) > MAX_DOCUMENT_XML_BYTES {
        return Err(invalid(format!(
            "document extraction failed: word/document.xml exceeds {MAX_DOCUMENT_XML_BYTES} bytes"
        )));
    }
    let xml = std::str::from_utf8(&xml)
        .map_err(|_| invalid("document extraction failed: word/document.xml is not valid UTF-8"))?;
    let xml = XmlDocument::parse(xml).map_err(|error| {
        invalid(format!(
            "document extraction failed: invalid DOCX XML: {error}"
        ))
    })?;
    let body = xml
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "body")
        .ok_or_else(|| invalid("document extraction failed: DOCX body is missing"))?;
    let mut blocks = Vec::new();
    collect_docx_blocks(body, &mut blocks);
    let markdown = blocks.join("\n\n");
    if markdown.trim().is_empty() {
        return Err(invalid("document extraction failed: DOCX contains no text"));
    }
    Ok(markdown)
}

fn collect_docx_blocks(node: XmlNode<'_, '_>, blocks: &mut Vec<String>) {
    for child in node.children().filter(XmlNode::is_element) {
        match child.tag_name().name() {
            "p" => {
                let text = docx_paragraph_text(child);
                if !text.trim().is_empty() {
                    let heading_level = docx_heading_level(child);
                    let paragraph = if let Some(level) = heading_level {
                        format!("{} {}", "#".repeat(level), text.trim())
                    } else {
                        text.trim().to_owned()
                    };
                    blocks.push(paragraph);
                }
            }
            "tbl" => {
                if let Some(table) = docx_table_markdown(child) {
                    blocks.push(table);
                }
            }
            "sectPr" | "tblPr" | "trPr" | "tcPr" | "pPr" => {}
            _ => collect_docx_blocks(child, blocks),
        }
    }
}

fn docx_heading_level(paragraph: XmlNode<'_, '_>) -> Option<usize> {
    let properties = paragraph
        .children()
        .find(|node| node.is_element() && node.tag_name().name() == "pPr")?;
    let style = properties
        .children()
        .find(|node| node.is_element() && node.tag_name().name() == "pStyle")?;
    let value = style
        .attributes()
        .find(|attribute| attribute.name() == "val")?
        .value();
    let digits = value
        .to_ascii_lowercase()
        .strip_prefix("heading")?
        .trim()
        .parse::<usize>()
        .ok()?;
    (1..=6).contains(&digits).then_some(digits)
}

fn docx_paragraph_text(node: XmlNode<'_, '_>) -> String {
    let mut output = String::new();
    collect_docx_inline(node, &mut output);
    output
}

fn collect_docx_inline(node: XmlNode<'_, '_>, output: &mut String) {
    for child in node.children().filter(XmlNode::is_element) {
        match child.tag_name().name() {
            "t" => {
                for text in child.descendants().filter(XmlNode::is_text) {
                    if let Some(value) = text.text() {
                        output.push_str(value);
                    }
                }
            }
            "tab" => output.push('\t'),
            "br" | "cr" => output.push('\n'),
            "noBreakHyphen" => output.push('-'),
            "softHyphen" | "pPr" | "rPr" | "delText" | "instrText" | "fldChar" => {}
            _ => collect_docx_inline(child, output),
        }
    }
}

fn docx_table_markdown(table: XmlNode<'_, '_>) -> Option<String> {
    let rows = table
        .children()
        .filter(|node| node.is_element() && node.tag_name().name() == "tr")
        .map(|row| {
            row.children()
                .filter(|node| node.is_element() && node.tag_name().name() == "tc")
                .map(|cell| {
                    let paragraphs = cell
                        .descendants()
                        .filter(|node| {
                            node.is_element()
                                && node.tag_name().name() == "p"
                                && node
                                    .ancestors()
                                    .take_while(|ancestor| *ancestor != cell)
                                    .all(|ancestor| ancestor.tag_name().name() != "tbl")
                        })
                        .map(docx_paragraph_text)
                        .map(|text| text.trim().to_owned())
                        .filter(|text| !text.is_empty())
                        .collect::<Vec<_>>();
                    escape_table_cell(&paragraphs.join(" "))
                })
                .collect::<Vec<_>>()
        })
        .filter(|row| !row.is_empty())
        .collect::<Vec<_>>();
    markdown_table(rows)
}

fn extract_html_markdown(bytes: &[u8]) -> Result<String, ParseError> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    std::str::from_utf8(bytes)
        .map_err(|_| invalid("document extraction failed: HTML must be UTF-8"))?;
    let text = html2text::config::plain_no_decorate()
        .no_table_borders()
        .allow_width_overflow()
        .string_from_read(Cursor::new(bytes), 200)
        .map_err(|error| invalid(format!("document extraction failed: {error}")))?;
    if text.trim().is_empty() {
        return Err(invalid("document extraction failed: HTML contains no text"));
    }
    Ok(text)
}

fn extract_pdf_markdown(
    bytes: &[u8],
    cancelled: &mut impl FnMut() -> bool,
) -> Result<String, ParseError> {
    if !bytes.starts_with(b"%PDF-") {
        return Err(invalid(
            "document extraction failed: file does not start with a PDF header",
        ));
    }
    if cancelled() {
        return Err(cancelled_error());
    }
    preflight_raw_pdf_flate_streams(bytes)?;

    let document = match catch_unwind(|| Document::load_mem(bytes)) {
        Ok(Ok(document)) => document,
        Ok(Err(error)) => {
            return Err(invalid(format!(
                "document extraction failed: invalid PDF: {error}"
            )));
        }
        Err(_) => {
            return Err(invalid(
                "document extraction failed: PDF parser rejected malformed input",
            ));
        }
    };
    if document.is_encrypted() {
        return Err(invalid(
            "document extraction failed: encrypted PDFs are not supported",
        ));
    }
    if document.objects.len() > MAX_PDF_OBJECTS {
        return Err(invalid(format!(
            "document extraction failed: PDF has more than {MAX_PDF_OBJECTS} objects"
        )));
    }
    let page_count = document.get_pages().len();
    if page_count == 0 {
        return Err(invalid("document extraction failed: PDF has no pages"));
    }
    if page_count > MAX_PDF_PAGES {
        return Err(invalid(format!(
            "document extraction failed: PDF has {page_count} pages; maximum supported is {MAX_PDF_PAGES}"
        )));
    }
    preflight_pdf_streams(&document)?;
    if cancelled() {
        return Err(cancelled_error());
    }

    let mut output = LimitedPdfOutput::new(MAX_EXTRACTED_CHARACTERS, cancelled);
    let extraction = catch_unwind(AssertUnwindSafe(|| {
        pdf_extract::output_doc(&document, &mut output)
    }));
    if let Some(failure) = output.failure {
        return Err(match failure {
            PdfOutputFailure::Cancelled => cancelled_error(),
            PdfOutputFailure::CharacterLimit => invalid(format!(
                "document extraction failed: PDF text exceeds {MAX_EXTRACTED_CHARACTERS} characters"
            )),
            PdfOutputFailure::PageLimit => invalid(format!(
                "document extraction failed: PDF exceeds {MAX_PDF_PAGES} pages"
            )),
        });
    }
    match extraction {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            return Err(invalid(format!(
                "document extraction failed: PDF text extraction failed: {error}"
            )));
        }
        Err(_) => {
            return Err(invalid(
                "document extraction failed: malformed or unsupported PDF",
            ));
        }
    }
    if output.text.trim().is_empty() {
        return Err(invalid(
            "document extraction failed: PDF contains no extractable text layer; OCR is not implemented",
        ));
    }
    Ok(output.text)
}

fn preflight_raw_pdf_flate_streams(bytes: &[u8]) -> Result<(), ParseError> {
    let mut offset = 0_usize;
    let mut stream_count = 0_usize;
    let mut total_decoded = 0_usize;
    let max_stream_count = MAX_PDF_OBJECTS.saturating_mul(4);

    while let Some(relative) = find_bytes(&bytes[offset..], b"stream") {
        let position = offset + relative;
        let preceded_by_delimiter = position == 0
            || bytes[position - 1].is_ascii_whitespace()
            || bytes[position - 1] == b'>';
        let followed_by_whitespace = bytes
            .get(position + b"stream".len())
            .is_some_and(u8::is_ascii_whitespace);
        offset = position + b"stream".len();
        if !preceded_by_delimiter || !followed_by_whitespace {
            continue;
        }

        stream_count = stream_count.saturating_add(1);
        if stream_count > max_stream_count {
            return Err(invalid(format!(
                "document extraction failed: PDF contains more than {max_stream_count} stream markers"
            )));
        }
        let dictionary_start = position.saturating_sub(4 * 1024);
        let dictionary = &bytes[dictionary_start..position];
        if contains_bytes(dictionary, b"/Image") {
            continue;
        }
        let is_flate = contains_bytes(dictionary, b"/FlateDecode")
            || contains_bytes(dictionary, b"/Fl\r")
            || contains_bytes(dictionary, b"/Fl\n");
        if !is_flate {
            continue;
        }

        let mut data_start = position + b"stream".len();
        if bytes.get(data_start..data_start + 2) == Some(b"\r\n") {
            data_start += 2;
        } else if bytes
            .get(data_start)
            .is_some_and(|byte| matches!(byte, b'\r' | b'\n'))
        {
            data_start += 1;
        } else {
            return Err(invalid(
                "document extraction failed: malformed PDF stream delimiter",
            ));
        }
        let remaining = &bytes[data_start..];
        let end_relative = find_bytes(remaining, b"endstream").ok_or_else(|| {
            invalid("document extraction failed: PDF stream has no endstream marker")
        })?;
        let mut compressed = &remaining[..end_relative];
        while compressed
            .last()
            .is_some_and(|byte| matches!(byte, b'\r' | b'\n'))
        {
            compressed = &compressed[..compressed.len() - 1];
        }
        let decoded = inflate_pdf_stream(compressed)?;
        total_decoded = total_decoded.checked_add(decoded).ok_or_else(|| {
            invalid("document extraction failed: PDF decompressed stream size overflow")
        })?;
        if total_decoded > MAX_PDF_TOTAL_STREAM_BYTES {
            return Err(invalid(format!(
                "document extraction failed: PDF decompressed streams exceed {MAX_PDF_TOTAL_STREAM_BYTES} bytes"
            )));
        }
        offset = data_start + end_relative + b"endstream".len();
    }
    Ok(())
}

fn preflight_pdf_streams(document: &Document) -> Result<(), ParseError> {
    let mut total_decoded = 0_usize;
    for (object_id, object) in &document.objects {
        let Object::Stream(stream) = object else {
            continue;
        };
        if stream
            .dict
            .get(b"Subtype")
            .and_then(Object::as_name)
            .is_ok_and(|subtype| subtype == b"Image")
        {
            continue;
        }
        let filters = if stream.dict.get(b"Filter").is_ok() {
            stream.filters().map_err(|error| {
                invalid(format!(
                    "document extraction failed: invalid PDF stream filter in object {} {}: {error}",
                    object_id.0, object_id.1
                ))
            })?
        } else {
            Vec::new()
        };
        let decoded_size = if filters.is_empty() {
            stream.content.len()
        } else if filters.as_slice() == [b"FlateDecode".as_slice()] {
            inflate_pdf_stream(&stream.content)?
        } else {
            return Err(invalid(format!(
                "document extraction failed: PDF stream {} uses unsupported filter chain; only uncompressed and FlateDecode streams are supported",
                object_id.0
            )));
        };
        if decoded_size > MAX_PDF_STREAM_BYTES {
            return Err(invalid(format!(
                "document extraction failed: PDF stream {decoded_size} bytes exceeds {MAX_PDF_STREAM_BYTES} bytes"
            )));
        }
        total_decoded = total_decoded.checked_add(decoded_size).ok_or_else(|| {
            invalid("document extraction failed: PDF decompressed stream size overflow")
        })?;
        if total_decoded > MAX_PDF_TOTAL_STREAM_BYTES {
            return Err(invalid(format!(
                "document extraction failed: PDF decompressed streams exceed {MAX_PDF_TOTAL_STREAM_BYTES} bytes"
            )));
        }
    }
    Ok(())
}

fn inflate_pdf_stream(compressed: &[u8]) -> Result<usize, ParseError> {
    let mut decoder = ZlibDecoder::new(compressed).take(MAX_PDF_STREAM_BYTES as u64 + 1);
    let mut stream_bytes = Vec::new();
    decoder.read_to_end(&mut stream_bytes).map_err(|error| {
        invalid(format!(
            "document extraction failed: PDF Flate stream is invalid: {error}"
        ))
    })?;
    if stream_bytes.len() > MAX_PDF_STREAM_BYTES {
        return Err(invalid(format!(
            "document extraction failed: PDF stream exceeds decompression limit of {MAX_PDF_STREAM_BYTES} bytes"
        )));
    }
    Ok(stream_bytes.len())
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    find_bytes(haystack, needle).is_some()
}

#[derive(Clone, Copy, Debug)]
enum PdfOutputFailure {
    Cancelled,
    CharacterLimit,
    PageLimit,
}

struct LimitedPdfOutput<'a, F> {
    text: String,
    character_count: usize,
    max_characters: usize,
    cancelled: &'a mut F,
    failure: Option<PdfOutputFailure>,
    last_end: f64,
    last_y: f64,
    first_char: bool,
    flip_ctm: Transform,
}

impl<'a, F: FnMut() -> bool> LimitedPdfOutput<'a, F> {
    fn new(max_characters: usize, cancelled: &'a mut F) -> Self {
        Self {
            text: String::new(),
            character_count: 0,
            max_characters,
            cancelled,
            failure: None,
            last_end: 100_000.0,
            last_y: 0.0,
            first_char: false,
            flip_ctm: Transform::identity(),
        }
    }

    fn fail(&mut self, failure: PdfOutputFailure) -> Result<(), OutputError> {
        self.failure = Some(failure);
        Err(OutputError::IoError(std::io::Error::other(
            "bounded PDF extraction stopped",
        )))
    }

    fn append(&mut self, value: &str) -> Result<(), OutputError> {
        if (self.cancelled)() {
            return self.fail(PdfOutputFailure::Cancelled);
        }
        let added = value.chars().count();
        if self.character_count.saturating_add(added) > self.max_characters {
            return self.fail(PdfOutputFailure::CharacterLimit);
        }
        self.character_count += added;
        self.text.push_str(value);
        Ok(())
    }
}

impl<F: FnMut() -> bool> OutputDev for LimitedPdfOutput<'_, F> {
    fn begin_page(
        &mut self,
        page_num: u32,
        media_box: &MediaBox,
        _art_box: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), OutputError> {
        if usize::try_from(page_num).unwrap_or(usize::MAX) > MAX_PDF_PAGES {
            return self.fail(PdfOutputFailure::PageLimit);
        }
        if (self.cancelled)() {
            return self.fail(PdfOutputFailure::Cancelled);
        }
        self.flip_ctm =
            Transform::row_major(1.0, 0.0, 0.0, -1.0, 0.0, media_box.ury - media_box.lly);
        Ok(())
    }

    fn end_page(&mut self) -> Result<(), OutputError> {
        if (self.cancelled)() {
            return self.fail(PdfOutputFailure::Cancelled);
        }
        Ok(())
    }

    fn output_character(
        &mut self,
        trm: &Transform,
        width: f64,
        _spacing: f64,
        font_size: f64,
        character: &str,
    ) -> Result<(), OutputError> {
        let position = trm.post_transform(&self.flip_ctm);
        let transformed_font_size = trm.transform_vector(vec2(font_size, font_size));
        let transformed_font_size = (transformed_font_size.x * transformed_font_size.y).sqrt();
        let (x, y) = (position.m31, position.m32);
        if self.first_char {
            if (y - self.last_y).abs() > transformed_font_size * 1.5 {
                self.append("\n")?;
            }
            if x < self.last_end && (y - self.last_y).abs() > transformed_font_size * 0.5 {
                self.append("\n")?;
            }
            if x > self.last_end + transformed_font_size * 0.1 {
                self.append(" ")?;
            }
        }
        self.append(character)?;
        self.first_char = false;
        self.last_y = y;
        self.last_end = x + width * transformed_font_size;
        Ok(())
    }

    fn begin_word(&mut self) -> Result<(), OutputError> {
        self.first_char = true;
        Ok(())
    }

    fn end_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }

    fn end_line(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
}

fn markdown_table(mut rows: Vec<Vec<String>>) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return None;
    }
    for row in &mut rows {
        row.resize(columns, String::new());
    }
    let mut lines = Vec::with_capacity(rows.len() + 1);
    lines.push(markdown_row(&rows[0]));
    lines.push(markdown_row(&vec!["---".to_owned(); columns]));
    lines.extend(rows.iter().skip(1).map(|row| markdown_row(row)));
    Some(lines.join("\n"))
}

fn markdown_row(cells: &[String]) -> String {
    format!("| {} |", cells.join(" | "))
}

fn escape_table_cell(value: &str) -> String {
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .replace('|', "\\|")
}

fn normalize_legal_markdown_headings(markdown: &str) -> String {
    markdown
        .lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') {
                let content = trimmed.trim_start_matches('#').trim();
                if legal_heading(content).is_some() {
                    return content;
                }
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn cancelled_error() -> ParseError {
    ParseError {
        code: ErrorCode::Internal,
        message: "cancelled".into(),
    }
}

fn invalid(message: impl Into<String>) -> ParseError {
    ParseError {
        code: ErrorCode::InvalidRequest,
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::io::Write;

    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use super::*;

    fn build_pdf(objects: Vec<(usize, Vec<u8>)>) -> Vec<u8> {
        let max_id = objects.iter().map(|(id, _)| *id).max().unwrap_or(0);
        let mut offsets = vec![0_usize; max_id + 1];
        let mut pdf = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        for (id, body) in objects {
            offsets[id] = pdf.len();
            pdf.extend(format!("{id} 0 obj\n").as_bytes());
            pdf.extend(body);
            pdf.extend(b"\nendobj\n");
        }
        let xref_offset = pdf.len();
        pdf.extend(format!("xref\n0 {}\n", max_id + 1).as_bytes());
        pdf.extend(b"0000000000 65535 f \n");
        for offset in offsets.iter().skip(1) {
            pdf.extend(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
                max_id + 1
            )
            .as_bytes(),
        );
        pdf
    }

    fn stream_object(dictionary: &str, content: &[u8]) -> Vec<u8> {
        let mut object =
            format!("<< /Length {} {dictionary} >>\nstream\n", content.len()).into_bytes();
        object.extend(content);
        object.extend(b"\nendstream");
        object
    }

    fn write_simple_pdf(path: &Path, content: &[u8]) {
        let objects = vec![
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (
                2,
                b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            ),
            (
                3,
                b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_vec(),
            ),
            (
                4,
                b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
            ),
            (5, stream_object("", content)),
        ];
        fs::write(path, build_pdf(objects)).unwrap();
    }

    fn write_chinese_pdf(path: &Path) {
        let cmap = br"/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def
/CMapName /Adobe-Identity-UCS def
/CMapType 2 def
1 begincodespacerange
<0000> <FFFF>
endcodespacerange
2 beginbfchar
<6CD5> <6CD5>
<5F8B> <5F8B>
endbfchar
endcmap
CMapName currentdict /CMap defineresource pop
end
end
";
        let objects = vec![
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (
                2,
                b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            ),
            (
                3,
                b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 7 0 R >>".to_vec(),
            ),
            (
                4,
                b"<< /Type /Font /Subtype /Type0 /BaseFont /SimSun /Encoding /Identity-H /DescendantFonts [5 0 R] /ToUnicode 8 0 R >>".to_vec(),
            ),
            (
                5,
                b"<< /Type /Font /Subtype /CIDFontType2 /BaseFont /SimSun /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor 6 0 R /DW 1000 >>".to_vec(),
            ),
            (
                6,
                b"<< /Type /FontDescriptor /FontName /SimSun /Flags 4 /FontBBox [0 -120 1000 900] /ItalicAngle 0 /Ascent 880 /Descent -120 /CapHeight 700 /StemV 80 >>".to_vec(),
            ),
            (
                7,
                stream_object("", b"BT /F1 12 Tf 72 720 Td <6CD55F8B> Tj ET"),
            ),
            (8, stream_object("", cmap)),
        ];
        fs::write(path, build_pdf(objects)).unwrap();
    }

    fn write_docx(path: &Path, document_body: &str) {
        let file = File::create(path).unwrap();
        let mut archive = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let document_xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{document_body}<w:sectPr/></w:body></w:document>"#
        );
        let parts = [
            (
                "[Content_Types].xml",
                r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_owned(),
            ),
            (
                "_rels/.rels",
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_owned(),
            ),
            ("word/document.xml", document_xml),
        ];
        for (name, content) in parts {
            archive.start_file(name, options).unwrap();
            archive.write_all(content.as_bytes()).unwrap();
        }
        archive.finish().unwrap();
    }

    #[test]
    fn parses_html_entities_tables_and_legal_articles() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("sample.html");
        fs::write(
            &path,
            r"<!doctype html><html><body>
<h1>演示数据规则</h1>
<h2>第一条 告知义务</h2>
<p>处理敏感数据&amp;信息，应当说明目的。</p>
<table><tr><th>类别</th><th>要求</th></tr><tr><td>敏感数据</td><td>单独同意</td></tr></table>
<h2>第二条 例外</h2><p>为履行法定义务所必需时不需要单独同意。</p>
</body></html>",
        )
        .unwrap();

        let parsed = parse_file(&path, || false).unwrap();
        let joined = parsed
            .document
            .blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(parsed.document.parser_version, DOCUMENT_PARSER_VERSION);
        assert!(joined.contains("敏感数据&信息"), "joined={joined:?}");
        assert!(joined.contains("类别"), "joined={joined:?}");
        assert!(joined.contains("单独同意"), "joined={joined:?}");
        assert!(
            parsed
                .document
                .blocks
                .iter()
                .any(|block| block.unit_key.as_deref() == Some("第二条"))
        );
        assert_eq!(
            parsed.source_sha256,
            hex::encode(Sha256::digest(fs::read(&path).unwrap()))
        );
    }

    #[test]
    fn extracts_docx_paragraphs_and_table_text() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("sample.docx");
        let body = r#"
<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>概述</w:t></w:r></w:p>
<w:p><w:r><w:t>第一条 告知义务</w:t></w:r></w:p>
<w:p><w:r><w:t>处理敏感数据应当取得单独同意。</w:t></w:r></w:p>
<w:tbl>
  <w:tr><w:tc><w:p><w:r><w:t>数据类别</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>要求</w:t></w:r></w:p></w:tc></w:tr>
  <w:tr><w:tc><w:p><w:r><w:t>敏感数据</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>单独同意</w:t></w:r></w:p></w:tc></w:tr>
</w:tbl>
<w:p><w:r><w:t>第二条 例外</w:t></w:r></w:p>
<w:p><w:r><w:t>为履行法定义务所必需时不需要单独同意。</w:t></w:r></w:p>
"#;
        write_docx(&path, body);

        let parsed = parse_file(&path, || false).unwrap();
        let joined = parsed
            .document
            .blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("# 概述"), "joined={joined:?}");
        assert!(joined.contains("第一条"), "joined={joined:?}");
        assert!(joined.contains("数据类别"), "joined={joined:?}");
        assert!(joined.contains("单独同意"), "joined={joined:?}");
        assert!(
            parsed
                .document
                .blocks
                .iter()
                .any(|block| block.unit_key.as_deref() == Some("第二条"))
        );
    }

    #[test]
    fn extracts_pdf_text_layer_and_preserves_source_hash() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("sample.pdf");
        write_simple_pdf(
            &path,
            b"BT /F1 12 Tf 72 720 Td (First article \\(notice\\)) Tj 0 -20 Td (Second article) Tj ET",
        );

        let parsed = parse_file(&path, || false).unwrap();
        let joined = parsed
            .document
            .blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(parsed.document.parser_version, DOCUMENT_PARSER_VERSION);
        assert!(
            joined.contains("First article (notice)"),
            "joined={joined:?}"
        );
        assert!(joined.contains("Second article"), "joined={joined:?}");
        assert_eq!(
            parsed.source_sha256,
            hex::encode(Sha256::digest(fs::read(&path).unwrap()))
        );
    }

    #[test]
    fn extracts_pdf_to_unicode_chinese_text() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("chinese.pdf");
        write_chinese_pdf(&path);

        let parsed = parse_file(&path, || false).unwrap();
        let joined = parsed
            .document
            .blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("法律"), "joined={joined:?}");
    }

    #[test]
    fn rejects_bad_encrypted_empty_and_decompression_bomb_pdfs() {
        let directory = tempdir().unwrap();

        let corrupt = directory.path().join("corrupt.pdf");
        fs::write(&corrupt, b"%PDF-1.4\nnot a valid document").unwrap();
        let error = parse_file(&corrupt, || false).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        assert!(error.message.contains("PDF"));

        let empty = directory.path().join("empty.pdf");
        write_simple_pdf(&empty, b"q Q");
        let error = parse_file(&empty, || false).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        assert!(error.message.contains("no extractable text layer"));

        let encrypted = directory.path().join("encrypted.pdf");
        let objects = vec![
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
            (
                3,
                b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>".to_vec(),
            ),
            (
                4,
                b"<< /Filter /Standard /V 1 /R 2 /O <0000000000000000000000000000000000000000000000000000000000000000> /U <0000000000000000000000000000000000000000000000000000000000000000> /P -4 >>".to_vec(),
            ),
        ];
        let mut pdf = build_pdf(objects.clone());
        let search = b"/Root 1 0 R >>";
        let replacement = b"/Root 1 0 R /Encrypt 4 0 R >>";
        if let Some(position) = find_bytes(&pdf, search) {
            pdf.splice(
                position..position + search.len(),
                replacement.iter().copied(),
            );
        }
        fs::write(&encrypted, pdf).unwrap();
        let error = parse_file(&encrypted, || false).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        assert!(
            error.message.contains("encrypted PDFs are not supported"),
            "error={error:?}"
        );

        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut encoder, &vec![b'a'; MAX_PDF_STREAM_BYTES + 1]).unwrap();
        let compressed = encoder.finish().unwrap();
        let bomb = directory.path().join("bomb.pdf");
        let objects = vec![
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
            (
                3,
                b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>".to_vec(),
            ),
            (4, stream_object("/Filter /FlateDecode", &compressed)),
        ];
        fs::write(&bomb, build_pdf(objects)).unwrap();
        let error = parse_file(&bomb, || false).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        assert!(
            error.message.contains("decompression limit"),
            "error={error:?}"
        );
    }

    #[test]
    fn rejects_unsupported_pdf_filter_chain() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("filter.pdf");
        let objects = vec![
            (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
            (2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec()),
            (
                3,
                b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>".to_vec(),
            ),
            (4, stream_object("/Filter /LZWDecode", b"not actually lzw")),
        ];
        fs::write(&path, build_pdf(objects)).unwrap();
        let error = parse_file(&path, || false).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        assert!(
            error.message.contains("unsupported filter chain"),
            "error={error:?}"
        );
    }

    #[test]
    fn rejects_corrupt_oversized_unsupported_and_cancelled_inputs() {
        let directory = tempdir().unwrap();

        let corrupt = directory.path().join("corrupt.docx");
        fs::write(&corrupt, b"not a zip package").unwrap();
        let error = parse_file(&corrupt, || false).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        assert!(error.message.contains("file is not a ZIP archive"));

        let bomb = directory.path().join("bomb.docx");
        write_docx(&bomb, &"a".repeat(2 * 1024 * 1024));
        let error = parse_file(&bomb, || false).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        assert!(error.message.contains("compression ratio"));

        let unsafe_path = directory.path().join("unsafe.docx");
        let file = File::create(&unsafe_path).unwrap();
        let mut archive = ZipWriter::new(file);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for name in ["../escape", "word/document.xml"] {
            archive.start_file(name, options).unwrap();
            archive.write_all(b"<document/>").unwrap();
        }
        archive.finish().unwrap();
        let error = parse_file(&unsafe_path, || false).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        assert!(error.message.contains("unsafe entry path"));

        let oversized = directory.path().join("oversized.docx");
        File::create(&oversized)
            .unwrap()
            .set_len(MAX_INPUT_BYTES + 1)
            .unwrap();
        let error = parse_file(&oversized, || false).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        assert!(error.message.contains("maximum supported input"));

        let unsupported = directory.path().join("sample.rtf");
        fs::write(&unsupported, b"{\\rtf1}").unwrap();
        let error = parse_file(&unsupported, || false).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        assert!(
            error
                .message
                .contains("expected .docx, .html, .htm, or .pdf")
        );

        let cancelled = parse_file(&corrupt, || true).unwrap_err();
        assert_eq!(cancelled.code, ErrorCode::Internal);
        assert_eq!(cancelled.message, "cancelled");
    }
}
