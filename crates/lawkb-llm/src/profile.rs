use std::fmt;

use async_trait::async_trait;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::sync::mpsc;

use crate::{ChatRequest, LlmError, StreamEvent};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboundDataClass {
    UserQuestion,
    SelectedEvidence,
    ProtocolPrompt,
    ModelParameters,
}

impl OutboundDataClass {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UserQuestion => "user_question",
            Self::SelectedEvidence => "selected_evidence",
            Self::ProtocolPrompt => "protocol_prompt",
            Self::ModelParameters => "model_parameters",
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct ModelProfile {
    base_url: String,
    model: String,
    api_key: Option<String>,
    timeout_seconds: u64,
    outbound_data: Vec<OutboundDataClass>,
}

impl fmt::Debug for ModelProfile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ModelProfile")
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("timeout_seconds", &self.timeout_seconds)
            .field("outbound_data", &self.outbound_data)
            .finish()
    }
}

impl ModelProfile {
    /// Creates a profile after normalizing and validating the endpoint.
    ///
    /// Plain HTTP is accepted only for explicit loopback services. HTTPS keeps
    /// the platform TLS verifier enabled. User credentials in URLs are refused.
    pub fn new(
        base_url: impl AsRef<str>,
        model: impl Into<String>,
        api_key: Option<String>,
        timeout_seconds: u64,
    ) -> Result<Self, ProfileError> {
        let model = model.into().trim().to_owned();
        if model.is_empty() {
            return Err(ProfileError::EmptyModel);
        }
        if timeout_seconds == 0 {
            return Err(ProfileError::ZeroTimeout);
        }
        let normalized = normalize_base_url(base_url.as_ref())?;
        Ok(Self {
            base_url: normalized,
            model,
            api_key,
            timeout_seconds,
            outbound_data: vec![
                OutboundDataClass::UserQuestion,
                OutboundDataClass::SelectedEvidence,
                OutboundDataClass::ProtocolPrompt,
                OutboundDataClass::ModelParameters,
            ],
        })
    }

    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    #[must_use]
    pub fn model(&self) -> &str {
        &self.model
    }

    #[must_use]
    pub fn timeout_seconds(&self) -> u64 {
        self.timeout_seconds
    }

    #[must_use]
    pub fn outbound_data(&self) -> &[OutboundDataClass] {
        &self.outbound_data
    }

    pub(crate) fn api_key(&self) -> Option<&str> {
        self.api_key.as_deref()
    }

    /// Stable identity for a consent record. Changing endpoint, model, path,
    /// or disclosed data classes invalidates the fingerprint.
    #[must_use]
    pub fn consent_fingerprint(&self) -> String {
        let mut digest = Sha256::new();
        digest.update(self.base_url.as_bytes());
        digest.update([0]);
        digest.update(self.model.as_bytes());
        for class in &self.outbound_data {
            digest.update([0]);
            digest.update(class.as_str().as_bytes());
        }
        hex::encode(digest.finalize())
    }

    pub(crate) fn endpoint(&self) -> Result<Url, ProfileError> {
        Url::parse(&format!("{}/chat/completions", self.base_url)).map_err(ProfileError::Url)
    }
}

fn normalize_base_url(input: &str) -> Result<String, ProfileError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(ProfileError::EmptyEndpoint);
    }
    let mut url = Url::parse(trimmed).map_err(ProfileError::Url)?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ProfileError::CredentialsInUrl);
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(ProfileError::EndpointMustNotContainQueryOrFragment);
    }
    match url.scheme() {
        "https" => {}
        "http" if is_loopback(&url) => {}
        "http" => return Err(ProfileError::InsecureRemoteEndpoint),
        _ => return Err(ProfileError::UnsupportedScheme),
    }
    let path = url.path().trim_end_matches('/').to_owned();
    url.set_path(&path);
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match url.host() {
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        _ => false,
    }
}

#[derive(Debug, Error)]
pub enum ProfileError {
    #[error("endpoint must not be empty")]
    EmptyEndpoint,
    #[error("invalid endpoint URL: {0}")]
    Url(#[from] url::ParseError),
    #[error("credentials must not be embedded in the endpoint URL")]
    CredentialsInUrl,
    #[error("endpoint must not contain a query string or fragment")]
    EndpointMustNotContainQueryOrFragment,
    #[error("plain HTTP is allowed only for loopback endpoints")]
    InsecureRemoteEndpoint,
    #[error("unsupported endpoint URL scheme")]
    UnsupportedScheme,
    #[error("model name must not be empty")]
    EmptyModel,
    #[error("timeout must be greater than zero")]
    ZeroTimeout,
}

#[async_trait]
pub trait ChatBackend: Send + Sync {
    /// Returns the exact normalized profile and endpoint this backend can call.
    fn profile(&self) -> &ModelProfile;

    /// Streams normalized deltas through `events`.
    ///
    /// An implementation returns an error instead of exposing provider-specific
    /// response types. The caller emits its final Failed UI state.
    async fn stream(
        &self,
        request: ChatRequest,
        events: mpsc::UnboundedSender<StreamEvent>,
    ) -> Result<(), LlmError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_normalizes_loopback_and_https_but_rejects_remote_plain_http() {
        let local = ModelProfile::new("http://127.0.0.1:8000/v1/", "local", None, 10).unwrap();
        assert_eq!(local.base_url(), "http://127.0.0.1:8000/v1");
        assert_eq!(
            local.endpoint().unwrap().as_str(),
            "http://127.0.0.1:8000/v1/chat/completions"
        );
        let remote =
            ModelProfile::new("https://api.example.invalid/v1/", "remote", None, 10).unwrap();
        assert_eq!(remote.base_url(), "https://api.example.invalid/v1");
        assert!(matches!(
            ModelProfile::new("http://api.example.invalid/v1", "remote", None, 10),
            Err(ProfileError::InsecureRemoteEndpoint)
        ));
    }

    #[test]
    fn profile_debug_and_consent_do_not_expose_api_key() {
        let profile = ModelProfile::new(
            "https://api.example.invalid/v1",
            "model-a",
            Some("secret-key".into()),
            30,
        )
        .unwrap();
        let debug = format!("{profile:?}");
        assert!(!debug.contains("secret-key"));
        assert!(debug.contains("REDACTED"));
        assert_eq!(profile.consent_fingerprint().len(), 64);
    }
}
