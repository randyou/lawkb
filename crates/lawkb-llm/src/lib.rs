//! Pluggable generation backends.
//!
//! The generation layer is intentionally independent from storage and retrieval.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum StreamEvent {
    Started {
        model: String,
    },
    Delta(String),
    Completed {
        finish_reason: Option<String>,
        usage: Option<Usage>,
    },
    Failed(String),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Usage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}
