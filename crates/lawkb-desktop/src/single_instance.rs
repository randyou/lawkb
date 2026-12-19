use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use fs2::FileExt;

#[cfg(feature = "gpui-ui")]
const LOCK_FILE_NAME: &str = "desktop.instance.lock";
#[cfg(feature = "gpui-ui")]
const LOCK_OVERRIDE_ENV: &str = "LAWKB_DESKTOP_INSTANCE_LOCK";

#[derive(Debug)]
pub enum SingleInstanceError {
    AlreadyRunning {
        path: PathBuf,
        owner_pid: Option<u32>,
    },
    Io {
        path: PathBuf,
        source: io::Error,
    },
}

impl fmt::Display for SingleInstanceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyRunning { path, .. } => {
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
    owner_file: PathBuf,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.owner_file);
    }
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
        let file = OpenOptions::new()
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
                return Err(SingleInstanceError::AlreadyRunning {
                    path: path.to_path_buf(),
                    owner_pid: read_owner_pid(&owner_file_path(path)),
                });
            }
            Err(error) => return Err(io_error(error)),
        }
        let owner_file = owner_file_path(path);
        fs::write(&owner_file, std::process::id().to_string()).map_err(io_error)?;
        Ok(Self {
            _file: file,
            owner_file,
        })
    }
}

fn owner_file_path(lock_path: &Path) -> PathBuf {
    let mut name = lock_path.as_os_str().to_os_string();
    name.push(".pid");
    PathBuf::from(name)
}

fn read_owner_pid(path: &Path) -> Option<u32> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

#[cfg(feature = "gpui-ui")]
pub fn activate_existing_window(owner_pid: Option<u32>) -> bool {
    activate_pid(owner_pid)
}

#[cfg(all(feature = "gpui-ui", windows))]
fn activate_pid(owner_pid: Option<u32>) -> bool {
    windows_activation::activate(owner_pid)
}

#[cfg(all(feature = "gpui-ui", not(windows)))]
fn activate_pid(_owner_pid: Option<u32>) -> bool {
    false
}

#[cfg(all(windows, feature = "gpui-ui"))]
#[allow(unsafe_code)]
mod windows_activation {
    use std::ffi::c_void;

    type Hwnd = *mut c_void;
    type EnumWindowsCallback = unsafe extern "system" fn(Hwnd, isize) -> i32;

    const SW_RESTORE: i32 = 9;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_SHOWWINDOW: u32 = 0x0040;

    unsafe extern "system" {
        fn EnumWindows(callback: EnumWindowsCallback, parameter: isize) -> i32;
        fn GetWindowThreadProcessId(window: Hwnd, process_id: *mut u32) -> u32;
        fn IsWindowVisible(window: Hwnd) -> i32;
        fn ShowWindow(window: Hwnd, command: i32) -> i32;
        fn BringWindowToTop(window: Hwnd) -> i32;
        fn SetForegroundWindow(window: Hwnd) -> i32;
        fn SetWindowPos(
            window: Hwnd,
            insert_after: Hwnd,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            flags: u32,
        ) -> i32;
        fn AllowSetForegroundWindow(process_id: u32) -> i32;
    }

    struct OwnerWindow {
        process_id: u32,
        window: Option<Hwnd>,
    }

    unsafe extern "system" fn find_owner_window(window: Hwnd, parameter: isize) -> i32 {
        let search = unsafe { &mut *(parameter as *mut OwnerWindow) };
        let mut process_id = 0;
        unsafe { GetWindowThreadProcessId(window, &raw mut process_id) };
        if process_id == search.process_id && unsafe { IsWindowVisible(window) } != 0 {
            search.window = Some(window);
            return 0;
        }
        1
    }

    pub(super) fn activate(owner_pid: Option<u32>) -> bool {
        let Some(process_id) = owner_pid else {
            return false;
        };
        let mut search = OwnerWindow {
            process_id,
            window: None,
        };
        unsafe {
            EnumWindows(
                find_owner_window,
                (&raw mut search).cast::<c_void>() as isize,
            );
        }
        let Some(window) = search.window else {
            return false;
        };
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
        unsafe {
            // The newly launched process can pass foreground permission to the
            // already-running owner. The topmost/non-topmost pair raises the
            // existing window without leaving it permanently pinned.
            let _ = AllowSetForegroundWindow(process_id);
            let _ = ShowWindow(window, SW_RESTORE);
            let _ = SetWindowPos(window, usize::MAX as Hwnd, 0, 0, 0, 0, flags);
            let _ = SetWindowPos(window, (usize::MAX - 1) as Hwnd, 0, 0, 0, 0, flags);
            let _ = BringWindowToTop(window);
            let _ = SetForegroundWindow(window);
        }
        true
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
            Err(super::SingleInstanceError::AlreadyRunning { owner_pid, .. })
                if owner_pid == Some(std::process::id())
        ));
        drop(first);
        SingleInstanceGuard::acquire_at(&path).unwrap();
    }
}
