use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::{GenerationId, ImportOutcome, KbApp, NewDocument, Result, TaskKind, TaskStatus};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ImportIndexOutcome {
    pub import: ImportOutcome,
    pub index: IndexDisposition,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IndexDisposition {
    Published {
        generation_id: GenerationId,
        reused_existing: bool,
    },
    Pending {
        generation_id: GenerationId,
        reason: String,
    },
}

impl KbApp {
    /// Imports authoritative content and brings the local retrieval index up to
    /// date. Parsing/import errors are returned without a partial authority
    /// write. Once authority import succeeds, an index failure is returned as
    /// `Pending` so the imported content remains explicitly available for
    /// recovery/rebuild.
    pub async fn import_and_index(
        &mut self,
        document: &NewDocument,
        use_worker: bool,
    ) -> Result<ImportIndexOutcome> {
        let import = if use_worker {
            self.import_with_worker(document)?
        } else {
            self.import(document)?
        };
        Ok(ImportIndexOutcome {
            import,
            index: self.resume_index().await?,
        })
    }

    /// Imports a supported binary/markup file through the managed worker and
    /// publishes or resumes the corresponding retrieval generation.
    pub async fn import_file_and_index(
        &mut self,
        document: &NewDocument,
        source_path: &Path,
    ) -> Result<ImportIndexOutcome> {
        let import = self.import_file_with_worker(document, source_path)?;
        Ok(ImportIndexOutcome {
            import,
            index: self.resume_index().await?,
        })
    }

    /// Resumes the deterministic generation for the current library revision.
    /// Repeated calls reuse an up-to-date active generation or recover a
    /// failed/interrupted generation instead of appending duplicate rows.
    pub async fn resume_index(&mut self) -> Result<IndexDisposition> {
        let planned = self
            .workspace
            .planned_hybrid_generation_id(self.embedding.as_ref())?;
        if let Some(active) = self.workspace.active_generation()?
            && active.id == planned
            && active.library_revision == self.workspace.library_revision()?
        {
            return Ok(IndexDisposition::Published {
                generation_id: planned,
                reused_existing: true,
            });
        }

        let task_key = format!("index_build:{planned}");
        let mut task = self
            .workspace
            .enqueue_task(TaskKind::IndexBuild, &task_key)?;
        if matches!(task.status, TaskStatus::Failed | TaskStatus::Cancelled) {
            task = self.workspace.retry_task(task.id)?;
        }
        if task.status == TaskStatus::Succeeded {
            return Ok(IndexDisposition::Pending {
                generation_id: planned,
                reason: "index task is already succeeded but no matching active generation exists"
                    .into(),
            });
        }
        if task.status == TaskStatus::Queued {
            task = self.workspace.start_task(task.id)?;
        }

        match self
            .workspace
            .rebuild_hybrid_generation(planned, self.embedding.as_ref())
            .await
        {
            Ok(generation_id) => {
                self.workspace.succeed_task(task.id)?;
                Ok(IndexDisposition::Published {
                    generation_id,
                    reused_existing: false,
                })
            }
            Err(error) => {
                self.workspace.fail_task(task.id, &error.to_string())?;
                Ok(IndexDisposition::Pending {
                    generation_id: planned,
                    reason: error.to_string(),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use lawkb_engine::AuthorityStatus;
    use lawkb_engine::retrieval::{EmbeddingError, EmbeddingModel, LocalHashEmbedding};
    use tempfile::tempdir;

    use super::*;
    use crate::SourceKind;

    struct ToggleEmbedding {
        fail: Arc<AtomicBool>,
    }

    impl EmbeddingModel for ToggleEmbedding {
        fn id(&self) -> &str {
            LocalHashEmbedding::ID
        }

        fn dimension(&self) -> usize {
            256
        }

        fn embed(&self, text: &str) -> Vec<f32> {
            LocalHashEmbedding::default().embed(text)
        }

        fn try_embed(&self, text: &str) -> std::result::Result<Vec<f32>, EmbeddingError> {
            if self.fail.load(Ordering::SeqCst) {
                Err(EmbeddingError::Unavailable("injected model failure".into()))
            } else {
                Ok(self.embed(text))
            }
        }
    }

    fn document() -> NewDocument {
        NewDocument {
            source_kind: SourceKind::Regulation,
            title: "Pipeline Law".into(),
            text: "第一条 总则\n内容".into(),
            source_id: "test".into(),
            external_version_id: Some("pipeline-v1".into()),
            source_url: None,
            format: "text/markdown".into(),
            parser_version: "test-parser-v1".into(),
            authority_status: AuthorityStatus::Unknown,
            effective_from: None,
            effective_to: None,
            jurisdiction: None,
            tags: Vec::new(),
        }
    }

    #[tokio::test]
    async fn duplicate_import_reuses_the_up_to_date_generation() {
        let directory = tempdir().unwrap();
        let mut app = KbApp::open(directory.path()).unwrap();

        let first = app
            .import_and_index(&document(), false)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(!first.import.duplicate);
        let first_generation = match first.index {
            IndexDisposition::Published {
                generation_id,
                reused_existing,
            } => {
                assert!(!reused_existing);
                generation_id
            }
            IndexDisposition::Pending { reason, .. } => panic!("unexpected pending: {reason}"),
        };

        let second = app
            .import_and_index(&document(), false)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(second.import.duplicate);
        assert_eq!(
            second.index,
            IndexDisposition::Published {
                generation_id: first_generation,
                reused_existing: true,
            }
        );
        let tasks = app.tasks().unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].kind, TaskKind::IndexBuild);
        assert_eq!(tasks[0].status, TaskStatus::Succeeded);
    }

    #[tokio::test]
    async fn index_failure_keeps_authority_and_retry_recovers_same_generation() {
        let directory = tempdir().unwrap();
        let fail = Arc::new(AtomicBool::new(true));
        let mut failing = KbApp::open_with_embedding(
            directory.path(),
            Box::new(ToggleEmbedding { fail: fail.clone() }),
        )
        .unwrap();

        let first = failing
            .import_and_index(&document(), false)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(!first.import.duplicate);
        let planned = match first.index {
            IndexDisposition::Pending {
                generation_id,
                reason,
            } => {
                assert!(reason.contains("injected model failure"));
                generation_id
            }
            IndexDisposition::Published { .. } => panic!("failure injection unexpectedly indexed"),
        };
        assert!(failing.index_status().unwrap().is_none());
        let failed_task = failing.tasks().unwrap().remove(0);
        assert_eq!(failed_task.status, TaskStatus::Failed);
        assert!(
            failed_task
                .error
                .unwrap()
                .contains("injected model failure")
        );
        drop(failing);

        fail.store(false, Ordering::SeqCst);
        let mut recovered =
            KbApp::open_with_embedding(directory.path(), Box::new(ToggleEmbedding { fail }))
                .unwrap();
        let retry = recovered
            .import_and_index(&document(), false)
            .await
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(retry.import.duplicate);
        assert_eq!(
            retry.index,
            IndexDisposition::Published {
                generation_id: planned,
                reused_existing: false,
            }
        );
        assert_eq!(recovered.index_status().unwrap().unwrap().id, planned);
        let recovered_tasks = recovered.tasks().unwrap();
        assert_eq!(recovered_tasks.len(), 1);
        assert_eq!(recovered_tasks[0].id, failed_task.id);
        assert_eq!(recovered_tasks[0].status, TaskStatus::Succeeded);
        assert!(recovered_tasks[0].error.is_none());
    }
}
