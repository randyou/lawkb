use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{ModelProfile, ProfileError};

const MAX_REFERENCE_LEN: usize = 64;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct CredentialRef(String);

impl CredentialRef {
    pub fn new(value: impl Into<String>) -> Result<Self, CredentialError> {
        let value = value.into();
        let valid = !value.is_empty()
            && value.len() <= MAX_REFERENCE_LEN
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
        if !valid {
            return Err(CredentialError::InvalidReference);
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for CredentialRef {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}

impl fmt::Display for CredentialRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct SecretValue(String);

impl SecretValue {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretValue([REDACTED])")
    }
}

pub trait CredentialStore: Send + Sync {
    fn set(&self, reference: &CredentialRef, secret: &SecretValue) -> Result<(), CredentialError>;
    fn get(&self, reference: &CredentialRef) -> Result<Option<SecretValue>, CredentialError>;
    fn delete(&self, reference: &CredentialRef) -> Result<(), CredentialError>;
}

/// Platform credential store backed by Windows Credential Manager, macOS
/// Keychain, or the freedesktop Secret Service.
#[derive(Clone, Debug)]
pub struct OsCredentialStore {
    service: String,
}

impl OsCredentialStore {
    #[must_use]
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, reference: &CredentialRef) -> Result<keyring::Entry, CredentialError> {
        keyring::Entry::new(&self.service, reference.as_str())
            .map_err(|error| CredentialError::Backend(error.to_string()))
    }
}

impl CredentialStore for OsCredentialStore {
    fn set(&self, reference: &CredentialRef, secret: &SecretValue) -> Result<(), CredentialError> {
        self.entry(reference)?
            .set_password(secret.expose())
            .map_err(|error| CredentialError::Backend(error.to_string()))
    }

    fn get(&self, reference: &CredentialRef) -> Result<Option<SecretValue>, CredentialError> {
        match self.entry(reference)?.get_password() {
            Ok(secret) => Ok(Some(SecretValue::new(secret))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(CredentialError::Backend(error.to_string())),
        }
    }

    fn delete(&self, reference: &CredentialRef) -> Result<(), CredentialError> {
        match self.entry(reference)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(CredentialError::Backend(error.to_string())),
        }
    }
}

#[derive(Debug, Default)]
pub struct InMemoryCredentialStore {
    values: Mutex<HashMap<CredentialRef, SecretValue>>,
}

impl CredentialStore for InMemoryCredentialStore {
    fn set(&self, reference: &CredentialRef, secret: &SecretValue) -> Result<(), CredentialError> {
        self.values
            .lock()
            .map_err(|_| CredentialError::Backend("credential store lock poisoned".into()))?
            .insert(reference.clone(), secret.clone());
        Ok(())
    }

    fn get(&self, reference: &CredentialRef) -> Result<Option<SecretValue>, CredentialError> {
        Ok(self
            .values
            .lock()
            .map_err(|_| CredentialError::Backend("credential store lock poisoned".into()))?
            .get(reference)
            .cloned())
    }

    fn delete(&self, reference: &CredentialRef) -> Result<(), CredentialError> {
        self.values
            .lock()
            .map_err(|_| CredentialError::Backend("credential store lock poisoned".into()))?
            .remove(reference);
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ModelProfileConfig {
    pub name: String,
    pub base_url: String,
    pub model: String,
    pub credential_ref: Option<CredentialRef>,
    pub timeout_seconds: u64,
}

impl ModelProfileConfig {
    pub fn new(
        name: impl Into<String>,
        base_url: impl Into<String>,
        model: impl Into<String>,
        credential_ref: Option<CredentialRef>,
        timeout_seconds: u64,
    ) -> Result<Self, CredentialError> {
        let config = Self {
            name: name.into().trim().to_owned(),
            base_url: base_url.into(),
            model: model.into(),
            credential_ref,
            timeout_seconds,
        };
        if config.name.is_empty() {
            return Err(CredentialError::InvalidProfileName);
        }
        Ok(config)
    }

    pub fn resolve(
        &self,
        credentials: &dyn CredentialStore,
    ) -> Result<ModelProfile, ModelConfigError> {
        if self.name.trim().is_empty() {
            return Err(ModelConfigError::InvalidProfileName);
        }
        let api_key = match &self.credential_ref {
            Some(reference) => Some(
                credentials
                    .get(reference)?
                    .ok_or_else(|| ModelConfigError::MissingCredential(reference.clone()))?
                    .expose()
                    .to_owned(),
            ),
            None => None,
        };
        Ok(ModelProfile::new(
            &self.base_url,
            &self.model,
            api_key,
            self.timeout_seconds,
        )?)
    }
}

#[derive(Debug, Error)]
pub enum CredentialError {
    #[error("credential reference must contain 1-64 ASCII letters, digits, '.', '_' or '-'")]
    InvalidReference,
    #[error("profile name must not be empty")]
    InvalidProfileName,
    #[error("credential backend error: {0}")]
    Backend(String),
}

#[derive(Debug, Error)]
pub enum ModelConfigError {
    #[error(transparent)]
    Credential(#[from] CredentialError),
    #[error(transparent)]
    Profile(#[from] ProfileError),
    #[error("profile name must not be empty")]
    InvalidProfileName,
    #[error("credential '{0}' is not stored")]
    MissingCredential(CredentialRef),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_store_round_trips_and_redacts_debug() {
        let store = InMemoryCredentialStore::default();
        let reference = CredentialRef::new("deepseek_default").unwrap();
        let secret = SecretValue::new("super-secret-value");
        store.set(&reference, &secret).unwrap();
        assert_eq!(
            store.get(&reference).unwrap().unwrap().expose(),
            "super-secret-value"
        );
        assert!(!format!("{secret:?}").contains("super-secret-value"));
        store.delete(&reference).unwrap();
        assert!(store.get(&reference).unwrap().is_none());
        store.delete(&reference).unwrap();
    }

    #[test]
    fn profile_config_never_serializes_the_secret() {
        let reference = CredentialRef::new("openai-main").unwrap();
        let config = ModelProfileConfig::new(
            "gpt",
            "https://api.example.invalid/v1",
            "model-id",
            Some(reference.clone()),
            45,
        )
        .unwrap();
        let encoded = serde_json::to_string(&config).unwrap();
        assert!(!encoded.contains("super-secret-value"));
        assert!(encoded.contains("openai-main"));

        let store = InMemoryCredentialStore::default();
        store
            .set(&reference, &SecretValue::new("super-secret-value"))
            .unwrap();
        let profile = config.resolve(&store).unwrap();
        assert_eq!(profile.model(), "model-id");
        assert!(!format!("{profile:?}").contains("super-secret-value"));
    }

    #[test]
    fn invalid_references_and_missing_credentials_fail_closed() {
        assert!(CredentialRef::new("").is_err());
        assert!(CredentialRef::new("name with space").is_err());
        let reference = CredentialRef::new("missing").unwrap();
        let config = ModelProfileConfig {
            name: "remote".into(),
            base_url: "https://api.example.invalid/v1".into(),
            model: "model".into(),
            credential_ref: Some(reference),
            timeout_seconds: 10,
        };
        assert!(matches!(
            config.resolve(&InMemoryCredentialStore::default()),
            Err(ModelConfigError::MissingCredential(_))
        ));
    }
}
