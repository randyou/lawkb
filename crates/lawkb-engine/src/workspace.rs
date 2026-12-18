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

use crate::exact::{
    authority_is_visible, normalize_article_key, parse_exact_query, parse_title_only_query,
    title_matches,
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

    pub async fn rebuild_hybrid_index(
        &mut self,
        model: &dyn EmbeddingModel,
    ) -> Result<GenerationId> {
        let generation_id = self.planned_hybrid_generation_id(model)?;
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
        self.search_hybrid_details(request, model)
            .await
            .map(|(outcome, _)| outcome)
    }

    async fn search_hybrid_details(
        &self,
        request: &SearchRequest,
        model: &dyn EmbeddingModel,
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
                excerpt: truncate_chars(&block.text, 400),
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
        let evidence = assess_evidence_with_anchor(
            &hits,
            (mode == RetrievalMode::Hybrid)
                .then(|| model.dense_evidence_threshold())
                .flatten(),
            dense_anchor_similarity,
            request.query.as_str(),
        );
        push_evidence_notice(&mut notices, &evidence);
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
        if request.query.trim().is_empty() {
            return Err(KbError::InvalidInput("query must not be empty".into()));
        }
        let filters = request.filters.normalized()?;
        let (mut exact_hits, mut notices) = self.exact_search(request, &filters)?;
        exact_hits.truncate(request.limit);
        if exact_hits.len() >= request.limit {
            return Ok(SearchOutcome {
                mode: RetrievalMode::ExactOnly,
                generation_id: exact_hits.first().and_then(|hit| hit.generation_id),
                hits: exact_hits,
                evidence_status: EvidenceStatus::Sufficient,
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
        let (hybrid, dense_anchor_similarity) =
            match self.search_hybrid_details(&hybrid_request, model).await {
                Ok((outcome, anchor)) => (Some(outcome), anchor),
                Err(KbError::RetrievalUnavailable(reason)) if !exact_hits.is_empty() => {
                    notices.push(format!("hybrid retrieval unavailable: {reason}"));
                    (None, None)
                }
                Err(error) => return Err(error),
            };
        let Some(hybrid) = hybrid else {
            return Ok(SearchOutcome {
                mode: RetrievalMode::ExactOnly,
                generation_id: exact_hits.first().and_then(|hit| hit.generation_id),
                hits: exact_hits,
                evidence_status: EvidenceStatus::Sufficient,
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
        let evidence = assess_evidence_with_anchor(
            &exact_hits,
            (hybrid.mode == RetrievalMode::Hybrid)
                .then(|| model.dense_evidence_threshold())
                .flatten(),
            dense_anchor_similarity,
            request.query.as_str(),
        );
        push_evidence_notice(&mut notices, &evidence);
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
        let parsed = parse_exact_query(&request.query);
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
                    excerpt: truncate_chars(&block.text, 400),
                    title: block.title,
                    document_title: block.document_title,
                    excerpt_highlight: None,
                    source_kind: block.source_kind,
                    source_id: block.source_id,
                    source_url: block.source_url,
                    jurisdiction: block.jurisdiction,
                    tags: block.tags,
                    exact_match: true,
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

const STRONG_CJK_MIN_BIGRAMS: usize = 2;
const STRONG_CJK_MIN_RUNS: usize = 2;
const STRONG_CJK_MIN_COVERAGE_PERCENT: usize = 15;
const STRONG_LATIN_MIN_WORDS: usize = 3;
const STRONG_LATIN_MIN_COVERAGE_PERCENT: usize = 60;
const CJK_FUNCTION_CHARS: &str = "的了是有在和与及或对为将把被这那哪些什么怎么怎样如何是否能够可以应当需要规定情况时候吗呢啊吧么";
const GENERIC_LEGAL_BIGRAMS: &[&str] = &[
    "需要", "规定", "情况", "时候", "什么", "怎么", "怎样", "如何", "可以", "应当", "应该", "是否",
    "有关", "相关", "问题", "法律", "法规", "律文", "文件", "材料", "办理", "提交", "申请", "要求",
    "已经", "没有", "但没", "有没", "么办", "哪些", "这个", "本次", "某次",
];
const LATIN_STOP_WORDS: &[&str] = &[
    "the", "a", "an", "is", "are", "was", "were", "be", "been", "to", "of", "and", "or", "for",
    "in", "on", "with", "by", "from", "what", "how", "which", "who", "whom", "when", "where",
    "this", "that", "these", "those", "it", "its", "as", "at", "do", "does", "did", "can", "could",
    "should", "would", "may", "might", "not", "no",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EvidenceReason {
    ExactMatch,
    LexicalMatch,
    DenseSemanticMatch,
    StrongTextualOverlap,
    NoCandidates,
    DenseUncalibrated,
    DenseBelowThreshold,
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

#[derive(Clone, Copy, Debug)]
struct EvidenceDecision {
    status: EvidenceStatus,
    reason: EvidenceReason,
    dense_anchor_similarity: Option<f64>,
    threshold: Option<f64>,
    overlap: Option<TextualOverlap>,
}

#[cfg(test)]
fn assess_evidence(hits: &[SearchHit], threshold: Option<f64>) -> EvidenceDecision {
    assess_evidence_with_anchor(hits, threshold, None, "")
}

fn assess_evidence_with_anchor(
    hits: &[SearchHit],
    threshold: Option<f64>,
    dense_anchor_hint: Option<f64>,
    query: &str,
) -> EvidenceDecision {
    if hits.iter().any(|hit| hit.exact_match) {
        return EvidenceDecision {
            status: EvidenceStatus::Sufficient,
            reason: EvidenceReason::ExactMatch,
            dense_anchor_similarity: None,
            threshold,
            overlap: None,
        };
    }
    if threshold.is_none() && hits.iter().any(|hit| hit.lexical_rank.is_some()) {
        return EvidenceDecision {
            status: EvidenceStatus::Sufficient,
            reason: EvidenceReason::LexicalMatch,
            dense_anchor_similarity: None,
            threshold,
            overlap: None,
        };
    }
    let dense_anchor_similarity = dense_anchor_hint.or_else(|| {
        hits.iter()
            .filter(|hit| hit.dense_rank == Some(1))
            .filter_map(|hit| hit.dense_similarity)
            .max_by(f64::total_cmp)
    });
    if hits.is_empty() {
        return EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: EvidenceReason::NoCandidates,
            dense_anchor_similarity,
            threshold,
            overlap: None,
        };
    }
    let Some(threshold) = threshold else {
        return EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: EvidenceReason::DenseUncalibrated,
            dense_anchor_similarity,
            threshold: None,
            overlap: None,
        };
    };
    if dense_anchor_similarity.is_some_and(|similarity| similarity >= threshold) {
        EvidenceDecision {
            status: EvidenceStatus::Sufficient,
            reason: EvidenceReason::DenseSemanticMatch,
            dense_anchor_similarity,
            threshold: Some(threshold),
            overlap: None,
        }
    } else if let Some(overlap) = strong_textual_overlap(query, hits) {
        EvidenceDecision {
            status: EvidenceStatus::Sufficient,
            reason: EvidenceReason::StrongTextualOverlap,
            dense_anchor_similarity,
            threshold: Some(threshold),
            overlap: Some(overlap),
        }
    } else {
        EvidenceDecision {
            status: EvidenceStatus::Insufficient,
            reason: EvidenceReason::DenseBelowThreshold,
            dense_anchor_similarity,
            threshold: Some(threshold),
            overlap: None,
        }
    }
}

fn strong_textual_overlap(query: &str, hits: &[SearchHit]) -> Option<TextualOverlap> {
    let query_bigrams = distinctive_cjk_bigrams(query);
    let query_words = latin_words(query);
    let mut best: Option<TextualOverlap> = None;

    for hit in hits {
        let text = format!("{} {} {}", hit.document_title, hit.title, hit.excerpt);
        if !query_bigrams.is_empty() {
            let candidate_bigrams = all_cjk_bigrams(&text);
            let matched = query_bigrams.intersection(&candidate_bigrams).count();
            let total = query_bigrams.len();
            let runs = matched_cjk_bigram_runs(query, &query_bigrams, &candidate_bigrams);
            if matched >= STRONG_CJK_MIN_BIGRAMS
                && runs >= STRONG_CJK_MIN_RUNS
                && matched.saturating_mul(100)
                    >= total.saturating_mul(STRONG_CJK_MIN_COVERAGE_PERCENT)
            {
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
            let candidate_words = latin_words(&text);
            let matched = query_words.intersection(&candidate_words).count();
            let total = query_words.len();
            if matched >= STRONG_LATIN_MIN_WORDS
                && matched.saturating_mul(100)
                    >= total.saturating_mul(STRONG_LATIN_MIN_COVERAGE_PERCENT)
            {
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

fn matched_cjk_bigram_runs(
    query: &str,
    query_bigrams: &HashSet<String>,
    candidate_bigrams: &HashSet<String>,
) -> usize {
    let mut runs = 0;
    let mut current = Vec::new();
    for character in query.chars().chain(std::iter::once(' ')) {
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

fn distinctive_cjk_bigrams(value: &str) -> HashSet<String> {
    cjk_bigrams(value, true)
}

fn all_cjk_bigrams(value: &str) -> HashSet<String> {
    cjk_bigrams(value, false)
}

fn cjk_bigrams(value: &str, distinctive_only: bool) -> HashSet<String> {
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
                    .all(|character| CJK_FUNCTION_CHARS.contains(*character))
                    || GENERIC_LEGAL_BIGRAMS.contains(&bigram.as_str()))
            {
                continue;
            }
            result.insert(bigram);
        }
        run.clear();
    }
    result
}

fn latin_words(value: &str) -> HashSet<String> {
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
                && !LATIN_STOP_WORDS.contains(&current.as_str())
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

fn push_evidence_notice(notices: &mut Vec<String>, decision: &EvidenceDecision) {
    let notice = match decision.reason {
        EvidenceReason::ExactMatch | EvidenceReason::LexicalMatch => return,
        EvidenceReason::DenseSemanticMatch => format!(
            "evidence sufficient: calibrated dense semantic match accepted \
             (nearest-neighbour cosine similarity {:.4} >= threshold {:.4})",
            decision.dense_anchor_similarity.unwrap_or_default(),
            decision.threshold.unwrap_or_default()
        ),
        EvidenceReason::StrongTextualOverlap => {
            let overlap = decision.overlap.unwrap_or(TextualOverlap {
                kind: OverlapKind::CjkBigrams,
                matched: 0,
                total: 0,
                runs: 0,
            });
            format!(
                "evidence sufficient: strong textual overlap accepted (matched {} of {} {} in {} distinct runs)",
                overlap.matched,
                overlap.total,
                overlap.kind.label(),
                overlap.runs
            )
        }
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
    fn evidence_assessment_prefers_exact_and_lexical_then_calibrated_dense() {
        let exact = assess_evidence(&[evidence_hit(true, None, None, None)], Some(0.7));
        assert_eq!(exact.status, EvidenceStatus::Sufficient);
        assert_eq!(exact.reason, EvidenceReason::ExactMatch);

        let lexical = assess_evidence(&[evidence_hit(false, Some(1), Some(1), Some(0.1))], None);
        assert_eq!(lexical.status, EvidenceStatus::Sufficient);
        assert_eq!(lexical.reason, EvidenceReason::LexicalMatch);

        let calibrated_lexical = assess_evidence(
            &[evidence_hit(false, Some(1), Some(1), Some(0.1))],
            Some(0.7),
        );
        assert_eq!(calibrated_lexical.status, EvidenceStatus::Insufficient);
        assert_eq!(
            calibrated_lexical.reason,
            EvidenceReason::DenseBelowThreshold
        );

        let dense = assess_evidence(&[evidence_hit(false, None, Some(1), Some(0.72))], Some(0.7));
        assert_eq!(dense.status, EvidenceStatus::Sufficient);
        assert_eq!(dense.reason, EvidenceReason::DenseSemanticMatch);

        let weak = assess_evidence(&[evidence_hit(false, None, Some(1), Some(0.69))], Some(0.7));
        assert_eq!(weak.status, EvidenceStatus::Insufficient);
        assert_eq!(weak.reason, EvidenceReason::DenseBelowThreshold);

        let uncalibrated = assess_evidence(&[evidence_hit(false, None, Some(1), Some(0.95))], None);
        assert_eq!(uncalibrated.status, EvidenceStatus::Insufficient);
        assert_eq!(uncalibrated.reason, EvidenceReason::DenseUncalibrated);

        let empty = assess_evidence(&[], None);
        assert_eq!(empty.status, EvidenceStatus::Insufficient);
        assert_eq!(empty.reason, EvidenceReason::NoCandidates);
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
        let mut hit = evidence_hit(false, None, Some(1), Some(0.42));
        hit.title = "演示裁判理由认为，通知义务是否履行应结合送达记录和合理准备时间判断。".into();
        hit.excerpt = "通知义务是否履行应结合送达记录和合理准备时间判断。".into();
        let decision = assess_evidence_with_anchor(
            &[hit],
            Some(0.605),
            Some(0.42),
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
        assert_eq!(rejected.reason, EvidenceReason::DenseBelowThreshold);
        assert!(rejected.overlap.is_none());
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
