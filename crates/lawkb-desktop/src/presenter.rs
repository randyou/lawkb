use lawkb_app::{AnswerEvent, AnswerOutcome, SearchOutcome, StoredBlock};

use crate::service::WorkerEvent;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Busy,
    Ready,
    Error,
}

#[derive(Debug, Default)]
pub struct Presenter {
    pub phase: Option<Phase>,
    pub status: String,
    pub error: Option<String>,
    pub search: Option<SearchOutcome>,
    pub selected_block: Option<StoredBlock>,
    pub last_search_request: u64,
    pub last_answer_request: u64,
    pub answer_draft: String,
    pub answer_outcome: Option<AnswerOutcome>,
    pub answer_streaming: bool,
    pub import_outcome: Option<String>,
}

impl Presenter {
    pub fn begin_operation(&mut self, label: &str) {
        self.phase = Some(Phase::Busy);
        self.status = label.into();
        self.error = None;
    }

    pub fn begin_search(&mut self, request_id: u64) {
        self.last_search_request = request_id;
        self.begin_operation("Searching local library...");
    }

    pub fn begin_answer(&mut self, request_id: u64) {
        self.last_answer_request = request_id;
        self.answer_draft.clear();
        self.answer_outcome = None;
        self.answer_streaming = true;
        self.begin_operation("Preparing a consent-gated evidence request...");
    }

    pub fn apply(&mut self, event: WorkerEvent) {
        match event {
            WorkerEvent::Opened {
                path,
                active_generation,
            } => {
                self.phase = Some(Phase::Ready);
                self.status = if active_generation {
                    format!("Workspace ready: {}", path.display())
                } else {
                    format!(
                        "Workspace opened; import or rebuild the index: {}",
                        path.display()
                    )
                };
                self.error = None;
                self.search = None;
                self.selected_block = None;
                self.import_outcome = None;
                self.answer_draft.clear();
                self.answer_outcome = None;
                self.answer_streaming = false;
            }
            WorkerEvent::Imported {
                outcome,
                generation,
            } => {
                self.phase = Some(Phase::Ready);
                self.error = None;
                self.import_outcome = Some(format!(
                    "Imported {} blocks; generation {}",
                    outcome.blocks_created, generation
                ));
                self.status = if outcome.duplicate {
                    "Document was already imported; index refreshed".into()
                } else {
                    "Document imported and indexed".into()
                };
            }
            WorkerEvent::Indexed { generation } => {
                self.phase = Some(Phase::Ready);
                self.error = None;
                self.status = format!("Hybrid index ready: {generation}");
            }
            WorkerEvent::Search {
                request_id,
                outcome,
            } => {
                if request_id != self.last_search_request {
                    return;
                }
                self.phase = Some(Phase::Ready);
                self.error = None;
                self.status = format!("{} results", outcome.hits.len());
                self.search = Some(outcome);
                self.selected_block = None;
            }
            WorkerEvent::Block { block } => {
                self.phase = Some(Phase::Ready);
                self.error = None;
                self.status = format!("Showing {}", block.title);
                self.selected_block = Some(block);
            }
            WorkerEvent::Answer { request_id, event } => {
                if request_id != self.last_answer_request {
                    return;
                }
                match event {
                    AnswerEvent::DraftStarted { model } => {
                        self.phase = Some(Phase::Busy);
                        self.error = None;
                        self.answer_streaming = true;
                        self.status = format!("Drafting with {model}; citations are not final");
                    }
                    AnswerEvent::DraftDelta(delta) => {
                        self.answer_streaming = true;
                        self.answer_draft.push_str(&delta);
                        self.status = "Receiving an unverified draft...".into();
                    }
                    AnswerEvent::Completed(outcome) => {
                        self.phase = Some(Phase::Ready);
                        self.error = None;
                        self.answer_streaming = false;
                        self.answer_draft.clone_from(&outcome.draft);
                        self.status = format!(
                            "Draft complete; {} independently retrieved sources",
                            outcome.retrieved_evidence.len()
                        );
                        self.answer_outcome = Some(outcome);
                    }
                    AnswerEvent::Failed(message) => {
                        self.phase = Some(Phase::Error);
                        self.error = Some(message);
                        self.answer_streaming = false;
                        self.status = "Generation failed; local search remains available".into();
                    }
                }
            }
            WorkerEvent::Failed {
                request_id,
                message,
            } => {
                if request_id.is_some() && request_id != Some(self.last_search_request) {
                    return;
                }
                self.phase = Some(Phase::Error);
                self.error = Some(message);
                self.status = "Operation failed".into();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lawkb_app::{
        AnswerEvidence, BlockRevisionId, EvidenceStatus, LegalVersionId, RetrievalMode,
    };

    #[test]
    fn stale_search_results_and_errors_are_ignored() {
        let mut presenter = Presenter::default();
        presenter.begin_search(2);
        presenter.apply(WorkerEvent::Search {
            request_id: 1,
            outcome: SearchOutcome {
                mode: RetrievalMode::Hybrid,
                generation_id: None,
                hits: Vec::new(),
                evidence_status: EvidenceStatus::Insufficient,
                pending_index: 0,
                notices: Vec::new(),
            },
        });
        assert!(presenter.search.is_none());
        presenter.apply(WorkerEvent::Failed {
            request_id: Some(1),
            message: "stale".into(),
        });
        assert_eq!(presenter.phase, Some(Phase::Busy));

        presenter.apply(WorkerEvent::Search {
            request_id: 2,
            outcome: SearchOutcome {
                mode: RetrievalMode::Hybrid,
                generation_id: None,
                hits: Vec::new(),
                evidence_status: EvidenceStatus::Insufficient,
                pending_index: 0,
                notices: Vec::new(),
            },
        });
        assert_eq!(presenter.phase, Some(Phase::Ready));
        assert!(presenter.error.is_none());
    }

    #[test]
    fn current_failure_is_visible_and_recoverable() {
        let mut presenter = Presenter::default();
        presenter.begin_operation("Opening");
        presenter.apply(WorkerEvent::Failed {
            request_id: None,
            message: "workspace is busy".into(),
        });
        assert_eq!(presenter.phase, Some(Phase::Error));
        assert_eq!(presenter.error.as_deref(), Some("workspace is busy"));

        presenter.begin_operation("Retrying");
        assert_eq!(presenter.phase, Some(Phase::Busy));
        assert!(presenter.error.is_none());
    }

    #[test]
    fn answer_stream_is_isolated_from_search_and_final_sources_are_independent() {
        let mut presenter = Presenter::default();
        presenter.begin_search(1);
        presenter.apply(WorkerEvent::Search {
            request_id: 1,
            outcome: SearchOutcome {
                mode: RetrievalMode::Hybrid,
                generation_id: None,
                hits: Vec::new(),
                evidence_status: EvidenceStatus::Insufficient,
                pending_index: 0,
                notices: Vec::new(),
            },
        });
        presenter.begin_answer(7);
        presenter.apply(WorkerEvent::Answer {
            request_id: 7,
            event: AnswerEvent::DraftStarted {
                model: "mock".into(),
            },
        });
        presenter.apply(WorkerEvent::Answer {
            request_id: 7,
            event: AnswerEvent::DraftDelta("Draft [E1]".into()),
        });
        assert_eq!(presenter.answer_draft, "Draft [E1]");
        assert!(presenter.search.is_some());

        let evidence = AnswerEvidence {
            evidence_id: "E1".into(),
            block_id: "00000000-0000-0000-0000-000000000001"
                .parse::<BlockRevisionId>()
                .unwrap(),
            version_id: "00000000-0000-0000-0000-000000000002"
                .parse::<LegalVersionId>()
                .unwrap(),
            title: "Synthetic rule".into(),
            excerpt: "Synthetic evidence".into(),
            source_url: None,
        };
        presenter.apply(WorkerEvent::Answer {
            request_id: 7,
            event: AnswerEvent::Completed(AnswerOutcome {
                draft: "Draft [E1]".into(),
                retrieved_evidence: vec![evidence],
                cited_evidence_ids: vec!["E1".into()],
                invalid_citations: Vec::new(),
                finish_reason: Some("stop".into()),
                usage: None,
            }),
        });
        assert_eq!(presenter.phase, Some(Phase::Ready));
        assert!(!presenter.answer_streaming);
        assert_eq!(
            presenter
                .answer_outcome
                .as_ref()
                .unwrap()
                .retrieved_evidence
                .len(),
            1
        );
        assert!(presenter.search.is_some());

        presenter.apply(WorkerEvent::Answer {
            request_id: 99,
            event: AnswerEvent::Failed("stale".into()),
        });
        assert_eq!(presenter.phase, Some(Phase::Ready));
    }

    #[test]
    fn answer_failure_keeps_local_search_visible() {
        let mut presenter = Presenter::default();
        presenter.apply(WorkerEvent::Search {
            request_id: 0,
            outcome: SearchOutcome {
                mode: RetrievalMode::Hybrid,
                generation_id: None,
                hits: Vec::new(),
                evidence_status: EvidenceStatus::Insufficient,
                pending_index: 0,
                notices: Vec::new(),
            },
        });
        presenter.begin_answer(3);
        presenter.apply(WorkerEvent::Answer {
            request_id: 3,
            event: AnswerEvent::Failed("no evidence".into()),
        });
        assert_eq!(presenter.phase, Some(Phase::Error));
        assert!(presenter.search.is_some());
        assert_eq!(presenter.error.as_deref(), Some("no evidence"));
    }
}
