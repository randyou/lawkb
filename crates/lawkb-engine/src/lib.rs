//! Deterministic, local-first knowledge engine.

pub mod model;
mod object_store;
pub mod store;
pub mod workspace;

pub use model::*;
pub use workspace::Workspace;
