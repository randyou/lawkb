use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand, ValueEnum};
use lawkb_app::{
    AnswerEvent, AnswerRequest, AuthorityFilter, AuthorityStatus, ChatCompletionClient,
    ConsentGrant, KbApp, ModelProfile, NewDocument, RetrievalStrategy, SearchRequest, SourceKind,
};
use time::Date;
use time::format_description::well_known::Iso8601;

#[derive(Debug, Parser)]
#[command(name = "lawkb", version, about = "Offline legal knowledge base")]
struct Cli {
    #[arg(long, global = true, value_name = "DIR", default_value = ".")]
    workspace: PathBuf,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Initialize or open a local library.
    Init,
    /// Import a UTF-8 Markdown or plain-text document.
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
        /// First date on which this version applies, in YYYY-MM-DD form.
        #[arg(long)]
        effective_from: Option<String>,
        /// Last date on which this version applies, in YYYY-MM-DD form.
        #[arg(long)]
        effective_to: Option<String>,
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
        #[arg(long)]
        endpoint: String,
        #[arg(long)]
        model: String,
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
    /// Create or restore a consistent authority-only backup.
    Backup {
        #[command(subcommand)]
        command: BackupCommand,
    },
}

#[derive(Debug, Subcommand)]
enum IndexCommand {
    Status,
    Rebuild,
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
    let mut app = KbApp::open(&cli.workspace)?;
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
            effective_from,
            effective_to,
        } => {
            let format = format_for(&file)?;
            let text = fs::read_to_string(&file)?;
            let title = title.unwrap_or_else(|| default_title(&file));
            let document = NewDocument {
                source_kind: kind.into(),
                title,
                text,
                source_id,
                external_version_id,
                source_url,
                format,
                parser_version: "lawkb-text-parser-v1".into(),
                authority_status: status.into(),
                effective_from: effective_from.as_deref().map(parse_cli_date).transpose()?,
                effective_to: effective_to.as_deref().map(parse_cli_date).transpose()?,
            };
            let result = if inline_parser {
                app.import(&document)?
            } else {
                app.import_with_worker(&document)?
            };
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Command::Index { command } => match command {
            IndexCommand::Rebuild => {
                let generation = app.rebuild_index().await?;
                println!("{generation}");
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
        } => {
            let as_of = as_of
                .as_deref()
                .map(parse_cli_date)
                .transpose()?
                .unwrap_or_else(|| time::OffsetDateTime::now_utc().date());
            let request = SearchRequest::new(query, limit, as_of)
                .with_authority_filter(authority.into())
                .with_retrieval_strategy(retrieval.into());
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
            let api_key = std::env::var(&api_key_env)
                .ok()
                .filter(|value| !value.is_empty());
            let profile = ModelProfile::new(&endpoint, &model, api_key, timeout_seconds)?;
            let client = ChatCompletionClient::new(profile.clone())?;
            let consent = ConsentGrant::grant(client.profile());
            let (events_tx, mut events_rx) = tokio::sync::mpsc::unbounded_channel();
            let answer_future = app.answer(
                AnswerRequest::new(question, evidence_limit),
                &consent,
                &client,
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
        _ => Err("v0.1 CLI import currently accepts only .md and .txt files".into()),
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
