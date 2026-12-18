pub mod backup;

use std::path::Path;

use rusqlite::Connection;

use crate::model::{KbError, Result};

pub const SCHEMA_VERSION: i64 = 1;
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
    connection
        .execute(
            "INSERT INTO meta(key, value) VALUES('schema_version', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [SCHEMA_VERSION.to_string()],
        )
        .map_err(storage)?;
    Ok(())
}

#[allow(clippy::needless_pass_by_value)]
pub(crate) fn storage(error: rusqlite::Error) -> KbError {
    KbError::Storage(error.to_string())
}
