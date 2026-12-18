use lawkb_app::{SearchOutcome, StoredBlock};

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
    use lawkb_app::{RetrievalMode, SearchOutcome};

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
}
