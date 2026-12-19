use std::error::Error;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand, ValueEnum};
use lawkb_app::{
    AnswerEvent, AnswerRequest, AuthorityFilter, AuthorityStatus, ConsentGrant, CredentialRef,
    CredentialStore, KbApp, ModelProfile, ModelProfileConfig, NewDocument, OsCredentialStore,
    RetrievalStrategy, SearchFilters, SearchRequest, SourceKind,
};
use serde::{Deserialize, Serialize};
use time::Date;
use time::format_description::well_known::Iso8601;

mod corpus;

#[derive(Debug, Parser)]
#[command(name = "lawkb", version, about = "Offline legal knowledge base")]
struct Cli {
    #[arg(long, global = true, value_name = "DIR", default_value = ".")]
    workspace: PathBuf,
    /// Verified local embedding pack; overrides `LAWKB_EMBEDDING_PACK` when set.
    #[arg(long, global = true, value_name = "DIR")]
    embedding_pack: Option<PathBuf>,
    /// Explicit versioned evidence-policy JSON for tuning/acceptance.
    ///
    /// Packaged apps load their adjacent app resource automatically; this flag
    /// overrides it without persisting a user setting.
    #[arg(long, global = true, value_name = "FILE")]
    evidence_policy: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Initialize or open a local library.
    Init,
    /// Import a text/Markdown, DOCX, HTML, or text-layer PDF document.
    Import {
        file: PathBuf,
        #[arg(long)]
        title: Option<String>,
        #[arg(long, value_enum, default_value = "regulation")]
        kind: SourceKindArg,
        #[arg(long, default_value = "manual")]
        source_id: String,
        #[arg(long)]
        external_version_id: Option<String>,
        #[arg(long)]
        source_url: Option<String>,
        #[arg(long, value_enum, default_value = "unknown")]
        status: AuthorityStatusArg,
        /// Explicitly use the engine's small built-in parser instead of lawkb-worker.
        #[arg(long)]
        inline_parser: bool,
        /// Build/resume and publish the retrieval generation after authority import.
        #[arg(long)]
        index: bool,
        /// First date on which this version applies, in YYYY-MM-DD form.
        #[arg(long)]
        effective_from: Option<String>,
        /// Last date on which this version applies, in YYYY-MM-DD form.
        #[arg(long)]
        effective_to: Option<String>,
        /// Normalized jurisdiction label such as cn, us, or us-ca.
        #[arg(long)]
        jurisdiction: Option<String>,
        /// Structured source tag; repeat for multiple tags.
        #[arg(long = "tag")]
        tags: Vec<String>,
    },
    /// Batch-import a local china-laws Markdown checkout with frontmatter metadata.
    ///
    /// The source repository is never downloaded or copied into this project.
    /// See docs/china-laws-corpus-import.md for the expected layout and license boundary.
    ImportCorpus {
        /// Corpus checkout root (contains markdown/) or its markdown/ directory.
        root: PathBuf,
        /// Stable source identifier stored with imported authority records.
        #[arg(long, default_value = "china-laws")]
        source_id: String,
        /// Parse and validate all files without creating or modifying a workspace.
        #[arg(long, conflicts_with = "index")]
        dry_run: bool,
        /// Build and publish the retrieval index once after the batch import.
        #[arg(long, conflicts_with = "dry_run")]
        index: bool,
        /// Use the small built-in parser instead of the managed worker (diagnostics only).
        #[arg(long)]
        inline_parser: bool,
        /// Emit the complete per-file audit report as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Build, inspect, or verify the local hybrid index.
    Index {
        #[command(subcommand)]
        command: IndexCommand,
    },
    /// Search imported material with BM25 + dense + RRF.
    Search {
        query: String,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        explain: bool,
        /// Restrict by authority status and effective dates; defaults to effective-only.
        #[arg(long, value_enum, default_value = "effective")]
        authority: AuthorityFilterArg,
        /// Evaluate applicability on this date (YYYY-MM-DD); defaults to today.
        #[arg(long)]
        as_of: Option<String>,
        /// Retrieval strategy: automatic hybrid with fallback, or explicit BM25-only.
        #[arg(long, value_enum, default_value = "auto")]
        retrieval: RetrievalStrategyArg,
        /// Restrict results to a normalized jurisdiction such as cn or us.
        #[arg(long)]
        jurisdiction: Option<String>,
        /// Restrict results to a source id.
        #[arg(long)]
        source_id: Option<String>,
        /// Restrict results to one source kind.
        #[arg(long, value_enum)]
        kind: Option<SourceKindArg>,
        /// Require a structured source tag; repeat to require all tags.
        #[arg(long = "tag")]
        include_tags: Vec<String>,
        /// Exclude a structured source tag; repeat to exclude any listed tag.
        #[arg(long = "exclude-tag")]
        exclude_tags: Vec<String>,
    },
    /// Show one authoritative block.
    Show {
        block_id: String,
        #[arg(long)]
        json: bool,
    },
    /// Draft a response from retrieved evidence using an explicitly consented remote/local profile.
    Ask {
        question: String,
        /// Saved non-secret model profile name.
        #[arg(long, conflicts_with_all = ["endpoint", "model", "api_key_env"])]
        profile: Option<String>,
        #[arg(long, required_unless_present = "profile")]
        endpoint: Option<String>,
        #[arg(long, required_unless_present = "profile")]
        model: Option<String>,
        #[arg(long, default_value_t = 60)]
        timeout_seconds: u64,
        #[arg(long, default_value = "LAWKB_API_KEY")]
        api_key_env: String,
        #[arg(long, default_value_t = 6)]
        evidence_limit: usize,
        /// Explicitly consent to sending the question and selected evidence to this endpoint/model.
        #[arg(long)]
        consent_remote: bool,
    },
    /// Manage non-secret model profiles and OS-stored credentials.
    Models {
        #[command(subcommand)]
        command: ModelsCommand,
    },
    /// Create or restore a consistent authority-only backup.
    Backup {
        #[command(subcommand)]
        command: BackupCommand,
    },
}

#[derive(Debug, Subcommand)]
enum ModelsCommand {
    /// List saved profiles without credentials.
    List,
    /// Add or replace a non-secret profile.
    Add {
        name: String,
        #[arg(long)]
        endpoint: String,
        #[arg(long)]
        model: String,
        #[arg(long)]
        credential_ref: Option<String>,
        #[arg(long, default_value_t = 60)]
        timeout_seconds: u64,
    },
    /// Remove a saved profile (credentials remain in the OS store).
    Remove { name: String },
    /// Manage secrets in the platform credential store.
    Credential {
        #[command(subcommand)]
        command: CredentialCommand,
    },
}

#[derive(Debug, Subcommand)]
enum CredentialCommand {
    /// Store a secret read from an environment variable or stdin.
    Set {
        reference: String,
        #[arg(long, default_value = "LAWKB_API_KEY")]
        from_env: String,
        #[arg(long, conflicts_with = "from_env")]
        stdin: bool,
    },
    /// Delete a stored secret.
    Delete { reference: String },
}

#[derive(Debug, Subcommand)]
enum IndexCommand {
    Status,
    Rebuild,
    Resume,
    Verify,
}

#[derive(Debug, Subcommand)]
enum BackupCommand {
    Create { output: PathBuf },
    Restore { backup: PathBuf },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum SourceKindArg {
    Regulation,
    Case,
    Personal,
}

impl From<SourceKindArg> for SourceKind {
    fn from(value: SourceKindArg) -> Self {
        match value {
            SourceKindArg::Regulation => Self::Regulation,
            SourceKindArg::Case => Self::Case,
            SourceKindArg::Personal => Self::PersonalDocument,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum AuthorityStatusArg {
    Effective,
    NotYetEffective,
    RepealedOrAmended,
    Unknown,
    Conflicting,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum AuthorityFilterArg {
    Effective,
    All,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum RetrievalStrategyArg {
    Auto,
    LexicalOnly,
}

impl From<RetrievalStrategyArg> for RetrievalStrategy {
    fn from(value: RetrievalStrategyArg) -> Self {
        match value {
            RetrievalStrategyArg::Auto => Self::Auto,
            RetrievalStrategyArg::LexicalOnly => Self::LexicalOnly,
        }
    }
}

impl From<AuthorityFilterArg> for AuthorityFilter {
    fn from(value: AuthorityFilterArg) -> Self {
        match value {
            AuthorityFilterArg::Effective => Self::EffectiveOnly,
            AuthorityFilterArg::All => Self::IncludeAll,
        }
    }
}

impl From<AuthorityStatusArg> for AuthorityStatus {
    fn from(value: AuthorityStatusArg) -> Self {
        match value {
            AuthorityStatusArg::Effective => Self::Effective,
            AuthorityStatusArg::NotYetEffective => Self::NotYetEffective,
            AuthorityStatusArg::RepealedOrAmended => Self::RepealedOrAmended,
            AuthorityStatusArg::Unknown => Self::Unknown,
            AuthorityStatusArg::Conflicting => Self::Conflicting,
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    if let Err(error) = run(Cli::parse()).await {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<(), Box<dyn Error>> {
    if let Command::Backup {
        command: BackupCommand::Restore { backup },
    } = &cli.command
    {
        let outcome = KbApp::restore_backup(backup, &cli.workspace)?;
        println!("{}", serde_json::to_string_pretty(&outcome)?);
        return Ok(());
    }
    if let Command::ImportCorpus {
        root,
        source_id,
        dry_run,
        index,
        inline_parser,
        json,
    } = &cli.command
    {
        let report = corpus::run_import_corpus(corpus::CorpusImportOptions {
            workspace: cli.workspace.clone(),
            root: root.clone(),
            source_id: source_id.clone(),
            dry_run: *dry_run,
            index: *index,
            inline_parser: *inline_parser,
            embedding_pack: cli.embedding_pack.clone(),
            evidence_policy: cli.evidence_policy.clone(),
        })
        .await?;
        if *json {
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            corpus::print_import_report(&report);
        }
        if report.failed > 0 {
            return Err(format!(
                "corpus import completed with {} failed file(s); see report above",
                report.failed
            )
            .into());
        }
        return Ok(());
    }
    let mut app = KbApp::open_configured(
        &cli.workspace,
        cli.embedding_pack.as_deref(),
        cli.evidence_policy.as_deref(),
    )?;
    match cli.command {
        Command::Init => {
            println!("initialized {}", cli.workspace.display());
        }
        Command::Import {
            file,
            title,
            kind,
            source_id,
            external_version_id,
            source_url,
            status,
            inline_parser,
            index,
            effective_from,
            effective_to,
            jurisdiction,
            tags,
        } => {
            let format = format_for(&file)?;
            let worker_extracted = matches!(
                format.as_str(),
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                    | "text/html"
                    | "application/pdf"
            );
            if worker_extracted && inline_parser {
                return Err(
                    "--inline-parser only supports .md and .txt; use the managed worker for .docx/.html/.pdf"
                        .into(),
                );
            }
            let text = if worker_extracted {
                String::new()
            } else {
                fs::read_to_string(&file)?
            };
            let title = title.unwrap_or_else(|| default_title(&file));
            let document = NewDocument {
                source_kind: kind.into(),
                title,
                text,
                source_id,
                external_version_id,
                source_url,
                format,
                parser_version: if worker_extracted {
                    "lawkb-document-extract-v2".into()
                } else {
                    "lawkb-text-parser-v1".into()
                },
                authority_status: status.into(),
                effective_from: effective_from.as_deref().map(parse_cli_date).transpose()?,
                effective_to: effective_to.as_deref().map(parse_cli_date).transpose()?,
                jurisdiction,
                tags,
            };
            if worker_extracted && index {
                let result = app.import_file_and_index(&document, &file).await?;
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if worker_extracted {
                let result = app.import_file_with_worker(&document, &file)?;
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else if index {
                let result = app.import_and_index(&document, !inline_parser).await?;
                println!("{}", serde_json::to_string_pretty(&result)?);
            } else {
                let result = if inline_parser {
                    app.import(&document)?
                } else {
                    app.import_with_worker(&document)?
                };
                println!("{}", serde_json::to_string_pretty(&result)?);
            }
        }
        Command::ImportCorpus { .. } => {
            unreachable!("import-corpus is handled before opening the workspace")
        }
        Command::Index { command } => match command {
            IndexCommand::Rebuild => {
                let generation = app.rebuild_index().await?;
                println!("{generation}");
            }
            IndexCommand::Resume => {
                let disposition = app.resume_index().await?;
                println!("{}", serde_json::to_string_pretty(&disposition)?);
            }
            IndexCommand::Status | IndexCommand::Verify => match app.index_status()? {
                Some(status) => println!("{}", serde_json::to_string_pretty(&status)?),
                None => println!("no active index generation"),
            },
        },
        Command::Search {
            query,
            limit,
            json,
            explain,
            authority,
            as_of,
            retrieval,
            jurisdiction,
            source_id,
            kind,
            include_tags,
            exclude_tags,
        } => {
            let as_of = as_of
                .as_deref()
                .map(parse_cli_date)
                .transpose()?
                .unwrap_or_else(|| time::OffsetDateTime::now_utc().date());
            let mut filters = SearchFilters::default();
            if let Some(jurisdiction) = jurisdiction {
                filters = filters.with_jurisdiction(jurisdiction);
            }
            if let Some(source_id) = source_id {
                filters = filters.with_source_id(source_id);
            }
            if let Some(kind) = kind {
                filters = filters.with_source_kind(kind.into());
            }
            for tag in include_tags {
                filters = filters.include_tag(tag);
            }
            for tag in exclude_tags {
                filters = filters.exclude_tag(tag);
            }
            let request = SearchRequest::new(query, limit, as_of)
                .with_authority_filter(authority.into())
                .with_retrieval_strategy(retrieval.into())
                .with_filters(filters);
            let outcome = app.search(&request).await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&outcome)?);
            } else {
                print_search(&outcome, explain);
            }
        }
        Command::Show { block_id, json } => {
            let block_id = block_id.parse()?;
            let Some(block) = app.show(block_id)? else {
                return Err(format!("block not found or deleted: {block_id}").into());
            };
            if json {
                println!("{}", serde_json::to_string_pretty(&block)?);
            } else {
                println!("{}\n\n{}", block.title, block.text);
            }
        }
        Command::Ask {
            question,
            profile,
            endpoint,
            model,
            timeout_seconds,
            api_key_env,
            evidence_limit,
            consent_remote,
        } => {
            if !consent_remote {
                return Err(
                    "remote generation requires explicit --consent-remote after reviewing endpoint/model"
                        .into(),
                );
            }
            let profile = if let Some(name) = profile {
                let catalog = load_profiles(&profile_catalog_path()?)?;
                let config = catalog
                    .profiles
                    .into_iter()
                    .find(|item| item.name == name)
                    .ok_or_else(|| format!("model profile not found: {name}"))?;
                config.resolve(&OsCredentialStore::new("lawkb"))?
            } else {
                let endpoint = endpoint.ok_or("--endpoint is required without --profile")?;
                let model = model.ok_or("--model is required without --profile")?;
                let api_key = std::env::var(&api_key_env)
                    .ok()
                    .filter(|value| !value.is_empty());
                ModelProfile::new(endpoint, model, api_key, timeout_seconds)?
            };
            let consent = ConsentGrant::grant(&profile);
            let (events_tx, mut events_rx) = tokio::sync::mpsc::unbounded_channel();
            let answer_future = app.answer_with_profile(
                AnswerRequest::new(question, evidence_limit),
                &consent,
                profile,
                events_tx,
            );
            let print_future = async {
                while let Some(event) = events_rx.recv().await {
                    match event {
                        AnswerEvent::DraftDelta(delta) => {
                            print!("{delta}");
                            let _ = std::io::stdout().flush();
                        }
                        AnswerEvent::DraftStarted { .. } => {}
                        AnswerEvent::Completed(_) => break,
                        AnswerEvent::Failed(message) => {
                            eprintln!("\nmodel stream failed: {message}");
                            break;
                        }
                    }
                }
            };
            let (outcome, ()) = tokio::join!(answer_future, print_future);
            let outcome = outcome?;
            println!("\n\nSources (retrieved independently):");
            for item in &outcome.retrieved_evidence {
                if outcome.cited_evidence_ids.contains(&item.evidence_id) {
                    println!(
                        "- [{}] {} ({})",
                        item.evidence_id, item.title, item.block_id
                    );
                }
            }
            if !outcome.invalid_citations.is_empty() {
                println!(
                    "Removed unsupported citations: {}",
                    outcome.invalid_citations.join(", ")
                );
            }
        }
        Command::Models { command } => {
            let config_path = profile_catalog_path()?;
            let credentials = OsCredentialStore::new("lawkb");
            match command {
                ModelsCommand::List => {
                    let catalog = load_profiles(&config_path)?;
                    println!("{}", serde_json::to_string_pretty(&catalog.profiles)?);
                }
                ModelsCommand::Add {
                    name,
                    endpoint,
                    model,
                    credential_ref,
                    timeout_seconds,
                } => {
                    let reference = credential_ref.map(CredentialRef::new).transpose()?;
                    let profile =
                        ModelProfileConfig::new(name, endpoint, model, reference, timeout_seconds)?;
                    let mut catalog = load_profiles(&config_path)?;
                    if catalog
                        .profiles
                        .iter()
                        .any(|item| item.name == profile.name)
                    {
                        return Err(
                            format!("model profile already exists: {}", profile.name).into()
                        );
                    }
                    catalog.profiles.push(profile);
                    save_profiles(&config_path, &catalog)?;
                    println!(
                        "model profile saved: {}",
                        catalog.profiles.last().unwrap().name
                    );
                }
                ModelsCommand::Remove { name } => {
                    let mut catalog = load_profiles(&config_path)?;
                    let before = catalog.profiles.len();
                    catalog.profiles.retain(|item| item.name != name);
                    if catalog.profiles.len() == before {
                        return Err(format!("model profile not found: {name}").into());
                    }
                    save_profiles(&config_path, &catalog)?;
                    println!("model profile removed: {name}");
                }
                ModelsCommand::Credential { command } => match command {
                    CredentialCommand::Set {
                        reference,
                        from_env,
                        stdin,
                    } => {
                        let reference = CredentialRef::new(reference)?;
                        let secret = if stdin {
                            let mut buffer = String::new();
                            std::io::stdin().read_to_string(&mut buffer)?;
                            buffer.trim_end_matches(['\r', '\n']).to_owned()
                        } else {
                            std::env::var(&from_env).map_err(|_| {
                                format!("environment variable is not set: {from_env}")
                            })?
                        };
                        if secret.is_empty() {
                            return Err("credential value must not be empty".into());
                        }
                        credentials.set(&reference, &lawkb_app::SecretValue::new(secret))?;
                        println!("credential stored: {}", reference.as_str());
                    }
                    CredentialCommand::Delete { reference } => {
                        let reference = CredentialRef::new(reference)?;
                        credentials.delete(&reference)?;
                        println!("credential deleted: {}", reference.as_str());
                    }
                },
            }
        }
        Command::Backup {
            command: BackupCommand::Create { output },
        } => {
            let outcome = app.create_backup(&output)?;
            println!("{}", serde_json::to_string_pretty(&outcome)?);
        }
        Command::Backup {
            command: BackupCommand::Restore { .. },
        } => unreachable!("restore is handled before opening the destination workspace"),
    }
    Ok(())
}

fn format_for(path: &Path) -> Result<String, Box<dyn Error>> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("md" | "markdown") => Ok("text/markdown".into()),
        Some("txt") => Ok("text/plain".into()),
        Some("docx") => {
            Ok("application/vnd.openxmlformats-officedocument.wordprocessingml.document".into())
        }
        Some("html" | "htm") => Ok("text/html".into()),
        Some("pdf") => Ok("application/pdf".into()),
        _ => {
            Err("CLI import currently accepts .md, .txt, .docx, .html, .htm, and .pdf files".into())
        }
    }
}

fn default_title(path: &Path) -> String {
    path.file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("Untitled document")
        .to_owned()
}

fn parse_cli_date(value: &str) -> Result<Date, Box<dyn Error>> {
    Date::parse(value, &Iso8601::DEFAULT)
        .map_err(|error| format!("invalid date {value:?}; expected YYYY-MM-DD: {error}").into())
}

fn print_search(outcome: &lawkb_app::SearchOutcome, explain: bool) {
    println!(
        "mode={:?} evidence={:?} generation={} pending={}",
        outcome.mode,
        outcome.evidence_status,
        outcome
            .generation_id
            .map_or_else(|| "-".into(), |value| value.to_string()),
        outcome.pending_index
    );
    for notice in &outcome.notices {
        println!("notice: {notice}");
    }
    for (index, hit) in outcome.hits.iter().enumerate() {
        println!("{}. {} [{}]", index + 1, hit.title, hit.block_id);
        println!("   {}", hit.excerpt.replace('\n', " "));
        if explain {
            println!(
                "   lexical_rank={:?} dense_rank={:?} fused={:?}",
                hit.lexical_rank, hit.dense_rank, hit.fused_score
            );
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
struct ProfileCatalog {
    schema_version: u32,
    profiles: Vec<ModelProfileConfig>,
}

impl Default for ProfileCatalog {
    fn default() -> Self {
        Self {
            schema_version: 1,
            profiles: Vec::new(),
        }
    }
}

fn profile_catalog_path() -> Result<PathBuf, Box<dyn Error>> {
    if let Some(directory) = std::env::var_os("LAWKB_CONFIG_DIR") {
        return Ok(PathBuf::from(directory).join("models.json"));
    }
    if cfg!(windows)
        && let Some(directory) = std::env::var_os("APPDATA")
    {
        return Ok(PathBuf::from(directory).join("lawkb").join("models.json"));
    }
    if let Some(directory) = std::env::var_os("XDG_CONFIG_HOME") {
        return Ok(PathBuf::from(directory).join("lawkb").join("models.json"));
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .ok_or("cannot determine config directory; set LAWKB_CONFIG_DIR")?;
    Ok(PathBuf::from(home)
        .join(".config")
        .join("lawkb")
        .join("models.json"))
}

fn load_profiles(path: &Path) -> Result<ProfileCatalog, Box<dyn Error>> {
    if !path.exists() {
        return Ok(ProfileCatalog::default());
    }
    let catalog: ProfileCatalog = serde_json::from_str(&fs::read_to_string(path)?)?;
    if catalog.schema_version != 1 {
        return Err(format!(
            "unsupported model profile catalog schema: {}",
            catalog.schema_version
        )
        .into());
    }
    Ok(catalog)
}

fn save_profiles(path: &Path, catalog: &ProfileCatalog) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_string_pretty(catalog)? + "\n")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_catalog_round_trip_contains_only_credential_reference() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("models.json");
        let reference = CredentialRef::new("deepseek_main").unwrap();
        let catalog = ProfileCatalog {
            schema_version: 1,
            profiles: vec![
                ModelProfileConfig::new(
                    "deepseek",
                    "https://api.example.invalid/v1",
                    "model-id",
                    Some(reference),
                    60,
                )
                .unwrap(),
            ],
        };
        save_profiles(&path, &catalog).unwrap();
        let stored = fs::read_to_string(&path).unwrap();
        assert!(stored.contains("deepseek_main"));
        assert!(!stored.contains("api_key"));
        let loaded = load_profiles(&path).unwrap();
        assert_eq!(loaded.profiles, catalog.profiles);
    }

    #[test]
    fn search_accepts_repeatable_metadata_filters() {
        let cli = Cli::try_parse_from([
            "lawkb",
            "search",
            "notice period",
            "--jurisdiction",
            "CN",
            "--source-id",
            "china-laws",
            "--kind",
            "regulation",
            "--tag",
            "cn",
            "--tag",
            "national",
            "--exclude-tag",
            "us",
            "--exclude-tag",
            "california",
        ])
        .unwrap();
        match cli.command {
            Command::Search {
                jurisdiction,
                source_id,
                kind,
                include_tags,
                exclude_tags,
                ..
            } => {
                assert_eq!(jurisdiction.as_deref(), Some("CN"));
                assert_eq!(source_id.as_deref(), Some("china-laws"));
                assert!(matches!(kind, Some(SourceKindArg::Regulation)));
                assert_eq!(include_tags, vec!["cn".to_owned(), "national".to_owned()]);
                assert_eq!(exclude_tags, vec!["us".to_owned(), "california".to_owned()]);
            }
            _ => panic!("expected search command"),
        }
    }
}
