//! Public application facade consumed by the desktop and CLI.

use std::path::Path;

mod answer;

pub use answer::{
    AnswerError, AnswerEvent, AnswerEvidence, AnswerOutcome, AnswerRequest, ConsentGrant,
};
use lawkb_engine::retrieval::LocalHashEmbedding;
pub use lawkb_engine::{
    AuthorityStatus, BackupOutcome, BlockRevisionId, GenerationId, GenerationInfo, ImportOutcome,
    KbError, NewDocument, RestoreOutcome, Result, SearchOutcome, SearchRequest, SourceKind,
    StoredBlock, Workspace,
};
pub use lawkb_llm::{ChatBackend, ChatCompletionClient, ModelProfile, OutboundDataClass};
pub use lawkb_llm::{StreamEvent, Usage};

/// Stable facade used by both GPUI and CLI.
pub struct KbApp {
    workspace: Workspace,
    embedding: LocalHashEmbedding,
}

impl KbApp {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            workspace: Workspace::open(root)?,
            embedding: LocalHashEmbedding::default(),
        })
    }

    pub fn import(&mut self, document: &NewDocument) -> Result<ImportOutcome> {
        self.workspace.import_document(document)
    }

    pub async fn rebuild_index(&mut self) -> Result<GenerationId> {
        self.workspace.rebuild_hybrid_index(&self.embedding).await
    }

    pub async fn search(&self, request: &SearchRequest) -> Result<SearchOutcome> {
        self.workspace.search_hybrid(request, &self.embedding).await
    }

    pub async fn search_now(&self, query: &str, limit: usize) -> Result<SearchOutcome> {
        let as_of = time::OffsetDateTime::now_utc().date();
        self.search(&SearchRequest::new(query, limit, as_of)).await
    }

    pub fn show(&self, block_id: BlockRevisionId) -> Result<Option<StoredBlock>> {
        self.workspace.block(block_id)
    }

    pub fn index_status(&self) -> Result<Option<GenerationInfo>> {
        self.workspace.active_generation()
    }

    pub fn create_backup(&self, destination: &Path) -> Result<BackupOutcome> {
        self.workspace.create_backup(destination)
    }

    pub fn restore_backup(backup_dir: &Path, destination: &Path) -> Result<RestoreOutcome> {
        Workspace::restore_backup(backup_dir, destination)
    }
}
