use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use thiserror::Error;

use crate::document::ParsedFile;
use crate::embedded::GenerationResult;
use crate::embedding::EmbeddingResult;
use crate::parser::ParsedDocument;
use crate::protocol::{ClientFrame, ErrorCode, PROTOCOL_VERSION, ServerFrame};

#[derive(Debug, Error)]
pub enum WorkerClientError {
    #[error("failed to start lawkb-worker ({program}): {source}")]
    Spawn {
        program: String,
        #[source]
        source: std::io::Error,
    },
    #[error("worker I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("worker returned invalid protocol data: {0}")]
    Protocol(String),
    #[error("worker did not finish within {0:?}")]
    Timeout(Duration),
    #[error("worker task was cancelled")]
    Cancelled,
    #[error("worker rejected the request ({code:?}): {message}")]
    Rejected { code: ErrorCode, message: String },
    #[error("worker exited before returning a result")]
    Disconnected,
}

type StreamEvent = std::result::Result<ServerFrame, String>;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A single-request-at-a-time client for the managed local worker process.
pub struct WorkerClient {
    program: PathBuf,
    child: Arc<Mutex<Child>>,
    stdin: ChildStdin,
    receiver: mpsc::Receiver<StreamEvent>,
    next_job_id: u64,
}

impl WorkerClient {
    /// A split product always uses its own worker. Legacy/development retains the explicit override, adjacency, and PATH order.
    pub fn spawn_default() -> Result<Self, WorkerClientError> {
        Self::spawn(resolve_worker_program())
    }

    pub fn spawn(program: impl Into<PathBuf>) -> Result<Self, WorkerClientError> {
        let current = std::env::current_exe().ok();
        let isolated = current.as_deref().and_then(split_product_directory);
        let program = isolated.map_or_else(
            || program.into(),
            |path| path.join(worker_executable_name()),
        );
        let mut command = Command::new(&program);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(own) = isolated {
            // Both files are mandatory in a split product, including when an
            // existing index/cache would otherwise avoid loading ORT today.
            for artifact in [
                own.join(worker_executable_name()),
                own.join(onnx_runtime_library_name()),
            ] {
                let checked = std::fs::symlink_metadata(&artifact).and_then(|meta| {
                    if meta.file_type().is_file() {
                        Ok(())
                    } else {
                        Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "split product resource is not a regular file",
                        ))
                    }
                });
                checked.map_err(|source| WorkerClientError::Spawn {
                    program: artifact.display().to_string(),
                    source,
                })?;
            }
            // Use only the product's own runtime and standard platform paths,
            // never a stale combined-package PATH or runtime-library override.
            command.env("ORT_DYLIB_PATH", own.join(onnx_runtime_library_name()));
            let mut paths = vec![own.to_owned()];
            if cfg!(windows) {
                if let Some(windows) = std::env::var_os("SystemRoot").map(PathBuf::from) {
                    paths.push(windows.join("System32"));
                    paths.push(windows);
                }
            } else {
                paths.extend([PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
            }
            let path = std::env::join_paths(paths)
                .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
            command.env("PATH", path);
            for variable in [
                "LD_LIBRARY_PATH",
                "LD_PRELOAD",
                "DYLD_LIBRARY_PATH",
                "DYLD_FALLBACK_LIBRARY_PATH",
                "DYLD_INSERT_LIBRARIES",
            ] {
                command.env_remove(variable);
            }
        } else if std::env::var_os("ORT_DYLIB_PATH").is_none_or(|value| value.is_empty())
            && let Some(runtime) = resolve_adjacent_onnx_runtime(&program)
        {
            // Packaged macOS bundles place code in Contents/MacOS and keep
            // portable layouts in bin/. Point ONNX Runtime at the verified
            // dylib beside the managed worker for both layouts.
            command.env("ORT_DYLIB_PATH", runtime);
        }
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);
        let mut child = command.spawn().map_err(|source| WorkerClientError::Spawn {
            program: program.display().to_string(),
            source,
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| WorkerClientError::Protocol("worker stdin was not piped".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| WorkerClientError::Protocol("worker stdout was not piped".into()))?;
        let receiver = spawn_reader(stdout);
        Ok(Self {
            program,
            child: Arc::new(Mutex::new(child)),
            stdin,
            receiver,
            next_job_id: 1,
        })
    }

    pub fn ping(&mut self, timeout: Duration) -> Result<(), WorkerClientError> {
        self.ensure_alive()?;
        self.write_frame(&ClientFrame::Ping {
            protocol_version: PROTOCOL_VERSION,
        })?;
        let deadline = Instant::now() + timeout;
        loop {
            match recv_until(&self.receiver, deadline)? {
                ServerFrame::Pong { protocol_version } if protocol_version == PROTOCOL_VERSION => {
                    return Ok(());
                }
                ServerFrame::Error { code, message, .. } => {
                    return Err(WorkerClientError::Rejected { code, message });
                }
                _ => {}
            }
        }
    }

    /// Parses text, retrying once if the worker dies between requests.
    ///
    /// Timeout and explicit cancellation are terminal for the current request;
    /// the next call transparently starts a fresh worker process.
    pub fn parse_text<F>(
        &mut self,
        text: &str,
        parser_version: Option<&str>,
        timeout: Duration,
        mut cancelled: F,
    ) -> Result<ParsedDocument, WorkerClientError>
    where
        F: FnMut() -> bool,
    {
        let mut allow_crash_retry = true;
        loop {
            self.ensure_alive()?;
            let job_id = self.next_job_id.to_string();
            self.next_job_id = self.next_job_id.saturating_add(1);
            let frame = ClientFrame::ParseText {
                protocol_version: PROTOCOL_VERSION,
                job_id: job_id.clone(),
                text: text.to_owned(),
                parser_version: parser_version.map(str::to_owned),
            };
            if let Err(error) = self.write_frame(&frame) {
                if allow_crash_retry {
                    allow_crash_retry = false;
                    self.force_restart();
                    continue;
                }
                return Err(error);
            }
            let deadline = Instant::now() + timeout;
            loop {
                if cancelled() {
                    let _ = self.write_frame(&ClientFrame::Cancel {
                        protocol_version: PROTOCOL_VERSION,
                        job_id: job_id.clone(),
                    });
                    let cancel_deadline = Instant::now() + Duration::from_secs(2);
                    loop {
                        match recv_until(&self.receiver, cancel_deadline) {
                            Ok(ServerFrame::Cancelled { job_id: id, .. }) if id == job_id => {
                                return Err(WorkerClientError::Cancelled);
                            }
                            Ok(_) => {}
                            Err(_) => {
                                self.kill();
                                return Err(WorkerClientError::Cancelled);
                            }
                        }
                    }
                }
                let now = Instant::now();
                if now >= deadline {
                    self.kill();
                    return Err(WorkerClientError::Timeout(timeout));
                }
                let wait = (deadline - now).min(Duration::from_millis(25));
                match self.receiver.recv_timeout(wait) {
                    Ok(Ok(ServerFrame::Success {
                        job_id: id, result, ..
                    })) if id == job_id => return Ok(result),
                    Ok(Ok(ServerFrame::Error {
                        job_id: id,
                        code,
                        message,
                        ..
                    })) if id.as_deref() == Some(job_id.as_str()) || id.is_none() => {
                        return Err(WorkerClientError::Rejected { code, message });
                    }
                    Ok(Ok(ServerFrame::Cancelled { job_id: id, .. })) if id == job_id => {
                        return Err(WorkerClientError::Cancelled);
                    }
                    Ok(Ok(_)) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Ok(Err(message)) => {
                        self.kill();
                        if allow_crash_retry {
                            allow_crash_retry = false;
                            self.force_restart();
                            break;
                        }
                        return Err(WorkerClientError::Protocol(message));
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        self.kill();
                        if allow_crash_retry {
                            allow_crash_retry = false;
                            self.force_restart();
                            break;
                        }
                        return Err(WorkerClientError::Disconnected);
                    }
                }
            }
        }
    }

    /// Extracts and parses a supported local file inside the worker, retrying
    /// once if the worker dies before returning a result.
    pub fn parse_file<F>(
        &mut self,
        path: &Path,
        timeout: Duration,
        mut cancelled: F,
    ) -> Result<ParsedFile, WorkerClientError>
    where
        F: FnMut() -> bool,
    {
        let mut allow_crash_retry = true;
        loop {
            self.ensure_alive()?;
            let job_id = self.next_job_id.to_string();
            self.next_job_id = self.next_job_id.saturating_add(1);
            let frame = ClientFrame::ParseFile {
                protocol_version: PROTOCOL_VERSION,
                job_id: job_id.clone(),
                path: path.to_string_lossy().into_owned(),
            };
            if let Err(error) = self.write_frame(&frame) {
                if allow_crash_retry {
                    allow_crash_retry = false;
                    self.force_restart();
                    continue;
                }
                return Err(error);
            }
            let deadline = Instant::now() + timeout;
            loop {
                if cancelled() {
                    let _ = self.write_frame(&ClientFrame::Cancel {
                        protocol_version: PROTOCOL_VERSION,
                        job_id: job_id.clone(),
                    });
                    let cancel_deadline = Instant::now() + Duration::from_secs(2);
                    loop {
                        match recv_until(&self.receiver, cancel_deadline) {
                            Ok(ServerFrame::Cancelled { job_id: id, .. }) if id == job_id => {
                                return Err(WorkerClientError::Cancelled);
                            }
                            Ok(_) => {}
                            Err(_) => {
                                self.kill();
                                return Err(WorkerClientError::Cancelled);
                            }
                        }
                    }
                }
                let now = Instant::now();
                if now >= deadline {
                    self.kill();
                    return Err(WorkerClientError::Timeout(timeout));
                }
                let wait = (deadline - now).min(Duration::from_millis(25));
                match self.receiver.recv_timeout(wait) {
                    Ok(Ok(ServerFrame::FileSuccess {
                        job_id: id,
                        result,
                        source_sha256,
                        ..
                    })) if id == job_id => {
                        return Ok(ParsedFile {
                            document: result,
                            source_sha256,
                        });
                    }
                    Ok(Ok(ServerFrame::Error {
                        job_id: id,
                        code,
                        message,
                        ..
                    })) if id.as_deref() == Some(job_id.as_str()) || id.is_none() => {
                        return Err(WorkerClientError::Rejected { code, message });
                    }
                    Ok(Ok(ServerFrame::Cancelled { job_id: id, .. })) if id == job_id => {
                        return Err(WorkerClientError::Cancelled);
                    }
                    Ok(Ok(_)) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Ok(Err(message)) => {
                        self.kill();
                        if allow_crash_retry {
                            allow_crash_retry = false;
                            self.force_restart();
                            break;
                        }
                        return Err(WorkerClientError::Protocol(message));
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        self.kill();
                        if allow_crash_retry {
                            allow_crash_retry = false;
                            self.force_restart();
                            break;
                        }
                        return Err(WorkerClientError::Disconnected);
                    }
                }
            }
        }
    }

    /// Runs an embedded generation job and forwards text deltas as they arrive.
    ///
    /// A worker crash before any output may be retried once because generation
    /// is stateless. Once a delta has been delivered, retrying would duplicate
    /// partial text, so the client fails instead.
    pub fn generate<C, D>(
        &mut self,
        model_path: &std::path::Path,
        prompt: &str,
        max_tokens: u32,
        timeout: Duration,
        mut cancelled: C,
        mut on_delta: D,
    ) -> Result<GenerationResult, WorkerClientError>
    where
        C: FnMut() -> bool,
        D: FnMut(&str),
    {
        let mut allow_crash_retry = true;
        loop {
            self.ensure_alive()?;
            let job_id = self.next_job_id.to_string();
            self.next_job_id = self.next_job_id.saturating_add(1);
            let frame = ClientFrame::Generate {
                protocol_version: PROTOCOL_VERSION,
                job_id: job_id.clone(),
                model_path: model_path.to_string_lossy().into_owned(),
                prompt: prompt.to_owned(),
                max_tokens,
            };
            if let Err(error) = self.write_frame(&frame) {
                if allow_crash_retry {
                    allow_crash_retry = false;
                    self.force_restart();
                    continue;
                }
                return Err(error);
            }
            let deadline = Instant::now() + timeout;
            let mut text = String::new();
            let mut model_id = None;
            let mut received_delta = false;
            loop {
                if cancelled() {
                    let _ = self.write_frame(&ClientFrame::Cancel {
                        protocol_version: PROTOCOL_VERSION,
                        job_id: job_id.clone(),
                    });
                    let cancel_deadline = Instant::now() + Duration::from_secs(2);
                    loop {
                        match recv_until(&self.receiver, cancel_deadline) {
                            Ok(ServerFrame::Cancelled { .. }) => {
                                return Err(WorkerClientError::Cancelled);
                            }
                            Ok(_) => {}
                            Err(_) => {
                                self.kill();
                                return Err(WorkerClientError::Cancelled);
                            }
                        }
                    }
                }
                let now = Instant::now();
                if now >= deadline {
                    self.kill();
                    return Err(WorkerClientError::Timeout(timeout));
                }
                let wait = (deadline - now).min(Duration::from_millis(25));
                match self.receiver.recv_timeout(wait) {
                    Ok(Ok(ServerFrame::GenerationStarted {
                        job_id: id,
                        model_id: found,
                        ..
                    })) if id == job_id => model_id = Some(found),
                    Ok(Ok(ServerFrame::GenerationDelta {
                        job_id: id,
                        text: delta,
                        ..
                    })) if id == job_id => {
                        received_delta = true;
                        text.push_str(&delta);
                        on_delta(&delta);
                    }
                    Ok(Ok(ServerFrame::GenerationCompleted {
                        job_id: id,
                        generated_tokens,
                        finish_reason,
                        ..
                    })) if id == job_id => {
                        return Ok(GenerationResult {
                            model_id: model_id.unwrap_or_else(|| "embedded-llama".into()),
                            text,
                            generated_tokens,
                            finish_reason,
                        });
                    }
                    Ok(Ok(ServerFrame::Error {
                        job_id: id,
                        code,
                        message,
                        ..
                    })) if id.as_deref() == Some(job_id.as_str()) || id.is_none() => {
                        return Err(WorkerClientError::Rejected { code, message });
                    }
                    Ok(Ok(ServerFrame::Cancelled { .. })) => {
                        return Err(WorkerClientError::Cancelled);
                    }
                    Ok(Ok(_)) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Ok(Err(message)) => {
                        self.kill();
                        if allow_crash_retry && !received_delta {
                            allow_crash_retry = false;
                            self.force_restart();
                            break;
                        }
                        return Err(WorkerClientError::Protocol(message));
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        self.kill();
                        if allow_crash_retry && !received_delta {
                            allow_crash_retry = false;
                            self.force_restart();
                            break;
                        }
                        return Err(WorkerClientError::Disconnected);
                    }
                }
            }
        }
    }

    /// Embeds texts in one worker job while retaining the loaded model between
    /// requests. Crashes before completion are retried once because embedding
    /// is stateless; explicit cancellation returns immediately.
    pub fn embed_texts<C>(
        &mut self,
        model_root: &std::path::Path,
        texts: &[String],
        batch_size: Option<usize>,
        timeout: Duration,
        mut cancelled: C,
    ) -> Result<EmbeddingResult, WorkerClientError>
    where
        C: FnMut() -> bool,
    {
        let mut allow_crash_retry = true;
        loop {
            self.ensure_alive()?;
            let job_id = self.next_job_id.to_string();
            self.next_job_id = self.next_job_id.saturating_add(1);
            let frame = ClientFrame::EmbedTexts {
                protocol_version: PROTOCOL_VERSION,
                job_id: job_id.clone(),
                model_root: model_root.to_string_lossy().into_owned(),
                texts: texts.to_vec(),
                batch_size,
            };
            if let Err(error) = self.write_frame(&frame) {
                if allow_crash_retry {
                    allow_crash_retry = false;
                    self.force_restart();
                    continue;
                }
                return Err(error);
            }
            let deadline = Instant::now() + timeout;
            let mut started_model = None;
            let mut started_dimension = None;
            loop {
                if cancelled() {
                    let _ = self.write_frame(&ClientFrame::Cancel {
                        protocol_version: PROTOCOL_VERSION,
                        job_id: job_id.clone(),
                    });
                    let cancel_deadline = Instant::now() + Duration::from_secs(2);
                    loop {
                        match recv_until(&self.receiver, cancel_deadline) {
                            Ok(ServerFrame::Cancelled { job_id: id, .. }) if id == job_id => {
                                return Err(WorkerClientError::Cancelled);
                            }
                            Ok(_) => {}
                            Err(_) => {
                                self.kill();
                                return Err(WorkerClientError::Cancelled);
                            }
                        }
                    }
                }
                let now = Instant::now();
                if now >= deadline {
                    self.kill();
                    return Err(WorkerClientError::Timeout(timeout));
                }
                let wait = (deadline - now).min(Duration::from_millis(25));
                match self.receiver.recv_timeout(wait) {
                    Ok(Ok(ServerFrame::EmbeddingStarted {
                        job_id: id,
                        model_id,
                        dimension,
                        ..
                    })) if id == job_id => {
                        started_model = Some(model_id);
                        started_dimension = Some(dimension);
                    }
                    Ok(Ok(ServerFrame::EmbeddingCompleted {
                        job_id: id,
                        model_id,
                        embedding_fingerprint,
                        pack_fingerprint,
                        dimension,
                        vectors,
                        ..
                    })) if id == job_id => {
                        if started_model
                            .as_deref()
                            .is_some_and(|value| value != model_id)
                            || started_dimension.is_some_and(|value| value != dimension)
                        {
                            return Err(WorkerClientError::Protocol(
                                "embedding started/completed metadata disagreed".into(),
                            ));
                        }
                        if vectors.iter().any(|vector| vector.len() != dimension) {
                            return Err(WorkerClientError::Protocol(
                                "embedding response contained a vector with the wrong dimension"
                                    .into(),
                            ));
                        }
                        return Ok(EmbeddingResult {
                            model_id,
                            embedding_fingerprint,
                            pack_fingerprint,
                            dimension,
                            vectors,
                        });
                    }
                    Ok(Ok(ServerFrame::Error {
                        job_id: id,
                        code,
                        message,
                        ..
                    })) if id.as_deref() == Some(job_id.as_str()) || id.is_none() => {
                        return Err(WorkerClientError::Rejected { code, message });
                    }
                    Ok(Ok(ServerFrame::Cancelled { job_id: id, .. })) if id == job_id => {
                        return Err(WorkerClientError::Cancelled);
                    }
                    Ok(Ok(_)) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Ok(Err(message)) => {
                        self.kill();
                        if allow_crash_retry {
                            allow_crash_retry = false;
                            self.force_restart();
                            break;
                        }
                        return Err(WorkerClientError::Protocol(message));
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        self.kill();
                        if allow_crash_retry {
                            allow_crash_retry = false;
                            self.force_restart();
                            break;
                        }
                        return Err(WorkerClientError::Disconnected);
                    }
                }
            }
        }
    }

    fn write_frame(&mut self, frame: &ClientFrame) -> Result<(), WorkerClientError> {
        serde_json::to_writer(&mut self.stdin, frame)
            .map_err(|error| WorkerClientError::Protocol(error.to_string()))?;
        self.stdin.write_all(b"\n")?;
        self.stdin.flush()?;
        Ok(())
    }

    fn ensure_alive(&mut self) -> Result<(), WorkerClientError> {
        let exited = self
            .child
            .lock()
            .map_err(|_| WorkerClientError::Disconnected)?
            .try_wait()?
            .is_some();
        if exited { self.restart() } else { Ok(()) }
    }

    fn force_restart(&mut self) {
        self.kill();
        let _ = self.restart();
    }

    fn restart(&mut self) -> Result<(), WorkerClientError> {
        let program = self.program.clone();
        let replacement = Self::spawn(program)?;
        *self = replacement;
        Ok(())
    }

    fn kill(&self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for WorkerClient {
    fn drop(&mut self) {
        self.kill();
    }
}

fn spawn_reader(stdout: impl std::io::Read + Send + 'static) -> mpsc::Receiver<StreamEvent> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            let event = match line {
                Ok(line) if !line.trim().is_empty() => {
                    serde_json::from_str::<ServerFrame>(&line).map_err(|error| error.to_string())
                }
                Ok(_) => continue,
                Err(error) => Err(error.to_string()),
            };
            if sender.send(event).is_err() {
                break;
            }
        }
    });
    receiver
}

fn recv_until(
    receiver: &mpsc::Receiver<StreamEvent>,
    deadline: Instant,
) -> Result<ServerFrame, WorkerClientError> {
    let now = Instant::now();
    if now >= deadline {
        return Err(WorkerClientError::Disconnected);
    }
    match receiver.recv_timeout(deadline - now) {
        Ok(Ok(frame)) => Ok(frame),
        Ok(Err(message)) => Err(WorkerClientError::Protocol(message)),
        Err(mpsc::RecvTimeoutError::Timeout | mpsc::RecvTimeoutError::Disconnected) => {
            Err(WorkerClientError::Disconnected)
        }
    }
}

fn split_product_directory(executable: &Path) -> Option<&Path> {
    let directory = executable.parent()?;
    // Even a damaged or inaccessible marker must not switch back to PATH.
    if match std::fs::symlink_metadata(directory.join("lawkb-product.json")) {
        Ok(_) => true,
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    } {
        return Some(directory);
    }
    // The verified package manifest is a second source of identity if a
    // product marker was accidentally removed. Portable and .app layouts
    // both preserve this manifest. A corrupt manifest fails closed.
    if let Some(parent) = directory.parent() {
        for manifest in [
            parent.join("release-manifest.json"),
            parent.join("Resources/release-manifest.json"),
        ] {
            match std::fs::metadata(&manifest) {
                Ok(meta) if meta.is_file() && meta.len() <= 1024 * 1024 => {
                    let isolated = std::fs::read(&manifest)
                        .ok()
                        .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
                        .and_then(|json| {
                            json.get("package").map(|package| {
                                package
                                    .get("product")
                                    .and_then(|p| p.as_str())
                                    .unwrap_or("bundle")
                                    != "bundle"
                            })
                        })
                        .unwrap_or(true);
                    if isolated {
                        return Some(directory);
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                _ => return Some(directory),
            }
        }
    }
    None
}

fn resolve_worker_program() -> PathBuf {
    let current = std::env::current_exe().ok();
    let explicit = std::env::var_os("LAWKB_WORKER_BIN").map(PathBuf::from);
    select_worker_program(current.as_deref(), explicit.as_deref())
}

fn select_worker_program(current: Option<&Path>, explicit: Option<&Path>) -> PathBuf {
    if let Some(directory) = current.and_then(split_product_directory) {
        return directory.join(worker_executable_name());
    }
    if let Some(value) = explicit {
        return value.to_owned();
    }
    if let Some(parent) = current.and_then(Path::parent) {
        let adjacent = parent.join(worker_executable_name());
        if adjacent.is_file() {
            return adjacent;
        }
    }
    PathBuf::from(worker_executable_name())
}

fn worker_executable_name() -> OsString {
    if cfg!(windows) {
        OsString::from("lawkb-worker.exe")
    } else {
        OsString::from("lawkb-worker")
    }
}

fn resolve_adjacent_onnx_runtime(program: &Path) -> Option<PathBuf> {
    let parent = program.parent()?;
    if parent.as_os_str().is_empty() {
        return None;
    }
    let candidate = parent.join(onnx_runtime_library_name());
    candidate.is_file().then_some(candidate)
}

fn onnx_runtime_library_name() -> &'static str {
    if cfg!(windows) {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    }
}

#[cfg(test)]
mod tests {
    use super::resolve_adjacent_onnx_runtime;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn split_worker_resolution_fails_closed_without_borrowing_legacy_path() {
        let directory = tempdir().unwrap();
        let exe = directory.path().join("host");
        let other = directory.path().join("other-worker");
        let adjacent = directory.path().join(super::worker_executable_name());
        assert_eq!(
            super::select_worker_program(Some(&exe), Some(&other)),
            other
        );
        fs::write(&adjacent, b"worker").unwrap();
        assert_eq!(super::select_worker_program(Some(&exe), None), adjacent);
        fs::write(
            directory.path().join("lawkb-product.json"),
            b"corrupt marker",
        )
        .unwrap();
        assert_eq!(
            super::select_worker_program(Some(&exe), Some(&other)),
            adjacent
        );
        fs::remove_file(&adjacent).unwrap();
        assert_eq!(
            super::select_worker_program(Some(&exe), Some(&other)),
            adjacent
        );
    }
    #[test]
    fn missing_marker_still_recognizes_split_manifest_but_not_legacy_bundle() {
        let root = tempdir().unwrap();
        let bin = root.path().join("bin");
        fs::create_dir(&bin).unwrap();
        let host = bin.join("host");
        let manifest = root.path().join("release-manifest.json");
        fs::write(&manifest, br#"{"package":{"version":"0.1.0"}}"#).unwrap();
        assert_eq!(super::split_product_directory(&host), None);
        fs::write(&manifest, br#"{"package":{"product":"cli"}}"#).unwrap();
        assert_eq!(super::split_product_directory(&host), Some(bin.as_path()));
        fs::write(&manifest, b"broken").unwrap();
        assert_eq!(super::split_product_directory(&host), Some(bin.as_path()));
    }
    #[test]
    fn adjacent_onnx_runtime_is_resolved_from_the_managed_worker_directory() {
        let directory = tempdir().unwrap();
        let worker = directory.path().join(super::worker_executable_name());
        let runtime = directory.path().join(super::onnx_runtime_library_name());
        assert_eq!(resolve_adjacent_onnx_runtime(&worker), None);
        fs::write(&runtime, b"runtime").unwrap();
        assert_eq!(resolve_adjacent_onnx_runtime(&worker), Some(runtime));
        assert_eq!(
            resolve_adjacent_onnx_runtime(std::path::Path::new("lawkb-worker")),
            None
        );
    }
}
