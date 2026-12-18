pub mod backup;

use std::path::Path;

use rusqlite::Connection;

use crate::model::{KbError, Result};

pub const SCHEMA_VERSION: i64 = 3;
const SCHEMA: &str = include_str!("schema.sql");

pub(crate) fn open_database(path: &Path) -> Result<Connection> {
    let connection = Connection::open(path).map_err(storage)?;
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;",
        )
        .map_err(storage)?;
    migrate(&connection)?;
    Ok(connection)
}

pub(crate) fn migrate(connection: &Connection) -> Result<()> {
    connection.execute_batch(SCHEMA).map_err(storage)?;
    ensure_column(connection, "legal_versions", "effective_from", "TEXT")?;
    ensure_column(connection, "legal_versions", "effective_to", "TEXT")?;
    ensure_column(
        connection,
        "index_generations",
        "expected_items",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    ensure_column(connection, "index_generations", "last_error", "TEXT")?;
    ensure_column(
        connection,
        "index_generations",
        "updated_at",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    connection
        .execute(
            "INSERT INTO meta(key, value) VALUES('schema_version', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [SCHEMA_VERSION.to_string()],
        )
        .map_err(storage)?;
    Ok(())
}

fn ensure_column(
    connection: &Connection,
    table: &str,
    column: &str,
    declaration: &str,
) -> Result<()> {
    let mut statement = connection
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(storage)?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(storage)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(storage)?;
    if !columns.iter().any(|existing| existing == column) {
        connection
            .execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN {column} {declaration}"
            ))
            .map_err(storage)?;
    }
    Ok(())
}

#[allow(clippy::needless_pass_by_value)]
pub(crate) fn storage(error: rusqlite::Error) -> KbError {
    KbError::Storage(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_one_database_gains_temporal_columns() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE legal_versions(
                    id TEXT PRIMARY KEY NOT NULL,
                    work_id TEXT NOT NULL,
                    source_id TEXT NOT NULL,
                    external_version_id TEXT,
                    identity_key TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL,
                    authority_status TEXT NOT NULL,
                    created_at INTEGER NOT NULL,
                    deleted_at INTEGER
                );",
            )
            .unwrap();
        migrate(&connection).unwrap();
        let mut statement = connection
            .prepare("PRAGMA table_info(legal_versions)")
            .unwrap();
        let columns = statement
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        assert!(columns.iter().any(|column| column == "effective_from"));
        assert!(columns.iter().any(|column| column == "effective_to"));
        let version: String = connection
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, "3");
    }
}
