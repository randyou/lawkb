use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use lawkb_engine::retrieval::{EmbeddingError, EmbeddingModel, VerifiedEmbeddingPack};
use lawkb_worker::{WorkerClient, WorkerClientError};

use crate::KbError;

const EMBEDDING_TIMEOUT: Duration = Duration::from_secs(120);
const EMBEDDING_BATCH_SIZE: usize = 32;
const BGE_SMALL_ZH_ID: &str = "BAAI/bge-small-zh-v1.5";
const BGE_SMALL_ZH_PREPROCESSING: &str = "cls-normalized-v1";
// Calibrated on tuning/development queries only; see docs/embedding-model.md.
const BGE_SMALL_ZH_DENSE_EVIDENCE_THRESHOLD: f64 = 0.605;

/// Worker-backed embedding model adapter.
///
/// ONNX Runtime and model weights stay in the managed worker subprocess. The
/// default CLI/desktop binary only links this small serialization adapter.
pub struct WorkerEmbedding {
    worker: Mutex<WorkerClient>,
    pack: VerifiedEmbeddingPack,
    pack_root: PathBuf,
    identity: String,
    tokenizer: String,
    query_prefix: Option<String>,
}

impl WorkerEmbedding {
    pub fn open(pack_root: impl AsRef<Path>) -> Result<Self, KbError> {
        let pack_root = pack_root.as_ref().to_path_buf();
        let pack = VerifiedEmbeddingPack::load(&pack_root).map_err(|error| {
            KbError::EmbeddingUnavailable(format!(
                "embedding pack {} is invalid: {error}",
                pack_root.display()
            ))
        })?;
        let manifest = pack.manifest();
        let pack_prefix = &pack.fingerprint()[..12];
        let identity = format!(
            "{}@{}:{}:{}",
            manifest.id, manifest.version, manifest.runtime, pack_prefix
        );
        let tokenizer_hash = manifest
            .files
            .iter()
            .find(|file| file.path == "tokenizer.json")
            .map_or("missing", |file| file.sha256.as_str());
        let tokenizer = format!(
            "fastembed-tokenizer-json:{}:{}",
            &tokenizer_hash[..tokenizer_hash.len().min(16)],
            manifest.max_input_tokens
        );
        let query_prefix = manifest.query_prefix.clone();
        let worker = WorkerClient::spawn_default().map_err(|error| {
            KbError::EmbeddingUnavailable(format!("could not start the embedding worker: {error}"))
        })?;
        Ok(Self {
            worker: Mutex::new(worker),
            pack,
            pack_root,
            identity,
            tokenizer,
            query_prefix,
        })
    }

    fn embed_chunks(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbeddingError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        if texts.iter().any(|text| text.trim().is_empty()) {
            return Err(EmbeddingError::Unavailable(
                "embedding input must not be empty".into(),
            ));
        }
        let manifest = self.pack.manifest();
        let expected_embedding = self.pack.embedding_fingerprint();
        let mut vectors = Vec::with_capacity(texts.len());
        for chunk in texts.chunks(EMBEDDING_BATCH_SIZE) {
            let result = {
                let mut worker = self.worker.lock().map_err(|_| {
                    EmbeddingError::Unavailable("embedding worker lock poisoned".into())
                })?;
                worker
                    .embed_texts(
                        &self.pack_root,
                        chunk,
                        Some(chunk.len()),
                        EMBEDDING_TIMEOUT,
                        || false,
                    )
                    .map_err(worker_embedding_error)?
            };
            if result.model_id != manifest.id
                || result.embedding_fingerprint != expected_embedding
                || result.pack_fingerprint != self.pack.fingerprint()
                || result.dimension != manifest.dimension
            {
                return Err(EmbeddingError::Unavailable(
                    "worker returned metadata that does not match the verified embedding pack"
                        .into(),
                ));
            }
            if result.vectors.len() != chunk.len()
                || result
                    .vectors
                    .iter()
                    .any(|vector| vector.len() != manifest.dimension)
            {
                return Err(EmbeddingError::Unavailable(
                    "worker returned an unexpected embedding batch shape".into(),
                ));
            }
            vectors.extend(result.vectors);
        }
        Ok(vectors)
    }
}

impl EmbeddingModel for WorkerEmbedding {
    fn id(&self) -> &str {
        &self.identity
    }

    fn dimension(&self) -> usize {
        self.pack.manifest().dimension
    }

    fn embed(&self, _text: &str) -> Vec<f32> {
        panic!("WorkerEmbedding is fallible; callers must use try_embed or try_embed_batch")
    }

    fn try_embed(&self, text: &str) -> Result<Vec<f32>, EmbeddingError> {
        let query = prefixed_query(self.query_prefix.as_deref(), text);
        let mut vectors = self.embed_chunks(&[query])?;
        vectors
            .pop()
            .ok_or_else(|| EmbeddingError::Unavailable("worker returned no embedding".into()))
    }

    fn try_embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, EmbeddingError> {
        self.embed_chunks(texts)
    }

    fn tokenizer_fingerprint(&self) -> String {
        self.tokenizer.clone()
    }

    fn dense_evidence_threshold(&self) -> Option<f64> {
        let manifest = self.pack.manifest();
        dense_evidence_threshold_for(&manifest.id, &manifest.preprocessing)
    }

    fn evidence_policy_model_id(&self) -> Option<&str> {
        Some(&self.pack.manifest().id)
    }
}

fn dense_evidence_threshold_for(id: &str, preprocessing: &str) -> Option<f64> {
    (id == BGE_SMALL_ZH_ID && preprocessing == BGE_SMALL_ZH_PREPROCESSING)
        .then_some(BGE_SMALL_ZH_DENSE_EVIDENCE_THRESHOLD)
}

pub(crate) fn resolve_embedding_pack_path(
    explicit: Option<&Path>,
    environment: Option<&Path>,
    executable: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(path) = explicit {
        return Some(path.to_path_buf());
    }
    if let Some(path) = environment {
        return Some(path.to_path_buf());
    }
    let executable = executable?;
    let directory = executable.parent()?;
    let mut candidates = vec![directory.join("models").join("embedding")];
    if let Some(package_root) = directory.parent() {
        candidates.push(package_root.join("models").join("embedding"));
        // A macOS application bundle keeps code in Contents/MacOS and
        // app-owned resources in Contents/Resources.
        candidates.push(
            package_root
                .join("Resources")
                .join("models")
                .join("embedding"),
        );
    }
    candidates
        .into_iter()
        .find(|candidate| candidate.join("embedding-pack.json").is_file())
}

fn prefixed_query(prefix: Option<&str>, text: &str) -> String {
    prefix.map_or_else(|| text.to_owned(), |value| format!("{value}{text}"))
}

fn worker_embedding_error(error: WorkerClientError) -> EmbeddingError {
    let message = match error {
        WorkerClientError::Timeout(timeout) => {
            format!("embedding worker timed out after {timeout:?}")
        }
        WorkerClientError::Cancelled => "embedding worker request was cancelled".into(),
        other => other.to_string(),
    };
    EmbeddingError::Unavailable(message)
}

#[cfg(test)]
mod tests {
    use super::{dense_evidence_threshold_for, prefixed_query, resolve_embedding_pack_path};
    use std::fs;
    use std::path::Path;
    use tempfile::tempdir;

    #[test]
    fn query_prefix_is_optional_and_prepended() {
        assert_eq!(prefixed_query(None, "劳动合同"), "劳动合同");
        assert_eq!(
            prefixed_query(Some("为检索生成表示："), "劳动合同"),
            "为检索生成表示：劳动合同"
        );
    }

    #[test]
    fn only_the_calibrated_bge_pack_exposes_a_dense_threshold() {
        assert_eq!(
            dense_evidence_threshold_for("BAAI/bge-small-zh-v1.5", "cls-normalized-v1"),
            Some(0.605)
        );
        assert_eq!(
            dense_evidence_threshold_for("other/model", "cls-normalized-v1"),
            None
        );
        assert_eq!(
            dense_evidence_threshold_for("BAAI/bge-small-zh-v1.5", "other"),
            None
        );
    }

    #[test]
    fn explicit_environment_and_packaged_embedding_packs_are_resolved_in_order() {
        let directory = tempdir().unwrap();
        let executable = directory
            .path()
            .join("lawkb-v0.1.0-windows-x64")
            .join("bin")
            .join("lawkb-cli.exe");
        let pack = directory
            .path()
            .join("lawkb-v0.1.0-windows-x64")
            .join("models")
            .join("embedding");
        fs::create_dir_all(&pack).unwrap();
        fs::write(pack.join("embedding-pack.json"), b"{}").unwrap();

        let explicit = Path::new("explicit-pack");
        let environment = Path::new("environment-pack");
        assert_eq!(
            resolve_embedding_pack_path(Some(explicit), Some(environment), Some(&executable)),
            Some(explicit.to_path_buf())
        );
        assert_eq!(
            resolve_embedding_pack_path(None, Some(environment), Some(&executable)),
            Some(environment.to_path_buf())
        );
        assert_eq!(
            resolve_embedding_pack_path(None, None, Some(&executable)),
            Some(pack)
        );
        assert_eq!(
            resolve_embedding_pack_path(None, None, Some(Path::new("standalone/lawkb-cli.exe"))),
            None
        );
        assert_eq!(resolve_embedding_pack_path(None, None, None), None);
    }

    #[test]
    fn packaged_embedding_pack_is_discovered_inside_a_macos_app_bundle() {
        let directory = tempdir().unwrap();
        let contents = directory.path().join("LawKB.app").join("Contents");
        let executable = contents.join("MacOS").join("lawkb-desktop");
        let pack = contents.join("Resources").join("models").join("embedding");
        fs::create_dir_all(&pack).unwrap();
        fs::write(pack.join("embedding-pack.json"), b"{}").unwrap();

        assert_eq!(
            resolve_embedding_pack_path(None, None, Some(&executable)),
            Some(pack)
        );
    }
}
