use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lawkb_app::{
    AuthorityStatus, EvidenceStatus, KbApp, NewDocument, SearchFilters, SearchRequest, SourceKind,
};
use serde::{Deserialize, Serialize};
use time::Date;
use time::Month;
use time::format_description::well_known::Iso8601;

type DynError = Box<dyn Error>;

#[derive(Debug)]
struct Args {
    workspace: PathBuf,
    docs: PathBuf,
    queries: PathBuf,
    embedding_pack: Option<PathBuf>,
    iterations: usize,
    warmup_passes: usize,
    limit: usize,
    as_of: Date,
    output: Option<PathBuf>,
}

#[derive(Clone, Debug, Deserialize)]
struct QuerySpec {
    query_id: String,
    query: String,
    #[serde(default)]
    filters: SearchFilters,
    #[serde(default)]
    as_of: Option<String>,
}

#[derive(Debug, Serialize)]
struct BenchmarkReport {
    schema_version: u32,
    workspace: String,
    documents: usize,
    blocks_created: usize,
    queries: usize,
    iterations: usize,
    warmup_passes: usize,
    warm_samples: usize,
    limit: usize,
    open_ms: f64,
    import_ms: f64,
    index_build_ms: f64,
    first_query_ms: f64,
    warmup_ms: f64,
    warm_p50_ms: f64,
    warm_p95_ms: f64,
    warm_p99_ms: f64,
    warm_min_ms: f64,
    warm_max_ms: f64,
    warm_p50_us: u64,
    warm_p95_us: u64,
    warm_p99_us: u64,
    workspace_bytes: u64,
    index_bytes: u64,
    generation_id: Option<String>,
    embedding_fingerprint: Option<String>,
    tokenizer_fingerprint: Option<String>,
    configured_embedding: String,
    configured_tokenizer: String,
    total_hits: usize,
    sufficient_outcomes: usize,
    insufficient_outcomes: usize,
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), DynError> {
    let args = parse_args()?;
    if args.iterations == 0 {
        return Err("iterations must be positive".into());
    }
    if args.warmup_passes == 0 {
        return Err("warmup-passes must be positive".into());
    }
    if args.limit == 0 {
        return Err("limit must be positive".into());
    }
    if args.workspace.join("library.sqlite3").exists() {
        return Err(format!(
            "benchmark workspace must be fresh: {}",
            args.workspace.display()
        )
        .into());
    }

    let files = collect_markdown(&args.docs)?;
    if files.is_empty() {
        return Err(format!("no Markdown documents found under {}", args.docs.display()).into());
    }
    let queries = load_queries(&args.queries)?;
    if queries.is_empty() {
        return Err(format!("no queries found in {}", args.queries.display()).into());
    }

    let opened_at = Instant::now();
    let mut app = match args.embedding_pack.as_deref() {
        Some(pack) => KbApp::open_with_embedding_pack(&args.workspace, pack)?,
        None => KbApp::open(&args.workspace)?,
    };
    let open_elapsed = opened_at.elapsed();

    let imported_at = Instant::now();
    let mut blocks_created = 0;
    for path in &files {
        let raw = fs::read_to_string(path)?;
        let (metadata, body) = split_frontmatter(&raw);
        let relative = relative_path(&args.docs, path);
        let title = metadata
            .get("title")
            .cloned()
            .unwrap_or_else(|| path_title(path));
        let external_version_id = metadata
            .get("id")
            .cloned()
            .unwrap_or_else(|| relative.clone());
        let document = NewDocument {
            source_kind: SourceKind::Regulation,
            title,
            text: body,
            source_id: "benchmark".into(),
            external_version_id: Some(external_version_id),
            source_url: None,
            format: "text/markdown".into(),
            parser_version: "lawkb-text-parser-v1".into(),
            authority_status: AuthorityStatus::Effective,
            effective_from: Some(Date::from_calendar_date(1900, Month::January, 1)?),
            effective_to: None,
            jurisdiction: Some("cn".into()),
            tags: vec!["cn".into(), "national".into()],
        };
        let outcome = app.import_with_worker(&document)?;
        if outcome.duplicate {
            return Err(format!("unexpected duplicate document: {relative}").into());
        }
        blocks_created += outcome.blocks_created;
    }
    let import_elapsed = imported_at.elapsed();

    let indexed_at = Instant::now();
    let _ = app.rebuild_index().await?;
    let index_elapsed = indexed_at.elapsed();
    let generation = app.index_status()?;

    let requests = queries
        .iter()
        .map(|spec| query_request(spec, args.limit, args.as_of))
        .collect::<Result<Vec<_>, DynError>>()?;

    let first_query_started = Instant::now();
    let _ = app.search(&requests[0]).await?;
    let first_query_elapsed = first_query_started.elapsed();

    let warmup_started = Instant::now();
    for _ in 0..args.warmup_passes {
        for request in &requests {
            let _ = app.search(request).await?;
        }
    }
    let warmup_elapsed = warmup_started.elapsed();

    let mut samples = Vec::with_capacity(requests.len().saturating_mul(args.iterations));
    let mut total_hits = 0_usize;
    let mut sufficient_outcomes = 0_usize;
    let mut insufficient_outcomes = 0_usize;
    for _ in 0..args.iterations {
        for request in &requests {
            let started = Instant::now();
            let outcome = app.search(request).await?;
            samples.push(duration_micros(started.elapsed()));
            total_hits += outcome.hits.len();
            match outcome.evidence_status {
                EvidenceStatus::Sufficient => sufficient_outcomes += 1,
                EvidenceStatus::Insufficient => insufficient_outcomes += 1,
            }
        }
    }
    samples.sort_unstable();

    let report = BenchmarkReport {
        schema_version: 1,
        workspace: args.workspace.display().to_string(),
        documents: files.len(),
        blocks_created,
        queries: requests.len(),
        iterations: args.iterations,
        warmup_passes: args.warmup_passes,
        warm_samples: samples.len(),
        limit: args.limit,
        open_ms: duration_ms(open_elapsed),
        import_ms: duration_ms(import_elapsed),
        index_build_ms: duration_ms(index_elapsed),
        first_query_ms: duration_ms(first_query_elapsed),
        warmup_ms: duration_ms(warmup_elapsed),
        warm_p50_ms: micros_to_ms(percentile(&samples, 50, 100)),
        warm_p95_ms: micros_to_ms(percentile(&samples, 95, 100)),
        warm_p99_ms: micros_to_ms(percentile(&samples, 99, 100)),
        warm_min_ms: micros_to_ms(samples.first().copied().unwrap_or_default()),
        warm_max_ms: micros_to_ms(samples.last().copied().unwrap_or_default()),
        warm_p50_us: percentile(&samples, 50, 100),
        warm_p95_us: percentile(&samples, 95, 100),
        warm_p99_us: percentile(&samples, 99, 100),
        workspace_bytes: directory_size(&args.workspace),
        index_bytes: directory_size(&args.workspace.join("index")),
        generation_id: generation.as_ref().map(|item| item.id.to_string()),
        embedding_fingerprint: generation
            .as_ref()
            .map(|item| item.embedding_fingerprint.clone()),
        tokenizer_fingerprint: generation
            .as_ref()
            .map(|item| item.tokenizer_fingerprint.clone()),
        configured_embedding: app.configured_embedding_identity(),
        configured_tokenizer: app.configured_tokenizer_fingerprint(),
        total_hits,
        sufficient_outcomes,
        insufficient_outcomes,
    };

    let json = serde_json::to_string_pretty(&report)?;
    if let Some(output) = &args.output {
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(output, format!("{json}\n"))?;
    }
    println!("{json}");
    Ok(())
}

fn parse_args() -> Result<Args, DynError> {
    let mut workspace = None;
    let mut docs = None;
    let mut queries = None;
    let mut embedding_pack = None;
    let mut iterations = 10;
    let mut warmup_passes = 1;
    let mut limit = 5;
    let mut as_of = "2026-12-18".to_owned();
    let mut output = None;

    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("missing value for {flag}"))
        };
        match flag.as_str() {
            "--workspace" => workspace = Some(PathBuf::from(value()?)),
            "--docs" => docs = Some(PathBuf::from(value()?)),
            "--queries" => queries = Some(PathBuf::from(value()?)),
            "--embedding-pack" => embedding_pack = Some(PathBuf::from(value()?)),
            "--iterations" => iterations = value()?.parse()?,
            "--warmup-passes" => warmup_passes = value()?.parse()?,
            "--limit" => limit = value()?.parse()?,
            "--as-of" => as_of = value()?,
            "--output" => output = Some(PathBuf::from(value()?)),
            "--help" | "-h" => {
                println!(
                    "Usage: retrieval_latency --workspace DIR --docs DIR --queries FILE \
                     [--embedding-pack DIR] [--iterations N] [--warmup-passes N] [--limit N] \
                     [--as-of YYYY-MM-DD] [--output FILE]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}").into()),
        }
    }

    let as_of = Date::parse(&as_of, &Iso8601::DEFAULT)
        .map_err(|error| format!("invalid --as-of {as_of:?}: {error}"))?;
    Ok(Args {
        workspace: workspace.ok_or("--workspace is required")?,
        docs: docs.ok_or("--docs is required")?,
        queries: queries.ok_or("--queries is required")?,
        embedding_pack,
        iterations,
        warmup_passes,
        limit,
        as_of,
        output,
    })
}

fn load_queries(path: &Path) -> Result<Vec<QuerySpec>, DynError> {
    let text = fs::read_to_string(path)?;
    let mut specs = Vec::new();
    for (line_number, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let mut spec: QuerySpec = serde_json::from_str(line).map_err(|error| {
            format!(
                "invalid query line {} in {}: {error}",
                line_number + 1,
                path.display()
            )
        })?;
        if let Some(as_of) = spec.as_of.take() {
            let _: Date = Date::parse(&as_of, &Iso8601::DEFAULT)
                .map_err(|error| format!("invalid query as_of {as_of:?}: {error}"))?;
        }
        if spec.query_id.trim().is_empty() || spec.query.trim().is_empty() {
            return Err(format!("empty query id/text at line {}", line_number + 1).into());
        }
        specs.push(spec);
    }
    Ok(specs)
}

fn query_request(
    spec: &QuerySpec,
    limit: usize,
    default_as_of: Date,
) -> Result<SearchRequest, DynError> {
    let as_of = match spec.as_of.as_deref() {
        Some(value) => Date::parse(value, &Iso8601::DEFAULT)
            .map_err(|error| format!("invalid query as_of {value:?}: {error}"))?,
        None => default_as_of,
    };
    Ok(SearchRequest::new(spec.query.clone(), limit, as_of).with_filters(spec.filters.clone()))
}

fn collect_markdown(root: &Path) -> Result<Vec<PathBuf>, DynError> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                pending.push(entry.path());
            } else if file_type.is_file()
                && entry
                    .path()
                    .extension()
                    .and_then(|value| value.to_str())
                    .is_some_and(|extension| {
                        matches!(extension.to_ascii_lowercase().as_str(), "md" | "markdown")
                    })
            {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    Ok(files)
}

fn split_frontmatter(raw: &str) -> (BTreeMap<String, String>, String) {
    let normalized = raw.replace("\r\n", "\n");
    let Some(rest) = normalized.strip_prefix("---\n") else {
        return (BTreeMap::new(), normalized);
    };
    let Some(end) = rest.find("\n---\n") else {
        return (BTreeMap::new(), normalized);
    };
    let mut metadata = BTreeMap::new();
    for line in rest[..end].lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim().trim_matches('"').trim_matches('\'').to_owned();
        if !value.is_empty() {
            metadata.insert(key.trim().to_owned(), value);
        }
    }
    (metadata, rest[end + "\n---\n".len()..].to_owned())
}

fn path_title(path: &Path) -> String {
    path.file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("Untitled")
        .to_owned()
}

fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn directory_size(path: &Path) -> u64 {
    let mut total = 0_u64;
    let mut pending = vec![path.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                pending.push(entry.path());
            } else if file_type.is_file()
                && let Ok(metadata) = entry.metadata()
            {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    total
}

fn duration_micros(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}

fn duration_ms(duration: Duration) -> f64 {
    micros_to_ms(duration_micros(duration))
}

fn micros_to_ms(micros: u64) -> f64 {
    f64::from(u32::try_from(micros).unwrap_or(u32::MAX)) / 1_000.0
}

fn percentile(sorted: &[u64], numerator: usize, denominator: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let last = sorted.len().saturating_sub(1);
    let count = u128::try_from(sorted.len()).unwrap_or_default();
    let numerator = u128::try_from(numerator).unwrap_or_default();
    let denominator = u128::try_from(denominator).unwrap_or(1);
    let rank = count
        .saturating_mul(numerator)
        .saturating_add(denominator.saturating_sub(1))
        / denominator;
    let index = usize::try_from(rank.saturating_sub(1))
        .unwrap_or(last)
        .min(last);
    sorted[index]
}

#[cfg(test)]
mod tests {
    use super::{percentile, split_frontmatter};

    #[test]
    fn percentiles_use_nearest_rank() {
        let samples = [1, 2, 3, 4, 100];
        assert_eq!(percentile(&samples, 50, 100), 3);
        assert_eq!(percentile(&samples, 95, 100), 100);
        assert_eq!(percentile(&[], 95, 100), 0);
    }

    #[test]
    fn frontmatter_is_parsed_and_removed_from_body() {
        let raw = "---\r\nid: \"law-1\"\r\ntitle: \"示例法\"\r\n---\r\n# 示例法\r\n第一条 内容\r\n";
        let (metadata, body) = split_frontmatter(raw);
        assert_eq!(metadata.get("id").map(String::as_str), Some("law-1"));
        assert_eq!(metadata.get("title").map(String::as_str), Some("示例法"));
        assert!(!body.contains("id:"));
        assert!(body.contains("第一条"));
    }
}
