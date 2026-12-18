use std::fs;

use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::model::{
    BlockRevisionId, KbError, LegalUnitId, LegalVersionId, NoteId, NoteRevisionId, Result, WorkId,
};
use crate::object_store;
use crate::workspace::Workspace;

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NoteTarget {
    Work {
        work_id: WorkId,
    },
    Version {
        version_id: LegalVersionId,
    },
    LegalUnit {
        version_id: LegalVersionId,
        legal_unit_id: LegalUnitId,
    },
    /// A text quote is intentionally unbound until reconciliation finds
    /// exactly one matching unit in the selected version.
    Quote {
        version_id: LegalVersionId,
        quote: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorStatus {
    Resolved,
    NeedsReview,
}

impl AnchorStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Resolved => "resolved",
            Self::NeedsReview => "needs_review",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "resolved" => Ok(Self::Resolved),
            "needs_review" => Ok(Self::NeedsReview),
            other => Err(KbError::Storage(format!("unknown anchor status: {other}"))),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Note {
    pub id: NoteId,
    pub revision_id: NoteRevisionId,
    pub body: String,
    pub target: NoteTarget,
    pub status: AnchorStatus,
    pub resolved_block_id: Option<BlockRevisionId>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObjectGcOutcome {
    Deleted,
    Kept { references: usize },
    AlreadyAbsent,
}

impl Workspace {
    #[allow(clippy::needless_pass_by_value)]
    pub fn create_note(&mut self, target: NoteTarget, body: &str) -> Result<Note> {
        if body.trim().is_empty() {
            return Err(KbError::InvalidInput("note body must not be empty".into()));
        }
        validate_target(&self.connection, &target)?;
        let now = unix_timestamp();
        let note_id = NoteId::new();
        let revision_id = NoteRevisionId::new();
        let (version_id, legal_unit_id, work_id, quote, status) = target_columns(&target);
        let transaction = self.connection.transaction().map_err(storage)?;
        transaction
            .execute(
                "INSERT INTO notes(id, created_at, updated_at) VALUES(?1, ?2, ?2)",
                params![note_id.to_string(), now],
            )
            .map_err(storage)?;
        transaction
            .execute(
                "INSERT INTO note_revisions(id, note_id, body, created_at)
                 VALUES(?1, ?2, ?3, ?4)",
                params![
                    revision_id.to_string(),
                    note_id.to_string(),
                    body.trim(),
                    now
                ],
            )
            .map_err(storage)?;
        transaction
            .execute(
                "INSERT INTO note_anchors(
                    note_id, version_id, legal_unit_id, work_id, quote, status
                 ) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    note_id.to_string(),
                    version_id.map(|value| value.to_string()),
                    legal_unit_id.map(|value| value.to_string()),
                    work_id.map(|value| value.to_string()),
                    quote,
                    status.as_str()
                ],
            )
            .map_err(storage)?;
        bump_revision(&transaction)?;
        transaction.commit().map_err(storage)?;
        self.get_note(note_id)?
            .ok_or_else(|| KbError::Storage("new note was not readable".into()))
    }

    /// Appends an immutable note revision; previous revisions remain readable
    /// from SQLite history.
    pub fn update_note(&mut self, note_id: NoteId, body: &str) -> Result<Note> {
        if body.trim().is_empty() {
            return Err(KbError::InvalidInput("note body must not be empty".into()));
        }
        if self.get_note(note_id)?.is_none() {
            return Err(KbError::MissingResource(format!("note {note_id}")));
        }
        let now = unix_timestamp();
        let revision_id = NoteRevisionId::new();
        let transaction = self.connection.transaction().map_err(storage)?;
        transaction
            .execute(
                "INSERT INTO note_revisions(id, note_id, body, created_at)
                 VALUES(?1, ?2, ?3, ?4)",
                params![
                    revision_id.to_string(),
                    note_id.to_string(),
                    body.trim(),
                    now
                ],
            )
            .map_err(storage)?;
        transaction
            .execute(
                "UPDATE notes SET updated_at = ?1 WHERE id = ?2",
                params![now, note_id.to_string()],
            )
            .map_err(storage)?;
        bump_revision(&transaction)?;
        transaction.commit().map_err(storage)?;
        self.get_note(note_id)?
            .ok_or_else(|| KbError::Storage("updated note was not readable".into()))
    }

    pub fn get_note(&self, note_id: NoteId) -> Result<Option<Note>> {
        let row: Option<(String, String, String, String)> = self
            .connection
            .query_row(
                "SELECT n.id, r.id, r.body, a.status
                 FROM notes n
                 JOIN note_revisions r ON r.note_id = n.id
                 JOIN note_anchors a ON a.note_id = n.id
                 WHERE n.id = ?1 AND n.deleted_at IS NULL
                 ORDER BY r.rowid DESC LIMIT 1",
                [note_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(storage)?;
        let Some((id, revision_id, body, status)) = row else {
            return Ok(None);
        };
        let note_id = id
            .parse::<NoteId>()
            .map_err(|error| KbError::Storage(error.to_string()))?;
        let revision_id = revision_id
            .parse::<NoteRevisionId>()
            .map_err(|error| KbError::Storage(error.to_string()))?;
        let (target, created_at, updated_at) = load_target(&self.connection, note_id)?;
        let resolved_block_id = resolved_block(&self.connection, &target)?;
        Ok(Some(Note {
            id: note_id,
            revision_id,
            body,
            target,
            status: AnchorStatus::parse(&status)?,
            resolved_block_id,
            created_at,
            updated_at,
        }))
    }

    /// Lists current revisions for all non-deleted notes, newest first.
    pub fn list_notes(&self) -> Result<Vec<Note>> {
        let mut statement = self
            .connection
            .prepare("SELECT id FROM notes WHERE deleted_at IS NULL ORDER BY updated_at DESC, id")
            .map_err(storage)?;
        let ids = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(storage)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)?;
        let mut notes = Vec::with_capacity(ids.len());
        for id in ids {
            let note_id = id
                .parse::<NoteId>()
                .map_err(|error| KbError::Storage(error.to_string()))?;
            if let Some(note) = self.get_note(note_id)? {
                notes.push(note);
            }
        }
        Ok(notes)
    }

    /// Reconciles anchors after a parser produces new block revisions for a
    /// version. Bound units stay bound while their block revisions exist.
    /// Quote anchors are resolved only when the quote matches exactly one unit.
    pub fn reconcile_note_anchors(&mut self, version_id: LegalVersionId) -> Result<usize> {
        let transaction = self.connection.transaction().map_err(storage)?;
        let rows: Vec<(String, Option<String>, Option<String>)> = {
            let mut statement = transaction
                .prepare(
                    "SELECT note_id, legal_unit_id, quote
                     FROM note_anchors
                     WHERE version_id = ?1",
                )
                .map_err(storage)?;
            let mapped = statement
                .query_map([version_id.to_string()], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })
                .map_err(storage)?;
            mapped
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(storage)?
        };
        let mut changed = 0;
        for (note_id, legal_unit_id, quote) in rows {
            let (next_unit, next_status) = if let Some(unit_id) = legal_unit_id {
                if unit_has_block(&transaction, version_id, &unit_id)? {
                    (Some(unit_id), AnchorStatus::Resolved)
                } else {
                    (Some(unit_id), AnchorStatus::NeedsReview)
                }
            } else if let Some(quote) = quote.filter(|value| !value.trim().is_empty()) {
                let matches = matching_units(&transaction, version_id, quote.trim())?;
                if matches.len() == 1 {
                    (Some(matches[0].clone()), AnchorStatus::Resolved)
                } else {
                    (None, AnchorStatus::NeedsReview)
                }
            } else {
                (None, AnchorStatus::NeedsReview)
            };
            changed += transaction
                .execute(
                    "UPDATE note_anchors
                     SET legal_unit_id = ?1, status = ?2
                     WHERE note_id = ?3",
                    params![next_unit, next_status.as_str(), note_id],
                )
                .map_err(storage)?;
        }
        if changed > 0 {
            bump_revision(&transaction)?;
        }
        transaction.commit().map_err(storage)?;
        Ok(changed)
    }

    pub fn delete_note(&mut self, note_id: NoteId, reason: Option<&str>) -> Result<bool> {
        let now = unix_timestamp();
        let transaction = self.connection.transaction().map_err(storage)?;
        let changed = transaction
            .execute(
                "UPDATE notes SET deleted_at = ?1, updated_at = ?1
                 WHERE id = ?2 AND deleted_at IS NULL",
                params![now, note_id.to_string()],
            )
            .map_err(storage)?;
        if changed == 0 {
            return Ok(false);
        }
        write_tombstone(&transaction, "note", &note_id.to_string(), now, reason)?;
        transaction
            .execute(
                "UPDATE note_anchors SET status = 'needs_review' WHERE note_id = ?1",
                [note_id.to_string()],
            )
            .map_err(storage)?;
        bump_revision(&transaction)?;
        transaction.commit().map_err(storage)?;
        Ok(true)
    }

    pub fn restore_note(&mut self, note_id: NoteId) -> Result<bool> {
        let now = unix_timestamp();
        let transaction = self.connection.transaction().map_err(storage)?;
        let changed = transaction
            .execute(
                "UPDATE notes SET deleted_at = NULL, updated_at = ?1
                 WHERE id = ?2 AND deleted_at IS NOT NULL",
                params![now, note_id.to_string()],
            )
            .map_err(storage)?;
        if changed == 0 {
            return Ok(false);
        }
        transaction
            .execute(
                "DELETE FROM tombstones WHERE entity_type = 'note' AND entity_id = ?1",
                [note_id.to_string()],
            )
            .map_err(storage)?;
        bump_revision(&transaction)?;
        transaction.commit().map_err(storage)?;
        if let Some(Note {
            target:
                NoteTarget::Version { version_id }
                | NoteTarget::LegalUnit { version_id, .. }
                | NoteTarget::Quote { version_id, .. },
            ..
        }) = self.get_note(note_id)?
        {
            self.reconcile_note_anchors(version_id)?;
        }
        Ok(true)
    }

    /// Soft-deletes one legal version. Objects and representations remain
    /// authoritative records and are never removed as a cascade.
    pub fn delete_version(
        &mut self,
        version_id: LegalVersionId,
        reason: Option<&str>,
    ) -> Result<bool> {
        let now = unix_timestamp();
        let transaction = self.connection.transaction().map_err(storage)?;
        let changed = transaction
            .execute(
                "UPDATE legal_versions SET deleted_at = ?1
                 WHERE id = ?2 AND deleted_at IS NULL",
                params![now, version_id.to_string()],
            )
            .map_err(storage)?;
        if changed == 0 {
            return Ok(false);
        }
        write_tombstone(
            &transaction,
            "legal_version",
            &version_id.to_string(),
            now,
            reason,
        )?;
        transaction
            .execute(
                "UPDATE note_anchors SET status = 'needs_review' WHERE version_id = ?1",
                [version_id.to_string()],
            )
            .map_err(storage)?;
        bump_revision(&transaction)?;
        transaction.commit().map_err(storage)?;
        Ok(true)
    }

    pub fn restore_version(&mut self, version_id: LegalVersionId) -> Result<bool> {
        let transaction = self.connection.transaction().map_err(storage)?;
        let changed = transaction
            .execute(
                "UPDATE legal_versions SET deleted_at = NULL
                 WHERE id = ?1 AND deleted_at IS NOT NULL",
                [version_id.to_string()],
            )
            .map_err(storage)?;
        if changed == 0 {
            return Ok(false);
        }
        transaction
            .execute(
                "DELETE FROM tombstones
                 WHERE entity_type = 'legal_version' AND entity_id = ?1",
                [version_id.to_string()],
            )
            .map_err(storage)?;
        bump_revision(&transaction)?;
        transaction.commit().map_err(storage)?;
        self.reconcile_note_anchors(version_id)?;
        Ok(true)
    }

    pub fn tombstones(&self) -> Result<Vec<Tombstone>> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT entity_type, entity_id, deleted_at, reason
                 FROM tombstones ORDER BY deleted_at, entity_type, entity_id",
            )
            .map_err(storage)?;
        let mapped = statement
            .query_map([], |row| {
                Ok(Tombstone {
                    entity_type: row.get(0)?,
                    entity_id: row.get(1)?,
                    deleted_at: row.get(2)?,
                    reason: row.get(3)?,
                })
            })
            .map_err(storage)?;
        mapped
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(storage)
    }

    /// Deletes an object file and catalog row only when no representation
    /// references the object. Soft-deleted versions still retain references.
    pub fn collect_object_if_unreferenced(&mut self, hash: &str) -> Result<ObjectGcOutcome> {
        if !is_sha256(hash) {
            return Err(KbError::InvalidInput("invalid SHA-256 object hash".into()));
        }
        let path = object_store::object_path(&self.root, hash)?;
        let transaction = self.connection.transaction().map_err(storage)?;
        let references: i64 = transaction
            .query_row(
                "SELECT COUNT(*) FROM representations WHERE object_hash = ?1",
                [hash],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if references > 0 {
            return Ok(ObjectGcOutcome::Kept {
                references: usize::try_from(references).unwrap_or(usize::MAX),
            });
        }
        let removed = transaction
            .execute("DELETE FROM objects WHERE hash = ?1", [hash])
            .map_err(storage)?;
        if removed == 0 {
            return Ok(ObjectGcOutcome::AlreadyAbsent);
        }
        transaction.commit().map_err(storage)?;
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(KbError::Storage(error.to_string())),
        }
        Ok(ObjectGcOutcome::Deleted)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Tombstone {
    pub entity_type: String,
    pub entity_id: String,
    pub deleted_at: i64,
    pub reason: Option<String>,
}

fn validate_target(connection: &rusqlite::Connection, target: &NoteTarget) -> Result<()> {
    let exists: bool = match target {
        NoteTarget::Work { work_id } => exists_in(
            connection,
            "SELECT 1 FROM works WHERE id = ?1 AND deleted_at IS NULL",
            &work_id.to_string(),
        )?,
        NoteTarget::Version { version_id } | NoteTarget::Quote { version_id, .. } => exists_in(
            connection,
            "SELECT 1 FROM legal_versions WHERE id = ?1 AND deleted_at IS NULL",
            &version_id.to_string(),
        )?,
        NoteTarget::LegalUnit {
            version_id,
            legal_unit_id,
        } => {
            exists_in_two(
                connection,
                "SELECT 1 FROM legal_units
             WHERE id = ?1 AND version_id = ?2",
                &legal_unit_id.to_string(),
                &version_id.to_string(),
            )? && exists_in(
                connection,
                "SELECT 1 FROM legal_versions WHERE id = ?1 AND deleted_at IS NULL",
                &version_id.to_string(),
            )?
        }
    };
    if exists {
        Ok(())
    } else {
        Err(KbError::MissingResource(format!(
            "note target does not exist: {target:?}"
        )))
    }
}

fn target_columns(
    target: &NoteTarget,
) -> (
    Option<LegalVersionId>,
    Option<LegalUnitId>,
    Option<WorkId>,
    Option<&str>,
    AnchorStatus,
) {
    match target {
        NoteTarget::Work { work_id } => (None, None, Some(*work_id), None, AnchorStatus::Resolved),
        NoteTarget::Version { version_id } => {
            (Some(*version_id), None, None, None, AnchorStatus::Resolved)
        }
        NoteTarget::LegalUnit {
            version_id,
            legal_unit_id,
        } => (
            Some(*version_id),
            Some(*legal_unit_id),
            None,
            None,
            AnchorStatus::Resolved,
        ),
        NoteTarget::Quote { version_id, quote } => (
            Some(*version_id),
            None,
            None,
            Some(quote.as_str()),
            AnchorStatus::NeedsReview,
        ),
    }
}

fn load_target(
    connection: &rusqlite::Connection,
    note_id: NoteId,
) -> Result<(NoteTarget, i64, i64)> {
    connection
        .query_row(
            "SELECT n.created_at, n.updated_at, a.work_id, a.version_id,
                    a.legal_unit_id, a.quote
             FROM notes n JOIN note_anchors a ON a.note_id = n.id
             WHERE n.id = ?1",
            [note_id.to_string()],
            |row| {
                let created_at = row.get(0)?;
                let updated_at = row.get(1)?;
                let work_id: Option<String> = row.get(2)?;
                let version_id: Option<String> = row.get(3)?;
                let legal_unit_id: Option<String> = row.get(4)?;
                let quote: Option<String> = row.get(5)?;
                let target = if let (Some(version_id), Some(unit_id)) =
                    (version_id.as_deref(), legal_unit_id.as_deref())
                {
                    NoteTarget::LegalUnit {
                        version_id: parse_id(version_id)?,
                        legal_unit_id: parse_id(unit_id)?,
                    }
                } else if let (Some(version_id), Some(quote)) =
                    (version_id.as_deref(), quote.as_deref())
                {
                    NoteTarget::Quote {
                        version_id: parse_id(version_id)?,
                        quote: quote.to_owned(),
                    }
                } else if let Some(version_id) = version_id.as_deref() {
                    NoteTarget::Version {
                        version_id: parse_id(version_id)?,
                    }
                } else if let Some(work_id) = work_id.as_deref() {
                    NoteTarget::Work {
                        work_id: parse_id(work_id)?,
                    }
                } else {
                    return Err(rusqlite::Error::InvalidQuery);
                };
                Ok((target, created_at, updated_at))
            },
        )
        .map_err(storage)
}

fn resolved_block(
    connection: &rusqlite::Connection,
    target: &NoteTarget,
) -> Result<Option<BlockRevisionId>> {
    let NoteTarget::LegalUnit {
        version_id,
        legal_unit_id,
    } = target
    else {
        return Ok(None);
    };
    let block: Option<String> = connection
        .query_row(
            "SELECT b.id
             FROM block_revisions b
             JOIN legal_versions v ON v.id = b.version_id
             WHERE b.version_id = ?1 AND b.legal_unit_id = ?2
               AND v.deleted_at IS NULL
             ORDER BY b.created_at DESC, b.rowid DESC LIMIT 1",
            params![version_id.to_string(), legal_unit_id.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    block
        .map(|value| {
            value
                .parse::<BlockRevisionId>()
                .map_err(|error| KbError::Storage(error.to_string()))
        })
        .transpose()
}

fn unit_has_block(
    transaction: &Transaction<'_>,
    version_id: LegalVersionId,
    unit_id: &str,
) -> Result<bool> {
    let count: i64 = transaction
        .query_row(
            "SELECT COUNT(*) FROM block_revisions
             WHERE version_id = ?1 AND legal_unit_id = ?2",
            params![version_id.to_string(), unit_id],
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(count > 0)
}

fn matching_units(
    transaction: &Transaction<'_>,
    version_id: LegalVersionId,
    quote: &str,
) -> Result<Vec<String>> {
    let mut statement = transaction
        .prepare(
            "SELECT DISTINCT u.id
             FROM legal_units u
             JOIN block_revisions b ON b.legal_unit_id = u.id
             WHERE u.version_id = ?1 AND instr(b.text, ?2) > 0
             ORDER BY u.id",
        )
        .map_err(storage)?;
    let mapped = statement
        .query_map(params![version_id.to_string(), quote], |row| row.get(0))
        .map_err(storage)?;
    mapped
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(storage)
}

fn write_tombstone(
    transaction: &Transaction<'_>,
    entity_type: &str,
    entity_id: &str,
    deleted_at: i64,
    reason: Option<&str>,
) -> Result<()> {
    transaction
        .execute(
            "INSERT INTO tombstones(entity_type, entity_id, deleted_at, reason)
             VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(entity_type, entity_id) DO UPDATE SET
                deleted_at = excluded.deleted_at,
                reason = excluded.reason",
            params![entity_type, entity_id, deleted_at, reason],
        )
        .map_err(storage)?;
    Ok(())
}

fn bump_revision(transaction: &Transaction<'_>) -> Result<()> {
    transaction
        .execute(
            "INSERT INTO meta(key, value) VALUES('library_revision', '1')
             ON CONFLICT(key) DO UPDATE SET
                value = CAST(CAST(value AS INTEGER) + 1 AS TEXT)",
            [],
        )
        .map_err(storage)?;
    Ok(())
}

fn exists_in(connection: &rusqlite::Connection, sql: &str, id: &str) -> Result<bool> {
    connection
        .query_row(sql, [id], |_| Ok(()))
        .optional()
        .map(|value| value.is_some())
        .map_err(storage)
}

fn exists_in_two(
    connection: &rusqlite::Connection,
    sql: &str,
    first: &str,
    second: &str,
) -> Result<bool> {
    connection
        .query_row(sql, [first, second], |_| Ok(()))
        .optional()
        .map(|value| value.is_some())
        .map_err(storage)
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn parse_id<T>(value: &str) -> rusqlite::Result<T>
where
    T: std::str::FromStr<Err = uuid::Error>,
{
    value.parse().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

fn unix_timestamp() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

#[allow(clippy::needless_pass_by_value)]
fn storage(error: rusqlite::Error) -> KbError {
    KbError::Storage(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AuthorityStatus, NewDocument, SourceKind};
    use rusqlite::params;
    use tempfile::tempdir;

    fn document(text: &str, external_version_id: &str) -> NewDocument {
        NewDocument {
            source_kind: SourceKind::Regulation,
            title: "Example Law".into(),
            text: text.into(),
            source_id: "manual".into(),
            external_version_id: Some(external_version_id.into()),
            source_url: Some("https://example.invalid/law".into()),
            format: "text/plain".into(),
            parser_version: "plain-v1".into(),
            authority_status: AuthorityStatus::Effective,
            effective_from: None,
            effective_to: None,
            jurisdiction: None,
            tags: Vec::new(),
        }
    }

    #[test]
    fn note_revisions_are_immutable_and_survive_reparse() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let imported = workspace
            .import_document(&document("第一条 总则\n原有内容", "v1"))
            .unwrap();
        let block = workspace
            .blocks_for_version(imported.version_id)
            .unwrap()
            .remove(0);
        let unit_id = block.legal_unit_id.unwrap();
        let created = workspace
            .create_note(
                NoteTarget::LegalUnit {
                    version_id: imported.version_id,
                    legal_unit_id: unit_id,
                },
                "第一版笔记",
            )
            .unwrap();
        assert_eq!(created.status, AnchorStatus::Resolved);
        assert_eq!(created.resolved_block_id, Some(block.block_id));

        let updated = workspace.update_note(created.id, "第二版笔记").unwrap();
        assert_ne!(updated.revision_id, created.revision_id);
        let history: i64 = workspace
            .connection
            .query_row(
                "SELECT COUNT(*) FROM note_revisions WHERE note_id = ?1",
                [created.id.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(history, 2);

        let new_block_id = BlockRevisionId::new();
        workspace
            .connection
            .execute(
                "INSERT INTO block_revisions(
                    id, version_id, legal_unit_id, ordinal, title, text,
                    source_kind, parser_version, created_at
                 ) VALUES(?1, ?2, ?3, 0, '第一条 总则', '新解析内容',
                          'regulation', 'plain-v2', ?4)",
                params![
                    new_block_id.to_string(),
                    imported.version_id.to_string(),
                    unit_id.to_string(),
                    unix_timestamp() + 1
                ],
            )
            .unwrap();
        assert_eq!(
            workspace
                .reconcile_note_anchors(imported.version_id)
                .unwrap(),
            1
        );
        let reloaded = workspace.get_note(created.id).unwrap().unwrap();
        assert_eq!(reloaded.resolved_block_id, Some(new_block_id));
        assert_eq!(reloaded.status, AnchorStatus::Resolved);
        assert_eq!(reloaded.body, "第二版笔记");
    }

    #[test]
    fn quote_anchor_is_resolved_only_when_unique() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let imported = workspace
            .import_document(&document(
                "第一条 甲\n共同文字\n\n第二条 乙\n共同文字",
                "v1",
            ))
            .unwrap();
        let ambiguous = workspace
            .create_note(
                NoteTarget::Quote {
                    version_id: imported.version_id,
                    quote: "共同文字".into(),
                },
                "这是共同条款",
            )
            .unwrap();
        assert_eq!(ambiguous.status, AnchorStatus::NeedsReview);
        workspace
            .reconcile_note_anchors(imported.version_id)
            .unwrap();
        let still_ambiguous = workspace.get_note(ambiguous.id).unwrap().unwrap();
        assert_eq!(still_ambiguous.status, AnchorStatus::NeedsReview);
        assert_eq!(still_ambiguous.resolved_block_id, None);

        let unique_import = workspace
            .import_document(&document("第一条 丙\n唯一短语", "v2"))
            .unwrap();
        let unique = workspace
            .create_note(
                NoteTarget::Quote {
                    version_id: unique_import.version_id,
                    quote: "唯一短语".into(),
                },
                "唯一匹配",
            )
            .unwrap();
        workspace
            .reconcile_note_anchors(unique_import.version_id)
            .unwrap();
        let resolved = workspace.get_note(unique.id).unwrap().unwrap();
        assert_eq!(resolved.status, AnchorStatus::Resolved);
        assert!(resolved.resolved_block_id.is_some());
        assert!(matches!(resolved.target, NoteTarget::LegalUnit { .. }));
    }

    #[test]
    fn soft_delete_writes_tombstones_and_gc_refuses_referenced_object() {
        let directory = tempdir().unwrap();
        let mut workspace = Workspace::open(directory.path()).unwrap();
        let imported = workspace
            .import_document(&document("第一条 总则\n内容", "v1"))
            .unwrap();
        let block = workspace
            .blocks_for_version(imported.version_id)
            .unwrap()
            .remove(0);
        let note = workspace
            .create_note(
                NoteTarget::LegalUnit {
                    version_id: imported.version_id,
                    legal_unit_id: block.legal_unit_id.unwrap(),
                },
                "笔记",
            )
            .unwrap();
        assert!(workspace.delete_note(note.id, Some("test")).unwrap());
        assert!(workspace.get_note(note.id).unwrap().is_none());
        assert!(workspace.restore_note(note.id).unwrap());
        assert!(workspace.get_note(note.id).unwrap().is_some());

        assert!(
            workspace
                .delete_version(imported.version_id, Some("superseded"))
                .unwrap()
        );
        assert_eq!(
            workspace
                .blocks_for_version(imported.version_id)
                .unwrap()
                .len(),
            0
        );
        let after_delete = workspace.get_note(note.id).unwrap().unwrap();
        assert_eq!(after_delete.status, AnchorStatus::NeedsReview);
        assert_eq!(
            workspace
                .collect_object_if_unreferenced(&imported.object_hash)
                .unwrap(),
            ObjectGcOutcome::Kept { references: 1 }
        );
        let tombstones = workspace.tombstones().unwrap();
        assert!(
            tombstones
                .iter()
                .any(|tombstone| tombstone.entity_type == "legal_version")
        );

        assert!(workspace.restore_version(imported.version_id).unwrap());
        assert_ne!(
            workspace
                .blocks_for_version(imported.version_id)
                .unwrap()
                .len(),
            0
        );
        assert_eq!(
            workspace.get_note(note.id).unwrap().unwrap().status,
            AnchorStatus::Resolved
        );
    }
}
