#![cfg_attr(not(feature = "gpui-ui"), allow(dead_code))]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::thread;

use lawkb_app::tuning::DesktopAnswerPreview;
use lawkb_app::{
    AnswerError, AnswerEvent, AuthorityFilter, AuthorityStatus, BackupOutcome, BlockRevisionId,
    CleanupReport, ConsentGrant, GenerationId, ImportOutcome, KbApp, MaintenanceSnapshot,
    ModelProfile, NewDocument, Note, NoteId, RecoveryReport, RestoreOutcome, SearchFilters,
    SearchOutcome, SearchRequest, SourceKind, StoredBlock,
};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

#[derive(Debug)]
pub enum Command {
    Open {
        path: PathBuf,
        embedding_pack: Option<PathBuf>,
    },
    Import {
        path: PathBuf,
    },
    Backup {
        parent: PathBuf,
    },
    Restore {
        backup_dir: PathBuf,
        parent: PathBuf,
        embedding_pack: Option<PathBuf>,
    },
    Rebuild,
    RefreshMaintenance,
    RecoverGenerations,
    CleanupRetired,
    Search {
        limit: Option<usize>,
        request_id: u64,
        scope: SearchRequest,
    },
    PrepareAnswer {
        request_id: u64,
        scope: SearchRequest,
        expected_snapshot: String,
        endpoint: String,
        model: String,
    },
    Show {
        block_id: BlockRevisionId,
        expected_version: lawkb_app::LegalVersionId,
    },
    LoadReviewNotes,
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
        preview: DesktopAnswerPreview,
        consent: bool,
        cancelled: tokio::sync::watch::Receiver<bool>,
    },
}

#[derive(Debug)]
pub enum WorkerEvent {
    TuningReady(lawkb_app::tuning::RequestInfo),
    RequestBound {
        request_id: u64,
        answer: bool,
        info: lawkb_app::tuning::RequestInfo,
    },
    SavedWorkspace(PathBuf),
    SavedWorkspaceUnavailable(String),
    PreferenceWarning(&'static str),
    Opened {
        path: PathBuf,
        embedding_pack: Option<PathBuf>,
        embedding_identity: String,
        active_generation: bool,
        rebuild_required: bool,
        maintenance: Option<MaintenanceSnapshot>,
    },
    Imported {
        outcome: ImportOutcome,
        generation: GenerationId,
        maintenance: Option<MaintenanceSnapshot>,
    },
    BackupCreated {
        backup_dir: PathBuf,
        database_sha256: String,
        database_size: u64,
        object_count: usize,
    },
    Restored {
        backup_dir: PathBuf,
        restored_dir: PathBuf,
        objects_restored: usize,
        generation: GenerationId,
        embedding_pack: Option<PathBuf>,
        embedding_identity: String,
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
    AnswerPreview {
        request_id: u64,
        result: Result<DesktopAnswerPreview, String>,
    },
    Block {
        block: StoredBlock,
        notes: Vec<Note>,
        review_notes: Vec<Note>,
    },
    ReviewNotes(Vec<Note>),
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

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct SearchFilterDraft {
    pub jurisdiction: String,
    pub source_id: String,
    pub include_tags: String,
    pub exclude_tags: String,
}

pub(crate) fn build_search_filters(draft: &SearchFilterDraft) -> SearchFilters {
    let mut filters = SearchFilters::default();
    if let Some(value) = nonempty(draft.jurisdiction.trim()) {
        filters = filters.with_jurisdiction(value);
    }
    if let Some(value) = nonempty(draft.source_id.trim()) {
        filters = filters.with_source_id(value);
    }
    for tag in split_tag_list(&draft.include_tags) {
        filters = filters.include_tag(tag);
    }
    for tag in split_tag_list(&draft.exclude_tags) {
        filters = filters.exclude_tag(tag);
    }
    filters
}

fn split_tag_list(input: &str) -> Vec<String> {
    input
        .split([',', ';', '\n'])
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn nonempty(value: &str) -> Option<&str> {
    (!value.is_empty()).then_some(value)
}

fn paths_match(left: &Path, right: &Path) -> bool {
    left == right
        || matches!(
            (left.canonicalize(), right.canonicalize()),
            (Ok(left), Ok(right)) if left == right
        )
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
    let mut active_path: Option<PathBuf> = None;
    let mut preferences = crate::preferences::user_directory()
        .and_then(|dir| crate::preferences::DesktopPreferences::load(&dir));
    match &preferences {
        Ok(prefs) => {
            if let Some(path) = prefs.workspace() {
                let _ = events.send(WorkerEvent::SavedWorkspace(path.to_owned()));
                let event = reopen_workspace(path, &mut app, &mut active_path, &runtime, events);
                let opened = matches!(event, WorkerEvent::Opened { .. });
                if events.send(event).is_err() {
                    return;
                }
                if opened {
                    send_tuning_status(app.as_ref(), events);
                }
            }
        }
        Err(_) => {
            let _ = events.send(WorkerEvent::PreferenceWarning(
                "无法读取桌面偏好，已保留原文件。本次可手动打开工作区。",
            ));
        }
    }
    while let Ok(command) = commands.recv() {
        let Some(event) = handle_command(command, &mut app, &mut active_path, &runtime, events)
        else {
            continue;
        };
        let opened = matches!(
            event,
            WorkerEvent::Opened { .. } | WorkerEvent::Restored { .. }
        );
        let save_failed = match &event {
            WorkerEvent::Opened { path, .. }
            | WorkerEvent::Restored {
                restored_dir: path, ..
            } => preferences
                .as_mut()
                .map_or(true, |prefs| prefs.remember(path).is_err()),
            _ => false,
        };
        if events.send(event).is_err() {
            break;
        }
        if opened {
            send_tuning_status(app.as_ref(), events);
        }
        if save_failed {
            let _ = events.send(WorkerEvent::PreferenceWarning(
                "工作区已打开，但目录未能保存。请检查配置文件是否已变更或不可写。",
            ));
        }
    }
}

fn bind_request(
    app: &KbApp,
    limit: Option<usize>,
) -> Result<lawkb_app::tuning::RequestSnapshot<'_>, String> {
    let dir = crate::preferences::user_directory().map_err(|_| "无法访问用户配置目录")?;
    crate::preferences::TuningFile::request(&dir, app, limit)
        .map_err(|_| "无法读取或校验调优配置，请检查 tuning.user.json 和当前策略。".to_owned())
}
fn send_tuning_status(
    app: Option<&KbApp>,
    events: &tokio::sync::mpsc::UnboundedSender<WorkerEvent>,
) {
    if let Some(app) = app {
        let event = match bind_request(app, None) {
            Ok(snapshot) => WorkerEvent::TuningReady(snapshot.info().clone()),
            Err(_) => WorkerEvent::PreferenceWarning(
                "调优配置不可用，请检查 tuning.user.json 和当前策略。",
            ),
        };
        let _ = events.send(event);
    }
}

fn reopen_workspace(
    path: &Path,
    app: &mut Option<KbApp>,
    active_path: &mut Option<PathBuf>,
    runtime: &tokio::runtime::Runtime,
    events: &tokio::sync::mpsc::UnboundedSender<WorkerEvent>,
) -> WorkerEvent {
    // Manual open can initialize a new library. Never do that for a stale preference.
    if path.join("library.sqlite3").is_file() {
        match handle_command(
            Command::Open {
                path: path.to_owned(),
                embedding_pack: None,
            },
            app,
            active_path,
            runtime,
            events,
        ) {
            Some(event @ WorkerEvent::Opened { .. }) => return event,
            Some(WorkerEvent::Failed { message, .. }) => {
                // Do not misreport an existing but locked library or a missing
                // product resource as a disconnected storage device.
                return WorkerEvent::SavedWorkspaceUnavailable(format!(
                    "上次的工作区无法打开，原路径已保留。请按以下原因处理后在设置中重试：{message}"
                ));
            }
            _ => {}
        }
    }
    let detail = match std::fs::metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            "找不到保存的目录。请检查移动磁盘是否已连接，或选择其他目录。".to_owned()
        }
        Err(error) => format!("无法读取保存的目录。请检查连接与读取权限。原始诊断：{error}"),
        Ok(metadata) if !metadata.is_dir() => "保存的位置不是目录。请选择原工作区目录。".to_owned(),
        Ok(_) => "未能访问此目录中的资料库文件。请检查目录、文件和读取权限。".to_owned(),
    };
    WorkerEvent::SavedWorkspaceUnavailable(format!("{detail}上次保存的位置已保留。"))
}

fn handle_command(
    command: Command,
    app: &mut Option<KbApp>,
    active_path: &mut Option<PathBuf>,
    runtime: &tokio::runtime::Runtime,
    events: &tokio::sync::mpsc::UnboundedSender<WorkerEvent>,
) -> Option<WorkerEvent> {
    match command {
        Command::Open {
            path,
            embedding_pack,
        } => {
            let same_workspace = app.is_some()
                && active_path
                    .as_deref()
                    .is_some_and(|active| paths_match(active, &path));
            let opened = if same_workspace {
                app.as_mut()
                    .expect("checked above")
                    .configure_embedding_pack(embedding_pack.as_deref())
                    .map_err(|error| error.to_string())
            } else {
                install_workspace(app, &path, embedding_pack.as_deref())
            };
            match opened {
                Ok(()) => {
                    if !same_workspace {
                        *active_path = Some(path.clone());
                    }
                    let embedding_pack = effective_embedding_pack(embedding_pack);
                    let opened = app.as_ref().expect("workspace was installed above");
                    let embedding_identity = opened.configured_embedding_identity();
                    let active_generation = opened.index_status().ok().flatten().is_some();
                    let rebuild_required = embedding_rebuild_required(opened);
                    let maintenance = opened.maintenance_snapshot().ok();
                    Some(WorkerEvent::Opened {
                        path,
                        embedding_pack,
                        embedding_identity,
                        active_generation,
                        rebuild_required,
                        maintenance,
                    })
                }
                // Keep the current session/search visible if the new pack fails.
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
        Command::Backup { parent } => match app.as_ref() {
            None => Some(failure(None, "open a workspace first")),
            Some(app) => match create_desktop_backup(app, &parent) {
                Ok(outcome) => Some(WorkerEvent::BackupCreated {
                    backup_dir: outcome.backup_dir,
                    database_sha256: outcome.manifest.database_sha256,
                    database_size: outcome.manifest.database_size,
                    object_count: outcome.manifest.objects.len(),
                }),
                Err(error) => Some(failure(None, error)),
            },
        },
        Command::Restore {
            backup_dir,
            parent,
            embedding_pack,
        } => match restore_desktop_workspace(
            app,
            active_path,
            &backup_dir,
            &parent,
            embedding_pack.as_deref(),
            runtime,
        ) {
            Ok((outcome, generation, embedding_identity, maintenance)) => {
                Some(WorkerEvent::Restored {
                    backup_dir,
                    restored_dir: outcome.root,
                    objects_restored: outcome.objects_restored,
                    generation,
                    embedding_pack: effective_embedding_pack(embedding_pack),
                    embedding_identity,
                    maintenance,
                })
            }
            Err(error) => Some(failure(None, error)),
        },
        Command::Rebuild => match app.as_mut() {
            None => Some(failure(None, "open a workspace first")),
            Some(app) => match runtime.block_on(app.rebuild_index()) {
                Ok(generation) => Some(WorkerEvent::Indexed {
                    generation,
                    maintenance: app.maintenance_snapshot().ok(),
                }),
                Err(error) => Some(failure(None, index_rebuild_error(error.to_string()))),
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
        Command::Search {
            limit,
            request_id,
            scope,
        } => match app.as_ref() {
            None => Some(failure(Some(request_id), "open a workspace first")),
            Some(app) => {
                let snapshot = match bind_request(app, limit) {
                    Ok(snapshot) => snapshot,
                    Err(error) => return Some(failure(Some(request_id), error)),
                };
                let _ = events.send(WorkerEvent::RequestBound {
                    request_id,
                    answer: false,
                    info: snapshot.info().clone(),
                });
                match runtime.block_on(snapshot.search(scope)) {
                    Ok(outcome) => Some(WorkerEvent::Search {
                        request_id,
                        outcome,
                    }),
                    Err(error) => Some(failure(Some(request_id), error)),
                }
            }
        },
        Command::PrepareAnswer {
            request_id,
            scope,
            expected_snapshot,
            endpoint,
            model,
        } => {
            let result = (|| {
                let app = app.as_ref().ok_or("open a workspace first")?;
                let snapshot = bind_request(app, Some(scope.limit))?;
                if snapshot.info().fingerprint != expected_snapshot {
                    return Err("检索配置或模型已变化，请重新检索后预览".into());
                }
                let profile =
                    ModelProfile::new(&endpoint, &model, None, 60).map_err(|e| e.to_string())?;
                runtime
                    .block_on(snapshot.prepare_scoped_answer(scope, &profile))
                    .map_err(|e| e.to_string())
            })();
            Some(WorkerEvent::AnswerPreview { request_id, result })
        }
        Command::LoadReviewNotes => match app.as_ref() {
            None => Some(failure(None, "open a workspace first")),
            Some(app) => Some(match app.review_notes() {
                Ok(notes) => WorkerEvent::ReviewNotes(notes),
                Err(error) => failure(None, error),
            }),
        },
        Command::Show {
            block_id,
            expected_version,
        } => match app.as_ref() {
            None => Some(failure(None, "open a workspace first")),
            Some(app) => match app.show(block_id) {
                Ok(Some(block))
                    if block.block_id == block_id && block.version_id == expected_version =>
                {
                    let notes = app.notes_for_block(block_id).unwrap_or_default();
                    let review_notes = app.review_notes().unwrap_or_default();
                    Some(WorkerEvent::Block {
                        block,
                        notes,
                        review_notes,
                    })
                }
                Ok(Some(_) | None) => Some(failure(
                    None,
                    "原文引用的块或版本已不可用，请重新检索核对；没有替换为其他修订。",
                )),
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
            preview,
            consent,
            cancelled,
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
                    preview,
                    consent,
                    cancelled,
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
    preview: DesktopAnswerPreview,
    consent: bool,
    cancelled: tokio::sync::watch::Receiver<bool>,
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
    if *command.cancelled.borrow() || command.cancelled.has_changed().is_err() {
        send_failed("已停止生成".into());
        return;
    }
    if !command.consent {
        send_failed("explicit consent is required before sending evidence".into());
        return;
    }
    if command.preview.scope.query.trim().is_empty() {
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
    let snapshot = match bind_request(app, Some(command.preview.bound_result_limit)) {
        Ok(snapshot) => snapshot,
        Err(message) => {
            send_failed(message);
            return;
        }
    };
    let _ = events.send(WorkerEvent::RequestBound {
        request_id,
        answer: true,
        info: snapshot.answer_info(&consent),
    });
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
    let answer =
        snapshot.answer_preview_with_profile(command.preview, &consent, profile, answer_tx);
    let result = runtime.block_on(await_answer_or_cancel(command.cancelled, async {
        tokio::join!(answer, forward).0
    }));
    let Some(result) = result else {
        send_failed("已停止生成；本地证据仍可核验".into());
        return;
    };
    if let Err(error) = result {
        let message = match error {
            AnswerError::ReceiverClosed => "desktop event receiver closed".into(),
            other => other.to_string(),
        };
        send_failed(message);
    }
}

async fn await_answer_or_cancel<T>(
    mut cancelled: tokio::sync::watch::Receiver<bool>,
    work: impl std::future::Future<Output = T>,
) -> Option<T> {
    tokio::select! {
        biased;
        _=cancelled.wait_for(|value|*value)=>None,
        completed=work=>Some(completed),
    }
}

fn create_desktop_backup(app: &KbApp, parent: &Path) -> Result<BackupOutcome, String> {
    let destination = unique_child_directory(parent, "lawkb-backup")?;
    app.create_backup(&destination)
        .map_err(|error| error.to_string())
}

fn restore_desktop_workspace(
    app: &mut Option<KbApp>,
    active_path: &mut Option<PathBuf>,
    backup_dir: &Path,
    parent: &Path,
    embedding_pack: Option<&Path>,
    runtime: &tokio::runtime::Runtime,
) -> Result<
    (
        RestoreOutcome,
        GenerationId,
        String,
        Option<MaintenanceSnapshot>,
    ),
    String,
> {
    if !backup_dir.is_dir() {
        return Err(format!(
            "backup directory does not exist or is not a directory: {}",
            backup_dir.display()
        ));
    }
    let canonical_parent = fs::canonicalize(parent)
        .map_err(|error| format!("restore parent directory is invalid: {error}"))?;
    if let Some(active) = active_path.as_deref()
        && let Ok(active) = fs::canonicalize(active)
        && canonical_parent.starts_with(&active)
    {
        return Err("restore parent must be outside the currently active workspace".into());
    }
    let parent = user_facing_path(canonical_parent);
    let destination = unique_child_directory(&parent, "lawkb-restored")?;
    let outcome =
        KbApp::restore_backup(backup_dir, &destination).map_err(|error| error.to_string())?;
    let mut restored = open_workspace(&destination, embedding_pack)?;
    let generation = runtime
        .block_on(restored.rebuild_index())
        .map_err(|error| error.to_string())?;
    let embedding_identity = restored.configured_embedding_identity();
    let maintenance = restored.maintenance_snapshot().ok();
    *active_path = Some(destination);
    *app = Some(restored);
    Ok((outcome, generation, embedding_identity, maintenance))
}

fn user_facing_path(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(text) = path.to_str() {
            if let Some(path) = text.strip_prefix(r"\\?\UNC\") {
                return PathBuf::from(format!(r"\\{path}"));
            }
            if let Some(path) = text.strip_prefix(r"\\?\") {
                return PathBuf::from(path);
            }
        }
    }
    path
}

fn unique_child_directory(parent: &Path, prefix: &str) -> Result<PathBuf, String> {
    let metadata = fs::metadata(parent)
        .map_err(|error| format!("parent directory is unavailable: {error}"))?;
    if !metadata.is_dir() {
        return Err(format!(
            "parent path is not a directory: {}",
            parent.display()
        ));
    }
    let timestamp = time::OffsetDateTime::now_utc().unix_timestamp();
    for suffix in 0..1000 {
        let name = if suffix == 0 {
            format!("{prefix}-{timestamp}")
        } else {
            format!("{prefix}-{timestamp}-{suffix}")
        };
        let candidate = parent.join(name);
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err("could not allocate a new output directory".into())
}

fn open_workspace(path: &Path, embedding_pack: Option<&Path>) -> Result<KbApp, String> {
    match embedding_pack {
        Some(pack) => KbApp::open_with_embedding_pack(path, pack),
        None => KbApp::open(path),
    }
    .map_err(|error| error.to_string())
}

fn install_workspace(
    slot: &mut Option<KbApp>,
    path: &Path,
    embedding_pack: Option<&Path>,
) -> Result<(), String> {
    let opened = open_workspace(path, embedding_pack)?;
    *slot = Some(opened);
    Ok(())
}

fn effective_embedding_pack(explicit: Option<PathBuf>) -> Option<PathBuf> {
    explicit
        .filter(|path| !path.as_os_str().is_empty())
        .or_else(|| {
            std::env::var_os("LAWKB_EMBEDDING_PACK")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        })
}

fn embedding_rebuild_required(app: &KbApp) -> bool {
    let active = app.index_status().ok().flatten();
    embedding_matches(
        active.as_ref(),
        &app.configured_embedding_identity(),
        &app.configured_tokenizer_fingerprint(),
    )
    .is_some_and(|matches| !matches)
}

fn embedding_matches(
    active: Option<&lawkb_app::GenerationInfo>,
    configured_identity: &str,
    configured_tokenizer: &str,
) -> Option<bool> {
    active.map(|generation| {
        generation.embedding_fingerprint == configured_identity
            && generation.tokenizer_fingerprint == configured_tokenizer
    })
}

pub(crate) fn search_request(query: String, filters: SearchFilters, limit: usize) -> SearchRequest {
    SearchRequest::new(query, limit, time::OffsetDateTime::now_utc().date())
        .with_authority_filter(AuthorityFilter::IncludeAll)
        .with_filters(filters)
}

/// Preserve the backend diagnosis; only add a Windows path hint when the
/// failure includes an over-limit Lance destination and a relevant OS error.
fn index_rebuild_error(error: String) -> String {
    if cfg!(windows)
        && (error.contains("(os error 3)") || error.contains("(os error 206)"))
        && error
            .split_once("failed to persist temp file to ")
            .and_then(|(_, rest)| rest.split_once(": "))
            .is_some_and(|(path, _)| path.encode_utf16().count() >= 260)
    {
        format!(
            "Windows 索引路径可能过长。请备份后将工作区恢复到较短的本地目录再重建索引。原始错误：{error}"
        )
    } else {
        error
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
        jurisdiction: None,
        tags: Vec::new(),
    };
    let outcome = app.import(&document).map_err(|error| error.to_string())?;
    let generation = runtime.block_on(app.rebuild_index()).map_err(|error| {
        format!(
            "资料已入库，但索引重建失败。修复问题后重建索引即可，无需重复导入。{}",
            index_rebuild_error(error.to_string())
        )
    })?;
    Ok((outcome, generation))
}

#[allow(clippy::needless_pass_by_value)]
fn failure(request_id: Option<u64>, error: impl ToString) -> WorkerEvent {
    WorkerEvent::Failed {
        request_id,
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn stale_workspace_never_initializes_an_empty_library() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        for path in [dir.path().join("missing"), dir.path().to_owned()] {
            let event = super::reopen_workspace(&path, &mut None, &mut None, &runtime, &tx);
            let WorkerEvent::SavedWorkspaceUnavailable(reason) = event else {
                panic!("expected a saved workspace diagnostic");
            };
            assert!(reason.contains("保存的位置已保留"));
            assert!(reason.contains(if path == dir.path() {
                "资料库文件"
            } else {
                "找不到保存的目录"
            }));
            assert!(!path.join("library.sqlite3").exists());
        }
        assert!(dir.path().read_dir().unwrap().next().is_none());
    }

    #[test]
    fn saved_workspace_lock_failure_preserves_the_actual_diagnosis_and_can_retry() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let owner = KbApp::open(dir.path()).unwrap();
        let mut app = None;
        let mut active = None;
        let event = super::reopen_workspace(dir.path(), &mut app, &mut active, &runtime, &tx);
        let WorkerEvent::SavedWorkspaceUnavailable(message) = event else {
            panic!("Expected saved workspace lock conflict");
        };
        assert!(message.contains("原路径已保留"));
        assert!(message.contains("another writer"), "{message}");
        assert!(app.is_none() && active.is_none());
        assert!(dir.path().join("library.sqlite3").is_file());
        drop(owner);
        let retried = super::reopen_workspace(dir.path(), &mut app, &mut active, &runtime, &tx);
        assert!(matches!(retried, WorkerEvent::Opened { .. }));
        assert!(app.is_some() && active.as_deref() == Some(dir.path()));
    }

    use super::*;
    use lawkb_app::{GenerationInfo, GenerationStatus};

    #[tokio::test]
    async fn cancelled_generation_future_is_dropped_and_pre_cancelled_work_is_not_polled() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        struct MarkDropped(Arc<AtomicBool>);
        impl Drop for MarkDropped {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let (cancel, receiver) = tokio::sync::watch::channel(false);
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let dropped = Arc::new(AtomicBool::new(false));
        let guard = dropped.clone();
        let job = async move {
            let _tracked = MarkDropped(guard);
            let _ = started_tx.send(());
            std::future::pending::<()>().await;
        };
        let signal = async {
            started_rx.await.unwrap();
            cancel.send(true).unwrap();
        };
        let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            tokio::join!(await_answer_or_cancel(receiver, job), signal)
        })
        .await
        .unwrap();
        assert!(result.is_none() && dropped.load(Ordering::SeqCst));
        let (_sender, receiver) = tokio::sync::watch::channel(true);
        assert!(
            await_answer_or_cancel(receiver, async {
                panic!("pre-cancelled work was polled");
            })
            .await
            .is_none()
        );
    }

    #[test]
    fn citation_version_mismatch_is_rejected_instead_of_opening_another_revision() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut app = None;
        install_workspace(&mut app, dir.path(), None).unwrap();
        let doc = dir.path().join("sample.md");
        fs::write(&doc, "第一条 劳动合同解除应当支付补偿。").unwrap();
        import_markdown(app.as_mut().unwrap(), &doc, &runtime).unwrap();
        let found = runtime
            .block_on(app.as_ref().unwrap().search_now("劳动合同解除", 5))
            .unwrap();
        let hit = &found.hits[0];
        let (events, _) = unbounded_channel();
        let mut active = Some(dir.path().to_owned());
        let wrong = "00000000-0000-0000-0000-000000000001".parse().unwrap();
        let rejected = handle_command(
            Command::Show {
                block_id: hit.block_id,
                expected_version: wrong,
            },
            &mut app,
            &mut active,
            &runtime,
            &events,
        )
        .unwrap();
        assert!(matches!(rejected, WorkerEvent::Failed { .. }));
        let accepted = handle_command(
            Command::Show {
                block_id: hit.block_id,
                expected_version: hit.version_id,
            },
            &mut app,
            &mut active,
            &runtime,
            &events,
        )
        .unwrap();
        assert!(
            matches!(accepted,WorkerEvent::Block{block,..} if block.version_id==hit.version_id&&block.block_id==hit.block_id)
        );
    }

    #[test]
    fn desktop_limit_applies_to_the_next_search_without_losing_scope() {
        let filters = SearchFilters {
            jurisdiction: Some("cn".into()),
            ..SearchFilters::default()
        };
        let first = search_request("first".into(), filters.clone(), 10);
        for (requested, expected) in [(1, 1), (11, 11), (100, 100), (101, 100)] {
            let next = search_request("next".into(), filters.clone(), requested);
            assert_eq!(next.limit, expected);
            assert_eq!(next.filters.jurisdiction.as_deref(), Some("cn"));
            assert_eq!(next.authority_filter, AuthorityFilter::IncludeAll);
        }
        assert_eq!(first.limit, 10);
    }

    #[test]
    fn builds_metadata_filters_from_desktop_inputs() {
        let filters = build_search_filters(&SearchFilterDraft {
            jurisdiction: " cn ".into(),
            source_id: " china-laws ".into(),
            include_tags: "cn, national; effective".into(),
            exclude_tags: "us\nforeign, ".into(),
        });
        assert_eq!(filters.jurisdiction.as_deref(), Some("cn"));
        assert_eq!(filters.source_id.as_deref(), Some("china-laws"));
        assert_eq!(filters.include_tags, ["cn", "national", "effective"]);
        assert_eq!(filters.exclude_tags, ["us", "foreign"]);
    }

    #[test]
    fn invalid_embedding_pack_keeps_existing_workspace_session() {
        let directory = tempfile::tempdir().unwrap();
        let mut slot = None;
        install_workspace(&mut slot, directory.path(), None).unwrap();
        assert!(slot.is_some());
        let app = slot.as_mut().unwrap();
        let before = app.configured_embedding_identity();

        let error = app
            .configure_embedding_pack(Some(Path::new("definitely-missing-embedding-pack")))
            .unwrap_err()
            .to_string();
        assert!(error.contains("embedding") || error.contains("manifest"));
        assert_eq!(app.configured_embedding_identity(), before);
        assert!(app.index_status().is_ok());
    }

    #[test]
    fn backup_and_restore_create_new_dirs_rebuild_and_switch_sessions() {
        let directory = tempfile::tempdir().unwrap();
        let workspace = directory.path().join("workspace");
        let backup_parent = directory.path().join("backups");
        let restore_parent = directory.path().join("restore");
        fs::create_dir_all(&backup_parent).unwrap();
        fs::create_dir_all(&restore_parent).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let mut app = None;
        install_workspace(&mut app, &workspace, None).unwrap();
        let document = directory.path().join("contract.md");
        fs::write(
            &document,
            "第一条 劳动合同解除\n用人单位应当依法支付经济补偿。\n",
        )
        .unwrap();
        import_markdown(app.as_mut().unwrap(), &document, &runtime).unwrap();
        let mut active_path = Some(workspace.clone());

        let backup = create_desktop_backup(app.as_ref().unwrap(), &backup_parent).unwrap();
        assert!(backup.backup_dir.starts_with(&backup_parent));
        assert!(backup.backup_dir.is_dir());
        assert_eq!(backup.manifest.database_sha256.len(), 64);
        assert_eq!(backup.manifest.objects.len(), 1);

        let (restore, generation, embedding, maintenance) = restore_desktop_workspace(
            &mut app,
            &mut active_path,
            &backup.backup_dir,
            &restore_parent,
            None,
            &runtime,
        )
        .unwrap();
        assert!(restore.needs_index_rebuild);
        assert_eq!(
            restore.root.parent(),
            Some(user_facing_path(fs::canonicalize(&restore_parent).unwrap()).as_path())
        );
        assert_ne!(restore.root, workspace);
        assert_ne!(restore.root, backup.backup_dir);
        assert_eq!(active_path.as_deref(), Some(restore.root.as_path()));
        assert!(generation.to_string().len() >= 32);
        assert!(embedding.contains("local-hash-char-ngram-v1"));
        assert!(maintenance.is_some());
        assert!(app.as_ref().unwrap().index_status().unwrap().is_some());
        let search = runtime
            .block_on(app.as_ref().unwrap().search_now("劳动合同解除", 5))
            .unwrap();
        assert_ne!(search.hits.len(), 0);
        assert!(
            workspace.is_dir(),
            "the original authority workspace is retained"
        );
    }

    #[cfg(windows)]
    #[test]
    fn long_drive_index_rebuilds_in_place_and_survives_reopen() {
        use std::os::windows::ffi::OsStrExt;
        let directory = tempfile::tempdir().unwrap();
        let mut root = directory.path().join("中文 案卷 #100%");
        for i in 0..5 {
            root.push(format!("{i}-{}", "a".repeat(60)));
        }
        assert!(root.as_os_str().encode_wide().count() > 260);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut app = None;
        install_workspace(&mut app, &root, None).unwrap();
        let document = directory.path().join("sample.md");
        fs::write(&document, "第一条 合成资料劳动合同解除经济补偿。").unwrap();
        import_markdown(app.as_mut().unwrap(), &document, &runtime).unwrap();
        runtime
            .block_on(app.as_mut().unwrap().rebuild_index())
            .unwrap();
        drop(app.take());
        assert!(
            fs::read_dir(root.join("index/lancedb"))
                .unwrap()
                .any(|entry| {
                    entry
                        .unwrap()
                        .path()
                        .extension()
                        .is_some_and(|ext| ext == "lance")
                })
        );
        install_workspace(&mut app, &root, None).unwrap();
        let search = runtime
            .block_on(app.as_ref().unwrap().search_now("劳动合同解除", 5))
            .unwrap();
        assert_eq!(search.hits.len(), 1);
        assert_eq!(
            app.as_ref()
                .unwrap()
                .maintenance_snapshot()
                .unwrap()
                .index
                .pending_items,
            0
        );
    }

    #[cfg(windows)]
    #[test]
    fn desktop_workspace_remains_usable_beyond_legacy_max_path() {
        use std::os::windows::ffi::OsStrExt;
        let directory = tempfile::tempdir().unwrap();
        let mut workspace = directory.path().join("long-workspace");
        for i in 0..5 {
            workspace.push(format!("level-{i}-{}", "a".repeat(60)));
        }
        assert!(workspace.as_os_str().encode_wide().count() > 260);

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut app = None;
        install_workspace(&mut app, &workspace, None).unwrap();
        let document = directory.path().join("contract.md");
        fs::write(&document, "第一条 劳动合同解除应当支付经济补偿。\n").unwrap();
        let imported = import_markdown(app.as_mut().unwrap(), &document, &runtime);

        let mut preferences =
            crate::preferences::DesktopPreferences::load(&directory.path().join("preferences"))
                .unwrap();
        preferences.remember(&workspace).unwrap();
        drop(app.take());
        let saved =
            crate::preferences::DesktopPreferences::load(&directory.path().join("preferences"))
                .unwrap();
        let reopened = saved.workspace().unwrap();
        assert_eq!(reopened, workspace.as_path());
        install_workspace(&mut app, reopened, None).unwrap();
        match imported {
            Ok(_) => {
                eprintln!("long-path regression: indexed the original workspace");
                let search = runtime
                    .block_on(app.as_ref().unwrap().search_now("劳动合同解除", 5))
                    .unwrap();
                assert_ne!(search.hits.len(), 0);
            }
            Err(error) => {
                // Some Windows environments support long paths and some do not.
                // Do not accept general I/O errors or mask an import regression.
                assert!(error.contains("资料已入库，但索引重建失败"), "{error}");
                assert!(error.contains("Windows 索引路径可能过长"), "{error}");
                assert!(error.contains("failed to persist temp file to "), "{error}");
                assert!(error.contains("(os error 3)") || error.contains("(os error 206)"));
                assert!(
                    app.as_ref()
                        .unwrap()
                        .maintenance_snapshot()
                        .unwrap()
                        .index
                        .pending_items
                        > 0
                );
                let backup_parent = directory.path().join("backups");
                let restore_parent = directory.path().join("restore");
                fs::create_dir_all(&backup_parent).unwrap();
                fs::create_dir_all(&restore_parent).unwrap();
                let backup = create_desktop_backup(app.as_ref().unwrap(), &backup_parent).unwrap();
                assert_eq!(backup.manifest.objects.len(), 1);
                let mut active_path = Some(workspace.clone());
                let (restored, _, _, _) = restore_desktop_workspace(
                    &mut app,
                    &mut active_path,
                    &backup.backup_dir,
                    &restore_parent,
                    None,
                    &runtime,
                )
                .unwrap();
                assert_ne!(workspace, restored.root);
                assert!(workspace.is_dir(), "original workspace is preserved");
                let search = runtime
                    .block_on(app.as_ref().unwrap().search_now("劳动合同解除", 5))
                    .unwrap();
                assert_ne!(search.hits.len(), 0);
                eprintln!(
                    "long-path regression: preserved original documents and queried a short-path restore"
                );
            }
        }
    }

    #[test]
    fn index_path_diagnostic_does_not_hide_other_errors() {
        let short = "failed to persist temp file to C:/docs/a.lance: (os error 3)".to_string();
        let unrelated = format!("failed to read file {}: (os error 3)", "a".repeat(300));
        let sharing = format!(
            "failed to persist temp file to C:/{}: (os error 32)",
            "a".repeat(300)
        );
        let long = format!(
            "failed to persist temp file to C:/{}: (os error 3)",
            "a".repeat(300)
        );
        for message in [short, unrelated, sharing] {
            assert_eq!(index_rebuild_error(message.clone()), message);
        }
        let reported = index_rebuild_error(long.clone());
        assert!(reported.ends_with(&long));
        assert_eq!(reported.contains("Windows 索引路径可能过长"), cfg!(windows));
    }

    #[test]
    fn restore_parent_inside_active_workspace_is_rejected_without_switching_session() {
        let directory = tempfile::tempdir().unwrap();
        let workspace = directory.path().join("workspace");
        let backup_parent = directory.path().join("backups");
        fs::create_dir_all(&backup_parent).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut app = None;
        install_workspace(&mut app, &workspace, None).unwrap();
        let backup = create_desktop_backup(app.as_ref().unwrap(), &backup_parent).unwrap();
        let mut active_path = Some(workspace.clone());
        let unsafe_parent = workspace.join("nested-restore");
        fs::create_dir_all(&unsafe_parent).unwrap();
        let error = restore_desktop_workspace(
            &mut app,
            &mut active_path,
            &backup.backup_dir,
            &unsafe_parent,
            None,
            &runtime,
        )
        .unwrap_err();
        assert!(error.contains("outside the currently active workspace"));
        assert_eq!(active_path.as_deref(), Some(workspace.as_path()));
        assert!(app.is_some());
    }

    #[test]
    fn embedding_mismatch_is_explicitly_detected() {
        let generation = GenerationInfo {
            id: "00000000-0000-0000-0000-000000000001".parse().unwrap(),
            status: GenerationStatus::Active,
            library_revision: 1,
            embedding_fingerprint: "local-hash-char-ngram-v1:256".into(),
            tokenizer_fingerprint: "ngram-v1".into(),
            lance_table: "passages_test".into(),
            lance_version: 1,
            expected_items: 1,
            last_error: None,
            updated_at: 0,
        };
        assert_eq!(
            embedding_matches(
                Some(&generation),
                "local-hash-char-ngram-v1:256",
                "ngram-v1"
            ),
            Some(true)
        );
        assert_eq!(
            embedding_matches(Some(&generation), "BGE:512", "bge-tokenizer"),
            Some(false)
        );
        assert_eq!(embedding_matches(None, "BGE:512", "bge-tokenizer"), None);
    }
}
