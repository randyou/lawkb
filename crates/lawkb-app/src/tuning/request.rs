//! A desktop request borrows the open workspace and model until retrieval or
//! generation finishes. Only the description survives in the presenter.
use super::{Preset, Settings};
use crate::{
    AnswerError, AnswerEvent, AnswerEvidence, AnswerOutcome, AnswerRequest, ChatBackend,
    ConsentGrant, KbApp, SearchOutcome, SearchRequest,
};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Clone, Debug, PartialEq)]
pub struct RequestInfo {
    pub fingerprint: String,
    pub generation_profile: Option<String>,
    pub policy_id: String,
    pub policy_fingerprint: String,
    pub embedding: String,
    pub tokenizer: String,
    pub model_id: Option<String>,
    pub calibration: Calibration,
    pub configured_result_limit: usize,
    pub result_limit: usize,
    pub evidence_limit: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Calibration {
    Policy(f64),
    ModelDefault(f64),
    Uncalibrated,
}

impl Calibration {
    pub fn notice(self) -> Option<&'static str> {
        match self {
            Self::Policy(_) => None,
            Self::ModelDefault(_) => Some("当前模型没有专用调优项，使用该模型自身的校准阈值。"),
            Self::Uncalibrated => Some("当前嵌入模型未校准，不能仅凭语义相似度判定证据充分。"),
        }
    }
}

/// Exact local preview of an answer's effective-authority evidence. It is
/// recomputed and compared before any backend request; a display copy is not
/// authority to send a different scope.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DesktopAnswerPreview {
    pub scope: SearchRequest,
    pub evidence: Vec<AnswerEvidence>,
    pub snapshot_fingerprint: String,
    pub bound_result_limit: usize,
    pub profile_fingerprint: String,
    pub endpoint: String,
    pub model: String,
}

pub struct RequestSnapshot<'a> {
    app: &'a KbApp,
    settings: Settings,
    info: RequestInfo,
}

impl KbApp {
    pub fn desktop_preset(&self) -> Preset {
        Preset::new(self.evidence_policy.clone(), self.evidence_policy_locked)
    }

    /// The transient M1 limit affects local search only, never answer evidence.
    pub fn desktop_request(
        &self,
        delta: Option<&str>,
        local_limit: Option<usize>,
    ) -> Result<RequestSnapshot<'_>, String> {
        let preset = self.desktop_preset();
        let settings = match delta {
            Some(json) => preset.apply(json)?,
            None => preset.defaults,
        };
        let result_limit = local_limit.unwrap_or(settings.search.result_limit);
        if !(1..=100).contains(&result_limit) {
            return Err("检索结果数必须在 1 到 100 之间".into());
        }
        let embedding = self.configured_embedding_identity();
        let tokenizer = self.configured_tokenizer_fingerprint();
        let model_id = self.embedding.evidence_policy_model_id().map(str::to_owned);
        // Mirror the engine: an override cannot calibrate an unsupported
        // preprocessing pipeline, even when its model ID happens to match.
        let calibrated_default = self.embedding.dense_evidence_threshold();
        let calibration = match calibrated_default {
            None => Calibration::Uncalibrated,
            Some(default) => model_id
                .as_ref()
                .and_then(|id| settings.evidence.dense.model_thresholds.get(id))
                .map_or(Calibration::ModelDefault(default), |v| {
                    Calibration::Policy(*v)
                }),
        };
        let policy_fingerprint = settings.evidence.fingerprint();
        let bytes = serde_json::to_vec(&(
            settings.schema_version,
            &policy_fingerprint,
            result_limit,
            settings.search.evidence_limit,
            &embedding,
            &tokenizer,
            &model_id,
            calibrated_default,
        ))
        .map_err(|e| e.to_string())?;
        let info = RequestInfo {
            generation_profile: None,
            fingerprint: hex::encode(Sha256::digest(bytes)),
            policy_id: settings.evidence.id.clone(),
            policy_fingerprint,
            embedding,
            tokenizer,
            model_id,
            calibration,
            result_limit,
            configured_result_limit: settings.search.result_limit,
            evidence_limit: settings.search.evidence_limit,
        };
        Ok(RequestSnapshot {
            app: self,
            settings,
            info,
        })
    }
}

impl RequestSnapshot<'_> {
    pub fn info(&self) -> &RequestInfo {
        &self.info
    }
    pub fn answer_info(&self, consent: &ConsentGrant) -> RequestInfo {
        let mut info = self.info.clone();
        info.generation_profile = Some(consent.fingerprint().to_owned());
        let mut digest = Sha256::new();
        digest.update(info.fingerprint.as_bytes());
        digest.update(consent.fingerprint().as_bytes());
        info.fingerprint = hex::encode(digest.finalize());
        info
    }
    pub async fn search(&self, mut request: SearchRequest) -> crate::Result<SearchOutcome> {
        request.limit = self.info.result_limit;
        self.app
            .search_using(&request, &self.settings.evidence)
            .await
    }
    pub async fn prepare_scoped_answer(
        &self,
        mut scope: SearchRequest,
        profile: &crate::ModelProfile,
    ) -> Result<DesktopAnswerPreview, AnswerError> {
        if scope.query.trim().is_empty() {
            return Err(AnswerError::EmptyQuestion);
        }
        // Do not extend the local result limit, switch dates/filters, or permit a
        // historical browsing authority mode to be used for generation.
        scope.limit = scope
            .limit
            .min(self.info.result_limit)
            .min(self.info.evidence_limit);
        if scope.limit == 0 {
            return Err(AnswerError::NoEvidence);
        }
        scope.authority_filter = crate::AuthorityFilter::EffectiveOnly;
        let evidence = self
            .app
            .collect_answer_evidence(&scope, &self.settings.evidence)
            .await?;
        Ok(DesktopAnswerPreview {
            scope,
            evidence,
            snapshot_fingerprint: self.info.fingerprint.clone(),
            bound_result_limit: self.info.result_limit,
            profile_fingerprint: profile.consent_fingerprint(),
            endpoint: profile.base_url().to_owned(),
            model: profile.model().to_owned(),
        })
    }

    pub async fn answer_from_preview(
        &self,
        preview: DesktopAnswerPreview,
        consent: &ConsentGrant,
        backend: &dyn ChatBackend,
        events: UnboundedSender<AnswerEvent>,
    ) -> Result<AnswerOutcome, AnswerError> {
        let profile = backend.profile();
        if consent.fingerprint() != profile.consent_fingerprint()
            || consent.data_classes() != profile.outbound_data()
        {
            return Err(AnswerError::ConsentRequired);
        }
        if preview.snapshot_fingerprint != self.info.fingerprint
            || preview.profile_fingerprint != profile.consent_fingerprint()
        {
            return Err(AnswerError::PreviewChanged);
        }
        let rechecked = self
            .prepare_scoped_answer(preview.scope.clone(), profile)
            .await?;
        if rechecked != preview {
            return Err(AnswerError::PreviewChanged);
        }
        self.app
            .stream_answer_evidence(&rechecked.scope.query, rechecked.evidence, backend, events)
            .await
    }

    pub async fn answer_preview_with_profile(
        &self,
        preview: DesktopAnswerPreview,
        consent: &ConsentGrant,
        profile: crate::ModelProfile,
        events: UnboundedSender<AnswerEvent>,
    ) -> Result<AnswerOutcome, AnswerError> {
        let backend = crate::ChatCompletionClient::new(profile)?;
        self.answer_from_preview(preview, consent, &backend, events)
            .await
    }

    pub async fn answer_with_profile(
        &self,
        question: String,
        consent: &ConsentGrant,
        profile: crate::ModelProfile,
        events: UnboundedSender<AnswerEvent>,
    ) -> Result<AnswerOutcome, AnswerError> {
        let backend = crate::ChatCompletionClient::new(profile)?;
        self.answer(question, consent, &backend, events).await
    }
    pub async fn answer(
        &self,
        question: String,
        consent: &ConsentGrant,
        backend: &dyn ChatBackend,
        events: UnboundedSender<AnswerEvent>,
    ) -> Result<AnswerOutcome, AnswerError> {
        self.app
            .answer_using(
                AnswerRequest::new(question, self.info.evidence_limit),
                consent,
                backend,
                events,
                &self.settings.evidence,
            )
            .await
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use lawkb_engine::retrieval::EmbeddingModel;
    struct Model(&'static str, Option<f64>);
    impl EmbeddingModel for Model {
        fn id(&self) -> &str {
            self.0
        }
        fn evidence_policy_model_id(&self) -> Option<&str> {
            Some(self.0)
        }
        fn dense_evidence_threshold(&self) -> Option<f64> {
            self.1
        }
        fn dimension(&self) -> usize {
            2
        }
        fn embed(&self, _: &str) -> Vec<f32> {
            vec![0., 1.]
        }
    }

    #[test]
    fn calibration_follows_model_identity_and_preprocessing() {
        let dir = tempfile::tempdir().unwrap();
        let bge = "BAAI/bge-small-zh-v1.5";
        let mut app =
            KbApp::open_with_embedding(dir.path(), Box::new(Model(bge, Some(0.6)))).unwrap();
        let delta = include_str!("../../../../docs/design/v0.2.0/tuning.user.example.json");
        let before = app
            .desktop_request(Some(delta), None)
            .unwrap()
            .info()
            .clone();
        assert_eq!(before.calibration, Calibration::Policy(0.625));
        app.embedding = Box::new(Model("other", Some(0.77)));
        let after = app
            .desktop_request(Some(delta), None)
            .unwrap()
            .info()
            .clone();
        assert_ne!(before.fingerprint, after.fingerprint);
        assert_eq!(after.calibration, Calibration::ModelDefault(0.77));
        assert!(after.calibration.notice().is_some());
        app.embedding = Box::new(Model(bge, None));
        let uncalibrated = app.desktop_request(Some(delta), None).unwrap();
        assert_eq!(uncalibrated.info().calibration, Calibration::Uncalibrated);
        assert!(uncalibrated.info().calibration.notice().is_some());
        assert_ne!(before.fingerprint, uncalibrated.info().fingerprint);
    }

    #[test]
    fn locked_workspace_never_accepts_evidence_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let policy = dir.path().join("policy.json");
        std::fs::write(
            &policy,
            serde_json::to_vec(crate::EvidencePolicy::compiled_default()).unwrap(),
        )
        .unwrap();
        let app = KbApp::open_configured(dir.path(), None, Some(&policy)).unwrap();
        let delta = include_str!("../../../../docs/design/v0.2.0/tuning.user.example.json");
        assert!(app.desktop_request(Some(delta), None).is_err());
        assert!(app.desktop_request(None, Some(101)).is_err());
        assert_eq!(
            app.desktop_request(None, Some(1))
                .unwrap()
                .info()
                .result_limit,
            1
        );
    }
}
