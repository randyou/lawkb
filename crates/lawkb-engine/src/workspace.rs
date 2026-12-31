mod claim_direction;
mod location_evidence;

const SEARCH_EXCERPT_CHAR_LIMIT: usize = 400;

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use fs2::FileExt;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use time::format_description::well_known::Iso8601;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::evidence_policy::EvidencePolicy;
use crate::exact::{
    authority_is_visible, normalize_article_key, parse_citation_question, parse_exact_query,
    parse_title_only_query, title_matches,
};
use crate::model::{
    AuthorityStatus, BlockRevisionId, EvidenceStatus, GenerationId, GenerationInfo,
    GenerationInventoryItem, GenerationStatus, ImportOutcome, IndexInventory, KbError, LegalUnitId,
    LegalVersionId, NewDocument, ParsedBlockInput, RepresentationId, Result, RetrievalMode,
    RetrievalStrategy, SearchFilters, SearchHit, SearchOutcome, SearchRequest, SourceKind,
    StoredBlock, WorkId, normalize_jurisdiction, normalize_metadata_tags,
};
use crate::object_store;
use crate::retrieval::{EmbeddingModel, hybrid_search, lexical_search};
use crate::store;

const DEFAULT_DB_NAME: &str = "library.sqlite3";
const LOCK_NAME: &str = "library.lock";
static PROCESS_WRITERS: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
const INSUFFICIENT_EVIDENCE_PREFIX: &str = "insufficient evidence:";

type ActiveGenerationRow = (
    String,
    String,
    i64,
    String,
    String,
    String,
    i64,
    i64,
    Option<String>,
    i64,
);
type GenerationInventoryRow = (
    String,
    String,
    i64,
    String,
    String,
    String,
    Option<i64>,
    i64,
    Option<String>,
    i64,
    i64,
);

pub struct Workspace {
    pub(crate) root: PathBuf,
    pub(crate) connection: Connection,
    writer_lock: File,
}

impl Drop for Workspace {
    fn drop(&mut self) {
        if let Ok(mut writers) = process_writers().lock() {
            writers.remove(&self.root);
        }
        let _ = FileExt::unlock(&self.writer_lock);
    }
}

impl Workspace {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        object_store::ensure_writable_directory(&root)?;
        for directory in ["objects", "index", "cache", "models"] {
            fs::create_dir_all(root.join(directory)).map_err(io)?;
        }
        let root = fs::canonicalize(&root).map_err(io)?;

        let lock_path = root.join(LOCK_NAME);
        let lock = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(io)?;
        lock.try_lock_exclusive().map_err(|error| {
            if error.kind() == std::io::ErrorKind::WouldBlock || error.raw_os_error() == Some(33) {
                KbError::WorkspaceBusy(format!("another writer owns {}", root.display()))
            } else {
                io(error)
            }
        })?;
        let registered = process_writers()
            .lock()
            .map_err(|_| KbError::Storage("writer registry lock is poisoned".into()))?
            .insert(root.clone());
        if !registered {
            let _ = FileExt::unlock(&lock);
            return Err(KbError::WorkspaceBusy(format!(
                "another writer in this process owns {}",
                root.display()
            )));
        }

        let connection = match store::open_database(&root.join(DEFAULT_DB_NAME)) {
            Ok(connection) => connection,
            Err(error) => {
                if let Ok(mut writers) = process_writers().lock() {
                    writers.remove(&root);
                }
                let _ = FileExt::unlock(&lock);
                return Err(error);
            }
        };
        Ok(Self {
            root,
            connection,
            writer_lock: lock,
        })
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn library_revision(&self) -> Result<u64> {
        let value: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM meta WHERE key = 'library_revision'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        Ok(value.and_then(|item| item.parse().ok()).unwrap_or(0))
    }

    pub fn import_document(&mut self, document: &NewDocument) -> Result<ImportOutcome> {
        let parsed = split_blocks(&document.text);
        self.import_parsed_document(document, &parsed)
    }

    pub fn import_parsed_document(
        &mut self,
        document: &NewDocument,
        parsed_blocks: &[ParsedBlockInput],
    ) -> Result<ImportOutcome> {
        self.import_parsed_document_bytes(document, document.text.as_bytes(), parsed_blocks)
    }

    /// Imports parsed blocks while retaining the original source file bytes as
    /// the immutable content-addressed object.
    pub fn import_parsed_document_bytes(
        &mut self,
        document: &NewDocument,
        source_bytes: &[u8],
        parsed_blocks: &[ParsedBlockInput],
    ) -> Result<ImportOutcome> {
        if document.title.trim().is_empty() || document.text.trim().is_empty() {
            return Err(KbError::InvalidInput(
                "title and text must not be empty".into(),
            ));
        }
        if source_bytes.is_empty() {
            return Err(KbError::InvalidInput(
                "source bytes must not be empty".into(),
            ));
        }
        if document.source_id.trim().is_empty() || document.format.trim().is_empty() {
            return Err(KbError::InvalidInput(
                "source_id and format must not be empty".into(),
            ));
        }
        if parsed_blocks.is_empty() {
            return Err(KbError::InvalidInput(
                "parsed_blocks must contain at least one block".into(),
            ));
        }
        let jurisdiction = document
            .jurisdiction
            .as_deref()
            .map(normalize_jurisdiction)
            .transpose()?;
        let tags = normalize_metadata_tags(&document.tags)?;
        let tags_json = serde_json::to_string(&tags)
            .map_err(|error| KbError::Storage(format!("could not encode tags: {error}")))?;

        let stored_object = object_store::store_bytes(&self.root, source_bytes)?;
        let identity_key = identity_key(document, &stored_object.hash);
        let now = unix_timestamp();
        let object_size = i64::try_from(stored_object.size)
            .map_err(|_| KbError::InvalidInput("object exceeds SQLite size range".into()))?;
        let next_revision = self.library_revision()? + 1;
        let transaction = self.connection.transaction().map_err(storage)?;

        transaction
            .execute(
                "INSERT OR IGNORE INTO objects(hash, size, created_at) VALUES(?1, ?2, ?3)",
                params![stored_object.hash, object_size, now],
            )
            .map_err(storage)?;

        let existing: Option<(String, String)> = transaction
            .query_row(
                "SELECT id, work_id FROM legal_versions WHERE identity_key = ?1",
                [&identity_key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(storage)?;

        let (work_id, version_id, duplicate) = if let Some((version_id, work_id)) = existing {
            (
                WorkId::from_str_checked(&work_id).map_err(storage)?,
                LegalVersionId::from_str_checked(&version_id).map_err(storage)?,
                transaction
                    .query_row(
                        "SELECT 1 FROM representations
                         WHERE version_id = ?1 AND format = ?2 AND object_hash = ?3",
                        params![version_id, document.format, stored_object.hash],
                        |_| Ok(()),
                    )
                    .optional()
                    .map_err(storage)?
                    .is_some(),
            )
        } else {
            let work_id = WorkId::from_uuid(stable_uuid("work", &identity_key));
            let version_id = LegalVersionId::from_uuid(stable_uuid("version", &identity_key));
            transaction
                .execute(
                    "INSERT INTO works(id, source_kind, title, created_at)
                     VALUES(?1, ?2, ?3, ?4)",
                    params![
                        work_id.to_string(),
                        document.source_kind.as_str(),
                        document.title.trim(),
                        now
                    ],
                )
                .map_err(storage)?;
            transaction
                .execute(
                    "INSERT INTO legal_versions(
                        id, work_id, source_id, external_version_id, identity_key,
                        title, authority_status, effective_from, effective_to,
                        jurisdiction, tags, created_at
                     ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        version_id.to_string(),
                        work_id.to_string(),
                        document.source_id,
                        document.external_version_id,
                        identity_key,
                        document.title.trim(),
                        document.authority_status.as_str(),
                        document.effective_from.map(format_date),
                        document.effective_to.map(format_date),
                        jurisdiction,
                        tags_json,
                        now
                    ],
                )
                .map_err(storage)?;
            (work_id, version_id, false)
        };

        let representation_key =
            format!("{}:{}:{}", version_id, document.format, stored_object.hash);
        let representation_id =
            RepresentationId::from_uuid(stable_uuid("representation", &representation_key));

        if !duplicate {
            transaction
                .execute(
                    "INSERT INTO representations(
                        id, version_id, format, object_hash, source_url, imported_at
                     ) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        representation_id.to_string(),
                        version_id.to_string(),
                        document.format,
                        stored_object.hash,
                        document.source_url,
                        now
                    ],
                )
                .map_err(storage)?;

            if let Some(existing_rep) = different_content_representation(
                &transaction,
                version_id,
                &document.format,
                &stored_object.hash,
            )? {
                transaction
                    .execute(
                        "INSERT OR IGNORE INTO source_conflicts(
                            version_id, existing_representation_id,
                            conflicting_representation_id, detected_at
                         ) VALUES(?1, ?2, ?3, ?4)",
                        params![
                            version_id.to_string(),
                            existing_rep,
                            representation_id.to_string(),
                            now
                        ],
                    )
                    .map_err(storage)?;
            }

            insert_blocks(&transaction, version_id, document, parsed_blocks, now)?;
            set_revision(&transaction, next_revision)?;
        }

        let blocks_created: usize = transaction
            .query_row(
                "SELECT COUNT(*) FROM block_revisions WHERE version_id = ?1",
                [version_id.to_string()],
                |row| row.get(0),
            )
            .map_err(storage)?;
        transaction.commit().map_err(storage)?;

        Ok(ImportOutcome {
            work_id,
            version_id,
            representation_id,
            object_hash: stored_object.hash,
            blocks_created,
            index_generation: None,
            duplicate,
        })
    }

    pub fn blocks_for_version(&self, version_id: LegalVersionId) -> Result<Vec<StoredBlock>> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT
                    b.id, b.legal_unit_id, b.version_id, b.title, v.title, b.text,
                    b.source_kind, u.unit_key,
                    (SELECT r.source_url FROM representations r
                     WHERE r.version_id = v.id ORDER BY r.imported_at, r.id LIMIT 1),
                    b.parser_version, v.authority_status, v.effective_from, v.effective_to,
                    v.source_id, v.jurisdiction, v.tags
                 FROM block_revisions b
                 JOIN legal_versions v ON v.id = b.version_id
                 JOIN works w ON w.id = v.work_id
                 LEFT JOIN legal_units u ON u.id = b.legal_unit_id
                 WHERE b.version_id = ?1 AND v.deleted_at IS NULL
                 ORDER BY b.ordinal, b.id",
            )
            .map_err(storage)?;
        let mapped = statement
            .query_map([version_id.to_string()], row_to_stored_block)
            .map_err(storage)?;
        mapped
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    pub fn read_object(&self, hash: &str) -> Result<Vec<u8>> {
        object_store::read_and_verify(&self.root, hash)
    }

    pub fn create_backup(&self, destination: &Path) -> Result<crate::BackupOutcome> {
        store::backup::create(self, destination)
    }

    pub fn restore_backup(backup_dir: &Path, destination: &Path) -> Result<crate::RestoreOutcome> {
        store::backup::restore(backup_dir, destination)
    }

    pub fn block(&self, block_id: BlockRevisionId) -> Result<Option<StoredBlock>> {
        self.canonical_block(block_id)
    }

    pub fn active_generation(&self) -> Result<Option<GenerationInfo>> {
        let row: Option<ActiveGenerationRow> = self
            .connection
            .query_row(
                "SELECT id, status, library_revision, embedding_fingerprint,
                        tokenizer_fingerprint, lance_table, lance_version,
                        expected_items, last_error, updated_at
                 FROM index_generations WHERE status = 'active' LIMIT 1",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                        row.get(8)?,
                        row.get(9)?,
                    ))
                },
            )
            .optional()
            .map_err(storage)?;
        row.map(
            |(
                id,
                status,
                revision,
                embedding_fingerprint,
                tokenizer_fingerprint,
                lance_table,
                lance_version,
                expected_items,
                last_error,
                updated_at,
            )|
             -> Result<GenerationInfo> {
                Ok(GenerationInfo {
                    id: GenerationId::from_str_checked(&id).map_err(storage)?,
                    status: parse_generation_status(&status).map_err(storage)?,
                    library_revision: u64::try_from(revision).map_err(|_| {
                        KbError::Storage("negative library revision in index generation".into())
                    })?,
                    embedding_fingerprint,
                    tokenizer_fingerprint,
                    lance_table,
                    lance_version: u64::try_from(lance_version).map_err(|_| {
                        KbError::Storage("negative LanceDB version in index generation".into())
                    })?,
                    expected_items: u64::try_from(expected_items).map_err(|_| {
                        KbError::Storage("negative expected item count in index generation".into())
                    })?,
                    last_error,
                    updated_at: u64::try_from(updated_at)
                        .map_err(|_| KbError::Storage("negative generation timestamp".into()))?,
                })
            },
        )
        .transpose()
    }

    pub fn index_inventory(&self) -> Result<IndexInventory> {
        let now = unix_timestamp();
        let mut statement = self
            .connection
            .prepare(
                "SELECT g.id, g.status, g.library_revision, g.embedding_fingerprint,
                        g.tokenizer_fingerprint, g.lance_table, g.lance_version,
                        g.expected_items, g.last_error, g.updated_at,
                        (SELECT COUNT(*) FROM generation_leases l
                         WHERE l.generation_id = g.id AND l.expires_at > ?1)
                 FROM index_generations g
                 ORDER BY g.updated_at DESC, g.id",
            )
            .map_err(storage)?;
        let rows = statement
            .query_map([now], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                    row.get(10)?,
                ))
            })
            .map_err(storage)?
            .collect::<std::result::Result<Vec<GenerationInventoryRow>, _>>()
            .map_err(storage)?;
        let generations = rows
            .into_iter()
            .map(decode_generation_inventory)
            .collect::<Result<Vec<_>>>()?;
        let visible_blocks: i64 = self
            .connection
            .query_row(
                "SELECT COUNT(*)
                 FROM block_revisions b
                 JOIN legal_versions v ON v.id = b.version_id
                 JOIN works w ON w.id = v.work_id
                 WHERE v.deleted_at IS NULL AND w.deleted_at IS NULL",
                [],
                |row| row.get(0),
            )
            .map_err(storage)?;
        let visible_blocks = u64::try_from(visible_blocks)
            .map_err(|_| KbError::Storage("negative visible block count".into()))?;
        let active_items = generations
            .iter()
            .find(|entry| entry.info.status == GenerationStatus::Active)
            .map_or(0, |entry| entry.info.expected_items);
        Ok(IndexInventory {
            generations,
            pending_items: visible_blocks.saturating_sub(active_items),
        })
    }

    /// Rebuilds the index, replacing a previously published generation rather
    /// than reporting success for its potentially damaged derived files.
    /// The deterministic low-level retry path is retained for unfinished builds.
    pub async fn rebuild_hybrid_index(
        &mut self,
        model: &dyn EmbeddingModel,
    ) -> Result<GenerationId> {
        let mut generation_id = self.planned_hybrid_generation_id(model)?;
        let state: Option<String> = self
            .connection
            .query_row(
                "SELECT status FROM index_generations WHERE id = ?1",
                [generation_id.to_string()],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        if matches!(state.as_deref(), Some("active" | "retired")) {
            // Use a fresh deterministic epoch. The existing active row/table
            // and its leases remain untouched until the replacement verifies
            // and atomically activates. A failed build can resume this epoch.
            let epoch = self
                .generation_epoch()?
                .checked_add(1)
                .ok_or_else(|| KbError::Storage("index generation epoch overflow".into()))?;
            self.connection
                .execute(
                    "INSERT INTO meta(key, value) VALUES('generation_epoch', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    [epoch.to_string()],
                )
                .map_err(storage)?;
            generation_id = self.planned_hybrid_generation_id(model)?;
        }
        self.rebuild_hybrid_generation(generation_id, model).await
    }

    pub fn planned_hybrid_generation_id(&self, model: &dyn EmbeddingModel) -> Result<GenerationId> {
        let revision = self.library_revision()?;
        let epoch = self.generation_epoch()?;
        let key = format!(
            "epoch:{epoch}:revision:{revision}:embedding:{}:{}:tokenizer:{}:rrf:k60-w1:metadata:v1",
            model.id(),
            model.dimension(),
            model.tokenizer_fingerprint()
        );
        Ok(GenerationId::from_uuid(stable_uuid(
            "hybrid-generation",
            &key,
        )))
    }

    fn generation_epoch(&self) -> Result<u64> {
        let value: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM meta WHERE key = 'generation_epoch'",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        value.and_then(|text| text.parse().ok()).map_or(Ok(0), Ok)
    }

    pub async fn search_hybrid(
        &self,
        request: &SearchRequest,
        model: &dyn EmbeddingModel,
    ) -> Result<SearchOutcome> {
        self.search_hybrid_with_evidence_policy(request, model, EvidencePolicy::compiled_default())
            .await
    }

    pub async fn search_hybrid_with_evidence_policy(
        &self,
        request: &SearchRequest,
        model: &dyn EmbeddingModel,
        policy: &EvidencePolicy,
    ) -> Result<SearchOutcome> {
        self.search_hybrid_details(request, model, policy)
            .await
            .map(|(outcome, _)| outcome)
    }

    async fn search_hybrid_details(
        &self,
        request: &SearchRequest,
        model: &dyn EmbeddingModel,
        policy: &EvidencePolicy,
    ) -> Result<(SearchOutcome, Option<f64>)> {
        if request.query.trim().is_empty() {
            return Err(KbError::InvalidInput("query must not be empty".into()));
        }
        let filters = request.filters.normalized()?;
        let filter_expression = metadata_filter_expression(&filters);
        let filter = (!filter_expression.is_empty()).then_some(filter_expression.as_str());
        let generation: Option<(String, String, i64, String, String)> = self
            .connection
            .query_row(
                "SELECT id, lance_table, lance_version,
                        embedding_fingerprint, tokenizer_fingerprint
                 FROM index_generations WHERE status = 'active' LIMIT 1",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .optional()
            .map_err(storage)?;
        let Some((generation_text, table_name, version, active_embedding, active_tokenizer)) =
            generation
        else {
            return Err(KbError::RetrievalUnavailable(
                "no active index generation; run `lawkb index rebuild`".into(),
            ));
        };
        let generation_id = GenerationId::from_str_checked(&generation_text).map_err(storage)?;
        let _reader_lease = self.acquire_reader_lease(generation_id, "search", 60)?;
        let version = u64::try_from(version)
            .map_err(|_| KbError::RetrievalUnavailable("negative index version".into()))?;
        let index_root = self.root.join("index");
        let query = request.query.trim();
        let candidate_limit = request.limit.saturating_mul(4).max(20);
        let mut notices = Vec::new();
        if !filters.is_empty() {
            notices.push(filter_notice(&filters));
        }
        if filter.is_some() {
            match crate::retrieval::probe_table(&self.root.join("index"), &table_name).await? {
                Some(probe) if probe.columns_valid => {}
                Some(_) => {
                    return Err(KbError::RetrievalUnavailable(
                        "active index generation lacks metadata filter columns; rebuild the index"
                            .into(),
                    ));
                }
                None => {
                    return Err(KbError::RetrievalUnavailable(
                        "active index generation table is missing; rebuild the index".into(),
                    ));
                }
            }
        }
        let explicit_lexical = request.retrieval_strategy == RetrievalStrategy::LexicalOnly;
        let configured_embedding = format!("{}:{}", model.id(), model.dimension());
        let configured_tokenizer = model.tokenizer_fingerprint();
        let embedding_matches =
            active_embedding == configured_embedding && active_tokenizer == configured_tokenizer;
        let (raw_hits, mode, dense_anchor_similarity) = if explicit_lexical {
            notices.push("lexical-only retrieval requested; dense/RRF disabled".into());
            let hits = lexical_search(
                &index_root,
                &table_name,
                version,
                query,
                candidate_limit,
                filter,
            )
            .await?;
            (hits, RetrievalMode::LexicalOnly, None)
        } else if !embedding_matches {
            notices.push(format!(
                "embedding unavailable (active index uses {active_embedding} with tokenizer \
                 {active_tokenizer}, configured model uses {configured_embedding} with tokenizer \
                 {configured_tokenizer}); using BM25 lexical-only retrieval"
            ));
            let hits = lexical_search(
                &index_root,
                &table_name,
                version,
                query,
                candidate_limit,
                filter,
            )
            .await?;
            (hits, RetrievalMode::LexicalOnly, None)
        } else {
            match hybrid_search(
                &index_root,
                &table_name,
                version,
                query,
                candidate_limit,
                model,
                filter,
            )
            .await
            {
                Ok(result) => (
                    result.hits,
                    RetrievalMode::Hybrid,
                    result.dense_anchor_similarity,
                ),
                Err(KbError::EmbeddingUnavailable(reason)) => {
                    notices.push(format!(
                        "embedding unavailable ({reason}); using BM25 lexical-only retrieval"
                    ));
                    let hits = lexical_search(
                        &index_root,
                        &table_name,
                        version,
                        query,
                        candidate_limit,
                        filter,
                    )
                    .await?;
                    (hits, RetrievalMode::LexicalOnly, None)
                }
                Err(error) => return Err(error),
            }
        };

        let mut hits = Vec::with_capacity(raw_hits.len());
        for raw in raw_hits {
            let Some(block) = self.canonical_block(raw.block_id)? else {
                continue;
            };
            if !authority_is_visible(
                block.authority_status,
                block.effective_from,
                block.effective_to,
                request.as_of,
                request.authority_filter,
            ) {
                continue;
            }
            if !metadata_matches_filters(&block, &filters) {
                continue;
            }
            hits.push(SearchHit {
                block_id: block.block_id,
                legal_unit_id: block.legal_unit_id,
                version_id: block.version_id,
                generation_id: Some(generation_id),
                excerpt: truncate_chars(&block.text, SEARCH_EXCERPT_CHAR_LIMIT),
                title: block.title,
                document_title: block.document_title,
                excerpt_highlight: None,
                source_kind: block.source_kind,
                source_id: block.source_id,
                source_url: block.source_url,
                jurisdiction: block.jurisdiction,
                tags: block.tags,
                authority_status: block.authority_status,
                effective_from: block.effective_from,
                effective_to: block.effective_to,
                exact_match: false,
                lexical_rank: raw.lexical_rank,
                dense_rank: raw.dense_rank,
                dense_similarity: raw.dense_similarity,
                fused_score: raw.fused_score,
            });
            if hits.len() >= request.limit {
                break;
            }
        }
        let evidence = assess_evidence_with_policy(
            &hits,
            evidence_threshold_for_model(mode, model, policy),
            dense_anchor_similarity,
            request.query.as_str(),
            policy,
        );
        if evidence.status == EvidenceStatus::Sufficient {
            claim_direction::prioritize_support(query, &mut hits, policy);
        }
        push_evidence_notice(&mut notices, &evidence, policy);
        Ok((
            SearchOutcome {
                mode,
                generation_id: Some(generation_id),
                hits,
                evidence_status: evidence.status,
                pending_index: 0,
                notices,
            },
            dense_anchor_similarity,
        ))
    }

    pub async fn search(
        &self,
        request: &SearchRequest,
        model: &dyn EmbeddingModel,
    ) -> Result<SearchOutcome> {
        self.search_with_evidence_policy(request, model, EvidencePolicy::compiled_default())
            .await
    }

    pub async fn search_with_evidence_policy(
        &self,
        request: &SearchRequest,
        model: &dyn EmbeddingModel,
        policy: &EvidencePolicy,
    ) -> Result<SearchOutcome> {
        if request.query.trim().is_empty() {
            return Err(KbError::InvalidInput("query must not be empty".into()));
        }
        let filters = request.filters.normalized()?;
        let (mut exact_hits, mut notices) = self.exact_search(request, &filters)?;
        exact_hits.truncate(request.limit);
        if exact_hits.len() >= request.limit {
            let evidence =
                assess_evidence_with_policy(&exact_hits, None, None, &request.query, policy);
            push_evidence_notice(&mut notices, &evidence, policy);
            return Ok(SearchOutcome {
                mode: RetrievalMode::ExactOnly,
                generation_id: exact_hits.first().and_then(|hit| hit.generation_id),
                hits: exact_hits,
                evidence_status: evidence.status,
                pending_index: 0,
                notices,
            });
        }

        let remaining = request.limit - exact_hits.len();
        let hybrid_request = SearchRequest {
            query: request.query.clone(),
            limit: remaining,
            as_of: request.as_of,
            authority_filter: request.authority_filter,
            retrieval_strategy: request.retrieval_strategy,
            filters: filters.clone(),
        };
        let (hybrid, dense_anchor_similarity) = match self
            .search_hybrid_details(&hybrid_request, model, policy)
            .await
        {
            Ok((outcome, anchor)) => (Some(outcome), anchor),
            Err(KbError::RetrievalUnavailable(reason)) if !exact_hits.is_empty() => {
                notices.push(format!("hybrid retrieval unavailable: {reason}"));
                (None, None)
            }
            Err(error) => return Err(error),
        };
        let Some(hybrid) = hybrid else {
            let evidence =
                assess_evidence_with_policy(&exact_hits, None, None, &request.query, policy);
            push_evidence_notice(&mut notices, &evidence, policy);
            return Ok(SearchOutcome {
                mode: RetrievalMode::ExactOnly,
                generation_id: exact_hits.first().and_then(|hit| hit.generation_id),
                hits: exact_hits,
                evidence_status: evidence.status,
                pending_index: 0,
                notices,
            });
        };
        let mut seen: HashSet<_> = exact_hits.iter().map(|hit| hit.block_id).collect();
        for hit in hybrid.hits {
            if seen.insert(hit.block_id) {
                exact_hits.push(hit);
            }
        }
        for notice in hybrid.notices {
            if !notice.starts_with(INSUFFICIENT_EVIDENCE_PREFIX) && !notices.contains(&notice) {
                notices.push(notice);
            }
        }
        let evidence = assess_evidence_with_policy(
            &exact_hits,
            evidence_threshold_for_model(hybrid.mode, model, policy),
            dense_anchor_similarity,
            request.query.as_str(),
            policy,
        );
        push_evidence_notice(&mut notices, &evidence, policy);
        Ok(SearchOutcome {
            mode: hybrid.mode,
            generation_id: hybrid.generation_id,
            hits: exact_hits,
            evidence_status: evidence.status,
            pending_index: hybrid.pending_index,
            notices,
        })
    }

    fn exact_search(
        &self,
        request: &SearchRequest,
        filters: &SearchFilters,
    ) -> Result<(Vec<SearchHit>, Vec<String>)> {
        let citation_question = parse_citation_question(&request.query);
        let is_literal_lookup = citation_question.is_none();
        let parsed = citation_question.or_else(|| parse_exact_query(&request.query));
        let title_only = parse_title_only_query(&request.query);
        let Some((query_title, query_article)) = parsed
            .map(|value| (value.title, value.article))
            .or_else(|| title_only.map(|title| (title, None)))
        else {
            return Ok((Vec::new(), Vec::new()));
        };
        let mut notices = Vec::new();
        if !filters.is_empty() {
            notices.push(filter_notice(filters));
        }

        let generation_id: Option<String> = self
            .connection
            .query_row(
                "SELECT id FROM index_generations WHERE status = 'active' LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        let generation_id = generation_id
            .map(|value| GenerationId::from_str_checked(&value))
            .transpose()
            .map_err(storage)?;

        let mut statement = self
            .connection
            .prepare(
                "SELECT v.id, v.title, v.authority_status, v.effective_from, v.effective_to,
                        v.source_id, v.jurisdiction, v.tags, w.source_kind
                 FROM legal_versions v
                 JOIN works w ON w.id = v.work_id
                 WHERE v.deleted_at IS NULL AND w.deleted_at IS NULL
                 ORDER BY v.id",
            )
            .map_err(storage)?;
        let candidates = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                ))
            })
            .map_err(storage)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)?;

        let mut matched_versions = Vec::new();
        for (
            id,
            version_title,
            status,
            effective_from,
            effective_to,
            source_id,
            jurisdiction,
            tags,
            source_kind,
        ) in candidates
        {
            if !title_matches(&version_title, &query_title) {
                continue;
            }
            let status = parse_authority_status(&status).map_err(storage)?;
            let effective_from = effective_from
                .as_deref()
                .map(parse_date)
                .transpose()
                .map_err(storage)?;
            let effective_to = effective_to
                .as_deref()
                .map(parse_date)
                .transpose()
                .map_err(storage)?;
            let tags = parse_tags_column(&tags).map_err(storage)?;
            let source_kind = parse_source_kind(&source_kind).map_err(storage)?;
            if authority_is_visible(
                status,
                effective_from,
                effective_to,
                request.as_of,
                request.authority_filter,
            ) && metadata_matches_fields(
                source_kind,
                &source_id,
                jurisdiction.as_deref(),
                &tags,
                filters,
            ) {
                matched_versions.push(LegalVersionId::from_str_checked(&id).map_err(storage)?);
            }
        }
        if matched_versions.is_empty() {
            return Ok((Vec::new(), notices));
        }

        if matched_versions.len() > 1 {
            notices.push(format!(
                "ambiguous exact match: {} versions match the title; refine the title or date",
                matched_versions.len()
            ));
        }
        let mut hits = Vec::new();
        let mut seen = HashSet::new();
        let mut found_article = query_article.is_none();
        for version_id in matched_versions {
            let blocks = if let Some(article) = &query_article {
                self.blocks_for_article(version_id, article)?
            } else {
                self.blocks_for_version(version_id)?
            };
            found_article |= !blocks.is_empty();
            for block in blocks {
                if !seen.insert(block.block_id) {
                    continue;
                }
                hits.push(SearchHit {
                    block_id: block.block_id,
                    legal_unit_id: block.legal_unit_id,
                    version_id: block.version_id,
                    generation_id,
                    excerpt: truncate_chars(&block.text, SEARCH_EXCERPT_CHAR_LIMIT),
                    title: block.title,
                    document_title: block.document_title,
                    excerpt_highlight: None,
                    source_kind: block.source_kind,
                    source_id: block.source_id,
                    source_url: block.source_url,
                    jurisdiction: block.jurisdiction,
                    tags: block.tags,
                    exact_match: is_literal_lookup,
                    lexical_rank: None,
                    dense_rank: None,
                    dense_similarity: None,
                    fused_score: None,
                    authority_status: block.authority_status,
                    effective_from: block.effective_from,
                    effective_to: block.effective_to,
                });
            }
        }
        if !found_article {
            notices.push("exact title matched, but the requested article was not found".into());
        }
        hits.sort_by(|left, right| {
            left.version_id
                .cmp(&right.version_id)
                .then_with(|| left.block_id.cmp(&right.block_id))
        });
        Ok((hits, notices))
    }

    fn blocks_for_article(
        &self,
        version_id: LegalVersionId,
        article: &str,
    ) -> Result<Vec<StoredBlock>> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT DISTINCT u.unit_key, b.id
                 FROM legal_units u
                 JOIN block_revisions b ON b.legal_unit_id = u.id
                 WHERE u.version_id = ?1
                 ORDER BY b.id",
            )
            .map_err(storage)?;
        let rows = statement
            .query_map([version_id.to_string()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(storage)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)?;
        let mut blocks = Vec::new();
        for (unit_key, block_id) in rows {
            if normalize_article_key(&unit_key).as_deref() != Some(article) {
                continue;
            }
            let block_id = BlockRevisionId::from_str_checked(&block_id).map_err(storage)?;
            if let Some(block) = self.canonical_block(block_id)? {
                blocks.push(block);
            }
        }
        Ok(blocks)
    }

    #[must_use]
    pub fn generation_placeholder(&self) -> GenerationId {
        GenerationId::new()
    }

    pub(crate) fn all_blocks(&self) -> Result<Vec<StoredBlock>> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT
                    b.id, b.legal_unit_id, b.version_id, b.title, v.title, b.text,
                    b.source_kind, u.unit_key,
                    (SELECT r.source_url FROM representations r
                     WHERE r.version_id = v.id ORDER BY r.imported_at, r.id LIMIT 1),
                    b.parser_version, v.authority_status, v.effective_from, v.effective_to,
                    v.source_id, v.jurisdiction, v.tags
                 FROM block_revisions b
                 JOIN legal_versions v ON v.id = b.version_id
                 JOIN works w ON w.id = v.work_id
                 LEFT JOIN legal_units u ON u.id = b.legal_unit_id
                 WHERE v.deleted_at IS NULL AND w.deleted_at IS NULL
                 ORDER BY v.created_at, b.version_id, b.ordinal, b.id",
            )
            .map_err(storage)?;
        let mapped = statement
            .query_map([], row_to_stored_block)
            .map_err(storage)?;
        mapped
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    fn canonical_block(&self, block_id: BlockRevisionId) -> Result<Option<StoredBlock>> {
        self.connection
            .query_row(
                "SELECT
                    b.id, b.legal_unit_id, b.version_id, b.title, v.title, b.text,
                    b.source_kind, u.unit_key,
                    (SELECT r.source_url FROM representations r
                     WHERE r.version_id = v.id ORDER BY r.imported_at, r.id LIMIT 1),
                    b.parser_version, v.authority_status, v.effective_from, v.effective_to,
                    v.source_id, v.jurisdiction, v.tags
                 FROM block_revisions b
                 JOIN legal_versions v ON v.id = b.version_id
                 JOIN works w ON w.id = v.work_id
                 LEFT JOIN legal_units u ON u.id = b.legal_unit_id
                 WHERE b.id = ?1 AND v.deleted_at IS NULL AND w.deleted_at IS NULL",
                [block_id.to_string()],
                row_to_stored_block,
            )
            .optional()
            .map_err(storage)
    }
}

fn process_writers() -> &'static Mutex<HashSet<PathBuf>> {
    PROCESS_WRITERS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn metadata_filter_expression(filters: &SearchFilters) -> String {
    let mut clauses = Vec::new();
    if let Some(source_kind) = filters.source_kind {
        clauses.push(format!(
            "source_kind = '{}'",
            escape_sql_literal(source_kind.as_str())
        ));
    }
    if let Some(source_id) = filters.source_id.as_deref() {
        clauses.push(format!(
            "lower(source_id) = '{}'",
            escape_sql_literal(source_id)
        ));
    }
    if let Some(jurisdiction) = filters.jurisdiction.as_deref() {
        clauses.push(format!(
            "jurisdiction = '{}'",
            escape_sql_literal(jurisdiction)
        ));
    }
    for tag in &filters.include_tags {
        clauses.push(format!(
            "contains(tags, '{}')",
            escape_sql_literal(&format!("|{tag}|"))
        ));
    }
    for tag in &filters.exclude_tags {
        clauses.push(format!(
            "NOT contains(tags, '{}')",
            escape_sql_literal(&format!("|{tag}|"))
        ));
    }
    clauses.join(" AND ")
}

fn escape_sql_literal(value: &str) -> String {
    value.replace('\'', "''")
}

fn filter_notice(filters: &SearchFilters) -> String {
    let mut parts = Vec::new();
    if let Some(source_kind) = filters.source_kind {
        parts.push(format!("source_kind={}", source_kind.as_str()));
    }
    if let Some(source_id) = filters.source_id.as_deref() {
        parts.push(format!("source_id={source_id}"));
    }
    if let Some(jurisdiction) = filters.jurisdiction.as_deref() {
        parts.push(format!("jurisdiction={jurisdiction}"));
    }
    if !filters.include_tags.is_empty() {
        parts.push(format!("include_tags=[{}]", filters.include_tags.join(",")));
    }
    if !filters.exclude_tags.is_empty() {
        parts.push(format!("exclude_tags=[{}]", filters.exclude_tags.join(",")));
    }
    format!("metadata filters applied: {}", parts.join(", "))
}

fn metadata_matches_filters(block: &StoredBlock, filters: &SearchFilters) -> bool {
    metadata_matches_fields(
        block.source_kind,
        &block.source_id,
        block.jurisdiction.as_deref(),
        &block.tags,
        filters,
    )
}

fn metadata_matches_fields(
    source_kind: SourceKind,
    source_id: &str,
    jurisdiction: Option<&str>,
    tags: &[String],
    filters: &SearchFilters,
) -> bool {
    filters
        .source_kind
        .is_none_or(|expected| expected == source_kind)
        && filters
            .source_id
            .as_deref()
            .is_none_or(|expected| expected == source_id.trim().to_lowercase())
        && filters
            .jurisdiction
            .as_deref()
            .is_none_or(|expected| jurisdiction == Some(expected))
        && filters
            .include_tags
            .iter()
            .all(|tag| tags.iter().any(|candidate| candidate == tag))
        && filters
            .exclude_tags
            .iter()
            .all(|tag| tags.iter().all(|candidate| candidate != tag))
}

fn row_to_stored_block(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredBlock> {
    Ok(StoredBlock {
        block_id: BlockRevisionId::from_str_checked(&row.get::<_, String>(0)?)?,
        legal_unit_id: row
            .get::<_, Option<String>>(1)?
            .map(|value| LegalUnitId::from_str_checked(&value))
            .transpose()?,
        version_id: LegalVersionId::from_str_checked(&row.get::<_, String>(2)?)?,
        title: row.get(3)?,
        document_title: row.get(4)?,
        text: row.get(5)?,
        source_kind: parse_source_kind(row.get::<_, String>(6)?.as_str())?,
        unit_key: row.get(7)?,
        source_url: row.get(8)?,
        parser_version: row.get(9)?,
        authority_status: parse_authority_status(row.get::<_, String>(10)?.as_str())?,
        effective_from: row
            .get::<_, Option<String>>(11)?
            .map(|value| parse_date(&value))
            .transpose()?,
        effective_to: row
            .get::<_, Option<String>>(12)?
            .map(|value| parse_date(&value))
            .transpose()?,
        source_id: row.get(13)?,
        jurisdiction: row.get(14)?,
        tags: parse_tags_column(&row.get::<_, String>(15)?)?,
    })
}

fn parse_tags_column(value: &str) -> rusqlite::Result<Vec<String>> {
    serde_json::from_str(value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("invalid tags JSON: {error}"),
            )),
        )
    })
}

fn truncate_chars(value: &str, limit: usize) -> String {
    value.chars().take(limit).collect()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EvidenceReason {
    ExactMatch,
    LexicalMatch,
    DenseSemanticMatch,
    DenseAndTextualMatch,
    StrongTextualOverlap,
    NoCandidates,
    DenseUncalibrated,
    DenseBelowThreshold,
    DenseNeedsTextualSupport,
    LexicalBelowThreshold,
    UnresolvedLegalReference,
    GenericQuery,
    JurisdictionMismatch,
    ImpossibleScenario,
    UnsupportedClaimDirection,
    UnverifiedComplexClaim,
    MissingRequestedValue,
    DirectFloorEvidence,
    PolarityMismatch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OverlapKind {
    CjkBigrams,
    LatinWords,
}

impl OverlapKind {
    const fn label(self) -> &'static str {
        match self {
            Self::CjkBigrams => "distinctive CJK bigrams",
            Self::LatinWords => "content words",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct TextualOverlap {
    kind: OverlapKind,
    matched: usize,
    total: usize,
    runs: usize,
}

impl TextualOverlap {
    fn is_strong(self, policy: &EvidencePolicy) -> bool {
        let cjk = &policy.cjk_overlap;
        let latin = &policy.latin_overlap;
        match self.kind {
            OverlapKind::CjkBigrams => {
                let coverage = self.matched.saturating_mul(100);
                self.matched >= cjk.strong_min_bigrams
                    && (self.runs >= cjk.strong_min_runs
                        || (self.matched >= cjk.strong_exact_phrase_min_bigrams
                            && coverage
                                >= self
                                    .total
                                    .saturating_mul(cjk.strong_exact_phrase_min_coverage_percent)))
                    && coverage >= self.total.saturating_mul(cjk.strong_min_coverage_percent)
            }
            OverlapKind::LatinWords => {
                self.matched >= latin.strong_min_words
                    && self.matched.saturating_mul(100)
                        >= self.total.saturating_mul(latin.strong_min_coverage_percent)
            }
        }
    }

    fn is_very_strong(self, policy: &EvidencePolicy) -> bool {
        let cjk = &policy.cjk_overlap;
        let latin = &policy.latin_overlap;
        match self.kind {
            OverlapKind::CjkBigrams => {
                let coverage = self.matched.saturating_mul(100);
                self.matched >= cjk.very_strong_min_bigrams
                    && (self.runs >= cjk.strong_min_runs
                        || (self.matched >= cjk.strong_exact_phrase_min_bigrams
                            && coverage
                                >= self.total.saturating_mul(
                                    cjk.very_strong_exact_phrase_min_coverage_percent,
                                )))
                    && coverage
                        >= self
                            .total
                            .saturating_mul(cjk.very_strong_min_coverage_percent)
            }
            OverlapKind::LatinWords => {
                self.matched >= latin.very_strong_min_words
                    && self.matched.saturating_mul(100)
                        >= self
                            .total
                            .saturating_mul(latin.very_strong_min_coverage_percent)
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct EvidenceDecision {
    status: EvidenceStatus,
    reason: EvidenceReason,
    dense_anchor_similarity: Option<f64>,
    threshold: Option<f64>,
    overlap: Option<TextualOverlap>,
}

fn evidence_threshold_for_model(
    mode: RetrievalMode,
    model: &dyn EmbeddingModel,
    policy: &EvidencePolicy,
) -> Option<f64> {
    if mode != RetrievalMode::Hybrid {
        return None;
    }
    let calibrated_default = model.dense_evidence_threshold()?;
    Some(
        model
            .evidence_policy_model_id()
            .and_then(|model_id| policy.dense.model_thresholds.get(model_id).copied())
            .unwrap_or(calibrated_default),
    )
}

#[cfg(test)]
fn assess_evidence(
    query: &str,
    hits: &[SearchHit],
    threshold: Option<f64>,
    dense_anchor_hint: Option<f64>,
) -> EvidenceDecision {
    assess_evidence_with_policy(
        hits,
        threshold,
        dense_anchor_hint,
        query,
        EvidencePolicy::compiled_default(),
    )
}

#[cfg(test)]
fn assess_evidence_with_anchor(
    hits: &[SearchHit],
    threshold: Option<f64>,
    dense_anchor_hint: Option<f64>,
    query: &str,
) -> EvidenceDecision {
    assess_evidence_with_policy(
        hits,
        threshold,
        dense_anchor_hint,
        query,
        EvidencePolicy::compiled_default(),
    )
}

fn assess_evidence_with_policy(
    hits: &[SearchHit],
    threshold: Option<f64>,
    dense_anchor_hint: Option<f64>,
    query: &str,
    policy: &EvidencePolicy,
) -> EvidenceDecision {
    let dense_anchor_similarity = dense_anchor_hint.or_else(|| {
        hits.iter()
            .filter(|hit| hit.dense_rank == Some(1))
            .filter_map(|hit| hit.dense_similarity)
            .max_by(f64::total_cmp)
    });
    let impossible_scenario = impossible_scenario_is_claimed(query, policy);
    if !impossible_scenario
        && !hits.is_empty()
        && let Some(refusal) = claim_direction::refusal(query, hits, policy)
    {
        return EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: match refusal {
                claim_direction::ClaimRefusal::ComplexClaim => {
                    EvidenceReason::UnverifiedComplexClaim
                }
                claim_direction::ClaimRefusal::Direction => {
                    EvidenceReason::UnsupportedClaimDirection
                }
            },
            dense_anchor_similarity,
            threshold,
            overlap: None,
        };
    }
    if !hits.is_empty() && location_evidence::missing_requested_value(query, hits) {
        return EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: EvidenceReason::MissingRequestedValue,
            dense_anchor_similarity,
            threshold,
            overlap: None,
        };
    }
    if !impossible_scenario && hits.iter().any(|hit| hit.exact_match) {
        return EvidenceDecision {
            status: EvidenceStatus::Sufficient,
            reason: EvidenceReason::ExactMatch,
            dense_anchor_similarity: None,
            threshold,
            overlap: None,
        };
    }
    if hits.is_empty() {
        return EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: EvidenceReason::NoCandidates,
            dense_anchor_similarity,
            threshold,
            overlap: None,
        };
    }
    if canonical_exact_reference_is_unresolved(query, policy) {
        return EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: EvidenceReason::UnresolvedLegalReference,
            dense_anchor_similarity,
            threshold,
            overlap: None,
        };
    }
    if explicit_legal_title_is_unresolved(query, hits, policy) {
        return EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: EvidenceReason::UnresolvedLegalReference,
            dense_anchor_similarity,
            threshold,
            overlap: None,
        };
    }
    if article_reference_is_unresolved(query, hits, policy) {
        return EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: EvidenceReason::UnresolvedLegalReference,
            dense_anchor_similarity,
            threshold,
            overlap: None,
        };
    }
    if impossible_scenario {
        return EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: EvidenceReason::ImpossibleScenario,
            dense_anchor_similarity,
            threshold,
            overlap: None,
        };
    }
    let best_overlap = best_textual_overlap(query, hits, policy);
    if !has_distinctive_query_signal(query, policy) {
        return EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: EvidenceReason::GenericQuery,
            dense_anchor_similarity,
            threshold,
            overlap: best_overlap,
        };
    }
    if jurisdiction_evidence_is_missing(query, hits, policy) {
        return EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: EvidenceReason::JurisdictionMismatch,
            dense_anchor_similarity,
            threshold,
            overlap: best_overlap,
        };
    }
    let polarity_mismatch = polarity_evidence_mismatches(query, hits, policy);
    if !polarity_mismatch && location_evidence::supports(query, hits) {
        return EvidenceDecision {
            status: EvidenceStatus::Sufficient,
            reason: EvidenceReason::DirectFloorEvidence,
            dense_anchor_similarity,
            threshold,
            overlap: best_overlap,
        };
    }
    let has_dense_neighbours =
        dense_anchor_similarity.is_some() || hits.iter().any(|hit| hit.dense_rank.is_some());
    let Some(threshold) = threshold else {
        if let Some(overlap) = best_overlap.filter(|overlap| {
            overlap.is_very_strong(policy) || (overlap.is_strong(policy) && !polarity_mismatch)
        }) {
            return EvidenceDecision {
                status: EvidenceStatus::Sufficient,
                reason: EvidenceReason::LexicalMatch,
                dense_anchor_similarity,
                threshold: None,
                overlap: Some(overlap),
            };
        }
        return EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: if polarity_mismatch
                && best_overlap.is_some_and(|overlap| overlap.is_strong(policy))
            {
                EvidenceReason::PolarityMismatch
            } else if has_dense_neighbours {
                EvidenceReason::DenseUncalibrated
            } else {
                EvidenceReason::LexicalBelowThreshold
            },
            dense_anchor_similarity,
            threshold: None,
            overlap: best_overlap,
        };
    };
    let similarity = dense_anchor_similarity.unwrap_or(f64::NEG_INFINITY);
    let semantic_only_threshold = threshold + policy.dense.semantic_only_margin;
    let polarity_override_threshold = threshold + policy.dense.polarity_override_margin;
    if similarity >= semantic_only_threshold
        && (!polarity_mismatch || similarity >= polarity_override_threshold)
    {
        EvidenceDecision {
            status: EvidenceStatus::Sufficient,
            reason: EvidenceReason::DenseSemanticMatch,
            dense_anchor_similarity,
            threshold: Some(threshold),
            overlap: best_overlap,
        }
    } else if similarity >= threshold {
        if let Some(overlap) = best_overlap.filter(|overlap| overlap.is_strong(policy)) {
            if polarity_mismatch && !overlap.is_very_strong(policy) {
                EvidenceDecision {
                    status: EvidenceStatus::Insufficient,
                    reason: EvidenceReason::PolarityMismatch,
                    dense_anchor_similarity,
                    threshold: Some(threshold),
                    overlap: Some(overlap),
                }
            } else {
                EvidenceDecision {
                    status: EvidenceStatus::Sufficient,
                    reason: EvidenceReason::DenseAndTextualMatch,
                    dense_anchor_similarity,
                    threshold: Some(threshold),
                    overlap: Some(overlap),
                }
            }
        } else if polarity_mismatch {
            EvidenceDecision {
                status: EvidenceStatus::Insufficient,
                reason: EvidenceReason::PolarityMismatch,
                dense_anchor_similarity,
                threshold: Some(threshold),
                overlap: best_overlap,
            }
        } else {
            EvidenceDecision {
                status: EvidenceStatus::Insufficient,
                reason: EvidenceReason::DenseNeedsTextualSupport,
                dense_anchor_similarity,
                threshold: Some(threshold),
                overlap: best_overlap,
            }
        }
    } else if let Some(overlap) = best_overlap.filter(|overlap| {
        if polarity_mismatch {
            overlap.is_very_strong(policy)
        } else {
            overlap.is_very_strong(policy)
                || (overlap.is_strong(policy)
                    && similarity >= threshold - policy.dense.textual_floor_margin)
        }
    }) {
        EvidenceDecision {
            status: EvidenceStatus::Sufficient,
            reason: EvidenceReason::StrongTextualOverlap,
            dense_anchor_similarity,
            threshold: Some(threshold),
            overlap: Some(overlap),
        }
    } else if polarity_mismatch && best_overlap.is_some_and(|overlap| overlap.is_strong(policy)) {
        EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: EvidenceReason::PolarityMismatch,
            dense_anchor_similarity,
            threshold: Some(threshold),
            overlap: best_overlap,
        }
    } else {
        EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: EvidenceReason::DenseBelowThreshold,
            dense_anchor_similarity,
            threshold: Some(threshold),
            overlap: best_overlap,
        }
    }
}

#[cfg(test)]
fn strong_textual_overlap(query: &str, hits: &[SearchHit]) -> Option<TextualOverlap> {
    strong_textual_overlap_with_policy(query, hits, EvidencePolicy::compiled_default())
}

#[cfg(test)]
fn strong_textual_overlap_with_policy(
    query: &str,
    hits: &[SearchHit],
    policy: &EvidencePolicy,
) -> Option<TextualOverlap> {
    best_textual_overlap(query, hits, policy).filter(|overlap| overlap.is_strong(policy))
}

fn best_textual_overlap(
    query: &str,
    hits: &[SearchHit],
    policy: &EvidencePolicy,
) -> Option<TextualOverlap> {
    let query_bigrams = distinctive_cjk_bigrams(query, policy);
    let query_words = latin_words(query, policy);
    let mut best: Option<TextualOverlap> = None;

    for hit in hits {
        let text = format!("{} {} {}", hit.document_title, hit.title, hit.excerpt);
        if !query_bigrams.is_empty() {
            let candidate_bigrams = all_cjk_bigrams(&text, policy);
            let matched = query_bigrams.intersection(&candidate_bigrams).count();
            let total = query_bigrams.len();
            let runs = matched_cjk_bigram_runs(query, &query_bigrams, &candidate_bigrams, policy);
            if matched > 0 {
                consider_overlap(
                    &mut best,
                    TextualOverlap {
                        kind: OverlapKind::CjkBigrams,
                        matched,
                        total,
                        runs,
                    },
                );
            }
        }
        if !query_words.is_empty() {
            let candidate_words = latin_words(&text, policy);
            let matched = query_words.intersection(&candidate_words).count();
            let total = query_words.len();
            if matched > 0 {
                consider_overlap(
                    &mut best,
                    TextualOverlap {
                        kind: OverlapKind::LatinWords,
                        matched,
                        total,
                        runs: matched,
                    },
                );
            }
        }
    }
    best
}

fn has_distinctive_query_signal(query: &str, policy: &EvidencePolicy) -> bool {
    !distinctive_cjk_bigrams(query, policy).is_empty() || !latin_words(query, policy).is_empty()
}

fn canonical_exact_reference_is_unresolved(query: &str, policy: &EvidencePolicy) -> bool {
    if parse_citation_question(query).is_some() {
        return false;
    }
    let Some(parsed) = parse_exact_query(query) else {
        return false;
    };
    let lower = query.to_lowercase();
    let has_natural_language = policy
        .lexicons
        .human_language_cues
        .iter()
        .any(|cue| lower.contains(cue));
    !has_natural_language
        && parsed.title.chars().count() <= policy.title_parsing.max_title_chars
        && has_legal_title_suffix(&parsed.title, policy)
}

// A source-seeking claim must be supported by the referenced hit itself.
// A secondary instrument may be cited explicitly within the operative text.
fn matches_claim_reference(query: &str, hit: &SearchHit, policy: &EvidencePolicy) -> bool {
    if let Some(key) = query_article_key(query)
        && detect_article_key(&hit.title).and_then(|article| normalize_article_key(&article))
            != Some(key)
    {
        return false;
    }
    !explicit_legal_title_is_unresolved(query, std::slice::from_ref(hit), policy)
}

fn explicit_legal_title_is_unresolved(
    query: &str,
    hits: &[SearchHit],
    policy: &EvidencePolicy,
) -> bool {
    explicit_legal_title_mentions(query, policy)
        .iter()
        .any(|mention| {
            !hits.iter().any(|hit| {
                title_matches(&hit.document_title, mention)
                    || title_matches(&hit.title, mention)
                    || normalized_contains(&hit.document_title, mention)
                    || normalized_contains(&hit.title, mention)
                    || (["按", "依照", "按照", "根据"]
                        .iter()
                        .any(|p| query.contains(&format!("{p}{mention}的规定")))
                        && [
                            format!("《{mention}》"),
                            format!("《中华人民共和国{mention}》"),
                        ]
                        .iter()
                        .any(|title| hit.excerpt.contains(title)))
            })
        })
}

fn article_reference_is_unresolved(
    query: &str,
    hits: &[SearchHit],
    policy: &EvidencePolicy,
) -> bool {
    if let Some(reference) = parse_citation_question(query) {
        return !hits.iter().any(|hit| {
            title_matches(&hit.document_title, &reference.title)
                && detect_article_key(&hit.title).and_then(|key| normalize_article_key(&key))
                    == reference.article
        });
    }
    let Some(article_key) = query_article_key(query) else {
        return false;
    };
    let chars: Vec<char> = query.chars().collect();
    let has_explicit_title = !explicit_legal_title_mentions(query, policy).is_empty()
        || extract_title_before_article(&chars, policy).is_some();
    if !has_explicit_title {
        return false;
    }
    !hits.iter().any(|hit| {
        detect_article_key(&hit.title)
            .and_then(|key| normalize_article_key(&key))
            .is_some_and(|key| key == article_key)
    })
}

fn query_article_key(query: &str) -> Option<String> {
    let chars: Vec<char> = query.chars().collect();
    for (index, character) in chars.iter().enumerate() {
        if *character != '条' {
            continue;
        }
        let mut start = index;
        while start > 0 && is_article_numeral_char(chars[start - 1]) {
            start -= 1;
        }
        if start == index || is_interrogative_article(&chars, start, index) {
            continue;
        }
        let number: String = chars[start..index].iter().collect();
        let Some(number) = parse_article_number(&number) else {
            continue;
        };
        let mut key = number.to_string();
        if let Some(part) = query_article_suffix(&chars, index + 1) {
            key.push('-');
            key.push_str(&part.to_string());
        }
        return Some(key);
    }
    None
}

// Keep scanning after 哪一条. There may still be a real reference later.
fn is_interrogative_article(chars: &[char], start: usize, end: usize) -> bool {
    start > 0 && chars[start - 1] == '哪' && chars[start..end] == ['一']
}

fn query_article_suffix(chars: &[char], start: usize) -> Option<u32> {
    if chars.get(start) != Some(&'之') {
        return None;
    }
    let mut end = start + 1;
    while end < chars.len() && is_article_numeral_char(chars[end]) {
        end += 1;
    }
    if end == start + 1 {
        return None;
    }
    let part: String = chars[start + 1..end].iter().collect();
    parse_article_number(&part).filter(|part| *part > 0)
}

fn parse_article_number(value: &str) -> Option<u32> {
    if value.is_empty() {
        return None;
    }
    if value.chars().all(|character| character.is_ascii_digit()) {
        return value.parse::<u32>().ok().filter(|number| *number > 0);
    }
    let mut total = 0_u32;
    let mut current_digit: Option<u32> = None;
    let mut saw_any = false;
    for character in value.chars() {
        let digit = match character {
            '零' | '〇' => Some(0),
            '一' => Some(1),
            '二' | '两' => Some(2),
            '三' => Some(3),
            '四' => Some(4),
            '五' => Some(5),
            '六' => Some(6),
            '七' => Some(7),
            '八' => Some(8),
            '九' => Some(9),
            _ => None,
        };
        if let Some(digit) = digit {
            if digit == 0 {
                if current_digit.is_some() {
                    return None;
                }
                saw_any = true;
                continue;
            }
            if current_digit.is_some() {
                return None;
            }
            current_digit = Some(digit);
            saw_any = true;
            continue;
        }
        let unit = match character {
            '十' => 10,
            '百' => 100,
            '千' => 1000,
            _ => return None,
        };
        let digit = current_digit.take().unwrap_or(1);
        total = total.checked_add(digit.checked_mul(unit)?)?;
        saw_any = true;
    }
    if let Some(digit) = current_digit {
        total = total.checked_add(digit)?;
    }
    saw_any.then_some(total).filter(|number| *number > 0)
}

fn explicit_legal_title_mentions(query: &str, policy: &EvidencePolicy) -> Vec<String> {
    let chars: Vec<char> = query.chars().collect();
    let mut mentions = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '《' {
            let start = index + 1;
            let mut end = start;
            while end < chars.len() && chars[end] != '》' {
                end += 1;
            }
            if end < chars.len() {
                let mention = normalize_legal_title(&chars[start..end].iter().collect::<String>());
                if valid_legal_title_mention(&mention, policy) {
                    push_unique(&mut mentions, mention);
                }
                index = end + 1;
                continue;
            }
        }
        index += 1;
    }

    let nation: Vec<char> = "中华人民共和国".chars().collect();
    let mut index = 0;
    while index + nation.len() <= chars.len() {
        if chars[index..index + nation.len()] == nation {
            if let Some(mention) = extract_title_after_nation(&chars, index, policy) {
                push_unique(&mut mentions, mention);
            }
            index += nation.len();
        } else {
            index += 1;
        }
    }

    if let Some(mention) = extract_title_before_article(&chars, policy) {
        push_unique(&mut mentions, mention);
    }
    for mention in extract_short_titles_at_boundaries(&chars, policy) {
        push_unique(&mut mentions, mention);
    }
    mentions
}

// Unquoted narrative references can start with a country name. A
// comparison to this law or a predicate about that country is not a title.
fn narrative_reference(value: &str) -> bool {
    (value.trim_end_matches("规定").ends_with("本法")
        && !value.trim_end_matches("规定").ends_with("基本法"))
        || (value.starts_with("中华人民共和国实行") && value.ends_with("的规定"))
}

fn extract_title_after_nation(
    chars: &[char],
    prefix_start: usize,
    policy: &EvidencePolicy,
) -> Option<String> {
    let mut buffer = String::new();
    for (offset, character) in chars
        .iter()
        .skip(prefix_start)
        .take(policy.title_parsing.after_nation_max_chars)
        .enumerate()
    {
        if is_cjk(*character) || character.is_ascii_alphanumeric() {
            buffer.push(*character);
        } else {
            break;
        }
        if !narrative_reference(&buffer)
            && valid_legal_title_mention(&buffer, policy)
            && legal_title_boundary_at(chars, prefix_start + offset + 1, policy)
        {
            return Some(normalize_legal_title(&buffer));
        }
    }
    None
}

fn extract_title_before_article(chars: &[char], policy: &EvidencePolicy) -> Option<String> {
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '条' {
            index += 1;
            continue;
        }
        let mut start = index;
        while start > 0 && is_article_numeral_char(chars[start - 1]) {
            start -= 1;
        }
        if is_interrogative_article(chars, start, index) {
            index += 1;
            continue;
        }
        if start > 0 && chars[start - 1] == '第' {
            start -= 1;
        } else if start == index {
            index += 1;
            continue;
        }
        let mut title_start = start;
        while title_start > 0
            && start - title_start < policy.title_parsing.before_article_max_chars
            && (is_cjk(chars[title_start - 1]) || chars[title_start - 1].is_ascii_alphanumeric())
        {
            title_start -= 1;
        }
        let raw: String = chars[title_start..start].iter().collect();
        let mention = strip_legal_context(&raw, policy);
        if valid_legal_title_mention(&mention, policy) {
            return Some(mention);
        }
        index += 1;
    }
    None
}

fn extract_short_titles_at_boundaries(chars: &[char], policy: &EvidencePolicy) -> Vec<String> {
    let mut mentions = Vec::new();
    for (end, character) in chars.iter().enumerate() {
        if !is_cjk(*character) || !legal_title_boundary_at(chars, end + 1, policy) {
            continue;
        }
        // “法律适用问题” is a topic. Keep predicate uses such as “星港法律适用于…”
        // and “星港法律适用吗”, and leave explicitly marked titles to their own scans.
        if chars[..=end].ends_with(&['法', '律'])
            && chars[end + 1..].starts_with(&['适', '用'])
            && chars.get(end + 3) != Some(&'于')
            && !legal_title_boundary_at(chars, end + 3, policy)
        {
            continue;
        }
        let mut start = end + 1;
        while start > 0
            && end + 1 - start < policy.title_parsing.short_at_boundary_max_chars
            && (is_cjk(chars[start - 1]) || chars[start - 1].is_ascii_alphanumeric())
        {
            start -= 1;
        }
        let raw: String = chars[start..=end].iter().collect();
        // A consultation asks for an authority's views. Explicit 《…》 titles
        // are always captured separately, even when they include these words.
        if narrative_reference(&raw)
            || (raw.ends_with("的意见") && raw.contains("征求"))
            || raw.ends_with("方法")
        {
            continue;
        }
        // A verb ending in “批准” can introduce the object of a lookup.
        // Keep explicitly quoted instruments and genuine authority titles.
        if (raw.ends_with("批准的规定") && raw.contains("报"))
            || (raw.ends_with("合法") && chars[end + 1..].starts_with(&['有', '效']))
            || raw.ends_with("遵守法律")
            || raw.ends_with("遵守中国法律")
        {
            continue;
        }
        // Ordinary genitives such as “应当具备主管部门规定的条件”
        // identify a condition in the claim, not a second legal instrument.
        if raw.ends_with("规定") && (chars.get(end + 1) == Some(&'的') || raw.ends_with("的规定"))
        {
            let clause_start = chars[..start]
                .iter()
                .rposition(|&c| !is_cjk(c) && !c.is_ascii_alphanumeric())
                .map_or(0, |index| index + 1);
            let clause: String = chars[clause_start..=end].iter().collect();
            if ["应当", "应具备", "必须", "可以", "须经"]
                .iter()
                .any(|modal| clause.contains(modal))
            {
                continue;
            }
        }
        let raw = raw
            .strip_prefix("按照")
            .or_else(|| raw.strip_prefix('按'))
            .unwrap_or(&raw);
        let raw = if matches!(chars.get(end + 1), Some('中' | '里')) {
            raw.strip_prefix('在').unwrap_or(raw)
        } else {
            raw
        };
        let mention = strip_legal_context(raw, policy);
        if valid_legal_title_mention(&mention, policy) {
            push_unique(&mut mentions, mention);
        }
    }
    mentions
}

fn legal_title_boundary_at(chars: &[char], index: usize, policy: &EvidencePolicy) -> bool {
    let Some(character) = chars.get(index) else {
        return true;
    };
    if !is_cjk(*character) && !character.is_ascii_alphanumeric() {
        return true;
    }
    if chars[index..].starts_with(&['哪', '一', '条']) || chars[index..].starts_with(&['哪', '条'])
    {
        return true;
    }
    let tail: String = chars
        .iter()
        .skip(index)
        .take(policy.title_parsing.boundary_lookahead_chars)
        .collect();
    policy
        .lexicons
        .legal_title_boundaries
        .iter()
        .any(|boundary| tail.starts_with(boundary))
}

fn valid_legal_title_mention(value: &str, policy: &EvidencePolicy) -> bool {
    let length = value.chars().count();
    if !(policy.title_parsing.min_title_chars..=policy.title_parsing.max_title_chars)
        .contains(&length)
        || policy
            .title_parsing
            .invalid_legal_title_mentions
            .iter()
            .any(|invalid| value == invalid)
    {
        return false;
    }
    let weak_suffix = policy
        .title_parsing
        .weak_suffixes
        .iter()
        .any(|suffix| value.ends_with(suffix));
    if weak_suffix
        && !policy
            .title_parsing
            .authorities
            .iter()
            .any(|authority| value.contains(authority))
    {
        return false;
    }
    has_legal_title_suffix(value, policy)
}

fn has_legal_title_suffix(value: &str, policy: &EvidencePolicy) -> bool {
    policy
        .lexicons
        .legal_title_suffixes
        .iter()
        .any(|suffix| value.ends_with(suffix))
}

fn strip_legal_context(value: &str, policy: &EvidencePolicy) -> String {
    let normalized = normalize_legal_title(value);
    let mut candidate = normalized.as_str();
    for marker in &policy.title_parsing.context_markers {
        if let Some(position) = candidate.rfind(marker.as_str()) {
            // Preserve the compound inside a title such as “…法律适用法”.
            if marker == "适用"
                && candidate[..position].ends_with("法律")
                && candidate[position..].starts_with("适用法")
            {
                continue;
            }
            candidate = &candidate[position + marker.len()..];
        }
    }
    if let Some(stripped) =
        candidate.strip_prefix(policy.title_parsing.domestic_short_prefix.as_str())
    {
        candidate = stripped;
    }
    normalize_legal_title(candidate)
}

fn normalize_legal_title(value: &str) -> String {
    value
        .chars()
        .filter(|character| is_cjk(*character) || character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn normalized_contains(haystack: &str, needle: &str) -> bool {
    let normalized = normalize_legal_title(haystack);
    !needle.is_empty() && normalized.contains(needle)
}

fn push_unique(values: &mut Vec<String>, value: String) {
    if !values.contains(&value) {
        values.push(value);
    }
}

fn is_article_numeral_char(character: char) -> bool {
    character.is_ascii_digit()
        || matches!(
            character,
            '零' | '〇'
                | '一'
                | '二'
                | '两'
                | '三'
                | '四'
                | '五'
                | '六'
                | '七'
                | '八'
                | '九'
                | '十'
                | '百'
                | '千'
        )
}

fn jurisdiction_evidence_is_missing(
    query: &str,
    hits: &[SearchHit],
    policy: &EvidencePolicy,
) -> bool {
    let lower_query = query.to_lowercase();
    let query_words = latin_words(query, policy);
    let groups = &policy.lexicons.foreign_jurisdiction_groups;
    let hinted: Vec<&str> = groups
        .iter()
        .filter(|group| {
            group.aliases.iter().any(|alias| {
                if alias.is_ascii() {
                    if alias.contains(' ') {
                        lower_query.contains(alias)
                    } else {
                        query_words.contains(alias.as_str())
                    }
                } else {
                    lower_query.contains(alias)
                }
            })
        })
        .map(|group| group.code.as_str())
        .collect();
    if hinted.is_empty() {
        return false;
    }
    hinted.iter().any(|code| {
        let aliases = groups
            .iter()
            .find(|group| group.code == **code)
            .map_or(&[][..], |group| group.aliases.as_slice());
        !hits
            .iter()
            .any(|hit| jurisdiction_hit_matches(hit, code, aliases))
    })
}

fn impossible_scenario_is_claimed(query: &str, policy: &EvidencePolicy) -> bool {
    let lower = query.to_lowercase();
    policy
        .lexicons
        .impossible_scenario_cues
        .iter()
        .any(|cue| lower.contains(cue))
}

fn jurisdiction_hit_matches(hit: &SearchHit, code: &str, aliases: &[String]) -> bool {
    let metadata_matches = hit
        .jurisdiction
        .as_deref()
        .is_some_and(|jurisdiction| jurisdiction.eq_ignore_ascii_case(code))
        || hit.tags.iter().any(|tag| tag.eq_ignore_ascii_case(code));
    if metadata_matches {
        return true;
    }
    let text = format!(
        "{} {} {} {}",
        hit.document_title,
        hit.title,
        hit.excerpt,
        hit.jurisdiction.as_deref().unwrap_or_default()
    )
    .to_lowercase();
    aliases.iter().any(|alias| text.contains(alias))
}

fn polarity_evidence_mismatches(query: &str, hits: &[SearchHit], policy: &EvidencePolicy) -> bool {
    let cues = &policy.lexicons.polarity_cues;
    let query_has_cue = cues.iter().any(|cue| query.contains(cue));
    if !query_has_cue {
        return false;
    }
    !hits.iter().any(|hit| {
        let text = format!("{} {} {}", hit.document_title, hit.title, hit.excerpt);
        cues.iter().any(|cue| text.contains(cue))
    })
}

fn matched_cjk_bigram_runs(
    query: &str,
    query_bigrams: &HashSet<String>,
    candidate_bigrams: &HashSet<String>,
    policy: &EvidencePolicy,
) -> usize {
    let mut runs = 0;
    let mut current = Vec::new();
    let sanitized = strip_generic_legal_phrases(query, policy);
    for character in sanitized.chars().chain(std::iter::once(' ')) {
        if is_cjk(character) {
            current.push(character);
            continue;
        }
        let mut previous_matched = false;
        for pair in current.windows(2) {
            let bigram = pair.iter().collect::<String>();
            let matched = query_bigrams.contains(&bigram) && candidate_bigrams.contains(&bigram);
            if matched && !previous_matched {
                runs += 1;
            }
            previous_matched = matched;
        }
        current.clear();
    }
    runs
}

fn consider_overlap(best: &mut Option<TextualOverlap>, candidate: TextualOverlap) {
    if best.is_none_or(|current| {
        ((candidate.matched as u128) * (current.total as u128))
            .cmp(&((current.matched as u128) * (candidate.total as u128)))
            .then_with(|| candidate.matched.cmp(&current.matched))
            .is_gt()
    }) {
        *best = Some(candidate);
    }
}

fn distinctive_cjk_bigrams(value: &str, policy: &EvidencePolicy) -> HashSet<String> {
    cjk_bigrams(&strip_generic_legal_phrases(value, policy), true, policy)
}

fn all_cjk_bigrams(value: &str, policy: &EvidencePolicy) -> HashSet<String> {
    cjk_bigrams(value, false, policy)
}

fn strip_generic_legal_phrases(value: &str, policy: &EvidencePolicy) -> String {
    let mut sanitized = value.to_owned();
    for phrase in &policy.lexicons.generic_legal_bigrams {
        sanitized = sanitized.replace(phrase, " ");
    }
    sanitized
}

fn cjk_bigrams(value: &str, distinctive_only: bool, policy: &EvidencePolicy) -> HashSet<String> {
    let mut result = HashSet::new();
    let mut run = Vec::new();
    for character in value.chars().chain(std::iter::once(' ')) {
        if is_cjk(character) {
            run.push(character);
            continue;
        }
        for pair in run.windows(2) {
            let bigram = pair.iter().collect::<String>();
            if distinctive_only
                && (pair
                    .iter()
                    .all(|character| policy.lexicons.cjk_function_chars.contains(*character))
                    || policy
                        .lexicons
                        .generic_legal_bigrams
                        .iter()
                        .any(|phrase| phrase == &bigram))
            {
                continue;
            }
            result.insert(bigram);
        }
        run.clear();
    }
    result
}

fn latin_words(value: &str, policy: &EvidencePolicy) -> HashSet<String> {
    let mut result = HashSet::new();
    let mut current = String::new();
    for character in value.chars().chain(std::iter::once(' ')) {
        if character.is_ascii_alphanumeric() {
            current.push(character.to_ascii_lowercase());
            continue;
        }
        if !current.is_empty() {
            if current.len() >= 3
                && current.chars().any(|item| item.is_ascii_alphabetic())
                && !policy
                    .lexicons
                    .latin_stop_words
                    .iter()
                    .any(|word| word == &current)
            {
                result.insert(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
    }
    result
}

fn is_cjk(character: char) -> bool {
    matches!(
        character as u32,
        0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff
    )
}

fn push_evidence_notice(
    notices: &mut Vec<String>,
    decision: &EvidenceDecision,
    policy: &EvidencePolicy,
) {
    let overlap = || {
        decision.overlap.unwrap_or(TextualOverlap {
            kind: OverlapKind::CjkBigrams,
            matched: 0,
            total: 0,
            runs: 0,
        })
    };
    let format_overlap = |value: TextualOverlap| {
        format!(
            "matched {} of {} {} in {} distinct runs",
            value.matched,
            value.total,
            value.kind.label(),
            value.runs
        )
    };
    let notice = match decision.reason {
        EvidenceReason::ExactMatch => return,
        EvidenceReason::LexicalMatch => format!(
            "evidence sufficient: deterministic lexical/textual evidence accepted ({})",
            format_overlap(overlap())
        ),
        EvidenceReason::DenseSemanticMatch => format!(
            "evidence sufficient: calibrated dense semantic match accepted above the \
             semantic-only margin \
             (nearest-neighbour cosine similarity {:.4} >= threshold {:.4} + {:.2})",
            decision.dense_anchor_similarity.unwrap_or_default(),
            decision.threshold.unwrap_or_default(),
            policy.dense.semantic_only_margin
        ),
        EvidenceReason::DenseAndTextualMatch => format!(
            "evidence sufficient: calibrated dense match supported by textual overlap \
             (cosine {:.4} >= threshold {:.4}; {})",
            decision.dense_anchor_similarity.unwrap_or_default(),
            decision.threshold.unwrap_or_default(),
            format_overlap(overlap())
        ),
        EvidenceReason::StrongTextualOverlap => format!(
            "evidence sufficient: strong deterministic textual evidence accepted despite \
             low dense similarity ({}; dense cosine {})",
            format_overlap(overlap()),
            decision.dense_anchor_similarity.map_or_else(
                || "unavailable".into(),
                |similarity| format!("{similarity:.4}")
            )
        ),
        EvidenceReason::NoCandidates => {
            "insufficient evidence: no candidate matched exact, lexical, or calibrated dense rules"
                .into()
        }
        EvidenceReason::DenseUncalibrated => {
            "insufficient evidence: dense neighbour only; this embedding model has no calibrated \
             evidence threshold"
                .into()
        }
        EvidenceReason::DenseBelowThreshold => format!(
            "insufficient evidence: nearest-neighbour cosine similarity {} is below calibrated threshold \
             {:.4}",
            decision.dense_anchor_similarity.map_or_else(
                || "unavailable".into(),
                |similarity| format!("{similarity:.4}")
            ),
            decision.threshold.unwrap_or_default()
        ),
        EvidenceReason::DenseNeedsTextualSupport => format!(
            "insufficient evidence: calibrated dense similarity {:.4} meets baseline threshold \
             {:.4} but needs strong textual support for admission (matched {} of {} {})",
            decision.dense_anchor_similarity.unwrap_or_default(),
            decision.threshold.unwrap_or_default(),
            overlap().matched,
            overlap().total,
            overlap().kind.label()
        ),
        EvidenceReason::LexicalBelowThreshold => {
            "insufficient evidence: lexical-only or uncalibrated retrieval lacks strong \
             deterministic textual support"
                .into()
        }
        EvidenceReason::UnresolvedLegalReference => {
            "insufficient evidence: query names a specific legal instrument or article that \
             retrieved evidence does not match"
                .into()
        }
        EvidenceReason::GenericQuery => {
            "insufficient evidence: query contains no distinctive legal terms after generic \
             question and legal vocabulary is removed"
                .into()
        }
        EvidenceReason::JurisdictionMismatch => {
            "insufficient evidence: query names a jurisdiction that retrieved evidence does \
             not support"
                .into()
        }
        EvidenceReason::ImpossibleScenario => {
            "insufficient evidence: query describes an impossible, extraterrestrial, or fictional \
             scenario that the legal corpus cannot support"
                .into()
        }
        EvidenceReason::DirectFloorEvidence => {
            "evidence sufficient: excerpt explicitly locates the named place on a specific floor"
                .into()
        }
        EvidenceReason::UnsupportedClaimDirection => {
            "insufficient evidence: retrieved clauses do not support the claimed permission, \
             prohibition, obligation or exemption with matching scope"
                .into()
        }
        EvidenceReason::MissingRequestedValue => {
            "insufficient evidence: no explicit value for the requested subject and attribute"
                .into()
        }
        EvidenceReason::UnverifiedComplexClaim => {
            "insufficient evidence: no complete retrieved statement directly supports the \
             presupposed rule, including its actors, actions and conditions"
                .into()
        }
        EvidenceReason::PolarityMismatch => {
            "insufficient evidence: query negation or exception cues are absent from the \
             candidate and semantic similarity is not high confidence"
                .into()
        }
    };
    if !notices.iter().any(|existing| existing == &notice) {
        notices.push(notice);
    }
}

fn insert_blocks(
    transaction: &rusqlite::Transaction<'_>,
    version_id: LegalVersionId,
    document: &NewDocument,
    parsed_blocks: &[ParsedBlockInput],
    now: i64,
) -> Result<()> {
    for block in parsed_blocks {
        let ordinal = i64::try_from(block.ordinal)
            .map_err(|_| KbError::InvalidInput("too many blocks for one document".into()))?;
        let unit_key = block
            .unit_key
            .clone()
            .unwrap_or_else(|| format!("paragraph:{ordinal}"));
        let unit_id = LegalUnitId::from_uuid(stable_uuid(
            "legal-unit",
            &format!("{version_id}:{unit_key}"),
        ));
        transaction
            .execute(
                "INSERT OR IGNORE INTO legal_units(
                    id, version_id, unit_key, ordinal, title
                 ) VALUES(?1, ?2, ?3, ?4, ?5)",
                params![
                    unit_id.to_string(),
                    version_id.to_string(),
                    unit_key,
                    ordinal,
                    block.title.clone()
                ],
            )
            .map_err(storage)?;
        let block_key = format!(
            "{version_id}:{unit_key}:{}:{}:{}",
            block.ordinal, document.parser_version, block.text
        );
        let block_id = BlockRevisionId::from_uuid(stable_uuid("block-revision", &block_key));
        transaction
            .execute(
                "INSERT OR IGNORE INTO block_revisions(
                    id, version_id, legal_unit_id, ordinal, title, text,
                    source_kind, parser_version, created_at
                 ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    block_id.to_string(),
                    version_id.to_string(),
                    unit_id.to_string(),
                    ordinal,
                    block.title.clone(),
                    block.text.clone(),
                    document.source_kind.as_str(),
                    document.parser_version,
                    now
                ],
            )
            .map_err(storage)?;
    }
    Ok(())
}

fn split_blocks(text: &str) -> Vec<ParsedBlockInput> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks = Vec::new();
    let mut current = String::new();
    for line in normalized.lines().chain(std::iter::once("")) {
        if line.trim().is_empty() {
            push_block(&mut blocks, &current);
            current.clear();
        } else {
            if !current.is_empty() {
                current.push('\n');
            }
            current.push_str(line.trim());
        }
    }
    if blocks.is_empty() {
        push_block(&mut blocks, text.trim());
    }
    blocks
}

fn push_block(blocks: &mut Vec<ParsedBlockInput>, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let first_line = text.lines().next().unwrap_or(text);
    let unit_key = detect_article_key(first_line);
    let title: String = first_line.chars().take(48).collect();
    blocks.push(ParsedBlockInput {
        ordinal: blocks.len(),
        unit_key,
        title,
        text: text.to_owned(),
    });
}

fn detect_article_key(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    if !trimmed.starts_with('第') {
        return None;
    }
    let article_start = trimmed.find('条')?;
    let article_end = article_start + '条'.len_utf8();
    if trimmed[..article_end].chars().count() > 16 {
        return None;
    }
    Some(trimmed[..article_end].to_owned())
}

fn different_content_representation(
    transaction: &rusqlite::Transaction<'_>,
    version_id: LegalVersionId,
    format: &str,
    hash: &str,
) -> Result<Option<String>> {
    transaction
        .query_row(
            "SELECT id FROM representations
             WHERE version_id = ?1 AND format = ?2 AND object_hash <> ?3
             ORDER BY imported_at, id LIMIT 1",
            params![version_id.to_string(), format, hash],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

fn set_revision(transaction: &rusqlite::Transaction<'_>, revision: u64) -> Result<()> {
    transaction
        .execute(
            "INSERT INTO meta(key, value) VALUES('library_revision', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [revision.to_string()],
        )
        .map_err(storage)?;
    Ok(())
}

fn identity_key(document: &NewDocument, hash: &str) -> String {
    if let Some(external) = document
        .external_version_id
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        format!(
            "{}:{}:external:{}",
            document.source_kind.as_str(),
            document.source_id.trim(),
            external.trim()
        )
    } else {
        format!(
            "{}:{}:import:{}:{}",
            document.source_kind.as_str(),
            document.source_id.trim(),
            document.format.trim(),
            hash
        )
    }
}

fn stable_uuid(namespace: &str, key: &str) -> Uuid {
    let mut hasher = Sha256::new();
    hasher.update(namespace.as_bytes());
    hasher.update([0]);
    hasher.update(key.as_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

fn parse_source_kind(value: &str) -> rusqlite::Result<SourceKind> {
    match value {
        "regulation" => Ok(SourceKind::Regulation),
        "case" => Ok(SourceKind::Case),
        "personal_document" => Ok(SourceKind::PersonalDocument),
        "note" => Ok(SourceKind::Note),
        other => Err(rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown source kind {other}"),
            )),
        )),
    }
}

fn parse_authority_status(value: &str) -> rusqlite::Result<AuthorityStatus> {
    match value {
        "effective" => Ok(AuthorityStatus::Effective),
        "not_yet_effective" => Ok(AuthorityStatus::NotYetEffective),
        "repealed_or_amended" => Ok(AuthorityStatus::RepealedOrAmended),
        "unknown" => Ok(AuthorityStatus::Unknown),
        "conflicting" => Ok(AuthorityStatus::Conflicting),
        other => conversion_error(format!("unknown authority status {other}")),
    }
}

fn parse_date(value: &str) -> rusqlite::Result<Date> {
    Date::parse(value, &Iso8601::DEFAULT).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

fn format_date(value: Date) -> String {
    value.to_string()
}

fn conversion_error<T>(message: impl Into<String>) -> rusqlite::Result<T> {
    Err(rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            message.into(),
        )),
    ))
}

fn parse_generation_status(value: &str) -> rusqlite::Result<GenerationStatus> {
    match value {
        "building" => Ok(GenerationStatus::Building),
        "verified" => Ok(GenerationStatus::Verified),
        "active" => Ok(GenerationStatus::Active),
        "retired" => Ok(GenerationStatus::Retired),
        "failed" => Ok(GenerationStatus::Failed),
        other => Err(rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown generation status {other}"),
            )),
        )),
    }
}

trait IdFromText: Sized {
    fn from_str_checked(value: &str) -> rusqlite::Result<Self>;
}

macro_rules! impl_id_from_text {
    ($($id:ty),+ $(,)?) => {
        $(
            impl IdFromText for $id {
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
        )+
    };
}

impl_id_from_text!(
    WorkId,
    LegalVersionId,
    RepresentationId,
    LegalUnitId,
    BlockRevisionId,
    GenerationId
);

fn decode_generation_inventory(row: GenerationInventoryRow) -> Result<GenerationInventoryItem> {
    let (
        id,
        status,
        revision,
        embedding_fingerprint,
        tokenizer_fingerprint,
        lance_table,
        lance_version,
        expected_items,
        last_error,
        updated_at,
        active_leases,
    ) = row;
    Ok(GenerationInventoryItem {
        info: GenerationInfo {
            id: GenerationId::from_str_checked(&id).map_err(storage)?,
            status: parse_generation_status(&status).map_err(storage)?,
            library_revision: u64::try_from(revision).map_err(|_| {
                KbError::Storage("negative library revision in index generation".into())
            })?,
            embedding_fingerprint,
            tokenizer_fingerprint,
            lance_table,
            lance_version: match lance_version {
                Some(version) => u64::try_from(version).map_err(|_| {
                    KbError::Storage("negative LanceDB version in index generation".into())
                })?,
                None => 0,
            },
            expected_items: u64::try_from(expected_items).map_err(|_| {
                KbError::Storage("negative expected item count in index generation".into())
            })?,
            last_error,
            updated_at: u64::try_from(updated_at)
                .map_err(|_| KbError::Storage("negative generation timestamp".into()))?,
        },
        active_leases: u64::try_from(active_leases)
            .map_err(|_| KbError::Storage("negative generation lease count".into()))?,
    })
}

fn unix_timestamp() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

#[allow(clippy::needless_pass_by_value)]
fn storage(error: rusqlite::Error) -> KbError {
    KbError::Storage(error.to_string())
}

#[allow(clippy::needless_pass_by_value)]
fn io(error: std::io::Error) -> KbError {
    KbError::Storage(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::retrieval::{EmbeddingError, LocalHashEmbedding};
    use crate::{AuthorityFilter, AuthorityStatus};
    use tempfile::tempdir;

    fn document(text: &str) -> NewDocument {
        NewDocument {
            source_kind: SourceKind::Regulation,
            title: "Example Law".into(),
            text: text.into(),
            source_id: "manual".into(),
            external_version_id: Some("v1".into()),
            source_url: Some("https://example.invalid/law/v1".into()),
            format: "text/plain".into(),
            parser_version: "plain-v1".into(),
            authority_status: AuthorityStatus::Effective,
            effective_from: Date::from_calendar_date(2020, time::Month::January, 1).ok(),
            effective_to: None,
            jurisdiction: None,
            tags: Vec::new(),
        }
    }

    #[test]
    fn parsed_binary_import_preserves_original_source_bytes_as_the_object() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let mut input = document("第一条 提取后的正文");
        input.format =
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document".into();
        input.parser_version = "lawkb-document-extract-v1".into();
        let source_bytes = b"PK\x03\x04original-docx-bytes-not-the-extracted-text";
        let blocks = vec![ParsedBlockInput {
            ordinal: 0,
            title: "第一条 提取后的正文".into(),
            text: "第一条 提取后的正文".into(),
            unit_key: Some("第一条".into()),
        }];

        let imported = workspace
            .import_parsed_document_bytes(&input, source_bytes, &blocks)
            .unwrap();
        assert_ne!(
            imported.object_hash,
            hex::encode(Sha256::digest(input.text.as_bytes()))
        );
        assert_eq!(
            object_store::read_and_verify(&workspace.root, &imported.object_hash).unwrap(),
            source_bytes
        );
        let stored = workspace.blocks_for_version(imported.version_id).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].text, "第一条 提取后的正文");
    }

    struct UnavailableEmbedding;

    impl EmbeddingModel for UnavailableEmbedding {
        fn id(&self) -> &'static str {
            LocalHashEmbedding::ID
        }

        fn dimension(&self) -> usize {
            256
        }

        fn embed(&self, _text: &str) -> Vec<f32> {
            Vec::new()
        }

        fn try_embed(&self, _text: &str) -> std::result::Result<Vec<f32>, EmbeddingError> {
            Err(EmbeddingError::Unavailable(
                "model pack not installed".into(),
            ))
        }
    }

    struct MismatchedEmbedding;

    impl EmbeddingModel for MismatchedEmbedding {
        fn id(&self) -> &'static str {
            "different-embedding"
        }

        fn dimension(&self) -> usize {
            512
        }

        fn embed(&self, _text: &str) -> Vec<f32> {
            vec![0.0; 512]
        }
    }

    #[tokio::test]
    async fn embedding_failure_and_explicit_request_use_real_lexical_only() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let mut employment =
            document("第一条 劳动合同解除\n用人单位解除劳动合同应当支付经济补偿。");
        employment.external_version_id = Some("employment-v1".into());
        workspace.import_document(&employment).unwrap();
        let model = LocalHashEmbedding::default();
        workspace.rebuild_hybrid_index(&model).await.unwrap();
        let as_of = Date::from_calendar_date(2026, time::Month::December, 18).unwrap();

        let explicit = workspace
            .search(
                &SearchRequest::new("劳动合同解除", 5, as_of)
                    .with_retrieval_strategy(RetrievalStrategy::LexicalOnly),
                &model,
            )
            .await
            .unwrap();
        assert_eq!(explicit.mode, RetrievalMode::LexicalOnly);
        assert_eq!(explicit.evidence_status, EvidenceStatus::Sufficient);
        assert_ne!(explicit.hits.len(), 0);
        assert!(
            explicit
                .hits
                .iter()
                .all(|hit| hit.dense_rank.is_none() && hit.fused_score.is_none())
        );

        let fallback = workspace
            .search(
                &SearchRequest::new("劳动合同解除", 5, as_of),
                &UnavailableEmbedding,
            )
            .await
            .unwrap();
        assert_eq!(fallback.mode, RetrievalMode::LexicalOnly);
        assert_eq!(fallback.evidence_status, EvidenceStatus::Sufficient);
        assert!(
            fallback
                .notices
                .iter()
                .any(|notice| notice.contains("embedding unavailable"))
        );
        assert!(
            fallback
                .hits
                .iter()
                .all(|hit| hit.lexical_rank.is_some() && hit.dense_rank.is_none())
        );
    }

    #[tokio::test]
    async fn dense_only_neighbours_are_not_marked_as_sufficient_evidence() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let mut employment = document("第一条 劳动合同解除\n用人单位应当支付经济补偿。");
        employment.external_version_id = Some("employment-v1".into());
        workspace.import_document(&employment).unwrap();
        let model = LocalHashEmbedding::default();
        workspace.rebuild_hybrid_index(&model).await.unwrap();
        let as_of = Date::from_calendar_date(2026, time::Month::December, 18).unwrap();

        let outcome = workspace
            .search(
                &SearchRequest::new("quantum zebra satellite", 5, as_of),
                &model,
            )
            .await
            .unwrap();
        assert_eq!(outcome.mode, RetrievalMode::Hybrid);
        assert_eq!(outcome.evidence_status, EvidenceStatus::Insufficient);
        assert!(
            outcome
                .notices
                .iter()
                .any(|notice| notice.contains("insufficient evidence"))
        );
        assert!(outcome.hits.iter().all(|hit| hit.lexical_rank.is_none()));
    }

    struct CalibratedHashEmbedding(LocalHashEmbedding);

    impl EmbeddingModel for CalibratedHashEmbedding {
        fn id(&self) -> &str {
            self.0.id()
        }

        fn dimension(&self) -> usize {
            self.0.dimension()
        }

        fn embed(&self, text: &str) -> Vec<f32> {
            self.0.embed(text)
        }

        fn dense_evidence_threshold(&self) -> Option<f64> {
            Some(-1.0)
        }

        fn evidence_policy_model_id(&self) -> Option<&str> {
            Some("test-calibrated-model")
        }
    }

    #[tokio::test]
    async fn calibrated_dense_similarity_can_make_evidence_sufficient() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let mut employment = document("第一条 劳动合同解除\n用人单位应当支付经济补偿。");
        employment.external_version_id = Some("employment-v1".into());
        workspace.import_document(&employment).unwrap();
        let model = CalibratedHashEmbedding(LocalHashEmbedding::default());
        workspace.rebuild_hybrid_index(&model).await.unwrap();
        let as_of = Date::from_calendar_date(2026, time::Month::December, 18).unwrap();

        let outcome = workspace
            .search(
                &SearchRequest::new("quantum zebra satellite", 5, as_of),
                &model,
            )
            .await
            .unwrap();
        assert_eq!(outcome.evidence_status, EvidenceStatus::Sufficient);
        assert!(outcome.hits.iter().any(|hit| hit.lexical_rank.is_none()
            && hit.dense_rank.is_some()
            && hit.dense_similarity.is_some()));
        assert!(
            outcome
                .notices
                .iter()
                .any(|notice| notice.contains("calibrated dense semantic match accepted"))
        );
    }

    fn evidence_hit(
        exact_match: bool,
        lexical_rank: Option<usize>,
        dense_rank: Option<usize>,
        dense_similarity: Option<f64>,
    ) -> SearchHit {
        SearchHit {
            block_id: BlockRevisionId::from_uuid(Uuid::from_u128(1)),
            legal_unit_id: None,
            version_id: LegalVersionId::from_uuid(Uuid::from_u128(2)),
            generation_id: None,
            title: "Example".into(),
            document_title: String::new(),
            excerpt: "Example".into(),
            excerpt_highlight: None,
            source_kind: SourceKind::Regulation,
            source_id: "manual".into(),
            source_url: None,
            jurisdiction: None,
            tags: Vec::new(),
            authority_status: AuthorityStatus::Effective,
            effective_from: None,
            effective_to: None,
            exact_match,
            lexical_rank,
            dense_rank,
            dense_similarity,
            fused_score: dense_rank.map(|_| 0.5),
        }
    }

    #[test]
    fn focused_questions_preserve_reference_and_require_operating_rule() {
        let policy = EvidencePolicy::compiled_default();
        for (q, lead, alternative, cross, expected) in [
            (
                "培训捐赠有哪些用途限制",
                "鼓励个人向培训机构捐赠。",
                "培训捐赠只能用于培训。",
                true,
                true,
            ),
            (
                "《培训管理法》培训捐赠有哪些用途限制",
                "鼓励向培训机构捐赠。",
                "培训捐赠只能用于培训。",
                true,
                false,
            ),
            (
                "培训捐赠有哪些用途限制",
                "鼓励个人向培训机构捐赠。",
                "培训捐赠应登记。其他经费只能用于建设。",
                true,
                false,
            ),
            (
                "教材内容应在哪个环节审核",
                "教材内容不得含有错误信息。",
                "教材内容应当在出版前进行审核。",
                false,
                true,
            ),
            (
                "维修协议口头约定行吗",
                "维修协议约定后产生争议可起诉。",
                "维修协议可以采取口头形式。",
                false,
                true,
            ),
        ] {
            let mut first = evidence_hit(false, Some(1), Some(2), Some(0.72));
            first.document_title = "培训管理法".into();
            first.excerpt = lead.into();
            let mut other = evidence_hit(false, Some(4), Some(1), Some(0.79));
            if cross {
                other.version_id = LegalVersionId::from_uuid(Uuid::from_u128(6));
                other.document_title = "教育管理法".into();
            }
            other.excerpt = alternative.into();
            let mut hits = [first, other];
            claim_direction::prioritize_support(q, &mut hits, policy);
            assert_eq!(hits[0].excerpt == alternative, expected, "{q}");
        }
    }

    #[test]
    fn open_questions_prefer_corroborated_terms_within_one_version() {
        let policy = EvidencePolicy::compiled_default();
        let mut first = evidence_hit(false, Some(1), Some(2), Some(0.71));
        first.excerpt = "器材维修协议发生争议后可以起诉。".into();
        let mut second = evidence_hit(false, Some(3), Some(1), Some(0.78));
        second.excerpt = "器材维修协议可以采用口头方式。".into();
        let query = "器材维修协议口头约定行吗";
        let check = |q: &str, a: SearchHit, b: SearchHit, promote: bool| {
            let mut hits = [a.clone(), b.clone()];
            claim_direction::prioritize_support(q, &mut hits, policy);
            assert_eq!(hits[0].excerpt, if promote { b.excerpt } else { a.excerpt });
        };
        check(query, first.clone(), second.clone(), true);
        check("器材维修协议怎样处理", first.clone(), second.clone(), false);
        check(
            "器材维修协议第三条可以口头约定吗",
            first.clone(),
            second.clone(),
            false,
        );
        first.exact_match = true;
        check(query, first.clone(), second.clone(), false);
        first.exact_match = false;
        second.version_id = LegalVersionId::from_uuid(Uuid::from_u128(5));
        check(query, first, second, false);
    }

    #[test]
    fn evidence_assessment_uses_exact_then_layered_calibrated_signals() {
        let exact = assess_evidence(
            "劳动合同解除",
            &[evidence_hit(true, None, None, None)],
            Some(0.7),
            None,
        );
        assert_eq!(exact.status, EvidenceStatus::Sufficient);
        assert_eq!(exact.reason, EvidenceReason::ExactMatch);

        let mut lexical_hit = evidence_hit(false, Some(1), None, None);
        lexical_hit.title = "劳动合同解除".into();
        lexical_hit.excerpt = "劳动合同解除".into();
        let lexical = assess_evidence("劳动合同解除", &[lexical_hit.clone()], None, None);
        assert_eq!(lexical.status, EvidenceStatus::Sufficient);
        assert_eq!(lexical.reason, EvidenceReason::LexicalMatch);
        let policy = EvidencePolicy::compiled_default();
        assert!(
            lexical
                .overlap
                .is_some_and(|overlap| overlap.is_very_strong(policy))
        );

        let calibrated_lexical = assess_evidence(
            "劳动合同解除",
            &[evidence_hit(false, Some(1), Some(1), Some(0.1))],
            Some(0.7),
            Some(0.1),
        );
        assert_eq!(calibrated_lexical.status, EvidenceStatus::Insufficient);
        assert_eq!(
            calibrated_lexical.reason,
            EvidenceReason::DenseBelowThreshold
        );

        let dense = assess_evidence(
            "quantum zebra satellite",
            &[evidence_hit(false, None, Some(1), Some(0.82))],
            Some(0.7),
            Some(0.82),
        );
        assert_eq!(dense.status, EvidenceStatus::Sufficient);
        assert_eq!(dense.reason, EvidenceReason::DenseSemanticMatch);

        let unsupported = assess_evidence(
            "quantum zebra satellite",
            &[evidence_hit(false, None, Some(1), Some(0.72))],
            Some(0.7),
            Some(0.72),
        );
        assert_eq!(unsupported.status, EvidenceStatus::Insufficient);
        assert_eq!(unsupported.reason, EvidenceReason::DenseNeedsTextualSupport);

        let mut supported_hit = evidence_hit(false, None, Some(1), Some(0.72));
        supported_hit.title = "Quantum zebra satellite arbitration record".into();
        supported_hit.excerpt = supported_hit.title.clone();
        let supported = assess_evidence(
            "quantum zebra satellite",
            &[supported_hit],
            Some(0.7),
            Some(0.72),
        );
        assert_eq!(supported.status, EvidenceStatus::Sufficient);
        assert_eq!(supported.reason, EvidenceReason::DenseAndTextualMatch);

        let weak = assess_evidence(
            "quantum zebra satellite",
            &[evidence_hit(false, None, Some(1), Some(0.69))],
            Some(0.7),
            Some(0.69),
        );
        assert_eq!(weak.status, EvidenceStatus::Insufficient);
        assert_eq!(weak.reason, EvidenceReason::DenseBelowThreshold);

        let uncalibrated = assess_evidence(
            "quantum zebra satellite",
            &[evidence_hit(false, None, Some(1), Some(0.95))],
            None,
            Some(0.95),
        );
        assert_eq!(uncalibrated.status, EvidenceStatus::Insufficient);
        assert_eq!(uncalibrated.reason, EvidenceReason::DenseUncalibrated);

        let empty = assess_evidence("quantum zebra satellite", &[], None, None);
        assert_eq!(empty.status, EvidenceStatus::Insufficient);
        assert_eq!(empty.reason, EvidenceReason::NoCandidates);
    }

    #[test]
    fn validated_policy_values_change_decisions_without_recompiling() {
        let mut relaxed = EvidencePolicy::compiled_default().clone();
        relaxed.id = "development-threshold-tuning".into();
        relaxed.dense.semantic_only_margin = 0.01;
        relaxed.validate().unwrap();
        let hit = evidence_hit(false, None, Some(1), Some(0.72));
        let default = assess_evidence_with_policy(
            std::slice::from_ref(&hit),
            Some(0.7),
            Some(0.72),
            "quantum zebra satellite",
            EvidencePolicy::compiled_default(),
        );
        assert_eq!(default.reason, EvidenceReason::DenseNeedsTextualSupport);
        let tuned = assess_evidence_with_policy(
            &[hit],
            Some(0.7),
            Some(0.72),
            "quantum zebra satellite",
            &relaxed,
        );
        assert_eq!(tuned.status, EvidenceStatus::Sufficient);
        assert_eq!(tuned.reason, EvidenceReason::DenseSemanticMatch);

        let calibrated = CalibratedHashEmbedding(LocalHashEmbedding::default());
        assert_eq!(
            evidence_threshold_for_model(
                RetrievalMode::Hybrid,
                &calibrated,
                EvidencePolicy::compiled_default(),
            ),
            Some(-1.0)
        );
        let mut threshold_tuned = relaxed.clone();
        threshold_tuned
            .dense
            .model_thresholds
            .insert("test-calibrated-model".into(), 0.8);
        threshold_tuned.validate().unwrap();
        assert_eq!(
            evidence_threshold_for_model(RetrievalMode::Hybrid, &calibrated, &threshold_tuned,),
            Some(0.8)
        );
        assert_eq!(
            evidence_threshold_for_model(RetrievalMode::LexicalOnly, &calibrated, &threshold_tuned,),
            None
        );

        let mut lexicon_tuned = EvidencePolicy::compiled_default().clone();
        lexicon_tuned.lexicons.latin_stop_words.extend([
            "alpha".into(),
            "beta".into(),
            "gamma".into(),
            "delta".into(),
        ]);
        lexicon_tuned.validate().unwrap();
        let mut lexical_hit = evidence_hit(false, Some(1), None, None);
        lexical_hit.title = "alpha beta gamma delta".into();
        lexical_hit.excerpt = lexical_hit.title.clone();
        assert!(
            strong_textual_overlap_with_policy(
                "alpha beta gamma delta",
                &[lexical_hit.clone()],
                EvidencePolicy::compiled_default(),
            )
            .is_some()
        );
        assert!(
            strong_textual_overlap_with_policy(
                "alpha beta gamma delta",
                &[lexical_hit],
                &lexicon_tuned,
            )
            .is_none()
        );

        let uncalibrated = assess_evidence_with_policy(
            &[evidence_hit(false, None, Some(1), Some(0.99))],
            None,
            Some(0.99),
            "quantum zebra satellite",
            &relaxed,
        );
        assert_eq!(uncalibrated.status, EvidenceStatus::Insufficient);
        assert_eq!(uncalibrated.reason, EvidenceReason::DenseUncalibrated);
    }

    #[test]
    fn strong_textual_overlap_rescues_paraphrases_but_not_generic_legal_terms() {
        let case = evidence_hit(false, None, Some(1), Some(0.45));
        let mut case_hit = case;
        case_hit.title =
            "演示裁判理由认为，通知义务是否履行应结合送达记录和合理准备时间判断。".into();
        case_hit.excerpt =
            "演示裁判理由认为，通知义务是否履行应结合送达记录和合理准备时间判断。".into();
        assert!(
            strong_textual_overlap("公司说已经通知了但没有送达凭据怎么办", &[case_hit]).is_some()
        );

        let mut historical = evidence_hit(false, Some(1), Some(2), Some(0.45));
        historical.document_title = "旧版演示劳动合同解除规则（虚构·已废止）".into();
        historical.title = "旧版演示规则曾规定十五日通知期间；该版本仅为历史查询夹具。".into();
        historical.excerpt = "旧版演示规则曾规定十五日通知期间；该版本仅为历史查询夹具。".into();
        assert!(
            strong_textual_overlap("2019年某次解除适用时的预告通知期", &[historical]).is_some()
        );

        let mut foreign = evidence_hit(false, Some(1), Some(1), Some(0.60));
        foreign.title = "加利福尼亚州演示劳动关系规则（测试用虚构）".into();
        foreign.excerpt =
            "This synthetic fixture describes a fictional California notice period.".into();
        assert!(strong_textual_overlap("California synthetic notice period", &[foreign]).is_some());

        let mut generic = evidence_hit(false, Some(1), Some(1), Some(0.58));
        generic.title = "中华人民共和国民法典".into();
        generic.excerpt = "当事人申请登记，应当提交法律、行政法规规定的材料。".into();
        assert!(
            strong_textual_overlap("火星土地登记需要哪些地球法律文件", &[generic.clone()])
                .is_none()
        );
        generic.excerpt = "未经许可不得经营劳务派遣业务，许可证由劳动行政部门核发。".into();
        assert!(strong_textual_overlap("月球采矿许可证由哪个星际法院颁发", &[generic]).is_none());
    }

    #[test]
    fn calibrated_dense_failure_can_use_strong_textual_evidence() {
        let mut hit = evidence_hit(false, None, Some(1), Some(0.58));
        hit.title = "演示裁判理由认为，通知义务是否履行应结合送达记录和合理准备时间判断。".into();
        hit.excerpt = "通知义务是否履行应结合送达记录和合理准备时间判断。".into();
        let decision = assess_evidence_with_anchor(
            &[hit],
            Some(0.605),
            Some(0.58),
            "公司说已经通知了但没有送达凭据怎么办",
        );
        assert_eq!(decision.status, EvidenceStatus::Sufficient);
        assert_eq!(decision.reason, EvidenceReason::StrongTextualOverlap);
        assert!(decision.overlap.is_some());

        let mut negative = evidence_hit(false, None, Some(1), Some(0.42));
        negative.title = "中华人民共和国民法典".into();
        negative.excerpt = "当事人申请登记，应当提交法律、行政法规规定的材料。".into();
        let rejected = assess_evidence_with_anchor(
            &[negative],
            Some(0.605),
            Some(0.42),
            "火星土地登记需要哪些地球法律文件",
        );
        assert_eq!(rejected.status, EvidenceStatus::Insufficient);
        assert_eq!(rejected.reason, EvidenceReason::ImpossibleScenario);
        assert!(
            !rejected
                .overlap
                .is_some_and(|overlap| overlap.is_strong(EvidencePolicy::compiled_default()))
        );
    }

    #[test]
    fn legal_application_topic_does_not_imply_an_instrument_title() {
        let policy = EvidencePolicy::compiled_default();
        let query = "研习社成员能讨论法律适用问题吗";
        assert_eq!(
            explicit_legal_title_mentions(query, policy),
            Vec::<String>::new()
        );
        assert_eq!(
            explicit_legal_title_mentions("星港法律适用法怎么规定", policy),
            ["星港法律适用法"]
        );
        let mut hit = evidence_hit(false, None, Some(1), Some(0.96));
        hit.document_title = "研习社章程".into();
        hit.title = "第八条 研习社成员可以讨论法律适用问题。".into();
        hit.excerpt = hit.title.clone();
        let assess = |query| {
            assess_evidence_with_anchor(std::slice::from_ref(&hit), Some(0.605), Some(0.96), query)
        };
        assert_eq!(assess(query).status, EvidenceStatus::Sufficient);

        for query in [
            "《星港法律》适用吗",
            "中华人民共和国星港法律适用吗",
            "星港航行法适用吗",
            "星港法律适用吗",
            "星港法律适用于哪些成员",
            "星港法律第八条是什么",
            "星港法律适用法怎么规定",
        ] {
            assert_eq!(
                assess(query).reason,
                EvidenceReason::UnresolvedLegalReference,
                "{query}"
            );
        }
    }

    #[test]
    fn a_supporting_statement_precedes_a_related_penalty() {
        let mut penalty = evidence_hit(false, Some(2), Some(1), Some(0.95));
        penalty.excerpt = "违反本法规定，擅自拒绝登记的，处以罚款。".into();
        let mut rule = penalty.clone();
        rule.excerpt = "窗口人员不得拒绝登记。".into();
        let mut hits = [penalty.clone(), rule.clone()];
        let policy = EvidencePolicy::compiled_default();
        claim_direction::prioritize_support(
            "窗口人员不得拒绝登记的规定在哪里？",
            &mut hits,
            policy,
        );
        assert_eq!(hits[0].excerpt, rule.excerpt);
        let mut hits = [penalty.clone(), rule];
        claim_direction::prioritize_support(
            "窗口人员可以拒绝登记的规定在哪里？",
            &mut hits,
            policy,
        );
        assert_eq!(hits[0].excerpt, penalty.excerpt);
    }

    #[test]
    fn reciprocity_comparison_is_not_an_extra_title() {
        assert!(!narrative_reference("中华人民共和国香港特别行政区基本法"));
        let policy = EvidencePolicy::compiled_default();
        let mut hit = evidence_hit(false, Some(1), Some(1), Some(0.96));
        hit.document_title = "示例待遇法".into();
        hit.title = "第十一条".into();
        let rule =
            "外国给予中华人民共和国国家及其财产的待遇低于本法规定的，中华人民共和国实行对等原则";
        hit.excerpt = format!("第十一条 {rule}。");
        let query = format!("想核对{rule}的规定，在示例待遇法中是哪一条？");
        assert_eq!(
            explicit_legal_title_mentions(&query, policy),
            ["示例待遇法"]
        );
        for (q, expected) in [
            (query.clone(), EvidenceStatus::Sufficient),
            (query.replace("低于", "高于"), EvidenceStatus::Insufficient),
            (query.replace("实行", "放弃"), EvidenceStatus::Insufficient),
            (
                query.replace("示例待遇法", "其他待遇法"),
                EvidenceStatus::Insufficient,
            ),
        ] {
            assert_eq!(
                assess_evidence_with_anchor(std::slice::from_ref(&hit), Some(0.6), None, &q).status,
                expected
            );
        }
    }

    #[test]
    fn approval_lookup_checks_the_whole_evidence_path() {
        let policy = EvidencePolicy::compiled_default();
        let mut hit = evidence_hit(false, Some(1), Some(1), Some(0.95));
        hit.document_title = "场地使用管理法".into();
        hit.title = "第二十八条".into();
        hit.excerpt = "第二十八条 场地使用人不得擅自改变经批准的场地用途；确需改变的，应当在符合规划的前提下，报原批准用地的人民政府批准。".into();
        let query = "现在确实需要改变场地用途。想了解场地使用人确需改变用途时，应当先确认用途符合规划，并报原批准用地的人民政府批准的规定，在场地使用管理法中具体是哪一条？";
        assert_eq!(
            explicit_legal_title_mentions(query, policy),
            ["场地使用管理法"]
        );
        for (q, expected) in [
            (query.to_owned(), EvidenceStatus::Sufficient),
            (
                query.replace("使用管理法", "出借办法"),
                EvidenceStatus::Insufficient,
            ),
            (
                query.replace("符合规划", "违反规划"),
                EvidenceStatus::Insufficient,
            ),
            (
                query.replace("原批准用地", "其他"),
                EvidenceStatus::Insufficient,
            ),
        ] {
            assert_eq!(
                assess_evidence_with_anchor(std::slice::from_ref(&hit), Some(0.6), None, &q).status,
                expected
            );
        }
        assert!(
            explicit_legal_title_mentions("《人民政府关于报批和批准的规定》", policy)
                .iter()
                .any(|m| m.contains("报批"))
        );
    }

    #[test]
    fn interrogative_article_keeps_real_references_bound_to_the_same_hit() {
        let policy = EvidencePolicy::compiled_default();
        assert_eq!(
            explicit_legal_title_mentions("征求同级人民政府科技主管部门的意见？", policy),
            Vec::<String>::new()
        );
        assert!(
            explicit_legal_title_mentions("《人民政府关于征求意见的意见》", policy)
                .iter()
                .any(|title| title == "人民政府关于征求意见的意见")
        );
        assert!(
            explicit_legal_title_mentions("星港基本法里哪一条", policy)
                .iter()
                .any(|title| title == "星港基本法")
        );
        assert_eq!(query_article_key("器材管理法里哪一条"), None);
        assert_eq!(
            explicit_legal_title_mentions(
                "应当具备市人民政府规定的保管条件的规定，在器材管理法中是哪一条",
                policy
            ),
            ["器材管理法"]
        );
        assert_eq!(
            query_article_key("哪一条引用器材管理法第一条").as_deref(),
            Some("1")
        );
        assert_eq!(
            query_article_key("器材管理法第十条之二与哪一条有关").as_deref(),
            Some("10-2")
        );
        let mut hit = evidence_hit(false, None, Some(1), Some(0.96));
        hit.document_title = "器材管理法".into();
        hit.title = "第六条".into();
        hit.excerpt = "巡查员应当签收零件。".into();
        assert!(matches_claim_reference(
            "器材管理法哪一条规定巡查员签收零件",
            &hit,
            policy
        ));
        assert!(!matches_claim_reference(
            "假想管理法哪一条规定巡查员签收零件",
            &hit,
            policy
        ));
        assert!(!matches_claim_reference(
            "器材管理法第一条规定巡查员签收零件",
            &hit,
            policy
        ));
        let mut first = hit.clone();
        first.title = "第一条".into();
        first.excerpt = "采购员应当签收零件。".into();
        let query = "器材管理法第一条规定巡查员签收零件吗？";
        let decision = assess_evidence_with_anchor(&[hit, first], Some(0.605), Some(0.96), query);
        assert_eq!(decision.reason, EvidenceReason::UnverifiedComplexClaim);
    }

    #[test]
    fn explicit_legal_references_and_fabricated_instruments_fail_closed() {
        let mut hit = evidence_hit(false, None, Some(1), Some(0.96));
        hit.document_title = "中华人民共和国民法典".into();
        hit.title = "第五百七十七条 当事人一方不履行合同义务，应当承担继续履行等违约责任。".into();
        hit.excerpt = hit.title.clone();

        for query in [
            "中华人民共和国星际航行税法第3条",
            "民法典第999条",
            "民法典第999条是什么",
            "《中华人民共和国星际航行税法》有哪些规定",
        ] {
            let decision =
                assess_evidence_with_anchor(&[hit.clone()], Some(0.605), Some(0.96), query);
            assert_eq!(decision.status, EvidenceStatus::Insufficient, "{query}");
            assert_eq!(
                decision.reason,
                EvidenceReason::UnresolvedLegalReference,
                "{query}"
            );
        }

        assert_eq!(
            assess_evidence_with_anchor(
                &[hit.clone()],
                Some(0.605),
                Some(0.96),
                "民法典第五百七十七条是什么"
            )
            .status,
            EvidenceStatus::Sufficient
        );
        assert_eq!(
            assess_evidence_with_anchor(
                &[hit.clone()],
                Some(0.605),
                Some(0.96),
                "民法典第577条是什么"
            )
            .status,
            EvidenceStatus::Sufficient
        );

        let mut employment = hit;
        employment.document_title = "中华人民共和国劳动合同法".into();
        employment.title = "劳动者提前三十日以书面形式通知用人单位，可以解除劳动合同。".into();
        employment.excerpt = employment.title.clone();
        let natural = assess_evidence_with_anchor(
            &[employment],
            Some(0.605),
            Some(0.82),
            "劳动合同法怎么规定解除劳动合同",
        );
        assert_eq!(natural.status, EvidenceStatus::Sufficient);
    }

    #[test]
    fn generic_and_jurisdiction_mismatch_queries_fail_closed_at_any_dense_score() {
        let mut domestic = evidence_hit(false, None, Some(1), Some(0.96));
        domestic.document_title = "中华人民共和国民法典".into();
        domestic.title = "当事人申请登记，应当提交法律、行政法规规定的材料。".into();
        domestic.excerpt = domestic.title.clone();

        for query in ["法律规定怎么办", "what does the law say"] {
            let decision =
                assess_evidence_with_anchor(&[domestic.clone()], Some(0.605), Some(0.96), query);
            assert_eq!(decision.status, EvidenceStatus::Insufficient, "{query}");
            assert_eq!(decision.reason, EvidenceReason::GenericQuery, "{query}");
        }
        assert_eq!(
            assess_evidence_with_anchor(
                &[domestic.clone()],
                Some(0.605),
                Some(0.96),
                "书面通知的规定"
            )
            .status,
            EvidenceStatus::Sufficient
        );

        let jurisdiction = assess_evidence_with_anchor(
            &[domestic],
            Some(0.605),
            Some(0.96),
            "加州离婚冷静期是多少天",
        );
        assert_eq!(jurisdiction.status, EvidenceStatus::Insufficient);
        assert_eq!(jurisdiction.reason, EvidenceReason::JurisdictionMismatch);

        let mut foreign = evidence_hit(false, None, Some(1), Some(0.82));
        foreign.document_title = "California Family Code (synthetic)".into();
        foreign.title = "California notice period synthetic provision".into();
        foreign.excerpt = foreign.title.clone();
        foreign.jurisdiction = Some("us".into());
        foreign.tags = vec!["us".into(), "California".into()];
        let matched = assess_evidence_with_anchor(
            &[foreign],
            Some(0.605),
            Some(0.82),
            "California notice period",
        );
        assert_eq!(matched.status, EvidenceStatus::Sufficient);
    }

    #[test]
    fn unsupported_direction_vetoes_exact_dense_and_lexical_paths() {
        for (query, excerpt) in [
            ("哪些条文允许社员复制原稿", "社员不允许复制原稿。"),
            ("能告诉我哪一条允许社员复制原稿吗", "社员没有权利复制原稿。"),
            ("禁止申请人领取纪念册的依据", "申请人可以领取纪念册。"),
            ("值日生必须借用工具的规定", "值日生无需借用工具。"),
            ("学员无须交还钥匙的条款", "学员应当交还钥匙。"),
            (
                "一律禁止来宾拍摄照片的规定",
                "禁止来宾拍摄照片，但经同意的除外。",
            ),
            (
                "允许助教调整课程的依据",
                "讲师可以调整课程，助教不得调整课程。",
            ),
        ] {
            for exact in [true, false] {
                let mut hit = evidence_hit(exact, Some(1), Some(1), Some(0.99));
                hit.excerpt = excerpt.into();
                hit.title = query.into();
                for threshold in [None, Some(0.605)] {
                    let decision = assess_evidence_with_anchor(
                        std::slice::from_ref(&hit),
                        threshold,
                        Some(0.99),
                        query,
                    );
                    assert_eq!(decision.status, EvidenceStatus::Insufficient, "{query}");
                    assert!(
                        matches!(
                            decision.reason,
                            EvidenceReason::UnsupportedClaimDirection
                                | EvidenceReason::UnverifiedComplexClaim
                        ),
                        "{query}: {:?}",
                        decision.reason
                    );
                }
            }
        }
    }

    #[test]
    fn unresolved_complex_claim_blocks_exact_and_calibrated_admission() {
        let query = "档案管理办法哪一条规定修复员代替原保管员提交上周的馆藏出入清单";
        let text = "## 修复员代替原保管员提交上周的馆藏出入清单\n原保管员提交上周的馆藏出入清单。";
        for exact in [true, false] {
            let mut hit = evidence_hit(exact, Some(1), Some(1), Some(0.99));
            hit.excerpt = text.into();
            let decision = assess_evidence_with_anchor(&[hit], Some(0.605), Some(0.99), query);
            assert_eq!(decision.status, EvidenceStatus::Insufficient);
            assert_eq!(decision.reason, EvidenceReason::UnverifiedComplexClaim);
        }
    }

    #[test]
    fn direction_checks_preserve_open_questions_and_supported_claims() {
        let mut hit = evidence_hit(false, None, Some(1), Some(0.95));
        hit.excerpt = "学员不得复制原稿。".into();
        for query in [
            "学员是否可以复制原稿",
            "学员可以复制原稿吗？",
            "哪一条禁止学员复制原稿",
        ] {
            let decision = assess_evidence_with_anchor(
                std::slice::from_ref(&hit),
                Some(0.605),
                Some(0.95),
                query,
            );
            assert_eq!(decision.status, EvidenceStatus::Sufficient, "{query}");
        }
    }

    #[test]
    fn impossible_scenarios_fail_closed_even_with_exact_or_dense_support() {
        let mut exact = evidence_hit(true, None, None, None);
        exact.document_title = "中华人民共和国安全生产法".into();
        exact.title = "第四条 生产经营单位必须遵守本法和其他有关安全生产的法律、法规。".into();
        exact.excerpt = exact.title.clone();
        let decision = assess_evidence_with_anchor(
            &[exact],
            Some(0.605),
            Some(0.96),
            "安全生产法要求企业每周开展火星重力应急演练吗",
        );
        assert_eq!(decision.status, EvidenceStatus::Insufficient);
        assert_eq!(decision.reason, EvidenceReason::ImpossibleScenario);

        let mut dense = evidence_hit(false, None, Some(1), Some(0.96));
        dense.document_title = "中华人民共和国疫苗管理法".into();
        dense.title = "疫苗追溯制度".into();
        dense.excerpt = "国家实行疫苗全程电子追溯制度。".into();
        let decision = assess_evidence_with_anchor(
            &[dense],
            Some(0.605),
            Some(0.96),
            "火星殖民区疫苗追溯需要上传到哪个星际平台",
        );
        assert_eq!(decision.status, EvidenceStatus::Insufficient);
        assert_eq!(decision.reason, EvidenceReason::ImpossibleScenario);

        let mut lawful = evidence_hit(false, None, Some(1), Some(0.96));
        lawful.document_title = "中华人民共和国疫苗管理法".into();
        lawful.title = "疫苗追溯制度".into();
        lawful.excerpt = "国家实行疫苗全程电子追溯制度。".into();
        let accepted = assess_evidence_with_anchor(
            &[lawful],
            Some(0.605),
            Some(0.96),
            "疫苗追溯制度需要记录哪些信息",
        );
        assert_eq!(accepted.status, EvidenceStatus::Sufficient);
        assert_ne!(accepted.reason, EvidenceReason::ImpossibleScenario);
    }

    #[test]
    fn exception_cues_need_matching_evidence_unless_dense_signal_is_high_confidence() {
        let mut hit = evidence_hit(false, None, Some(1), Some(0.65));
        hit.title = "合同通知记录".into();
        hit.excerpt = "合同通知记录".into();
        let query = "未经通知解除劳动合同除外吗";
        let mismatch = assess_evidence_with_anchor(&[hit.clone()], Some(0.605), Some(0.65), query);
        assert_eq!(mismatch.status, EvidenceStatus::Insufficient);
        assert_eq!(mismatch.reason, EvidenceReason::PolarityMismatch);

        let mut aligned = hit;
        aligned.title = "未经通知不得解除劳动合同，合同通知应当送达".into();
        aligned.excerpt = aligned.title.clone();
        let accepted =
            assess_evidence_with_anchor(&[aligned.clone()], Some(0.605), Some(0.65), query);
        assert_eq!(accepted.status, EvidenceStatus::Sufficient);

        let high_confidence =
            assess_evidence_with_anchor(&[aligned], Some(0.605), Some(0.75), query);
        assert_eq!(high_confidence.status, EvidenceStatus::Sufficient);
        assert_eq!(high_confidence.reason, EvidenceReason::DenseSemanticMatch);
    }

    #[test]
    fn lexical_only_and_uncalibrated_paths_need_distinctive_evidence() {
        let weak = assess_evidence(
            "劳动合同解除",
            &[evidence_hit(false, Some(1), None, None)],
            None,
            None,
        );
        assert_eq!(weak.status, EvidenceStatus::Insufficient);
        assert_eq!(weak.reason, EvidenceReason::LexicalBelowThreshold);

        let dense_only = assess_evidence(
            "quantum zebra satellite",
            &[evidence_hit(false, None, Some(1), Some(0.95))],
            None,
            Some(0.95),
        );
        assert_eq!(dense_only.status, EvidenceStatus::Insufficient);
        assert_eq!(dense_only.reason, EvidenceReason::DenseUncalibrated);
    }

    #[tokio::test]
    async fn metadata_filters_apply_before_top_k_and_are_visible_in_notices() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();

        let mut china = document("notice period under the China Notice Rule.");
        china.title = "China Notice Rule".into();
        china.external_version_id = Some("cn-v1".into());
        china.source_id = "China-Laws".into();
        china.jurisdiction = Some("CN".into());
        china.tags = vec!["CN".into(), "National".into()];
        workspace.import_document(&china).unwrap();

        for index in 0..22 {
            let mut foreign =
                document("notice period notice period notice period notice period notice period");
            foreign.title = format!("Foreign Notice Rule {index}");
            foreign.source_kind = SourceKind::Case;
            foreign.external_version_id = Some(format!("foreign-{index}"));
            foreign.source_id = "us-cases".into();
            foreign.jurisdiction = Some("us".into());
            foreign.tags = vec!["US".into(), "California".into(), "Foreign".into()];
            workspace.import_document(&foreign).unwrap();
        }

        let model = LocalHashEmbedding::default();
        workspace.rebuild_hybrid_index(&model).await.unwrap();
        let as_of = Date::from_calendar_date(2026, time::Month::December, 18).unwrap();

        // The unfiltered top hit is foreign, and the 22 foreign rows fill the
        // candidate window. A top-k-then-filter implementation would therefore
        // miss the single China result.
        let unfiltered = workspace
            .search(&SearchRequest::new("notice period", 1, as_of), &model)
            .await
            .unwrap();
        assert_eq!(unfiltered.hits[0].source_id, "us-cases");

        let filters = SearchFilters::default()
            .with_jurisdiction(" CN ")
            .include_tag(" national ")
            .exclude_tag("foreign")
            .with_source_id(" china-laws ")
            .with_source_kind(SourceKind::Regulation)
            .normalized()
            .unwrap();
        let filtered = workspace
            .search(
                &SearchRequest::new("notice period", 1, as_of).with_filters(filters),
                &model,
            )
            .await
            .unwrap();
        assert_eq!(filtered.hits.len(), 1);
        assert_eq!(filtered.hits[0].source_id, "China-Laws");
        assert_eq!(filtered.hits[0].jurisdiction.as_deref(), Some("cn"));
        assert_eq!(filtered.hits[0].tags, vec!["cn", "national"]);
        assert!(
            filtered
                .notices
                .iter()
                .any(|notice| notice.contains("metadata filters applied"))
        );

        // A real but unmatched source is a valid empty result, not a broken index.
        let no_source = workspace
            .search(
                &SearchRequest::new("notice period", 3, as_of)
                    .with_filters(SearchFilters::default().with_source_id("not-in-library")),
                &model,
            )
            .await
            .unwrap();
        assert_eq!(no_source.hits, Vec::new());
        assert_eq!(no_source.evidence_status, EvidenceStatus::Insufficient);

        let excluded = workspace
            .search(
                &SearchRequest::new("notice period", 1, as_of)
                    .with_filters(SearchFilters::default().exclude_tag("FOREIGN")),
                &model,
            )
            .await
            .unwrap();
        assert_eq!(excluded.hits.len(), 1);
        assert_eq!(excluded.hits[0].source_id, "China-Laws");

        let cases_only = workspace
            .search(
                &SearchRequest::new("notice period", 3, as_of)
                    .with_filters(SearchFilters::default().with_source_kind(SourceKind::Case)),
                &model,
            )
            .await
            .unwrap();
        assert_eq!(cases_only.hits.len(), 3);
        assert!(
            cases_only
                .hits
                .iter()
                .all(|hit| hit.source_kind == SourceKind::Case)
        );

        let exact_request = SearchRequest::new("China Notice Rule", 5, as_of);
        let us_filters = SearchFilters::default()
            .with_jurisdiction("us")
            .normalized()
            .unwrap();
        let (exact_us, _) = workspace.exact_search(&exact_request, &us_filters).unwrap();
        assert_eq!(exact_us.len(), 0);
        let cn_filters = SearchFilters::default()
            .with_jurisdiction("cn")
            .normalized()
            .unwrap();
        let (exact_cn, _) = workspace.exact_search(&exact_request, &cn_filters).unwrap();
        assert_eq!(exact_cn.len(), 1);
        assert_eq!(exact_cn[0].source_id, "China-Laws");

        let invalid = workspace
            .search(
                &SearchRequest::new("notice period", 1, as_of)
                    .with_filters(SearchFilters::default().include_tag("cn").exclude_tag("CN")),
                &model,
            )
            .await;
        assert!(matches!(invalid, Err(KbError::InvalidInput(_))));
    }

    #[tokio::test]
    async fn mismatched_embedding_model_degrades_without_querying_vector_column() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let mut employment = document("第一条 劳动合同解除\n用人单位应当支付经济补偿。");
        employment.external_version_id = Some("employment-v1".into());
        workspace.import_document(&employment).unwrap();
        let indexed_model = LocalHashEmbedding::default();
        workspace
            .rebuild_hybrid_index(&indexed_model)
            .await
            .unwrap();
        let as_of = Date::from_calendar_date(2026, time::Month::December, 18).unwrap();

        let outcome = workspace
            .search(
                &SearchRequest::new("劳动合同解除", 5, as_of),
                &MismatchedEmbedding,
            )
            .await
            .unwrap();
        assert_eq!(outcome.mode, RetrievalMode::LexicalOnly);
        assert_eq!(outcome.evidence_status, EvidenceStatus::Sufficient);
        assert!(
            outcome
                .notices
                .iter()
                .any(|notice| notice.contains("embedding unavailable")
                    && notice.contains("different-embedding"))
        );
        assert!(
            outcome
                .hits
                .iter()
                .all(|hit| hit.lexical_rank.is_some() && hit.dense_rank.is_none())
        );
    }

    #[test]
    fn import_is_idempotent_and_persists_blocks() {
        let directory = tempdir().unwrap();
        let input = document("第一条 总则\n内容\n\n第二条 其他\n内容二");
        let first = {
            let mut workspace = Workspace::open(directory.path()).unwrap();
            workspace.import_document(&input).unwrap()
        };
        assert!(!first.duplicate);
        assert_eq!(first.blocks_created, 2);

        let workspace = Workspace::open(directory.path()).unwrap();
        let blocks = workspace.blocks_for_version(first.version_id).unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].unit_key.as_deref(), Some("第一条"));
        assert_eq!(workspace.library_revision().unwrap(), 1);

        drop(workspace);
        let mut reopened = Workspace::open(directory.path()).unwrap();
        let second = reopened.import_document(&input).unwrap();
        assert!(second.duplicate);
        assert_eq!(second.version_id, first.version_id);
        assert_eq!(reopened.library_revision().unwrap(), 1);
    }

    #[test]
    fn second_writer_is_rejected_and_lock_is_released_on_drop() {
        let directory = tempdir().unwrap();
        let first = Workspace::open(directory.path()).unwrap();

        let second = Workspace::open(directory.path());
        match second {
            Err(KbError::WorkspaceBusy(_)) => {}
            Err(other) => panic!("expected WorkspaceBusy, got {other}"),
            Ok(_) => panic!("second writer unexpectedly opened the same workspace"),
        }

        drop(first);
        let reopened = Workspace::open(directory.path()).unwrap();
        assert_eq!(reopened.library_revision().unwrap(), 0);
    }

    #[test]
    fn import_accepts_preparsed_worker_blocks_and_preserves_their_structure() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let mut input = document("worker text is the authoritative representation");
        input.parser_version = "worker-parser-v9".into();
        let parsed = vec![
            ParsedBlockInput {
                ordinal: 0,
                title: "# 第一章 总则".into(),
                text: "# 第一章 总则\n第一条 内容".into(),
                unit_key: Some("markdown:1:第一章-总则".into()),
            },
            ParsedBlockInput {
                ordinal: 1,
                title: "第一条 特别规定".into(),
                text: "第一条 特别规定\n正文".into(),
                unit_key: Some("第一条".into()),
            },
        ];
        let outcome = workspace.import_parsed_document(&input, &parsed).unwrap();
        let blocks = workspace.blocks_for_version(outcome.version_id).unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(
            blocks[0].unit_key.as_deref(),
            Some("markdown:1:第一章-总则")
        );
        assert_eq!(blocks[0].parser_version, "worker-parser-v9");
        assert_eq!(blocks[1].unit_key.as_deref(), Some("第一条"));
    }

    #[test]
    fn changed_content_with_same_source_version_is_preserved_as_conflict() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let first = workspace
            .import_document(&document("same source v1"))
            .unwrap();
        let second = workspace
            .import_document(&document("changed bytes reported as v1"))
            .unwrap();
        assert_eq!(first.version_id, second.version_id);
        assert_ne!(first.object_hash, second.object_hash);
        let conflicts: usize = workspace
            .connection
            .query_row("SELECT COUNT(*) FROM source_conflicts", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(conflicts, 1);
    }

    #[test]
    fn same_hash_can_be_shared_by_two_versions_and_survives_one_delete() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let mut first = document("shared");
        let first_result = workspace.import_document(&first).unwrap();
        first.external_version_id = Some("v2".into());
        let second_result = workspace.import_document(&first).unwrap();
        assert_eq!(first_result.object_hash, second_result.object_hash);
        assert_ne!(first_result.version_id, second_result.version_id);

        workspace
            .connection
            .execute(
                "UPDATE legal_versions SET deleted_at = 1 WHERE id = ?1",
                [first_result.version_id.to_string()],
            )
            .unwrap();
        assert_eq!(
            workspace
                .blocks_for_version(first_result.version_id)
                .unwrap()
                .len(),
            0
        );
        assert_ne!(
            workspace
                .blocks_for_version(second_result.version_id)
                .unwrap()
                .len(),
            0
        );
        let bytes =
            object_store::read_and_verify(&workspace.root, &second_result.object_hash).unwrap();
        assert_eq!(bytes, b"shared");
    }

    #[tokio::test]
    async fn explicit_rebuild_repairs_corrupted_published_index_without_reimport() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let imported = workspace
            .import_document(&document(
                "第一条 劳动合同解除\n用人单位解除劳动合同应当依法支付经济补偿。",
            ))
            .unwrap();
        let model = LocalHashEmbedding::default();
        let first = workspace.rebuild_hybrid_index(&model).await.unwrap();
        let revision = workspace.library_revision().unwrap();
        let as_of = Date::from_calendar_date(2026, time::Month::December, 18).unwrap();
        let request = SearchRequest::new("劳动合同解除经济补偿", 5, as_of);
        let expected = workspace.search_hybrid(&request, &model).await.unwrap();
        assert_ne!(expected.hits, [] as [SearchHit; 0]);
        let old_table = workspace.active_generation().unwrap().unwrap().lance_table;
        let lease = workspace
            .acquire_generation_lease(first, "repair-test", 60)
            .unwrap();
        let data = directory
            .path()
            .join("index/lancedb")
            .join(format!("{old_table}.lance"))
            .join("data");
        let files = fs::read_dir(&data)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "lance")
            })
            .collect::<Vec<_>>();
        assert_ne!(files, [] as [PathBuf; 0]);
        for file in &files {
            fs::write(file, b"deliberately corrupt derived index data").unwrap();
        }
        assert!(workspace.search_hybrid(&request, &model).await.is_err());
        let replacement = workspace.rebuild_hybrid_index(&model).await.unwrap();
        assert_ne!(replacement, first);
        assert_eq!(
            workspace.active_generation().unwrap().unwrap().id,
            replacement
        );
        let recovered = workspace.search_hybrid(&request, &model).await.unwrap();
        assert_eq!(recovered.generation_id, Some(replacement));
        assert_eq!(recovered.evidence_status, expected.evidence_status);
        assert_eq!(recovered.hits[0].block_id, expected.hits[0].block_id);
        assert_eq!(workspace.library_revision().unwrap(), revision);
        assert_eq!(
            workspace
                .block(expected.hits[0].block_id)
                .unwrap()
                .unwrap()
                .version_id,
            imported.version_id
        );
        assert!(object_store::read_and_verify(&workspace.root, &imported.object_hash).is_ok());
        assert!(files.iter().all(|file| file.is_file()));
        let cleanup = workspace.sweep_retired_generations().await.unwrap();
        assert!(cleanup.kept_by_lease.contains(&first));
        assert!(workspace.release_generation_lease(lease.id).unwrap());
    }

    #[tokio::test]
    async fn explicit_rebuild_failure_keeps_published_generation_and_retries_epoch() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        workspace
            .import_document(&document("第一条 测试资料用于登记记录。"))
            .unwrap();
        let model = LocalHashEmbedding::default();
        let first = workspace.rebuild_hybrid_index(&model).await.unwrap();
        let as_of = Date::from_calendar_date(2026, time::Month::December, 18).unwrap();
        let request = SearchRequest::new("测试资料登记记录", 5, as_of);
        let expected = workspace.search_hybrid(&request, &model).await.unwrap();
        assert_ne!(expected.hits, [] as [SearchHit; 0]);
        assert!(
            workspace
                .rebuild_hybrid_index(&UnavailableEmbedding)
                .await
                .is_err()
        );
        assert_eq!(workspace.active_generation().unwrap().unwrap().id, first);
        assert_eq!(
            workspace
                .search_hybrid(&request, &model)
                .await
                .unwrap()
                .hits[0]
                .block_id,
            expected.hits[0].block_id
        );
        let pending = workspace.planned_hybrid_generation_id(&model).unwrap();
        assert_ne!(pending, first);
        assert_eq!(
            workspace.rebuild_hybrid_index(&model).await.unwrap(),
            pending
        );
        assert_eq!(workspace.active_generation().unwrap().unwrap().id, pending);
        assert_eq!(
            workspace
                .search_hybrid(&request, &model)
                .await
                .unwrap()
                .hits[0]
                .block_id,
            expected.hits[0].block_id
        );
    }

    #[tokio::test]
    async fn hybrid_search_returns_fused_candidates_and_rebuild_retires_old_generation() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let mut employment =
            document("第一条 劳动合同解除\n用人单位解除劳动合同应当依法支付经济补偿。");
        employment.external_version_id = Some("employment-v1".into());
        let employment_result = workspace.import_document(&employment).unwrap();

        let mut land = document("第一条 土地承包经营权\n土地承包经营权受法律保护。");
        land.external_version_id = Some("land-v1".into());
        workspace.import_document(&land).unwrap();

        let model = LocalHashEmbedding::default();
        let first_generation = workspace.rebuild_hybrid_index(&model).await.unwrap();
        let inventory = workspace.index_inventory().unwrap();
        assert_eq!(
            inventory.active().map(|generation| generation.id),
            Some(first_generation)
        );
        assert_eq!(inventory.pending_items, 0);
        let as_of = time::Date::from_calendar_date(2026, time::Month::December, 18).unwrap();
        let result = workspace
            .search_hybrid(
                &SearchRequest::new("劳动合同解除经济补偿", 5, as_of),
                &model,
            )
            .await
            .unwrap();
        assert_eq!(result.mode, RetrievalMode::Hybrid);
        assert_eq!(result.generation_id, Some(first_generation));
        assert_ne!(result.hits.len(), 0);
        assert!(
            result
                .hits
                .iter()
                .all(|hit| hit.generation_id == Some(first_generation))
        );
        assert!(
            result
                .hits
                .iter()
                .any(|hit| hit.title.contains("劳动合同解除"))
        );
        assert!(
            result
                .hits
                .iter()
                .any(|hit| hit.lexical_rank.is_some() && hit.dense_rank.is_some())
        );

        let mut privacy = document("第一条 个人信息处理\n处理个人信息应当取得同意。");
        privacy.external_version_id = Some("privacy-v1".into());
        workspace.import_document(&privacy).unwrap();
        let second_generation = workspace.rebuild_hybrid_index(&model).await.unwrap();
        assert_ne!(first_generation, second_generation);

        let retired: String = workspace
            .connection
            .query_row(
                "SELECT status FROM index_generations WHERE id = ?1",
                [first_generation.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(retired, "retired");
        let active_count: i64 = workspace
            .connection
            .query_row(
                "SELECT COUNT(*) FROM index_generations WHERE status = 'active'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(active_count, 1);

        let privacy_result = workspace
            .search_hybrid(&SearchRequest::new("个人信息同意", 5, as_of), &model)
            .await
            .unwrap();
        assert_eq!(privacy_result.generation_id, Some(second_generation));
        assert!(
            privacy_result
                .hits
                .iter()
                .any(|hit| hit.version_id == employment_result.version_id
                    || hit.title.contains("个人信息处理"))
        );
    }

    #[tokio::test]
    async fn exact_article_forms_and_temporal_filters_are_enforced() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let model = LocalHashEmbedding::default();

        let mut active = document(
            "第一条 总则\n合同应当依法履行。\n\n第五百六十三条 合同解除\n当事人可以依法解除合同。",
        );
        active.title = "中华人民共和国民法典".into();
        active.external_version_id = Some("civil-active".into());
        active.authority_status = AuthorityStatus::Effective;
        active.effective_from = Date::from_calendar_date(2021, time::Month::January, 1).ok();
        active.effective_to = None;
        let active_result = workspace.import_document(&active).unwrap();

        let mut future = active.clone();
        future.external_version_id = Some("civil-future".into());
        future.effective_from = Date::from_calendar_date(2030, time::Month::January, 1).ok();
        workspace.import_document(&future).unwrap();

        let mut repealed = active.clone();
        repealed.external_version_id = Some("civil-repealed".into());
        repealed.authority_status = AuthorityStatus::RepealedOrAmended;
        workspace.import_document(&repealed).unwrap();

        let mut unknown = active.clone();
        unknown.external_version_id = Some("civil-unknown".into());
        unknown.authority_status = AuthorityStatus::Unknown;
        unknown.effective_from = None;
        workspace.import_document(&unknown).unwrap();

        let mut expired = active.clone();
        expired.external_version_id = Some("civil-expired".into());
        expired.effective_to =
            Some(Date::from_calendar_date(2024, time::Month::December, 31).unwrap());
        workspace.import_document(&expired).unwrap();

        let as_of = Date::from_calendar_date(2026, time::Month::December, 18).unwrap();
        workspace.rebuild_hybrid_index(&model).await.unwrap();

        for query in [
            "《中华人民共和国民法典》第五百六十三条",
            "民法典 563 条",
            "民 法 典 第五百六十三条",
        ] {
            let request = SearchRequest::new(query, 5, as_of);
            let outcome = workspace.search(&request, &model).await.unwrap();
            assert_eq!(outcome.hits[0].version_id, active_result.version_id);
            assert!(
                outcome.hits[0].exact_match,
                "query {query:?} did not produce an exact hit; notices={:?}",
                outcome.notices
            );
            assert_eq!(outcome.hits[0].lexical_rank, None);
            assert_eq!(outcome.hits[0].dense_rank, None);
        }

        let all_request = SearchRequest::new("民法典第五百六十三条", 10, as_of)
            .with_authority_filter(AuthorityFilter::IncludeAll);
        let all = workspace.search(&all_request, &model).await.unwrap();
        assert!(all.hits.len() >= 5);
        assert!(all.hits.iter().all(|hit| hit.exact_match));
        assert!(
            all.notices
                .iter()
                .any(|notice| notice.contains("ambiguous"))
        );

        let missing_suffix = SearchRequest::new("民法典第五百六十三条之一", 5, as_of);
        let missing = workspace.search(&missing_suffix, &model).await.unwrap();
        assert!(!missing.hits.iter().any(|hit| hit.exact_match));
        assert!(
            missing
                .notices
                .iter()
                .any(|notice| notice.contains("article was not found"))
        );

        let hybrid = workspace
            .search_hybrid(&SearchRequest::new("合同解除", 20, as_of), &model)
            .await
            .unwrap();
        assert_ne!(hybrid.hits.len(), 0);
        assert!(
            hybrid
                .hits
                .iter()
                .all(|hit| hit.version_id == active_result.version_id)
        );
    }
}
