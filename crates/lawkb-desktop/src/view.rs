use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::base::Selectable as _;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::{
    ActiveTheme, Theme, ThemeMode, WindowExt as _,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    dialog::DialogButtonProps,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    label::Label,
    live_region::LiveRegion,
    sidebar::{Sidebar, SidebarMenu, SidebarMenuItem},
    slider::Slider,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, FocusHandle, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, PathPromptOptions,
    Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    div, px,
};

use crate::chat::{ChatBook, RequestKind, RequestTarget, Requests, SessionId};
use crate::preferences::HistoryFile;
use crate::presenter::{ConversationDisplay, Phase, Presenter};
use crate::service::{
    Command, DesktopService, SearchFilterDraft, WorkerEvent, build_search_filters, search_request,
};
use crate::settings::{self, Appearance, CATEGORIES, Category};
use crate::settings_controls::{Editor, SettingsControls};

pub struct DesktopView {
    settings_open: bool,
    settings_ui: SettingsControls,
    _appearance_observer: Subscription,
    chat_ui: ChatUi,
    chats: ChatBook<ParkedChat>,
    session_find: Entity<InputState>,
    _session_find_subscription: Subscription,
    _scope_subscriptions: Vec<Subscription>,
    workspace_path: Option<PathBuf>,
    workspace_has_index: bool,
    history_file: Option<HistoryFile>,
    history_notice: Option<String>,
    confirm_clear_history: bool,
    chat_focus: Option<FocusHandle>,
    limit_focus: FocusHandle,
    settings_scroll: ScrollHandle,
    workspace_input: Entity<InputState>,
    embedding_pack_input: Entity<InputState>,
    import_input: Entity<InputState>,
    backup_parent_input: Entity<InputState>,
    restore_source_input: Entity<InputState>,
    restore_parent_input: Entity<InputState>,
    jurisdiction_input: Entity<InputState>,
    source_id_input: Entity<InputState>,
    include_tags_input: Entity<InputState>,
    exclude_tags_input: Entity<InputState>,
    endpoint_input: Entity<InputState>,
    model_input: Entity<InputState>,
    api_key_env_input: Entity<InputState>,
    ask_consent: bool,
    service: DesktopService,
    presenter: Presenter,
    requests: Requests,
    global_busy: bool,
    _event_task: Task<()>,
}

#[derive(Clone)]
struct ChatUi {
    reader_focus: FocusHandle,
    citation_focus: Option<FocusHandle>,
    result_focus: Vec<FocusHandle>,
    chat_scroll: ScrollHandle,
    result_limit: Option<usize>,
    _query_submit: Rc<Subscription>,
    query_input: Entity<TextareaState>,
    note_input: Entity<InputState>,
    results_scroll: ScrollHandle,
    reader_scroll: ScrollHandle,
    reader_visible: bool,
    answer_focus: Vec<FocusHandle>,
    answer_cancel: Option<tokio::sync::watch::Sender<bool>>,
    last_scope: Option<lawkb_app::SearchRequest>,
    last_raw_query: String,
    preview_key_env: String,
}

struct ParkedChat {
    ui: ChatUi,
    display: ConversationDisplay,
}

impl ChatUi {
    fn new(window: &mut Window, cx: &mut Context<DesktopView>) -> Self {
        let query_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 6)
                .submit_on_enter(true)
                .placeholder("例如：劳动合同解除后经济补偿如何计算")
        });
        let note_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Write a note for the selected legal unit, or append a revision")
        });
        let query_submit =
            cx.subscribe_in(&query_input, window, |view, input, event, window, cx| {
                if input.entity_id() == view.chat_ui.query_input.entity_id()
                    && matches!(event, InputEvent::Change)
                {
                    view.invalidate_preview();
                    cx.notify();
                }
                if input.entity_id() == view.chat_ui.query_input.entity_id()
                    && matches!(
                        event,
                        InputEvent::PressEnter {
                            secondary: false,
                            shift: false
                        }
                    )
                    && !view.settings_open
                    && !input.read(cx).is_composing()
                {
                    view.search(window, cx);
                }
            });
        Self {
            reader_focus: cx.focus_handle(),
            citation_focus: None,
            result_focus: Vec::new(),
            chat_scroll: ScrollHandle::new(),
            results_scroll: ScrollHandle::new(),
            reader_scroll: ScrollHandle::new(),
            reader_visible: false,
            answer_focus: Vec::new(),
            answer_cancel: None,
            last_scope: None,
            last_raw_query: String::new(),
            preview_key_env: String::new(),
            result_limit: None,
            _query_submit: Rc::new(query_submit),
            query_input,
            note_input,
        }
    }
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
        let (service, mut events) = DesktopService::start();
        let event_task = cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = events.recv().await {
                if this
                    .update_in(cx, |view, window, cx| {
                        view.receive_event(event, window, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        let scope_subscriptions = [
            &jurisdiction_input,
            &source_id_input,
            &include_tags_input,
            &exclude_tags_input,
            &endpoint_input,
            &model_input,
            &api_key_env_input,
        ]
        .into_iter()
        .map(|input| {
            cx.subscribe(input, |view, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    view.invalidate_preview();
                    cx.notify();
                }
            })
        })
        .collect();
        let settings_ui = SettingsControls::new(window, cx);
        endpoint_input.update(cx, |input, cx| {
            input.set_value(settings_ui.saved_model.endpoint.clone(), window, cx)
        });
        model_input.update(cx, |input, cx| {
            input.set_value(settings_ui.saved_model.model.clone(), window, cx)
        });
        api_key_env_input.update(cx, |input, cx| {
            input.set_value(settings_ui.saved_model.api_key_env.clone(), window, cx)
        });

        Self::apply_appearance(&settings_ui.ui, window, cx);
        let appearance_observer = cx.observe_window_appearance(window, |view, window, cx| {
            if view.settings_ui.ui.appearance == Appearance::System {
                Self::apply_appearance(&view.settings_ui.ui, window, cx);
            }
        });
        let chat_ui = ChatUi::new(window, cx);
        let session_find = cx.new(|cx| InputState::new(window, cx).placeholder("查找会话"));
        let session_find_subscription =
            cx.subscribe(&session_find, |_, _, _: &InputEvent, cx| cx.notify());
        Self {
            settings_open: false,
            settings_ui,
            _appearance_observer: appearance_observer,
            chat_ui,
            chats: ChatBook::default(),
            session_find,
            _session_find_subscription: session_find_subscription,
            _scope_subscriptions: scope_subscriptions,
            workspace_path: None,
            workspace_has_index: false,
            history_file: None,
            history_notice: None,
            confirm_clear_history: false,
            chat_focus: None,
            limit_focus: cx.focus_handle(),
            settings_scroll: ScrollHandle::new(),
            workspace_input,
            embedding_pack_input,
            import_input,
            backup_parent_input,
            restore_source_input,
            restore_parent_input,
            jurisdiction_input,
            source_id_input,
            include_tags_input,
            exclude_tags_input,
            endpoint_input,
            model_input,
            api_key_env_input,
            ask_consent: false,
            service,
            presenter: Presenter::default(),
            requests: Requests::default(),
            global_busy: false,
            _event_task: event_task,
        }
    }

    fn invalidate_preview(&mut self) {
        self.ask_consent = false;
        self.requests.stop(self.presenter.last_preview_request);
        self.presenter.last_preview_request = 0;
        self.presenter.answer_preview = None;
    }

    fn receive_event(&mut self, event: WorkerEvent, window: &mut Window, cx: &mut Context<Self>) {
        let scope = match &event {
            WorkerEvent::RequestBound { request_id, .. } => Some((*request_id, false)),
            WorkerEvent::AnswerPreview { request_id, .. } => Some((*request_id, true)),
            WorkerEvent::Search { request_id, .. }
            | WorkerEvent::Failed {
                request_id: Some(request_id),
                ..
            } => Some((*request_id, true)),
            WorkerEvent::Answer { request_id, event } => Some((
                *request_id,
                matches!(
                    event,
                    lawkb_app::AnswerEvent::Completed(_) | lawkb_app::AnswerEvent::Failed(_)
                ),
            )),
            _ => None,
        };
        if let Some((id, terminal)) = scope {
            let Some(target) = self.requests.route(id, terminal) else {
                return;
            };
            if let WorkerEvent::RequestBound {
                answer: false,
                info,
                ..
            } = &event
            {
                if target.session == self.chats.active() {
                    if let Some(scope) = &mut self.chat_ui.last_scope {
                        scope.limit = info.result_limit;
                    }
                } else if let Some(parked) = self.chats.parked_mut(target.session) {
                    if let Some(scope) = &mut parked.ui.last_scope {
                        scope.limit = info.result_limit;
                    }
                }
            }
            let response = match &event {
                WorkerEvent::Search { outcome, .. } => Some(if outcome.hits.is_empty() {
                    "没有本地命中".to_owned()
                } else if outcome.evidence_status == lawkb_app::EvidenceStatus::Insufficient {
                    "证据不足，已阻止生成".to_owned()
                } else {
                    let labels = outcome
                        .hits
                        .iter()
                        .map(|hit| hit.title.as_str())
                        .collect::<Vec<_>>()
                        .join("；");
                    format!("本地证据 {} 条：{labels}", outcome.hits.len())
                }),
                WorkerEvent::Answer {
                    event: lawkb_app::AnswerEvent::Completed(outcome),
                    ..
                } => Some(outcome.draft.clone()),
                _ => None,
            };
            if target.session == self.chats.active() {
                self.presenter.apply(event);
                self.chat_ui.answer_focus.resize_with(
                    self.presenter
                        .answer_outcome
                        .as_ref()
                        .map_or(0, |o| o.retrieved_evidence.len()),
                    || cx.focus_handle(),
                );
                if terminal && target.kind == RequestKind::Answer {
                    self.chat_ui.answer_cancel = None;
                }
                self.chat_ui.result_focus.resize_with(
                    self.presenter
                        .search
                        .as_ref()
                        .map_or(0, |outcome| outcome.hits.len()),
                    || cx.focus_handle(),
                );
            } else if let Some(parked) = self.chats.parked_mut(target.session) {
                std::mem::swap(&mut self.presenter.conversation, &mut parked.display);
                self.presenter.apply(event);
                std::mem::swap(&mut self.presenter.conversation, &mut parked.display);
                parked.ui.answer_focus.resize_with(
                    parked
                        .display
                        .answer_outcome
                        .as_ref()
                        .map_or(0, |o| o.retrieved_evidence.len()),
                    || cx.focus_handle(),
                );
                if terminal && target.kind == RequestKind::Answer {
                    parked.ui.answer_cancel = None;
                }
                parked.ui.result_focus.resize_with(
                    parked
                        .display
                        .search
                        .as_ref()
                        .map_or(0, |outcome| outcome.hits.len()),
                    || cx.focus_handle(),
                );
            } else {
                return;
            }
            if let Some(response) = response {
                self.chats
                    .record_response(target.session, target.turn, response);
                self.save_history();
            }
        } else {
            match &event {
                WorkerEvent::SavedWorkspace(path)
                    if self.workspace_input.read(cx).value().is_empty() =>
                {
                    self.workspace_input.update(cx, |input, cx| {
                        input.set_value(path.display().to_string(), window, cx)
                    });
                }
                WorkerEvent::Restored { restored_dir, .. } => {
                    self.workspace_input.update(cx, |input, cx| {
                        input.set_value(restored_dir.display().to_string(), window, cx)
                    });
                }
                _ => {}
            }
            match &event {
                WorkerEvent::Opened {
                    path,
                    active_generation,
                    ..
                } => self.accept_workspace(path, *active_generation, window, cx),
                WorkerEvent::Restored { restored_dir, .. } => {
                    self.accept_workspace(restored_dir, true, window, cx)
                }
                WorkerEvent::Imported { .. } | WorkerEvent::Indexed { .. } => {
                    self.workspace_has_index = true
                }
                _ => {}
            }
            if !matches!(
                event,
                WorkerEvent::SavedWorkspace(_)
                    | WorkerEvent::TuningReady(_)
                    | WorkerEvent::PreferenceWarning(_)
            ) {
                self.global_busy = false;
            }
            self.presenter.apply(event);
            self.chat_ui.result_focus.resize_with(
                self.presenter
                    .search
                    .as_ref()
                    .map_or(0, |outcome| outcome.hits.len()),
                || cx.focus_handle(),
            );
        }
        crate::startup_log(format!("desktop status: {}", self.presenter.status));
        if let Some(error) = &self.presenter.error {
            crate::startup_log(format!("desktop error: {error}"));
        }
        cx.notify();
    }

    fn stop_answer(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = self.chat_ui.answer_cancel.take() {
            let _ = cancel.send(true);
        }
        self.requests.stop(self.presenter.last_answer_request);
        self.presenter.last_answer_request = 0;
        self.presenter.answer_streaming = false;
        self.presenter.answer_outcome = None;
        self.presenter.status = "已停止生成；保留本地证据，未完成草稿不作为法律回答".into();
        self.presenter.phase = Some(Phase::Ready);
        cx.notify();
    }

    fn accept_workspace(
        &mut self,
        path: &Path,
        active_index: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let identity = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        if self.workspace_path.as_ref() != Some(&identity) {
            self.requests.reset_workspace();
            // An initial, unbound draft belongs to the user's first workspace.
            // Never show the contents of a different previously bound workspace.
            if self.workspace_path.is_some() {
                self.chats.reset_workspace();
                self.chat_ui = ChatUi::new(window, cx);
                self.chat_focus = None;
                self.presenter.conversation = ConversationDisplay::default();
                self.session_find
                    .update(cx, |input, cx| input.set_value("", window, cx));
                self.clear_search_filters(window, cx);
            }
            self.history_file = None;
            self.history_notice = None;
            self.confirm_clear_history = false;
            match HistoryFile::load(&identity) {
                Ok((file, archive)) => {
                    self.history_file = Some(file);
                    if let Some(archive) = archive {
                        if let Some(restored) = ChatBook::restore(archive, || ParkedChat {
                            ui: ChatUi::new(window, cx),
                            display: ConversationDisplay::default(),
                        }) {
                            self.chats = restored;
                        }
                    }
                }
                Err(error) => {
                    self.history_notice = Some(format!("历史文件无法安全读取，原件保留：{error}"))
                }
            }
            self.workspace_path = Some(identity);
            self.ask_consent = false;
        }
        self.workspace_has_index = active_index;
    }

    fn can_change_chat(&self, cx: &Context<Self>) -> bool {
        !self.global_busy && !self.chat_ui.query_input.read(cx).is_composing()
    }

    fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_change_chat(cx) {
            return;
        }
        self.chats.new_session(ParkedChat {
            ui: self.chat_ui.clone(),
            display: std::mem::take(&mut self.presenter.conversation),
        });
        self.chat_ui = ChatUi::new(window, cx);
        self.presenter.status = "新对话 · 仅检索本地资料".into();
        self.save_history();
        self.ask_consent = false;
        self.session_find
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.chat_ui
            .query_input
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    fn select_chat(&mut self, id: SessionId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_change_chat(cx) || !self.chats.can_switch(id) {
            return;
        }
        let current = ParkedChat {
            ui: self.chat_ui.clone(),
            display: std::mem::take(&mut self.presenter.conversation),
        };
        let stored = match self.chats.switch(id, current) {
            Ok(next) | Err(next) => next,
        };
        self.chat_ui = stored.ui;
        self.presenter.conversation = stored.display;
        self.invalidate_preview();
        self.save_history();
        self.ask_consent = false;
        self.chat_ui
            .query_input
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    fn save_history(&mut self) {
        if let Some(file) = &mut self.history_file
            && file.enabled()
        {
            self.history_notice = file
                .save(&self.chats.archive())
                .err()
                .map(|error| format!("保存历史失败，原文件保留：{error}"));
        }
    }

    fn enable_history(&mut self, cx: &mut Context<Self>) {
        if let Some(file) = &mut self.history_file {
            self.history_notice = file
                .save(&self.chats.archive())
                .err()
                .map(|error| format!("保存历史失败，原文件保留：{error}"));
        }
        cx.notify();
    }

    fn clear_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_change_chat(cx) || !self.requests.is_empty() {
            self.history_notice = Some("请等待或停止当前请求后清除历史。".into());
            cx.notify();
            return;
        }
        if self.workspace_path.is_some() && self.history_file.is_none() {
            self.history_notice = Some("历史文件未能读取，未删除原件。".into());
            cx.notify();
            return;
        }
        if !self.confirm_clear_history {
            self.confirm_clear_history = true;
            cx.notify();
            return;
        }
        self.confirm_clear_history = false;
        if let Some(file) = &mut self.history_file {
            if let Err(error) = file.clear() {
                self.history_notice = Some(format!("无法清除历史，保留原文件：{error}"));
                cx.notify();
                return;
            }
        }
        self.chats.reset_workspace();
        self.chat_ui = ChatUi::new(window, cx);
        self.presenter.conversation = ConversationDisplay::default();
        self.chat_focus = None;
        self.ask_consent = false;
        self.history_notice = Some("已清除当前工作区会话历史；后续仅本次使用。".into());
        self.session_find
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.chat_ui
            .query_input
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    fn history_context_panel(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let mut rows = div().flex().flex_col().gap_2();
        for (index, question) in self.chats.active_questions().iter().enumerate() {
            let submitted = self
                .chats
                .active_responses()
                .get(index)
                .and_then(Option::as_deref);
            rows = rows.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .bg(cx.theme().muted)
                    .child(Label::new(format!("历史问题 {}：{question}", index + 1)))
                    .when_some(submitted, |el, response| {
                        el.child(div().whitespace_normal().child(response.to_owned()))
                    })
                    .child(
                        Checkbox::new(("include-context", index))
                            .label("纳入下一次本地检索")
                            .checked(self.chats.included_context(index))
                            .on_click(cx.listener(move |view, checked, _, cx| {
                                view.chats.set_context(index, *checked);
                                view.ask_consent = false;
                                cx.notify();
                            })),
                    ),
            );
        }
        div().flex().flex_col().gap_2()
            .when(!self.chats.active_questions().is_empty(), |el| el
                .child(Label::new("历史问题和结果摘要 · 非当前有效证据；选中的历史问题仅用于下一次本地检索，外部生成不会自动使用。"))
                .child(div().id("session-history").max_h(px(200.)).overflow_y_scroll().child(rows)))
    }

    fn session_panel(&self, compact: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let filter = self.session_find.read(cx).value();
        let active = self.chats.active();
        let disabled = !self.can_change_chat(cx);
        let menu =
            SidebarMenu::new().children(self.chats.visible(filter.as_ref()).map(|session| {
                let id = session.id;
                let selected = id == active;
                SidebarMenuItem::new(session.title.clone())
                    .id(format!("chat-{id}"))
                    .accessibility_label(if selected {
                        format!("当前会话：{}", session.title)
                    } else {
                        session.title.clone()
                    })
                    .active(selected)
                    .disable(disabled)
                    .on_click(
                        cx.listener(move |view, _, window, cx| view.select_chat(id, window, cx)),
                    )
            }));
        div()
            .id("chat-sessions")
            .flex()
            .flex_col()
            .gap_2()
            .when(compact, |el| el.w_full())
            .when(!compact, |el| el.w(px(210.0)).flex_shrink_0())
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().border)
            .child(
                Label::new(
                    if self.history_file.as_ref().is_some_and(HistoryFile::enabled) {
                        "会话 · 保存在本地"
                    } else {
                        "会话 · 本次运行"
                    },
                )
                .font_weight(FontWeight::SEMIBOLD),
            )
            .when(
                self.history_file.as_ref().is_some_and(|f| !f.enabled()),
                |el| {
                    el.child(Label::new(
                        "默认不保存；开启后保留已提交的问题和结果摘要，不保存未提交草稿或授权。",
                    ))
                    .child(
                        Button::new("enable-local-history")
                            .label("在此工作区保存历史")
                            .disabled(disabled)
                            .on_click(cx.listener(|view, _, _, cx| view.enable_history(cx))),
                    )
                },
            )
            .when(self.confirm_clear_history, |el| {
                el.child(Label::new(
                    "确认清除当前工作区历史，包括本次会话，不可撤销。",
                ))
                .child(
                    Button::new("cancel-clear-history")
                        .label("取消清除")
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.confirm_clear_history = false;
                            cx.notify();
                        })),
                )
            })
            .child(
                Button::new("clear-local-history")
                    .label(if self.confirm_clear_history {
                        "确认清除历史"
                    } else {
                        "清除会话历史"
                    })
                    .disabled(
                        disabled || self.workspace_path.is_none() && self.history_file.is_none(),
                    )
                    .on_click(cx.listener(|view, _, window, cx| view.clear_history(window, cx))),
            )
            .when_some(self.history_notice.as_ref(), |el, notice| {
                el.child(Label::new(notice.clone()))
            })
            .child(
                Button::new("new-chat")
                    .label("新建会话")
                    .disabled(disabled)
                    .on_click(cx.listener(|view, _, window, cx| view.new_chat(window, cx))),
            )
            .child(
                Input::new(&self.session_find)
                    .id("find-chat")
                    .accessibility_id("find-chat")
                    .aria_label("查找会话"),
            )
            .child(
                div()
                    .id("chat-list")
                    // Sidebar owns a virtual list and needs a definite height.
                    // max-height alone collapsed its h_full() list to zero.
                    .h(px(250.0))
                    .flex_shrink_0()
                    .child(Sidebar::new("session-sidebar").w_full().child(menu)),
            )
            .when(self.chats.visible(filter.as_ref()).next().is_none(), |el| {
                el.child(Label::new("没有匹配的会话"))
            })
    }

    fn send(&mut self, label: &str, command: Command, cx: &mut Context<Self>) {
        if self.global_busy {
            return;
        }
        self.global_busy = true;
        crate::startup_log(format!("desktop command: {label}"));
        self.presenter.begin_operation(label);
        if let Err(message) = self.service.send(command) {
            self.global_busy = false;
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

    fn apply_local_model(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.workspace_path.clone() else {
            self.settings_ui.notice = Some("请先打开工作区，再应用本地模型包".into());
            cx.notify();
            return;
        };
        let pack = self.embedding_pack_input.read(cx).value().trim().to_owned();
        let embedding_pack = (!pack.is_empty()).then(|| PathBuf::from(pack));
        self.invalidate_preview();
        self.send(
            "Opening workspace with requested local model...",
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

    fn apply_appearance(
        pref: &settings::UiPreferences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mode = match pref.appearance {
            Appearance::System => ThemeMode::from(window.appearance()),
            Appearance::Light => ThemeMode::Light,
            Appearance::Dark => ThemeMode::Dark,
        };
        Theme::change(mode, None, cx);
        let size = px(16.0 * f32::from(pref.zoom_percent) / 100.0);
        window.set_rem_size(size);
        Theme::update(cx, |theme| {
            theme.font_size = size;
            theme.mono_font_size = px(13.0 * f32::from(pref.zoom_percent) / 100.0);
            if pref.high_contrast {
                let (bg, fg, accent, muted) = if mode.is_dark() {
                    (0x000000, 0xffffff, 0xffff00, 0x101010)
                } else {
                    (0xffffff, 0x000000, 0x000080, 0xf5f5f5)
                };
                let bg = gpui_kit::rgb(bg).into();
                let fg = gpui_kit::rgb(fg).into();
                let accent = gpui_kit::rgb(accent).into();
                let muted = gpui_kit::rgb(muted).into();
                let c = &mut theme.colors;
                c.background = bg;
                c.foreground = fg;
                c.border = fg;
                c.input = fg;
                c.ring = accent;
                c.muted = muted;
                c.muted_foreground = fg;
                c.sidebar = bg;
                c.sidebar_foreground = fg;
                c.sidebar_border = fg;
                c.primary = accent;
                c.primary_foreground = bg;
                c.link = accent;
                c.button = muted;
                c.button_foreground = fg;
                c.button_hover = muted;
                c.button_active = muted;
                c.button_primary = accent;
                c.button_primary_foreground = bg;
                c.button_primary_hover = accent;
                c.button_primary_active = accent;
                c.sidebar_accent = accent;
                c.sidebar_accent_foreground = bg;
            }
        });
        gpui_kit::base::set_reduce_motion_preference(
            if pref.reduce_motion {
                gpui_kit::base::ReduceMotionPreference::Reduce
            } else {
                gpui_kit::base::ReduceMotionPreference::System
            },
            cx,
        );
    }

    fn connection_draft(&self, cx: &Context<Self>) -> settings::ModelPreferences {
        settings::ModelPreferences {
            schema_version: 1,
            endpoint: self.endpoint_input.read(cx).value().trim().to_owned(),
            model: self.model_input.read(cx).value().trim().to_owned(),
            api_key_env: self.api_key_env_input.read(cx).value().trim().to_owned(),
        }
    }
    fn settings_dirty(&self, cx: &Context<Self>) -> bool {
        self.settings_ui.dirty(cx) || self.connection_draft(cx) != self.settings_ui.saved_model
    }
    pub(crate) fn settings_query_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.settings_ui.search.read(cx).value();
        let fields = self
            .settings_ui
            .tuning
            .as_ref()
            .map_or_else(Vec::new, |form| form.file.preset().fields());
        if !self.settings_ui.category.matches(query.as_ref(), &fields)
            && let Some(category) = CATEGORIES
                .into_iter()
                .find(|cat| cat.matches(query.as_ref(), &fields))
        {
            self.settings_ui.category = category;
        }
        cx.notify();
    }

    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_ui.error_path = None;
        let connection = self.connection_draft(cx);
        if let Err(error) = connection.validate() {
            self.settings_ui.category = Category::Models;
            self.settings_ui.notice = Some(format!("模型连接配置无效：{error}"));
            self.endpoint_input
                .read(cx)
                .focus_handle(cx)
                .focus(window, cx);
            cx.notify();
            return;
        }
        let delta = if let Some(form) = &self.settings_ui.tuning {
            if form.dirty(cx) {
                match form.delta(cx) {
                    Ok(delta) => Some(delta),
                    Err(error) => {
                        self.settings_ui.notice = Some(error.message);
                        self.settings_ui.error_path = error.path;
                        if let Some(path) = self.settings_ui.error_path.as_deref() {
                            if let Some(category) = Category::of_field(path) {
                                self.settings_ui.category = category;
                            }
                            self.settings_ui
                                .search
                                .update(cx, |input, cx| input.set_value("", window, cx));
                            if let Some(row) = form.rows.iter().find(|row| row.field.path == path) {
                                match &row.editor {
                                    Editor::Scalar { input, .. } => {
                                        input.read(cx).focus_handle(cx).focus(window, cx)
                                    }
                                    Editor::List { raw, .. } => {
                                        raw.read(cx).focus_handle(cx).focus(window, cx)
                                    }
                                }
                            }
                        }
                        cx.notify();
                        return;
                    }
                }
            } else {
                None
            }
        } else {
            None
        };
        let mut changed = false;
        if let Some(delta) = delta {
            if let Some(form) = &mut self.settings_ui.tuning {
                match form.file.save(&delta) {
                    Ok(()) => {
                        self.presenter.configured_limit =
                            Some(form.file.effective().search.result_limit);
                        self.chat_ui.result_limit = None;
                        form.synchronize(window, cx);
                        self.invalidate_preview();
                        changed = true;
                    }
                    Err(error) => {
                        self.settings_ui.notice =
                            Some(format!("保存调优失败，原文件保留：{error}"));
                        cx.notify();
                        return;
                    }
                }
            }
        }
        if self.settings_ui.ui != self.settings_ui.saved_ui {
            if let Some(file) = &mut self.settings_ui.ui_file {
                match file.save(&self.settings_ui.ui) {
                    Ok(()) => {
                        self.settings_ui.saved_ui = self.settings_ui.ui.clone();
                        changed = true;
                    }
                    Err(error) => {
                        self.settings_ui.notice =
                            Some(format!("界面偏好未保存；已完成的独立调优保存保留：{error}"));
                        cx.notify();
                        return;
                    }
                }
            } else {
                self.settings_ui.notice = Some("界面偏好文件不可用，原件保留".into());
                cx.notify();
                return;
            }
        }
        if connection != self.settings_ui.saved_model {
            if let Some(file) = &mut self.settings_ui.model_file {
                match file.save(&connection) {
                    Ok(()) => {
                        self.settings_ui.saved_model = connection;
                        changed = true;
                    }
                    Err(error) => {
                        self.settings_ui.notice =
                            Some(format!("模型连接未保存，原文件保留：{error}"));
                        cx.notify();
                        return;
                    }
                }
            } else {
                self.settings_ui.notice = Some("模型连接配置不可用，原件保留".into());
                cx.notify();
                return;
            }
        }
        if changed {
            self.invalidate_preview();
        }
        self.settings_ui.notice =
            Some("保存完成；仍停留在当前分类，下次请求使用已保存调优。".into());
        cx.notify();
    }

    fn discard_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_ui.ui = self.settings_ui.saved_ui.clone();
        let saved = self.settings_ui.saved_model.clone();
        self.endpoint_input
            .update(cx, |input, cx| input.set_value(saved.endpoint, window, cx));
        self.model_input
            .update(cx, |input, cx| input.set_value(saved.model, window, cx));
        self.api_key_env_input.update(cx, |input, cx| {
            input.set_value(saved.api_key_env, window, cx)
        });

        Self::apply_appearance(&self.settings_ui.ui, window, cx);
        if let Some(form) = &self.settings_ui.tuning {
            form.set_values(&form.saved, window, cx);
        }
        self.settings_ui.error_path = None;
        self.settings_ui.notice = Some("已放弃未保存更改".into());
    }

    fn finish_page_switch(&mut self, settings: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = settings;
        if settings {
            self.chat_focus = window.focused(cx);
            self.settings_ui.category = Category::Workspace;
            self.settings_ui
                .search
                .update(cx, |input, cx| input.set_value("", window, cx));
            self.workspace_input
                .read(cx)
                .focus_handle(cx)
                .focus(window, cx);
        } else {
            self.chat_focus
                .take()
                .unwrap_or_else(|| self.chat_ui.query_input.read(cx).focus_handle(cx))
                .focus(window, cx);
        }
        cx.notify();
    }

    fn switch_page(&mut self, settings: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open == settings {
            return;
        }
        if !settings && self.settings_dirty(cx) {
            if self.settings_ui.leave_pending {
                return;
            }
            self.settings_ui.leave_pending = true;
            let view = cx.entity();
            window.open_alert_dialog(cx, move |dialog, _, _| {
                let accept = view.clone();
                let cancel = view.clone();
                let close = view.clone();
                dialog
                    .confirm()
                    .title("有未保存的设置")
                    .description("离开会放弃本次未保存的界面偏好、连接和调优草稿，不影响资料库。")
                    .button_props(
                        DialogButtonProps::default()
                            .ok_text("放弃并返回")
                            .cancel_text("继续编辑")
                            .show_cancel(true),
                    )
                    .on_ok(move |_, window, cx| {
                        accept.update(cx, |view, cx| {
                            view.settings_ui.leave_pending = false;
                            view.discard_settings(window, cx);
                            view.finish_page_switch(false, window, cx);
                        });
                        true
                    })
                    .on_cancel(move |_, _, cx| {
                        cancel.update(cx, |view, cx| {
                            view.settings_ui.leave_pending = false;
                            cx.notify();
                        });
                        true
                    })
                    .on_close(move |_, _, cx| {
                        close.update(cx, |view, cx| {
                            view.settings_ui.leave_pending = false;
                            cx.notify();
                        });
                    })
            });
            return;
        }
        self.finish_page_switch(settings, window, cx);
    }

    fn navigation_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.is_held || self.chat_ui.query_input.read(cx).is_composing() {
            return;
        }
        let key = &event.keystroke;
        let m = &key.modifiers;
        if self.settings_open && (m.control || m.platform) && key.key == "s" {
            self.save_settings(window, cx);
        } else if self.settings_open && (m.control || m.platform) && key.key == "f" {
            self.settings_ui
                .search
                .read(cx)
                .focus_handle(cx)
                .focus(window, cx);
        } else if key.key == "f6" && !m.control && !m.platform && !m.alt {
            let mut stops = if self.settings_open {
                let mut stops = vec![self.settings_ui.search.read(cx).focus_handle(cx)];
                match self.settings_ui.category {
                    Category::Workspace => {
                        stops.push(self.workspace_input.read(cx).focus_handle(cx))
                    }
                    Category::Search => stops.push(self.limit_focus.clone()),
                    Category::Index => {
                        stops.push(self.backup_parent_input.read(cx).focus_handle(cx))
                    }
                    Category::Models => stops.push(self.endpoint_input.read(cx).focus_handle(cx)),
                    Category::Tuning => {
                        stops.push(self.settings_ui.transfer_path.read(cx).focus_handle(cx))
                    }
                    _ => {}
                }
                if let Some(form) = &self.settings_ui.tuning {
                    let query = self.settings_ui.search.read(cx).value();
                    let category = self.settings_ui.category;
                    if let Some(row) = form.rows.iter().find(|row| {
                        Category::of_field(&row.field.path) == Some(category)
                            && (category.label().contains(query.as_ref())
                                || category.keywords().contains(query.as_ref())
                                || settings::field_matches(&row.field, query.as_ref()))
                            && !(form.file.preset().evidence_locked()
                                && row.field.scope == lawkb_app::tuning::Scope::Evidence)
                    }) {
                        stops.push(match &row.editor {
                            Editor::Scalar { input, .. } => input.read(cx).focus_handle(cx),
                            Editor::List { raw, .. } => raw.read(cx).focus_handle(cx),
                        });
                    }
                }
                stops
            } else {
                let mut stops = vec![self.chat_ui.query_input.read(cx).focus_handle(cx)];
                if self.presenter.search.as_ref().is_some_and(|result| {
                    result.evidence_status != lawkb_app::EvidenceStatus::Insufficient
                }) && let Some(first) = self.chat_ui.result_focus.first()
                {
                    stops.push(first.clone());
                }
                if self.presenter.selected_block.is_some()
                    && (window.viewport_size().width >= px(1000.0) || self.chat_ui.reader_visible)
                {
                    stops.push(self.chat_ui.reader_focus.clone());
                }
                stops
            };
            if m.shift {
                stops.reverse();
            }
            let next = stops
                .iter()
                .position(|handle| handle.is_focused(window))
                .map_or(0, |index| (index + 1) % stops.len());
            stops[next].focus(window, cx);
        } else if (m.control || m.platform) && key.key == "," {
            self.switch_page(true, window, cx);
        } else if self.settings_open
            && ((m.alt && key.key == "left")
                || (m.platform && key.key == "[")
                || key.key == "escape")
        {
            self.switch_page(false, window, cx);
        } else if self.chat_ui.reader_focus.is_focused(window) && key.key == "escape" {
            self.close_reader(window, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn close_reader(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_ui.reader_visible = false;
        self.chat_ui
            .citation_focus
            .take()
            .unwrap_or_else(|| self.chat_ui.query_input.read(cx).focus_handle(cx))
            .focus(window, cx);
        cx.notify();
    }

    fn current_limit(&self) -> usize {
        self.chat_ui
            .result_limit
            .or(self.presenter.configured_limit)
            .unwrap_or(lawkb_app::tuning::DEFAULT_RESULT_LIMIT)
    }

    fn limit_controls(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let limit = self.current_limit();
        let label = if self.chat_ui.result_limit.is_some() {
            format!("检索结果数 {limit} 条 · 临时调整，仅用于本地检索")
        } else {
            format!("检索结果数 {limit} 条 · 跟随调优配置")
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(LiveRegion::new("limit-value", label))
            .child(
                Button::new("less-results")
                    .track_focus(&self.limit_focus)
                    .label("减少一条")
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.chat_ui.result_limit =
                            Some(view.current_limit().saturating_sub(1).max(1));
                        cx.notify();
                    })),
            )
            .child(
                Button::new("more-results")
                    .label("增加一条")
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.chat_ui.result_limit = Some((view.current_limit() + 1).min(100));
                        cx.notify();
                    })),
            )
            .child(
                Button::new("default-results")
                    .label("跟随调优配置")
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.chat_ui.result_limit = None;
                        cx.notify();
                    })),
            )
    }

    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.workspace_path.is_none() || !self.workspace_has_index {
            self.local_error(
                "请先在资料设置中打开工作区、导入文件并建立索引，草稿会保留。",
                cx,
            );
            self.switch_page(true, window, cx);
            return;
        }
        let query = self.chat_ui.query_input.read(cx).value().trim().to_owned();
        if query.is_empty() {
            self.presenter.apply(WorkerEvent::Failed {
                request_id: None,
                message: "enter a search question first".into(),
            });
            cx.notify();
            return;
        }
        if self.global_busy {
            return;
        }
        let filters = self.current_filters(cx);
        if self.chat_ui.answer_cancel.is_some() {
            self.stop_answer(cx);
        }
        self.invalidate_preview();
        self.presenter.answer_draft.clear();
        self.presenter.answer_outcome = None;
        self.chat_ui.answer_focus.clear();
        self.chat_ui.reader_visible = false;
        let retrieval_query = self.chats.contextual_question(&query);
        self.chat_ui.last_raw_query = query.clone();
        let scope = search_request(retrieval_query, filters, self.current_limit());
        self.chat_ui.last_scope = Some(scope.clone());
        self.ask_consent = false;
        let turn = self.chats.record_question(query);
        let request_id = self.requests.start(RequestTarget {
            session: self.chats.active(),
            turn,
            kind: RequestKind::Search,
        });
        self.save_history();
        self.presenter.begin_search(request_id);
        if let Err(message) = self.service.send(Command::Search {
            limit: self.chat_ui.result_limit,
            request_id,
            scope,
        }) {
            self.requests.stop(request_id);
            self.presenter.apply(WorkerEvent::Failed {
                request_id: Some(request_id),
                message,
            });
        }
        cx.notify();
    }

    fn current_filters(&self, cx: &Context<Self>) -> lawkb_app::SearchFilters {
        build_search_filters(&SearchFilterDraft {
            jurisdiction: self.jurisdiction_input.read(cx).value().to_string(),
            source_id: self.source_id_input.read(cx).value().to_string(),
            include_tags: self.include_tags_input.read(cx).value().to_string(),
            exclude_tags: self.exclude_tags_input.read(cx).value().to_string(),
        })
    }

    fn verified_scope(&self, cx: &Context<Self>) -> Option<(lawkb_app::SearchRequest, String)> {
        let scope = self.chat_ui.last_scope.as_ref()?;
        let snapshot = self.presenter.search_snapshot.as_ref()?;
        let result = self.presenter.search.as_ref()?;
        if self.presenter.last_search_request == 0
            || result.evidence_status != lawkb_app::EvidenceStatus::Sufficient
            || result.hits.is_empty()
            || self.chat_ui.last_raw_query != self.chat_ui.query_input.read(cx).value().trim()
            || scope.filters != self.current_filters(cx)
            || scope.limit != self.current_limit()
            || self
                .chats
                .active_questions()
                .iter()
                .enumerate()
                .any(|(i, _)| self.chats.included_context(i))
        {
            return None;
        }
        Some((scope.clone(), snapshot.fingerprint.clone()))
    }

    fn model_profile_values(&self, cx: &Context<Self>) -> (String, String, String) {
        (
            self.endpoint_input.read(cx).value().trim().to_owned(),
            self.model_input.read(cx).value().trim().to_owned(),
            self.api_key_env_input.read(cx).value().trim().to_owned(),
        )
    }

    fn prepare_answer(&mut self, cx: &mut Context<Self>) {
        if self.global_busy {
            return;
        }
        self.ask_consent = false;
        self.presenter.answer_preview = None;
        let Some((scope, expected_snapshot)) = self.verified_scope(cx) else {
            self.local_error(
                "请先按当前问题、上下文和筛选条件完成一次充分的本地检索，再预览外发证据。",
                cx,
            );
            return;
        };
        let (endpoint, model, env) = self.model_profile_values(cx);
        if endpoint.is_empty() || model.is_empty() {
            self.local_error("请先在设置中配置模型服务地址和模型 ID。", cx);
            return;
        }
        self.chat_ui.preview_key_env = env;
        let turn = self.chats.active_questions().len().saturating_sub(1);
        let request_id = self.requests.start(RequestTarget {
            session: self.chats.active(),
            turn,
            kind: RequestKind::Preview,
        });
        self.presenter.begin_preview(request_id);
        if let Err(message) = self.service.send(Command::PrepareAnswer {
            request_id,
            scope,
            expected_snapshot,
            endpoint,
            model,
        }) {
            self.requests.stop(request_id);
            self.presenter.apply(WorkerEvent::AnswerPreview {
                request_id,
                result: Err(message),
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

    fn show_block(
        &mut self,
        block_id: lawkb_app::BlockRevisionId,
        expected_version: lawkb_app::LegalVersionId,
        cx: &mut Context<Self>,
    ) {
        self.send(
            "Loading authoritative text...",
            Command::Show {
                block_id,
                expected_version,
            },
            cx,
        );
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        if self.global_busy {
            return;
        }
        let Some((scope, fingerprint)) = self.verified_scope(cx) else {
            self.ask_consent = false;
            self.presenter.answer_preview = None;
            self.local_error("本地查询状态已变化，请重新检索并预览。", cx);
            return;
        };
        let Some(preview) = self.presenter.answer_preview.clone() else {
            self.local_error("请先在本地预览准确的外发内容。", cx);
            return;
        };
        let (endpoint, model, api_key_env) = self.model_profile_values(cx);
        let profile = lawkb_app::ModelProfile::new(&endpoint, &model, None, 60);
        let same_scope = scope.query == preview.scope.query
            && scope.filters == preview.scope.filters
            && scope.as_of == preview.scope.as_of
            && scope.retrieval_strategy == preview.scope.retrieval_strategy
            && scope.limit == preview.bound_result_limit
            && fingerprint == preview.snapshot_fingerprint;
        if !same_scope
            || api_key_env != self.chat_ui.preview_key_env
            || profile.as_ref().map_or(true, |profile| {
                profile.consent_fingerprint() != preview.profile_fingerprint
            })
        {
            self.ask_consent = false;
            self.presenter.answer_preview = None;
            self.local_error("外发目标、查询范围或配置已改变，请重新预览并明确确认。", cx);
            return;
        }
        if !self.ask_consent {
            self.local_error("请先阅读预览并明确同意本次外发。", cx);
            return;
        }
        if self.chat_ui.answer_cancel.is_some() {
            self.stop_answer(cx);
        }
        let turn = self.chats.active_questions().len().saturating_sub(1);
        let request_id = self.requests.start(RequestTarget {
            session: self.chats.active(),
            turn,
            kind: RequestKind::Answer,
        });
        let (cancel, cancelled) = tokio::sync::watch::channel(false);
        self.chat_ui.answer_cancel = Some(cancel);
        self.presenter.begin_answer(request_id);
        self.presenter.answer_preview = None;
        let consent = std::mem::take(&mut self.ask_consent);
        if let Err(message) = self.service.send(Command::Ask {
            request_id,
            endpoint,
            model,
            api_key_env,
            preview,
            consent,
            cancelled,
        }) {
            self.requests.stop(request_id);
            self.chat_ui.answer_cancel = None;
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
        let body = self.chat_ui.note_input.read(cx).value().trim().to_owned();
        self.send(
            "Saving note revision...",
            Command::CreateNote { block_id, body },
            cx,
        );
    }

    fn append_note(&mut self, note_id: lawkb_app::NoteId, cx: &mut Context<Self>) {
        let body = self.chat_ui.note_input.read(cx).value().trim().to_owned();
        self.send(
            "Appending immutable note revision...",
            Command::AppendNote { note_id, body },
            cx,
        );
    }
}

impl DesktopView {
    fn appearance_panel(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let pref = &self.settings_ui.ui;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                Label::new("外观与无障碍偏好（独立于检索策略）").font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                div().flex().flex_wrap().gap_2().children(
                    [
                        (Appearance::System, "跟随系统"),
                        (Appearance::Light, "浅色"),
                        (Appearance::Dark, "深色"),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (mode, label))| {
                        Button::new(("appearance", i))
                            .label(label)
                            .selected(mode == pref.appearance)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.settings_ui.ui.appearance = mode;
                                Self::apply_appearance(&view.settings_ui.ui, window, cx);
                                cx.notify();
                            }))
                    }),
                ),
            )
            .child(
                Checkbox::new("high-contrast")
                    .label("高对比度")
                    .checked(pref.high_contrast)
                    .on_click(cx.listener(|view, checked, window, cx| {
                        view.settings_ui.ui.high_contrast = *checked;
                        Self::apply_appearance(&view.settings_ui.ui, window, cx);
                        cx.notify();
                    })),
            )
            .child(
                Checkbox::new("reduce-motion")
                    .label("减少动态（否则跟随系统）")
                    .checked(pref.reduce_motion)
                    .on_click(cx.listener(|view, checked, window, cx| {
                        view.settings_ui.ui.reduce_motion = *checked;
                        Self::apply_appearance(&view.settings_ui.ui, window, cx);
                        cx.notify();
                    })),
            )
            .child(
                Checkbox::new("read-summary")
                    .label("读屏额外摘要（必要状态始终可读）")
                    .checked(pref.announce_summary)
                    .on_click(cx.listener(|view, checked, _, cx| {
                        view.settings_ui.ui.announce_summary = *checked;
                        cx.notify();
                    })),
            )
            .child(Label::new(format!("界面字号 {}%", pref.zoom_percent)))
            .child(div().flex().flex_wrap().gap_2().children(
                [100u16, 125, 150, 175, 200].into_iter().map(|zoom| {
                    Button::new(("zoom", usize::from(zoom)))
                        .label(format!("{zoom}%"))
                        .selected(zoom == pref.zoom_percent)
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.settings_ui.ui.zoom_percent = zoom;
                            Self::apply_appearance(&view.settings_ui.ui, window, cx);
                            cx.notify();
                        }))
                }),
            ))
            .child(Label::new(
                "改动即时预览；保存后重启保留，放弃修改恢复原外观。",
            ))
    }

    fn settings_navigation(&self, compact: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let query = self.settings_ui.search.read(cx).value();
        let fields = self
            .settings_ui
            .tuning
            .as_ref()
            .map_or_else(Vec::new, |form| form.file.preset().fields());
        let menu = SidebarMenu::new().children(
            CATEGORIES
                .into_iter()
                .filter(|cat| cat.matches(query.as_ref(), &fields))
                .map(|category| {
                    SidebarMenuItem::new(category.label())
                        .id(format!("setting-{}", category.label()))
                        .active(self.settings_ui.category == category)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.settings_ui.category = category;
                            view.settings_ui.error_path = None;
                            cx.notify();
                        }))
                }),
        );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(compact, |el| el.w_full())
            .when(!compact, |el| el.w(px(245.)).flex_shrink_0())
            .child(
                Input::new(&self.settings_ui.search)
                    .id("settings-search")
                    .accessibility_id("settings-search")
                    .aria_label("查找设置"),
            )
            .child(Sidebar::new("settings-categories").w_full().child(menu))
            .when(
                !CATEGORIES
                    .into_iter()
                    .any(|cat| cat.matches(query.as_ref(), &fields)),
                |el| el.child(Label::new("没有匹配的设置分类")),
            )
    }

    fn tuning_panel(&self, category: Category, cx: &Context<Self>) -> impl IntoElement + use<> {
        let Some(form) = &self.settings_ui.tuning else {
            return div().child(Label::new("调优文件不可用，未覆盖原件。请检查配置目录。"));
        };
        let query = self.settings_ui.search.read(cx).value();
        let locked = form.file.preset().evidence_locked();
        let mut content = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(Label::new(category.label()).font_weight(FontWeight::SEMIBOLD));
        let mut found = false;
        for (index, row) in form.rows.iter().enumerate() {
            if Category::of_field(&row.field.path) != Some(category) {
                continue;
            }
            if !category
                .label()
                .to_lowercase()
                .contains(&query.trim().to_lowercase())
                && !category
                    .keywords()
                    .to_lowercase()
                    .contains(&query.trim().to_lowercase())
                && !settings::field_matches(&row.field, query.as_ref())
            {
                continue;
            }
            found = true;
            let disabled = locked && row.field.scope == lawkb_app::tuning::Scope::Evidence;
            let preset = settings::display_value(row.field.kind, &row.field.preset);
            let saved = form.saved.get(&row.field.path).map_or("", String::as_str);
            let mut card = div()
                .flex()
                .flex_col()
                .gap_2()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .p_3()
                .child(
                    Label::new(row.field.accessible_label.clone())
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    Label::new(row.field.path.clone())
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                )
                .child(Label::new(format!("预设：{preset} · 已保存：{saved}")).text_sm())
                .when(disabled, |el| {
                    el.child(Label::new("显式证据策略锁定，不能覆盖。"))
                });
            if self.settings_ui.error_path.as_ref() == Some(&row.field.path) {
                card = card.child(Label::new("此处需要修正").text_color(cx.theme().danger));
            }
            match &row.editor {
                Editor::Scalar { input, slider } => {
                    let range = match row.field.kind {
                        lawkb_app::tuning::Kind::Integer { min, max } => {
                            format!("范围 {min}–{max}；整数步长 1")
                        }
                        lawkb_app::tuning::Kind::Decimal { min, max } => {
                            format!("范围 {min}–{max}；滑块步长 0.001，精确值可键入")
                        }
                        lawkb_app::tuning::Kind::Text { max_chars } => {
                            format!("最多 {max_chars} 字符")
                        }
                        _ => String::new(),
                    };
                    card = card.child(Label::new(range).text_sm()).child(
                        Input::new(input)
                            .id(format!(
                                "tuning-{}",
                                row.field.path.trim_start_matches('/').replace('/', "-")
                            ))
                            .accessibility_id(format!(
                                "tuning-{}",
                                row.field.path.trim_start_matches('/').replace('/', "-")
                            ))
                            .aria_label(row.field.accessible_label.clone())
                            .disabled(disabled),
                    );
                    if let Some(slider) = slider {
                        card = card.child(
                            Slider::new(slider)
                                .accessibility_label(row.field.accessible_label.clone())
                                .disabled(disabled),
                        );
                    }
                }
                Editor::List { raw, add, aliases } => {
                    let maybe_array =
                        lawkb_app::tuning::parse_unique_value(raw.read(cx).value().as_ref())
                            .ok()
                            .and_then(|v| v.as_array().cloned());
                    card = card
                        .child(Label::new(
                            "词表按顺序编辑；修改只在保存并通过完整校验后生效。",
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .child(
                                    Input::new(add)
                                        .aria_label(format!("新增 {}", row.field.accessible_label))
                                        .disabled(disabled),
                                )
                                .when_some(aliases.as_ref(), |el, aliases| {
                                    el.child(
                                        Input::new(aliases)
                                            .aria_label("法域别名")
                                            .disabled(disabled),
                                    )
                                })
                                .child(
                                    Button::new(("add-term", index))
                                        .label("添加")
                                        .disabled(disabled)
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            view.edit_list(index, None, 0, window, cx)
                                        })),
                                ),
                        );
                    if let Some(array) = maybe_array {
                        let mut list = div()
                            .id(("terms", index))
                            .max_h(px(190.))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_1();
                        for (n, item) in array.iter().enumerate() {
                            let label = item
                                .as_str()
                                .map_or_else(|| item.to_string(), str::to_owned);
                            list = list.child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_1()
                                    .items_center()
                                    .child(Label::new(label))
                                    .child(
                                        Button::new(format!("term-{index}-{n}-up"))
                                            .label("上移")
                                            .disabled(disabled || n == 0)
                                            .on_click(cx.listener(move |view, _, window, cx| {
                                                view.edit_list(index, Some(n), -1, window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new(format!("term-{index}-{n}-down"))
                                            .label("下移")
                                            .disabled(disabled || n + 1 == array.len())
                                            .on_click(cx.listener(move |view, _, window, cx| {
                                                view.edit_list(index, Some(n), 1, window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new(format!("term-{index}-{n}-remove"))
                                            .label("删除")
                                            .disabled(disabled)
                                            .on_click(cx.listener(move |view, _, window, cx| {
                                                view.edit_list(index, Some(n), 2, window, cx)
                                            })),
                                    ),
                            );
                        }
                        card = card.child(list);
                    } else {
                        card = card.child(
                            Label::new("高级 JSON 草稿无效，先修正后使用列表操作。")
                                .text_color(cx.theme().danger),
                        );
                    }
                    card = card.child(Label::new("高级 JSON 编辑（同样校验）")).child(
                        Textarea::new(raw)
                            .aria_label(format!("{} 高级 JSON", row.field.accessible_label))
                            .disabled(disabled),
                    );
                }
            }
            content = content.child(card);
        }
        if !found {
            content = content.child(Label::new("没有匹配的调优字段"));
        }
        content
    }

    fn edit_list(
        &mut self,
        index: usize,
        item: Option<usize>,
        action: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = &self.settings_ui.tuning else {
            return;
        };
        let Some(row) = form.rows.get(index) else {
            return;
        };
        if form.file.preset().evidence_locked()
            && row.field.scope == lawkb_app::tuning::Scope::Evidence
        {
            return;
        }
        let Editor::List { raw, add, aliases } = &row.editor else {
            return;
        };
        let Some(mut array) = lawkb_app::tuning::parse_unique_value(raw.read(cx).value().as_ref())
            .ok()
            .and_then(|v| v.as_array().cloned())
        else {
            return;
        };
        match (item, action) {
            (None, 0) => {
                let value = add.read(cx).value().trim().to_owned();
                if value.is_empty() {
                    return;
                }
                if let Some(aliases) = aliases {
                    let aliases = aliases
                        .read(cx)
                        .value()
                        .split([',', '，', ';', '；'])
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                        .map(ToOwned::to_owned)
                        .collect::<Vec<_>>();
                    if aliases.is_empty() {
                        self.settings_ui.notice = Some("请输入至少一个法域别名".into());
                        cx.notify();
                        return;
                    }
                    array.push(serde_json::json!({"code":value,"aliases":aliases}))
                } else {
                    array.push(serde_json::Value::String(value));
                }
            }
            (Some(n), -1) if n > 0 && n < array.len() => array.swap(n, n - 1),
            (Some(n), 1) if n + 1 < array.len() => array.swap(n, n + 1),
            (Some(n), 2) if n < array.len() => {
                array.remove(n);
            }
            _ => return,
        }
        if let Ok(value) = serde_json::to_string_pretty(&array) {
            raw.update(cx, |input, cx| input.set_value(value, window, cx));
        }
        if item.is_none() {
            add.update(cx, |input, cx| input.set_value("", window, cx));
        }
        cx.notify();
    }

    fn configuration_panel(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let mut panel=div().flex().flex_col().gap_2()
            .child(Label::new("调优配置 · 预设、差异与来源").font_weight(FontWeight::SEMIBOLD))
            .child(Label::new("自定义参数未获得默认基线评测保证。显式策略锁定证据组。还原仅影响调优，不影响工作区、历史、笔记和界面设置。"))
            .child(Input::new(&self.settings_ui.transfer_path).id("tuning-transfer-path").accessibility_id("tuning-transfer-path").aria_label("调优差异 JSON 路径"))
            .child(div().flex().flex_wrap().gap_2()
                .child(Button::new("preview-import-tuning").label("预览导入").on_click(cx.listener(|view,_,window,cx|view.import_tuning(window,cx))))
                .child(Button::new("export-tuning").label("导出差异（不覆盖）").on_click(cx.listener(|view,_,_,cx|view.export_tuning(cx))))
                .child(Button::new("reveal-tuning-dir").label("定位配置目录").on_click(cx.listener(|view,_,_,cx|{if let Some(dir)=&view.settings_ui.directory{if let Err(error)=fs::create_dir_all(dir){view.settings_ui.notice=Some(error.to_string());}else{cx.reveal_path(dir);}}cx.notify();}))));
        if let Some(form) = &self.settings_ui.tuning {
            panel =
                panel
                    .child(Label::new(format!(
                        "基准策略：{} · {}",
                        form.file.preset().defaults().evidence.id,
                        if form.file.preset().evidence_locked() {
                            "显式策略（锁定）"
                        } else {
                            "普通桌面预设"
                        }
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("reset-tuning")
                                    .label(if self.settings_ui.confirm_reset {
                                        "确认还原调优"
                                    } else {
                                        "还原预设（可撤销）"
                                    })
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.reset_tuning(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("undo-tuning")
                                    .label("撤销还原")
                                    .disabled(!form.file.can_undo())
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.undo_tuning(window, cx)
                                    })),
                            ),
                    );
            match form.delta(cx) {
                Ok(delta) => panel = panel.child(div().whitespace_normal().child(delta)),
                Err(error) => {
                    panel = panel.child(Label::new(error.message).text_color(cx.theme().danger))
                }
            }
        }
        panel
    }

    fn import_tuning(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = PathBuf::from(
            self.settings_ui
                .transfer_path
                .read(cx)
                .value()
                .trim()
                .to_owned(),
        );
        let result = (|| -> Result<(), String> {
            let form = self.settings_ui.tuning.as_ref().ok_or("调优配置不可用")?;
            use std::io::Read as _;
            let mut text = String::new();
            fs::File::open(path)
                .map_err(|e| e.to_string())?
                .take(1024 * 1024 + 1)
                .read_to_string(&mut text)
                .map_err(|e| e.to_string())?;
            let checked = form.file.preset().apply(&text)?;
            let values = settings::values_from(&form.file.preset().fields(), &checked);
            form.set_values(&values, window, cx);
            Ok(())
        })();
        self.settings_ui.notice = Some(result.map_or_else(
            |e| format!("导入预览失败，原草稿保留：{e}"),
            |()| "预览已载入草稿；尚未保存".into(),
        ));
        cx.notify();
    }
    fn export_tuning(&mut self, cx: &mut Context<Self>) {
        let path = PathBuf::from(
            self.settings_ui
                .transfer_path
                .read(cx)
                .value()
                .trim()
                .to_owned(),
        );
        let result = (|| -> Result<(), String> {
            use std::io::Write as _;
            let form = self.settings_ui.tuning.as_ref().ok_or("调优配置不可用")?;
            let delta = form.delta(cx).map_err(|e| e.message)?;
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(std::path::Path::new("."));
            let mut output = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
            output
                .write_all(delta.as_bytes())
                .map_err(|e| e.to_string())?;
            output.as_file().sync_all().map_err(|e| e.to_string())?;
            output.persist_noclobber(path).map_err(|e| e.to_string())?;
            Ok(())
        })();
        self.settings_ui.notice = Some(result.map_or_else(
            |e| format!("导出失败（不会覆盖既有文件）：{e}"),
            |()| "导出差异成功，当前草稿未保存".into(),
        ));
        cx.notify();
    }
    fn reset_tuning(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings_ui.confirm_reset {
            self.settings_ui.confirm_reset = true;
            self.settings_ui.notice =
                Some("再次确认还原将放弃未保存调优草稿，仅还原调优；已保存差异可撤销。".into());
            cx.notify();
            return;
        }
        self.settings_ui.confirm_reset = false;
        if let Some(form) = &mut self.settings_ui.tuning {
            match form.file.reset() {
                Ok(()) => {
                    form.synchronize(window, cx);
                    self.presenter.configured_limit =
                        Some(form.file.effective().search.result_limit);
                    self.chat_ui.result_limit = None;
                    self.invalidate_preview();
                    self.settings_ui.notice = Some("已还原预设，原差异可撤销".into());
                }
                Err(e) => self.settings_ui.notice = Some(e.to_string()),
            }
        }
        cx.notify();
    }
    fn undo_tuning(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.settings_ui.tuning {
            if form.dirty(cx) {
                self.settings_ui.notice = Some("请先保存或放弃当前草稿，再撤销还原。".into());
                cx.notify();
                return;
            }
            match form.file.undo_reset() {
                Ok(()) => {
                    form.synchronize(window, cx);
                    self.presenter.configured_limit =
                        Some(form.file.effective().search.result_limit);
                    self.chat_ui.result_limit = None;
                    self.invalidate_preview();
                    self.settings_ui.notice = Some("已撤销还原".into());
                }
                Err(e) => self.settings_ui.notice = Some(e.to_string()),
            }
        }
        cx.notify();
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            if outcome.hits.is_empty() {
                results = results.child(Label::new(
                    "没有命中任何本地资料。可调整问题或导入文件后重试。",
                ));
            } else if outcome.evidence_status == lawkb_app::EvidenceStatus::Insufficient {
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
                    let version_id = hit.version_id;
                    let citation = self.chat_ui.result_focus[index].clone();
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
                                    .track_focus(&citation)
                                    .label(format!("原文 {}", index + 1))
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.chat_ui.citation_focus = Some(citation.clone());
                                        view.chat_ui.reader_visible = true;
                                        view.show_block(block_id, version_id, cx);
                                        view.chat_ui.reader_focus.focus(window, cx);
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
                                    )
                                    .child(
                                        Label::new(format!(
                                            "来源 {} · 版本 {} · {} · 节选",
                                            hit.source_id,
                                            hit.version_id,
                                            hit.authority_status.as_str()
                                        ))
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground),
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
                        .child(
                            Label::new(format!(
                                "版本 {} · 块 {} · 来源 {} · {}",
                                block.version_id,
                                block.block_id,
                                block.source_id,
                                block.authority_status.as_str()
                            ))
                            .text_sm(),
                        )
                        .when_some(block.source_url.as_ref(), |el, url| {
                            el.child(Label::new(url.clone()))
                        })
                        .child(
                            Button::new("copy-authoritative-text")
                                .label("复制原文与出处")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    if let Some(block) = &view.presenter.selected_block {
                                        let text = format!(
                                            "{}\n版本 {}\n块 {}\n来源 {}\n{}\n{}",
                                            block.title,
                                            block.version_id,
                                            block.block_id,
                                            block.source_id,
                                            block.source_url.as_deref().unwrap_or("无来源网址"),
                                            block.text
                                        );
                                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                            text,
                                        ));
                                    }
                                })),
                        )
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
                            Input::new(&self.chat_ui.note_input)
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
            .child(Label::new("模型服务配置在此页。返回对话后先完成本地检索，再预览并逐次确认外发。"));
        let preview_panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                Button::new("prepare-answer")
                    .label("预览模型外发内容")
                    .disabled(self.global_busy)
                    .on_click(cx.listener(|view, _, _, cx| view.prepare_answer(cx))),
            )
            .when_some(self.presenter.answer_preview.as_ref(), |el, preview| {
                let sources = preview.evidence.iter().map(|e| {
                    format!(
                        "[{}] {}（版本 {}）\n{}",
                        e.evidence_id, e.title, e.version_id, e.excerpt
                    )
                });
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(cx.theme().border)
                        .child(
                            Label::new("本次外发预览（仅有效证据）")
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(Label::new(format!(
                            "目标：{} · 模型：{} · 日期：{} · {} 条引用",
                            preview.endpoint,
                            preview.model,
                            preview.scope.as_of,
                            preview.evidence.len()
                        )))
                        .child(
                            div()
                                .whitespace_normal()
                                .child(format!("问题及选中历史：\n{}", preview.scope.query)),
                        )
                        .child(Label::new(
                            "还将发送生成协议提示和模型参数；凭据仅由配置的环境变量读取。",
                        ))
                        .children(sources.map(|source| div().whitespace_normal().child(source)))
                        .child(
                            Checkbox::new("ask-consent")
                                .label("我同意仅发送上述本次预览内容")
                                .checked(self.ask_consent)
                                .on_click(cx.listener(|view, checked, _, cx| {
                                    view.ask_consent = *checked;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("ask")
                                .primary()
                                .label("确认并生成草稿")
                                .disabled(!self.ask_consent)
                                .on_click(cx.listener(|view, _, _, cx| view.ask(cx))),
                        )
                        .child(
                            Button::new("dismiss-preview")
                                .label("取消预览（不发送）")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.ask_consent = false;
                                    view.presenter.answer_preview = None;
                                    cx.notify();
                                })),
                        ),
                )
            });

        let mut source_rows = div().flex().flex_col().gap_1();
        let answer_status = if let Some(outcome) = &self.presenter.answer_outcome {
            for (index, evidence) in outcome.retrieved_evidence.iter().enumerate() {
                let block = evidence.block_id;
                let version = evidence.version_id;
                let focus = self.chat_ui.answer_focus.get(index).cloned();
                let button = Button::new(("answer-source", index))
                    .label(format!(
                        "[{}] {} · 核验原文",
                        evidence.evidence_id, evidence.title
                    ))
                    .when_some(focus.clone(), |btn, handle| btn.track_focus(&handle))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.chat_ui.citation_focus = focus.clone();
                        view.chat_ui.reader_visible = true;
                        view.show_block(block, version, cx);
                        view.chat_ui.reader_focus.focus(window, cx);
                    }));
                source_rows = source_rows
                    .child(button)
                    .child(Label::new(format!("版本 {}", evidence.version_id)));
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
                .when(self.presenter.answer_streaming, |el| {
                    el.child(
                        Button::new("stop-answer")
                            .label("停止生成")
                            .on_click(cx.listener(|view, _, _, cx| view.stop_answer(cx))),
                    )
                })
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

        let (page_id, scroll, title, action) = if self.settings_open {
            (
                "settings-scroll",
                &self.settings_scroll,
                "LawKB · 设置",
                "返回对话",
            )
        } else {
            (
                "desktop-main-scroll",
                &self.chat_ui.chat_scroll,
                "LawKB · 本地问答",
                "设置",
            )
        };
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .child(Label::new(title).text_xl().font_weight(FontWeight::BOLD))
            .child(
                Button::new("switch-page")
                    .label(action)
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.switch_page(!view.settings_open, window, cx)
                    })),
            );
        let page = div()
            .flex()
            .flex_col()
            .size_full()
            .id(page_id)
            .track_scroll(scroll)
            .capture_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.is_held
                    && event.keystroke.key == "enter"
                    && view
                        .chat_ui
                        .query_input
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                    && !view.chat_ui.query_input.read(cx).is_composing()
                {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .on_key_down(cx.listener(Self::navigation_key))
            .overflow_y_scroll()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .p_4()
            .gap_4()
            .child(header)
            .child(
                div()
                    .p_2()
                    .rounded_md()
                    .bg(cx.theme().muted)
                    .text_color(status_color)
                    .child(LiveRegion::new(
                        "desktop-status",
                        self.presenter.status.clone(),
                    )),
            )
            .when_some(self.presenter.calibration_notice, |this, notice| {
                this.child(Label::new(notice).text_color(cx.theme().muted_foreground))
            })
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
            });

        if self.settings_open {
            let compact = window.viewport_size().width
                < px(1000.0 * f32::from(self.settings_ui.ui.zoom_percent) / 100.0);
            let workspace =
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(Label::new("工作区与资料").font_weight(FontWeight::SEMIBOLD))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .when(compact, |el| el.flex_col())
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
                            .child(Button::new("pick-workspace").label("选择文件夹…").on_click(
                                cx.listener(|view, _, window, cx| {
                                    view.pick_path(PathPicker::Workspace, window, cx);
                                }),
                            ))
                            .child(
                                Button::new("open").primary().label("打开工作区").on_click(
                                    cx.listener(|view, _, _, cx| view.open_workspace(cx)),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .when(compact, |el| el.flex_col())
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
                            .child(Button::new("pick-import").label("选择文件…").on_click(
                                cx.listener(|view, _, window, cx| {
                                    view.pick_path(PathPicker::Import, window, cx);
                                }),
                            ))
                            .child(
                                Button::new("import").label("导入并索引").on_click(
                                    cx.listener(|view, _, _, cx| view.import_document(cx)),
                                ),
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
                                    .when(compact, |el| el.flex_col())
                                    .gap_2()
                                    .child(
                                        div().flex_1().child(
                                            Input::new(&self.jurisdiction_input)
                                                .accessibility_id("filter-jurisdiction")
                                                .aria_label("法域"),
                                        ),
                                    )
                                    .child(
                                        div().flex_1().child(
                                            Input::new(&self.source_id_input)
                                                .accessibility_id("filter-source")
                                                .aria_label("来源"),
                                        ),
                                    )
                                    .child(
                                        div().flex_1().child(
                                            Input::new(&self.include_tags_input)
                                                .accessibility_id("filter-include-tags")
                                                .aria_label("包含标签"),
                                        ),
                                    )
                                    .child(
                                        div().flex_1().child(
                                            Input::new(&self.exclude_tags_input)
                                                .accessibility_id("filter-exclude-tags")
                                                .aria_label("排除标签"),
                                        ),
                                    )
                                    .child(
                                        Button::new("clear-filters")
                                            .label("Clear filters")
                                            .on_click(cx.listener(|view, _, window, cx| {
                                                view.clear_search_filters(window, cx);
                                            })),
                                    ),
                            ),
                    )
                    .when(self.presenter.selected_block.is_some(), |el| {
                        el.child(Label::new("当前引用笔记")).child(note_panel)
                    });
            let models=div().flex().flex_col().gap_3().child(Label::new("模型与生成"))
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
                        .when(compact, |el| el.flex_col())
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

                .child(Button::new("apply-local-model").label("应用本地模型到当前工作区").disabled(self.workspace_path.is_none()).on_click(cx.listener(|view,_,_,cx|view.apply_local_model(cx))))
                .child(ask_panel);
            let index = div()
                .flex()
                .flex_col()
                .gap_3()
                .child(Label::new("索引与备份"))
                .child(
                    Button::new("rebuild-index-settings")
                        .label("重建索引")
                        .disabled(self.workspace_path.is_none())
                        .on_click(cx.listener(|view, _, _, cx| view.rebuild_index(cx))),
                )
                .child(backup_panel)
                .child(maintenance_panel);
            let selected = self.settings_ui.category;
            let content = match selected {
                Category::Appearance => self.appearance_panel(cx).into_any_element(),
                Category::Workspace => workspace.into_any_element(),
                Category::Models => models.into_any_element(),
                Category::Index => index.into_any_element(),
                Category::Tuning => self.configuration_panel(cx).into_any_element(),
                Category::Search => div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.limit_controls(cx))
                    .child(self.tuning_panel(selected, cx))
                    .into_any_element(),
                _ => self.tuning_panel(selected, cx).into_any_element(),
            };
            return page.child(
                div()
                    .flex()
                    .gap_4()
                    .when(compact, |el| el.flex_col())
                    .child(self.settings_navigation(compact, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_3()
                            .when(self.settings_ui.ui.announce_summary, |el| {
                                el.child(Label::new(format!("当前设置分类：{}", selected.label())))
                            })
                            .when_some(self.settings_ui.notice.as_ref(), |el, notice| {
                                el.child(LiveRegion::new("settings-notice", notice.clone()))
                            })
                            .child(content)
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(
                                        Button::new("save-settings")
                                            .primary()
                                            .label("保存设置")
                                            .on_click(cx.listener(|view, _, window, cx| {
                                                view.save_settings(window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("discard-settings").label("放弃更改").on_click(
                                            cx.listener(|view, _, window, cx| {
                                                view.discard_settings(window, cx);
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            )
                            .when(self.presenter.answer_streaming, |el| {
                                el.child(
                                    Button::new("stop-answer-settings")
                                        .label("停止生成")
                                        .on_click(
                                            cx.listener(|view, _, _, cx| view.stop_answer(cx)),
                                        ),
                                )
                            }),
                    ),
            );
        }
        let compact = window.viewport_size().width
            < px(1000.0 * f32::from(self.settings_ui.ui.zoom_percent) / 100.0);
        let chat = div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_w_0()
            .child(Label::new("此处仅检索本地资料，包含历史版本。"))
            .child(Label::new("Enter 检索，Shift+Enter 换行；输入法候选确认不发送。").text_sm())
            .when(!self.workspace_has_index, |el| {
                el.child(
                    Button::new("empty-library-settings")
                        .label("打开资料设置")
                        .on_click(
                            cx.listener(|view, _, window, cx| view.switch_page(true, window, cx)),
                        ),
                )
            })
            .child(self.history_context_panel(cx))
            .child(preview_panel)
            .child(answer_panel)
            .when(!self.chats.active_questions().is_empty(), |el| {
                el.child(Label::new(format!(
                    "当前会话 · {} 个问题",
                    self.chats.active_questions().len()
                )))
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            Textarea::new(&self.chat_ui.query_input)
                                .accessibility_id("query-input")
                                .aria_label("输入法律问题"),
                        ),
                    )
                    .child(
                        Button::new("search")
                            .primary()
                            .label("混合检索")
                            .on_click(cx.listener(|view, _, window, cx| view.search(window, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .when(compact, |el| el.flex_col())
                    .when(!compact, |el| el.flex_row())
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
                            .track_scroll(&self.chat_ui.results_scroll)
                            .overflow_y_scroll()
                            .child(Label::new("检索结果").font_weight(FontWeight::SEMIBOLD))
                            .child(results),
                    )
                    .when(!compact || self.chat_ui.reader_visible, |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .flex_1()
                                .min_w_0()
                                .id("reader-scroll")
                                .accessibility_id("reader-scroll")
                                .role(gpui_kit::Role::Group)
                                .track_focus(&self.chat_ui.reader_focus)
                                .aria_label("条文原文，按 Escape 返回引用")
                                .track_scroll(&self.chat_ui.reader_scroll)
                                .overflow_y_scroll()
                                .child(Label::new("权威原文").font_weight(FontWeight::SEMIBOLD))
                                .child(
                                    Button::new("close-reader")
                                        .label(if compact {
                                            "关闭原文"
                                        } else {
                                            "返回引用"
                                        })
                                        .on_click(cx.listener(|view, _, window, cx| {
                                            view.close_reader(window, cx)
                                        })),
                                )
                                .child(reader)
                                .child(note_panel),
                        )
                    }),
            );
        page.child(
            div()
                .flex()
                .gap_3()
                .when(compact, |el| el.flex_col())
                .child(self.session_panel(compact, cx))
                .child(chat),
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
