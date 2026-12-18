#![cfg_attr(not(feature = "gpui-ui"), allow(dead_code))]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::thread;

use lawkb_app::{
    AuthorityStatus, BlockRevisionId, GenerationId, ImportOutcome, KbApp, NewDocument,
    SearchOutcome, SourceKind, StoredBlock,
};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

#[derive(Debug)]
pub enum Command {
    Open { path: PathBuf },
    Import { path: PathBuf },
    Rebuild,
    Search { request_id: u64, query: String },
    Show { block_id: BlockRevisionId },
}

#[derive(Debug)]
pub enum WorkerEvent {
    Opened {
        path: PathBuf,
        active_generation: bool,
    },
    Imported {
        outcome: ImportOutcome,
        generation: GenerationId,
    },
    Indexed {
        generation: GenerationId,
    },
    Search {
        request_id: u64,
        outcome: SearchOutcome,
    },
    Block {
        block: StoredBlock,
    },
    Failed {
        request_id: Option<u64>,
        message: String,
    },
}

pub struct DesktopService {
    commands: Sender<Command>,
}

impl DesktopService {
    pub fn start() -> (Self, UnboundedReceiver<WorkerEvent>) {
        let (command_tx, command_rx) = mpsc::channel();
        let (event_tx, event_rx) = unbounded_channel();
        let spawn_result = thread::Builder::new()
            .name("lawkb-worker-host".into())
            .spawn(move || run_worker(&command_rx, &event_tx));
        if spawn_result.is_err() {
            let (event_tx, event_rx) = unbounded_channel();
            let _ = event_tx.send(WorkerEvent::Failed {
                request_id: None,
                message: "unable to start background application thread".into(),
            });
            return (
                Self {
                    commands: mpsc::channel().0,
                },
                event_rx,
            );
        }
        (
            Self {
                commands: command_tx,
            },
            event_rx,
        )
    }

    pub fn send(&self, command: Command) -> Result<(), String> {
        self.commands
            .send(command)
            .map_err(|_| "background application thread is unavailable".into())
    }
}

fn run_worker(
    commands: &mpsc::Receiver<Command>,
    events: &tokio::sync::mpsc::UnboundedSender<WorkerEvent>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            let _ = events.send(WorkerEvent::Failed {
                request_id: None,
                message: format!("unable to start async runtime: {error}"),
            });
            return;
        }
    };
    let mut app: Option<KbApp> = None;
    while let Ok(command) = commands.recv() {
        let event = handle_command(command, &mut app, &runtime);
        if events.send(event).is_err() {
            break;
        }
    }
}

fn handle_command(
    command: Command,
    app: &mut Option<KbApp>,
    runtime: &tokio::runtime::Runtime,
) -> WorkerEvent {
    match command {
        Command::Open { path } => {
            *app = None;
            match KbApp::open(&path) {
                Ok(opened) => {
                    let active_generation = opened.index_status().ok().flatten().is_some();
                    *app = Some(opened);
                    WorkerEvent::Opened {
                        path,
                        active_generation,
                    }
                }
                Err(error) => failure(None, error),
            }
        }
        Command::Import { path } => match app.as_mut() {
            None => failure(None, "open a workspace first"),
            Some(app) => match import_markdown(app, &path, runtime) {
                Ok((outcome, generation)) => WorkerEvent::Imported {
                    outcome,
                    generation,
                },
                Err(error) => failure(None, error),
            },
        },
        Command::Rebuild => match app.as_mut() {
            None => failure(None, "open a workspace first"),
            Some(app) => match runtime.block_on(app.rebuild_index()) {
                Ok(generation) => WorkerEvent::Indexed { generation },
                Err(error) => failure(None, error),
            },
        },
        Command::Search { request_id, query } => match app.as_ref() {
            None => failure(Some(request_id), "open a workspace first"),
            Some(app) => match runtime.block_on(app.search_now_all(&query, 10)) {
                Ok(outcome) => WorkerEvent::Search {
                    request_id,
                    outcome,
                },
                Err(error) => failure(Some(request_id), error),
            },
        },
        Command::Show { block_id } => match app.as_ref() {
            None => failure(None, "open a workspace first"),
            Some(app) => match app.show(block_id) {
                Ok(Some(block)) => WorkerEvent::Block { block },
                Ok(None) => failure(None, "block no longer exists"),
                Err(error) => failure(None, error),
            },
        },
    }
}

fn import_markdown(
    app: &mut KbApp,
    path: &Path,
    runtime: &tokio::runtime::Runtime,
) -> Result<(ImportOutcome, GenerationId), String> {
    let format = match path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("md" | "markdown") => "text/markdown",
        Some("txt") => "text/plain",
        _ => return Err("only .md, .markdown, and .txt files are supported".into()),
    };
    let text = fs::read_to_string(path).map_err(|error| format!("read failed: {error}"))?;
    if text.trim().is_empty() {
        return Err("the selected document is empty".into());
    }
    let title = path
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("Untitled document")
        .to_owned();
    let document = NewDocument {
        source_kind: SourceKind::PersonalDocument,
        title,
        text,
        source_id: "desktop-import".into(),
        external_version_id: None,
        source_url: None,
        format: format.into(),
        parser_version: "lawkb-text-parser-v1".into(),
        authority_status: AuthorityStatus::Unknown,
        effective_from: None,
        effective_to: None,
    };
    let outcome = app.import(&document).map_err(|error| error.to_string())?;
    let generation = runtime
        .block_on(app.rebuild_index())
        .map_err(|error| error.to_string())?;
    Ok((outcome, generation))
}

#[allow(clippy::needless_pass_by_value)]
fn failure(request_id: Option<u64>, error: impl ToString) -> WorkerEvent {
    WorkerEvent::Failed {
        request_id,
        message: error.to_string(),
    }
}
