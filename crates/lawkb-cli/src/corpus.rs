use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Component, Path, PathBuf};

use lawkb_app::{AuthorityStatus, IndexDisposition, KbApp, KbError, NewDocument, SourceKind};
use serde::{Deserialize, Serialize};
use time::Date;
use time::format_description::well_known::Iso8601;

const CORPUS_PARSER_VERSION: &str = "lawkb-corpus-markdown-v1";

#[derive(Clone, Debug)]
pub(crate) struct CorpusImportOptions {
    pub workspace: PathBuf,
    pub root: PathBuf,
    pub source_id: String,
    pub dry_run: bool,
    pub index: bool,
    pub inline_parser: bool,
    pub embedding_pack: Option<PathBuf>,
    pub evidence_policy: Option<PathBuf>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct CorpusImportReport {
    pub schema_version: u32,
    pub source_id: String,
    pub scan_root: String,
    pub dry_run: bool,
    pub discovered: usize,
    pub parsed: usize,
    pub imported: usize,
    pub duplicates: usize,
    pub failed: usize,
    pub blocks_created: usize,
    pub index: Option<IndexDisposition>,
    pub files: Vec<CorpusFileReport>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct CorpusFileReport {
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(flatten)]
    outcome: CorpusFileOutcome,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum CorpusFileOutcome {
    Valid {
        source_kind: SourceKind,
        authority_status: AuthorityStatus,
        effective_from: Option<Date>,
        effective_to: Option<Date>,
    },
    Imported {
        work_id: String,
        version_id: String,
        blocks_created: usize,
    },
    Duplicate {
        work_id: String,
        version_id: String,
        blocks_created: usize,
    },
    Failed {
        message: String,
    },
}

struct ParsedCorpusDocument {
    title: String,
    document: NewDocument,
    warnings: Vec<String>,
}

/// Imports Markdown documents produced by the local `china-laws` corpus layout.
///
/// The command never downloads or vendors upstream legal texts. It reads the
/// user's local checkout, strips corpus frontmatter before parsing, and
/// preserves source identity/status/date metadata in the authority store.
pub(crate) async fn run_import_corpus(
    options: CorpusImportOptions,
) -> Result<CorpusImportReport, Box<dyn Error>> {
    if options.source_id.trim().is_empty() {
        return Err("corpus source id must not be empty".into());
    }
    if options.dry_run && options.index {
        return Err("--index cannot be combined with --dry-run".into());
    }

    let scan_root = resolve_scan_root(&options.root)?;
    let files = collect_markdown_files(&scan_root)?;
    if files.is_empty() {
        return Err(format!(
            "no .md or .markdown files found under {}",
            scan_root.display()
        )
        .into());
    }

    let mut report = CorpusImportReport {
        schema_version: 1,
        source_id: options.source_id.clone(),
        scan_root: scan_root.display().to_string(),
        dry_run: options.dry_run,
        discovered: files.len(),
        parsed: 0,
        imported: 0,
        duplicates: 0,
        failed: 0,
        blocks_created: 0,
        index: None,
        files: Vec::with_capacity(files.len()),
    };

    let mut app = if options.dry_run {
        None
    } else {
        Some(KbApp::open_configured(
            &options.workspace,
            options.embedding_pack.as_deref(),
            options.evidence_policy.as_deref(),
        )?)
    };

    for path in files {
        let relative = relative_display_path(&scan_root, &path);
        match parse_corpus_file(&path, &relative, &options.source_id) {
            Err(message) => {
                report.failed += 1;
                report.files.push(CorpusFileReport {
                    path: relative,
                    title: None,
                    outcome: CorpusFileOutcome::Failed { message },
                    warnings: Vec::new(),
                });
            }
            Ok(parsed) => {
                report.parsed += 1;
                if options.dry_run {
                    let outcome = valid_outcome(&parsed.document);
                    report.files.push(CorpusFileReport {
                        path: relative,
                        title: Some(parsed.title),
                        outcome,
                        warnings: parsed.warnings,
                    });
                    continue;
                }

                let app = app
                    .as_mut()
                    .ok_or("workspace was not opened for corpus import")?;
                let imported = if options.inline_parser {
                    app.import(&parsed.document)
                } else {
                    app.import_with_worker(&parsed.document)
                };
                match imported {
                    Ok(outcome) => {
                        let outcome_report = if outcome.duplicate {
                            report.duplicates += 1;
                            CorpusFileOutcome::Duplicate {
                                work_id: outcome.work_id.to_string(),
                                version_id: outcome.version_id.to_string(),
                                blocks_created: outcome.blocks_created,
                            }
                        } else {
                            report.imported += 1;
                            report.blocks_created += outcome.blocks_created;
                            CorpusFileOutcome::Imported {
                                work_id: outcome.work_id.to_string(),
                                version_id: outcome.version_id.to_string(),
                                blocks_created: outcome.blocks_created,
                            }
                        };
                        report.files.push(CorpusFileReport {
                            path: relative,
                            title: Some(parsed.title),
                            outcome: outcome_report,
                            warnings: parsed.warnings,
                        });
                    }
                    Err(KbError::InvalidInput(message)) => {
                        report.parsed -= 1;
                        report.failed += 1;
                        report.files.push(CorpusFileReport {
                            path: relative,
                            title: Some(parsed.title),
                            outcome: CorpusFileOutcome::Failed { message },
                            warnings: parsed.warnings,
                        });
                    }
                    // Storage, lock, worker availability, and corruption errors
                    // are batch-level failures; continuing would hide damage.
                    Err(error) => return Err(error.into()),
                }
            }
        }
    }

    if options.index && report.imported + report.duplicates > 0 {
        let app = app
            .as_mut()
            .ok_or("workspace was not opened for corpus indexing")?;
        report.index = Some(app.resume_index().await?);
    }
    Ok(report)
}

pub(crate) fn print_import_report(report: &CorpusImportReport) {
    println!(
        "corpus import: root={} source_id={} dry_run={}",
        report.scan_root, report.source_id, report.dry_run
    );
    println!(
        "discovered={} parsed={} imported={} duplicates={} failed={} blocks_created={}",
        report.discovered,
        report.parsed,
        report.imported,
        report.duplicates,
        report.failed,
        report.blocks_created
    );
    if let Some(index) = &report.index
        && let Ok(json) = serde_json::to_string(index)
    {
        println!("index: {json}");
    }
    for file in &report.files {
        if let CorpusFileOutcome::Failed { message } = &file.outcome {
            println!("FAILED {}: {message}", file.path);
        }
        for warning in &file.warnings {
            println!("WARNING {}: {warning}", file.path);
        }
    }
}

fn valid_outcome(document: &NewDocument) -> CorpusFileOutcome {
    CorpusFileOutcome::Valid {
        source_kind: document.source_kind,
        authority_status: document.authority_status,
        effective_from: document.effective_from,
        effective_to: document.effective_to,
    }
}

fn resolve_scan_root(input: &Path) -> Result<PathBuf, std::io::Error> {
    let metadata = fs::metadata(input)?;
    if !metadata.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("corpus root is not a directory: {}", input.display()),
        ));
    }
    let nested = input.join("markdown");
    if nested.is_dir() {
        Ok(nested)
    } else {
        Ok(input.to_path_buf())
    }
}

fn collect_markdown_files(root: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let mut pending = vec![root.to_path_buf()];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let path = entry.path();
            if file_type.is_dir() {
                pending.push(path);
            } else if file_type.is_file() && is_markdown(&path) {
                files.push(path);
            }
            // Symlinks are intentionally skipped: corpus sync is local and
            // must not walk outside the user-selected directory tree.
        }
    }
    files.sort_by_key(|path| relative_display_path(root, path));
    Ok(files)
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")
        })
}

fn relative_display_path(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let parts = relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>();
    parts.join("/")
}

fn parse_corpus_file(
    path: &Path,
    relative_path: &str,
    source_id: &str,
) -> Result<ParsedCorpusDocument, String> {
    let raw = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let (fields, body) = split_frontmatter(&raw)?;

    let external_id = required_field(&fields, "id")?;
    let title = required_field(&fields, "title")?;
    let document_type = fields.get("type").map_or("", String::as_str).trim();
    let source_kind = source_kind_for(document_type);

    let mut warnings = Vec::new();
    let (authority_status, status_warning) =
        authority_status_for(fields.get("status").map_or("", String::as_str));
    if let Some(warning) = status_warning {
        warnings.push(warning);
    }

    let effective_from = parse_corpus_date(
        "effective_date",
        fields.get("effective_date").map_or("", String::as_str),
    )?;
    if effective_from.is_none()
        && matches!(
            authority_status,
            AuthorityStatus::Effective | AuthorityStatus::NotYetEffective
        )
    {
        warnings.push(format!(
            "authority status {} has no effective_date; effective-only search will not return it until the metadata is corrected",
            authority_status.as_str()
        ));
    }
    let repealed_date = parse_corpus_date(
        "repealed_date",
        fields.get("repealed_date").map_or("", String::as_str),
    )?;
    let effective_to = match repealed_date {
        None => None,
        Some(repealed_on) => match repealed_on.previous_day() {
            None => {
                warnings.push("repealed_date has no representable preceding day".into());
                None
            }
            Some(last_effective_day)
                if effective_from.is_some_and(|from| last_effective_day < from) =>
            {
                warnings.push(format!(
                    "repealed_date {repealed_on} is not after effective_date; effective_to was not set"
                ));
                None
            }
            Some(last_effective_day) => Some(last_effective_day),
        },
    };
    if fields
        .get("repealed_by")
        .is_some_and(|value| !value.trim().is_empty())
    {
        warnings.push(
            "repealed_by is present in frontmatter but is not persisted by the current authority schema"
                .into(),
        );
    }

    let source_url = fields
        .get("url")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let (jurisdiction, tags) = corpus_metadata(relative_path, document_type);
    let document = NewDocument {
        source_kind,
        title: title.clone(),
        text: body,
        source_id: source_id.to_owned(),
        external_version_id: Some(external_id),
        source_url,
        format: "text/markdown".into(),
        parser_version: CORPUS_PARSER_VERSION.into(),
        authority_status,
        effective_from,
        effective_to,
        jurisdiction,
        tags,
    };
    Ok(ParsedCorpusDocument {
        title,
        document,
        warnings,
    })
}

fn corpus_metadata(relative_path: &str, document_type: &str) -> (Option<String>, Vec<String>) {
    let mut tags = vec!["cn".into()];
    let segments = relative_path.split('/').collect::<Vec<_>>();
    if segments.first().copied() == Some("地方性法规") {
        tags.push("local".into());
        if let Some(province) = segments
            .get(1)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
        {
            tags.push(format!("province:{province}"));
        }
    } else {
        tags.push("national".into());
    }
    if !document_type.trim().is_empty() {
        tags.push(format!("type:{document_type}"));
    }
    (Some("cn".into()), tags)
}

fn required_field(fields: &BTreeMap<String, String>, key: &str) -> Result<String, String> {
    fields
        .get(key)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("frontmatter field {key:?} is required and must not be empty"))
}

fn split_frontmatter(content: &str) -> Result<(BTreeMap<String, String>, String), String> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = normalized.split('\n');
    if lines.next().map(str::trim_end) != Some("---") {
        return Err("missing YAML frontmatter opening delimiter '---' on the first line".into());
    }

    let mut fields = BTreeMap::new();
    let mut body_lines = Vec::new();
    let mut closed = false;
    for line in lines {
        if closed {
            body_lines.push(line);
            continue;
        }
        let trimmed_end = line.trim_end();
        if trimmed_end == "---" || trimmed_end == "..." {
            closed = true;
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with([' ', '\t']) {
            return Err("nested or multiline YAML frontmatter is not supported".into());
        }
        let (key, raw_value) = line
            .split_once(':')
            .ok_or_else(|| format!("frontmatter line is not a key: value pair: {line:?}"))?;
        let key = key.trim();
        if key.is_empty()
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        {
            return Err(format!("invalid frontmatter key: {key:?}"));
        }
        let value = parse_yaml_scalar(raw_value)
            .map_err(|message| format!("invalid frontmatter value for {key:?}: {message}"))?;
        if fields.insert(key.to_owned(), value).is_some() {
            return Err(format!("duplicate frontmatter key: {key:?}"));
        }
    }
    if !closed {
        return Err("unterminated YAML frontmatter; expected a closing '---' line".into());
    }

    let body = body_lines.join("\n").trim().to_owned();
    if body.is_empty() {
        return Err("document body after frontmatter must not be empty".into());
    }
    Ok((fields, body))
}

fn parse_yaml_scalar(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.starts_with('"') {
        if trimmed.len() < 2 || !trimmed.ends_with('"') {
            return Err("unterminated double-quoted scalar".into());
        }
        let inner = &trimmed[1..trimmed.len() - 1];
        let mut value = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(character) = chars.next() {
            if character != '\\' {
                value.push(character);
                continue;
            }
            match chars.next() {
                Some('"') => value.push('"'),
                Some('\\') => value.push('\\'),
                Some(other) => {
                    return Err(format!(
                        "unsupported escape sequence \\{other} in double-quoted scalar"
                    ));
                }
                None => return Err("trailing backslash in double-quoted scalar".into()),
            }
        }
        return Ok(value);
    }
    if trimmed.starts_with('\'') {
        if trimmed.len() < 2 || !trimmed.ends_with('\'') {
            return Err("unterminated single-quoted scalar".into());
        }
        return Ok(trimmed[1..trimmed.len() - 1].replace("''", "'"));
    }
    if trimmed.starts_with(['|', '>', '[', '{']) {
        return Err("block scalars, lists, and mappings are not supported".into());
    }
    Ok(trimmed.to_owned())
}

fn source_kind_for(document_type: &str) -> SourceKind {
    if document_type.contains("案例")
        || document_type.contains("裁判文书")
        || document_type.contains("判决书")
    {
        SourceKind::Case
    } else if document_type.contains("个人") {
        SourceKind::PersonalDocument
    } else {
        SourceKind::Regulation
    }
}

fn authority_status_for(raw: &str) -> (AuthorityStatus, Option<String>) {
    match raw.trim() {
        "有效" => (AuthorityStatus::Effective, None),
        "尚未生效" => (AuthorityStatus::NotYetEffective, None),
        "已修改" | "已废止" => (AuthorityStatus::RepealedOrAmended, None),
        "" => (AuthorityStatus::Unknown, None),
        "7" => (
            AuthorityStatus::Unknown,
            Some("upstream status 7 is unmapped; stored as unknown".into()),
        ),
        other => (
            AuthorityStatus::Unknown,
            Some(format!(
                "unrecognized authority status {other:?}; stored as unknown"
            )),
        ),
    }
}

fn parse_corpus_date(field: &str, raw: &str) -> Result<Option<Date>, String> {
    let value = raw.trim();
    if value.is_empty() {
        return Ok(None);
    }
    let date_part = value
        .get(..10)
        .ok_or_else(|| format!("{field} must start with YYYY-MM-DD"))?;
    if value.len() > 10 {
        let remainder = &value[10..];
        if !(remainder.starts_with(' ') || remainder.starts_with('T')) {
            return Err(format!(
                "{field} has unexpected characters after YYYY-MM-DD: {value:?}"
            ));
        }
        let clock = remainder[1..].trim();
        if !clock.is_empty() && !looks_like_clock(clock) {
            return Err(format!("{field} has an invalid time suffix: {value:?}"));
        }
    }
    Date::parse(date_part, &Iso8601::DEFAULT)
        .map(Some)
        .map_err(|error| format!("{field} is not a valid YYYY-MM-DD date: {value:?}: {error}"))
}

fn looks_like_clock(value: &str) -> bool {
    let base = value.trim_end_matches('Z');
    let base = base
        .split_once('+')
        .map_or(base, |(clock, _)| clock)
        .split_once('-')
        .map_or(base, |(clock, _)| clock);
    let fields = base.split(':').collect::<Vec<_>>();
    if !(2..=3).contains(&fields.len()) {
        return false;
    }
    if fields[0].len() != 2 || fields[1].len() != 2 {
        return false;
    }
    if !fields[0].bytes().all(|byte| byte.is_ascii_digit())
        || !fields[1].bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    fields.get(2).is_none_or(|seconds| {
        let (whole, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
        whole.len() == 2
            && whole.bytes().all(|byte| byte.is_ascii_digit())
            && fraction.bytes().all(|byte| byte.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_frontmatter(extra: &str) -> String {
        format!(
            "---\nid: \"law-001\"\ntitle: \"测试法规\"\noffice: \"全国人民代表大会常务委员会\"\npublish: \"2024-12-31 00:00:00\"\neffective_date: \"2025-01-01 00:00:00\"\ntype: \"法律\"\nstatus: \"有效\"\nurl: \"https://example.invalid/law-001\"\n{extra}---\n\n# 测试法规\n\n第一条 总则\n内容。\n"
        )
    }

    #[test]
    fn parses_frontmatter_and_maps_effective_law() {
        let text = format!("\u{feff}{}", sample_frontmatter("").replace('\n', "\r\n"));
        let (fields, body) = split_frontmatter(&text).unwrap();
        assert_eq!(fields["id"], "law-001");
        assert_eq!(fields["title"], "测试法规");
        assert!(body.starts_with("# 测试法规"));
        assert!(!body.contains("effective_date"));

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("law.md");
        fs::write(&path, text).unwrap();
        let parsed = parse_corpus_file(&path, "法律/测试法规.md", "china-laws").unwrap();
        assert_eq!(parsed.document.source_kind, SourceKind::Regulation);
        assert_eq!(parsed.document.authority_status, AuthorityStatus::Effective);
        assert_eq!(
            parsed.document.external_version_id.as_deref(),
            Some("law-001")
        );
        assert_eq!(
            parsed.document.source_url.as_deref(),
            Some("https://example.invalid/law-001")
        );
        assert_eq!(
            parsed.document.effective_from,
            Date::from_calendar_date(2025, time::Month::January, 1).ok()
        );
        assert_eq!(parsed.document.effective_to, None);
        assert_eq!(parsed.document.jurisdiction.as_deref(), Some("cn"));
        assert_eq!(
            parsed.document.tags,
            vec![
                "cn".to_owned(),
                "national".to_owned(),
                "type:法律".to_owned()
            ]
        );
        assert_eq!(parsed.warnings, Vec::<String>::new());
    }

    #[test]
    fn maps_repealed_status_and_exclusive_repeal_date() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("repealed.md");
        let text = "---\nid: \"old-001\"\ntitle: \"旧规则\"\neffective_date: \"2020-01-01\"\nstatus: \"已废止\"\nrepealed_date: \"2025-03-01 00:00:00\"\nrepealed_by: \"new-001\"\ntype: \"部门规章\"\n---\n# 旧规则\n\n第一条 旧规则\n";
        fs::write(&path, text).unwrap();
        let parsed = parse_corpus_file(&path, "部门规章/旧规则.md", "china-laws").unwrap();
        assert_eq!(
            parsed.document.authority_status,
            AuthorityStatus::RepealedOrAmended
        );
        assert_eq!(
            parsed.document.effective_to,
            Date::from_calendar_date(2025, time::Month::February, 28).ok()
        );
        assert_eq!(parsed.document.jurisdiction.as_deref(), Some("cn"));
        assert!(parsed.document.tags.contains(&"national".into()));
        assert!(parsed.document.tags.contains(&"type:部门规章".into()));
        assert!(
            parsed
                .warnings
                .iter()
                .any(|warning| warning.contains("repealed_by"))
        );
    }

    #[test]
    fn keeps_empty_and_unrecognized_statuses_unknown() {
        assert_eq!(authority_status_for("").0, AuthorityStatus::Unknown);
        let (status_seven, warning_seven) = authority_status_for("7");
        assert_eq!(status_seven, AuthorityStatus::Unknown);
        assert!(warning_seven.unwrap().contains("unmapped"));
        let (status, warning) = authority_status_for("未知状态");
        assert_eq!(status, AuthorityStatus::Unknown);
        assert!(warning.unwrap().contains("stored as unknown"));
    }

    #[test]
    fn local_regulation_metadata_records_province_and_type_tags() {
        let (jurisdiction, tags) =
            corpus_metadata("地方性法规/北京市/北京市测试条例.md", "地方性法规");
        assert_eq!(jurisdiction.as_deref(), Some("cn"));
        assert_eq!(
            tags,
            vec![
                "cn".to_owned(),
                "local".to_owned(),
                "province:北京市".to_owned(),
                "type:地方性法规".to_owned(),
            ]
        );
    }

    #[test]
    fn rejects_malformed_frontmatter_and_dates() {
        let cases = [
            ("no frontmatter", "missing YAML frontmatter"),
            ("---\nid: \"x\"\n", "unterminated YAML frontmatter"),
            ("---\nid: a\nid: b\n---\nbody", "duplicate frontmatter key"),
            ("---\nid: a\n nested: b\n---\nbody", "nested or multiline"),
        ];
        for (text, expected) in cases {
            let error = split_frontmatter(text)
                .err()
                .unwrap_or_else(|| "expected frontmatter failure".into());
            assert!(
                error.contains(expected),
                "{error:?} did not contain {expected:?}"
            );
        }
        assert!(
            parse_corpus_date("effective_date", "2025-1-1")
                .unwrap_err()
                .contains("YYYY-MM-DD")
        );
        assert!(
            parse_corpus_date("effective_date", "2025-01-01nonsense")
                .unwrap_err()
                .contains("unexpected characters")
        );
        assert!(
            parse_corpus_date("effective_date", "2025-01-01 nope")
                .unwrap_err()
                .contains("invalid time suffix")
        );
    }

    #[test]
    fn discovers_nested_markdown_files_deterministically() {
        let directory = tempfile::tempdir().unwrap();
        fs::create_dir_all(directory.path().join("markdown/法律")).unwrap();
        fs::write(directory.path().join("markdown/法律/b.md"), "b").unwrap();
        fs::write(directory.path().join("markdown/a.md"), "a").unwrap();
        fs::write(directory.path().join("markdown/ignore.txt"), "x").unwrap();
        let root = resolve_scan_root(directory.path()).unwrap();
        let files = collect_markdown_files(&root).unwrap();
        let relative = files
            .iter()
            .map(|path| relative_display_path(&root, path))
            .collect::<Vec<_>>();
        assert_eq!(relative, vec!["a.md", "法律/b.md"]);
    }

    #[tokio::test]
    async fn imports_idempotently_and_dry_run_does_not_create_workspace() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("china-laws");
        fs::create_dir_all(root.join("markdown/法律")).unwrap();
        fs::write(
            root.join("markdown/法律/current.md"),
            "---\nid: \"current-1\"\ntitle: \"测试法规\"\neffective_date: \"2025-01-01\"\ntype: \"法律\"\nstatus: \"有效\"\nurl: \"https://example.invalid/current\"\n---\n\n# 测试法规\n\n第一条 总则内容\n\n第二条 其他内容\n",
        )
        .unwrap();
        fs::write(
            root.join("markdown/法律/repealed.md"),
            "---\nid: \"old-1\"\ntitle: \"旧测试法规\"\neffective_date: \"2010-01-01\"\ntype: \"法律\"\nstatus: \"已废止\"\n---\n\n# 旧测试法规\n\n第一条 旧内容\n",
        )
        .unwrap();
        fs::write(root.join("markdown/法律/bad.md"), "not frontmatter").unwrap();

        let workspace = directory.path().join("workspace");
        let dry_run = run_import_corpus(CorpusImportOptions {
            workspace: workspace.clone(),
            root: root.clone(),
            source_id: "china-laws-test".into(),
            dry_run: true,
            index: false,
            inline_parser: true,
            embedding_pack: None,
            evidence_policy: None,
        })
        .await
        .unwrap();
        assert!(!workspace.exists());
        assert_eq!(dry_run.discovered, 3);
        assert_eq!(dry_run.parsed, 2);
        assert_eq!(dry_run.failed, 1);

        let first = run_import_corpus(CorpusImportOptions {
            workspace: workspace.clone(),
            root: root.clone(),
            source_id: "china-laws-test".into(),
            dry_run: false,
            index: true,
            inline_parser: true,
            embedding_pack: None,
            evidence_policy: None,
        })
        .await
        .unwrap();
        assert_eq!(first.discovered, 3);
        assert_eq!(first.parsed, 2);
        assert_eq!(first.imported, 2);
        assert_eq!(first.failed, 1);
        assert!(first.index.is_some());

        let repeat = run_import_corpus(CorpusImportOptions {
            workspace: workspace.clone(),
            root,
            source_id: "china-laws-test".into(),
            dry_run: false,
            index: true,
            inline_parser: true,
            embedding_pack: None,
            evidence_policy: None,
        })
        .await
        .unwrap();
        assert_eq!(repeat.imported, 0);
        assert_eq!(repeat.duplicates, 2);
        assert_eq!(repeat.failed, 1);
        assert!(matches!(
            repeat.index,
            Some(IndexDisposition::Published {
                reused_existing: true,
                ..
            })
        ));

        let app = KbApp::open(&workspace).unwrap();
        let outcome = app.search_now("测试法规第二条", 5).await.unwrap();
        assert!(outcome.hits.iter().any(|hit| hit.title.contains("第二条")));
        assert!(
            outcome
                .hits
                .iter()
                .all(|hit| !hit.excerpt.contains("effective_date"))
        );
    }
}
