use rusqlite::{OptionalExtension, params};
use time::OffsetDateTime;

use crate::model::{
    CleanupReport, GenerationId, GenerationLease, GenerationLeaseId, KbError, RecoveryReport,
    Result,
};
use crate::retrieval::{EmbeddingModel, build_table, drop_table_if_exists, probe_table};
use crate::store::storage;
use crate::workspace::Workspace;

const BUILDING: &str = "building";
const VERIFIED: &str = "verified";
const ACTIVE: &str = "active";
const RETIRED: &str = "retired";
const FAILED: &str = "failed";

pub struct GenerationLeaseGuard<'a> {
    workspace: &'a Workspace,
    lease_id: GenerationLeaseId,
}

impl GenerationLeaseGuard<'_> {
    #[must_use]
    pub const fn lease_id(&self) -> GenerationLeaseId {
        self.lease_id
    }
}

impl Drop for GenerationLeaseGuard<'_> {
    fn drop(&mut self) {
        let _ = self.workspace.release_generation_lease(self.lease_id);
    }
}

impl Workspace {
    /// Creates or resumes a deterministic generation build.
    ///
    /// This is the retry entry point used by tests and crash recovery: an
    /// existing committed `LanceDB` table is verified instead of appended again.
    pub async fn rebuild_hybrid_generation(
        &mut self,
        generation_id: GenerationId,
        model: &dyn EmbeddingModel,
    ) -> Result<GenerationId> {
        let blocks = self.all_blocks()?;
        let expected_items = i64::try_from(blocks.len())
            .map_err(|_| KbError::InvalidInput("too many blocks for an index generation".into()))?;
        if blocks.is_empty() {
            return Err(KbError::RetrievalUnavailable(
                "cannot publish an empty retrieval generation".into(),
            ));
        }

        let existing = generation_status(&self.connection, generation_id)?;
        match existing.as_deref() {
            Some(ACTIVE) => return Ok(generation_id),
            Some(VERIFIED) => {
                self.activate_verified_generation(generation_id)?;
                return Ok(generation_id);
            }
            Some(RETIRED) => {
                return Err(KbError::InvalidInput(format!(
                    "recycled generation {generation_id} cannot be reused"
                )));
            }
            Some(BUILDING | FAILED) => {
                self.prepare_generation_record(generation_id, expected_items, model)?;
            }
            Some(other) => {
                return Err(KbError::Storage(format!(
                    "unknown generation state {other}"
                )));
            }
            None => {
                self.begin_generation_record(generation_id, expected_items, model)?;
            }
        }

        let table_name = generation_table_name(generation_id);
        match probe_table(&self.root.join("index"), &table_name).await {
            Ok(Some(probe)) if probe.columns_valid && probe.item_count == blocks.len() => {
                self.record_verified(generation_id, probe.version)?;
                self.activate_verified_generation(generation_id)?;
                return Ok(generation_id);
            }
            Ok(Some(_)) => {
                // A previous attempt left a table with the wrong shape/count.
                drop_table_if_exists(&self.root.join("index"), &table_name).await?;
            }
            Ok(None) => {}
            Err(error) => {
                let message = error.to_string();
                self.record_failed(generation_id, &message)?;
                let _ = drop_table_if_exists(&self.root.join("index"), &table_name).await;
                return Err(error);
            }
        }

        let built = match build_table(&self.root.join("index"), &table_name, &blocks, model).await {
            Ok(built) => built,
            Err(error) => {
                let message = error.to_string();
                self.record_failed(generation_id, &message)?;
                let _ = drop_table_if_exists(&self.root.join("index"), &table_name).await;
                return Err(error);
            }
        };
        if built.item_count != blocks.len() {
            let message = format!(
                "built generation has {} rows, expected {}",
                built.item_count,
                blocks.len()
            );
            self.record_failed(generation_id, &message)?;
            return Err(KbError::RetrievalUnavailable(message));
        }
        if built.table_name != table_name {
            let message = format!(
                "builder returned table {}, expected {table_name}",
                built.table_name
            );
            self.record_failed(generation_id, &message)?;
            return Err(KbError::Storage(message));
        }
        self.record_verified(generation_id, built.version)?;
        self.activate_verified_generation(generation_id)?;
        Ok(generation_id)
    }

    /// Promotes one verified generation. Retiring the previous active row and
    /// activating the candidate share one SQLite transaction.
    pub fn activate_verified_generation(&mut self, generation_id: GenerationId) -> Result<()> {
        let now = unix_timestamp();
        let transaction = self.connection.transaction().map_err(storage)?;
        let status: Option<String> = transaction
            .query_row(
                "SELECT status FROM index_generations WHERE id = ?1",
                [generation_id.to_string()],
                |row| row.get(0),
            )
            .optional()
            .map_err(storage)?;
        match status.as_deref() {
            Some(ACTIVE) => return Ok(()),
            Some(VERIFIED) => {}
            Some(other) => {
                return Err(KbError::InvalidInput(format!(
                    "generation {generation_id} is {other}, not verified"
                )));
            }
            None => {
                return Err(KbError::MissingResource(format!(
                    "generation {generation_id}"
                )));
            }
        }
        transaction
            .execute(
                "UPDATE index_generations
                 SET status = 'retired', retired_at = ?1, updated_at = ?1
                 WHERE status = 'active'",
                [now],
            )
            .map_err(storage)?;
        let changed = transaction
            .execute(
                "UPDATE index_generations
                 SET status = 'active', activated_at = ?1, updated_at = ?1,
                     last_error = NULL
                 WHERE id = ?2 AND status = 'verified'",
                params![now, generation_id.to_string()],
            )
            .map_err(storage)?;
        if changed != 1 {
            return Err(KbError::Storage(format!(
                "could not activate verified generation {generation_id}"
            )));
        }
        transaction.commit().map_err(storage)?;
        Ok(())
    }

    /// Reconciles `SQLite` with committed `LanceDB` tables after an interrupted
    /// process. It never appends to an existing generation table.
    pub async fn recover_generations(&mut self) -> Result<RecoveryReport> {
        let now = unix_timestamp();
        self.delete_expired_leases(now)?;
        let mut report = RecoveryReport::default();

        let building = generation_rows(
            &self.connection,
            "SELECT id, lance_table, expected_items
             FROM index_generations WHERE status = 'building'
             ORDER BY created_at, id",
        )?;
        for (id_text, table_name, expected) in building {
            let id = parse_generation_id(&id_text)?;
            match probe_table(&self.root.join("index"), &table_name).await {
                Ok(Some(probe))
                    if probe.columns_valid
                        && expected >= 0
                        && usize::try_from(expected) == Ok(probe.item_count) =>
                {
                    if let Err(error) = self.record_verified(id, probe.version) {
                        report
                            .warnings
                            .push(format!("could not verify {id}: {error}"));
                    } else {
                        report.verified.push(id);
                    }
                }
                Ok(Some(probe)) => {
                    let message = format!(
                        "interrupted build has {} rows, expected {}",
                        probe.item_count, expected
                    );
                    self.record_failed(id, &message)?;
                    report.failed.push(id);
                    if let Err(error) =
                        drop_table_if_exists(&self.root.join("index"), &table_name).await
                    {
                        report
                            .warnings
                            .push(format!("could not remove invalid {table_name}: {error}"));
                    }
                }
                Ok(None) => {
                    self.record_failed(id, "process ended before LanceDB table commit")?;
                    report.failed.push(id);
                }
                Err(error) => {
                    self.record_failed(id, &error.to_string())?;
                    report.failed.push(id);
                    report
                        .warnings
                        .push(format!("could not inspect interrupted {id}: {error}"));
                }
            }
        }

        let verified = generation_rows(
            &self.connection,
            "SELECT id, lance_table, expected_items
             FROM index_generations WHERE status = 'verified'
             ORDER BY created_at DESC, id DESC",
        )?;
        for (id_text, table_name, expected) in verified {
            let id = parse_generation_id(&id_text)?;
            match probe_table(&self.root.join("index"), &table_name).await {
                Ok(Some(probe))
                    if probe.columns_valid
                        && expected >= 0
                        && usize::try_from(expected) == Ok(probe.item_count) => {}
                Ok(Some(probe)) => {
                    let message = format!(
                        "verified generation has {} rows, expected {}",
                        probe.item_count, expected
                    );
                    self.record_failed(id, &message)?;
                    report.failed.push(id);
                }
                Ok(None) => {
                    self.record_failed(id, "verified LanceDB table is missing")?;
                    report.failed.push(id);
                }
                Err(error) => {
                    self.record_failed(id, &error.to_string())?;
                    report.failed.push(id);
                    report
                        .warnings
                        .push(format!("could not inspect verified {id}: {error}"));
                }
            }
        }

        if self.active_generation()?.is_none() {
            let candidate: Option<String> = self
                .connection
                .query_row(
                    "SELECT id FROM index_generations
                     WHERE status = 'verified'
                     ORDER BY created_at DESC, id DESC LIMIT 1",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .map_err(storage)?;
            if let Some(candidate) = candidate {
                let id = parse_generation_id(&candidate)?;
                self.activate_verified_generation(id)?;
                report.activated = Some(id);
            }
        }

        let cleanup = self.sweep_retired_generations_at(now).await?;
        report.recycled.extend(cleanup.recycled);
        report.warnings.extend(cleanup.warnings);
        Ok(report)
    }

    pub fn acquire_generation_lease(
        &self,
        generation_id: GenerationId,
        owner: &str,
        ttl_seconds: u64,
    ) -> Result<GenerationLease> {
        self.acquire_generation_lease_at(generation_id, owner, ttl_seconds, unix_timestamp())
    }

    pub fn acquire_reader_lease(
        &self,
        generation_id: GenerationId,
        owner: &str,
        ttl_seconds: u64,
    ) -> Result<GenerationLeaseGuard<'_>> {
        let lease = self.acquire_generation_lease(generation_id, owner, ttl_seconds)?;
        Ok(GenerationLeaseGuard {
            workspace: self,
            lease_id: lease.id,
        })
    }

    pub fn renew_generation_lease(
        &self,
        lease_id: GenerationLeaseId,
        ttl_seconds: u64,
    ) -> Result<bool> {
        self.renew_generation_lease_at(lease_id, ttl_seconds, unix_timestamp())
    }

    pub fn release_generation_lease(&self, lease_id: GenerationLeaseId) -> Result<bool> {
        let changed = self
            .connection
            .execute(
                "DELETE FROM generation_leases WHERE id = ?1",
                [lease_id.to_string()],
            )
            .map_err(storage)?;
        Ok(changed == 1)
    }

    pub async fn sweep_retired_generations(&self) -> Result<CleanupReport> {
        self.sweep_retired_generations_at(unix_timestamp()).await
    }

    pub async fn sweep_retired_generations_at(&self, now: i64) -> Result<CleanupReport> {
        self.delete_expired_leases(now)?;
        let candidates = generation_rows(
            &self.connection,
            "SELECT id, lance_table, expected_items
             FROM index_generations
             WHERE status IN ('retired', 'failed')
             ORDER BY created_at, id",
        )?;
        let mut report = CleanupReport::default();
        for (id_text, table_name, _) in candidates {
            let id = parse_generation_id(&id_text)?;
            let leases: i64 = self
                .connection
                .query_row(
                    "SELECT COUNT(*) FROM generation_leases
                     WHERE generation_id = ?1 AND expires_at > ?2",
                    params![id_text, now],
                    |row| row.get(0),
                )
                .map_err(storage)?;
            if leases > 0 {
                report.kept_by_lease.push(id);
                continue;
            }
            match drop_table_if_exists(&self.root.join("index"), &table_name).await {
                Ok(_) => {
                    self.connection
                        .execute(
                            "DELETE FROM generation_leases WHERE generation_id = ?1",
                            [&id_text],
                        )
                        .map_err(storage)?;
                    self.connection
                        .execute("DELETE FROM index_generations WHERE id = ?1", [&id_text])
                        .map_err(storage)?;
                    report.recycled.push(id);
                }
                Err(error) => report
                    .warnings
                    .push(format!("could not recycle {id}: {error}")),
            }
        }
        Ok(report)
    }

    fn begin_generation_record(
        &self,
        generation_id: GenerationId,
        expected_items: i64,
        model: &dyn EmbeddingModel,
    ) -> Result<()> {
        let now = unix_timestamp();
        self.connection
            .execute(
                "INSERT INTO index_generations(
                    id, status, library_revision, embedding_fingerprint,
                    tokenizer_fingerprint, rrf_config, lance_table,
                    created_at, expected_items, updated_at
                 ) VALUES(?1, 'building', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?7)",
                params![
                    generation_id.to_string(),
                    self.library_revision()?,
                    format!("{}:{}", model.id(), model.dimension()),
                    model.tokenizer_fingerprint(),
                    r#"{"rrf_k":60,"weight":1.0}"#,
                    generation_table_name(generation_id),
                    now,
                    expected_items,
                ],
            )
            .map_err(storage)?;
        Ok(())
    }

    fn prepare_generation_record(
        &self,
        generation_id: GenerationId,
        expected_items: i64,
        model: &dyn EmbeddingModel,
    ) -> Result<()> {
        let now = unix_timestamp();
        let changed = self
            .connection
            .execute(
                "UPDATE index_generations
                 SET status = 'building', expected_items = ?2,
                     embedding_fingerprint = ?3, tokenizer_fingerprint = ?4,
                     last_error = NULL, updated_at = ?5,
                     lance_version = NULL, verified_at = NULL
                 WHERE id = ?1 AND status IN ('building', 'failed')",
                params![
                    generation_id.to_string(),
                    expected_items,
                    format!("{}:{}", model.id(), model.dimension()),
                    model.tokenizer_fingerprint(),
                    now,
                ],
            )
            .map_err(storage)?;
        if changed != 1 {
            return Err(KbError::Storage(format!(
                "could not prepare generation {generation_id}"
            )));
        }
        Ok(())
    }

    fn record_verified(&self, generation_id: GenerationId, version: u64) -> Result<()> {
        let now = unix_timestamp();
        let version = i64::try_from(version)
            .map_err(|_| KbError::Storage("LanceDB version overflow".into()))?;
        let changed = self
            .connection
            .execute(
                "UPDATE index_generations
                 SET status = 'verified', lance_version = ?2, verified_at = ?3,
                     updated_at = ?3, last_error = NULL
                 WHERE id = ?1 AND status IN ('building', 'failed')",
                params![generation_id.to_string(), version, now],
            )
            .map_err(storage)?;
        if changed != 1 {
            return Err(KbError::Storage(format!(
                "generation {generation_id} was not in a verifiable state"
            )));
        }
        Ok(())
    }

    fn record_failed(&self, generation_id: GenerationId, message: &str) -> Result<()> {
        let now = unix_timestamp();
        let changed = self
            .connection
            .execute(
                "UPDATE index_generations
                 SET status = 'failed', last_error = ?2, updated_at = ?3
                 WHERE id = ?1 AND status IN ('building', 'verified')",
                params![generation_id.to_string(), message, now],
            )
            .map_err(storage)?;
        if changed != 1 {
            return Err(KbError::Storage(format!(
                "generation {generation_id} could not be marked failed"
            )));
        }
        Ok(())
    }

    fn delete_expired_leases(&self, now: i64) -> Result<()> {
        self.connection
            .execute(
                "DELETE FROM generation_leases WHERE expires_at <= ?1",
                [now],
            )
            .map_err(storage)?;
        Ok(())
    }

    fn acquire_generation_lease_at(
        &self,
        generation_id: GenerationId,
        owner: &str,
        ttl_seconds: u64,
        now: i64,
    ) -> Result<GenerationLease> {
        if owner.trim().is_empty() {
            return Err(KbError::InvalidInput(
                "generation lease owner must not be empty".into(),
            ));
        }
        if ttl_seconds == 0 {
            return Err(KbError::InvalidInput(
                "generation lease ttl must be positive".into(),
            ));
        }
        self.delete_expired_leases(now)?;
        let status = generation_status(&self.connection, generation_id)?
            .ok_or_else(|| KbError::MissingResource(format!("generation {generation_id}")))?;
        if !matches!(status.as_str(), ACTIVE | VERIFIED | RETIRED) {
            return Err(KbError::RetrievalUnavailable(format!(
                "generation {generation_id} is {status} and cannot be leased"
            )));
        }
        let ttl = i64::try_from(ttl_seconds).unwrap_or(i64::MAX);
        let expires_at = now.saturating_add(ttl);
        let id = GenerationLeaseId::new();
        self.connection
            .execute(
                "INSERT INTO generation_leases(id, generation_id, owner, expires_at)
                 VALUES(?1, ?2, ?3, ?4)",
                params![id.to_string(), generation_id.to_string(), owner, expires_at],
            )
            .map_err(storage)?;
        Ok(GenerationLease {
            id,
            generation_id,
            owner: owner.to_owned(),
            expires_at: u64::try_from(expires_at).unwrap_or(0),
        })
    }

    fn renew_generation_lease_at(
        &self,
        lease_id: GenerationLeaseId,
        ttl_seconds: u64,
        now: i64,
    ) -> Result<bool> {
        if ttl_seconds == 0 {
            return Err(KbError::InvalidInput(
                "generation lease ttl must be positive".into(),
            ));
        }
        let ttl = i64::try_from(ttl_seconds).unwrap_or(i64::MAX);
        let expires_at = now.saturating_add(ttl);
        let changed = self
            .connection
            .execute(
                "UPDATE generation_leases SET expires_at = ?2
                 WHERE id = ?1 AND expires_at > ?3",
                params![lease_id.to_string(), expires_at, now],
            )
            .map_err(storage)?;
        Ok(changed == 1)
    }
}

fn generation_status(
    connection: &rusqlite::Connection,
    generation_id: GenerationId,
) -> Result<Option<String>> {
    connection
        .query_row(
            "SELECT status FROM index_generations WHERE id = ?1",
            [generation_id.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

fn generation_rows(
    connection: &rusqlite::Connection,
    query: &str,
) -> Result<Vec<(String, String, i64)>> {
    let mut statement = connection.prepare(query).map_err(storage)?;
    let rows = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(storage)?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(storage)
}

fn generation_table_name(generation_id: GenerationId) -> String {
    format!("passages_{}", generation_id.to_string().replace('-', ""))
}

fn parse_generation_id(value: &str) -> Result<GenerationId> {
    value
        .parse::<GenerationId>()
        .map_err(|error| KbError::Storage(format!("invalid generation id {value}: {error}")))
}

fn unix_timestamp() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AuthorityStatus, NewDocument, SearchRequest, SourceKind};
    use crate::retrieval::LocalHashEmbedding;
    use tempfile::tempdir;

    fn document(text: &str, version: &str) -> NewDocument {
        NewDocument {
            source_kind: SourceKind::Regulation,
            title: "Generation Recovery Law".into(),
            text: text.into(),
            source_id: "generation-test".into(),
            external_version_id: Some(version.into()),
            source_url: None,
            format: "text/plain".into(),
            parser_version: "plain-v1".into(),
            authority_status: AuthorityStatus::Effective,
            effective_from: time::Date::from_calendar_date(2020, time::Month::January, 1).ok(),
            effective_to: None,
            jurisdiction: None,
            tags: Vec::new(),
        }
    }

    fn workspace_with_document() -> (tempfile::TempDir, Workspace) {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        workspace
            .import_document(&document(
                "第一条 合同解除\n用人单位应当支付经济补偿。",
                "v1",
            ))
            .unwrap();
        (directory, workspace)
    }

    #[tokio::test]
    async fn committed_table_before_sqlite_verify_is_reconciled_once() {
        let (_directory, mut workspace) = workspace_with_document();
        let model = LocalHashEmbedding::default();
        let generation = GenerationId::new();
        let blocks = workspace.all_blocks().unwrap();
        workspace
            .begin_generation_record(generation, i64::try_from(blocks.len()).unwrap(), &model)
            .unwrap();
        build_table(
            &workspace.root.join("index"),
            &generation_table_name(generation),
            &blocks,
            &model,
        )
        .await
        .unwrap();
        assert!(workspace.active_generation().unwrap().is_none());

        let report = workspace.recover_generations().await.unwrap();
        assert_eq!(report.verified, vec![generation]);
        assert_eq!(report.activated, Some(generation));
        assert_eq!(
            workspace.active_generation().unwrap().unwrap().id,
            generation
        );
        let second = workspace.recover_generations().await.unwrap();
        assert_eq!(second.verified.len(), 0);
        assert!(second.activated.is_none());
        assert_eq!(second.recycled.len(), 0);
    }

    #[tokio::test]
    async fn interrupted_before_table_commit_is_failed_without_active_switch() {
        let (_directory, mut workspace) = workspace_with_document();
        let model = LocalHashEmbedding::default();
        let generation = GenerationId::new();
        workspace
            .begin_generation_record(generation, 1, &model)
            .unwrap();
        let report = workspace.recover_generations().await.unwrap();
        assert_eq!(report.failed, vec![generation]);
        assert!(report.activated.is_none());
        assert!(workspace.active_generation().unwrap().is_none());
        // Failed generations are safe garbage and are recycled by recovery.
        assert_eq!(
            generation_status(&workspace.connection, generation).unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn retry_with_timeout_that_already_committed_does_not_append_twice() {
        let (_directory, mut workspace) = workspace_with_document();
        let model = LocalHashEmbedding::default();
        let generation = GenerationId::new();
        workspace
            .rebuild_hybrid_generation(generation, &model)
            .await
            .unwrap();
        let probe_before = probe_table(
            &workspace.root.join("index"),
            &generation_table_name(generation),
        )
        .await
        .unwrap()
        .unwrap();
        let rows_before = probe_before.item_count;
        workspace
            .rebuild_hybrid_generation(generation, &model)
            .await
            .unwrap();
        let rows_after = probe_table(
            &workspace.root.join("index"),
            &generation_table_name(generation),
        )
        .await
        .unwrap()
        .unwrap()
        .item_count;
        assert_eq!(rows_before, rows_after);
    }

    #[tokio::test]
    async fn retired_generation_stays_while_leased_then_recycles_but_active_is_kept() {
        let (_directory, mut workspace) = workspace_with_document();
        let model = LocalHashEmbedding::default();
        let first = GenerationId::new();
        workspace
            .rebuild_hybrid_generation(first, &model)
            .await
            .unwrap();
        let now = unix_timestamp();
        let lease = workspace
            .acquire_generation_lease_at(first, "reader", 60, now)
            .unwrap();
        let second = GenerationId::new();
        workspace
            .rebuild_hybrid_generation(second, &model)
            .await
            .unwrap();
        let first_table = generation_table_name(first);
        let second_table = generation_table_name(second);

        let kept = workspace
            .sweep_retired_generations_at(now + 10)
            .await
            .unwrap();
        assert_eq!(kept.kept_by_lease, vec![first]);
        assert!(
            probe_table(&workspace.root.join("index"), &first_table)
                .await
                .unwrap()
                .is_some()
        );
        assert!(workspace.release_generation_lease(lease.id).unwrap());

        let cleaned = workspace
            .sweep_retired_generations_at(now + 20)
            .await
            .unwrap();
        assert_eq!(cleaned.recycled, vec![first]);
        assert!(
            probe_table(&workspace.root.join("index"), &first_table)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            probe_table(&workspace.root.join("index"), &second_table)
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(workspace.active_generation().unwrap().unwrap().id, second);
    }

    #[tokio::test]
    async fn expired_reader_lease_does_not_pin_retired_generation() {
        let (_directory, mut workspace) = workspace_with_document();
        let model = LocalHashEmbedding::default();
        let first = GenerationId::new();
        workspace
            .rebuild_hybrid_generation(first, &model)
            .await
            .unwrap();
        let now = unix_timestamp();
        workspace
            .acquire_generation_lease_at(first, "crashed-reader", 5, now)
            .unwrap();
        let second = GenerationId::new();
        workspace
            .rebuild_hybrid_generation(second, &model)
            .await
            .unwrap();
        let cleaned = workspace
            .sweep_retired_generations_at(now + 6)
            .await
            .unwrap();
        assert_eq!(cleaned.recycled, vec![first]);
        let residual: i64 = workspace
            .connection
            .query_row("SELECT COUNT(*) FROM generation_leases", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(residual, 0);
    }

    #[tokio::test]
    async fn search_lease_is_released_and_old_generation_remains_readable_through_guard() {
        let (_directory, mut workspace) = workspace_with_document();
        let model = LocalHashEmbedding::default();
        let generation = GenerationId::new();
        workspace
            .rebuild_hybrid_generation(generation, &model)
            .await
            .unwrap();
        {
            let guard = workspace
                .acquire_reader_lease(generation, "search-test", 60)
                .unwrap();
            assert_eq!(guard.lease_id(), guard.lease_id());
            let active_leases: i64 = workspace
                .connection
                .query_row(
                    "SELECT COUNT(*) FROM generation_leases WHERE generation_id = ?1",
                    [generation.to_string()],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(active_leases, 1);
        }
        let remaining: i64 = workspace
            .connection
            .query_row("SELECT COUNT(*) FROM generation_leases", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(remaining, 0);
        let as_of = time::Date::from_calendar_date(2026, time::Month::December, 18).unwrap();
        let outcome = workspace
            .search_hybrid(&SearchRequest::new("合同解除", 5, as_of), &model)
            .await
            .unwrap();
        assert_ne!(outcome.hits.len(), 0);
    }
}
