use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::model::{KbError, Result};

pub(crate) struct StoredObject {
    pub hash: String,
    pub size: u64,
}

pub(crate) fn store_bytes(root: &Path, bytes: &[u8]) -> Result<StoredObject> {
    let hash = hex::encode(Sha256::digest(bytes));
    let directory = root.join("objects").join("sha256").join(&hash[..2]);
    fs::create_dir_all(&directory).map_err(io)?;
    let final_path = directory.join(&hash[2..]);
    if final_path.exists() {
        return Ok(StoredObject {
            hash,
            size: bytes.len() as u64,
        });
    }

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = directory.join(format!(
        ".{}.{}.{}.tmp",
        &hash[2..],
        std::process::id(),
        nonce
    ));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        match fs::rename(&temporary, &final_path) {
            Ok(()) => Ok(()),
            Err(_) if final_path.exists() => {
                let _ = fs::remove_file(&temporary);
                Ok(())
            }
            Err(error) => Err(error),
        }
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(io(error));
    }

    Ok(StoredObject {
        hash,
        size: bytes.len() as u64,
    })
}

pub(crate) fn object_path(root: &Path, hash: &str) -> Result<PathBuf> {
    if hash.len() < 4 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(KbError::CorruptResource(format!(
            "invalid object hash: {hash}"
        )));
    }
    Ok(root
        .join("objects")
        .join("sha256")
        .join(&hash[..2])
        .join(&hash[2..]))
}

pub(crate) fn read_and_verify(root: &Path, expected_hash: &str) -> Result<Vec<u8>> {
    let path = object_path(root, expected_hash)?;
    let bytes = fs::read(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            KbError::MissingResource(format!("object {expected_hash}"))
        } else {
            io(error)
        }
    })?;
    let actual = hex::encode(Sha256::digest(&bytes));
    if actual != expected_hash {
        return Err(KbError::CorruptResource(format!(
            "object {expected_hash} hashes to {actual}"
        )));
    }
    Ok(bytes)
}

pub(crate) fn ensure_writable_directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(io)?;
    let probe = path.join(format!(".write-probe-{}", std::process::id()));
    let result = File::create(&probe).and_then(|file| file.sync_all());
    let _ = fs::remove_file(&probe);
    result.map_err(io)
}

#[allow(clippy::needless_pass_by_value)]
fn io(error: std::io::Error) -> KbError {
    KbError::Storage(error.to_string())
}
