//! Deterministic, local-first knowledge engine.

mod exact;
#[cfg(test)]
mod fault_acceptance;
mod generations;
pub mod model;
pub mod notes;
mod object_store;
pub mod retrieval;
pub mod store;
pub mod tasks;
pub mod workspace;

pub use model::*;
pub use store::backup::{BackupManifest, BackupObject, BackupOutcome, RestoreOutcome};
pub use tasks::{TaskKind, TaskRecord, TaskRecoveryReport};
pub use workspace::Workspace;
