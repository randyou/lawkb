//! Deterministic, local-first knowledge engine.

pub mod model;
pub mod notes;
mod object_store;
pub mod retrieval;
pub mod store;
pub mod workspace;

pub use model::*;
pub use workspace::Workspace;
