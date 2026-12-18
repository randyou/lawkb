use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::Date;
use uuid::Uuid;

macro_rules! uuid_id {
    ($name:ident) => {
        #[derive(
            Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            #[must_use]
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }

            #[must_use]
            pub const fn from_uuid(value: Uuid) -> Self {
                Self(value)
            }

            #[must_use]
            pub const fn as_uuid(self) -> Uuid {
                self.0
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(formatter)
            }
        }

        impl FromStr for $name {
            type Err = uuid::Error;

            fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
                Ok(Self(Uuid::parse_str(value)?))
            }
        }
    };
}

uuid_id!(WorkId);
uuid_id!(LegalVersionId);
uuid_id!(RepresentationId);
uuid_id!(LegalUnitId);
uuid_id!(BlockRevisionId);
uuid_id!(NoteId);
uuid_id!(NoteRevisionId);
uuid_id!(GenerationId);
uuid_id!(GenerationLeaseId);
uuid_id!(TaskId);

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Regulation,
    Case,
    PersonalDocument,
    Note,
}

impl SourceKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Regulation => "regulation",
            Self::Case => "case",
            Self::PersonalDocument => "personal_document",
            Self::Note => "note",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorityStatus {
    Effective,
    NotYetEffective,
    RepealedOrAmended,
    Unknown,
    Conflicting,
}

impl AuthorityStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Effective => "effective",
            Self::NotYetEffective => "not_yet_effective",
            Self::RepealedOrAmended => "repealed_or_amended",
            Self::Unknown => "unknown",
            Self::Conflicting => "conflicting",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RetrievalMode {
    Hybrid,
    LexicalOnly,
    ExactOnly,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RetrievalStrategy {
    #[default]
    Auto,
    LexicalOnly,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStatus {
    Sufficient,
    Insufficient,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorityFilter {
    #[default]
    EffectiveOnly,
    IncludeAll,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerationStatus {
    Building,
    Verified,
    Active,
    Retired,
    Failed,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SearchRequest {
    pub query: String,
    pub limit: usize,
    pub as_of: Date,
    pub authority_filter: AuthorityFilter,
    pub retrieval_strategy: RetrievalStrategy,
}

impl SearchRequest {
    #[must_use]
    pub fn new(query: impl Into<String>, limit: usize, as_of: Date) -> Self {
        Self {
            query: query.into(),
            limit: limit.clamp(1, 100),
            as_of,
            authority_filter: AuthorityFilter::EffectiveOnly,
            retrieval_strategy: RetrievalStrategy::Auto,
        }
    }

    #[must_use]
    pub const fn with_authority_filter(mut self, filter: AuthorityFilter) -> Self {
        self.authority_filter = filter;
        self
    }

    #[must_use]
    pub const fn with_retrieval_strategy(mut self, strategy: RetrievalStrategy) -> Self {
        self.retrieval_strategy = strategy;
        self
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SearchHit {
    pub block_id: BlockRevisionId,
    pub legal_unit_id: Option<LegalUnitId>,
    pub version_id: LegalVersionId,
    pub generation_id: Option<GenerationId>,
    pub title: String,
    pub excerpt: String,
    pub excerpt_highlight: Option<String>,
    pub source_kind: SourceKind,
    pub source_url: Option<String>,
    pub authority_status: AuthorityStatus,
    pub effective_from: Option<Date>,
    pub effective_to: Option<Date>,
    pub exact_match: bool,
    pub lexical_rank: Option<usize>,
    pub dense_rank: Option<usize>,
    pub fused_score: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SearchOutcome {
    pub mode: RetrievalMode,
    pub generation_id: Option<GenerationId>,
    pub hits: Vec<SearchHit>,
    pub evidence_status: EvidenceStatus,
    pub pending_index: usize,
    pub notices: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ImportOutcome {
    pub work_id: WorkId,
    pub version_id: LegalVersionId,
    pub representation_id: RepresentationId,
    pub object_hash: String,
    pub blocks_created: usize,
    pub index_generation: Option<GenerationId>,
    pub duplicate: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct StoredBlock {
    pub block_id: BlockRevisionId,
    pub legal_unit_id: Option<LegalUnitId>,
    pub version_id: LegalVersionId,
    pub title: String,
    pub text: String,
    pub source_kind: SourceKind,
    pub unit_key: Option<String>,
    pub source_url: Option<String>,
    pub parser_version: String,
    pub authority_status: AuthorityStatus,
    pub effective_from: Option<Date>,
    pub effective_to: Option<Date>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct NewDocument {
    pub source_kind: SourceKind,
    pub title: String,
    pub text: String,
    pub source_id: String,
    pub external_version_id: Option<String>,
    pub source_url: Option<String>,
    pub format: String,
    pub parser_version: String,
    pub authority_status: AuthorityStatus,
    pub effective_from: Option<Date>,
    pub effective_to: Option<Date>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ParsedBlockInput {
    pub ordinal: usize,
    pub title: String,
    pub text: String,
    pub unit_key: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GenerationInfo {
    pub id: GenerationId,
    pub status: GenerationStatus,
    pub library_revision: u64,
    pub embedding_fingerprint: String,
    pub tokenizer_fingerprint: String,
    pub lance_table: String,
    pub lance_version: u64,
    pub expected_items: u64,
    pub last_error: Option<String>,
    pub updated_at: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GenerationInventoryItem {
    pub info: GenerationInfo,
    pub active_leases: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct IndexInventory {
    pub generations: Vec<GenerationInventoryItem>,
    pub pending_items: u64,
}

impl IndexInventory {
    #[must_use]
    pub fn active(&self) -> Option<&GenerationInfo> {
        self.generations
            .iter()
            .map(|entry| &entry.info)
            .find(|info| info.status == GenerationStatus::Active)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GenerationLease {
    pub id: GenerationLeaseId,
    pub generation_id: GenerationId,
    pub owner: String,
    pub expires_at: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct RecoveryReport {
    pub verified: Vec<GenerationId>,
    pub failed: Vec<GenerationId>,
    pub activated: Option<GenerationId>,
    pub recycled: Vec<GenerationId>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct CleanupReport {
    pub recycled: Vec<GenerationId>,
    pub kept_by_lease: Vec<GenerationId>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum KbError {
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("workspace is busy: {0}")]
    WorkspaceBusy(String),
    #[error("resource is missing: {0}")]
    MissingResource(String),
    #[error("resource is corrupt: {0}")]
    CorruptResource(String),
    #[error("external generation is not permitted: {0}")]
    PrivacyDenied(String),
    #[error("worker failed: {0}")]
    WorkerFailed(String),
    #[error("storage failure: {0}")]
    Storage(String),
    #[error("retrieval is unavailable: {0}")]
    RetrievalUnavailable(String),
    #[error("embedding model is unavailable: {0}")]
    EmbeddingUnavailable(String),
}

pub type Result<T> = std::result::Result<T, KbError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_limit_is_bounded() {
        let date = Date::from_calendar_date(2026, time::Month::December, 18).unwrap();
        assert_eq!(SearchRequest::new("x", 0, date).limit, 1);
        assert_eq!(SearchRequest::new("x", 999, date).limit, 100);
    }

    #[test]
    fn ids_round_trip_through_text() {
        let id = WorkId::new();
        assert_eq!(id.to_string().parse::<WorkId>().unwrap(), id);
    }
}
