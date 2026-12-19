use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use fs2::FileExt;

#[cfg(feature = "gpui-ui")]
const LOCK_FILE_NAME: &str = "desktop.instance.lock";
#[cfg(feature = "gpui-ui")]
const LOCK_OVERRIDE_ENV: &str = "LAWKB_DESKTOP_INSTANCE_LOCK";

#[derive(Debug)]
pub enum SingleInstanceError {
    AlreadyRunning(PathBuf),
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for SingleInstanceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyRunning(path) => {
                write!(formatter, "another instance owns {}", path.display())
            }
            Self::Io { path, source } => {
                write!(formatter, "{}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for SingleInstanceError {}

#[derive(Debug)]
pub struct SingleInstanceGuard {
    _file: File,
}

impl SingleInstanceGuard {
    #[cfg(feature = "gpui-ui")]
    pub fn acquire_default() -> Result<Self, SingleInstanceError> {
        Self::acquire_at(&default_lock_path())
    }

    fn acquire_at(path: &Path) -> Result<Self, SingleInstanceError> {
        let io_error = |source| SingleInstanceError::Io {
            path: path.to_path_buf(),
            source,
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(io_error)?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)
            .map_err(io_error)?;
        match file.try_lock_exclusive() {
            Ok(()) => {}
            Err(error)
                if error.kind() == io::ErrorKind::WouldBlock
                    || error.raw_os_error() == Some(33) =>
            {
                return Err(SingleInstanceError::AlreadyRunning(path.to_path_buf()));
            }
            Err(error) => return Err(io_error(error)),
        }
        file.set_len(0).map_err(io_error)?;
        writeln!(file, "{}", std::process::id()).map_err(io_error)?;
        file.flush().map_err(io_error)?;
        Ok(Self { _file: file })
    }
}

#[cfg(feature = "gpui-ui")]
fn default_lock_path() -> PathBuf {
    if let Some(path) = std::env::var_os(LOCK_OVERRIDE_ENV).filter(|value| !value.is_empty()) {
        return PathBuf::from(path);
    }
    if cfg!(windows) {
        if let Some(root) = std::env::var_os("LOCALAPPDATA").filter(|value| !value.is_empty()) {
            return PathBuf::from(root).join("lawkb").join(LOCK_FILE_NAME);
        }
        return std::env::temp_dir().join("lawkb").join(LOCK_FILE_NAME);
    }
    if cfg!(target_os = "macos")
        && let Some(home) = std::env::var_os("HOME").filter(|value| !value.is_empty())
    {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("lawkb")
            .join(LOCK_FILE_NAME);
    }
    for variable in ["XDG_RUNTIME_DIR", "XDG_STATE_HOME"] {
        if let Some(root) = std::env::var_os(variable).filter(|value| !value.is_empty()) {
            return PathBuf::from(root).join("lawkb").join(LOCK_FILE_NAME);
        }
    }
    if let Some(home) = std::env::var_os("HOME").filter(|value| !value.is_empty()) {
        return PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("lawkb")
            .join(LOCK_FILE_NAME);
    }
    std::env::temp_dir().join("lawkb").join(LOCK_FILE_NAME)
}

#[cfg(test)]
mod tests {
    use super::SingleInstanceGuard;
    use tempfile::tempdir;

    #[test]
    fn second_instance_is_rejected_until_the_first_guard_drops() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("desktop.instance.lock");
        let first = SingleInstanceGuard::acquire_at(&path).unwrap();
        assert!(matches!(
            SingleInstanceGuard::acquire_at(&path),
            Err(super::SingleInstanceError::AlreadyRunning(_))
        ));
        drop(first);
        SingleInstanceGuard::acquire_at(&path).unwrap();
    }
}
