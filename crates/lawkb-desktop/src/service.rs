#![cfg_attr(not(feature = "gpui-ui"), allow(dead_code))]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::thread;

use lawkb_app::{
    AnswerError, AnswerEvent, AnswerRequest, AuthorityStatus, BlockRevisionId, ChatBackend,
    ChatCompletionClient, CleanupReport, ConsentGrant, GenerationId, ImportOutcome, KbApp,
    MaintenanceSnapshot, ModelProfile, NewDocument, Note, NoteId, RecoveryReport, SearchOutcome,
    SourceKind, StoredBlock,
};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

#[derive(Debug)]
pub enum Command {
    Open {
        path: PathBuf,
    },
    Import {
        path: PathBuf,
    },
    Rebuild,
    RefreshMaintenance,
    RecoverGenerations,
    CleanupRetired,
    Search {
        request_id: u64,
        query: String,
    },
    Show {
        block_id: BlockRevisionId,
    },
    CreateNote {
        block_id: BlockRevisionId,
        body: String,
    },
    AppendNote {
        note_id: NoteId,
        body: String,
    },
    Ask {
        request_id: u64,
        endpoint: String,
        model: String,
        api_key_env: String,
        question: String,
        evidence_limit: usize,
        consent: bool,
    },
}

#[derive(Debug)]
pub enum WorkerEvent {
    Opened {
        path: PathBuf,
        active_generation: bool,
        maintenance: Option<MaintenanceSnapshot>,
    },
    Imported {
        outcome: ImportOutcome,
        generation: GenerationId,
        maintenance: Option<MaintenanceSnapshot>,
    },
    Indexed {
        generation: GenerationId,
        maintenance: Option<MaintenanceSnapshot>,
    },
    Maintenance {
        snapshot: Option<MaintenanceSnapshot>,
    },
    Recovered {
        report: RecoveryReport,
        maintenance: Option<MaintenanceSnapshot>,
    },
    Cleaned {
        report: CleanupReport,
        maintenance: Option<MaintenanceSnapshot>,
    },
    Search {
        request_id: u64,
        outcome: SearchOutcome,
    },
    Block {
        block: StoredBlock,
        notes: Vec<Note>,
        review_notes: Vec<Note>,
    },
    NoteSaved {
        note: Note,
        block_id: Option<BlockRevisionId>,
        notes: Vec<Note>,
        review_notes: Vec<Note>,
    },
    Answer {
        request_id: u64,
        event: AnswerEvent,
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
        if let Some(event) = handle_command(command, &mut app, &runtime, events)
            && events.send(event).is_err()
        {
            break;
        }
    }
}

fn handle_command(
    command: Command,
    app: &mut Option<KbApp>,
    runtime: &tokio::runtime::Runtime,
    events: &tokio::sync::mpsc::UnboundedSender<WorkerEvent>,
) -> Option<WorkerEvent> {
    match command {
        Command::Open { path } => {
            *app = None;
            match KbApp::open(&path) {
                Ok(opened) => {
                    let active_generation = opened.index_status().ok().flatten().is_some();
                    let maintenance = opened.maintenance_snapshot().ok();
                    *app = Some(opened);
                    Some(WorkerEvent::Opened {
                        path,
                        active_generation,
                        maintenance,
                    })
                }
                Err(error) => Some(failure(None, error)),
            }
        }
        Command::Import { path } => match app.as_mut() {
            None => Some(failure(None, "open a workspace first")),
            Some(app) => match import_markdown(app, &path, runtime) {
                Ok((outcome, generation)) => Some(WorkerEvent::Imported {
                    outcome,
                    generation,
                    maintenance: app.maintenance_snapshot().ok(),
                }),
                Err(error) => Some(failure(None, error)),
            },
        },
        Command::Rebuild => match app.as_mut() {
            None => Some(failure(None, "open a workspace first")),
            Some(app) => match runtime.block_on(app.rebuild_index()) {
                Ok(generation) => Some(WorkerEvent::Indexed {
                    generation,
                    maintenance: app.maintenance_snapshot().ok(),
                }),
                Err(error) => Some(failure(None, error)),
            },
        },
        Command::RefreshMaintenance => match app.as_ref() {
            None => Some(failure(None, "open a workspace first")),
            Some(app) => Some(WorkerEvent::Maintenance {
                snapshot: app.maintenance_snapshot().ok(),
            }),
        },
        Command::RecoverGenerations => match app.as_mut() {
            None => Some(failure(None, "open a workspace first")),
            Some(app) => match runtime.block_on(app.recover_generations()) {
                Ok(report) => Some(WorkerEvent::Recovered {
                    report,
                    maintenance: app.maintenance_snapshot().ok(),
                }),
                Err(error) => Some(failure(None, error)),
            },
        },
        Command::CleanupRetired => match app.as_ref() {
            None => Some(failure(None, "open a workspace first")),
            Some(app) => match runtime.block_on(app.cleanup_retired_generations()) {
                Ok(report) => Some(WorkerEvent::Cleaned {
                    report,
                    maintenance: app.maintenance_snapshot().ok(),
                }),
                Err(error) => Some(failure(None, error)),
            },
        },
        Command::Search { request_id, query } => match app.as_ref() {
            None => Some(failure(Some(request_id), "open a workspace first")),
            Some(app) => match runtime.block_on(app.search_now_all(&query, 10)) {
                Ok(outcome) => Some(WorkerEvent::Search {
                    request_id,
                    outcome,
                }),
                Err(error) => Some(failure(Some(request_id), error)),
            },
        },
        Command::Show { block_id } => match app.as_ref() {
            None => Some(failure(None, "open a workspace first")),
            Some(app) => match app.show(block_id) {
                Ok(Some(block)) => {
                    let notes = app.notes_for_block(block_id).unwrap_or_default();
                    let review_notes = app.review_notes().unwrap_or_default();
                    Some(WorkerEvent::Block {
                        block,
                        notes,
                        review_notes,
                    })
                }
                Ok(None) => Some(failure(None, "block no longer exists")),
                Err(error) => Some(failure(None, error)),
            },
        },
        Command::CreateNote { block_id, body } => match app.as_mut() {
            None => Some(failure(None, "open a workspace first")),
            Some(app) => match app.create_note_for_block(block_id, &body) {
                Ok(note) => {
                    let resolved = note.resolved_block_id;
                    Some(WorkerEvent::NoteSaved {
                        note,
                        block_id: resolved,
                        notes: resolved
                            .and_then(|id| app.notes_for_block(id).ok())
                            .unwrap_or_default(),
                        review_notes: app.review_notes().unwrap_or_default(),
                    })
                }
                Err(error) => Some(failure(None, error)),
            },
        },
        Command::AppendNote { note_id, body } => match app.as_mut() {
            None => Some(failure(None, "open a workspace first")),
            Some(app) => match app.append_note_revision(note_id, &body) {
                Ok(note) => {
                    let resolved = note.resolved_block_id;
                    Some(WorkerEvent::NoteSaved {
                        note,
                        block_id: resolved,
                        notes: resolved
                            .and_then(|id| app.notes_for_block(id).ok())
                            .unwrap_or_default(),
                        review_notes: app.review_notes().unwrap_or_default(),
                    })
                }
                Err(error) => Some(failure(None, error)),
            },
        },
        Command::Ask {
            request_id,
            endpoint,
            model,
            api_key_env,
            question,
            evidence_limit,
            consent,
        } => {
            let Some(app) = app.as_ref() else {
                let _ = events.send(WorkerEvent::Answer {
                    request_id,
                    event: AnswerEvent::Failed("open a workspace first".into()),
                });
                return None;
            };
            stream_answer(
                app,
                runtime,
                events,
                AnswerCommand {
                    request_id,
                    endpoint,
                    model,
                    api_key_env,
                    question,
                    evidence_limit,
                    consent,
                },
            );
            None
        }
    }
}

struct AnswerCommand {
    request_id: u64,
    endpoint: String,
    model: String,
    api_key_env: String,
    question: String,
    evidence_limit: usize,
    consent: bool,
}

fn stream_answer(
    app: &KbApp,
    runtime: &tokio::runtime::Runtime,
    events: &tokio::sync::mpsc::UnboundedSender<WorkerEvent>,
    command: AnswerCommand,
) {
    let request_id = command.request_id;
    let send_failed = |message: String| {
        let _ = events.send(WorkerEvent::Answer {
            request_id,
            event: AnswerEvent::Failed(message),
        });
    };
    if !command.consent {
        send_failed("explicit consent is required before sending evidence".into());
        return;
    }
    if command.question.trim().is_empty() {
        send_failed("enter a question for the model".into());
        return;
    }
    let api_key = match std::env::var(command.api_key_env.trim()) {
        Ok(value) if !value.trim().is_empty() => Some(value),
        Ok(_) | Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(_)) => {
            send_failed("the API key environment variable is not valid Unicode".into());
            return;
        }
    };
    let profile = match ModelProfile::new(&command.endpoint, &command.model, api_key, 60) {
        Ok(profile) => profile,
        Err(error) => {
            send_failed(error.to_string());
            return;
        }
    };
    let consent = ConsentGrant::grant(&profile);
    let backend = match ChatCompletionClient::new(profile) {
        Ok(backend) => backend,
        Err(error) => {
            send_failed(error.to_string());
            return;
        }
    };
    let request = AnswerRequest::new(command.question, command.evidence_limit);
    let (answer_tx, mut answer_rx) = unbounded_channel::<AnswerEvent>();
    let forward = async {
        while let Some(event) = answer_rx.recv().await {
            if events
                .send(WorkerEvent::Answer { request_id, event })
                .is_err()
            {
                break;
            }
        }
    };
    let answer = app.answer(request, &consent, &backend as &dyn ChatBackend, answer_tx);
    let (result, ()) = runtime.block_on(async { tokio::join!(answer, forward) });
    if let Err(error) = result {
        let message = match error {
            AnswerError::ReceiverClosed => "desktop event receiver closed".into(),
            other => other.to_string(),
        };
        send_failed(message);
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
        authority_status: AuthorityStatus::Effective,
        effective_from: Some(
            time::Date::from_calendar_date(1970, time::Month::January, 1)
                .expect("1970-01-01 is a valid date"),
        ),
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
