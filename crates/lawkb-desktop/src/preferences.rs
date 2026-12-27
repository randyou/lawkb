//! Per-user files owned by the desktop worker. Never load them from the CLI.
#![cfg_attr(not(feature = "gpui-ui"), allow(dead_code))]
use lawkb_app::tuning::{Preset, Settings};
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const PREFS: &str = "desktop.preferences.json";
const UNDO: &str = "tuning.undo.json";
const TUNING: &str = "tuning.user.json";
const MAX_BYTES: u64 = 1024 * 1024;

/// Visual/accessibility settings are separate from workspace and tuning files.
pub struct UiPreferenceFile {
    file: Snapshot,
    value: crate::settings::UiPreferences,
}
impl UiPreferenceFile {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let file = Snapshot::load(dir.join("desktop.ui.json"))?;
        let value = match file.bytes.as_ref() {
            Some(bytes) => serde_json::from_slice::<crate::settings::UiPreferences>(bytes)?,
            None => crate::settings::UiPreferences::default(),
        };
        if !value.valid() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self { file, value })
    }
    pub fn value(&self) -> &crate::settings::UiPreferences {
        &self.value
    }
    pub fn save(&mut self, value: &crate::settings::UiPreferences) -> io::Result<()> {
        if !value.valid() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.file.save(serde_json::to_vec_pretty(value)?)?;
        self.value = value.clone();
        Ok(())
    }
}
/// Model connection metadata only. Credentials and consent are not serializable here.
pub struct ModelPreferenceFile {
    file: Snapshot,
    value: crate::settings::ModelPreferences,
}
impl ModelPreferenceFile {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let file = Snapshot::load(dir.join("desktop.model.json"))?;
        let value = match file.bytes.as_ref() {
            Some(bytes) => serde_json::from_slice::<crate::settings::ModelPreferences>(bytes)?,
            None => crate::settings::ModelPreferences::default(),
        };
        value.validate().map_err(invalid)?;
        Ok(Self { file, value })
    }
    pub fn value(&self) -> &crate::settings::ModelPreferences {
        &self.value
    }
    pub fn save(&mut self, value: &crate::settings::ModelPreferences) -> io::Result<()> {
        value.validate().map_err(invalid)?;
        self.file.save(serde_json::to_vec_pretty(value)?)?;
        self.value = value.clone();
        Ok(())
    }
}
/// Opt-in archive under the specific workspace. Existence of a valid
/// archive is the opt-in marker. No file is created on first open.
pub struct HistoryFile {
    file: Snapshot,
}
impl HistoryFile {
    pub fn load(workspace: &Path) -> io::Result<(Self, Option<crate::chat::ChatArchive>)> {
        let file = Snapshot::load(workspace.join(".lawkb-desktop").join("history.json"))?;
        let archive = file
            .bytes
            .as_ref()
            .map(|bytes| {
                serde_json::from_slice::<crate::chat::ChatArchive>(bytes).map_err(io::Error::other)
            })
            .transpose()?;
        if archive.as_ref().is_some_and(|data| !data.validate()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok((Self { file }, archive))
    }
    pub fn enabled(&self) -> bool {
        self.file.bytes.is_some()
    }
    pub fn save(&mut self, archive: &crate::chat::ChatArchive) -> io::Result<()> {
        if !archive.validate() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.file.save(serde_json::to_vec(archive)?)
    }
    pub fn clear(&mut self) -> io::Result<()> {
        if !self.enabled() {
            return Ok(());
        }
        let _lock = self.file.lock()?;
        self.file.check()?;
        fs::remove_file(&self.file.path)?;
        self.file.bytes = None;
        Ok(())
    }
}

fn directory(os: &str, get: impl Fn(&str) -> Option<PathBuf>) -> io::Result<PathBuf> {
    let absolute = |key: &str| get(key).filter(|p| p.is_absolute());
    let dir = match os {
        "windows" => absolute("APPDATA").map(|p| p.join("LawKB")),
        "macos" => absolute("HOME").map(|p| p.join("Library/Application Support/LawKB")),
        _ => absolute("XDG_CONFIG_HOME")
            .or_else(|| absolute("HOME").map(|p| p.join(".config")))
            .map(|p| p.join("lawkb")),
    };
    dir.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "没有可用的用户配置目录"))
}

pub fn user_directory() -> io::Result<PathBuf> {
    #[cfg(feature = "driver")]
    if let Some(path) = env::var_os("LAWKB_DRIVER_CONFIG_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return Ok(path);
    }
    directory(env::consts::OS, |key| env::var_os(key).map(PathBuf::from))
}

struct Snapshot {
    path: PathBuf,
    bytes: Option<Vec<u8>>,
}

impl Snapshot {
    fn load(path: PathBuf) -> io::Result<Self> {
        let bytes = match File::open(&path) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 > MAX_BYTES {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                Some(bytes)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(Self { path, bytes })
    }
    fn save(&mut self, bytes: Vec<u8>) -> io::Result<()> {
        self.replace(bytes, File::sync_all)
    }
    fn lock(&self) -> io::Result<File> {
        let dir = self.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join(".settings.lock"))?;
        fs2::FileExt::try_lock_exclusive(&lock)?;
        Ok(lock)
    }
    fn check(&self) -> io::Result<()> {
        if Self::load(self.path.clone())?.bytes != self.bytes {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "配置已被其他程序修改",
            ));
        }
        Ok(())
    }
    fn replace(
        &mut self,
        bytes: Vec<u8>,
        flush: impl FnOnce(&File) -> io::Result<()>,
    ) -> io::Result<()> {
        let _lock = self.lock()?;
        self.replace_locked(bytes, flush)
    }
    fn replace_locked(
        &mut self,
        bytes: Vec<u8>,
        flush: impl FnOnce(&File) -> io::Result<()>,
    ) -> io::Result<()> {
        if bytes.len() as u64 > MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let dir = self.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let mut tmp = NamedTempFile::new_in(dir)?;
        tmp.write_all(&bytes)?;
        flush(tmp.as_file())?;
        self.check()?;
        if self.bytes.as_ref() != Some(&bytes) {
            tmp.persist(&self.path).map_err(|err| err.error)?;
            self.bytes = Some(bytes);
        }
        Ok(())
    }
    // Both paths are in the same directory. A single rename commits the
    // transition, so a crash cannot leave an intermediate empty document.
    fn transfer_to(&mut self, destination: &mut Self) -> io::Result<()> {
        let _lock = self.lock()?;
        self.check()?;
        destination.check()?;
        fs::rename(&self.path, &destination.path)?;
        destination.bytes = self.bytes.take();
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    schema_version: u32,
    workspace: Option<PathBuf>,
}
pub struct DesktopPreferences {
    file: Snapshot,
    values: Preferences,
}
impl DesktopPreferences {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let file = Snapshot::load(dir.join(PREFS))?;
        let values = match &file.bytes {
            None => Preferences {
                schema_version: 1,
                workspace: None,
            },
            Some(bytes) => {
                if bytes
                    .iter()
                    .find(|b| !b.is_ascii_whitespace())
                    .is_none_or(|b| *b != b'{')
                {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let value: Preferences = serde_json::from_slice(bytes)?;
                if value.schema_version != 1
                    || value.workspace.as_ref().is_some_and(|p| !p.is_absolute())
                {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                value
            }
        };
        Ok(Self { file, values })
    }
    pub fn workspace(&self) -> Option<&Path> {
        self.values.workspace.as_deref()
    }
    pub fn remember(&mut self, path: &Path) -> io::Result<()> {
        let values = Preferences {
            schema_version: 1,
            workspace: Some(std::path::absolute(path)?),
        };
        self.file.save(serde_json::to_vec_pretty(&values)?)?;
        self.values = values;
        Ok(())
    }
}

// The settings editor will own this snapshot. Loading or saving never changes
// the policy of an in-flight request.
#[allow(dead_code)]
pub struct TuningFile {
    undo: Snapshot,
    file: Snapshot,
    preset: Preset,
    effective: Settings,
}
#[allow(dead_code)]
impl TuningFile {
    /// Read only the committed file when dispatching a request. Never consult
    /// the pending undo file or reuse a previous workspace's base policy.
    pub fn request<'a>(
        dir: &Path,
        app: &'a lawkb_app::KbApp,
        limit: Option<usize>,
    ) -> io::Result<lawkb_app::tuning::RequestSnapshot<'a>> {
        let file = Snapshot::load(dir.join(TUNING))?;
        let delta = file
            .bytes
            .as_deref()
            .map(std::str::from_utf8)
            .transpose()
            .map_err(io::Error::other)?;
        app.desktop_request(delta, limit).map_err(invalid)
    }

    fn snapshots(dir: &Path) -> io::Result<(Snapshot, Snapshot)> {
        let file = Snapshot::load(dir.join(TUNING))?;
        let undo = Snapshot::load(dir.join(UNDO))?;
        // Detect a concurrent rename between reading the two paths.
        file.check()?;
        Ok((file, undo))
    }

    pub fn load(dir: &Path, preset: Preset) -> io::Result<Self> {
        let (file, undo) = Self::snapshots(dir)?;
        let effective = match &file.bytes {
            None => preset.defaults().clone(),
            Some(bytes) => decode(&preset, bytes)?,
        };
        Ok(Self {
            undo,
            file,
            preset,
            effective,
        })
    }

    pub fn preset(&self) -> &Preset {
        &self.preset
    }

    pub fn effective(&self) -> &Settings {
        &self.effective
    }

    pub fn can_undo(&self) -> bool {
        self.file.bytes.is_none() && self.undo.bytes.is_some()
    }

    pub fn reset(&mut self) -> io::Result<()> {
        if self.file.bytes.is_none() {
            // Never replace a pending undo with a second reset.
            self.file.check()?;
            return self.undo.check();
        }
        self.file.transfer_to(&mut self.undo)?;
        self.effective = self.preset.defaults().clone();
        Ok(())
    }

    pub fn undo_reset(&mut self) -> io::Result<()> {
        if !self.can_undo() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "没有可撤销的调优还原",
            ));
        }
        let bytes = self.undo.bytes.as_deref().ok_or(io::ErrorKind::NotFound)?;
        let previous = decode(&self.preset, bytes)?;
        self.undo.transfer_to(&mut self.file)?;
        self.effective = previous;
        Ok(())
    }

    pub fn preview_migration(
        dir: &Path,
        preset: Preset,
        version: u32,
        renames: &[(&str, &str)],
    ) -> io::Result<PendingMigration> {
        let (file, undo) = Self::snapshots(dir)?;
        let bytes = file.bytes.as_deref().ok_or(io::ErrorKind::NotFound)?;
        let migrated = preset
            .migrate(
                std::str::from_utf8(bytes).map_err(io::Error::other)?,
                version,
                renames,
            )
            .map_err(invalid)?;
        let effective = decode(&preset, migrated.as_bytes())?;
        Ok(PendingMigration(Self {
            undo,
            file,
            preset,
            effective,
        }))
    }

    pub fn save(&mut self, json: &str) -> io::Result<()> {
        let next = decode(&self.preset, json.as_bytes())?;
        self.save_settings(&next)?;
        self.effective = next;
        Ok(())
    }

    fn save_settings(&mut self, next: &Settings) -> io::Result<()> {
        let current = serde_json::to_value(next)?;
        let mut overrides = serde_json::Map::new();
        for f in self.preset.fields() {
            let value = current.pointer(&f.path).ok_or(io::ErrorKind::InvalidData)?;
            if value != &f.preset {
                overrides.insert(f.path, value.clone());
            }
        }
        let doc = serde_json::json!({
            "schema_version":next.schema_version,
            "base_policy_id":next.evidence.id,
            "overrides":overrides,
        });
        let _lock = self.file.lock()?;
        self.undo.check()?;
        self.file
            .replace_locked(serde_json::to_vec_pretty(&doc)?, File::sync_all)?;
        // The active file always wins, even if cleanup is interrupted.
        if self.undo.bytes.is_some() && fs::remove_file(&self.undo.path).is_ok() {
            self.undo.bytes = None;
        }
        Ok(())
    }
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn decode(preset: &Preset, bytes: &[u8]) -> io::Result<Settings> {
    preset
        .apply(std::str::from_utf8(bytes).map_err(io::Error::other)?)
        .map_err(invalid)
}

#[allow(dead_code)]
pub struct PendingMigration(TuningFile);

#[allow(dead_code)]
impl PendingMigration {
    pub fn preview(&self) -> &Settings {
        self.0.effective()
    }
    pub fn commit(mut self) -> io::Result<TuningFile> {
        let next = self.0.effective.clone();
        self.0.save_settings(&next)?;
        Ok(self.0)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn connection_metadata_persists_without_secret_or_consent() {
        let dir = tempfile::tempdir().unwrap();
        let mut file = ModelPreferenceFile::load(dir.path()).unwrap();
        assert!(!dir.path().join("desktop.model.json").exists());
        let value = crate::settings::ModelPreferences {
            endpoint: "http://127.0.0.1:1234/v1".into(),
            model: "test".into(),
            api_key_env: "CUSTOM_KEY_NAME".into(),
            ..file.value().clone()
        };
        file.save(&value).unwrap();
        assert_eq!(
            ModelPreferenceFile::load(dir.path()).unwrap().value(),
            &value
        );
        let invalid = crate::settings::ModelPreferences {
            api_key_env: "secret-not-variable".into(),
            ..value.clone()
        };
        assert!(file.save(&invalid).is_err());
        let stored = fs::read_to_string(dir.path().join("desktop.model.json")).unwrap();
        assert!(
            !stored.contains("secret-not-variable")
                && !stored.contains("consent")
                && !stored.contains("api_key\"")
        );
        assert!(!dir.path().join(PREFS).exists() && !dir.path().join(TUNING).exists());
    }

    #[test]
    fn ui_preferences_are_atomic_and_do_not_touch_workspace_or_tuning() {
        let d = tempfile::tempdir().unwrap();
        let mut file = UiPreferenceFile::load(d.path()).unwrap();
        assert_eq!(file.value().zoom_percent, 100);
        assert!(!d.path().join("desktop.ui.json").exists());
        let mut stale = UiPreferenceFile::load(d.path()).unwrap();
        let p = crate::settings::UiPreferences {
            zoom_percent: 200,
            ..file.value().clone()
        };
        file.save(&p).unwrap();
        assert_eq!(UiPreferenceFile::load(d.path()).unwrap().value(), &p);
        assert!(
            stale
                .save(&crate::settings::UiPreferences::default())
                .is_err()
        );
        assert!(!d.path().join(PREFS).exists() && !d.path().join(TUNING).exists());
    }

    #[test]
    fn history_is_opt_in_isolated_atomic_and_clearable() {
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("a");
        let b = root.path().join("b");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        let (mut history, archive) = HistoryFile::load(&a).unwrap();
        assert!(archive.is_none() && !history.enabled());
        assert!(!a.join(".lawkb-desktop").exists());
        let mut book = crate::chat::ChatBook::<()>::default();
        book.record_question("alpha private question".into());
        history.save(&book.archive()).unwrap();
        let (mut stale, saved) = HistoryFile::load(&a).unwrap();
        assert_eq!(saved.unwrap(), book.archive());
        assert!(HistoryFile::load(&b).unwrap().1.is_none());
        book.record_question("second".into());
        history.save(&book.archive()).unwrap();
        assert!(stale.clear().is_err());
        history.clear().unwrap();
        assert!(HistoryFile::load(&a).unwrap().1.is_none());
        assert!(b.read_dir().unwrap().next().is_none());
    }

    #[test]
    fn platform_directories_are_separate_and_absolute() {
        let root = tempdir().unwrap();
        let home = root.path();
        let env = |key: &str| Some(home.join(key));
        for (os, suffix) in [
            ("windows", "APPDATA/LawKB"),
            ("macos", "HOME/Library/Application Support/LawKB"),
            ("linux", "XDG_CONFIG_HOME/lawkb"),
        ] {
            let dir = directory(os, env).unwrap();
            assert_eq!(dir, home.join(suffix));
            let path = home.join("测试 目录");
            DesktopPreferences::load(&dir)
                .unwrap()
                .remember(&path)
                .unwrap();
            assert_eq!(
                DesktopPreferences::load(&dir).unwrap().workspace(),
                Some(path.as_path())
            );
        }
        assert_eq!(
            directory("linux", |key| Some(if key == "HOME" {
                home.into()
            } else {
                "relative".into()
            }))
            .unwrap(),
            home.join(".config/lawkb")
        );
        assert!(directory("windows", |_| None).is_err());
    }

    #[test]
    fn conflicting_writes_and_flush_failure_keep_both_snapshots() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let mut first = DesktopPreferences::load(root).unwrap();
        let mut stale = DesktopPreferences::load(root).unwrap();
        first.remember(&root.join("first")).unwrap();
        assert!(stale.remember(&root.join("stale")).is_err());
        assert!(stale.workspace().is_none());
        let mut second = DesktopPreferences::load(root).unwrap();
        second.remember(&root.join("second")).unwrap();
        assert!(first.remember(&root.join("third")).is_err());
        assert_eq!(first.workspace(), Some(root.join("first").as_path()));
        let old = second.file.bytes.clone();
        assert!(
            second
                .file
                .replace(vec![1], |_| Err(io::Error::other("disk full")))
                .is_err()
        );
        assert_eq!(old, second.file.bytes);
        assert_eq!(fs::read(root.join(PREFS)).unwrap(), old.unwrap());
    }

    #[test]
    fn damaged_or_newer_files_are_never_silently_replaced() {
        let root = tempdir().unwrap();
        let path = root.path().join(PREFS);
        for bad in [
            "{",
            r#"{"schema_version":2}"#,
            r#"{"schema_version":1,"workspace":"relative"}"#,
            r#"{"schema_version":1,"secret":"test"}"#,
        ] {
            fs::write(&path, bad).unwrap();
            assert!(DesktopPreferences::load(root.path()).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), bad);
        }
    }

    #[test]
    fn tuning_keeps_only_valid_differences_and_never_touches_workspace() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        DesktopPreferences::load(root)
            .unwrap()
            .remember(root)
            .unwrap();
        let before = fs::read(root.join(PREFS)).unwrap();
        let open = || TuningFile::load(root, Preset::load(None).unwrap());
        let mut tuning = open().unwrap();
        let mut doc = serde_json::json!({"schema_version":1,"base_policy_id":tuning.effective().evidence.id,
 "overrides":{"/search/result_limit":12,"/search/evidence_limit":6}});
        tuning.save(&doc.to_string()).unwrap();
        let path = root.join(TUNING);
        let saved = fs::read(&path).unwrap();
        let on_disk: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(
            on_disk["overrides"],
            serde_json::json!({"/search/result_limit":12})
        );
        assert_eq!(open().unwrap().effective().search.result_limit, 12);
        doc["overrides"]["/search/result_limit"] = 1.into();
        assert!(tuning.save(&doc.to_string()).is_err());
        assert_eq!(tuning.effective().search.result_limit, 12);
        assert_eq!(fs::read(&path).unwrap(), saved);
        fs::write(&path, "{").unwrap();
        assert!(open().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{");
        assert_eq!(fs::read(root.join(PREFS)).unwrap(), before);
    }

    fn open_tuning(dir: &Path) -> TuningFile {
        TuningFile::load(dir, Preset::load(None).unwrap()).unwrap()
    }
    fn config(t: &TuningFile, limit: usize) -> String {
        serde_json::json!({
            "schema_version":1,
            "base_policy_id": t.effective().evidence.id,
            "overrides":{"/search/result_limit":limit},
        })
        .to_string()
    }

    #[test]
    fn reset_survives_process_restart_and_leaves_other_files_untouched() {
        // Re-enter this exact test in a fresh process, with a fresh preset.
        const CHILD: &str = "LAWKB_TEST_UNDO_CHILD";
        if let Some(directory) = env::var_os(CHILD) {
            let root = PathBuf::from(directory);
            let mut t = open_tuning(&root);
            assert_eq!(t.effective(), t.preset.defaults());
            assert!(t.can_undo());
            t.reset().unwrap();
            assert!(t.save(&config(&t, 1)).is_err());
            t.undo_reset().unwrap();
            assert_eq!(t.effective().search.result_limit, 17);
            assert!(!t.can_undo());
            return;
        }
        let dir = tempdir().unwrap();
        let root = dir.path();
        let workspace = root.join("资料库");
        DesktopPreferences::load(root)
            .unwrap()
            .remember(&workspace)
            .unwrap();
        let prefs = fs::read(root.join(PREFS)).unwrap();
        let mut t = open_tuning(root);
        t.save(&config(&t, 17)).unwrap();
        let original = fs::read(root.join(TUNING)).unwrap();
        t.reset().unwrap();
        assert!(!root.join(TUNING).exists());
        assert_eq!(fs::read(root.join(UNDO)).unwrap(), original);
        drop(t);
        let status=std::process::Command::new(env::current_exe().unwrap())
            .args(["--exact","preferences::tests::reset_survives_process_restart_and_leaves_other_files_untouched"])
            .env(CHILD,root).status().unwrap();
        assert!(status.success());
        assert_eq!(fs::read(root.join(TUNING)).unwrap(), original);
        assert!(!root.join(UNDO).exists());
        assert_eq!(fs::read(root.join(PREFS)).unwrap(), prefs);
        assert!(!workspace.exists());
    }

    #[test]
    fn successful_save_expires_undo_but_failed_write_does_not() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let mut t = open_tuning(root);
        t.save(&config(&t, 17)).unwrap();
        let mut stale = open_tuning(root);
        t.reset().unwrap();
        assert!(stale.reset().is_err());
        assert_eq!(stale.effective().search.result_limit, 17);
        let lock = t.file.lock().unwrap();
        assert!(t.save(&config(&t, 25)).is_err());
        drop(lock);
        assert!(t.can_undo());
        let mut stale_undo = open_tuning(root);
        t.save(&config(&t, 25)).unwrap();
        assert!(stale_undo.undo_reset().is_err());
        assert!(!t.can_undo());
        let mut t = open_tuning(root);
        assert!(t.undo_reset().is_err());
        assert_eq!(t.effective().search.result_limit, 25);
        assert!(!root.join(UNDO).exists());
    }

    #[test]
    fn damaged_undo_never_becomes_active() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let mut t = open_tuning(root);
        t.save(&config(&t, 17)).unwrap();
        t.reset().unwrap();
        fs::write(root.join(UNDO), "{").unwrap();
        assert!(t.undo_reset().is_err());
        assert!(t.save(&config(&t, 14)).is_err());
        let mut reopened = open_tuning(root);
        assert!(reopened.undo_reset().is_err());
        assert_eq!(reopened.effective(), reopened.preset.defaults());
        assert!(!root.join(TUNING).exists());
        assert_eq!(fs::read(root.join(UNDO)).unwrap(), b"{");
    }

    #[test]
    fn restart_revalidates_undo_against_current_policy_and_ignores_superseded_backup() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let mut t = open_tuning(root);
        let policy = root.join("explicit.json");
        fs::write(
            &policy,
            serde_json::to_vec(&t.effective().evidence).unwrap(),
        )
        .unwrap();
        let old = serde_json::json!({
            "schema_version":1,
            "base_policy_id":t.effective().evidence.id,
            "overrides":{"/evidence/dense/semantic_only_margin":0.04}
        })
        .to_string();
        fs::write(root.join(UNDO), &old).unwrap();
        let mut locked = TuningFile::load(root, Preset::load(Some(&policy)).unwrap()).unwrap();
        assert!(locked.undo_reset().is_err());
        assert!(!root.join(TUNING).exists());
        assert_eq!(fs::read_to_string(root.join(UNDO)).unwrap(), old);
        // Simulate process termination between committing the active file
        // and removing the old backup.
        fs::write(root.join(TUNING), config(&t, 24)).unwrap();
        t = open_tuning(root);
        assert_eq!(t.effective().search.result_limit, 24);
        assert!(!t.can_undo());
        assert!(t.undo_reset().is_err());
        t.reset().unwrap();
        t.undo_reset().unwrap();
        assert_eq!(t.effective().search.result_limit, 24);
    }

    #[test]
    fn dispatch_freezes_settings_across_save_reset_and_undo() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let app = lawkb_app::KbApp::open(root.join("workspace")).unwrap();
        let mut file = TuningFile::load(root, app.desktop_preset()).unwrap();
        let request = || TuningFile::request(root, &app, None).unwrap();
        let original = request();
        file.save(&config(&file, 22)).unwrap();
        let changed = request();
        assert_eq!(changed.info().result_limit, 22);
        assert_eq!(original.info().result_limit, 10);
        assert_ne!(original.info().fingerprint, changed.info().fingerprint);
        file.reset().unwrap();
        assert_eq!(request().info(), original.info());
        file.undo_reset().unwrap();
        assert_eq!(request().info(), changed.info());
        fs::write(root.join(TUNING), "{").unwrap();
        assert!(TuningFile::request(root, &app, None).is_err());
        assert_eq!(changed.info().result_limit, 22);
    }
    #[test]
    fn migration_is_explicit_and_checks_the_original_before_commit() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let path = root.join(TUNING);
        // Synthetic predecessor: no desktop tuning format shipped before v1.
        let old = serde_json::json!({
            "schema_version":0,"base_policy_id":open_tuning(root).effective().evidence.id,
            "overrides":{"/search/limit":18}
        })
        .to_string();
        fs::write(&path, &old).unwrap();
        let preview = || {
            TuningFile::preview_migration(
                root,
                Preset::load(None).unwrap(),
                0,
                &[("/search/limit", "/search/result_limit")],
            )
        };
        assert!(TuningFile::load(root, Preset::load(None).unwrap()).is_err());
        let pending = preview().unwrap();
        assert_eq!(pending.preview().search.result_limit, 18);
        assert_eq!(fs::read_to_string(&path).unwrap(), old);
        let conflict = old.replace("18", r#"18,"/search/result_limit":20"#);
        fs::write(&path, &conflict).unwrap();
        assert!(pending.commit().is_err());
        assert!(preview().err().unwrap().to_string().contains("冲突"));
        assert_eq!(fs::read_to_string(&path).unwrap(), conflict);
        fs::write(&path, &old).unwrap();
        preview().unwrap().commit().unwrap();
        assert_eq!(open_tuning(root).effective().search.result_limit, 18);
        assert!(preview().is_err());
    }
}
