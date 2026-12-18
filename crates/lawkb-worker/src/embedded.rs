use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const MANIFEST_FORMAT_VERSION: u32 = 1;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ModelManifest {
    pub format_version: u32,
    pub model_id: String,
    pub file: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub license: String,
    pub context_size: u32,
    pub max_tokens: u32,
    #[serde(default)]
    pub quantization: Option<String>,
}

#[derive(Clone, Debug)]
pub struct GenerationRequest {
    pub model_path: PathBuf,
    pub prompt: String,
    pub max_tokens: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenerationResult {
    pub model_id: String,
    pub text: String,
    pub generated_tokens: u32,
    pub finish_reason: String,
}

#[derive(Debug, Error)]
pub enum EmbeddedError {
    #[error("embedded-llama feature is not enabled in this worker build")]
    FeatureUnavailable,
    #[error("invalid generation request: {0}")]
    InvalidRequest(String),
    #[error("model manifest is missing: {0}")]
    ManifestMissing(String),
    #[error("invalid model manifest: {0}")]
    InvalidManifest(String),
    #[error("model file is missing: {0}")]
    ModelMissing(String),
    #[error("model integrity check failed: {0}")]
    Integrity(String),
    #[error("generation was cancelled")]
    Cancelled,
    #[error("embedded inference failed: {0}")]
    Backend(String),
}

#[must_use]
pub fn manifest_path_for(model_path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.manifest.json", model_path.display()))
}

pub fn load_manifest(model_path: &Path) -> Result<ModelManifest, EmbeddedError> {
    let path = manifest_path_for(model_path);
    let bytes = std::fs::read(&path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            EmbeddedError::ManifestMissing(path.display().to_string())
        } else {
            EmbeddedError::InvalidManifest(error.to_string())
        }
    })?;
    serde_json::from_slice(&bytes)
        .map_err(|error| EmbeddedError::InvalidManifest(error.to_string()))
}

pub fn validate_model_package(model_path: &Path) -> Result<ModelManifest, EmbeddedError> {
    let manifest = load_manifest(model_path)?;
    if manifest.format_version != MANIFEST_FORMAT_VERSION {
        return Err(EmbeddedError::InvalidManifest(format!(
            "unsupported format_version {}",
            manifest.format_version
        )));
    }
    if manifest.model_id.trim().is_empty()
        || manifest.license.trim().is_empty()
        || manifest.context_size == 0
        || manifest.max_tokens == 0
    {
        return Err(EmbeddedError::InvalidManifest(
            "model_id, license, context_size and max_tokens must be present".into(),
        ));
    }
    let relative = Path::new(&manifest.file);
    if relative.components().count() != 1
        || !matches!(relative.components().next(), Some(Component::Normal(_)))
    {
        return Err(EmbeddedError::InvalidManifest(
            "model file must be a plain file name".into(),
        ));
    }
    if model_path.file_name() != Some(relative.as_os_str()) {
        return Err(EmbeddedError::InvalidManifest(format!(
            "manifest file {:?} does not match selected model {:?}",
            manifest.file,
            model_path.file_name()
        )));
    }
    let file = File::open(model_path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            EmbeddedError::ModelMissing(model_path.display().to_string())
        } else {
            EmbeddedError::Integrity(error.to_string())
        }
    })?;
    let metadata = file
        .metadata()
        .map_err(|error| EmbeddedError::Integrity(error.to_string()))?;
    if metadata.len() != manifest.size_bytes {
        return Err(EmbeddedError::Integrity(format!(
            "size mismatch: expected {}, found {}",
            manifest.size_bytes,
            metadata.len()
        )));
    }
    let digest = sha256_file(file)?;
    if !manifest.sha256.eq_ignore_ascii_case(&digest) {
        return Err(EmbeddedError::Integrity(format!(
            "sha256 mismatch: expected {}, found {digest}",
            manifest.sha256
        )));
    }
    Ok(manifest)
}

pub fn generate(
    request: &GenerationRequest,
    cancelled: impl FnMut() -> bool,
    on_delta: impl FnMut(&str),
) -> Result<GenerationResult, EmbeddedError> {
    if request.prompt.trim().is_empty() || request.max_tokens == 0 {
        return Err(EmbeddedError::InvalidRequest(
            "prompt and max_tokens must be non-empty".into(),
        ));
    }
    let manifest = validate_model_package(&request.model_path)?;
    if request.max_tokens > manifest.max_tokens {
        return Err(EmbeddedError::InvalidRequest(format!(
            "requested {} tokens, manifest limit is {}",
            request.max_tokens, manifest.max_tokens
        )));
    }
    backend::generate(request, &manifest, cancelled, on_delta)
}

fn sha256_file(mut file: File) -> Result<String, EmbeddedError> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| EmbeddedError::Integrity(error.to_string()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(feature = "embedded-llama")]
mod backend {
    use std::num::NonZeroU32;

    use llama_cpp_2::context::params::LlamaContextParams;
    use llama_cpp_2::llama_backend::LlamaBackend;
    use llama_cpp_2::llama_batch::LlamaBatch;
    use llama_cpp_2::model::LlamaModel;
    use llama_cpp_2::model::params::LlamaModelParams;
    use llama_cpp_2::sampling::LlamaSampler;

    use super::{EmbeddedError, GenerationRequest, GenerationResult, ModelManifest};

    pub(super) fn generate(
        request: &GenerationRequest,
        manifest: &ModelManifest,
        mut cancelled: impl FnMut() -> bool,
        mut on_delta: impl FnMut(&str),
    ) -> Result<GenerationResult, EmbeddedError> {
        let backend =
            LlamaBackend::init().map_err(|error| EmbeddedError::Backend(error.to_string()))?;
        let model =
            LlamaModel::load_from_file(&backend, &request.model_path, &LlamaModelParams::default())
                .map_err(|error| EmbeddedError::Backend(error.to_string()))?;
        let context_size = NonZeroU32::new(manifest.context_size)
            .ok_or_else(|| EmbeddedError::InvalidRequest("context_size must be positive".into()))?;
        let context_params = LlamaContextParams::default().with_n_ctx(Some(context_size));
        let mut context = model
            .new_context(&backend, context_params)
            .map_err(|error| EmbeddedError::Backend(error.to_string()))?;
        let mut tokens = model
            .vocab()
            .tokenize(request.prompt.as_bytes(), true, true);
        if tokens.is_empty() {
            return Err(EmbeddedError::InvalidRequest(
                "prompt produced no tokens".into(),
            ));
        }
        let max_tokens = usize::try_from(request.max_tokens)
            .map_err(|_| EmbeddedError::InvalidRequest("max_tokens is too large".into()))?;
        if tokens.len().saturating_add(max_tokens)
            > usize::try_from(manifest.context_size).unwrap_or(usize::MAX)
        {
            return Err(EmbeddedError::InvalidRequest(
                "prompt plus requested output exceeds manifest context_size".into(),
            ));
        }
        let mut batch_size = tokens.len();
        let mut batch = LlamaBatch::new(batch_size.max(1), 1);
        let last = tokens.len() - 1;
        for (position, token) in tokens.iter().enumerate() {
            batch
                .add(
                    *token,
                    i32::try_from(position)
                        .map_err(|_| EmbeddedError::InvalidRequest("prompt too long".into()))?,
                    &[0],
                    position == last,
                )
                .map_err(|error| EmbeddedError::Backend(error.to_string()))?;
        }
        context
            .decode(&mut batch)
            .map_err(|error| EmbeddedError::Backend(error.to_string()))?;
        let mut sampler =
            LlamaSampler::chain_simple([LlamaSampler::temp(0.2), LlamaSampler::greedy()]);
        let mut generated = String::new();
        let mut generated_tokens = 0_u32;
        let mut position = i32::try_from(tokens.len())
            .map_err(|_| EmbeddedError::InvalidRequest("prompt too long".into()))?;
        let mut finish_reason = "length".to_owned();
        for _ in 0..max_tokens {
            if cancelled() {
                return Err(EmbeddedError::Cancelled);
            }
            let token = sampler.sample(&context, -1);
            sampler.accept(token);
            if model.vocab().is_eog(token) {
                finish_reason = "stop".into();
                break;
            }
            let piece = model.vocab().token_to_piece(token, false, None);
            let delta = String::from_utf8_lossy(&piece);
            generated.push_str(&delta);
            on_delta(&delta);
            generated_tokens = generated_tokens.saturating_add(1);
            batch.clear();
            batch
                .add(token, position, &[0], true)
                .map_err(|error| EmbeddedError::Backend(error.to_string()))?;
            context
                .decode(&mut batch)
                .map_err(|error| EmbeddedError::Backend(error.to_string()))?;
            position = position.saturating_add(1);
        }
        tokens.clear();
        Ok(GenerationResult {
            model_id: manifest.model_id.clone(),
            text: generated,
            generated_tokens,
            finish_reason,
        })
    }
}

#[cfg(not(feature = "embedded-llama"))]
mod backend {
    use super::{EmbeddedError, GenerationRequest, GenerationResult, ModelManifest};

    pub(super) fn generate(
        _request: &GenerationRequest,
        _manifest: &ModelManifest,
        _cancelled: impl FnMut() -> bool,
        _on_delta: impl FnMut(&str),
    ) -> Result<GenerationResult, EmbeddedError> {
        Err(EmbeddedError::FeatureUnavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use tempfile::tempdir;

    fn package(
        contents: &[u8],
        manifest_tamper: impl FnOnce(&mut ModelManifest),
    ) -> (tempfile::TempDir, PathBuf) {
        let directory = tempdir().unwrap();
        let model = directory.path().join("tiny.gguf");
        std::fs::write(&model, contents).unwrap();
        let mut manifest = ModelManifest {
            format_version: MANIFEST_FORMAT_VERSION,
            model_id: "tiny-test".into(),
            file: "tiny.gguf".into(),
            sha256: hex::encode(Sha256::digest(contents)),
            size_bytes: contents.len() as u64,
            license: "MIT".into(),
            context_size: 512,
            max_tokens: 32,
            quantization: Some("test".into()),
        };
        manifest_tamper(&mut manifest);
        std::fs::write(
            manifest_path_for(&model),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        (directory, model)
    }

    #[test]
    fn validates_pinned_manifest_and_file_hash() {
        let (_directory, model) = package(b"not-a-real-model", |_| {});
        let manifest = validate_model_package(&model).unwrap();
        assert_eq!(manifest.model_id, "tiny-test");
    }

    #[test]
    fn rejects_tampered_file_and_unlicensed_manifest() {
        let (directory, model) = package(b"original", |_| {});
        std::fs::write(&model, b"tampered").unwrap();
        assert!(matches!(
            validate_model_package(&model),
            Err(EmbeddedError::Integrity(_))
        ));
        let (_directory2, model2) = package(b"licensed", |manifest| manifest.license.clear());
        assert!(matches!(
            validate_model_package(&model2),
            Err(EmbeddedError::InvalidManifest(_))
        ));
        let _ = directory;
    }

    #[test]
    fn validates_request_before_loading_backend() {
        let (_directory, model) = package(b"fake", |_| {});
        let result = generate(
            &GenerationRequest {
                model_path: model,
                prompt: "hello".into(),
                max_tokens: 64,
            },
            || false,
            |_| {},
        );
        assert!(matches!(result, Err(EmbeddedError::InvalidRequest(_))));
    }
}
