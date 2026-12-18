//! Local, offline worker protocol for document parsing and future native inference jobs.

pub mod client;
pub mod document;
pub mod embedded;
pub mod embedding;
pub mod parser;
pub mod protocol;

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

pub use client::{WorkerClient, WorkerClientError};
pub use document::{
    DOCUMENT_PARSER_VERSION, MAX_EXTRACTED_CHARACTERS, MAX_INPUT_BYTES, ParsedFile, parse_file,
};
pub use embedded::{
    EmbeddedError, GenerationRequest, GenerationResult, ModelManifest, generate, load_manifest,
    manifest_path_for, validate_model_package,
};
pub use embedding::{
    EmbeddingError, EmbeddingExecutor, EmbeddingModelFile, EmbeddingModelManifest,
    EmbeddingRequest, EmbeddingResult, VerifiedEmbeddingPack,
};
pub use parser::{ParsedBlock, ParsedDocument, detect_heading, parse_text};
pub use protocol::{ClientFrame, ErrorCode, PROTOCOL_VERSION, ServerFrame, parse_client_frame};

/// Runs the JSON Lines worker on any buffered input/output pair.
///
/// Parsing runs on a worker thread so a `cancel` frame can be read while a
/// document is being processed. At most one job is active in this first
/// protocol version; additional jobs receive a structured `job_busy` error.
///
/// # Panics
///
/// Panics if an internal job-state mutex was poisoned by a panicking worker.
pub fn run<R, W>(reader: R, writer: &mut W) -> io::Result<()>
where
    R: Read + Send,
    W: Write + Send,
{
    let reader = BufReader::new(reader);
    thread::scope(|scope| {
        let (sender, receiver) = mpsc::channel::<ServerFrame>();
        let embedding_executor = Arc::new(embedding::EmbeddingExecutor::new());
        let writer_handle = scope.spawn(move || -> io::Result<()> {
            for frame in receiver {
                serde_json::to_writer(&mut *writer, &frame)
                    .map_err(|error| io::Error::other(error.to_string()))?;
                writer.write_all(b"\n")?;
                writer.flush()?;
            }
            Ok(())
        });

        let active: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        for line in reader.lines() {
            let line = match line {
                Ok(line) => line,
                Err(error) => {
                    let _ = sender.send(ServerFrame::Error {
                        protocol_version: PROTOCOL_VERSION,
                        job_id: None,
                        code: ErrorCode::Io,
                        message: error.to_string(),
                    });
                    break;
                }
            };
            if line.trim().is_empty() {
                continue;
            }
            let frame = match parse_client_frame(&line) {
                Ok(frame) => frame,
                Err((job_id, code, message)) => {
                    let _ = sender.send(ServerFrame::Error {
                        protocol_version: PROTOCOL_VERSION,
                        job_id,
                        code,
                        message,
                    });
                    continue;
                }
            };
            match frame {
                ClientFrame::Ping { protocol_version } => {
                    if protocol_version == PROTOCOL_VERSION {
                        let _ = sender.send(ServerFrame::Pong {
                            protocol_version: PROTOCOL_VERSION,
                        });
                    } else {
                        send_version_error(&sender, None, protocol_version);
                    }
                }
                ClientFrame::Cancel {
                    protocol_version,
                    job_id,
                } => {
                    if protocol_version != PROTOCOL_VERSION {
                        send_version_error(&sender, Some(job_id), protocol_version);
                        continue;
                    }
                    let cancelled = active
                        .lock()
                        .expect("active job mutex poisoned")
                        .remove(&job_id);
                    if let Some(flag) = cancelled {
                        flag.store(true, Ordering::Release);
                        let _ = sender.send(ServerFrame::Cancelled {
                            protocol_version: PROTOCOL_VERSION,
                            job_id,
                        });
                    } else {
                        let _ = sender.send(ServerFrame::Error {
                            protocol_version: PROTOCOL_VERSION,
                            job_id: Some(job_id),
                            code: ErrorCode::JobNotActive,
                            message: "job is not active".into(),
                        });
                    }
                }
                ClientFrame::ParseText {
                    protocol_version,
                    job_id,
                    text,
                    parser_version,
                } => {
                    if protocol_version != PROTOCOL_VERSION {
                        send_version_error(&sender, Some(job_id), protocol_version);
                        continue;
                    }
                    let mut jobs = active.lock().expect("active job mutex poisoned");
                    if !jobs.is_empty() {
                        let _ = sender.send(ServerFrame::Error {
                            protocol_version: PROTOCOL_VERSION,
                            job_id: Some(job_id),
                            code: ErrorCode::JobBusy,
                            message: "worker already has an active job".into(),
                        });
                        continue;
                    }
                    if job_id.trim().is_empty() {
                        let _ = sender.send(ServerFrame::Error {
                            protocol_version: PROTOCOL_VERSION,
                            job_id: Some(job_id),
                            code: ErrorCode::InvalidRequest,
                            message: "job_id must not be empty".into(),
                        });
                        continue;
                    }
                    let cancel = Arc::new(AtomicBool::new(false));
                    jobs.insert(job_id.clone(), Arc::clone(&cancel));
                    drop(jobs);

                    let sender_for_job = sender.clone();
                    let active_for_job = Arc::clone(&active);
                    let job_id_for_thread = job_id.clone();
                    scope.spawn(move || {
                        let _ = sender_for_job.send(ServerFrame::Progress {
                            protocol_version: PROTOCOL_VERSION,
                            job_id: job_id_for_thread.clone(),
                            completed: 0,
                            total: 1,
                        });
                        let result = parse_text(&text, parser_version.as_deref(), || {
                            cancel.load(Ordering::Acquire)
                        });
                        let still_active = active_for_job
                            .lock()
                            .expect("active job mutex poisoned")
                            .remove(&job_id_for_thread)
                            .is_some();
                        if !still_active || cancel.load(Ordering::Acquire) {
                            return;
                        }
                        match result {
                            Ok(document) => {
                                let _ = sender_for_job.send(ServerFrame::Progress {
                                    protocol_version: PROTOCOL_VERSION,
                                    job_id: job_id_for_thread.clone(),
                                    completed: 1,
                                    total: 1,
                                });
                                let _ = sender_for_job.send(ServerFrame::Success {
                                    protocol_version: PROTOCOL_VERSION,
                                    job_id: job_id_for_thread,
                                    result: document,
                                });
                            }
                            Err(error) => {
                                let _ = sender_for_job.send(ServerFrame::Error {
                                    protocol_version: PROTOCOL_VERSION,
                                    job_id: Some(job_id_for_thread),
                                    code: error.code,
                                    message: error.message,
                                });
                            }
                        }
                    });
                }
                ClientFrame::ParseFile {
                    protocol_version,
                    job_id,
                    path,
                } => {
                    if protocol_version != PROTOCOL_VERSION {
                        send_version_error(&sender, Some(job_id), protocol_version);
                        continue;
                    }
                    let mut jobs = active.lock().expect("active job mutex poisoned");
                    if !jobs.is_empty() {
                        let _ = sender.send(ServerFrame::Error {
                            protocol_version: PROTOCOL_VERSION,
                            job_id: Some(job_id),
                            code: ErrorCode::JobBusy,
                            message: "worker already has an active job".into(),
                        });
                        continue;
                    }
                    if job_id.trim().is_empty() {
                        let _ = sender.send(ServerFrame::Error {
                            protocol_version: PROTOCOL_VERSION,
                            job_id: Some(job_id),
                            code: ErrorCode::InvalidRequest,
                            message: "job_id must not be empty".into(),
                        });
                        continue;
                    }
                    let cancel = Arc::new(AtomicBool::new(false));
                    jobs.insert(job_id.clone(), Arc::clone(&cancel));
                    drop(jobs);

                    let sender_for_job = sender.clone();
                    let active_for_job = Arc::clone(&active);
                    let job_id_for_thread = job_id.clone();
                    scope.spawn(move || {
                        let _ = sender_for_job.send(ServerFrame::Progress {
                            protocol_version: PROTOCOL_VERSION,
                            job_id: job_id_for_thread.clone(),
                            completed: 0,
                            total: 1,
                        });
                        let result = parse_file(std::path::Path::new(&path), || {
                            cancel.load(Ordering::Acquire)
                        });
                        let still_active = active_for_job
                            .lock()
                            .expect("active job mutex poisoned")
                            .remove(&job_id_for_thread)
                            .is_some();
                        if !still_active || cancel.load(Ordering::Acquire) {
                            return;
                        }
                        match result {
                            Ok(parsed) => {
                                let _ = sender_for_job.send(ServerFrame::Progress {
                                    protocol_version: PROTOCOL_VERSION,
                                    job_id: job_id_for_thread.clone(),
                                    completed: 1,
                                    total: 1,
                                });
                                let _ = sender_for_job.send(ServerFrame::FileSuccess {
                                    protocol_version: PROTOCOL_VERSION,
                                    job_id: job_id_for_thread,
                                    result: parsed.document,
                                    source_sha256: parsed.source_sha256,
                                });
                            }
                            Err(error) => {
                                let _ = sender_for_job.send(ServerFrame::Error {
                                    protocol_version: PROTOCOL_VERSION,
                                    job_id: Some(job_id_for_thread),
                                    code: error.code,
                                    message: error.message,
                                });
                            }
                        }
                    });
                }
                ClientFrame::Generate {
                    protocol_version,
                    job_id,
                    model_path,
                    prompt,
                    max_tokens,
                } => {
                    if protocol_version != PROTOCOL_VERSION {
                        send_version_error(&sender, Some(job_id), protocol_version);
                        continue;
                    }
                    let mut jobs = active.lock().expect("active job mutex poisoned");
                    if !jobs.is_empty() {
                        let _ = sender.send(ServerFrame::Error {
                            protocol_version: PROTOCOL_VERSION,
                            job_id: Some(job_id),
                            code: ErrorCode::JobBusy,
                            message: "worker already has an active job".into(),
                        });
                        continue;
                    }
                    if job_id.trim().is_empty() {
                        let _ = sender.send(ServerFrame::Error {
                            protocol_version: PROTOCOL_VERSION,
                            job_id: Some(job_id),
                            code: ErrorCode::InvalidRequest,
                            message: "job_id must not be empty".into(),
                        });
                        continue;
                    }
                    let cancel = Arc::new(AtomicBool::new(false));
                    jobs.insert(job_id.clone(), Arc::clone(&cancel));
                    drop(jobs);

                    let sender_for_job = sender.clone();
                    let active_for_job = Arc::clone(&active);
                    let job_id_for_thread = job_id.clone();
                    scope.spawn(move || {
                        let request = GenerationRequest {
                            model_path: model_path.into(),
                            prompt,
                            max_tokens,
                        };
                        let _ = sender_for_job.send(ServerFrame::GenerationStarted {
                            protocol_version: PROTOCOL_VERSION,
                            job_id: job_id_for_thread.clone(),
                            model_id: "embedded-llama".into(),
                        });
                        let result = embedded::generate(
                            &request,
                            || cancel.load(Ordering::Acquire),
                            |delta| {
                                let _ = sender_for_job.send(ServerFrame::GenerationDelta {
                                    protocol_version: PROTOCOL_VERSION,
                                    job_id: job_id_for_thread.clone(),
                                    text: delta.to_owned(),
                                });
                            },
                        );
                        let still_active = active_for_job
                            .lock()
                            .expect("active job mutex poisoned")
                            .remove(&job_id_for_thread)
                            .is_some();
                        if !still_active || cancel.load(Ordering::Acquire) {
                            return;
                        }
                        match result {
                            Ok(result) => {
                                let _ = sender_for_job.send(ServerFrame::GenerationCompleted {
                                    protocol_version: PROTOCOL_VERSION,
                                    job_id: job_id_for_thread,
                                    generated_tokens: result.generated_tokens,
                                    finish_reason: result.finish_reason,
                                });
                            }
                            Err(error) => {
                                let _ = sender_for_job.send(ServerFrame::Error {
                                    protocol_version: PROTOCOL_VERSION,
                                    job_id: Some(job_id_for_thread),
                                    code: embedded_error_code(&error),
                                    message: error.to_string(),
                                });
                            }
                        }
                    });
                }
                ClientFrame::EmbedTexts {
                    protocol_version,
                    job_id,
                    model_root,
                    texts,
                    batch_size,
                } => {
                    if protocol_version != PROTOCOL_VERSION {
                        send_version_error(&sender, Some(job_id), protocol_version);
                        continue;
                    }
                    let mut jobs = active.lock().expect("active job mutex poisoned");
                    if !jobs.is_empty() {
                        let _ = sender.send(ServerFrame::Error {
                            protocol_version: PROTOCOL_VERSION,
                            job_id: Some(job_id),
                            code: ErrorCode::JobBusy,
                            message: "worker already has an active job".into(),
                        });
                        continue;
                    }
                    if job_id.trim().is_empty() {
                        let _ = sender.send(ServerFrame::Error {
                            protocol_version: PROTOCOL_VERSION,
                            job_id: Some(job_id),
                            code: ErrorCode::InvalidRequest,
                            message: "job_id must not be empty".into(),
                        });
                        continue;
                    }
                    let cancel = Arc::new(AtomicBool::new(false));
                    jobs.insert(job_id.clone(), Arc::clone(&cancel));
                    drop(jobs);

                    let sender_for_job = sender.clone();
                    let active_for_job = Arc::clone(&active);
                    let executor = Arc::clone(&embedding_executor);
                    let job_id_for_thread = job_id.clone();
                    scope.spawn(move || {
                        let request = EmbeddingRequest {
                            model_root: model_root.into(),
                            texts,
                            batch_size,
                        };
                        let result = executor.embed(
                            &request,
                            || cancel.load(Ordering::Acquire),
                            |completed, total| {
                                let _ = sender_for_job.send(ServerFrame::Progress {
                                    protocol_version: PROTOCOL_VERSION,
                                    job_id: job_id_for_thread.clone(),
                                    completed,
                                    total,
                                });
                            },
                            |model_id, dimension| {
                                let _ = sender_for_job.send(ServerFrame::EmbeddingStarted {
                                    protocol_version: PROTOCOL_VERSION,
                                    job_id: job_id_for_thread.clone(),
                                    model_id: model_id.to_owned(),
                                    dimension,
                                });
                            },
                        );
                        let still_active = active_for_job
                            .lock()
                            .expect("active job mutex poisoned")
                            .remove(&job_id_for_thread)
                            .is_some();
                        if !still_active || cancel.load(Ordering::Acquire) {
                            return;
                        }
                        match result {
                            Ok(result) => {
                                let _ = sender_for_job.send(ServerFrame::EmbeddingCompleted {
                                    protocol_version: PROTOCOL_VERSION,
                                    job_id: job_id_for_thread,
                                    model_id: result.model_id,
                                    embedding_fingerprint: result.embedding_fingerprint,
                                    pack_fingerprint: result.pack_fingerprint,
                                    dimension: result.dimension,
                                    vectors: result.vectors,
                                });
                            }
                            Err(error) => {
                                let _ = sender_for_job.send(ServerFrame::Error {
                                    protocol_version: PROTOCOL_VERSION,
                                    job_id: Some(job_id_for_thread),
                                    code: embedding_error_code(&error),
                                    message: error.to_string(),
                                });
                            }
                        }
                    });
                }
            }
        }
        drop(sender);
        match writer_handle.join() {
            Ok(result) => result,
            Err(_) => Err(io::Error::other("worker writer thread panicked")),
        }
    })
}

fn embedded_error_code(error: &EmbeddedError) -> ErrorCode {
    match error {
        EmbeddedError::FeatureUnavailable => ErrorCode::FeatureUnavailable,
        EmbeddedError::InvalidRequest(_) => ErrorCode::InvalidRequest,
        EmbeddedError::ManifestMissing(_)
        | EmbeddedError::InvalidManifest(_)
        | EmbeddedError::ModelMissing(_)
        | EmbeddedError::Integrity(_) => ErrorCode::InvalidModel,
        EmbeddedError::Cancelled => ErrorCode::JobNotActive,
        EmbeddedError::Backend(_) => ErrorCode::InferenceFailed,
    }
}

fn embedding_error_code(error: &EmbeddingError) -> ErrorCode {
    match error {
        EmbeddingError::FeatureUnavailable => ErrorCode::FeatureUnavailable,
        EmbeddingError::InvalidRequest(_) => ErrorCode::InvalidRequest,
        EmbeddingError::ManifestMissing(_)
        | EmbeddingError::InvalidManifest(_)
        | EmbeddingError::Missing(_)
        | EmbeddingError::Integrity(_) => ErrorCode::InvalidModel,
        EmbeddingError::Cancelled => ErrorCode::JobNotActive,
        EmbeddingError::Backend(_) => ErrorCode::InferenceFailed,
    }
}

fn send_version_error(sender: &mpsc::Sender<ServerFrame>, job_id: Option<String>, actual: u32) {
    let _ = sender.send(ServerFrame::Error {
        protocol_version: PROTOCOL_VERSION,
        job_id,
        code: ErrorCode::UnsupportedVersion,
        message: format!("unsupported protocol_version {actual}; expected {PROTOCOL_VERSION}"),
    });
}
