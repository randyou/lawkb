use std::fs;
use std::path::{Path, PathBuf};

use gpui_kit::component::{
    ActiveTheme,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputState},
    label::Label,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Render, StatefulInteractiveElement as _, Styled as _,
    Task, Window, div, px,
};

use crate::presenter::{Phase, Presenter};
use crate::service::{
    Command, DesktopService, SearchFilterDraft, WorkerEvent, build_search_filters,
};

pub struct DesktopView {
    workspace_input: Entity<InputState>,
    embedding_pack_input: Entity<InputState>,
    import_input: Entity<InputState>,
    backup_parent_input: Entity<InputState>,
    restore_source_input: Entity<InputState>,
    restore_parent_input: Entity<InputState>,
    query_input: Entity<InputState>,
    jurisdiction_input: Entity<InputState>,
    source_id_input: Entity<InputState>,
    include_tags_input: Entity<InputState>,
    exclude_tags_input: Entity<InputState>,
    endpoint_input: Entity<InputState>,
    model_input: Entity<InputState>,
    api_key_env_input: Entity<InputState>,
    ask_input: Entity<InputState>,
    note_input: Entity<InputState>,
    ask_consent: bool,
    service: DesktopService,
    presenter: Presenter,
    next_search_id: u64,
    next_answer_id: u64,
    _event_task: Task<()>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PathPicker {
    Workspace,
    EmbeddingPack,
    Import,
    BackupParent,
    RestoreSource,
    RestoreParent,
}

impl DesktopView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let workspace_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Workspace directory, e.g. ./my-law-library")
        });
        let embedding_pack_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Optional local embedding-pack directory; leave empty for default")
        });
        let import_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Path to a local .md or .txt document")
        });
        let backup_parent_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Existing folder where a new lawkb-backup-… folder will be created")
        });
        let restore_source_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Existing lawkb-backup-… directory to restore")
        });
        let restore_parent_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(
                "Existing folder where a new lawkb-restored-… workspace will be created",
            )
        });
        let query_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("例如：劳动合同解除后经济补偿如何处理？")
        });
        let jurisdiction_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Jurisdiction, e.g. cn"));
        let source_id_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Source ID, e.g. china-laws"));
        let include_tags_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Required tags (comma separated)"));
        let exclude_tags_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Excluded tags (comma separated)"));
        let endpoint_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("OpenAI-compatible endpoint, e.g. https://api.example.com/v1")
        });
        let model_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Configured model ID"));
        let api_key_env_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value("LAWKB_API_KEY")
                .placeholder("Environment variable name; never the key itself")
        });
        let ask_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Ask a question grounded only in retrieved evidence")
        });
        let note_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Write a note for the selected legal unit, or append a revision")
        });
        let (service, mut events) = DesktopService::start();
        let event_task = cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                if this
                    .update(cx, |view, cx| {
                        view.presenter.apply(event);
                        crate::startup_log(format!("desktop status: {}", view.presenter.status));
                        if let Some(error) = &view.presenter.error {
                            crate::startup_log(format!("desktop error: {error}"));
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Self {
            workspace_input,
            embedding_pack_input,
            import_input,
            backup_parent_input,
            restore_source_input,
            restore_parent_input,
            query_input,
            jurisdiction_input,
            source_id_input,
            include_tags_input,
            exclude_tags_input,
            endpoint_input,
            model_input,
            api_key_env_input,
            ask_input,
            note_input,
            ask_consent: false,
            service,
            presenter: Presenter::default(),
            next_search_id: 1,
            next_answer_id: 1,
            _event_task: event_task,
        }
    }

    fn send(&mut self, label: &str, command: Command, cx: &mut Context<Self>) {
        crate::startup_log(format!("desktop command: {label}"));
        self.presenter.begin_operation(label);
        if let Err(message) = self.service.send(command) {
            self.presenter.apply(WorkerEvent::Failed {
                request_id: None,
                message,
            });
        }
        cx.notify();
    }

    fn create_backup(&mut self, cx: &mut Context<Self>) {
        let parent = PathBuf::from(self.backup_parent_input.read(cx).value().trim().to_string());
        if parent.as_os_str().is_empty() {
            self.local_error("enter or choose a backup parent directory first", cx);
            return;
        }
        self.send("Creating backup...", Command::Backup { parent }, cx);
    }

    fn restore_backup(&mut self, cx: &mut Context<Self>) {
        let backup_dir = PathBuf::from(
            self.restore_source_input
                .read(cx)
                .value()
                .trim()
                .to_string(),
        );
        let parent = PathBuf::from(
            self.restore_parent_input
                .read(cx)
                .value()
                .trim()
                .to_string(),
        );
        if backup_dir.as_os_str().is_empty() || parent.as_os_str().is_empty() {
            self.local_error(
                "enter or choose both the backup source and a restore parent directory",
                cx,
            );
            return;
        }
        let embedding_pack = self.embedding_pack_input.read(cx).value().trim().to_owned();
        let embedding_pack = (!embedding_pack.is_empty()).then(|| PathBuf::from(embedding_pack));
        self.send(
            "Restoring backup and rebuilding index...",
            Command::Restore {
                backup_dir,
                parent,
                embedding_pack,
            },
            cx,
        );
    }

    fn pick_path(&mut self, picker: PathPicker, window: &mut Window, cx: &mut Context<Self>) {
        self.presenter.error = None;
        let selects_file = picker == PathPicker::Import;
        let prompt = match picker {
            PathPicker::Workspace => "Choose or create a LawKB workspace folder",
            PathPicker::EmbeddingPack => "Choose a verified embedding-pack folder",
            PathPicker::Import => "Choose a Markdown or text document",
            PathPicker::BackupParent => "Choose the parent folder for a new backup",
            PathPicker::RestoreSource => "Choose a LawKB backup directory",
            PathPicker::RestoreParent => "Choose the parent folder for a restored workspace",
        };
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: selects_file,
            directories: !selects_file,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let response = receiver.await;
            let _ = this.update_in(cx, |view, window, cx| {
                match response {
                    Ok(Ok(Some(paths))) if !paths.is_empty() => {
                        let path = &paths[0];
                        match validate_picked_path(picker, path) {
                            Ok(()) => view.apply_picked_path(picker, path, window, cx),
                            Err(message) => view.local_error(message, cx),
                        }
                    }
                    Ok(Ok(_)) => {}
                    Ok(Err(error)) => {
                        view.local_error(format!("path picker failed: {error}"), cx);
                    }
                    Err(error) => {
                        view.local_error(format!("path picker response failed: {error}"), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_picked_path(
        &mut self,
        picker: PathPicker,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = match picker {
            PathPicker::Workspace => &self.workspace_input,
            PathPicker::EmbeddingPack => &self.embedding_pack_input,
            PathPicker::Import => &self.import_input,
            PathPicker::BackupParent => &self.backup_parent_input,
            PathPicker::RestoreSource => &self.restore_source_input,
            PathPicker::RestoreParent => &self.restore_parent_input,
        };
        let value = path.display().to_string();
        input.update(cx, |input, cx| input.set_value(value, window, cx));
        self.presenter.error = None;
        self.presenter.status = format!("Selected {}", path.display());
    }

    fn local_error(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.presenter.apply(WorkerEvent::Failed {
            request_id: None,
            message: message.into(),
        });
        cx.notify();
    }

    fn open_workspace(&mut self, cx: &mut Context<Self>) {
        let path = PathBuf::from(self.workspace_input.read(cx).value().to_string());
        if path.as_os_str().is_empty() {
            self.presenter.apply(WorkerEvent::Failed {
                request_id: None,
                message: "enter a workspace directory first".into(),
            });
            cx.notify();
            return;
        }
        let embedding_pack = self.embedding_pack_input.read(cx).value().trim().to_owned();
        let embedding_pack = (!embedding_pack.is_empty()).then(|| PathBuf::from(embedding_pack));
        self.send(
            "Opening workspace...",
            Command::Open {
                path,
                embedding_pack,
            },
            cx,
        );
    }

    fn import_document(&mut self, cx: &mut Context<Self>) {
        let path = PathBuf::from(self.import_input.read(cx).value().to_string());
        if path.as_os_str().is_empty() {
            self.presenter.apply(WorkerEvent::Failed {
                request_id: None,
                message: "enter a local document path first".into(),
            });
            cx.notify();
            return;
        }
        self.send(
            "Importing and indexing document...",
            Command::Import { path },
            cx,
        );
    }

    fn rebuild_index(&mut self, cx: &mut Context<Self>) {
        self.send("Rebuilding hybrid index...", Command::Rebuild, cx);
    }

    fn refresh_maintenance(&mut self, cx: &mut Context<Self>) {
        self.send(
            "Refreshing index recovery state...",
            Command::RefreshMaintenance,
            cx,
        );
    }

    fn recover_generations(&mut self, cx: &mut Context<Self>) {
        self.send(
            "Reconciling interrupted index generations...",
            Command::RecoverGenerations,
            cx,
        );
    }

    fn cleanup_retired_generations(&mut self, cx: &mut Context<Self>) {
        self.send(
            "Cleaning retired index generations...",
            Command::CleanupRetired,
            cx,
        );
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let query = self.query_input.read(cx).value().trim().to_owned();
        if query.is_empty() {
            self.presenter.apply(WorkerEvent::Failed {
                request_id: None,
                message: "enter a search question first".into(),
            });
            cx.notify();
            return;
        }
        let request_id = self.next_search_id;
        self.next_search_id += 1;
        let filters = build_search_filters(&SearchFilterDraft {
            jurisdiction: self.jurisdiction_input.read(cx).value().to_string(),
            source_id: self.source_id_input.read(cx).value().to_string(),
            include_tags: self.include_tags_input.read(cx).value().to_string(),
            exclude_tags: self.exclude_tags_input.read(cx).value().to_string(),
        });
        self.presenter.begin_search(request_id);
        if let Err(message) = self.service.send(Command::Search {
            request_id,
            query,
            filters,
        }) {
            self.presenter.apply(WorkerEvent::Failed {
                request_id: Some(request_id),
                message,
            });
        }
        cx.notify();
    }

    fn clear_search_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [
            &self.jurisdiction_input,
            &self.source_id_input,
            &self.include_tags_input,
            &self.exclude_tags_input,
        ] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        cx.notify();
    }

    fn show_block(&mut self, block_id: lawkb_app::BlockRevisionId, cx: &mut Context<Self>) {
        self.send(
            "Loading authoritative text...",
            Command::Show { block_id },
            cx,
        );
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        let question = self.ask_input.read(cx).value().trim().to_owned();
        let endpoint = self.endpoint_input.read(cx).value().trim().to_owned();
        let model = self.model_input.read(cx).value().trim().to_owned();
        let api_key_env = self.api_key_env_input.read(cx).value().trim().to_owned();
        let request_id = self.next_answer_id;
        self.next_answer_id += 1;
        self.presenter.begin_answer(request_id);
        if question.is_empty() || endpoint.is_empty() || model.is_empty() {
            self.presenter.apply(WorkerEvent::Answer {
                request_id,
                event: lawkb_app::AnswerEvent::Failed(
                    "enter endpoint, model, and question first".into(),
                ),
            });
            cx.notify();
            return;
        }
        if !self.ask_consent {
            self.presenter.apply(WorkerEvent::Answer {
                request_id,
                event: lawkb_app::AnswerEvent::Failed(
                    "review the outbound data notice and grant explicit consent first".into(),
                ),
            });
            cx.notify();
            return;
        }
        if let Err(message) = self.service.send(Command::Ask {
            request_id,
            endpoint,
            model,
            api_key_env,
            question,
            evidence_limit: 6,
            consent: self.ask_consent,
        }) {
            self.presenter.apply(WorkerEvent::Answer {
                request_id,
                event: lawkb_app::AnswerEvent::Failed(message),
            });
        }
        cx.notify();
    }

    fn create_note(&mut self, cx: &mut Context<Self>) {
        let Some(block) = &self.presenter.selected_block else {
            self.presenter.apply(WorkerEvent::Failed {
                request_id: None,
                message: "open a search result before creating a note".into(),
            });
            cx.notify();
            return;
        };
        let block_id = block.block_id;
        let body = self.note_input.read(cx).value().trim().to_owned();
        self.send(
            "Saving note revision...",
            Command::CreateNote { block_id, body },
            cx,
        );
    }

    fn append_note(&mut self, note_id: lawkb_app::NoteId, cx: &mut Context<Self>) {
        let body = self.note_input.read(cx).value().trim().to_owned();
        self.send(
            "Appending immutable note revision...",
            Command::AppendNote { note_id, body },
            cx,
        );
    }
}

fn validate_picked_path(picker: PathPicker, path: &Path) -> Result<(), String> {
    if picker == PathPicker::Import {
        let supported = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                matches!(
                    extension.to_ascii_lowercase().as_str(),
                    "md" | "markdown" | "txt"
                )
            });
        if !supported {
            return Err("only .md, .markdown, and .txt documents are supported".into());
        }
        if !fs::metadata(path).is_ok_and(|metadata| metadata.is_file()) {
            return Err(format!(
                "selected document is unavailable: {}",
                path.display()
            ));
        }
    } else if !fs::metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(format!(
            "selected directory is unavailable: {}",
            path.display()
        ));
    }
    Ok(())
}

impl Render for DesktopView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut results = div().flex().flex_col().gap_2();
        if let Some(outcome) = &self.presenter.search {
            let mut summary = format!(
                "{} · pending index {}{}",
                match outcome.mode {
                    lawkb_app::RetrievalMode::Hybrid => "hybrid",
                    lawkb_app::RetrievalMode::LexicalOnly => "lexical-only",
                    lawkb_app::RetrievalMode::ExactOnly => "exact",
                },
                outcome.pending_index,
                if self.presenter.review_notes.is_empty() {
                    String::new()
                } else {
                    format!(" · {} notes need review", self.presenter.review_notes.len())
                }
            );
            for notice in &outcome.notices {
                summary.push_str(" · ");
                summary.push_str(notice);
            }
            results = results.child(Label::new(summary).text_color(cx.theme().muted_foreground));
            if outcome.evidence_status == lawkb_app::EvidenceStatus::Insufficient {
                results = results.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(cx.theme().danger)
                        .bg(cx.theme().muted)
                        .child(
                            Label::new("证据不足，无法基于当前知识库回答")
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(cx.theme().danger),
                        )
                        .child(
                            Label::new(
                                "已阻止模型生成，并隐藏不相关检索候选。请补充权威文件或调整问题后重试。",
                            )
                            .text_color(cx.theme().muted_foreground),
                        ),
                );
            } else {
                for (index, hit) in outcome.hits.iter().enumerate() {
                    let block_id = hit.block_id;
                    results = results.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_start()
                            .gap_3()
                            .p_2()
                            .rounded_md()
                            .border_1()
                            .border_color(cx.theme().border)
                            .child(
                                Button::new(("show-block", index))
                                    .label(format!("{}", index + 1))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.show_block(block_id, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .min_w_0()
                                    .flex_1()
                                    .child(
                                        Label::new(hit.title.clone())
                                            .id(("result-title", index))
                                            .font_weight(FontWeight::SEMIBOLD),
                                    )
                                    .child(
                                        Label::new(hit.excerpt.replace('\n', " "))
                                            .id(("result-excerpt", index)),
                                    ),
                            ),
                    );
                }
            }
        }

        let evidence_insufficient = self.presenter.search.as_ref().is_some_and(|outcome| {
            outcome.evidence_status == lawkb_app::EvidenceStatus::Insufficient
        });
        let reader = if evidence_insufficient {
            div()
                .p_3()
                .rounded_md()
                .bg(cx.theme().muted)
                .text_color(cx.theme().muted_foreground)
                .child("证据不足：未加载权威原文，也不能生成法律回答。")
        } else {
            self.presenter.selected_block.as_ref().map_or_else(
                || {
                    div()
                        .p_3()
                        .text_color(cx.theme().muted_foreground)
                        .child("选择一条检索结果，在这里查看权威原文。")
                },
                |block| {
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_3()
                        .child(Label::new(block.title.clone()).font_weight(FontWeight::SEMIBOLD))
                        .child(div().whitespace_normal().child(block.text.clone()))
                },
            )
        };

        let mut note_rows = div().flex().flex_col().gap_2();
        for (index, note) in self.presenter.selected_notes.iter().enumerate() {
            let note_id = note.id;
            let anchor = match note.status {
                lawkb_app::AnchorStatus::Resolved => "resolved",
                lawkb_app::AnchorStatus::NeedsReview => "needs review",
            };
            note_rows = note_rows.child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .flex_1()
                            .gap_1()
                            .child(Label::new(format!("[{anchor}] {}", note.body)))
                            .child(
                                Label::new(format!("Revision {}", note.revision_id))
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground),
                            ),
                    )
                    .child(
                        Button::new(("append-note", index))
                            .label("Append revision")
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.append_note(note_id, cx);
                            })),
                    ),
            );
        }
        let note_panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                Label::new("Notes anchored to this legal unit").font_weight(FontWeight::SEMIBOLD),
            )
            .child(Label::new(format!(
                "Notes needing review across the workspace: {}",
                self.presenter.review_notes.len()
            )))
            .child(note_rows)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            Input::new(&self.note_input)
                                .id("note-input")
                                .accessibility_id("note-input")
                                .aria_label("Note"),
                        ),
                    )
                    .child(
                        Button::new("create-note")
                            .label("Create note")
                            .on_click(cx.listener(|view, _, _, cx| view.create_note(cx))),
                    ),
            );

        let backup_panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .child(Label::new("Backup and restore").font_weight(FontWeight::SEMIBOLD))
            .child(Label::new(
                "Backup writes the authority database and objects; restore always creates a new workspace and rebuilds its derived index.",
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            Input::new(&self.backup_parent_input)
                                .id("backup-parent-input")
                                .accessibility_id("backup-parent-input")
                                .aria_label("Backup parent directory"),
                        ),
                    )
                    .child(
                        Button::new("pick-backup-parent")
                            .label("选择文件夹…")
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.pick_path(PathPicker::BackupParent, window, cx);
                            })),
                    )
                    .child(
                        Button::new("backup-create")
                            .label("创建备份")
                            .on_click(cx.listener(|view, _, _, cx| view.create_backup(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            Input::new(&self.restore_source_input)
                                .id("restore-source-input")
                                .accessibility_id("restore-source-input")
                                .aria_label("Restore backup source"),
                        ),
                    )
                    .child(
                        Button::new("pick-restore-source")
                            .label("选择备份…")
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.pick_path(PathPicker::RestoreSource, window, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            Input::new(&self.restore_parent_input)
                                .id("restore-parent-input")
                                .accessibility_id("restore-parent-input")
                                .aria_label("Restore parent directory"),
                        ),
                    )
                    .child(
                        Button::new("pick-restore-parent")
                            .label("选择文件夹…")
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.pick_path(PathPicker::RestoreParent, window, cx);
                            })),
                    )
                    .child(
                        Button::new("restore-run")
                            .label("恢复并重建索引")
                            .on_click(cx.listener(|view, _, _, cx| view.restore_backup(cx))),
                    ),
            )
            .when(self.presenter.last_backup.is_some(), |panel| {
                panel.child(
                    Label::new(
                        self.presenter
                            .last_backup
                            .clone()
                            .unwrap_or_default(),
                    )
                    .id("backup-result")
                    .text_color(cx.theme().muted_foreground),
                )
            })
            .when(self.presenter.last_restore.is_some(), |panel| {
                panel.child(
                    Label::new(
                        self.presenter
                            .last_restore
                            .clone()
                            .unwrap_or_default(),
                    )
                    .id("restore-result")
                    .text_color(cx.theme().muted_foreground),
                )
            });

        let maintenance_panel = if let Some(snapshot) = &self.presenter.maintenance {
            let active = snapshot
                .index
                .active()
                .map_or_else(|| "none".into(), |generation| generation.id.to_string());
            let mut generation_rows = div().flex().flex_col().gap_1();
            if snapshot.index.generations.is_empty() {
                generation_rows =
                    generation_rows.child(Label::new("No index generations have been built."));
            }
            for (index, entry) in snapshot.index.generations.iter().enumerate() {
                let status = match entry.info.status {
                    lawkb_app::GenerationStatus::Building => "building",
                    lawkb_app::GenerationStatus::Verified => "verified",
                    lawkb_app::GenerationStatus::Active => "active",
                    lawkb_app::GenerationStatus::Retired => "retired",
                    lawkb_app::GenerationStatus::Failed => "failed",
                };
                let error = entry
                    .info
                    .last_error
                    .as_ref()
                    .map_or_else(String::new, |error| format!(" error={error}"));
                generation_rows = generation_rows.child(
                    Label::new(format!(
                        "{status} {} items={} leases={}{error}",
                        entry.info.id, entry.info.expected_items, entry.active_leases
                    ))
                    .id(("generation-row", index))
                    .text_sm(),
                );
            }
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .child(Label::new("Local index recovery").font_weight(FontWeight::SEMIBOLD))
                .child(Label::new(format!(
                    "Active generation: {active}; pending/unindexed estimate: {}; notes needing review: {}",
                    snapshot.index.pending_items, snapshot.notes_needing_review
                )))
                .child(generation_rows)
                .when(self.presenter.last_recovery.is_some(), |this| {
                    let report = self
                        .presenter
                        .last_recovery
                        .as_ref()
                        .expect("checked above");
                    this.child(Label::new(format!(
                        "Last recovery: verified={} failed={} recycled={} activated={:?}",
                        report.verified.len(),
                        report.failed.len(),
                        report.recycled.len(),
                        report.activated
                    )))
                })
                .when(self.presenter.last_cleanup.is_some(), |this| {
                    let report = self.presenter.last_cleanup.as_ref().expect("checked above");
                    this.child(Label::new(format!(
                        "Last cleanup: recycled={} kept_by_active_lease={}",
                        report.recycled.len(),
                        report.kept_by_lease.len()
                    )))
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(
                            Button::new("refresh-maintenance")
                                .label("Refresh state")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.refresh_maintenance(cx);
                                })),
                        )
                        .child(
                            Button::new("recover-generations")
                                .label("Recover interrupted")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.recover_generations(cx);
                                })),
                        )
                        .child(
                            Button::new("cleanup-retired")
                                .label("Clean retired")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.cleanup_retired_generations(cx);
                                })),
                        ),
                )
        } else {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .child(Label::new("Local index recovery").font_weight(FontWeight::SEMIBOLD))
                .child(Label::new(
                    "Open a workspace to inspect active, retired, failed, and leased generations.",
                ))
        };

        let ask_panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                Label::new("Optional model draft")
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(Label::new(
                "Generation is disabled unless consent is checked. The question, selected local evidence, protocol prompt, and model parameters will be sent to the endpoint below. The API key is read from the named environment variable and is never stored in this workspace.",
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.endpoint_input)))
                    .child(div().flex_1().child(Input::new(&self.model_input)))
                    .child(div().flex_1().child(Input::new(&self.api_key_env_input))),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.ask_input)))
                    .child(
                        Button::new("ask")
                            .label("Generate draft")
                            .on_click(cx.listener(|view, _, _, cx| view.ask(cx))),
                    ),
            )
            .child(
                Checkbox::new("ask-consent")
                    .checked(self.ask_consent)
                    .label("I consent to the outbound data described above for this endpoint and model")
                    .on_click(cx.listener(|view, checked, _, cx| {
                        view.ask_consent = *checked;
                        cx.notify();
                    })),
            );

        let mut source_rows = div().flex().flex_col().gap_1();
        let answer_status = if let Some(outcome) = &self.presenter.answer_outcome {
            for (index, evidence) in outcome.retrieved_evidence.iter().enumerate() {
                source_rows = source_rows.child(
                    Label::new(format!(
                        "[{}] {} ({})",
                        evidence.evidence_id, evidence.title, evidence.version_id
                    ))
                    .id(("answer-source", index)),
                );
            }
            if outcome.invalid_citations.is_empty() {
                "Sources below are independently generated from retrieval. Citation membership does not prove that a legal proposition is correct.".to_owned()
            } else {
                format!(
                    "Removed unsupported citations: {}. Sources are independently generated from retrieval.",
                    outcome.invalid_citations.join(", ")
                )
            }
        } else if self.presenter.answer_draft.is_empty() {
            "No generated draft. Local hybrid search remains fully available without a model."
                .to_owned()
        } else {
            "Streaming draft is not final; citations and source membership are checked only at completion."
                .to_owned()
        };
        let answer_panel = if !self.presenter.answer_draft.is_empty()
            || self.presenter.answer_outcome.is_some()
            || self.presenter.answer_streaming
        {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_md()
                .bg(cx.theme().muted)
                .child(
                    Label::new("Generated draft — human review required")
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(Label::new(answer_status))
                .child(
                    div()
                        .whitespace_normal()
                        .child(self.presenter.answer_draft.clone()),
                )
                .child(Label::new("Independent sources").font_weight(FontWeight::SEMIBOLD))
                .child(source_rows)
        } else {
            div()
        };

        let status_color = if self.presenter.phase == Some(Phase::Error) {
            cx.theme().danger
        } else {
            cx.theme().muted_foreground
        };
        let embedding_summary = match (
            self.presenter.embedding_pack.as_deref(),
            self.presenter.embedding_identity.as_deref(),
        ) {
            (Some(pack), Some(identity)) => format!("Active embedding: {identity} (pack: {pack})"),
            (None, Some(identity)) => format!("Active embedding: {identity}"),
            (_, None) => "Open a workspace to load an embedding model.".to_owned(),
        };
        let embedding_summary = if self.presenter.embedding_needs_rebuild {
            format!("{embedding_summary} · Rebuild the index before searching this model.")
        } else {
            embedding_summary
        };
        let embedding_color = if self.presenter.embedding_needs_rebuild {
            cx.theme().warning
        } else {
            cx.theme().muted_foreground
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .id("desktop-main-scroll")
            .overflow_y_scroll()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .p_4()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        Label::new("LawKB · 离线法律知识库")
                            .text_xl()
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(Label::new(
                        "混合检索：BM25 + 本地向量 + RRF；生成模型完全不参与检索。",
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            Input::new(&self.workspace_input)
                                .id("workspace-input")
                                .accessibility_id("workspace-input")
                                .aria_label("Workspace directory"),
                        ),
                    )
                    .child(
                        Button::new("pick-workspace")
                            .label("选择文件夹…")
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.pick_path(PathPicker::Workspace, window, cx);
                            })),
                    )
                    .child(
                        Button::new("open")
                            .primary()
                            .label("打开工作区")
                            .on_click(cx.listener(|view, _, _, cx| view.open_workspace(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(Label::new(
                        "Embedding model pack (optional local directory). Leave empty for default or LAWKB_EMBEDDING_PACK.",
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                div().flex_1().child(
                                    Input::new(&self.embedding_pack_input)
                                        .id("embedding-pack-input")
                                        .accessibility_id("embedding-pack-input")
                                        .aria_label("Embedding model pack"),
                                ),
                            )
                            .child(
                                Button::new("pick-embedding-pack")
                                    .label("选择文件夹…")
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.pick_path(PathPicker::EmbeddingPack, window, cx);
                                    })),
                            ),
                    )
                    .child(Label::new(embedding_summary).text_color(embedding_color)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            Input::new(&self.import_input)
                                .id("import-input")
                                .accessibility_id("import-input")
                                .aria_label("Import document"),
                        ),
                    )
                    .child(
                        Button::new("pick-import")
                            .label("选择文件…")
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.pick_path(PathPicker::Import, window, cx);
                            })),
                    )
                    .child(
                        Button::new("import")
                            .label("导入并索引")
                            .on_click(cx.listener(|view, _, _, cx| view.import_document(cx))),
                    )
                    .child(
                        Button::new("rebuild")
                            .label("重建索引")
                            .on_click(cx.listener(|view, _, _, cx| view.rebuild_index(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            Input::new(&self.query_input)
                                .id("query-input")
                                .accessibility_id("query-input")
                                .aria_label("Search query"),
                        ),
                    )
                    .child(
                        Button::new("search")
                            .primary()
                            .label("混合检索")
                            .on_click(cx.listener(|view, _, _, cx| view.search(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        Label::new("Optional metadata filters")
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_2()
                            .child(div().flex_1().child(Input::new(&self.jurisdiction_input)))
                            .child(div().flex_1().child(Input::new(&self.source_id_input)))
                            .child(div().flex_1().child(Input::new(&self.include_tags_input)))
                            .child(div().flex_1().child(Input::new(&self.exclude_tags_input)))
                            .child(
                                Button::new("clear-filters")
                                    .label("Clear filters")
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.clear_search_filters(window, cx);
                                    })),
                            ),
                    ),
            )
            .child(backup_panel)
            .child(maintenance_panel)
            .child(ask_panel)
            .child(answer_panel)
            .child(
                div()
                    .p_2()
                    .rounded_md()
                    .bg(cx.theme().muted)
                    .text_color(status_color)
                    .child(
                        Label::new(self.presenter.status.clone()).id("desktop-status"),
                    ),
            )
            .when(self.presenter.error.is_some(), |this| {
                let error = self.presenter.error.clone().unwrap_or_default();
                this.child(
                    div()
                        .p_2()
                        .rounded_md()
                        .border_1()
                        .border_color(cx.theme().danger)
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_4()
                    .flex_1()
                    .min_h(px(520.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .flex_1()
                            .min_w_0()
                            .id("search-results-scroll")
                            .overflow_y_scroll()
                            .child(Label::new("检索结果").font_weight(FontWeight::SEMIBOLD))
                            .child(results),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .flex_1()
                            .min_w_0()
                            .id("reader-scroll")
                            .overflow_y_scroll()
                            .child(Label::new("权威原文").font_weight(FontWeight::SEMIBOLD))
                            .child(reader)
                            .child(note_panel),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{PathPicker, validate_picked_path};
    use std::fs;

    #[test]
    fn picked_import_supports_text_formats_and_rejects_other_files() {
        let directory = tempfile::tempdir().unwrap();
        let markdown = directory.path().join("law.md");
        let text = directory.path().join("notes.txt");
        let unsupported = directory.path().join("scan.pdf");
        fs::write(&markdown, "# Law\n").unwrap();
        fs::write(&text, "notes").unwrap();
        fs::write(&unsupported, "pdf").unwrap();
        assert!(validate_picked_path(PathPicker::Import, &markdown).is_ok());
        assert!(validate_picked_path(PathPicker::Import, &text).is_ok());
        assert!(validate_picked_path(PathPicker::Import, &unsupported).is_err());
        assert!(validate_picked_path(PathPicker::BackupParent, directory.path()).is_ok());
        assert!(validate_picked_path(PathPicker::BackupParent, &markdown).is_err());
    }
}
