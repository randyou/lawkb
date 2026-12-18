//! Cross-process fault acceptance tests.
//!
//! The test binary re-executes itself with one exact test selected. Each helper
//! branch deliberately terminates without unwinding so filesystem locks,
//! SQLite leases, tasks, and generation rows are left behind by an abrupt
//! process exit, mirroring a crashed application process.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rusqlite::params;
use tempfile::TempDir;
use time::Date;

use crate::model::{
    AuthorityStatus, GenerationId, KbError, LegalVersionId, NewDocument, SearchRequest, SourceKind,
    TaskStatus,
};
use crate::retrieval::{EmbeddingModel, LocalHashEmbedding, build_table};
use crate::tasks::TaskKind;
use crate::workspace::Workspace;

const SCENARIO_ENV: &str = "LAWKB_FAULT_SCENARIO";
const ROOT_ENV: &str = "LAWKB_FAULT_ROOT";
const MARKER_ENV: &str = "LAWKB_FAULT_MARKER";
const RELEASE_ENV: &str = "LAWKB_FAULT_RELEASE";
const GENERATION_ENV: &str = "LAWKB_FAULT_GENERATION";
const VERSION_ENV: &str = "LAWKB_FAULT_VERSION";

const WAIT_LIMIT: Duration = Duration::from_secs(10);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

fn test_date(day: u8) -> Date {
    Date::from_calendar_date(2026, time::Month::December, day).unwrap()
}

fn document(text: &str, version: &str) -> NewDocument {
    NewDocument {
        source_kind: SourceKind::Regulation,
        title: "Fault Acceptance Law".into(),
        text: text.into(),
        source_id: "fault-acceptance".into(),
        external_version_id: Some(version.into()),
        source_url: None,
        format: "text/plain".into(),
        parser_version: "plain-v1".into(),
        authority_status: AuthorityStatus::Effective,
        effective_from: Date::from_calendar_date(2020, time::Month::January, 1).ok(),
        effective_to: None,
        jurisdiction: None,
        tags: Vec::new(),
    }
}

fn workspace_with_document() -> (TempDir, Workspace, LegalVersionId) {
    let directory = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open(directory.path()).unwrap();
    let outcome = workspace
        .import_document(&document(
            "第一条 合同解除\n用人单位应当支付经济补偿。\n\n第二条 通知\n解除前应当预留通知期间。",
            "v1",
        ))
        .unwrap();
    (directory, workspace, outcome.version_id)
}

fn generation_table_name(generation: GenerationId) -> String {
    format!("passages_{}", generation.to_string().replace('-', ""))
}

fn insert_building_generation(
    workspace: &Workspace,
    generation: GenerationId,
    expected_items: usize,
) -> crate::model::Result<()> {
    let model = LocalHashEmbedding::default();
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    workspace
        .connection
        .execute(
            "INSERT INTO index_generations(
                id, status, library_revision, embedding_fingerprint,
                tokenizer_fingerprint, rrf_config, lance_table,
                created_at, expected_items, updated_at
             ) VALUES(?1, 'building', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?7)",
            params![
                generation.to_string(),
                workspace.library_revision()?,
                format!("{}:{}", model.id(), model.dimension()),
                "fault-acceptance-tokenizer",
                "rrf:k=60",
                generation_table_name(generation),
                now,
                i64::try_from(expected_items).unwrap(),
            ],
        )
        .map_err(|error| KbError::Storage(error.to_string()))?;
    Ok(())
}

fn helper_command(scenario: &str, root: &Path) -> Command {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .arg("fault_acceptance::fault_helper_entry")
        .arg("--exact")
        .arg("--nocapture")
        .env(SCENARIO_ENV, scenario)
        .env(ROOT_ENV, root);
    command
}

fn run_helper(scenario: &str, root: &Path, marker: &Path) -> Output {
    helper_command(scenario, root)
        .env(MARKER_ENV, marker)
        .output()
        .unwrap()
}

fn wait_for_path(path: &Path) {
    let deadline = Instant::now() + WAIT_LIMIT;
    while !path.exists() {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for helper marker {}",
            path.display()
        );
        thread::sleep(POLL_INTERVAL);
    }
}

fn wait_for_child(mut child: Child) -> Output {
    let deadline = Instant::now() + WAIT_LIMIT;
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        assert!(Instant::now() < deadline, "helper process did not exit");
        thread::sleep(POLL_INTERVAL);
    }
}

fn assert_helper_exit(output: &Output, expected_code: i32) {
    assert_eq!(
        output.status.code(),
        Some(expected_code),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn read_marker(path: &Path) -> String {
    fs::read_to_string(path).unwrap().trim().to_owned()
}

#[test]
fn cross_process_writer_lock_rejects_peer_and_recovers_after_crash() {
    let directory = tempfile::tempdir().unwrap();
    let ready = directory.path().join("writer.ready");
    let release = directory.path().join("writer.release");

    let child = helper_command("hold-writer", directory.path())
        .env(MARKER_ENV, &ready)
        .env(RELEASE_ENV, &release)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    wait_for_path(&ready);

    assert!(matches!(
        Workspace::open(directory.path()),
        Err(KbError::WorkspaceBusy(_))
    ));

    fs::write(&release, b"release").unwrap();
    let output = wait_for_child(child);
    assert!(
        output.status.success(),
        "helper failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    drop(Workspace::open(directory.path()).unwrap());

    let crashed_marker = directory.path().join("writer.crashed");
    let output = run_helper("crash-writer", directory.path(), &crashed_marker);
    assert_helper_exit(&output, 17);
    assert_eq!(fs::read(&crashed_marker).unwrap(), b"open");

    drop(Workspace::open(directory.path()).unwrap());
}

#[test]
fn cross_process_crashed_running_task_is_requeued() {
    let directory = tempfile::tempdir().unwrap();
    drop(Workspace::open(directory.path()).unwrap());
    let marker = directory.path().join("task.id");

    let output = run_helper("crash-running-task", directory.path(), &marker);
    assert_helper_exit(&output, 23);
    let task_id = read_marker(&marker);

    let mut reopened = Workspace::open(directory.path()).unwrap();
    let interrupted = reopened.tasks().unwrap();
    assert_eq!(interrupted.len(), 1);
    assert_eq!(interrupted[0].id.to_string(), task_id);
    assert_eq!(interrupted[0].status, TaskStatus::Running);

    let report = reopened.recover_interrupted_tasks().unwrap();
    assert_eq!(
        report
            .requeued
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        vec![task_id.clone()]
    );
    let recovered = reopened.task(task_id.parse().unwrap()).unwrap().unwrap();
    assert_eq!(recovered.status, TaskStatus::Queued);
    assert!(recovered.error.as_deref().unwrap().contains("interrupted"));
    assert_eq!(
        reopened
            .enqueue_task(TaskKind::IndexBuild, "fault-cross-process-index")
            .unwrap()
            .id
            .to_string(),
        task_id
    );
}

#[tokio::test]
async fn cross_process_committed_table_is_promoted_once_after_crash() {
    let (directory, workspace, version_id) = workspace_with_document();
    drop(workspace);
    let marker = directory.path().join("generation.id");

    let output = helper_command("crash-after-table-commit", directory.path())
        .env(MARKER_ENV, &marker)
        .env(VERSION_ENV, version_id.to_string())
        .output()
        .unwrap();
    assert_helper_exit(&output, 41);
    let generation: GenerationId = read_marker(&marker).parse().unwrap();

    let mut reopened = Workspace::open(directory.path()).unwrap();
    assert!(reopened.active_generation().unwrap().is_none());
    let report = reopened.recover_generations().await.unwrap();
    assert_eq!(report.verified, vec![generation]);
    assert_eq!(report.activated, Some(generation));
    assert_eq!(
        reopened.active_generation().unwrap().unwrap().id,
        generation
    );

    let second = reopened.recover_generations().await.unwrap();
    assert_eq!(second.verified, Vec::<GenerationId>::new());
    assert!(second.activated.is_none());
    assert_eq!(second.recycled, Vec::<GenerationId>::new());

    let outcome = reopened
        .search_hybrid(
            &SearchRequest::new("合同解除 经济补偿", 5, test_date(19)),
            &LocalHashEmbedding::default(),
        )
        .await
        .unwrap();
    assert_ne!(outcome.hits.len(), 0);
    assert_eq!(reopened.blocks_for_version(version_id).unwrap().len(), 2);
}

#[tokio::test]
async fn cross_process_partial_or_missing_generation_never_replaces_active() {
    let (directory, mut workspace, version_id) = workspace_with_document();
    let active = GenerationId::new();
    workspace
        .rebuild_hybrid_generation(active, &LocalHashEmbedding::default())
        .await
        .unwrap();
    drop(workspace);

    for (scenario, exit_code) in [("crash-partial-table", 43), ("crash-building-row", 47)] {
        let marker = directory.path().join(format!("{scenario}.id"));
        let output = helper_command(scenario, directory.path())
            .env(MARKER_ENV, &marker)
            .env(VERSION_ENV, version_id.to_string())
            .output()
            .unwrap();
        assert_helper_exit(&output, exit_code);
        let candidate: GenerationId = read_marker(&marker).parse().unwrap();

        let mut reopened = Workspace::open(directory.path()).unwrap();
        let report = reopened.recover_generations().await.unwrap();
        assert_eq!(report.failed, vec![candidate]);
        assert_eq!(report.recycled, vec![candidate]);
        assert!(report.activated.is_none());
        assert_eq!(reopened.active_generation().unwrap().unwrap().id, active);
        drop(reopened);
    }
}

#[tokio::test]
async fn cross_process_crashed_reader_lease_pins_retired_then_expires() {
    let (directory, mut workspace, _) = workspace_with_document();
    let first = GenerationId::new();
    workspace
        .rebuild_hybrid_generation(first, &LocalHashEmbedding::default())
        .await
        .unwrap();
    drop(workspace);

    let marker = directory.path().join("lease.ready");
    let output = helper_command("crash-with-lease", directory.path())
        .env(MARKER_ENV, &marker)
        .env(GENERATION_ENV, first.to_string())
        .output()
        .unwrap();
    assert_helper_exit(&output, 53);
    assert_eq!(fs::read_to_string(&marker).unwrap(), first.to_string());

    let mut reopened = Workspace::open(directory.path()).unwrap();
    let expires_at: i64 = reopened
        .connection
        .query_row(
            "SELECT expires_at FROM generation_leases WHERE generation_id = ?1",
            [first.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    let second = GenerationId::new();
    reopened
        .rebuild_hybrid_generation(second, &LocalHashEmbedding::default())
        .await
        .unwrap();

    let pinned = reopened
        .sweep_retired_generations_at(expires_at - 1)
        .await
        .unwrap();
    assert_eq!(pinned.kept_by_lease, vec![first]);
    assert_eq!(pinned.recycled, Vec::<GenerationId>::new());
    assert_eq!(reopened.active_generation().unwrap().unwrap().id, second);

    let cleaned = reopened
        .sweep_retired_generations_at(expires_at + 1)
        .await
        .unwrap();
    assert_eq!(cleaned.recycled, vec![first]);
    assert_eq!(cleaned.kept_by_lease, Vec::<GenerationId>::new());
    assert_eq!(reopened.active_generation().unwrap().unwrap().id, second);
}

#[tokio::test]
async fn fault_helper_entry() {
    let Ok(scenario) = env::var(SCENARIO_ENV) else {
        return;
    };
    let root = PathBuf::from(env::var(ROOT_ENV).unwrap());
    let marker = PathBuf::from(env::var(MARKER_ENV).unwrap());

    match scenario.as_str() {
        "hold-writer" => {
            let workspace = Workspace::open(&root).unwrap();
            fs::write(&marker, b"open").unwrap();
            let release = PathBuf::from(env::var(RELEASE_ENV).unwrap());
            let deadline = Instant::now() + WAIT_LIMIT;
            while !release.exists() {
                assert!(Instant::now() < deadline, "release marker was not created");
                thread::sleep(POLL_INTERVAL);
            }
            drop(workspace);
        }
        "crash-writer" => {
            let workspace = Workspace::open(&root).unwrap();
            fs::write(&marker, b"open").unwrap();
            std::mem::forget(workspace);
            std::process::exit(17);
        }
        "crash-running-task" => {
            let mut workspace = Workspace::open(&root).unwrap();
            let task = workspace
                .enqueue_task(TaskKind::IndexBuild, "fault-cross-process-index")
                .unwrap();
            workspace.start_task(task.id).unwrap();
            fs::write(&marker, task.id.to_string()).unwrap();
            std::mem::forget(workspace);
            std::process::exit(23);
        }
        "crash-after-table-commit" | "crash-partial-table" | "crash-building-row" => {
            let workspace = Workspace::open(&root).unwrap();
            let version_id: LegalVersionId = env::var(VERSION_ENV).unwrap().parse().unwrap();
            let blocks = workspace.blocks_for_version(version_id).unwrap();
            assert!(blocks.len() >= 2);
            let generation = GenerationId::new();
            insert_building_generation(&workspace, generation, blocks.len()).unwrap();
            if scenario != "crash-building-row" {
                let indexed = if scenario == "crash-partial-table" {
                    &blocks[..blocks.len() - 1]
                } else {
                    blocks.as_slice()
                };
                build_table(
                    &workspace.root.join("index"),
                    &generation_table_name(generation),
                    indexed,
                    &LocalHashEmbedding::default(),
                )
                .await
                .unwrap();
            }
            fs::write(&marker, generation.to_string()).unwrap();
            std::mem::forget(workspace);
            let exit_code = match scenario.as_str() {
                "crash-after-table-commit" => 41,
                "crash-partial-table" => 43,
                "crash-building-row" => 47,
                _ => unreachable!(),
            };
            std::process::exit(exit_code);
        }
        "crash-with-lease" => {
            let workspace = Workspace::open(&root).unwrap();
            let generation: GenerationId = env::var(GENERATION_ENV).unwrap().parse().unwrap();
            workspace
                .acquire_generation_lease(generation, "crashed-cross-process-reader", 60)
                .unwrap();
            fs::write(&marker, generation.to_string()).unwrap();
            std::mem::forget(workspace);
            std::process::exit(53);
        }
        other => panic!("unknown fault acceptance helper scenario: {other}"),
    }
}
