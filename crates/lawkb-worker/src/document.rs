use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

use roxmltree::{Document as XmlDocument, Node as XmlNode};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::parser::{ParseError, ParsedDocument, legal_heading, parse_text};
use crate::protocol::ErrorCode;

pub const DOCUMENT_PARSER_VERSION: &str = "lawkb-document-extract-v1";
pub const MAX_INPUT_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_EXTRACTED_CHARACTERS: usize = 16 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 4_096;
const MAX_ZIP_ENTRY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ZIP_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ZIP_COMPRESSION_RATIO: u64 = 100;
const MAX_DOCUMENT_XML_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug)]
pub struct ParsedFile {
    pub document: ParsedDocument,
    pub source_sha256: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SupportedFormat {
    Docx,
    Html,
}

/// Extracts a DOCX or HTML file inside the managed worker and passes the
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
        Some(other) => Err(invalid(format!(
            "unsupported document extension '.{other}'; expected .docx, .html, or .htm"
        ))),
        None => Err(invalid(
            "document must have a .docx, .html, or .htm extension",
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

        let unsupported = directory.path().join("sample.pdf");
        fs::write(&unsupported, b"%PDF-1.7").unwrap();
        let error = parse_file(&unsupported, || false).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidRequest);
        assert!(error.message.contains("expected .docx, .html, or .htm"));

        let cancelled = parse_file(&corrupt, || true).unwrap_err();
        assert_eq!(cancelled.code, ErrorCode::Internal);
        assert_eq!(cancelled.message, "cancelled");
    }
}
