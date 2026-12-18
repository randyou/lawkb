use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component as PathComponent, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const EMBEDDING_MANIFEST_VERSION: u32 = 1;
pub const EMBEDDING_MANIFEST_FILE: &str = "embedding-pack.json";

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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedEmbeddingPack {
    root: PathBuf,
    manifest: EmbeddingModelManifest,
    fingerprint: String,
}

#[derive(Debug, Error, Eq, PartialEq)]
pub enum EmbeddingPackError {
    #[error("embedding pack file is missing: {0}")]
    Missing(String),
    #[error("invalid embedding pack: {0}")]
    Invalid(String),
    #[error("embedding pack integrity failure: {0}")]
    Integrity(String),
    #[error("embedding pack I/O failure: {0}")]
    Io(String),
}

impl VerifiedEmbeddingPack {
    pub fn load(root: impl AsRef<Path>) -> Result<Self, EmbeddingPackError> {
        let root = root.as_ref();
        let manifest_path = root.join(EMBEDDING_MANIFEST_FILE);
        let bytes = fs::read(&manifest_path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                EmbeddingPackError::Missing(manifest_path.display().to_string())
            } else {
                EmbeddingPackError::Io(error.to_string())
            }
        })?;
        let manifest: EmbeddingModelManifest = serde_json::from_slice(&bytes)
            .map_err(|error| EmbeddingPackError::Invalid(error.to_string()))?;
        validate_manifest(&manifest)?;

        for file in &manifest.files {
            let relative = safe_relative_path(&file.path)?;
            let path = root.join(relative);
            let metadata = fs::symlink_metadata(&path).map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    EmbeddingPackError::Missing(path.display().to_string())
                } else {
                    EmbeddingPackError::Io(error.to_string())
                }
            })?;
            if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
                return Err(EmbeddingPackError::Invalid(format!(
                    "embedding artifact must be a regular file: {}",
                    file.path
                )));
            }
            if metadata.len() != file.size {
                return Err(EmbeddingPackError::Integrity(format!(
                    "{} size is {}, expected {}",
                    file.path,
                    metadata.len(),
                    file.size
                )));
            }
            let actual = sha256_file(&path)?;
            if actual != file.sha256 {
                return Err(EmbeddingPackError::Integrity(format!(
                    "{} hash is {actual}, expected {}",
                    file.path, file.sha256
                )));
            }
        }

        let canonical = serde_json::to_vec(&manifest)
            .map_err(|error| EmbeddingPackError::Invalid(error.to_string()))?;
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

    pub fn artifact_path(&self, index: usize) -> Result<PathBuf, EmbeddingPackError> {
        let file = self
            .manifest
            .files
            .get(index)
            .ok_or_else(|| EmbeddingPackError::Invalid("artifact index out of range".into()))?;
        Ok(self.root.join(safe_relative_path(&file.path)?))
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
}

fn validate_manifest(manifest: &EmbeddingModelManifest) -> Result<(), EmbeddingPackError> {
    if manifest.format_version != EMBEDDING_MANIFEST_VERSION {
        return Err(EmbeddingPackError::Invalid(format!(
            "unsupported format_version {}",
            manifest.format_version
        )));
    }
    if manifest.id.trim().is_empty()
        || manifest.version.trim().is_empty()
        || manifest.runtime.trim().is_empty()
        || manifest.preprocessing.trim().is_empty()
        || manifest.license.trim().is_empty()
    {
        return Err(EmbeddingPackError::Invalid(
            "id, version, runtime, preprocessing, and license are required".into(),
        ));
    }
    if manifest
        .query_prefix
        .as_deref()
        .is_some_and(|prefix| prefix.trim().is_empty())
    {
        return Err(EmbeddingPackError::Invalid(
            "query_prefix must not be blank when present".into(),
        ));
    }
    if manifest.dimension == 0 || manifest.max_input_tokens == 0 {
        return Err(EmbeddingPackError::Invalid(
            "dimension and max_input_tokens must be positive".into(),
        ));
    }
    if manifest.files.is_empty() {
        return Err(EmbeddingPackError::Invalid(
            "embedding pack must contain at least one artifact".into(),
        ));
    }

    let mut paths = HashSet::new();
    for file in &manifest.files {
        if !paths.insert(file.path.as_str()) {
            return Err(EmbeddingPackError::Invalid(format!(
                "duplicate artifact path: {}",
                file.path
            )));
        }
        safe_relative_path(&file.path)?;
        if file.sha256.len() != 64 || !file.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(EmbeddingPackError::Invalid(format!(
                "invalid SHA-256 for {}",
                file.path
            )));
        }
        if file.size == 0 {
            return Err(EmbeddingPackError::Invalid(format!(
                "empty artifact is not allowed: {}",
                file.path
            )));
        }
    }
    Ok(())
}

fn safe_relative_path(value: &str) -> Result<PathBuf, EmbeddingPackError> {
    let path = Path::new(value);
    if value.trim().is_empty() || path.is_absolute() {
        return Err(EmbeddingPackError::Invalid(format!(
            "unsafe artifact path: {value}"
        )));
    }
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            PathComponent::Normal(part) => clean.push(part),
            PathComponent::CurDir
            | PathComponent::ParentDir
            | PathComponent::RootDir
            | PathComponent::Prefix(_) => {
                return Err(EmbeddingPackError::Invalid(format!(
                    "unsafe artifact path: {value}"
                )));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(EmbeddingPackError::Invalid(format!(
            "unsafe artifact path: {value}"
        )));
    }
    Ok(clean)
}

fn sha256_file(path: &Path) -> Result<String, EmbeddingPackError> {
    let mut file = File::open(path).map_err(|error| EmbeddingPackError::Io(error.to_string()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| EmbeddingPackError::Io(error.to_string()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn manifest(file_hash: String, size: u64) -> EmbeddingModelManifest {
        EmbeddingModelManifest {
            format_version: EMBEDDING_MANIFEST_VERSION,
            id: "fixture-multilingual".into(),
            version: "1.0.0".into(),
            dimension: 384,
            max_input_tokens: 512,
            preprocessing: "lowercase-v1".into(),
            query_prefix: None,
            runtime: "onnx-cpu".into(),
            license: "CC-BY-4.0".into(),
            files: vec![EmbeddingModelFile {
                path: "model.onnx".into(),
                sha256: file_hash,
                size,
            }],
        }
    }

    fn write_pack(root: &Path, manifest: &EmbeddingModelManifest) {
        fs::write(
            root.join(EMBEDDING_MANIFEST_FILE),
            serde_json::to_vec(manifest).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn verifies_pack_and_derives_stable_fingerprints() {
        let directory = tempdir().unwrap();
        let bytes = b"fixture model bytes";
        fs::write(directory.path().join("model.onnx"), bytes).unwrap();
        let manifest = manifest(
            hex::encode(Sha256::digest(bytes)),
            u64::try_from(bytes.len()).unwrap(),
        );
        write_pack(directory.path(), &manifest);

        let pack = VerifiedEmbeddingPack::load(directory.path()).unwrap();
        assert_eq!(pack.manifest(), &manifest);
        assert_eq!(
            pack.artifact_path(0).unwrap(),
            directory.path().join("model.onnx")
        );
        assert_eq!(
            pack.embedding_fingerprint(),
            "fixture-multilingual@1.0.0:384:lowercase-v1"
        );
        assert_eq!(pack.fingerprint().len(), 64);
    }

    #[test]
    fn rejects_hash_size_and_traversal_artifacts() {
        let directory = tempdir().unwrap();
        let bytes = b"tampered";
        fs::write(directory.path().join("model.onnx"), bytes).unwrap();
        let size = u64::try_from(bytes.len()).unwrap();

        let mut bad_hash = manifest("0".repeat(64), size);
        write_pack(directory.path(), &bad_hash);
        assert!(matches!(
            VerifiedEmbeddingPack::load(directory.path()),
            Err(EmbeddingPackError::Integrity(_))
        ));

        bad_hash.files[0].sha256 = hex::encode(Sha256::digest(bytes));
        bad_hash.files[0].size += 1;
        write_pack(directory.path(), &bad_hash);
        assert!(matches!(
            VerifiedEmbeddingPack::load(directory.path()),
            Err(EmbeddingPackError::Integrity(_))
        ));

        bad_hash.files[0].size = size;
        bad_hash.files[0].path = "../outside".into();
        write_pack(directory.path(), &bad_hash);
        assert!(matches!(
            VerifiedEmbeddingPack::load(directory.path()),
            Err(EmbeddingPackError::Invalid(_))
        ));
    }
}
