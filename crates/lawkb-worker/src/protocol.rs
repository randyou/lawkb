use serde::{Deserialize, Serialize};

use crate::parser::ParsedDocument;

pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientFrame {
    Ping {
        protocol_version: u32,
    },
    ParseText {
        protocol_version: u32,
        job_id: String,
        text: String,
        #[serde(default)]
        parser_version: Option<String>,
    },
    ParseFile {
        protocol_version: u32,
        job_id: String,
        path: String,
    },
    Generate {
        protocol_version: u32,
        job_id: String,
        model_path: String,
        prompt: String,
        max_tokens: u32,
    },
    EmbedTexts {
        protocol_version: u32,
        job_id: String,
        model_root: String,
        texts: Vec<String>,
        #[serde(default)]
        batch_size: Option<usize>,
    },
    Cancel {
        protocol_version: u32,
        job_id: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidJson,
    InvalidFrame,
    InvalidRequest,
    UnsupportedVersion,
    JobBusy,
    JobNotActive,
    EmptyInput,
    FeatureUnavailable,
    InvalidModel,
    InferenceFailed,
    Io,
    Internal,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerFrame {
    Pong {
        protocol_version: u32,
    },
    Progress {
        protocol_version: u32,
        job_id: String,
        completed: u64,
        total: u64,
    },
    Success {
        protocol_version: u32,
        job_id: String,
        result: ParsedDocument,
    },
    FileSuccess {
        protocol_version: u32,
        job_id: String,
        result: ParsedDocument,
        source_sha256: String,
    },
    GenerationStarted {
        protocol_version: u32,
        job_id: String,
        model_id: String,
    },
    GenerationDelta {
        protocol_version: u32,
        job_id: String,
        text: String,
    },
    GenerationCompleted {
        protocol_version: u32,
        job_id: String,
        generated_tokens: u32,
        finish_reason: String,
    },
    EmbeddingStarted {
        protocol_version: u32,
        job_id: String,
        model_id: String,
        dimension: usize,
    },
    EmbeddingCompleted {
        protocol_version: u32,
        job_id: String,
        model_id: String,
        embedding_fingerprint: String,
        pack_fingerprint: String,
        dimension: usize,
        vectors: Vec<Vec<f32>>,
    },
    Cancelled {
        protocol_version: u32,
        job_id: String,
    },
    Error {
        protocol_version: u32,
        job_id: Option<String>,
        code: ErrorCode,
        message: String,
    },
}

pub fn parse_client_frame(line: &str) -> Result<ClientFrame, (Option<String>, ErrorCode, String)> {
    let value: serde_json::Value = serde_json::from_str(line)
        .map_err(|error| (None, ErrorCode::InvalidJson, error.to_string()))?;
    let job_id = value
        .get("job_id")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    serde_json::from_value(value)
        .map_err(|error| (job_id, ErrorCode::InvalidFrame, error.to_string()))
}
