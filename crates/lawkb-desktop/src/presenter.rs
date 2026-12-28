use std::fmt::Write as _;

use lawkb_app::{
    AnswerEvent, AnswerOutcome, CleanupReport, MaintenanceSnapshot, Note, RecoveryReport,
    SearchOutcome, StoredBlock,
};

use crate::service::WorkerEvent;
use lawkb_app::tuning::RequestInfo;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Busy,
    Ready,
    Error,
}

/// Terminal generation states must remain attached to the conversation even after
/// a temporary toast expires or a different local operation updates its status.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnswerInterruption {
    Stopped,
    Failed,
}

#[derive(Debug, Default)]
pub struct ConversationDisplay {
    pub phase: Option<Phase>,
    pub status: String,
    pub error: Option<String>,
    pub search: Option<SearchOutcome>,
    pub selected_block: Option<StoredBlock>,
    pub selected_notes: Vec<Note>,
    pub search_snapshot: Option<RequestInfo>,
    pub answer_snapshot: Option<RequestInfo>,
    pending_search: Option<RequestInfo>,
    pub last_search_request: u64,
    pub last_answer_request: u64,
    pub last_preview_request: u64,
    pub answer_preview: Option<lawkb_app::tuning::DesktopAnswerPreview>,
    pub answer_draft: String,
    pub answer_outcome: Option<AnswerOutcome>,
    pub answer_streaming: bool,
    pub answer_interruption: Option<AnswerInterruption>,
}

#[derive(Debug, Default)]
pub struct Presenter {
    pub conversation: ConversationDisplay,
    pub review_notes: Vec<Note>,
    pub configured_limit: Option<usize>,
    pub calibration_notice: Option<&'static str>,
    pub import_outcome: Option<String>,
    pub embedding_pack: Option<String>,
    pub embedding_identity: Option<String>,
    pub embedding_needs_rebuild: bool,
    pub maintenance: Option<MaintenanceSnapshot>,
    pub last_recovery: Option<RecoveryReport>,
    pub last_cleanup: Option<CleanupReport>,
    pub last_backup: Option<String>,
    pub last_restore: Option<String>,
    pub saved_workspace_failure: Option<String>,
}
impl std::ops::Deref for Presenter {
    type Target = ConversationDisplay;
    fn deref(&self) -> &Self::Target {
        &self.conversation
    }
}
impl std::ops::DerefMut for Presenter {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.conversation
    }
}

impl Presenter {
    /// Chinese display text only. The event status itself remains unchanged
    /// for startup diagnostics, session bookkeeping and existing automation contracts.
    pub fn localized_status(&self) -> String {
        let status = self.status.as_str();
        let exact = match status {
            "Searching local library..." => "正在检索本地知识库…",
            "Opening workspace..." => "正在打开工作区…",
            "Opening workspace with requested local model..." => "正在使用所选本地模型打开工作区…",
            "Importing and indexing document..." => "正在导入资料并构建索引…",
            "Rebuilding hybrid index..." => "正在重建混合索引…",
            "Creating backup..." => "正在创建备份…",
            "Restoring backup and rebuilding index..." => "正在恢复备份并重建索引…",
            "Refreshing index recovery state..." => "正在刷新索引恢复状态…",
            "Reconciling interrupted index generations..." => "正在恢复中断的索引代际…",
            "Cleaning retired index generations..." => "正在清理已停用的索引代际…",
            "Workspace ready" => "工作区已就绪",
            "Workspace ready; embedding model differs from the active index — rebuild the index" => {
                "工作区已就绪；当前嵌入模型与现有索引不同，请重建索引。"
            }
            "Workspace opened; import or rebuild the index" => {
                "已打开工作区，请导入资料或重建索引。"
            }
            "Document was already imported; index refreshed" => "资料已存在，索引已刷新。",
            "Document imported and indexed" => "资料已导入并建立索引。",
            "Backup created" => "备份已创建",
            "Index maintenance state refreshed" => "索引维护状态已刷新",
            "Generation failed; local search remains available" => "生成失败，本地检索仍可使用。",
            "Operation failed" => "操作失败",
            _ => "",
        };
        if !exact.is_empty() {
            return exact.into();
        }
        for (prefix, translated) in [
            ("Selected ", "已选择："),
            (
                "Backup restored and index rebuilt: ",
                "备份已恢复，索引已重建：",
            ),
            ("Hybrid index ready: ", "混合索引已就绪："),
        ] {
            if let Some(detail) = status.strip_prefix(prefix) {
                return format!("{translated}{detail}");
            }
        }
        if let Some(count) = status.strip_suffix(" results")
            && !count.is_empty()
            && count.bytes().all(|b| b.is_ascii_digit())
        {
            return format!("本地检索完成，共 {count} 条结果");
        }
        if status.starts_with("Showing ") {
            return "已加载引用原文".into();
        }
        if status.starts_with("Draft complete;") {
            return self.answer_outcome.as_ref().map_or_else(
                || "回答草稿已生成；请核验引用。".into(),
                |outcome| {
                    format!(
                        "回答草稿已生成；独立检索证据 {} 条，请核验引用。",
                        outcome.retrieved_evidence.len()
                    )
                },
            );
        }
        if status.starts_with("Recovery complete:")
            && let Some(report) = &self.last_recovery
        {
            let activated = report
                .activated
                .map_or_else(|| "无".into(), |id| id.to_string());
            let mut result = format!(
                "索引恢复完成：验证 {} 项，失败 {} 项，回收 {} 项，激活代际：{activated}",
                report.verified.len(),
                report.failed.len(),
                report.recycled.len()
            );
            if !report.warnings.is_empty() {
                let _ = write!(result, "；诊断警告：{}", report.warnings.join("；"));
            }
            return result;
        }
        if status.starts_with("Cleanup complete:")
            && let Some(report) = &self.last_cleanup
        {
            let mut result = format!(
                "索引清理完成：回收 {} 项，因使用中租约保留 {} 项",
                report.recycled.len(),
                report.kept_by_lease.len()
            );
            if !report.warnings.is_empty() {
                let _ = write!(result, "；诊断警告：{}", report.warnings.join("；"));
            }
            return result;
        }
        status.to_owned()
    }

    pub fn begin_operation(&mut self, label: &str) {
        self.phase = Some(Phase::Busy);
        self.status = label.into();
        self.error = None;
    }

    pub fn begin_search(&mut self, request_id: u64) {
        self.pending_search = None;
        self.search_snapshot = None;
        self.answer_preview = None;
        self.last_preview_request = 0;
        self.last_search_request = request_id;
        self.answer_interruption = None;
        self.begin_operation("Searching local library...");
    }

    pub fn begin_preview(&mut self, request_id: u64) {
        self.last_preview_request = request_id;
        self.answer_preview = None;
        self.begin_operation("正在本地预览有效证据（尚未外发）");
    }

    pub fn begin_answer(&mut self, request_id: u64) {
        self.answer_snapshot = None;
        self.last_answer_request = request_id;
        self.answer_draft.clear();
        self.answer_outcome = None;
        self.answer_streaming = true;
        self.answer_interruption = None;
        self.begin_operation("正在准备回答，草稿尚未核验");
    }

    pub fn mark_answer_stopped(&mut self) {
        self.last_answer_request = 0;
        self.answer_streaming = false;
        self.answer_outcome = None;
        self.answer_interruption = Some(AnswerInterruption::Stopped);
        self.status = "已停止生成；保留本地证据，未完成草稿不作为法律回答".into();
        self.phase = Some(Phase::Ready);
    }

    pub fn apply(&mut self, event: WorkerEvent) {
        match event {
            WorkerEvent::TuningReady(info) => {
                self.configured_limit = Some(info.configured_result_limit);
                self.calibration_notice = info.calibration.notice();
            }
            WorkerEvent::RequestBound {
                request_id,
                answer,
                info,
            } => {
                if request_id
                    != if answer {
                        self.last_answer_request
                    } else {
                        self.last_search_request
                    }
                {
                    return;
                }
                self.configured_limit = Some(info.configured_result_limit);
                self.calibration_notice = info.calibration.notice();
                if answer {
                    self.answer_snapshot = Some(info);
                } else {
                    self.pending_search = Some(info);
                }
            }
            WorkerEvent::SavedWorkspace(_) => self.status = "正在打开上次的工作区…".into(),
            WorkerEvent::SavedWorkspaceUnavailable(detail) => {
                self.saved_workspace_failure = Some(detail.clone());
                self.phase = Some(Phase::Error);
                self.error = Some(detail);
                self.status = "Operation failed".into();
            }
            WorkerEvent::PreferenceWarning(message) => self.status = message.into(),
            WorkerEvent::Opened {
                path: _,
                embedding_pack,
                embedding_identity,
                active_generation,
                rebuild_required,
                maintenance,
            } => {
                self.phase = Some(Phase::Ready);
                self.saved_workspace_failure = None;
                self.status = if rebuild_required {
                    "Workspace ready; embedding model differs from the active index — rebuild the index".into()
                } else if active_generation {
                    "Workspace ready".into()
                } else {
                    "Workspace opened; import or rebuild the index".into()
                };
                self.error = None;
                self.configured_limit = None;
                self.calibration_notice = None;
                self.pending_search = None;
                self.search_snapshot = None;
                self.answer_snapshot = None;
                self.answer_preview = None;
                self.last_preview_request = 0;
                self.search = None;
                self.selected_block = None;
                self.selected_notes.clear();
                self.review_notes.clear();
                self.import_outcome = None;
                self.embedding_pack = embedding_pack.map(|path| path.display().to_string());
                self.embedding_identity = Some(embedding_identity);
                self.embedding_needs_rebuild = rebuild_required;
                self.answer_draft.clear();
                self.answer_outcome = None;
                self.answer_streaming = false;
                self.answer_interruption = None;
                self.maintenance = maintenance;
                self.last_recovery = None;
                self.last_cleanup = None;
            }
            WorkerEvent::Imported {
                outcome,
                generation,
                maintenance,
            } => {
                self.phase = Some(Phase::Ready);
                self.error = None;
                self.import_outcome = Some(format!(
                    "已导入 {} 个文本块；索引代际 {}",
                    outcome.blocks_created, generation
                ));
                if maintenance.is_some() {
                    self.maintenance = maintenance;
                }
                self.status = if outcome.duplicate {
                    "Document was already imported; index refreshed".into()
                } else {
                    "Document imported and indexed".into()
                };
            }
            WorkerEvent::BackupCreated {
                backup_dir,
                database_sha256,
                database_size,
                object_count,
            } => {
                self.phase = Some(Phase::Ready);
                self.error = None;
                self.status = "Backup created".into();
                self.last_backup = Some(format!(
                    "已创建备份：{} · 数据库 {} 字节 · {} 个对象 · SHA-256 {}",
                    backup_dir.display(),
                    database_size,
                    object_count,
                    database_sha256
                ));
            }
            WorkerEvent::Restored {
                backup_dir,
                restored_dir,
                objects_restored,
                generation,
                embedding_pack,
                embedding_identity,
                maintenance,
            } => {
                self.phase = Some(Phase::Ready);
                self.error = None;
                self.status = format!("Backup restored and index rebuilt: {generation}");
                self.saved_workspace_failure = None;
                self.last_restore = Some(format!(
                    "已恢复 {} 个对象：{} → {} · 索引代际 {} · 嵌入模型 {}",
                    objects_restored,
                    backup_dir.display(),
                    restored_dir.display(),
                    generation,
                    embedding_identity
                ));
                self.embedding_pack = embedding_pack.map(|path| path.display().to_string());
                self.embedding_identity = Some(embedding_identity);
                self.embedding_needs_rebuild = false;
                self.maintenance = maintenance;
                self.configured_limit = None;
                self.calibration_notice = None;
                self.pending_search = None;
                self.search_snapshot = None;
                self.answer_snapshot = None;
                self.answer_preview = None;
                self.last_preview_request = 0;
                self.search = None;
                self.selected_block = None;
                self.selected_notes.clear();
                self.review_notes.clear();
                self.answer_draft.clear();
                self.answer_outcome = None;
                self.answer_streaming = false;
                self.answer_interruption = None;
            }
            WorkerEvent::Indexed {
                generation,
                maintenance,
            } => {
                self.phase = Some(Phase::Ready);
                self.error = None;
                self.embedding_needs_rebuild = false;
                self.status = format!("Hybrid index ready: {generation}");
                if maintenance.is_some() {
                    self.maintenance = maintenance;
                }
            }
            WorkerEvent::Maintenance { snapshot } => {
                self.phase = Some(Phase::Ready);
                self.error = None;
                self.maintenance = snapshot;
                self.status = "Index maintenance state refreshed".into();
            }
            WorkerEvent::Recovered {
                report,
                maintenance,
            } => {
                self.phase = Some(Phase::Ready);
                self.error = None;
                if maintenance.is_some() {
                    self.maintenance = maintenance;
                }
                self.status = format_recovery(&report);
                self.last_recovery = Some(report);
            }
            WorkerEvent::Cleaned {
                report,
                maintenance,
            } => {
                self.phase = Some(Phase::Ready);
                self.error = None;
                if maintenance.is_some() {
                    self.maintenance = maintenance;
                }
                self.status = format_cleanup(&report);
                self.last_cleanup = Some(report);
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
                self.status = if outcome.hits.is_empty() {
                    "没有本地命中：证据不足，已阻止生成".into()
                } else if outcome.evidence_status == lawkb_app::EvidenceStatus::Insufficient {
                    "证据不足：无法回答，已阻止生成".into()
                } else {
                    format!("{} results", outcome.hits.len())
                };
                self.search_snapshot = self.pending_search.take();
                self.search = Some(outcome);
                self.selected_block = None;
                self.selected_notes.clear();
            }
            WorkerEvent::AnswerPreview { request_id, result } => {
                if request_id != self.last_preview_request {
                    return;
                }
                match result {
                    Ok(preview) => {
                        self.answer_preview = Some(preview);
                        self.phase = Some(Phase::Ready);
                        self.error = None;
                        self.status = "本地预览已就绪，请查看范围与引用后确认".into();
                    }
                    Err(message) => {
                        self.answer_preview = None;
                        self.phase = Some(Phase::Error);
                        self.error = Some(message);
                        self.status = "预览失败，未发送".into();
                    }
                }
            }
            WorkerEvent::Block {
                block,
                notes,
                review_notes,
            } => {
                self.phase = Some(Phase::Ready);
                self.error = None;
                self.status = format!("Showing {}", block.title);
                self.selected_block = Some(block);
                self.selected_notes = notes;
                self.review_notes = review_notes;
            }
            WorkerEvent::ReviewNotes(notes) => {
                self.phase = Some(Phase::Ready);
                self.error = None;
                self.status = format!("已读取 {} 条待复核笔记", notes.len());
                self.review_notes = notes;
            }
            WorkerEvent::NoteSaved {
                note,
                block_id,
                notes,
                review_notes,
            } => {
                self.phase = Some(Phase::Ready);
                self.error = None;
                self.review_notes = review_notes;
                if block_id.is_some()
                    && block_id == self.selected_block.as_ref().map(|block| block.block_id)
                {
                    self.selected_notes = notes;
                }
                self.status = if note.status == lawkb_app::AnchorStatus::NeedsReview {
                    "笔记已保存，引用位置待复核".into()
                } else {
                    format!("笔记修订 {} 已保存", note.revision_id)
                };
            }
            WorkerEvent::Answer { request_id, event } => {
                if request_id != self.last_answer_request {
                    return;
                }
                match event {
                    AnswerEvent::DraftStarted { .. } => {
                        self.phase = Some(Phase::Busy);
                        self.error = None;
                        self.answer_streaming = true;
                        // Keep the live region stable until completion or failure.
                    }
                    AnswerEvent::DraftDelta(delta) => {
                        self.answer_streaming = true;
                        self.answer_draft.push_str(&delta);
                    }
                    AnswerEvent::Completed(outcome) => {
                        self.phase = Some(Phase::Ready);
                        self.error = None;
                        self.answer_streaming = false;
                        self.answer_interruption = None;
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
                        self.answer_outcome = None;
                        self.answer_interruption = Some(AnswerInterruption::Failed);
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

/// Localize application-defined errors at the desktop presentation boundary.
/// Keep unfamiliar engine/OS diagnostics verbatim after a Chinese explanation;
/// do not change their machine-readable messages, paths or identifiers.
pub fn localized_error(message: &str) -> String {
    let exact = match message {
        "open a workspace first" => "请先打开工作区。",
        "enter a workspace directory first" => "请先填写或选择工作区目录。",
        "enter a local document path first" => "请先填写或选择本地资料路径。",
        "enter or choose a backup parent directory first" => "请先填写或选择备份父目录。",
        "enter or choose both the backup source and a restore parent directory" => {
            "请先选择待恢复的备份目录及恢复父目录。"
        }
        "restore parent must be outside the currently active workspace" => {
            "恢复父目录必须位于当前工作区之外。"
        }
        "backup parent must be outside the active workspace" => {
            "备份父目录必须位于当前工作区之外。"
        }
        "only .md, .markdown, and .txt documents are supported"
        | "only .md, .markdown, and .txt files are supported" => {
            "仅支持 .md、.markdown 和 .txt 资料。"
        }
        "the selected document is empty" => "所选资料为空。",
        "could not allocate a new output directory" => "无法创建新的输出目录。",
        "unable to start background application thread" => "无法启动后台应用线程。",
        "background application thread is unavailable" => "后台应用线程不可用。",
        "explicit consent is required before sending evidence" => "发送证据前必须明确授权。",
        "enter a question for the model" => "请先输入要提交给模型的问题。",
        "the API key environment variable is not valid Unicode" => {
            "API 密钥环境变量不是有效的 Unicode 文本。"
        }
        _ => "",
    };
    if !exact.is_empty() {
        return exact.into();
    }
    for (prefix, translated) in [
        ("path picker failed: ", "路径选择失败："),
        ("path picker response failed: ", "路径选择响应失败："),
        ("selected document is unavailable: ", "所选资料不可访问："),
        ("selected directory is unavailable: ", "所选目录不可访问："),
        (
            "backup directory does not exist or is not a directory: ",
            "备份目录不存在或不是目录：",
        ),
        ("restore parent directory is invalid: ", "恢复父目录无效："),
        ("parent directory is unavailable: ", "父目录不可访问："),
        ("parent path is not a directory: ", "父路径不是目录："),
        ("unable to start async runtime: ", "无法启动异步运行时："),
        ("read failed: ", "读取资料失败："),
    ] {
        if let Some(detail) = message.strip_prefix(prefix) {
            return format!("{translated}{detail}");
        }
    }
    if message.is_empty()
        || message
            .chars()
            .any(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
    {
        message.to_owned()
    } else {
        format!("操作失败。原始诊断：{message}")
    }
}

fn format_recovery(report: &RecoveryReport) -> String {
    let activated = report
        .activated
        .map_or_else(|| "none".into(), |generation| generation.to_string());
    let mut message = format!(
        "Recovery complete: {} verified, {} failed, {} recycled, activated {activated}",
        report.verified.len(),
        report.failed.len(),
        report.recycled.len()
    );
    if !report.warnings.is_empty() {
        let _ = write!(message, "; warnings: {}", report.warnings.join("; "));
    }
    message
}

fn format_cleanup(report: &CleanupReport) -> String {
    let mut message = format!(
        "Cleanup complete: {} recycled, {} kept by active leases",
        report.recycled.len(),
        report.kept_by_lease.len()
    );
    if !report.warnings.is_empty() {
        let _ = write!(message, "; warnings: {}", report.warnings.join("; "));
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use lawkb_app::{
        AnchorStatus, AnswerEvidence, BlockRevisionId, EvidenceStatus, LegalVersionId, Note,
        NoteId, NoteRevisionId, NoteTarget, RetrievalMode, SourceKind, StoredBlock,
    };

    #[test]
    fn desktop_localization_preserves_internal_status_and_technical_details() {
        let mut presenter = Presenter::default();
        presenter.begin_operation("Opening workspace...");
        assert_eq!(presenter.status, "Opening workspace...");
        assert_eq!(presenter.localized_status(), "正在打开工作区…");
        presenter.status = "Workspace ready".into();
        assert_eq!(presenter.localized_status(), "工作区已就绪");
        assert_eq!(presenter.status, "Workspace ready");
        presenter.status = "3 results".into();
        assert_eq!(presenter.localized_status(), "本地检索完成，共 3 条结果");
        presenter.status = "Selected X:/test-lawkb".into();
        assert_eq!(presenter.localized_status(), "已选择：X:/test-lawkb");
        assert_eq!(
            localized_error("open a workspace first"),
            "请先打开工作区。"
        );
        assert_eq!(localized_error("read failed: UTF-8"), "读取资料失败：UTF-8");
        assert_eq!(
            localized_error("Windows 索引路径可能过长。原始错误：os error 3"),
            "Windows 索引路径可能过长。原始错误：os error 3"
        );
        assert_eq!(
            localized_error("Lance os error 3"),
            "操作失败。原始诊断：Lance os error 3"
        );
    }

    #[test]
    fn interrupted_answer_state_survives_local_notices_and_rejects_late_events() {
        let mut p = Presenter::default();
        p.begin_answer(10);
        p.apply(WorkerEvent::Answer {
            request_id: 10,
            event: AnswerEvent::DraftDelta("partial".into()),
        });
        p.mark_answer_stopped();
        p.begin_operation("other local operation");
        p.apply(WorkerEvent::Answer {
            request_id: 10,
            event: AnswerEvent::DraftDelta("late".into()),
        });
        assert_eq!(p.answer_interruption, Some(AnswerInterruption::Stopped));
        assert_eq!(p.answer_draft, "partial");
        assert!(!p.answer_streaming && p.answer_outcome.is_none());

        p.begin_answer(11);
        assert_eq!(p.answer_interruption, None);
        p.apply(WorkerEvent::Answer {
            request_id: 11,
            event: AnswerEvent::Failed("EOF".into()),
        });
        assert_eq!(p.answer_interruption, Some(AnswerInterruption::Failed));
        assert!(p.answer_draft.is_empty() && !p.answer_streaming && p.answer_outcome.is_none());
        p.begin_search(12);
        assert_eq!(p.answer_interruption, None);
    }

    #[test]
    fn stale_preview_failure_is_ignored_and_new_search_invalidates_it() {
        let mut presenter = Presenter::default();
        presenter.begin_preview(10);
        presenter.apply(WorkerEvent::AnswerPreview {
            request_id: 9,
            result: Err("stale".into()),
        });
        assert_eq!(presenter.phase, Some(Phase::Busy));
        presenter.apply(WorkerEvent::AnswerPreview {
            request_id: 10,
            result: Err("no evidence".into()),
        });
        assert_eq!(presenter.error.as_deref(), Some("no evidence"));
        presenter.begin_search(11);
        assert_eq!(presenter.last_preview_request, 0);
        assert!(presenter.answer_preview.is_none() && presenter.search_snapshot.is_none());
    }

    #[test]
    fn backup_and_restore_events_publish_summaries_and_switch_embedding_state() {
        let mut presenter = Presenter::default();
        presenter.apply(WorkerEvent::BackupCreated {
            backup_dir: "backup".into(),
            database_sha256: "a".repeat(64),
            database_size: 1234,
            object_count: 2,
        });
        let backup = presenter.last_backup.as_deref().unwrap();
        assert!(backup.contains("1234 字节"));
        assert!(backup.contains("2 个对象"));
        assert!(backup.contains(&"a".repeat(64)));
        assert_eq!(presenter.status, "Backup created");

        presenter.apply(WorkerEvent::Search {
            request_id: 0,
            outcome: SearchOutcome {
                mode: RetrievalMode::Hybrid,
                generation_id: None,
                hits: Vec::new(),
                evidence_status: EvidenceStatus::Sufficient,
                pending_index: 0,
                notices: Vec::new(),
            },
        });
        presenter.apply(WorkerEvent::Restored {
            backup_dir: "backup".into(),
            restored_dir: "restored".into(),
            objects_restored: 2,
            generation: "00000000-0000-0000-0000-000000000001".parse().unwrap(),
            embedding_pack: None,
            embedding_identity: "local-hash-char-ngram-v1:256".into(),
            maintenance: None,
        });
        let restore = presenter.last_restore.as_deref().unwrap();
        assert!(restore.contains("2 个对象"));
        assert!(restore.contains("restored"));
        assert!(restore.contains("00000000-0000-0000-0000-000000000001"));
        assert_eq!(
            presenter.embedding_identity.as_deref(),
            Some("local-hash-char-ngram-v1:256")
        );
        assert!(presenter.search.is_none());
        assert!(!presenter.embedding_needs_rebuild);
        assert!(presenter.status.contains("restored and index rebuilt"));
    }

    #[test]
    fn stale_search_results_and_errors_are_ignored() {
        let mut presenter = Presenter::default();
        presenter.begin_search(2);
        let dir = tempfile::tempdir().unwrap();
        let app = lawkb_app::KbApp::open(dir.path()).unwrap();
        let info = app.desktop_request(None, None).unwrap().info().clone();
        presenter.apply(WorkerEvent::RequestBound {
            request_id: 1,
            answer: false,
            info: info.clone(),
        });
        assert!(presenter.pending_search.is_none());
        presenter.apply(WorkerEvent::RequestBound {
            request_id: 2,
            answer: false,
            info: info.clone(),
        });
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
        assert_eq!(presenter.search_snapshot.as_ref(), Some(&info));
        assert!(presenter.error.is_none());
        assert!(presenter.status.contains("证据不足"));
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
    fn opened_embedding_mismatch_warns_and_rebuild_clears_it() {
        let mut presenter = Presenter::default();
        presenter.apply(WorkerEvent::Opened {
            path: std::path::PathBuf::from("library"),
            embedding_pack: Some(std::path::PathBuf::from("model-pack")),
            embedding_identity: "BGE:512".into(),
            active_generation: true,
            rebuild_required: true,
            maintenance: None,
        });
        assert!(presenter.embedding_needs_rebuild);
        assert_eq!(presenter.embedding_pack.as_deref(), Some("model-pack"));
        assert_eq!(presenter.embedding_identity.as_deref(), Some("BGE:512"));
        assert!(presenter.status.contains("rebuild the index"));

        presenter.apply(WorkerEvent::Indexed {
            generation: lawkb_app::GenerationId::new(),
            maintenance: None,
        });
        assert!(!presenter.embedding_needs_rebuild);
        assert!(presenter.status.starts_with("Hybrid index ready"));
    }

    #[test]
    fn failed_pack_switch_keeps_existing_search_and_embedding_status() {
        let mut presenter = Presenter::default();
        presenter.apply(WorkerEvent::Opened {
            path: std::path::PathBuf::from("library"),
            embedding_pack: None,
            embedding_identity: "local-hash-char-ngram-v1:256".into(),
            active_generation: true,
            rebuild_required: false,
            maintenance: None,
        });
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

        presenter.begin_operation("Opening workspace with embedding pack...");
        presenter.apply(WorkerEvent::Failed {
            request_id: None,
            message: "embedding pack is missing".into(),
        });
        assert_eq!(presenter.phase, Some(Phase::Error));
        assert!(presenter.search.is_some());
        assert_eq!(
            presenter.embedding_identity.as_deref(),
            Some("local-hash-char-ngram-v1:256")
        );
        assert!(!presenter.embedding_needs_rebuild);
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
        let announcement = presenter.status.clone();
        presenter.apply(WorkerEvent::Answer {
            request_id: 7,
            event: AnswerEvent::DraftStarted {
                model: "mock".into(),
            },
        });
        presenter.apply(WorkerEvent::Answer {
            request_id: 7,
            event: AnswerEvent::DraftDelta("Draft ".into()),
        });
        assert_eq!(presenter.status, announcement);
        presenter.apply(WorkerEvent::Answer {
            request_id: 7,
            event: AnswerEvent::DraftDelta("[E1]".into()),
        });
        assert_eq!(presenter.answer_draft, "Draft [E1]");
        assert_eq!(presenter.status, announcement);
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

    #[test]
    fn note_revision_updates_selected_anchor_and_review_count() {
        let block_id = "00000000-0000-0000-0000-000000000001"
            .parse::<BlockRevisionId>()
            .unwrap();
        let version_id = "00000000-0000-0000-0000-000000000002"
            .parse::<LegalVersionId>()
            .unwrap();
        let block = StoredBlock {
            block_id,
            legal_unit_id: None,
            version_id,
            title: "Example".into(),
            document_title: "Example Law".into(),
            text: "Authoritative text".into(),
            source_kind: SourceKind::Regulation,
            source_id: "manual".into(),
            unit_key: Some("article-1".into()),
            source_url: None,
            jurisdiction: None,
            tags: Vec::new(),
            parser_version: "test".into(),
            authority_status: lawkb_app::AuthorityStatus::Effective,
            effective_from: None,
            effective_to: None,
        };
        let note = Note {
            id: NoteId::new(),
            revision_id: NoteRevisionId::new(),
            body: "Remember this rule".into(),
            target: NoteTarget::Version { version_id },
            status: AnchorStatus::Resolved,
            resolved_block_id: Some(block_id),
            created_at: 1,
            updated_at: 2,
        };
        let mut presenter = Presenter::default();
        presenter.apply(WorkerEvent::Block {
            block,
            notes: Vec::new(),
            review_notes: Vec::new(),
        });
        let mut review_note = note.clone();
        review_note.id = NoteId::new();
        review_note.status = AnchorStatus::NeedsReview;
        review_note.resolved_block_id = None;
        presenter.apply(WorkerEvent::NoteSaved {
            note: note.clone(),
            block_id: Some(block_id),
            notes: vec![note.clone()],
            review_notes: vec![review_note],
        });
        assert_eq!(presenter.phase, Some(Phase::Ready));
        assert!(presenter.error.is_none());
        assert_eq!(presenter.selected_notes.len(), 1);
        assert_eq!(presenter.selected_notes[0].body, "Remember this rule");
        assert_eq!(presenter.review_notes.len(), 1);
    }

    #[test]
    fn recovery_and_cleanup_reports_keep_leases_and_warnings_visible() {
        let generation = lawkb_app::GenerationId::new();
        let recovery = RecoveryReport {
            verified: vec![generation],
            failed: Vec::new(),
            activated: Some(generation),
            recycled: Vec::new(),
            warnings: vec!["disabled table could not be removed".into()],
        };
        let mut presenter = Presenter::default();
        presenter.begin_operation("Recovering");
        presenter.apply(WorkerEvent::Recovered {
            report: recovery.clone(),
            maintenance: None,
        });
        assert_eq!(presenter.phase, Some(Phase::Ready));
        assert_eq!(presenter.last_recovery, Some(recovery));
        assert!(presenter.status.contains("1 verified"));
        assert!(presenter.status.contains("disabled table"));

        let cleanup = CleanupReport {
            recycled: Vec::new(),
            kept_by_lease: vec![generation],
            warnings: Vec::new(),
        };
        presenter.apply(WorkerEvent::Cleaned {
            report: cleanup.clone(),
            maintenance: None,
        });
        assert_eq!(presenter.phase, Some(Phase::Ready));
        assert_eq!(presenter.last_cleanup, Some(cleanup));
        assert!(presenter.status.contains("kept by active leases"));
    }
}
