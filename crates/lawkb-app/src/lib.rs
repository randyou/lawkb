//! Public application facade consumed by the desktop and CLI.

pub use lawkb_engine::{KbError, Result, SearchOutcome, SearchRequest};
pub use lawkb_llm::{StreamEvent, Usage};

/// Stable facade boundary.
///
/// Concrete workspace and generation use cases are attached by their feature branches.
#[derive(Debug, Default)]
pub struct KbApp;
