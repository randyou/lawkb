use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
#[cfg(feature = "fastembed-embeddings")]
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const EMBEDDING_MANIFEST_VERSION: u32 = 1;
pub const EMBEDDING_MANIFEST_FILE: &str = "embedding-pack.json";
pub const MAX_EMBEDDING_TEXTS: usize = 512;
pub const MAX_EMBEDDING_BATCH_SIZE: usize = 128;
pub const MAX_EMBEDDING_INPUT_BYTES: usize = 8 * 1024 * 1024;

const REQUIRED_FILES: [&str; 5] = [
    "model.onnx",
    "config.json",
    "special_tokens_map.json",
    "tokenizer.json",
    "tokenizer_config.json",
];

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EmbeddingModelManifest {
    pub format_version: u32,
    pub id: String,
    pub version: String,
    pub dimension: usize,
    pub max_input_tokens: usize,
    pub preprocessing: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_prefix: Option<String>,
    pub runtime: String,
    pub license: String,
    pub files: Vec<EmbeddingModelFile>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EmbeddingModelFile {
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct EmbeddingRequest {
    pub model_root: PathBuf,
    pub texts: Vec<String>,
    pub batch_size: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EmbeddingResult {
    pub model_id: String,
    pub embedding_fingerprint: String,
    pub pack_fingerprint: String,
    pub dimension: usize,
    pub vectors: Vec<Vec<f32>>,
}

#[derive(Debug, Error)]
pub enum EmbeddingError {
    #[error("fastembed-embeddings feature is not enabled in this worker build")]
    FeatureUnavailable,
    #[error("invalid embedding request: {0}")]
    InvalidRequest(String),
    #[error("embedding manifest is missing: {0}")]
    ManifestMissing(String),
    #[error("invalid embedding manifest: {0}")]
    InvalidManifest(String),
    #[error("embedding pack is missing or unsafe: {0}")]
    Missing(String),
    #[error("embedding pack integrity check failed: {0}")]
    Integrity(String),
    #[error("embedding was cancelled")]
    Cancelled,
    #[error("embedding inference failed: {0}")]
    Backend(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedEmbeddingPack {
    root: PathBuf,
    manifest: EmbeddingModelManifest,
    fingerprint: String,
}

impl VerifiedEmbeddingPack {
    pub fn load(root: &Path) -> Result<Self, EmbeddingError> {
        let manifest_path = root.join(EMBEDDING_MANIFEST_FILE);
        let metadata = fs::symlink_metadata(&manifest_path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                EmbeddingError::ManifestMissing(manifest_path.display().to_string())
            } else {
                EmbeddingError::InvalidManifest(error.to_string())
            }
        })?;
        if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
            return Err(EmbeddingError::InvalidManifest(
                "embedding-pack.json must be a regular file".into(),
            ));
        }
        let bytes = fs::read(&manifest_path)
            .map_err(|error| EmbeddingError::InvalidManifest(error.to_string()))?;
        let manifest: EmbeddingModelManifest = serde_json::from_slice(&bytes)
            .map_err(|error| EmbeddingError::InvalidManifest(error.to_string()))?;
        validate_manifest(&manifest)?;

        for file in &manifest.files {
            let path = root.join(safe_relative_path(&file.path)?);
            let metadata = fs::symlink_metadata(&path).map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    EmbeddingError::Missing(path.display().to_string())
                } else {
                    EmbeddingError::Integrity(error.to_string())
                }
            })?;
            if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
                return Err(EmbeddingError::Missing(format!(
                    "embedding artifact must be a regular file: {}",
                    file.path
                )));
            }
            if metadata.len() != file.size {
                return Err(EmbeddingError::Integrity(format!(
                    "{} size mismatch: expected {}, found {}",
                    file.path,
                    file.size,
                    metadata.len()
                )));
            }
            let digest = sha256_file(&path)?;
            if !digest.eq_ignore_ascii_case(&file.sha256) {
                return Err(EmbeddingError::Integrity(format!(
                    "{} sha256 mismatch: expected {}, found {digest}",
                    file.path, file.sha256
                )));
            }
        }

        let canonical = serde_json::to_vec(&manifest)
            .map_err(|error| EmbeddingError::InvalidManifest(error.to_string()))?;
        let fingerprint = hex::encode(Sha256::digest(canonical));
        Ok(Self {
            root: root.to_path_buf(),
            manifest,
            fingerprint,
        })
    }

    #[must_use]
    pub fn manifest(&self) -> &EmbeddingModelManifest {
        &self.manifest
    }

    #[must_use]
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    #[must_use]
    pub fn embedding_fingerprint(&self) -> String {
        format!(
            "{}@{}:{}:{}",
            self.manifest.id,
            self.manifest.version,
            self.manifest.dimension,
            self.manifest.preprocessing
        )
    }

    #[must_use]
    pub fn tokenizer_fingerprint(&self) -> String {
        let tokenizer = self
            .manifest
            .files
            .iter()
            .find(|file| file.path == "tokenizer.json")
            .map_or("missing", |file| file.sha256.as_str());
        let prefix = &tokenizer[..tokenizer.len().min(16)];
        format!(
            "fastembed-tokenizer-json:{prefix}:{}",
            self.manifest.max_input_tokens
        )
    }

    #[cfg(feature = "fastembed-embeddings")]
    fn artifact_path(&self, required_name: &str) -> Result<PathBuf, EmbeddingError> {
        let file = self
            .manifest
            .files
            .iter()
            .find(|file| file.path == required_name)
            .ok_or_else(|| {
                EmbeddingError::InvalidManifest(format!(
                    "required embedding artifact is missing: {required_name}"
                ))
            })?;
        Ok(self.root.join(safe_relative_path(&file.path)?))
    }
}

#[cfg(feature = "fastembed-embeddings")]
#[derive(Default)]
pub struct EmbeddingExecutor {
    cache: Mutex<Option<backend::CachedModel>>,
}

#[cfg(not(feature = "fastembed-embeddings"))]
#[derive(Default)]
pub struct EmbeddingExecutor;

#[cfg(feature = "fastembed-embeddings")]
impl EmbeddingExecutor {
    #[must_use]
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(None),
        }
    }
}

#[cfg(not(feature = "fastembed-embeddings"))]
impl EmbeddingExecutor {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl EmbeddingExecutor {
    pub fn embed(
        &self,
        request: &EmbeddingRequest,
        cancelled: impl FnMut() -> bool,
        on_progress: impl FnMut(u64, u64),
        on_started: impl FnOnce(&str, usize),
    ) -> Result<EmbeddingResult, EmbeddingError> {
        let batch_size = validate_request(request)?;
        backend::embed(
            self,
            request,
            batch_size,
            cancelled,
            on_progress,
            on_started,
        )
    }
}

fn validate_manifest(manifest: &EmbeddingModelManifest) -> Result<(), EmbeddingError> {
    if manifest.format_version != EMBEDDING_MANIFEST_VERSION {
        return Err(EmbeddingError::InvalidManifest(format!(
            "unsupported format_version {}",
            manifest.format_version
        )));
    }
    if manifest.id.trim().is_empty()
        || manifest.version.trim().is_empty()
        || manifest.preprocessing.trim().is_empty()
        || manifest.runtime.trim().is_empty()
        || manifest.license.trim().is_empty()
    {
        return Err(EmbeddingError::InvalidManifest(
            "id, version, preprocessing, runtime and license are required".into(),
        ));
    }
    if manifest
        .query_prefix
        .as_deref()
        .is_some_and(|prefix| prefix.trim().is_empty())
    {
        return Err(EmbeddingError::InvalidManifest(
            "query_prefix must not be blank when present".into(),
        ));
    }
    if manifest.dimension == 0 || manifest.max_input_tokens == 0 {
        return Err(EmbeddingError::InvalidManifest(
            "dimension and max_input_tokens must be positive".into(),
        ));
    }

    let mut paths = HashSet::new();
    for file in &manifest.files {
        if !paths.insert(file.path.as_str()) {
            return Err(EmbeddingError::InvalidManifest(format!(
                "duplicate artifact path: {}",
                file.path
            )));
        }
        safe_relative_path(&file.path)?;
        if file.sha256.len() != 64 || !file.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(EmbeddingError::InvalidManifest(format!(
                "invalid SHA-256 for {}",
                file.path
            )));
        }
        if file.size == 0 {
            return Err(EmbeddingError::InvalidManifest(format!(
                "empty artifact is not allowed: {}",
                file.path
            )));
        }
    }
    for required in REQUIRED_FILES {
        if !paths.contains(required) {
            return Err(EmbeddingError::InvalidManifest(format!(
                "required embedding artifact is missing: {required}"
            )));
        }
    }
    Ok(())
}

fn validate_request(request: &EmbeddingRequest) -> Result<usize, EmbeddingError> {
    if request.model_root.as_os_str().is_empty() {
        return Err(EmbeddingError::InvalidRequest(
            "model_root must not be empty".into(),
        ));
    }
    if request.texts.is_empty() {
        return Err(EmbeddingError::InvalidRequest(
            "texts must contain at least one input".into(),
        ));
    }
    if request.texts.len() > MAX_EMBEDDING_TEXTS {
        return Err(EmbeddingError::InvalidRequest(format!(
            "request contains {} texts; limit is {MAX_EMBEDDING_TEXTS}",
            request.texts.len()
        )));
    }
    let mut total_bytes = 0_usize;
    for text in &request.texts {
        if text.trim().is_empty() {
            return Err(EmbeddingError::InvalidRequest(
                "embedding inputs must not be empty".into(),
            ));
        }
        total_bytes = total_bytes.checked_add(text.len()).ok_or_else(|| {
            EmbeddingError::InvalidRequest("embedding input size overflow".into())
        })?;
        if total_bytes > MAX_EMBEDDING_INPUT_BYTES {
            return Err(EmbeddingError::InvalidRequest(format!(
                "embedding inputs exceed {MAX_EMBEDDING_INPUT_BYTES} bytes"
            )));
        }
    }
    let batch_size = request.batch_size.unwrap_or(32);
    if batch_size == 0 || batch_size > MAX_EMBEDDING_BATCH_SIZE {
        return Err(EmbeddingError::InvalidRequest(format!(
            "batch_size must be between 1 and {MAX_EMBEDDING_BATCH_SIZE}"
        )));
    }
    Ok(batch_size)
}

fn safe_relative_path(value: &str) -> Result<PathBuf, EmbeddingError> {
    let path = Path::new(value);
    if value.trim().is_empty() || path.is_absolute() {
        return Err(EmbeddingError::InvalidManifest(format!(
            "unsafe artifact path: {value}"
        )));
    }
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir
            | Component::ParentDir
            | Component::RootDir
            | Component::Prefix(_) => {
                return Err(EmbeddingError::InvalidManifest(format!(
                    "unsafe artifact path: {value}"
                )));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(EmbeddingError::InvalidManifest(format!(
            "unsafe artifact path: {value}"
        )));
    }
    Ok(clean)
}

fn sha256_file(path: &Path) -> Result<String, EmbeddingError> {
    let mut file = File::open(path)
        .map_err(|error| EmbeddingError::Integrity(format!("{}: {error}", path.display())))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| EmbeddingError::Integrity(error.to_string()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(feature = "fastembed-embeddings")]
mod backend {
    use std::fs;

    use fastembed::{
        AutoDevicePolicy, InitOptionsUserDefined, Pooling, TextEmbedding, TokenizerFiles,
        UserDefinedEmbeddingModel,
    };

    use super::{
        EmbeddingError, EmbeddingExecutor, EmbeddingRequest, EmbeddingResult, VerifiedEmbeddingPack,
    };

    pub(super) struct CachedModel {
        root_key: String,
        pack: VerifiedEmbeddingPack,
        model: TextEmbedding,
    }

    pub(super) fn embed(
        executor: &EmbeddingExecutor,
        request: &EmbeddingRequest,
        batch_size: usize,
        mut cancelled: impl FnMut() -> bool,
        mut on_progress: impl FnMut(u64, u64),
        on_started: impl FnOnce(&str, usize),
    ) -> Result<EmbeddingResult, EmbeddingError> {
        if cancelled() {
            return Err(EmbeddingError::Cancelled);
        }
        let root_key = request.model_root.to_string_lossy().into_owned();
        let mut cache = executor
            .cache
            .lock()
            .map_err(|_| EmbeddingError::Backend("embedding model cache lock poisoned".into()))?;
        let needs_load = cache
            .as_ref()
            .is_none_or(|cached| cached.root_key != root_key);
        if needs_load {
            let pack = VerifiedEmbeddingPack::load(&request.model_root)?;
            let model = load_model(&pack)?;
            *cache = Some(CachedModel {
                root_key,
                pack,
                model,
            });
        }
        let cached = cache
            .as_mut()
            .ok_or_else(|| EmbeddingError::Backend("embedding model cache is empty".into()))?;
        let pack = &cached.pack;
        if cancelled() {
            return Err(EmbeddingError::Cancelled);
        }
        on_started(pack.manifest().id.as_str(), pack.manifest().dimension);

        let total = request.texts.len() as u64;
        let mut completed = 0_u64;
        let mut vectors = Vec::with_capacity(request.texts.len());
        for chunk in request.texts.chunks(batch_size) {
            if cancelled() {
                return Err(EmbeddingError::Cancelled);
            }
            let embedded = cached
                .model
                .embed(chunk, Some(chunk.len()))
                .map_err(|error| EmbeddingError::Backend(error.to_string()))?;
            if embedded.len() != chunk.len() {
                return Err(EmbeddingError::Backend(format!(
                    "model returned {} vectors for {} inputs",
                    embedded.len(),
                    chunk.len()
                )));
            }
            for vector in embedded {
                if vector.len() != pack.manifest().dimension {
                    return Err(EmbeddingError::Backend(format!(
                        "model returned {} dimensions, expected {}",
                        vector.len(),
                        pack.manifest().dimension
                    )));
                }
                if vector.iter().any(|value| !value.is_finite()) {
                    return Err(EmbeddingError::Backend(
                        "model returned a non-finite vector value".into(),
                    ));
                }
                vectors.push(vector);
            }
            completed = completed.saturating_add(chunk.len() as u64);
            on_progress(completed, total);
        }
        if cancelled() {
            return Err(EmbeddingError::Cancelled);
        }
        Ok(EmbeddingResult {
            model_id: pack.manifest().id.clone(),
            embedding_fingerprint: pack.embedding_fingerprint(),
            pack_fingerprint: pack.fingerprint().to_owned(),
            dimension: pack.manifest().dimension,
            vectors,
        })
    }

    fn load_model(pack: &VerifiedEmbeddingPack) -> Result<TextEmbedding, EmbeddingError> {
        let onnx = fs::read(pack.artifact_path("model.onnx")?)
            .map_err(|error| EmbeddingError::Backend(format!("model.onnx: {error}")))?;
        let tokenizer_files = TokenizerFiles {
            tokenizer_file: fs::read(pack.artifact_path("tokenizer.json")?)
                .map_err(|error| EmbeddingError::Backend(format!("tokenizer.json: {error}")))?,
            config_file: fs::read(pack.artifact_path("config.json")?)
                .map_err(|error| EmbeddingError::Backend(format!("config.json: {error}")))?,
            special_tokens_map_file: fs::read(pack.artifact_path("special_tokens_map.json")?)
                .map_err(|error| {
                    EmbeddingError::Backend(format!("special_tokens_map.json: {error}"))
                })?,
            tokenizer_config_file: fs::read(pack.artifact_path("tokenizer_config.json")?).map_err(
                |error| EmbeddingError::Backend(format!("tokenizer_config.json: {error}")),
            )?,
        };
        let model =
            UserDefinedEmbeddingModel::new(onnx, tokenizer_files).with_pooling(Pooling::Cls);
        let options = InitOptionsUserDefined::new()
            .with_max_length(pack.manifest().max_input_tokens)
            .with_auto_device(AutoDevicePolicy::PreferCPU);
        TextEmbedding::try_new_from_user_defined(model, options)
            .map_err(|error| EmbeddingError::Backend(error.to_string()))
    }
}

#[cfg(not(feature = "fastembed-embeddings"))]
mod backend {
    use super::{
        EmbeddingError, EmbeddingExecutor, EmbeddingRequest, EmbeddingResult, VerifiedEmbeddingPack,
    };

    pub(super) fn embed(
        _executor: &EmbeddingExecutor,
        request: &EmbeddingRequest,
        _batch_size: usize,
        _cancelled: impl FnMut() -> bool,
        _on_progress: impl FnMut(u64, u64),
        _on_started: impl FnOnce(&str, usize),
    ) -> Result<EmbeddingResult, EmbeddingError> {
        let _ = VerifiedEmbeddingPack::load(&request.model_root)?;
        Err(EmbeddingError::FeatureUnavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use tempfile::tempdir;

    fn package(tamper: impl FnOnce(&mut EmbeddingModelManifest)) -> (tempfile::TempDir, PathBuf) {
        let directory = tempdir().unwrap();
        let mut files = Vec::new();
        for name in REQUIRED_FILES {
            let bytes = format!("fixture bytes for {name}").into_bytes();
            fs::write(directory.path().join(name), &bytes).unwrap();
            files.push(EmbeddingModelFile {
                path: name.into(),
                sha256: hex::encode(Sha256::digest(&bytes)),
                size: bytes.len() as u64,
            });
        }
        let mut manifest = EmbeddingModelManifest {
            format_version: EMBEDDING_MANIFEST_VERSION,
            id: "fixture-zh".into(),
            version: "1.0.0".into(),
            dimension: 512,
            max_input_tokens: 512,
            preprocessing: "cls-normalized-v1".into(),
            query_prefix: None,
            runtime: "fastembed-ort-dynamic".into(),
            license: "MIT".into(),
            files,
        };
        tamper(&mut manifest);
        fs::write(
            directory.path().join(EMBEDDING_MANIFEST_FILE),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        let root = directory.path().to_path_buf();
        (directory, root)
    }

    #[test]
    fn validates_complete_pack_and_derives_identity() {
        let (_directory, root) = package(|_| {});
        let pack = VerifiedEmbeddingPack::load(&root).unwrap();
        assert_eq!(pack.manifest().dimension, 512);
        assert_eq!(pack.fingerprint().len(), 64);
        assert_eq!(
            pack.embedding_fingerprint(),
            "fixture-zh@1.0.0:512:cls-normalized-v1"
        );
        assert!(
            pack.tokenizer_fingerprint()
                .starts_with("fastembed-tokenizer-json:")
        );
    }

    #[test]
    fn rejects_tamper_missing_files_and_unsafe_paths() {
        let (directory, root) = package(|_| {});
        fs::write(root.join("model.onnx"), b"tampered").unwrap();
        assert!(matches!(
            VerifiedEmbeddingPack::load(&root),
            Err(EmbeddingError::Integrity(_))
        ));

        let (_directory2, root2) = package(|manifest| {
            manifest.files.retain(|file| file.path != "tokenizer.json");
        });
        assert!(matches!(
            VerifiedEmbeddingPack::load(&root2),
            Err(EmbeddingError::InvalidManifest(_))
        ));

        let (_directory3, root3) = package(|manifest| {
            manifest.files[0].path = "../outside".into();
        });
        assert!(matches!(
            VerifiedEmbeddingPack::load(&root3),
            Err(EmbeddingError::InvalidManifest(_))
        ));
        let (_directory4, root4) = package(|manifest| {
            manifest.query_prefix = Some("   ".into());
        });
        assert!(matches!(
            VerifiedEmbeddingPack::load(&root4),
            Err(EmbeddingError::InvalidManifest(_))
        ));
        let _ = directory;
    }

    #[test]
    fn validates_request_before_backend() {
        let (_directory, root) = package(|_| {});
        let executor = EmbeddingExecutor::new();
        let result = executor.embed(
            &EmbeddingRequest {
                model_root: root,
                texts: vec!["   ".into()],
                batch_size: Some(1),
            },
            || false,
            |_, _| {},
            |_, _| {},
        );
        assert!(matches!(result, Err(EmbeddingError::InvalidRequest(_))));
    }
}
