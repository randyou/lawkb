//! Public application facade consumed by the desktop and CLI.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

mod answer;
mod embedding;
mod evidence_policy;
mod pipeline;
pub mod tuning;

pub use answer::{
    AnswerError, AnswerEvent, AnswerEvidence, AnswerOutcome, AnswerRequest, ConsentGrant,
};
pub use embedding::WorkerEmbedding;
pub use evidence_policy::EvidencePolicyOrigin;
use evidence_policy::{LoadedEvidencePolicy, resolve_evidence_policy};
pub use lawkb_engine::notes::{AnchorStatus, Note, NoteTarget};
use lawkb_engine::retrieval::{EmbeddingModel, LocalHashEmbedding};
pub use lawkb_engine::{
    AuthorityFilter, AuthorityStatus, BackupOutcome, BlockRevisionId, CleanupReport,
    EvidencePolicy, EvidencePolicyError, EvidenceStatus, GenerationId, GenerationInfo,
    GenerationInventoryItem, GenerationStatus, ImportOutcome, IndexInventory, KbError,
    LegalVersionId, NewDocument, NoteId, NoteRevisionId, ParsedBlockInput, RecoveryReport,
    RestoreOutcome, Result, RetrievalMode, RetrievalStrategy, SearchFilters, SearchOutcome,
    SearchRequest, SourceKind, StoredBlock, TaskId, TaskKind, TaskRecord, TaskRecoveryReport,
    TaskStatus, Workspace,
};
pub use lawkb_llm::{
    ChatBackend, ChatCompletionClient, CredentialError, CredentialRef, CredentialStore,
    ModelConfigError, ModelProfile, ModelProfileConfig, OsCredentialStore, OutboundDataClass,
    SecretValue,
};
pub use lawkb_llm::{StreamEvent, Usage};
use lawkb_worker::{ErrorCode, WorkerClient, WorkerClientError};
pub use pipeline::{ImportIndexOutcome, IndexDisposition};

const WORKER_TIMEOUT: Duration = Duration::from_secs(30);
const DOCUMENT_WORKER_TIMEOUT: Duration = Duration::from_secs(120);

/// Stable facade used by both GPUI and CLI.
pub struct KbApp {
    workspace: Workspace,
    embedding: Box<dyn EmbeddingModel + Send + Sync>,
    worker: Option<WorkerClient>,
    evidence_policy: EvidencePolicy,
    evidence_policy_origin: EvidencePolicyOrigin,
    evidence_policy_locked: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MaintenanceSnapshot {
    pub index: IndexInventory,
    pub notes_needing_review: usize,
}

impl KbApp {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        Self::open_configured(root, None, None)
    }

    pub fn open_with_embedding_pack(
        root: impl AsRef<Path>,
        pack_root: impl AsRef<Path>,
    ) -> Result<Self> {
        Self::open_configured(root, Some(pack_root.as_ref()), None)
    }

    /// Opens the workspace with explicit development/acceptance overrides.
    ///
    /// In normal use both paths are `None`: the embedding model is selected by
    /// the existing environment/fallback rules, and the evidence policy is
    /// loaded from the packaged app resource when present. An explicitly
    /// selected policy that cannot be read or validated fails closed.
    pub fn open_configured(
        root: impl AsRef<Path>,
        embedding_pack: Option<&Path>,
        evidence_policy: Option<&Path>,
    ) -> Result<Self> {
        let loaded_policy = resolve_evidence_policy(evidence_policy)?;
        let embedding = resolve_embedding(embedding_pack)?;
        Self::open_with_model(root, embedding, loaded_policy)
    }

    /// Switches the in-process embedding model without closing the workspace.
    ///
    /// Passing `None` restores `LAWKB_EMBEDDING_PACK` when set, otherwise the
    /// deterministic hashing baseline. A failed pack load leaves the previous
    /// model and the open workspace/search session intact.
    pub fn configure_embedding_pack(&mut self, pack_root: Option<&Path>) -> Result<()> {
        self.embedding = resolve_embedding(pack_root)?;
        Ok(())
    }

    /// Reloads the app evidence-policy resource without reopening the
    /// workspace or rebuilding binaries.
    pub fn configure_evidence_policy(&mut self, path: Option<&Path>) -> Result<()> {
        let loaded = resolve_evidence_policy(path)?;
        self.evidence_policy_locked = loaded.locked;
        self.evidence_policy = loaded.policy;
        self.evidence_policy_origin = loaded.origin;
        Ok(())
    }

    #[must_use]
    pub fn configured_embedding_identity(&self) -> String {
        format!("{}:{}", self.embedding.id(), self.embedding.dimension())
    }

    #[must_use]
    pub fn configured_tokenizer_fingerprint(&self) -> String {
        self.embedding.tokenizer_fingerprint()
    }

    #[must_use]
    pub fn configured_evidence_policy_id(&self) -> &str {
        &self.evidence_policy.id
    }

    #[must_use]
    pub fn configured_evidence_policy_fingerprint(&self) -> String {
        self.evidence_policy.fingerprint()
    }

    #[must_use]
    pub fn evidence_policy_origin(&self) -> &EvidencePolicyOrigin {
        &self.evidence_policy_origin
    }

    fn open_with_model(
        root: impl AsRef<Path>,
        embedding: Box<dyn EmbeddingModel + Send + Sync>,
        loaded_policy: LoadedEvidencePolicy,
    ) -> Result<Self> {
        let mut workspace = Workspace::open(root)?;
        workspace.recover_interrupted_tasks()?;
        Ok(Self {
            workspace,
            embedding,
            worker: None,
            evidence_policy_locked: loaded_policy.locked,
            evidence_policy: loaded_policy.policy,
            evidence_policy_origin: loaded_policy.origin,
        })
    }

    #[cfg(test)]
    fn open_with_compiled_policy(
        root: impl AsRef<Path>,
        embedding: Box<dyn EmbeddingModel + Send + Sync>,
    ) -> Result<Self> {
        Self::open_with_model(
            root,
            embedding,
            LoadedEvidencePolicy {
                policy: EvidencePolicy::compiled_default().clone(),
                locked: false,
                origin: EvidencePolicyOrigin::Embedded,
            },
        )
    }

    #[cfg(test)]
    pub(crate) fn open_with_embedding(
        root: impl AsRef<Path>,
        embedding: Box<dyn EmbeddingModel + Send + Sync>,
    ) -> Result<Self> {
        Self::open_with_compiled_policy(root, embedding)
    }

    pub fn import(&mut self, document: &NewDocument) -> Result<ImportOutcome> {
        self.workspace.import_document(document)
    }

    /// Imports through the managed worker process. There is no silent fallback.
    pub fn import_with_worker(&mut self, document: &NewDocument) -> Result<ImportOutcome> {
        if self.worker.is_none() {
            self.worker = Some(WorkerClient::spawn_default().map_err(worker_error)?);
        }
        let worker = self
            .worker
            .as_mut()
            .ok_or_else(|| KbError::WorkerFailed("worker client was not initialized".into()))?;
        let parsed = worker
            .parse_text(
                &document.text,
                Some(&document.parser_version),
                WORKER_TIMEOUT,
                || false,
            )
            .map_err(worker_error)?;
        let blocks = parsed
            .blocks
            .into_iter()
            .map(|block| ParsedBlockInput {
                ordinal: block.ordinal,
                title: block.title,
                text: block.text,
                unit_key: block.unit_key,
            })
            .collect::<Vec<_>>();
        let mut normalized = document.clone();
        normalized.parser_version = parsed.parser_version;
        self.workspace.import_parsed_document(&normalized, &blocks)
    }

    /// Extracts and parses a supported local document through the managed
    /// worker while preserving the original file bytes as the authority object.
    pub fn import_file_with_worker(
        &mut self,
        document: &NewDocument,
        source_path: &Path,
    ) -> Result<ImportOutcome> {
        if self.worker.is_none() {
            self.worker = Some(WorkerClient::spawn_default().map_err(worker_error)?);
        }
        let worker = self
            .worker
            .as_mut()
            .ok_or_else(|| KbError::WorkerFailed("worker client was not initialized".into()))?;
        let canonical_path = source_path.canonicalize().map_err(|error| {
            KbError::InvalidInput(format!("cannot resolve source file: {error}"))
        })?;
        let parsed = worker
            .parse_file(&canonical_path, DOCUMENT_WORKER_TIMEOUT, || false)
            .map_err(worker_error)?;
        let source_bytes = std::fs::read(&canonical_path).map_err(|error| {
            KbError::WorkerFailed(format!(
                "source file could not be re-read after extraction: {error}"
            ))
        })?;
        let actual_sha256 = hex::encode(Sha256::digest(&source_bytes));
        if actual_sha256 != parsed.source_sha256 {
            return Err(KbError::InvalidInput(
                "source file changed during extraction; retry import".into(),
            ));
        }
        let blocks = parsed
            .document
            .blocks
            .into_iter()
            .map(|block| ParsedBlockInput {
                ordinal: block.ordinal,
                title: block.title,
                text: block.text,
                unit_key: block.unit_key,
            })
            .collect::<Vec<_>>();
        let mut normalized = document.clone();
        normalized.text = blocks
            .iter()
            .map(|block| block.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        normalized.parser_version = parsed.document.parser_version;
        self.workspace
            .import_parsed_document_bytes(&normalized, &source_bytes, &blocks)
    }

    pub async fn rebuild_index(&mut self) -> Result<GenerationId> {
        self.workspace
            .rebuild_hybrid_index(self.embedding.as_ref())
            .await
    }

    pub async fn search(&self, request: &SearchRequest) -> Result<SearchOutcome> {
        self.search_using(request, &self.evidence_policy).await
    }

    async fn search_using(
        &self,
        request: &SearchRequest,
        policy: &EvidencePolicy,
    ) -> Result<SearchOutcome> {
        let mut outcome = self
            .workspace
            .search_with_evidence_policy(request, self.embedding.as_ref(), policy)
            .await?;
        if policy == &self.evidence_policy
            && let Some(notice) = self
                .evidence_policy_origin
                .override_notice(&self.evidence_policy)
            && !outcome.notices.contains(&notice)
        {
            outcome.notices.push(notice);
        }
        Ok(outcome)
    }

    pub async fn search_now(&self, query: &str, limit: usize) -> Result<SearchOutcome> {
        let as_of = time::OffsetDateTime::now_utc().date();
        self.search(&SearchRequest::new(query, limit, as_of)).await
    }

    pub async fn search_now_all(&self, query: &str, limit: usize) -> Result<SearchOutcome> {
        let as_of = time::OffsetDateTime::now_utc().date();
        self.search(
            &SearchRequest::new(query, limit, as_of)
                .with_authority_filter(AuthorityFilter::IncludeAll),
        )
        .await
    }

    pub fn show(&self, block_id: BlockRevisionId) -> Result<Option<StoredBlock>> {
        self.workspace.block(block_id)
    }

    pub fn index_status(&self) -> Result<Option<GenerationInfo>> {
        self.workspace.active_generation()
    }

    pub fn maintenance_snapshot(&self) -> Result<MaintenanceSnapshot> {
        Ok(MaintenanceSnapshot {
            index: self.workspace.index_inventory()?,
            notes_needing_review: self.review_notes()?.len(),
        })
    }

    pub fn tasks(&self) -> Result<Vec<TaskRecord>> {
        self.workspace.tasks()
    }

    pub fn task(&self, id: TaskId) -> Result<Option<TaskRecord>> {
        self.workspace.task(id)
    }

    pub fn recover_interrupted_tasks(&mut self) -> Result<TaskRecoveryReport> {
        self.workspace.recover_interrupted_tasks()
    }

    pub async fn recover_generations(&mut self) -> Result<RecoveryReport> {
        self.workspace.recover_generations().await
    }

    pub async fn cleanup_retired_generations(&self) -> Result<CleanupReport> {
        self.workspace.sweep_retired_generations().await
    }

    pub fn notes_for_block(&self, block_id: BlockRevisionId) -> Result<Vec<Note>> {
        let Some(block) = self.workspace.block(block_id)? else {
            return Ok(Vec::new());
        };
        Ok(self
            .workspace
            .list_notes()?
            .into_iter()
            .filter(|note| notes_match_block(note, &block))
            .collect())
    }

    pub fn review_notes(&self) -> Result<Vec<Note>> {
        Ok(self
            .workspace
            .list_notes()?
            .into_iter()
            .filter(|note| note.status == AnchorStatus::NeedsReview)
            .collect())
    }

    pub fn create_note_for_block(&mut self, block_id: BlockRevisionId, body: &str) -> Result<Note> {
        let block = self
            .workspace
            .block(block_id)?
            .ok_or_else(|| KbError::MissingResource(format!("block {block_id}")))?;
        let target = match block.legal_unit_id {
            Some(legal_unit_id) => NoteTarget::LegalUnit {
                version_id: block.version_id,
                legal_unit_id,
            },
            None => NoteTarget::Version {
                version_id: block.version_id,
            },
        };
        self.workspace.create_note(target, body)
    }

    pub fn append_note_revision(&mut self, note_id: NoteId, body: &str) -> Result<Note> {
        self.workspace.update_note(note_id, body)
    }

    pub fn create_backup(&self, destination: &Path) -> Result<BackupOutcome> {
        self.workspace.create_backup(destination)
    }

    pub fn restore_backup(backup_dir: &Path, destination: &Path) -> Result<RestoreOutcome> {
        Workspace::restore_backup(backup_dir, destination)
    }
}

fn resolve_embedding(pack_root: Option<&Path>) -> Result<Box<dyn EmbeddingModel + Send + Sync>> {
    let environment = std::env::var_os("LAWKB_EMBEDDING_PACK").filter(|value| !value.is_empty());
    let executable = std::env::current_exe().ok();
    if let Some(pack_root) = embedding::resolve_embedding_pack_path(
        pack_root,
        environment.as_deref().map(Path::new),
        executable.as_deref(),
    ) {
        return Ok(Box::new(WorkerEmbedding::open(pack_root)?));
    }
    Ok(Box::new(LocalHashEmbedding::default()))
}

fn notes_match_block(note: &Note, block: &StoredBlock) -> bool {
    if note.resolved_block_id == Some(block.block_id) {
        return true;
    }
    match &note.target {
        NoteTarget::LegalUnit {
            version_id,
            legal_unit_id,
        } => *version_id == block.version_id && Some(*legal_unit_id) == block.legal_unit_id,
        NoteTarget::Version { version_id } => *version_id == block.version_id,
        NoteTarget::Work { .. } | NoteTarget::Quote { .. } => false,
    }
}

fn worker_error(error: WorkerClientError) -> KbError {
    match error {
        WorkerClientError::Rejected {
            code: ErrorCode::EmptyInput | ErrorCode::InvalidRequest | ErrorCode::InvalidFrame,
            message,
        } => KbError::InvalidInput(message),
        other => KbError::WorkerFailed(other.to_string()),
    }
}
