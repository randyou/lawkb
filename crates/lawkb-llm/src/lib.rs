//! Pluggable generation backends.
//!
//! This crate owns normalized generation types and provider adapters. It never
//! reads a knowledge workspace or logs prompts, evidence, credentials, or model
//! output. HTTP callers must obtain explicit user consent outside this crate.

mod profile;
mod sse;
mod stream;

pub use profile::{ChatBackend, ModelProfile, OutboundDataClass, ProfileError};
pub use sse::{SseDecoder, SseError, SseEvent};
pub use stream::{
    ChatCompletionClient, ChatMessage, ChatRequest, ChatRole, LlmError, StreamEvent, Usage,
};
