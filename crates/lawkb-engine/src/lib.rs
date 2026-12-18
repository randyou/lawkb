//! Deterministic, local-first knowledge engine.

mod exact;
mod generations;
pub mod model;
pub mod notes;
mod object_store;
pub mod retrieval;
pub mod store;
pub mod workspace;

pub use model::*;
pub use store::backup::{BackupManifest, BackupObject, BackupOutcome, RestoreOutcome};
pub use workspace::Workspace;
