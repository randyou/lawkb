use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

use crate::model::{KbError, Result};
use crate::object_store;
use crate::store::SCHEMA_VERSION;
use crate::workspace::Workspace;

const BACKUP_FORMAT_VERSION: u32 = 1;
const MANIFEST_NAME: &str = "manifest.json";
const DATABASE_NAME: &str = "library.sqlite3";
const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BackupManifest {
    pub format_version: u32,
    pub schema_version: u32,
    pub app_version: String,
    pub library_revision: u64,
    pub created_at_unix: i64,
    pub database_sha256: String,
    pub database_size: u64,
    pub objects: Vec<BackupObject>,
    pub excluded: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BackupObject {
    pub hash: String,
    pub size: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BackupOutcome {
    pub backup_dir: PathBuf,
    pub manifest: BackupManifest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RestoreOutcome {
    pub root: PathBuf,
    pub schema_version: u32,
    pub library_revision: u64,
    pub objects_restored: usize,
    pub needs_index_rebuild: bool,
}

pub fn create(workspace: &Workspace, destination: &Path) -> Result<BackupOutcome> {
    if destination.exists() {
        return Err(KbError::InvalidInput(format!(
            "backup destination already exists: {}",
            destination.display()
        )));
    }
    if destination_parent_within(&workspace.root, destination)? {
        return Err(KbError::InvalidInput(
            "backup destination must be outside the active workspace".into(),
        ));
    }
    ensure_quiescent(workspace)?;

    let staging = staging_path(destination, "backup")?;
    let result = create_staged(workspace, &staging, destination);
    match result {
        Ok(mut outcome) => {
            fs::rename(&staging, destination).map_err(io)?;
            outcome.backup_dir = destination.to_path_buf();
            Ok(outcome)
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            Err(error)
        }
    }
}

fn create_staged(
    workspace: &Workspace,
    staging: &Path,
    destination: &Path,
) -> Result<BackupOutcome> {
    fs::create_dir_all(staging).map_err(io)?;
    let database_path = staging.join(DATABASE_NAME);
    workspace
        .connection
        .execute("VACUUM INTO ?1", [database_path.to_string_lossy().as_ref()])
        .map_err(storage)?;
    sync_file(&database_path)?;
    let (database_sha256, database_size) = hash_and_size(&database_path)?;

    let mut statement = workspace
        .connection
        .prepare(
            "SELECT DISTINCT o.hash, o.size
             FROM objects o
             JOIN representations r ON r.object_hash = o.hash
             ORDER BY o.hash",
        )
        .map_err(storage)?;
    let rows = statement
        .query_map([], |row| {
            Ok(BackupObject {
                hash: row.get(0)?,
                size: u64::try_from(row.get::<_, i64>(1)?)
                    .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(1, i64::MIN))?,
            })
        })
        .map_err(storage)?;
    let objects = rows
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(storage)?;
    for object in &objects {
        validate_hash(&object.hash)?;
        let source = object_store::object_path(&workspace.root, &object.hash)?;
        let relative = object_relative_path(&object.hash);
        let target = staging.join(&relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(io)?;
        }
        copy_and_verify(&source, &target, &object.hash, object.size)?;
    }

    let manifest = BackupManifest {
        format_version: BACKUP_FORMAT_VERSION,
        schema_version: u32::try_from(SCHEMA_VERSION)
            .map_err(|_| KbError::Storage("schema version overflow".into()))?,
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        library_revision: workspace.library_revision()?,
        created_at_unix: OffsetDateTime::now_utc().unix_timestamp(),
        database_sha256,
        database_size,
        objects,
        excluded: vec![
            "index".into(),
            "cache".into(),
            "models".into(),
            "credentials".into(),
        ],
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| KbError::Storage(error.to_string()))?;
    let manifest_path = staging.join(MANIFEST_NAME);
    let mut manifest_file = File::create(&manifest_path).map_err(io)?;
    manifest_file.write_all(&manifest_bytes).map_err(io)?;
    manifest_file.sync_all().map_err(io)?;
    Ok(BackupOutcome {
        backup_dir: destination.to_path_buf(),
        manifest,
    })
}

pub fn restore(backup_dir: &Path, destination: &Path) -> Result<RestoreOutcome> {
    if destination.exists() {
        return Err(KbError::InvalidInput(format!(
            "restore destination already exists: {}",
            destination.display()
        )));
    }
    if destination_parent_within(backup_dir, destination)? {
        return Err(KbError::InvalidInput(
            "restore destination must be outside the backup directory".into(),
        ));
    }
    let manifest = read_manifest(backup_dir)?;
    validate_manifest(&manifest)?;

    let backup_database = backup_dir.join(DATABASE_NAME);
    ensure_regular_file(&backup_database)?;
    validate_backup_database(&backup_database, &manifest)?;
    for object in &manifest.objects {
        let source = backup_dir.join(object_relative_path(&object.hash));
        ensure_regular_file(&source)?;
        let (hash, size) = hash_and_size(&source)?;
        if hash != object.hash || size != object.size {
            return Err(KbError::CorruptResource(format!(
                "backup object {} failed verification",
                object.hash
            )));
        }
    }

    let staging = staging_path(destination, "restore")?;
    let result = restore_staged(
        backup_dir,
        &backup_database,
        &manifest,
        &staging,
        destination,
    );
    match result {
        Ok(outcome) => {
            fs::rename(&staging, destination).map_err(io)?;
            Ok(RestoreOutcome {
                root: destination.to_path_buf(),
                ..outcome
            })
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            Err(error)
        }
    }
}

fn restore_staged(
    backup_dir: &Path,
    backup_database: &Path,
    manifest: &BackupManifest,
    staging: &Path,
    destination: &Path,
) -> Result<RestoreOutcome> {
    fs::create_dir_all(staging).map_err(io)?;
    for directory in ["objects", "index", "cache", "models"] {
        fs::create_dir_all(staging.join(directory)).map_err(io)?;
    }

    let restored_database = staging.join(DATABASE_NAME);
    fs::copy(backup_database, &restored_database).map_err(io)?;
    sync_file(&restored_database)?;
    let (restored_hash, restored_size) = hash_and_size(&restored_database)?;
    if restored_hash != manifest.database_sha256 || restored_size != manifest.database_size {
        return Err(KbError::CorruptResource(
            "copied database does not match backup manifest".into(),
        ));
    }

    for object in &manifest.objects {
        let source = backup_dir.join(object_relative_path(&object.hash));
        let target = staging.join(object_relative_path(&object.hash));
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(io)?;
        }
        copy_and_verify(&source, &target, &object.hash, object.size)?;
    }

    // A faithful copy of the authority database is kept, but derived indexes
    // were excluded from the backup and generation pointers must be retired.
    let connection = Connection::open(&restored_database).map_err(storage)?;
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON;
             UPDATE index_generations
             SET status = 'retired', retired_at = COALESCE(retired_at, unixepoch())
             WHERE status IN ('active', 'verified', 'building');
             DELETE FROM generation_leases;
             INSERT INTO meta(key, value) VALUES('generation_epoch', '1')
             ON CONFLICT(key) DO UPDATE SET
                 value = CAST(meta.value AS INTEGER) + 1;",
        )
        .map_err(storage)?;
    drop(connection);

    Ok(RestoreOutcome {
        root: destination.to_path_buf(),
        schema_version: manifest.schema_version,
        library_revision: manifest.library_revision,
        objects_restored: manifest.objects.len(),
        needs_index_rebuild: true,
    })
}

fn ensure_quiescent(workspace: &Workspace) -> Result<()> {
    let active_tasks: i64 = workspace
        .connection
        .query_row(
            "SELECT COUNT(*) FROM tasks WHERE status IN ('queued', 'running')",
            [],
            |row| row.get(0),
        )
        .map_err(storage)?;
    let building: i64 = workspace
        .connection
        .query_row(
            "SELECT COUNT(*) FROM index_generations WHERE status = 'building'",
            [],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if active_tasks > 0 || building > 0 {
        return Err(KbError::WorkspaceBusy(
            "backup requires no queued/running tasks or building generation".into(),
        ));
    }
    Ok(())
}

fn read_manifest(backup_dir: &Path) -> Result<BackupManifest> {
    let path = backup_dir.join(MANIFEST_NAME);
    ensure_regular_file(&path)?;
    let metadata = fs::metadata(&path).map_err(io)?;
    if metadata.len() > MAX_MANIFEST_BYTES {
        return Err(KbError::CorruptResource(
            "backup manifest exceeds safety limit".into(),
        ));
    }
    let bytes = fs::read(&path).map_err(io)?;
    serde_json::from_slice(&bytes)
        .map_err(|error| KbError::CorruptResource(format!("invalid backup manifest: {error}")))
}

fn validate_manifest(manifest: &BackupManifest) -> Result<()> {
    if manifest.format_version != BACKUP_FORMAT_VERSION {
        return Err(KbError::CorruptResource(format!(
            "unsupported backup format: {}",
            manifest.format_version
        )));
    }
    if i64::from(manifest.schema_version) != SCHEMA_VERSION {
        return Err(KbError::CorruptResource(format!(
            "incompatible backup schema {}, expected {}",
            manifest.schema_version, SCHEMA_VERSION
        )));
    }
    validate_hash(&manifest.database_sha256)?;
    let mut previous: Option<&str> = None;
    for object in &manifest.objects {
        validate_hash(&object.hash)?;
        if previous.is_some_and(|value| value >= object.hash.as_str()) {
            return Err(KbError::CorruptResource(
                "backup object list is duplicated or unsorted".into(),
            ));
        }
        previous = Some(&object.hash);
    }
    Ok(())
}

fn validate_backup_database(path: &Path, manifest: &BackupManifest) -> Result<()> {
    let (hash, size) = hash_and_size(path)?;
    if hash != manifest.database_sha256 || size != manifest.database_size {
        return Err(KbError::CorruptResource(
            "backup database checksum or size mismatch".into(),
        ));
    }
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(storage)?;
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(storage)?;
    if integrity != "ok" {
        return Err(KbError::CorruptResource(format!(
            "SQLite integrity check failed: {integrity}"
        )));
    }
    let mut foreign_keys = connection
        .prepare("PRAGMA foreign_key_check")
        .map_err(storage)?;
    let violations = foreign_keys
        .query_map([], |_| Ok(()))
        .map_err(storage)?
        .count();
    if violations > 0 {
        return Err(KbError::CorruptResource(format!(
            "SQLite foreign key check found {violations} violations"
        )));
    }
    let schema_version: Option<String> = connection
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    if schema_version.as_deref() != Some(manifest.schema_version.to_string().as_str()) {
        return Err(KbError::CorruptResource(
            "manifest schema version does not match SQLite metadata".into(),
        ));
    }
    let revision: Option<String> = connection
        .query_row(
            "SELECT value FROM meta WHERE key = 'library_revision'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    let revision = revision
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    if revision != manifest.library_revision {
        return Err(KbError::CorruptResource(
            "manifest library revision does not match SQLite metadata".into(),
        ));
    }
    Ok(())
}

fn ensure_regular_file(path: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            KbError::MissingResource(path.display().to_string())
        } else {
            io(error)
        }
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(KbError::CorruptResource(format!(
            "backup entry is not a regular file: {}",
            path.display()
        )));
    }
    Ok(())
}

fn copy_and_verify(
    source: &Path,
    target: &Path,
    expected_hash: &str,
    expected_size: u64,
) -> Result<()> {
    ensure_regular_file(source)?;
    let mut input = File::open(source).map_err(io)?;
    let mut output = File::create(target).map_err(io)?;
    let mut hasher = Sha256::new();
    let mut size = 0_u64;
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = input.read(&mut buffer).map_err(io)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        output.write_all(&buffer[..read]).map_err(io)?;
        size = size
            .checked_add(
                u64::try_from(read).map_err(|_| KbError::Storage("read size overflow".into()))?,
            )
            .ok_or_else(|| KbError::Storage("file size overflow".into()))?;
    }
    output.sync_all().map_err(io)?;
    let actual_hash = hex::encode(hasher.finalize());
    if actual_hash != expected_hash || size != expected_size {
        return Err(KbError::CorruptResource(format!(
            "file {} failed hash/size verification",
            source.display()
        )));
    }
    Ok(())
}

fn hash_and_size(path: &Path) -> Result<(String, u64)> {
    let mut file = File::open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            KbError::MissingResource(path.display().to_string())
        } else {
            io(error)
        }
    })?;
    let mut hasher = Sha256::new();
    let mut size = 0_u64;
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(io)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        size = size
            .checked_add(
                u64::try_from(read).map_err(|_| KbError::Storage("read size overflow".into()))?,
            )
            .ok_or_else(|| KbError::Storage("file size overflow".into()))?;
    }
    Ok((hex::encode(hasher.finalize()), size))
}

fn object_relative_path(hash: &str) -> PathBuf {
    PathBuf::from("objects")
        .join("sha256")
        .join(&hash[..2])
        .join(&hash[2..])
}

fn validate_hash(hash: &str) -> Result<()> {
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|value| value.is_ascii_hexdigit() && !value.is_ascii_uppercase())
    {
        return Err(KbError::CorruptResource(format!(
            "invalid object hash in backup: {hash}"
        )));
    }
    Ok(())
}

/// Compare the real existing destination ancestor, not the spelling of a
/// path; Windows canonical paths include the verbatim prefix, and aliases
/// such as symlinks or ".." must not bypass the source-directory boundary.
/// Missing destination parents remain supported, without creating them first.
fn destination_parent_within(source: &Path, destination: &Path) -> Result<bool> {
    let source = fs::canonicalize(source).map_err(io)?;
    let parent = destination.parent().unwrap_or_else(|| Path::new("."));
    for ancestor in parent.ancestors() {
        let ancestor = if ancestor.as_os_str().is_empty() {
            Path::new(".")
        } else {
            ancestor
        };
        match fs::canonicalize(ancestor) {
            Ok(path) => return Ok(path.starts_with(&source)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(io(error)),
        }
    }
    Err(KbError::InvalidInput(
        "destination parent cannot be resolved".into(),
    ))
}

fn staging_path(destination: &Path, tag: &str) -> Result<PathBuf> {
    let name = destination
        .file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| KbError::InvalidInput("destination must have a final name".into()))?;
    let parent = destination.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(io)?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let staging = parent.join(format!(
        ".{name}.{tag}.{}.{}.partial",
        std::process::id(),
        nonce
    ));
    if staging.exists() {
        return Err(KbError::InvalidInput(
            "temporary staging path already exists".into(),
        ));
    }
    Ok(staging)
}

fn sync_file(path: &Path) -> Result<()> {
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .and_then(|file| file.sync_all())
        .map_err(io)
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
    use crate::model::{AuthorityStatus, NewDocument, SourceKind};
    use crate::retrieval::LocalHashEmbedding;
    use tempfile::tempdir;

    fn document() -> NewDocument {
        NewDocument {
            source_kind: SourceKind::Regulation,
            title: "Backup Law".into(),
            text: "第一条 备份\n原文必须可以恢复。".into(),
            source_id: "manual".into(),
            external_version_id: Some("backup-v1".into()),
            source_url: None,
            format: "text/plain".into(),
            parser_version: "plain-v1".into(),
            authority_status: AuthorityStatus::Effective,
            effective_from: Some(
                time::Date::from_calendar_date(2020, time::Month::January, 1).unwrap(),
            ),
            effective_to: None,
            jurisdiction: None,
            tags: Vec::new(),
        }
    }

    #[tokio::test]
    async fn backup_restores_authority_without_index_and_can_rebuild() {
        let original = tempdir().unwrap();
        let output = tempdir().unwrap();
        let backup_dir = output.path().join("snapshot");
        let restore_dir = output.path().join("restored");
        let mut workspace = Workspace::open(original.path()).unwrap();
        let imported = workspace.import_document(&document()).unwrap();
        let model = LocalHashEmbedding::default();
        workspace.rebuild_hybrid_index(&model).await.unwrap();
        let revision = workspace.library_revision().unwrap();

        let created = create(&workspace, &backup_dir).unwrap();
        assert_eq!(created.manifest.library_revision, revision);
        assert_eq!(created.manifest.objects.len(), 1);
        assert!(backup_dir.join("library.sqlite3").is_file());
        assert!(!backup_dir.join("index").exists());
        assert!(!backup_dir.join("models").exists());

        let restored = restore(&backup_dir, &restore_dir).unwrap();
        assert_eq!(
            restored.schema_version,
            u32::try_from(crate::store::SCHEMA_VERSION).unwrap()
        );
        assert_eq!(restored.library_revision, revision);
        assert!(restored.needs_index_rebuild);
        drop(workspace);

        let mut reopened = Workspace::open(&restore_dir).unwrap();
        assert!(reopened.active_generation().unwrap().is_none());
        assert_eq!(reopened.library_revision().unwrap(), revision);
        let blocks = reopened.blocks_for_version(imported.version_id).unwrap();
        assert_eq!(blocks.len(), 1);
        assert_eq!(
            reopened.read_object(&imported.object_hash).unwrap(),
            document().text.as_bytes()
        );
        reopened.rebuild_hybrid_index(&model).await.unwrap();
        assert!(reopened.active_generation().unwrap().is_some());
    }

    #[test]
    fn canonical_source_boundaries_reject_aliases_and_missing_children() {
        let root = tempdir().unwrap();
        let original = root.path().join("workspace");
        let outside = root.path().join("outside");
        fs::create_dir(&outside).unwrap();
        let mut workspace = Workspace::open(&original).unwrap();
        workspace.import_document(&document()).unwrap();
        let alias = outside.join("..").join("workspace");
        for destination in [
            original.join("blocked"),
            alias.join("blocked"),
            alias.join("missing").join("nested"),
        ] {
            let error = create(&workspace, &destination).unwrap_err();
            assert!(matches!(error, KbError::InvalidInput(_)));
            assert!(!destination.exists());
        }
        assert!(!original.join("missing").exists());
        // Existing parents outside the protected source may contain other files;
        // missing parents are created only when the canonical boundary is safe.
        let backup_dir = outside.join("new-parent").join("snapshot");
        create(&workspace, &backup_dir).unwrap();
        let backup_alias = outside
            .join("..")
            .join("outside")
            .join("new-parent")
            .join("snapshot");
        for destination in [
            backup_dir.join("blocked"),
            backup_alias.join("blocked"),
            backup_alias.join("missing").join("nested"),
        ] {
            let error = restore(&backup_dir, &destination).unwrap_err();
            assert!(matches!(error, KbError::InvalidInput(_)));
            assert!(!destination.exists());
        }
        assert!(!backup_dir.join("missing").exists());
        let nonempty = outside.join("nonempty");
        fs::create_dir(&nonempty).unwrap();
        fs::write(nonempty.join("sentinel.txt"), b"synthetic").unwrap();
        assert!(matches!(
            restore(&backup_dir, &nonempty),
            Err(KbError::InvalidInput(_))
        ));
        assert_eq!(
            fs::read(nonempty.join("sentinel.txt")).unwrap(),
            b"synthetic"
        );
        let restored = outside.join("restore-parent").join("restored");
        restore(&backup_dir, &restored).unwrap();
        assert!(restored.join(DATABASE_NAME).is_file());
    }

    #[test]
    fn tampered_object_and_existing_destination_leave_no_partial_restore() {
        let original = tempdir().unwrap();
        let output = tempdir().unwrap();
        let backup_dir = output.path().join("snapshot");
        let restore_dir = output.path().join("restored");
        let mut workspace = Workspace::open(original.path()).unwrap();
        let imported = workspace.import_document(&document()).unwrap();
        create(&workspace, &backup_dir).unwrap();
        let object_path = backup_dir.join(object_relative_path(&imported.object_hash));
        fs::write(&object_path, b"tampered").unwrap();

        let error = restore(&backup_dir, &restore_dir).unwrap_err();
        assert!(matches!(error, KbError::CorruptResource(_)));
        assert!(!restore_dir.exists());
        assert!(
            !staging_path(&restore_dir, "restore")
                .unwrap()
                .parent()
                .unwrap()
                .read_dir()
                .unwrap()
                .any(|entry| entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains("partial"))
        );

        fs::create_dir(&restore_dir).unwrap();
        assert!(matches!(
            restore(&backup_dir, &restore_dir),
            Err(KbError::InvalidInput(_))
        ));
    }

    #[test]
    fn running_task_or_building_generation_refuses_backup_and_incompatible_schema_fails() {
        let original = tempdir().unwrap();
        let output = tempdir().unwrap();
        let workspace = Workspace::open(original.path()).unwrap();
        let now = OffsetDateTime::now_utc().unix_timestamp();
        workspace
            .connection
            .execute(
                "INSERT INTO tasks(id, kind, status, idempotency_key, created_at, updated_at)
                 VALUES('t1', 'import', 'running', 'k1', ?1, ?1)",
                [now],
            )
            .unwrap();
        let destination = output.path().join("blocked");
        assert!(matches!(
            create(&workspace, &destination),
            Err(KbError::WorkspaceBusy(_))
        ));
        assert!(!destination.exists());

        workspace
            .connection
            .execute("UPDATE tasks SET status='succeeded' WHERE id='t1'", [])
            .unwrap();
        let backup_dir = output.path().join("snapshot");
        create(&workspace, &backup_dir).unwrap();
        let manifest_path = backup_dir.join(MANIFEST_NAME);
        let mut manifest: BackupManifest =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        manifest.schema_version += 1;
        fs::write(
            &manifest_path,
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        let restore_dir = output.path().join("restored");
        assert!(matches!(
            restore(&backup_dir, &restore_dir),
            Err(KbError::CorruptResource(_))
        ));
        assert!(!restore_dir.exists());
    }
}
