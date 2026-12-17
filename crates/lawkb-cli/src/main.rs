use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand, ValueEnum};
use lawkb_app::{AuthorityStatus, KbApp, NewDocument, SourceKind};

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
    },
    /// Show one authoritative block.
    Show {
        block_id: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum IndexCommand {
    Status,
    Rebuild,
    Verify,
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
            };
            let result = app.import(&document)?;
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
        } => {
            let outcome = app.search_now(&query, limit).await?;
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

fn print_search(outcome: &lawkb_app::SearchOutcome, explain: bool) {
    println!(
        "mode={:?} generation={} pending={}",
        outcome.mode,
        outcome
            .generation_id
            .map_or_else(|| "-".into(), |value| value.to_string()),
        outcome.pending_index
    );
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
