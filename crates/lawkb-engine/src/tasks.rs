use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::model::{KbError, Result, TaskId, TaskStatus};
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind {
    Import,
    Parse,
    IndexBuild,
    Answer,
}

impl TaskKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Import => "import",
            Self::Parse => "parse",
            Self::IndexBuild => "index_build",
            Self::Answer => "answer",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "import" => Ok(Self::Import),
            "parse" => Ok(Self::Parse),
            "index_build" => Ok(Self::IndexBuild),
            "answer" => Ok(Self::Answer),
            other => Err(KbError::Storage(format!("unknown task kind {other}"))),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TaskRecord {
    pub id: TaskId,
    pub kind: TaskKind,
    pub status: TaskStatus,
    pub idempotency_key: String,
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TaskRecoveryReport {
    pub requeued: Vec<TaskId>,
}

impl TaskRecoveryReport {
    #[must_use]
    pub fn recovered_count(&self) -> usize {
        self.requeued.len()
    }
}

impl Workspace {
    pub fn enqueue_task(&mut self, kind: TaskKind, idempotency_key: &str) -> Result<TaskRecord> {
        let key = idempotency_key.trim();
        if key.is_empty() {
            return Err(KbError::InvalidInput(
                "task idempotency key must not be empty".into(),
            ));
        }
        if let Some(existing) = self.find_task_by_key(key)? {
            return Ok(existing);
        }
        let id = TaskId::new();
        let now = unix_timestamp();
        self.connection
            .execute(
                "INSERT INTO tasks(id, kind, status, idempotency_key, created_at, updated_at)
                 VALUES(?1, ?2, 'queued', ?3, ?4, ?4)",
                params![id.to_string(), kind.as_str(), key, now],
            )
            .map_err(storage)?;
        self.task(id)?
            .ok_or_else(|| KbError::Storage("enqueued task disappeared".into()))
    }

    pub fn task(&self, id: TaskId) -> Result<Option<TaskRecord>> {
        self.connection
            .query_row(
                "SELECT id, kind, status, idempotency_key, error, created_at, updated_at
                 FROM tasks WHERE id = ?1",
                [id.to_string()],
                row_to_task,
            )
            .optional()
            .map_err(storage)?
            .transpose()
    }

    pub fn tasks(&self) -> Result<Vec<TaskRecord>> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT id, kind, status, idempotency_key, error, created_at, updated_at
                 FROM tasks ORDER BY created_at, id",
            )
            .map_err(storage)?;
        statement
            .query_map([], row_to_task)
            .map_err(storage)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)?
            .into_iter()
            .collect()
    }

    pub fn find_task_by_key(&self, key: &str) -> Result<Option<TaskRecord>> {
        self.connection
            .query_row(
                "SELECT id, kind, status, idempotency_key, error, created_at, updated_at
                 FROM tasks WHERE idempotency_key = ?1",
                [key.trim()],
                row_to_task,
            )
            .optional()
            .map_err(storage)?
            .transpose()
    }

    pub fn start_task(&mut self, id: TaskId) -> Result<TaskRecord> {
        let task = self.require_task(id)?;
        match task.status {
            TaskStatus::Queued => self.update_task_status(id, TaskStatus::Running, None),
            TaskStatus::Running => Ok(task),
            other => Err(invalid_transition(id, other, "start")),
        }
    }

    pub fn succeed_task(&mut self, id: TaskId) -> Result<TaskRecord> {
        let task = self.require_task(id)?;
        match task.status {
            TaskStatus::Running => self.update_task_status(id, TaskStatus::Succeeded, None),
            TaskStatus::Succeeded => Ok(task),
            other => Err(invalid_transition(id, other, "succeed")),
        }
    }

    pub fn fail_task(&mut self, id: TaskId, error: &str) -> Result<TaskRecord> {
        let task = self.require_task(id)?;
        match task.status {
            TaskStatus::Queued | TaskStatus::Running | TaskStatus::Failed => {
                self.update_task_status(id, TaskStatus::Failed, Some(error))
            }
            other => Err(invalid_transition(id, other, "fail")),
        }
    }

    pub fn cancel_task(&mut self, id: TaskId) -> Result<TaskRecord> {
        let task = self.require_task(id)?;
        match task.status {
            TaskStatus::Queued | TaskStatus::Running => {
                self.update_task_status(id, TaskStatus::Cancelled, None)
            }
            TaskStatus::Cancelled => Ok(task),
            other => Err(invalid_transition(id, other, "cancel")),
        }
    }

    pub fn retry_task(&mut self, id: TaskId) -> Result<TaskRecord> {
        let task = self.require_task(id)?;
        match task.status {
            TaskStatus::Queued => Ok(task),
            TaskStatus::Failed | TaskStatus::Cancelled => {
                self.update_task_status(id, TaskStatus::Queued, None)
            }
            other => Err(invalid_transition(id, other, "retry")),
        }
    }

    /// Requeues tasks left `running` by an interrupted process while preserving
    /// their idempotency keys and task IDs for a safe retry.
    pub fn recover_interrupted_tasks(&mut self) -> Result<TaskRecoveryReport> {
        let now = unix_timestamp();
        let transaction = self.connection.transaction().map_err(storage)?;
        let ids = {
            let mut statement = transaction
                .prepare("SELECT id FROM tasks WHERE status = 'running' ORDER BY created_at, id")
                .map_err(storage)?;
            statement
                .query_map([], |row| {
                    TaskId::from_str_checked(&row.get::<_, String>(0)?)
                })
                .map_err(storage)?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(storage)?
        };
        transaction
            .execute(
                "UPDATE tasks
                 SET status = 'queued',
                     error = 'interrupted during previous run; requeued',
                     updated_at = ?1
                 WHERE status = 'running'",
                [now],
            )
            .map_err(storage)?;
        transaction.commit().map_err(storage)?;
        Ok(TaskRecoveryReport { requeued: ids })
    }

    fn require_task(&self, id: TaskId) -> Result<TaskRecord> {
        self.task(id)?
            .ok_or_else(|| KbError::InvalidInput(format!("task not found: {id}")))
    }

    fn update_task_status(
        &mut self,
        id: TaskId,
        status: TaskStatus,
        error: Option<&str>,
    ) -> Result<TaskRecord> {
        let now = unix_timestamp();
        let error = error.map(|value| value.chars().take(2_000).collect::<String>());
        self.connection
            .execute(
                "UPDATE tasks SET status = ?1, error = ?2, updated_at = ?3 WHERE id = ?4",
                params![status.db_str(), error, now, id.to_string()],
            )
            .map_err(storage)?;
        self.require_task(id)
    }
}

fn row_to_task(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<std::result::Result<TaskRecord, KbError>> {
    let id = TaskId::from_str_checked(&row.get::<_, String>(0)?)?;
    let kind = row.get::<_, String>(1)?;
    let status = row.get::<_, String>(2)?;
    let key = row.get(3)?;
    let error = row.get(4)?;
    let created_at = row.get(5)?;
    let updated_at = row.get(6)?;
    Ok((|| {
        Ok(TaskRecord {
            id,
            kind: TaskKind::parse(&kind)?,
            status: parse_task_status(&status)?,
            idempotency_key: key,
            error,
            created_at,
            updated_at,
        })
    })())
}

fn parse_task_status(value: &str) -> Result<TaskStatus> {
    match value {
        "queued" => Ok(TaskStatus::Queued),
        "running" => Ok(TaskStatus::Running),
        "succeeded" => Ok(TaskStatus::Succeeded),
        "failed" => Ok(TaskStatus::Failed),
        "cancelled" => Ok(TaskStatus::Cancelled),
        other => Err(KbError::Storage(format!("unknown task status {other}"))),
    }
}

fn invalid_transition(id: TaskId, status: TaskStatus, action: &str) -> KbError {
    KbError::InvalidInput(format!("task {id} cannot {action} from status {status:?}"))
}

fn unix_timestamp() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

#[allow(clippy::needless_pass_by_value)]
fn storage(error: rusqlite::Error) -> KbError {
    KbError::Storage(error.to_string())
}

trait TaskIdFromText: Sized {
    fn from_str_checked(value: &str) -> rusqlite::Result<Self>;
}

impl TaskIdFromText for TaskId {
    fn from_str_checked(value: &str) -> rusqlite::Result<Self> {
        value.parse().map_err(|error: uuid::Error| {
            rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })
    }
}

trait TaskStatusText {
    fn db_str(self) -> &'static str;
}

impl TaskStatusText for TaskStatus {
    fn db_str(self) -> &'static str {
        match self {
            TaskStatus::Queued => "queued",
            TaskStatus::Running => "running",
            TaskStatus::Succeeded => "succeeded",
            TaskStatus::Failed => "failed",
            TaskStatus::Cancelled => "cancelled",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn lifecycle_enforces_transitions_and_is_idempotent() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();

        let first = workspace
            .enqueue_task(TaskKind::IndexBuild, "index:one")
            .unwrap();
        let duplicate = workspace
            .enqueue_task(TaskKind::IndexBuild, "index:one")
            .unwrap();
        assert_eq!(duplicate.id, first.id);
        assert_eq!(duplicate.status, TaskStatus::Queued);
        assert_eq!(workspace.tasks().unwrap().len(), 1);

        let running = workspace.start_task(first.id).unwrap();
        assert_eq!(running.status, TaskStatus::Running);
        assert!(matches!(
            workspace.cancel_task(first.id),
            Ok(TaskRecord {
                status: TaskStatus::Cancelled,
                ..
            })
        ));
        assert!(matches!(
            workspace.succeed_task(first.id),
            Err(KbError::InvalidInput(_))
        ));
        assert_eq!(
            workspace.retry_task(first.id).unwrap().status,
            TaskStatus::Queued
        );
    }

    #[test]
    fn interrupted_running_tasks_are_requeued_with_same_identity() {
        let directory = tempdir().unwrap();
        let task_id;
        {
            let mut workspace = Workspace::open(directory.path()).unwrap();
            let task = workspace
                .enqueue_task(TaskKind::IndexBuild, "index:interrupted")
                .unwrap();
            task_id = task.id;
            workspace.start_task(task_id).unwrap();
        }

        let mut reopened = Workspace::open(directory.path()).unwrap();
        let report = reopened.recover_interrupted_tasks().unwrap();
        assert_eq!(report.requeued, vec![task_id]);
        let recovered = reopened.task(task_id).unwrap().unwrap();
        assert_eq!(recovered.status, TaskStatus::Queued);
        assert!(recovered.error.as_deref().unwrap().contains("interrupted"));
        assert_eq!(
            reopened
                .enqueue_task(TaskKind::IndexBuild, "index:interrupted")
                .unwrap()
                .id,
            task_id
        );
    }
}
