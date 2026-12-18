use serde::{Deserialize, Serialize};

use crate::protocol::ErrorCode;

pub const DEFAULT_PARSER_VERSION: &str = "lawkb-text-parser-v1";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ParsedBlock {
    pub ordinal: usize,
    pub title: String,
    pub text: String,
    pub unit_key: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ParsedDocument {
    pub parser_version: String,
    pub blocks: Vec<ParsedBlock>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParseError {
    pub code: ErrorCode,
    pub message: String,
}

/// Parses plain text or Markdown into deterministic structural blocks.
///
/// Legal headings such as `第一条`, `第二章`, and Markdown headings start a
/// new block. Documents without explicit headings fall back to blank-line
/// paragraphs. `cancelled` is checked while scanning so a worker can stop
/// without publishing a partial document.
pub fn parse_text<F>(
    text: &str,
    parser_version: Option<&str>,
    mut cancelled: F,
) -> Result<ParsedDocument, ParseError>
where
    F: FnMut() -> bool,
{
    if text.trim().is_empty() {
        return Err(ParseError {
            code: ErrorCode::EmptyInput,
            message: "text must contain at least one non-whitespace character".into(),
        });
    }

    let version = parser_version
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(DEFAULT_PARSER_VERSION)
        .to_owned();
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut warnings = Vec::new();
    let mut blocks = Vec::new();
    let mut current = String::new();
    let mut current_key: Option<String> = None;
    let mut saw_explicit_heading = false;

    for line in normalized.lines() {
        if cancelled() {
            return Err(ParseError {
                code: ErrorCode::Internal,
                message: "cancelled".into(),
            });
        }
        let trimmed = line.trim_end();
        if let Some((unit_key, title)) = detect_heading(trimmed) {
            saw_explicit_heading = true;
            flush_block(&mut blocks, &mut current, current_key.take());
            current_key = Some(unit_key);
            current.push_str(&title);
        } else {
            if !current.is_empty() {
                current.push('\n');
            }
            current.push_str(trimmed);
        }
    }
    flush_block(&mut blocks, &mut current, current_key.take());

    if !saw_explicit_heading {
        blocks.clear();
        for paragraph in normalized.split("\n\n") {
            if cancelled() {
                return Err(ParseError {
                    code: ErrorCode::Internal,
                    message: "cancelled".into(),
                });
            }
            if !paragraph.trim().is_empty() {
                let body = paragraph.trim().to_owned();
                let title: String = body
                    .lines()
                    .next()
                    .unwrap_or(&body)
                    .chars()
                    .take(64)
                    .collect();
                blocks.push(ParsedBlock {
                    ordinal: blocks.len(),
                    title,
                    text: body,
                    unit_key: None,
                });
            }
        }
        if blocks.len() > 1 {
            warnings.push("no legal or Markdown heading found; used blank-line paragraphs".into());
        }
    }

    if blocks.is_empty() {
        return Err(ParseError {
            code: ErrorCode::EmptyInput,
            message: "no non-empty blocks were parsed".into(),
        });
    }
    Ok(ParsedDocument {
        parser_version: version,
        blocks,
        warnings,
    })
}

pub fn detect_heading(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((level, title)) = markdown_heading(trimmed) {
        let normalized: String = title
            .chars()
            .map(|value| if value.is_whitespace() { '-' } else { value })
            .collect();
        return Some((format!("markdown:{level}:{normalized}"), trimmed.to_owned()));
    }
    legal_heading(trimmed).map(|key| (key, trimmed.to_owned()))
}

fn markdown_heading(line: &str) -> Option<(usize, &str)> {
    let level = line
        .chars()
        .take_while(|character| *character == '#')
        .count();
    if level == 0 || level > 6 {
        return None;
    }
    let rest = line.get(level..)?.strip_prefix(' ')?;
    let title = rest.trim();
    (!title.is_empty()).then_some((level, title))
}

pub(crate) fn legal_heading(line: &str) -> Option<String> {
    if !line.starts_with('第') {
        return None;
    }
    let (marker_start, marker_len) = line
        .char_indices()
        .take(24)
        .find(|(_, character)| matches!(character, '编' | '章' | '节' | '条'))
        .map(|(index, character)| (index, character.len_utf8()))?;
    let key = &line[..marker_start + marker_len];
    let numeral = &line['第'.len_utf8()..marker_start];
    (!numeral.is_empty()
        && numeral.chars().all(|character| {
            character.is_ascii_digit() || "一二三四五六七八九十百千万零〇两".contains(character)
        }))
    .then(|| key.to_owned())
}

fn flush_block(blocks: &mut Vec<ParsedBlock>, current: &mut String, unit_key: Option<String>) {
    let body = current.trim();
    if body.is_empty() {
        current.clear();
        return;
    }
    let first_line = body.lines().next().unwrap_or(body);
    let title: String = if first_line.starts_with('#') {
        first_line
            .trim_start_matches('#')
            .trim()
            .chars()
            .take(64)
            .collect()
    } else {
        first_line.chars().take(64).collect()
    };
    blocks.push(ParsedBlock {
        ordinal: blocks.len(),
        title,
        text: body.to_owned(),
        unit_key,
    });
    current.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_articles_without_blank_lines() {
        let text = "第一条 总则\n内容一\n第二条 其他\n内容二";
        let parsed = parse_text(text, None, || false).unwrap();
        assert_eq!(parsed.blocks.len(), 2);
        assert_eq!(parsed.blocks[0].unit_key.as_deref(), Some("第一条"));
        assert_eq!(parsed.blocks[1].unit_key.as_deref(), Some("第二条"));
        assert!(parsed.blocks[0].text.contains("内容一"));
    }

    #[test]
    fn recognizes_markdown_and_legal_hierarchy() {
        assert_eq!(
            detect_heading("## 第一章 总则"),
            Some(("markdown:2:第一章-总则".into(), "## 第一章 总则".into()))
        );
        assert_eq!(
            detect_heading("第十二条 合同解除"),
            Some(("第十二条".into(), "第十二条 合同解除".into()))
        );
    }

    #[test]
    fn falls_back_to_blank_line_paragraphs() {
        let parsed = parse_text("alpha\nline\n\nbeta\n\ngamma", None, || false).unwrap();
        assert_eq!(parsed.blocks.len(), 3);
        assert!(parsed.blocks.iter().all(|block| block.unit_key.is_none()));
    }

    #[test]
    fn empty_input_is_structured_error() {
        assert_eq!(
            parse_text(" \n\t", None, || false).unwrap_err().code,
            ErrorCode::EmptyInput
        );
    }
}
