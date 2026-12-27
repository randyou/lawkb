use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use lawkb_engine::{EvidencePolicy, KbError, Result};

const POLICY_ENV: &str = "LAWKB_EVIDENCE_POLICY";
const POLICY_FILE_NAME: &str = "evidence-policy.json";
const MAX_POLICY_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EvidencePolicyOrigin {
    Embedded,
    File(PathBuf),
}

impl EvidencePolicyOrigin {
    pub(crate) fn override_notice(&self, policy: &EvidencePolicy) -> Option<String> {
        let Self::File(path) = self else {
            return None;
        };
        let rendered = path.to_string_lossy();
        let source = rendered.strip_prefix(r"\\?\").unwrap_or(&rendered);
        Some(format!(
            "evidence policy override: {} sha256:{} source={}",
            policy.id,
            policy.fingerprint(),
            source
        ))
    }
}

#[derive(Clone, Debug)]
pub(crate) struct LoadedEvidencePolicy {
    pub(crate) policy: EvidencePolicy,
    pub(crate) locked: bool,
    pub(crate) origin: EvidencePolicyOrigin,
}

pub(crate) fn resolve_evidence_policy(explicit: Option<&Path>) -> Result<LoadedEvidencePolicy> {
    let environment = env::var_os(POLICY_ENV)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let executable = env::current_exe().ok();
    resolve_evidence_policy_from(explicit, environment.as_deref(), executable.as_deref())
}

fn resolve_evidence_policy_from(
    explicit: Option<&Path>,
    environment: Option<&Path>,
    executable: Option<&Path>,
) -> Result<LoadedEvidencePolicy> {
    if let Some(path) = explicit {
        return load_policy(path, true);
    }
    if let Some(path) = environment {
        return load_policy(path, true);
    }
    if let Some(executable) = executable {
        for candidate in app_policy_candidates(executable) {
            if candidate.exists() {
                return load_policy(&candidate, false);
            }
        }
    }
    Ok(LoadedEvidencePolicy {
        policy: EvidencePolicy::compiled_default().clone(),
        locked: false,
        origin: EvidencePolicyOrigin::Embedded,
    })
}

fn app_policy_candidates(executable: &Path) -> Vec<PathBuf> {
    let Some(directory) = executable.parent() else {
        return Vec::new();
    };
    let mut candidates = vec![directory.join(POLICY_FILE_NAME)];
    if let Some(package_root) = directory.parent() {
        candidates.push(package_root.join("config").join(POLICY_FILE_NAME));
        // A macOS application bundle keeps code in Contents/MacOS and
        // app-owned resources in Contents/Resources.
        candidates.push(
            package_root
                .join("Resources")
                .join("config")
                .join(POLICY_FILE_NAME),
        );
    }
    candidates
}

fn load_policy(path: &Path, locked: bool) -> Result<LoadedEvidencePolicy> {
    let metadata = fs::metadata(path).map_err(|error| {
        KbError::InvalidInput(format!(
            "cannot read evidence policy {}: {error}",
            path.display()
        ))
    })?;
    if !metadata.is_file() {
        return Err(KbError::InvalidInput(format!(
            "evidence policy is not a regular file: {}",
            path.display()
        )));
    }
    if metadata.len() > MAX_POLICY_BYTES {
        return Err(KbError::InvalidInput(format!(
            "evidence policy exceeds {MAX_POLICY_BYTES} bytes: {}",
            path.display()
        )));
    }
    let bytes = fs::read(path).map_err(|error| {
        KbError::InvalidInput(format!(
            "cannot read evidence policy {}: {error}",
            path.display()
        ))
    })?;
    let json = String::from_utf8(bytes).map_err(|error| {
        KbError::InvalidInput(format!(
            "evidence policy is not UTF-8 JSON {}: {error}",
            path.display()
        ))
    })?;
    let policy = EvidencePolicy::from_json_str(&json).map_err(|error| {
        KbError::InvalidInput(format!(
            "invalid evidence policy {}: {error}",
            path.display()
        ))
    })?;
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Ok(LoadedEvidencePolicy {
        policy,
        locked,
        origin: EvidencePolicyOrigin::File(canonical),
    })
}

#[cfg(test)]
mod tests {
    use super::{EvidencePolicyOrigin, POLICY_FILE_NAME, resolve_evidence_policy_from};
    use lawkb_engine::EvidencePolicy;
    use std::fs;
    use std::path::Path;
    use tempfile::tempdir;

    fn write_policy(path: &Path, policy: &EvidencePolicy) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, serde_json::to_vec_pretty(policy).unwrap()).unwrap();
    }

    #[test]
    fn embedded_default_is_used_when_no_app_resource_exists() {
        let directory = tempdir().unwrap();
        let executable = directory.path().join("bin").join("lawkb-cli.exe");
        let loaded = resolve_evidence_policy_from(None, None, Some(&executable)).unwrap();
        assert_eq!(loaded.origin, EvidencePolicyOrigin::Embedded);
        assert_eq!(&loaded.policy, EvidencePolicy::compiled_default());
    }

    #[test]
    fn packaged_config_next_to_the_app_is_loaded_without_rebuilding() {
        let directory = tempdir().unwrap();
        let executable = directory.path().join("bin").join("lawkb-cli.exe");
        let config = directory.path().join("config").join(POLICY_FILE_NAME);
        let mut expected = EvidencePolicy::compiled_default().clone();
        expected.id = "packaged-tuning".into();
        expected
            .dense
            .model_thresholds
            .insert("BAAI/bge-small-zh-v1.5".into(), 0.61);
        write_policy(&config, &expected);
        let loaded = resolve_evidence_policy_from(None, None, Some(&executable)).unwrap();
        assert_eq!(loaded.policy, expected);
        assert_eq!(
            loaded.origin,
            EvidencePolicyOrigin::File(fs::canonicalize(config).unwrap())
        );
    }

    #[test]
    fn macos_app_bundle_resources_config_is_loaded_without_rebuilding() {
        let directory = tempdir().unwrap();
        let contents = directory.path().join("LawKB.app").join("Contents");
        let executable = contents.join("MacOS").join("lawkb-desktop");
        let config = contents
            .join("Resources")
            .join("config")
            .join(POLICY_FILE_NAME);
        let mut expected = EvidencePolicy::compiled_default().clone();
        expected.id = "bundle-tuning".into();
        write_policy(&config, &expected);

        let loaded = resolve_evidence_policy_from(None, None, Some(&executable)).unwrap();

        assert_eq!(loaded.policy, expected);
        assert_eq!(
            loaded.origin,
            EvidencePolicyOrigin::File(fs::canonicalize(config).unwrap())
        );
    }

    #[test]
    fn explicit_path_wins_and_invalid_selected_files_fail_closed() {
        let directory = tempdir().unwrap();
        let explicit = directory.path().join("explicit.json");
        let environment = directory.path().join("environment.json");
        let mut explicit_policy = EvidencePolicy::compiled_default().clone();
        explicit_policy.id = "explicit-tuning".into();
        let mut environment_policy = EvidencePolicy::compiled_default().clone();
        environment_policy.id = "environment-tuning".into();
        write_policy(&explicit, &explicit_policy);
        write_policy(&environment, &environment_policy);
        let loaded =
            resolve_evidence_policy_from(Some(&explicit), Some(&environment), None).unwrap();
        assert_eq!(loaded.policy, explicit_policy);

        let invalid = directory.path().join("invalid.json");
        fs::write(&invalid, br#"{"schema_version":1,"unknown":true}"#).unwrap();
        let error = resolve_evidence_policy_from(Some(&invalid), None, None).unwrap_err();
        assert!(error.to_string().contains("invalid evidence policy"));

        let missing = directory.path().join("missing.json");
        let error = resolve_evidence_policy_from(Some(&missing), None, None).unwrap_err();
        assert!(error.to_string().contains("cannot read evidence policy"));
    }

    #[test]
    fn environment_path_wins_over_an_app_resource() {
        let directory = tempdir().unwrap();
        let executable = directory.path().join("bin").join("lawkb-cli");
        let app_config = directory.path().join("config").join(POLICY_FILE_NAME);
        let environment = directory.path().join("tuning.json");
        let mut app_policy = EvidencePolicy::compiled_default().clone();
        app_policy.id = "packaged-tuning".into();
        let mut environment_policy = EvidencePolicy::compiled_default().clone();
        environment_policy.id = "explicit-environment".into();
        write_policy(&app_config, &app_policy);
        write_policy(&environment, &environment_policy);
        let loaded =
            resolve_evidence_policy_from(None, Some(&environment), Some(&executable)).unwrap();
        assert_eq!(loaded.policy, environment_policy);
    }

    #[test]
    fn external_policy_notice_identifies_the_file_without_verbatim_prefix() {
        let policy = EvidencePolicy::compiled_default();
        let origin = EvidencePolicyOrigin::File(
            Path::new(r"\\?\C:\LawKB\config\evidence-policy.json").to_path_buf(),
        );
        let notice = origin.override_notice(policy).unwrap();
        assert!(notice.contains("lawkb-refusal-v4"));
        assert!(notice.contains(&format!("sha256:{}", policy.fingerprint())));
        assert!(notice.contains(r"source=C:\LawKB\config\evidence-policy.json"));
        assert!(!notice.contains(r"source=\\?\"));
    }
}
