use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{
    ActiveTheme, FocusTrapElement as _, Sizable as _, Size, Theme, ThemeMode, WindowExt as _,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    dialog::DialogFooter,
    input::{IndentInline, Input, InputEvent, InputState, OutdentInline, Textarea, TextareaState},
    label::Label,
    live_region::LiveRegion,
    scroll::ScrollableElement as _,
    select::Select,
    sidebar::{Sidebar, SidebarGroup, SidebarMenu, SidebarMenuItem},
    slider::Slider,
};
use gpui_kit::component::{Disableable as _, FocusableExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, PathPromptOptions,
    Pixels, Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    Window, div, px,
};

use crate::chat::{ChatBook, RequestKind, RequestTarget, Requests, SessionId};
use crate::preferences::HistoryFile;
use crate::presenter::{AnswerInterruption, ConversationDisplay, Presenter};
use crate::service::{
    Command, DesktopService, SearchFilterDraft, WorkerEvent, build_search_filters, search_request,
};
use crate::settings::{self, Appearance, CATEGORIES, Category};
use crate::settings_controls::{Editor, SettingsControls};
use crate::settings_focus::{FocusRevealScope, FocusRevealTracker, RevealTargetExt as _};

/// Fully validated local import snapshot. Preview does not change the live draft.
struct TuningImportPreview {
    path: PathBuf,
    before: std::collections::BTreeMap<String, String>,
    values: std::collections::BTreeMap<String, String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SearchCompletionFeedback {
    session: SessionId,
    request: u64,
    count: usize,
}

struct ChatFeedback {
    message: String,
    search: Option<SearchCompletionFeedback>,
    serial: u64,
}

pub struct DesktopView {
    settings_open: bool,
    rail_visible: bool,
    rail_collapsed: bool,
    rail_focus: FocusHandle,
    rail_modal_scope: FocusHandle,
    composer_scope: FocusHandle,
    conversation_selection_focus: FocusHandle,
    _rail_boundary: Subscription,
    reader_scope: FocusHandle,
    reader_modal_scope: FocusHandle,
    reader_first: FocusHandle,
    reader_last: FocusHandle,
    reader_close_focus: FocusHandle,
    reader_opener: FocusHandle,
    _reader_boundary: Subscription,
    reset_focus: FocusHandle,
    embedding_rebuild_focus: FocusHandle,
    import_cancel_focus: FocusHandle,
    tuning_preview: Option<TuningImportPreview>,
    rail_first: FocusHandle,
    rail_last: FocusHandle,
    rail_history_trigger_focus: FocusHandle,
    rail_history_cancel_focus: FocusHandle,
    rail_history_confirm_focus: FocusHandle,
    rail_scroll: ScrollHandle,
    rail_focus_reveal: FocusRevealTracker,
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
    settings_was_dirty: bool,
    chat_feedback_seen: String,
    chat_toast: Option<ChatFeedback>,
    chat_feedback_serial: u64,
    chat_toast_timer: Option<Task<()>>,
    confirm_clear_history: bool,
    chat_focus: Option<FocusHandle>,
    limit_focus: FocusHandle,
    settings_scroll: [ScrollHandle; CATEGORIES.len()],
    settings_search_scroll: ScrollHandle,
    settings_focus_reveal: FocusRevealTracker,
    expanded_lists: std::collections::BTreeSet<String>,
    config_json_open: bool,
    settings_search_origin: Option<(Category, gpui_kit::Point<gpui_kit::Pixels>)>,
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

// Store the last painted phase so a quick reversal starts exactly there.
#[derive(Clone, Default)]
struct ReaderTransition {
    phase: f32,
    opening: bool,
    last: Option<std::time::Instant>,
}

impl ReaderTransition {
    fn sample(&mut self, open: bool, animate: bool, now: std::time::Instant) -> f32 {
        let target = if open { 1.0 } else { 0.0 };
        if !animate {
            self.phase = target;
        } else if self.opening == open {
            if let Some(last) = self.last {
                // A delayed database response or slow render must not skip the slide.
                let step = (now.saturating_duration_since(last).as_secs_f32() / 0.20).min(0.125);
                self.phase = (self.phase + if open { step } else { -step }).clamp(0., 1.);
            }
        }
        self.opening = open;
        self.last = (self.phase != target).then_some(now);
        self.phase * self.phase * (3. - 2. * self.phase)
    }
}

type NoteAnchor = (lawkb_app::BlockRevisionId, lawkb_app::LegalVersionId);

/// An unsaved note belongs to its exact source revision, not the current page.
/// The drafts are ephemeral and stay with their existing in-memory chat.
#[derive(Clone, Default)]
struct NoteDrafts {
    anchor: Option<NoteAnchor>,
    by_anchor: std::collections::HashMap<NoteAnchor, String>,
}

impl NoteDrafts {
    fn switch_to(&mut self, next: NoteAnchor, current: &str) -> Option<String> {
        if self.anchor == Some(next) {
            return None;
        }
        if let Some(previous) = self.anchor.replace(next) {
            if current.is_empty() {
                self.by_anchor.remove(&previous);
            } else {
                self.by_anchor.insert(previous, current.to_owned());
            }
        }
        Some(self.by_anchor.remove(&next).unwrap_or_default())
    }
}

enum CalloutTone {
    Risk,
    Info,
}

fn status_card(
    tone: CalloutTone,
    heading_id: &'static str,
    detail_id: &'static str,
    heading: &'static str,
    detail: &'static str,
    scale: f32,
    appearance: (bool, bool),
) -> impl IntoElement {
    let (dark, high_contrast) = appearance;
    let colors = crate::visual::palette(dark, high_contrast);
    let (foreground, background) = match tone {
        CalloutTone::Risk => (colors.error, colors.error_surface),
        CalloutTone::Info => (colors.accent, colors.selected),
    };
    let tone: gpui_kit::Hsla = gpui_kit::rgb(foreground).into();
    div()
        .flex()
        .items_start()
        .w_full()
        .min_w_0()
        .gap(px(10.4 * scale))
        .rounded(px(10.4 * scale))
        .px(px(17.92 * scale))
        .py(px(16. * scale))
        .bg(gpui_kit::rgb(background))
        .when(high_contrast, |el| el.border_2().border_color(tone))
        .child(
            div().flex_shrink_0().mt(px(3.04 * scale)).child(
                crate::visual::icon("info")
                    .size(px(16.96 * scale))
                    .text_color(tone),
            ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(3.52 * scale))
                .child(
                    Label::new(heading)
                        .id(heading_id)
                        .text_color(tone)
                        .text_size(px(14.4 * scale))
                        .line_height(px(24.48 * scale))
                        .font_weight(FontWeight::BOLD),
                )
                .child(
                    Label::new(detail)
                        .id(detail_id)
                        .text_color(tone)
                        .text_size(px(14.4 * scale))
                        .line_height(px(24.48 * scale))
                        .whitespace_normal(),
                ),
        )
}

/// The conversation scrollport excludes the fixed query dock. Scroll only as
/// far as needed to reveal the target and its focus ring. If a very short
/// viewport cannot contain the whole row, expose its start rather than jump
/// back and forth between its edges.
fn citation_reveal_delta(viewport: Bounds<Pixels>, citation: Bounds<Pixels>) -> Pixels {
    if viewport.size.height <= px(0.) {
        return px(0.);
    }
    let margin = px(10_f32.min(viewport.size.height.as_f32() / 10.));
    let top = viewport.top() + margin;
    let bottom = viewport.bottom() - margin;
    if citation.size.height > bottom - top || citation.top() < top {
        top - citation.top()
    } else if citation.bottom() > bottom {
        bottom - citation.bottom()
    } else {
        px(0.)
    }
}

/// Reveal the entire preview with minimal motion when it fits. A longer
/// preview starts at the title so its destination is read before consent.
fn preview_reveal_delta(
    viewport: Bounds<Pixels>,
    title: Bounds<Pixels>,
    actions: Bounds<Pixels>,
    margin: Pixels,
) -> Pixels {
    if viewport.size.height <= px(0.) {
        return px(0.);
    }
    let margin = margin.min(viewport.size.height / 10.);
    let top = viewport.top() + margin;
    let bottom = viewport.bottom() - margin;
    if title.top() < top || actions.bottom() - title.top() > bottom - top {
        top - title.top()
    } else {
        (bottom - actions.bottom()).min(px(0.))
    }
}

#[derive(Clone, Copy)]
enum ReviewPage {
    Note(lawkb_app::NoteId),
    Original(lawkb_app::NoteId),
}
impl ReviewPage {
    fn note_id(self) -> lawkb_app::NoteId {
        match self {
            Self::Note(id) | Self::Original(id) => id,
        }
    }
}

type ReaderKey = (lawkb_app::BlockRevisionId, lawkb_app::LegalVersionId);
type ReaderPaging = (usize, usize, Option<ReaderKey>, Option<ReaderKey>);

/// The visible row's request identifies its exact source collection. A search
/// can contain non-effective law that was deliberately excluded from an answer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReaderOrigin {
    Search(u64),
    Answer(u64),
}

impl ReaderOrigin {
    fn is_current(self, display: &ConversationDisplay) -> bool {
        match self {
            Self::Search(id) => {
                id != 0
                    && display.last_search_request == id
                    && display.search.as_ref().is_some_and(|search| {
                        search.evidence_status != lawkb_app::EvidenceStatus::Insufficient
                    })
            }
            Self::Answer(id) => {
                id != 0
                    && display.last_answer_request == id
                    && display.answer_outcome.is_some()
                    && !display.answer_streaming
                    && display.answer_interruption.is_none()
            }
        }
    }
}

#[derive(Clone)]
struct ReaderGroup {
    origin: ReaderOrigin,
    // Always retain the row order and exact paired revision identities from
    // the opening collection; never rediscover neighbors in another list.
    entries: Vec<ReaderKey>,
}

impl ReaderGroup {
    fn capture(display: &ConversationDisplay, origin: ReaderOrigin) -> Option<Self> {
        if !origin.is_current(display) {
            return None;
        }
        let entries = match origin {
            ReaderOrigin::Search(_) => display
                .search
                .as_ref()?
                .hits
                .iter()
                .map(|hit| (hit.block_id, hit.version_id))
                .collect(),
            ReaderOrigin::Answer(_) => display
                .answer_outcome
                .as_ref()?
                .retrieved_evidence
                .iter()
                .map(|evidence| (evidence.block_id, evidence.version_id))
                .collect(),
        };
        Some(Self { origin, entries })
    }

    fn paging(&self, selected: ReaderKey) -> Option<ReaderPaging> {
        let index = self.entries.iter().position(|key| *key == selected)?;
        // If malformed input repeats an identity, the original is still
        // readable but its paging position cannot be inferred unambiguously.
        if self.entries[index + 1..].contains(&selected) {
            return None;
        }
        Some((
            index,
            self.entries.len(),
            index
                .checked_sub(1)
                .and_then(|i| self.entries.get(i))
                .copied(),
            self.entries.get(index + 1).copied(),
        ))
    }
}

/// A short, time-based ease with a strict ownership check on the last
/// written scroll offset. The user can take over without stealing focus.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SearchScrollMotion {
    started: std::time::Instant,
    from: Pixels,
    target: Pixels,
    last: Pixels,
    viewport: Bounds<Pixels>,
}

impl SearchScrollMotion {
    fn sample(self, now: std::time::Instant) -> (Pixels, bool) {
        let t = (now.saturating_duration_since(self.started).as_secs_f32() / 0.20).min(1.);
        let eased = t * t * (3. - 2. * t);
        (
            if t >= 1. {
                self.target
            } else {
                self.from + (self.target - self.from) * eased
            },
            t >= 1.,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum SearchTurnReveal {
    Waiting(u64, usize),
    Ready(u64, usize),
    Moving(u64, usize, SearchScrollMotion),
}

impl SearchTurnReveal {
    fn completed(self, id: u64, turn: usize) -> Option<Self> {
        (self == Self::Waiting(id, turn)).then_some(Self::Ready(id, turn))
    }
}

#[derive(Clone)]
struct ChatUi {
    reader_focus: FocusHandle,
    citation_focus: Option<FocusHandle>,
    reader_group: Option<ReaderGroup>,
    result_focus: Vec<FocusHandle>,
    // Last painted bounds in this chat, including the current scroll offset.
    first_citation_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    chat_scroll: ScrollHandle,
    // Per-session, one-shot intent. A new query supersedes the last, while
    // navigation and manual scrolling always win over a late result.
    search_turn_reveal: Rc<Cell<Option<SearchTurnReveal>>>,
    search_reveal_focus: Rc<RefCell<Option<FocusHandle>>>,
    handled_search_completion: Option<u64>,
    chat_viewport_height: Rc<Cell<Pixels>>,
    answer_focus_reveal: FocusRevealTracker,
    prepare_preview_focus: FocusHandle,
    quick_note_focus: FocusHandle,
    pending_preview_reveal: Rc<Cell<Option<u64>>>,
    preview_problem: Option<String>,
    overflow_preview: Rc<Cell<Option<u64>>>,
    result_limit: Option<usize>,
    _query_changes: Rc<Subscription>,
    query_input: Entity<TextareaState>,
    note_input: Entity<TextareaState>,
    note_save_focus: FocusHandle,
    note_single_append_focus: FocusHandle,
    reader_focus_reveal: FocusRevealTracker,
    note_drafts: NoteDrafts,
    reader_scroll: ScrollHandle,
    retrieval_details: bool,
    reader_transition: ReaderTransition,
    reader_visible: bool,
    notes_open: bool,
    review_note: Option<ReviewPage>,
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

/// Mirrors the prototype: empty and whitespace-only drafts cannot be submitted.
fn can_submit_query(mut chars: impl Iterator<Item = char>, busy: bool) -> bool {
    !busy && chars.any(|ch| !ch.is_whitespace())
}

fn query_editor(window: &mut Window, cx: &mut Context<TextareaState>) -> TextareaState {
    TextareaState::new(window, cx)
        .auto_grow(2, 6)
        .submit_on_enter(true)
        .placeholder("继续追问，或提出新的法律问题…")
}

// Submit on the physical key event, not InputEvent::PressEnter: the latter
// does not distinguish a new press from an OS-generated repeat.
fn query_enter(
    input: &Entity<TextareaState>,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) -> bool {
    if event.keystroke.key != "enter"
        || event.keystroke.modifiers.modified()
        || !input.read(cx).focus_handle(cx).is_focused(window)
    {
        return false;
    }
    // Leave the platform IME free to confirm its candidate; there is no app submit.
    cx.stop_propagation();
    if event.prefer_character_input || input.read(cx).is_composing() {
        return false;
    }
    window.prevent_default();
    !event.is_held
}

impl ChatUi {
    fn new(window: &mut Window, cx: &mut Context<DesktopView>) -> Self {
        let query_input = cx.new(|cx| query_editor(window, cx));
        let note_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .placeholder("输入条文笔记或修订内容")
        });
        let query_changes = cx.subscribe_in(&query_input, window, |view, input, event, _, cx| {
            if input.entity_id() == view.chat_ui.query_input.entity_id()
                && matches!(event, InputEvent::Change)
            {
                view.invalidate_preview();
                cx.notify();
            }
        });
        Self {
            reader_focus: cx.focus_handle(),
            citation_focus: None,
            reader_group: None,
            result_focus: Vec::new(),
            first_citation_bounds: Rc::new(Cell::new(None)),
            chat_scroll: ScrollHandle::new(),
            search_turn_reveal: Rc::new(Cell::new(None)),
            search_reveal_focus: Rc::new(RefCell::new(None)),
            handled_search_completion: None,
            chat_viewport_height: Rc::new(Cell::new(px(0.))),
            answer_focus_reveal: FocusRevealTracker::default(),
            prepare_preview_focus: cx.focus_handle(),
            quick_note_focus: cx.focus_handle(),
            pending_preview_reveal: Rc::new(Cell::new(None)),
            preview_problem: None,
            overflow_preview: Rc::new(Cell::new(None)),
            reader_scroll: ScrollHandle::new(),
            retrieval_details: false,
            reader_transition: ReaderTransition::default(),
            reader_visible: false,
            notes_open: false,
            review_note: None,
            answer_focus: Vec::new(),
            answer_cancel: None,
            last_scope: None,
            last_raw_query: String::new(),
            preview_key_env: String::new(),
            result_limit: None,
            _query_changes: Rc::new(query_changes),
            query_input,
            note_input,
            note_save_focus: cx.focus_handle(),
            note_single_append_focus: cx.focus_handle(),
            reader_focus_reveal: FocusRevealTracker::default(),
            note_drafts: NoteDrafts::default(),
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
        let workspace_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("工作区目录（如 ./my-law-library）"));
        let embedding_pack_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("嵌入模型包目录（选填，留空用默认）")
        });
        let import_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("本地文档路径（如 .md 或 .txt）"));
        let backup_parent_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("现有备份父目录（新建 lawkb-backup-…）")
        });
        let restore_source_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("待恢复的 lawkb-backup-… 目录"));
        let restore_parent_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("现有恢复父目录（新建 lawkb-restored-…）")
        });
        let jurisdiction_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("法域（如 cn）"));
        let source_id_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("来源 ID（如 china-laws）"));
        let include_tags_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("包含标签（逗号分隔）"));
        let exclude_tags_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("排除标签（逗号分隔）"));
        let endpoint_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("OpenAI 兼容地址（如 https://api.example.com/v1）")
        });
        let model_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("模型 ID（按服务配置填写）"));
        let api_key_env_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value("LAWKB_API_KEY")
                .placeholder("环境变量名（勿填 API 密钥）")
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
        let mut scope_subscriptions: Vec<Subscription> = [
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
        let session_find = cx.new(|cx| InputState::new(window, cx).placeholder("搜索对话"));
        let session_find_subscription =
            cx.subscribe(&session_find, |_, _, _: &InputEvent, cx| cx.notify());
        // Also contain platform focus traversal that bypasses the key listener.
        let composer_scope = cx.focus_handle();
        scope_subscriptions.push(cx.on_focus_in(&composer_scope, window, |_, _, cx| cx.notify()));
        scope_subscriptions
            .push(cx.on_focus_out(&composer_scope, window, |_, _, _, cx| cx.notify()));
        let rail_focus = cx.focus_handle();
        let rail_modal_scope = cx.focus_handle();
        let rail_boundary = cx.on_focus_out(&rail_focus, window, |view, event, window, cx| {
            if !view.rail_visible || view.settings_open || window.focused(cx).is_none() {
                return;
            }
            if event.blurred.upgrade().as_ref() == Some(&view.rail_first) {
                view.rail_last.focus(window, cx);
            } else {
                view.rail_first.focus(window, cx);
            }
        });
        scope_subscriptions.push(cx.observe_window_bounds(window, |view, window, cx| {
            view.reconcile_resize_focus(window, cx);
        }));
        let reader_scope = cx.focus_handle();
        let reader_modal_scope = cx.focus_handle();
        let reader_first = cx.focus_handle();
        let reader_close_focus = cx.focus_handle();
        // The opaque focus band is rendered by this view, not by the Button's
        // internal focus style. Refresh the view when either possible close
        // handle enters or exits, including native platform focus traversal.
        for focus in [&reader_first, &reader_close_focus] {
            scope_subscriptions.push(cx.on_focus_in(focus, window, |_, _, cx| cx.notify()));
            scope_subscriptions.push(cx.on_focus_out(focus, window, |_, _, _, cx| cx.notify()));
        }
        let reader_boundary = cx.on_focus_out(&reader_scope, window, |view, event, window, cx| {
            if !view.reader_is_drawer(window) || window.focused(cx).is_none() {
                return;
            }
            if view.presenter.selected_block.is_none() {
                view.chat_ui.reader_focus.focus(window, cx);
            } else if event.blurred.upgrade().as_ref() == Some(&view.reader_first) {
                view.reader_last_handle().focus(window, cx);
            } else {
                view.reader_first.focus(window, cx);
            }
        });
        // Root dispatches its Tab actions before ordinary key-down listeners.
        // Explicitly wrap the semantic first/last controls before that dispatch,
        // with the framework trap containing all intermediate tab stops.
        let window_handle = window.window_handle();
        let weak_view = cx.entity().downgrade();
        scope_subscriptions.push(cx.intercept_keystrokes(move |event, window, app| {
            let key = &event.keystroke;
            let m = &key.modifiers;
            if window.window_handle() != window_handle
                || key.key != "tab"
                || m.control
                || m.platform
                || m.alt
                || m.function
            {
                return;
            }
            let _ = weak_view.update(app, |view, cx| {
                view.wrap_modal_tab(m.shift, window, cx);
            });
        }));
        Self {
            settings_open: false,
            rail_visible: false,
            rail_collapsed: false,
            rail_focus,
            rail_modal_scope,
            composer_scope,
            conversation_selection_focus: cx.focus_handle(),
            _rail_boundary: rail_boundary,
            reader_scope,
            reader_modal_scope,
            reader_first,
            reader_last: cx.focus_handle(),
            reader_close_focus,
            reader_opener: cx.focus_handle(),
            _reader_boundary: reader_boundary,
            reset_focus: cx.focus_handle(),
            embedding_rebuild_focus: cx.focus_handle(),
            import_cancel_focus: cx.focus_handle(),
            tuning_preview: None,
            rail_first: cx.focus_handle(),
            rail_last: cx.focus_handle(),
            rail_history_trigger_focus: cx.focus_handle(),
            rail_history_cancel_focus: cx.focus_handle(),
            rail_history_confirm_focus: cx.focus_handle(),
            rail_scroll: ScrollHandle::new(),
            rail_focus_reveal: FocusRevealTracker::default(),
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
            settings_was_dirty: false,
            chat_feedback_seen: String::new(),
            chat_toast: None,
            chat_feedback_serial: 0,
            chat_toast_timer: None,
            confirm_clear_history: false,
            chat_focus: None,
            limit_focus: cx.focus_handle(),
            settings_scroll: std::array::from_fn(|_| ScrollHandle::new()),
            settings_search_scroll: ScrollHandle::new(),
            settings_focus_reveal: FocusRevealTracker::default(),
            expanded_lists: Default::default(),
            config_json_open: false,
            settings_search_origin: None,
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
        self.chat_ui.preview_problem = None;
        self.chat_ui.pending_preview_reveal.set(None);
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
                    let mut titles = Vec::new();
                    for hit in &outcome.hits {
                        let title = hit.document_title.trim();
                        if !title.is_empty() && !titles.contains(&title) {
                            titles.push(title);
                        }
                    }
                    let sources = if titles.is_empty() {
                        String::new()
                    } else {
                        format!("（{}）", titles.join("、"))
                    };
                    format!(
                        "找到 {} 条本地证据{sources}，请核对原文及适用版本。",
                        outcome.hits.len()
                    )
                }),
                WorkerEvent::Answer {
                    event: lawkb_app::AnswerEvent::Completed(outcome),
                    ..
                } => Some(outcome.draft.clone()),
                _ => None,
            };
            if target.session == self.chats.active() {
                if target.kind == RequestKind::Search && terminal {
                    let state = self.chat_ui.search_turn_reveal.take();
                    if matches!(event, WorkerEvent::Search { .. }) && !self.settings_open {
                        self.chat_ui
                            .search_turn_reveal
                            .set(state.and_then(|s| s.completed(id, target.turn)));
                    }
                }
                self.presenter.apply(event);
                // Wait for the actual preview bounds after its associated
                // question and history, rather than resetting to the top.
                if target.kind == RequestKind::Preview && terminal {
                    self.chat_ui
                        .pending_preview_reveal
                        .set(self.presenter.answer_preview.is_some().then_some(id));
                    // Errors from preparing evidence belong beside the action,
                    // not above a potentially long conversation history.
                    self.chat_ui.preview_problem = self
                        .presenter
                        .error
                        .take()
                        .map(|error| crate::presenter::localized_error(&error));
                    if let Some(problem) = self.chat_ui.preview_problem.clone() {
                        self.chat_feedback_seen = self.presenter.status.clone();
                        self.show_chat_feedback(format!("预览失败，未发送。{problem}"), window, cx);
                    }
                }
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
                if target.kind == RequestKind::Preview && terminal {
                    parked
                        .ui
                        .pending_preview_reveal
                        .set(parked.display.answer_preview.is_some().then_some(id));
                    parked.ui.preview_problem = parked
                        .display
                        .error
                        .take()
                        .map(|error| crate::presenter::localized_error(&error));
                }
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
            if let WorkerEvent::Block { block, .. } = &event {
                // A successful citation load starts at the beginning, as in prototype.js
                // showLaw(). Reset only on success (a failed load leaves the old page intact).
                self.chat_ui
                    .reader_scroll
                    .set_offset(gpui_kit::point(px(0.), px(0.)));
                let current = self.chat_ui.note_input.read(cx).value().to_string();
                if let Some(draft) = self
                    .chat_ui
                    .note_drafts
                    .switch_to((block.block_id, block.version_id), &current)
                {
                    self.chat_ui.note_input.update(cx, |input, cx| {
                        input.set_value(draft, window, cx);
                    });
                }
            }
            // Saving another note inserts a row above the editor. Keep the
            // focused editor/save button reachable when that row expands the
            // reader, but do not move someone reading a different block.
            let keep_note_editor_visible = matches!(
                &event,
                WorkerEvent::NoteSaved { block_id: Some(block_id), .. }
                    if self.presenter.selected_block.as_ref().map(|block| block.block_id) == Some(*block_id)
            ) && self.chat_ui.notes_open
                && (self
                    .chat_ui
                    .note_input
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
                    || self.chat_ui.note_save_focus.is_focused(window)
                    || self.chat_ui.note_single_append_focus.is_focused(window));
            self.presenter.apply(event);
            if keep_note_editor_visible {
                self.chat_ui.reader_scroll.scroll_to_bottom();
            }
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
        self.presenter.mark_answer_stopped();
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
        !self.global_busy
            && !self.chat_ui.query_input.read(cx).is_composing()
            && !self.chat_ui.note_input.read(cx).is_composing()
    }

    fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_change_chat(cx) {
            return;
        }
        gpui_kit::base::TextSelection::clear(window, cx);
        self.chat_ui.search_turn_reveal.set(None);
        self.chats.new_session(ParkedChat {
            ui: self.chat_ui.clone(),
            display: std::mem::take(&mut self.presenter.conversation),
        });
        self.chat_ui = ChatUi::new(window, cx);
        self.chat_feedback_seen.clear();
        self.presenter.status = "新对话 · 仅检索本地资料".into();
        self.save_history();
        self.rail_visible = false;
        self.confirm_clear_history = false;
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
        gpui_kit::base::TextSelection::clear(window, cx);
        self.chat_ui.search_turn_reveal.set(None);
        let current = ParkedChat {
            ui: self.chat_ui.clone(),
            display: std::mem::take(&mut self.presenter.conversation),
        };
        let stored = match self.chats.switch(id, current) {
            Ok(next) | Err(next) => next,
        };
        self.rail_visible = false;
        self.confirm_clear_history = false;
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
        self.confirm_clear_history = false;
        if let Some(file) = &mut self.history_file {
            self.history_notice = file
                .save(&self.chats.archive())
                .err()
                .map(|error| format!("保存历史失败，原文件保留：{error}"));
        }
        cx.notify();
    }

    fn cancel_clear_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_clear_history = false;
        let trigger = self.rail_history_trigger_focus.clone();
        let view = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            let Some(view) = view.upgrade() else { return };
            let view = view.read(cx);
            if !view.confirm_clear_history
                && !view.settings_open
                && view.rail_focus.is_rendered(window)
            {
                trigger.focus(window, cx);
            }
        });
        cx.notify();
    }

    fn clear_history(&mut self, confirming: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Bind activation to the control that was actually rendered. A
        // repeated activation of the old request button cannot authorize a
        // destructive action that has not yet been presented.
        if confirming != self.confirm_clear_history {
            return;
        }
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
        if !confirming {
            self.confirm_clear_history = true;
            // The new confirmation uses distinct focus handles and a safe
            // Cancel default. In a short, scrolled rail, revealing this
            // control also brings the preceding irreversible-action warning
            // fully into view before a user can choose Confirm.
            let cancel = self.rail_history_cancel_focus.clone();
            let view = cx.entity().downgrade();
            window.on_next_frame(move |window, cx| {
                let Some(view) = view.upgrade() else { return };
                let view = view.read(cx);
                if view.confirm_clear_history
                    && !view.settings_open
                    && view.rail_focus.is_rendered(window)
                {
                    cancel.focus(window, cx);
                }
            });
            cx.notify();
            return;
        }
        self.confirm_clear_history = false;
        if let Some(file) = &mut self.history_file {
            if let Err(error) = file.clear() {
                self.history_notice = Some(format!("无法清除历史，保留原文件：{error}"));
                self.cancel_clear_history(window, cx);
                return;
            }
        }
        self.rail_visible = false;
        self.chats.reset_workspace();
        self.chat_ui = ChatUi::new(window, cx);
        self.presenter.conversation = ConversationDisplay::default();
        self.chat_focus = None;
        self.ask_consent = false;
        // A successful destructive action has confirmation feedback, not a persistent error row.
        // Re-arm an identical success after a previous clear; the fixed live region replaces itself.
        self.history_notice = None;
        self.chat_feedback_seen.clear();
        self.presenter.status = "已清除当前工作区会话历史；后续仅本次使用。".into();
        self.session_find
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.chat_ui
            .query_input
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    fn history_context_panel(
        &self,
        indices: std::ops::Range<usize>,
        latest: bool,
        layout: crate::visual::Layout,
        col_width: f32,
        reveal: &FocusRevealScope,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let session = self.chats.active();
        let mut rows = div().flex().flex_col().gap(px(layout.px(24.)));
        for index in indices {
            let question = &self.chats.active_questions()[index];
            let submitted = self
                .chats
                .active_responses()
                .get(index)
                .and_then(Option::as_deref);
            let duplicated_by_current_answer = submitted.is_some_and(|response| {
                is_rendered_current_answer(
                    index,
                    self.chats.active_questions().len(),
                    response,
                    self.presenter
                        .answer_outcome
                        .as_ref()
                        .map(|answer| answer.draft.as_str()),
                )
            });
            rows = rows.child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div().flex().justify_end().child(
                            div()
                                .max_w(px(col_width * 0.88))
                                .px(px(layout.px(18.4)))
                                .py(px(layout.px(13.12)))
                                .rounded(px(layout.px(18.88)))
                                .rounded_br(px(layout.px(4.8)))
                                .bg(cx.theme().accent)
                                .text_color(cx.theme().foreground)
                                .text_size(px(layout.px(16.)))
                                .line_height(px(layout.px(25.6)))
                                .whitespace_normal()
                                .child(
                                    crate::reader_text::label(
                                        ("history-question", index),
                                        question.clone(),
                                        &self.conversation_selection_focus,
                                        index as u64 * 2,
                                    )
                                    .line_height(px(layout.px(25.6))),
                                ),
                        ),
                    )
                    .when_some(submitted, |el, response| {
                        // Saved turns can contain either a retrieval summary or a draft.
                        // Do not infer evidence quality or provenance from the saved text.
                        el.child(
                            div()
                                .mt(px(layout.px(if layout.rail_docked { 30.4 } else { 22.4 })))
                                .mb(px(layout.px(16.)))
                                .flex()
                                .items_center()
                                .gap(px(layout.px(10.4)))
                                .child(crate::visual::answer_mark().size(px(layout.px(32.))))
                                .child(
                                    div()
                                        .text_size(px(layout.px(16.)))
                                        .font_weight(FontWeight::BOLD)
                                        .child("LawKB"),
                                )
                                .child(
                                    div()
                                        .text_size(px(layout.px(13.)))
                                        .text_color(cx.theme().muted_foreground)
                                        .child("对话记录"),
                                ),
                        )
                        // The current final draft already has a dedicated, labeled
                        // evidence panel below. Showing its raw text here duplicates
                        // the answer outside its review warning. Earlier or restored
                        // history is unchanged, even if it contains identical text.
                        .when(!duplicated_by_current_answer, |el| {
                            el.child(
                                crate::reader_text::label(
                                    ("history-response", index),
                                    response.to_owned(),
                                    &self.conversation_selection_focus,
                                    index as u64 * 2 + 1,
                                )
                                .text_size(px(layout.px(16.)))
                                .line_height(px(layout.px(31.2))),
                            )
                        })
                    })
                    .child(div().h(px(layout.px(8.))))
                    .child(
                        Checkbox::new(("include-context", index))
                            .label("纳入下一次本地检索")
                            .checked(self.chats.included_context(index))
                            .on_click(cx.listener(move |view, checked, window, cx| {
                                if view.chat_action_in_scope(session, window, cx) {
                                    view.chats.set_context(index, *checked);
                                    view.ask_consent = false;
                                    cx.notify();
                                }
                            }))
                            .reveal_in(reveal),
                    ),
            );
        }
        div().flex().flex_col().gap_2()
            .when(!self.chats.active_questions().is_empty(), |el| el
                .child(div().id(if latest { "session-history" } else { "older-history" }).child(rows))
                .when(latest, |el| el.child(Label::new("历史问题和结果摘要 · 非当前有效证据；选中的历史问题仅用于下一次本地检索，外部生成不会自动使用。").text_sm().text_color(cx.theme().muted_foreground))))
    }

    // Only the initial placeholder may be hidden. A second in-memory draft
    // must remain reachable even before a workspace is opened.
    fn first_session(&self) -> bool {
        self.workspace_path.is_none()
            && self.chats.active_questions().is_empty()
            && self.chats.visible("").nth(1).is_none()
    }

    fn library_start(
        &self,
        layout: crate::visual::Layout,
        width: f32,
        height: f32,
        action_first: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let welcome = self.workspace_path.is_none();
        let action = Button::new("empty-library-settings")
            .when(welcome, |button| button.primary())
            .label(if welcome {
                "选择工作区"
            } else {
                "管理知识库"
            })
            .h(px(layout.px(36.)))
            .px(px(layout.px(14.)))
            .rounded(px(layout.px(7.)))
            .on_click(cx.listener(|view, _, window, cx| view.switch_page(true, window, cx)));
        let description = div()
            .text_color(cx.theme().muted_foreground)
            .text_size(px(layout.px(16.)))
            .line_height(px(layout.px(28.)))
            .child(if welcome {
                "选择一个工作区，再导入需要检索的资料。成功打开后，下次启动会自动尝试重开。"
            } else {
                "引用以当前工作区的有效证据为准。证据不足时不会生成回答。"
            });
        let short = height <= layout.px(528.);
        let top = if short {
            0.
        } else if width <= layout.px(960.) {
            layout.px(16.)
        } else {
            (height * 0.12).clamp(layout.px(16.), layout.px(144.))
        };
        div()
            .flex()
            .flex_col()
            .items_start()
            .w_full()
            .max_w(px(layout.px(480.)))
            .mx_auto()
            .mt(px(top))
            .when(!short, |el| {
                el.child(
                    div()
                        .size(px(layout.px(51.2)))
                        .mb(px(layout.px(29.)))
                        .child(crate::visual::answer_mark().size_full()),
                )
            })
            .child(
                div()
                    .text_size(px(layout.px(25.28)))
                    .line_height(px(layout.px(38.)))
                    .font_weight(FontWeight::BOLD)
                    .child(if welcome {
                        "打开本地知识库"
                    } else if action_first {
                        "管理本地知识库"
                    } else {
                        "在本地知识库中检索法律资料"
                    }),
            )
            .children(if action_first {
                [
                    div().mt(px(layout.px(10.))).child(action),
                    description.mt(px(layout.px(12.))),
                ]
            } else {
                [
                    description.mt(px(layout.px(8.))),
                    div().mt(px(layout.px(24.))).child(action),
                ]
            })
    }

    fn session_panel(
        &self,
        layout: crate::visual::Layout,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let filter = self.session_find.read(cx).value();
        let active = self.chats.active();
        let disabled = !self.can_change_chat(cx);
        let initial = self.first_session();
        let confirming = self.confirm_clear_history;
        let has_matches = !initial && self.chats.visible(filter.as_ref()).next().is_some();
        let reveal = self.rail_focus_reveal.scope(Some(self.rail_scroll.clone()));
        let menu =
            SidebarMenu::new().children(
                self.chats
                    .visible(filter.as_ref())
                    .filter(|_| !initial)
                    .map(|session| {
                        let id = session.id;
                        let selected = id == active;
                        SidebarMenuItem::new(session.title.clone())
                            .icon(crate::visual::icon("chat").size(px(layout.px(16.))))
                            .min_h(px(layout.px(42.)))
                            .px(px(layout.px(10.4)))
                            .when(selected, |item| {
                                item.border_l(px(layout.px(3.)))
                                    .border_color(cx.theme().accent_foreground)
                                    .pl(px(layout.px(7.4)))
                            })
                            .gap_x(px(layout.px(11.2)))
                            .text_size(px(layout.px(14.)))
                            .rounded(px(layout.px(8.)))
                            .id(format!("chat-{id}"))
                            .accessibility_label(if selected {
                                format!("当前会话：{}", session.title)
                            } else {
                                session.title.clone()
                            })
                            .active(selected)
                            .disable(disabled)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.select_chat(id, window, cx)
                            }))
                    }),
            );
        div()
            .id("chat-sessions")
            .test_support()
            .track_focus(&self.rail_focus)
            .tab_stop(false)
            .flex()
            .flex_col()
            .h_full()
            .min_h_0()
            // The rail needs its own scrollport when a short/high-zoom
            // viewport (or a history warning/confirmation) cannot fit every
            // fixed area. Keep a real viewport for the virtualized session
            // menu rather than letting the two fixed sections erase it.
            .track_scroll(&self.rail_scroll)
            .overflow_y_scroll()
            .w(px(layout.rail_width))
            .flex_shrink_0()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .child(
                div()
                    .w_full()
                    .h(px(layout.px(64.)))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pl(px(layout.px(18.)))
                    .pr(px(layout.px(18.)))
                    .pt(px(layout.px(12.)))
                    .child(
                        div()
                            .id("lawkb-brand-logo")
                            .role(gpui_kit::Role::Image)
                            .aria_label("LawKB")
                            .w(px(layout.px(116.)))
                            .h(px(layout.px(116. * 70. / 348.)))
                            .child(
                                crate::visual::brand_logo(cx.theme().mode.is_dark()).size_full(),
                            ),
                    )
                    .child(
                        Button::new("rail-toggle")
                            .track_focus(&self.rail_first)
                            .ghost()
                            .child(crate::visual::icon("panel").size(px(layout.px(19.2))))
                            .accessibility_label("收起会话栏")
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.hide_rail(layout.rail_docked, window, cx);
                            }))
                            .reveal_in(&reveal),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .flex_shrink_0()
                    .px(px(layout.px(16.)))
                    .pt(px(layout.px(13.)))
                    .child(
                        Button::new("new-chat")
                            .primary()
                            .h(px(layout.px(42.)))
                            .px(px(layout.px(12.)))
                            .accessibility_label("新建会话")
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .gap(px(layout.px(10.)))
                                    .child(crate::visual::icon("plus").size(px(layout.px(16.))))
                                    .child(
                                        div()
                                            .text_size(px(layout.px(14.)))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("新对话"),
                                    )
                                    .child(div().flex_1())
                                    .child(div().text_size(px(layout.px(12.32))).child(
                                        if cfg!(target_os = "macos") {
                                            "⌘ N"
                                        } else {
                                            "Ctrl N"
                                        },
                                    )),
                            )
                            .disabled(disabled)
                            .on_click(cx.listener(|view, _, window, cx| view.new_chat(window, cx)))
                            .reveal_in(&reveal),
                    )
                    .child(
                        gpui_kit::Styled::h(
                            Input::new(&self.session_find)
                                .id("find-chat")
                                .accessibility_id("find-chat")
                                .aria_label("查找会话")
                                .prefix(crate::visual::icon("search").size(px(layout.px(18.))))
                                .with_size(Size::Medium)
                                .pl(px(layout.px(11.2)))
                                .gap(px(layout.px(8.8))),
                            px(layout.px(40.)),
                        )
                        .reveal_in(&reveal),
                    )
                    .child(
                        Label::new(if initial {
                            "暂时没有会话"
                        } else {
                            "会话"
                        })
                        .ml(px(layout.px(11.2)))
                        .mt(px(layout.px(13.)))
                        .text_size(px(layout.px(12.7)))
                        .text_color(cx.theme().muted_foreground),
                    ),
            )
            .when(!initial && !has_matches, |el| {
                el.child(div().px_4().child(Label::new("没有匹配的会话")))
            })
            .child(
                div()
                    .id("chat-list")
                    .test_support()
                    .flex_1()
                    // One full scaled row (42px) plus the native sidebar's
                    // vertical padding, with room for its scroll affordance.
                    .min_h(px(layout.px(if has_matches { 72. } else { 0. })))
                    .child(
                        Sidebar::new("session-sidebar")
                            .w_full()
                            .child(menu.px(px(layout.px(4.))).gap(px(layout.px(2.24)))),
                    )
                    .reveal_in(&reveal),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .flex_shrink_0()
                    .px(px(layout.px(16.)))
                    .when(
                        self.history_file.is_some() || self.workspace_path.is_some(),
                        |el| {
                            el.child(
                                Label::new(
                                    if self.history_file.as_ref().is_some_and(HistoryFile::enabled)
                                    {
                                        "会话 · 已开启保存"
                                    } else {
                                        "会话 · 仅本机内存"
                                    },
                                )
                                .text_sm()
                                .text_color(cx.theme().muted_foreground),
                            )
                            .when(
                                self.history_file.as_ref().is_some_and(|f| !f.enabled()),
                                |el| {
                                    el.child(
                                        Button::new("enable-local-history")
                                            .ghost()
                                            .label("在此工作区保存历史")
                                            .disabled(disabled)
                                            .on_click(
                                                cx.listener(|view, _, _, cx| {
                                                    view.enable_history(cx)
                                                }),
                                            )
                                            .reveal_in(&reveal),
                                    )
                                },
                            )
                            .when(self.confirm_clear_history, |el| {
                                el.child(Label::new(
                                    "确认清除当前工作区历史？将结束本次会话且不可撤销。",
                                ))
                                .child(
                                    Button::new("cancel-clear-history")
                                        .track_focus(&self.rail_history_cancel_focus)
                                        .label("取消清除")
                                        .on_click(cx.listener(|view, _, window, cx| {
                                            view.cancel_clear_history(window, cx);
                                        }))
                                        .reveal_in(&reveal),
                                )
                            })
                            .child(
                                Button::new(if confirming {
                                    "confirm-clear-local-history"
                                } else {
                                    "clear-local-history"
                                })
                                .track_focus(if confirming {
                                    &self.rail_history_confirm_focus
                                } else {
                                    &self.rail_history_trigger_focus
                                })
                                .ghost()
                                .label(if confirming {
                                    "确认清除历史"
                                } else {
                                    "清除会话历史"
                                })
                                .disabled(
                                    disabled
                                        || self.workspace_path.is_none()
                                            && self.history_file.is_none(),
                                )
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.clear_history(confirming, window, cx)
                                }))
                                .reveal_in(&reveal),
                            )
                        },
                    )
                    .when_some(self.history_notice.as_ref(), |el, notice| {
                        el.child(Label::new(notice.clone()))
                    })
                    .child(
                        div()
                            .w_full()
                            .border_t_1()
                            .border_color(cx.theme().sidebar_border)
                            .h(px(layout.px(71.)))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .justify_center()
                            .child(
                                Button::new("switch-page")
                                    .track_focus(&self.rail_last)
                                    .ghost()
                                    .w_full()
                                    .h(px(layout.px(44.)))
                                    .px(px(layout.px(12.)))
                                    .accessibility_label("设置")
                                    .child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .items_center()
                                            .gap(px(layout.px(9.)))
                                            .child(
                                                crate::visual::icon("gear")
                                                    .size(px(layout.px(19.2))),
                                            )
                                            .child(
                                                div().text_size(px(layout.px(15.2))).child("设置"),
                                            )
                                            .child(div().flex_1())
                                            .child(div().text_size(px(layout.px(12.32))).child(
                                                if cfg!(target_os = "macos") {
                                                    "⌘ ,"
                                                } else {
                                                    "Ctrl ,"
                                                },
                                            )),
                                    )
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.switch_page(true, window, cx)
                                    }))
                                    .reveal_in(&reveal),
                            ),
                    ),
            )
            .vertical_scrollbar(&self.rail_scroll)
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
            PathPicker::Workspace => "选择或创建 LawKB 工作区文件夹",
            PathPicker::EmbeddingPack => "选择已校验的嵌入模型包文件夹",
            PathPicker::Import => "选择 Markdown 或文本资料",
            PathPicker::BackupParent => "选择新备份的父目录",
            PathPicker::RestoreSource => "选择 LawKB 备份目录",
            PathPicker::RestoreParent => "选择恢复工作区的父目录",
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

    fn current_search_completion_feedback(&self) -> Option<SearchCompletionFeedback> {
        let outcome = self.presenter.search.as_ref()?;
        let session = self.chats.active();
        completed_search_feedback(
            session,
            self.presenter.last_search_request,
            &self.presenter.status,
            outcome.hits.len(),
            outcome.evidence_status,
            self.requests.pending_search(session),
        )
    }

    fn dismiss_review_list_feedback(&mut self) {
        if self.chat_toast.as_ref().is_some_and(|feedback| {
            is_review_list_feedback(&feedback.message, self.presenter.review_notes.len())
        }) {
            // The list load has already been announced. Opening a review makes
            // that success redundant; do not paint it over the source action
            // (or let it reappear when the drawer closes).
            self.chat_toast = None;
            self.chat_toast_timer = None;
        }
    }

    fn show_chat_feedback(&mut self, message: String, window: &mut Window, cx: &mut Context<Self>) {
        // An explicit refusal or error can follow successful local evidence
        // without changing the presenter's status. Do not overwrite it with
        // an unhandled completion announcement on the next render.
        if let Some(search) = self.current_search_completion_feedback() {
            self.chat_ui.handled_search_completion = Some(search.request);
        }
        self.set_chat_feedback(message, None, window, cx);
    }

    fn set_chat_feedback(
        &mut self,
        message: String,
        search: Option<SearchCompletionFeedback>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.chat_toast_timer = None;
        self.chat_feedback_serial = self.chat_feedback_serial.wrapping_add(1);
        let serial = self.chat_feedback_serial;
        self.chat_toast = Some(ChatFeedback {
            message,
            search,
            serial,
        });
        let delay = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(3400));
        self.chat_toast_timer = Some(cx.spawn_in(window, async move |this, cx| {
            delay.await;
            let _ = this.update_in(cx, |view, _, cx| {
                // Dropping the previous task is normally sufficient, but an
                // already queued expiry must not dismiss a newer notification.
                if view
                    .chat_toast
                    .as_ref()
                    .is_some_and(|feedback| feedback.serial == serial)
                {
                    view.chat_toast = None;
                    cx.notify();
                }
            });
        }));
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

    fn open_embedding_rebuild_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.settings_open
            || self.settings_ui.category != Category::Models
            || !self.presenter.embedding_needs_rebuild
        {
            return;
        }
        // This is navigation only. Never rebuild, alter preferences, or
        // dispatch a worker command on behalf of the user. Start the Index
        // page at its top and leave focus on its safe navigation/search area.
        self.settings_scroll[Category::Index as usize] = ScrollHandle::new();
        self.choose_category(Category::Index, window, cx);
        self.settings_ui
            .search
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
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
            crate::visual::apply_theme(
                theme,
                crate::visual::palette(mode.is_dark(), pref.high_contrast),
                pref.zoom_percent,
            );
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
    fn settings_scroll_handle(&self, cx: &Context<Self>) -> &ScrollHandle {
        // Input text can update before the deferred Change listener runs.
        // Never let the shorter filtered layout clamp the category's scroll offset.
        if self.settings_search_origin.is_some()
            || !self.settings_ui.search.read(cx).value().trim().is_empty()
        {
            &self.settings_search_scroll
        } else {
            &self.settings_scroll[self.settings_ui.category as usize]
        }
    }

    fn settings_reveal_scope(&self, cx: &Context<Self>, active: bool) -> FocusRevealScope {
        self.settings_focus_reveal
            .scope(active.then(|| self.settings_scroll_handle(cx).clone()))
    }

    fn settings_dirty(&self, cx: &Context<Self>) -> bool {
        self.settings_ui.dirty(cx) || self.connection_draft(cx) != self.settings_ui.saved_model
    }
    pub(crate) fn settings_query_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tuning_preview = None;
        self.settings_ui.confirm_reset = false;
        let query = self.settings_ui.search.read(cx).value();
        if query.trim().is_empty() {
            if let Some((category, offset)) = self.settings_search_origin.take() {
                self.settings_scroll[category as usize].set_offset(offset);
                self.settings_ui.category = category;
                self.settings_ui.sync_category(window, cx);
            }
            cx.notify();
            return;
        }
        let category = self.settings_ui.category;
        self.settings_search_origin
            .get_or_insert_with(|| (category, self.settings_scroll[category as usize].offset()));
        self.settings_search_scroll = ScrollHandle::new();
        if let Some(path) = self.settings_ui.error_path.as_deref()
            && self.settings_ui.tuning.as_ref().is_some_and(|form| {
                form.rows.iter().any(|row| {
                    row.field.path == path
                        && row.field.accessible_label == query.as_ref()
                        && matches!(&row.editor, Editor::List { .. })
                })
            })
        {
            // The failed field is the sole filtered row; its JSON editor is last.
            self.settings_search_scroll.scroll_to_bottom();
        }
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
            self.settings_ui.sync_category(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn choose_category(
        &mut self,
        category: Category,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tuning_preview = None;
        self.settings_ui.confirm_reset = false;
        // Explicit navigation wins over restoration when clearing the filter.
        self.settings_search_origin = None;
        self.settings_ui.category = category;
        self.settings_ui.error_path = None;
        self.settings_ui
            .search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.settings_ui.sync_category(window, cx);
        cx.notify();
    }

    pub(crate) fn choose_appearance(
        &mut self,
        label: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (appearance, contrast) = match label {
            "跟随系统" => (Appearance::System, false),
            "浅色" => (Appearance::Light, false),
            "深色" => (Appearance::Dark, false),
            "高对比度" => (Appearance::Light, true),
            _ => return,
        };
        self.settings_ui.ui.appearance = appearance;
        self.settings_ui.ui.high_contrast = contrast;
        Self::apply_appearance(&self.settings_ui.ui, window, cx);
        cx.notify();
    }

    pub(crate) fn choose_zoom(&mut self, label: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(zoom) = label
            .strip_suffix('%')
            .and_then(|v| v.parse::<u16>().ok())
            .filter(|v| [100, 125, 150, 175, 200].contains(v))
        else {
            return;
        };
        self.settings_ui.ui.zoom_percent = zoom;
        Self::apply_appearance(&self.settings_ui.ui, window, cx);
        cx.notify();
    }

    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_ui.category == Category::Tuning && self.settings_ui.tuning.is_none() {
            self.settings_ui.notice = Some("调优文件无法读取，原件已保留。".into());
            cx.notify();
            return;
        }

        if self.tuning_preview.is_some() {
            self.settings_ui.notice = Some("正在预览导入。请先取消，或明确载入待保存草稿。".into());
            self.import_cancel_focus.focus(window, cx);
            cx.notify();
            return;
        }

        // A clean save is a no-op for mouse, keyboard and accessibility clients.
        // In particular, keep an existing notice instead of announcing a write.
        if !self.settings_dirty(cx) {
            return;
        }

        self.settings_ui.confirm_reset = false;
        self.settings_ui.error_path = None;
        let connection = self.connection_draft(cx);
        if let Err(error) = connection.validate() {
            self.settings_ui.category = Category::Models;
            self.settings_ui.sync_category(window, cx);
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
                                self.settings_ui.sync_category(window, cx);
                            }
                            if let Some(row) = form.rows.iter().find(|row| row.field.path == path) {
                                // Keep the exact failed field visible instead of restoring a
                                // previously scrolled, unfiltered category around the focus.
                                self.settings_search_origin = None;
                                let filter = row.field.accessible_label.clone();
                                self.settings_ui.search.update(cx, |input, cx| {
                                    input.set_value(filter, window, cx);
                                });
                                if matches!(&row.editor, Editor::List { .. }) {
                                    self.expanded_lists.insert(row.field.path.clone());
                                    self.settings_search_scroll.scroll_to_bottom();
                                }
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
        self.tuning_preview = None;
        self.settings_ui.confirm_reset = false;
        self.settings_ui.ui = self.settings_ui.saved_ui.clone();
        self.settings_ui.sync_appearance(window, cx);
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
        self.tuning_preview = None;
        self.settings_ui.confirm_reset = false;
        self.settings_open = settings;
        gpui_kit::base::TextSelection::clear(window, cx);
        self.chat_ui.search_turn_reveal.set(None);
        self.settings_focus_reveal.clear();
        self.chat_ui.answer_focus_reveal.clear();
        self.chat_ui.reader_focus_reveal.clear();
        self.settings_was_dirty = false;
        self.chat_toast_timer = None;
        self.chat_toast = None;
        self.chat_feedback_seen = self.presenter.status.clone();
        self.settings_ui.notice = None;
        if settings {
            self.chat_focus = window.focused(cx);
            self.settings_search_origin = None;
            self.settings_scroll[Category::Workspace as usize] = ScrollHandle::new();
            self.settings_ui.category = Category::Workspace;
            self.settings_ui.sync_category(window, cx);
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
        self.settings_ui.confirm_reset = false;
        if self.settings_open == settings {
            return;
        }
        // A button can bypass navigation_key. Hiding the editor mid-preedit
        // leaves its marked range alive and traps Escape on the settings page.
        if settings && self.chat_ui.query_input.read(cx).is_composing() {
            self.chat_ui
                .query_input
                .read(cx)
                .focus_handle(cx)
                .focus(window, cx);
            self.show_chat_feedback(
                "请先选词或按 Esc 取消组合输入，再打开设置。".into(),
                window,
                cx,
            );
            return;
        }
        if settings {
            self.confirm_clear_history = false;
        }
        if !settings && self.settings_dirty(cx) {
            if self.settings_ui.leave_pending {
                return;
            }
            self.settings_ui.leave_pending = true;
            let view = cx.entity();
            let keep_focus = cx.focus_handle();
            let safe_focus = keep_focus.clone();
            let scale = f32::from(self.settings_ui.ui.zoom_percent) / 100.;
            window.open_alert_dialog(cx, move |dialog, _, _| {
                let discard = view.clone();
                let keep = view.clone();
                let enter = view.clone();
                let escape = view.clone();
                let close = view.clone();
                dialog
                    .centered()
                    .width(px(480. * scale))
                    .p(px(24. * scale))
                    .rounded(px(16. * scale))
                    .title("有未保存的设置")
                    .description("离开会放弃本次未保存的界面偏好、连接和调优草稿，不影响资料库。")
                    .footer(
                        DialogFooter::new()
                            .flex_wrap()
                            .gap(px(8. * scale))
                            .child(
                                Button::new("leave-settings-discard")
                                    .label("放弃并返回")
                                    .h(px(36. * scale))
                                    .on_click(move |_, window, cx| {
                                        discard.update(cx, |view, cx| {
                                            if view.settings_ui.leave_pending {
                                                view.settings_ui.leave_pending = false;
                                                view.discard_settings(window, cx);
                                                view.finish_page_switch(false, window, cx);
                                            }
                                        });
                                        window.close_dialog(cx);
                                    }),
                            )
                            .child(
                                Button::new("leave-settings-keep")
                                    .label("继续编辑")
                                    .primary()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .h(px(36. * scale))
                                    .track_focus(&safe_focus)
                                    .on_click(move |_, window, cx| {
                                        keep.update(cx, |view, cx| {
                                            view.settings_ui.leave_pending = false;
                                            cx.notify();
                                        });
                                        window.close_dialog(cx);
                                    }),
                            ),
                    )
                    // Dialog-wide Enter and Escape are always non-destructive.
                    // Only activation of the explicitly focused discard button may leave.
                    .on_ok(move |_, _, cx| {
                        enter.update(cx, |view, cx| {
                            view.settings_ui.leave_pending = false;
                            cx.notify();
                        });
                        true
                    })
                    .on_cancel(move |_, _, cx| {
                        escape.update(cx, |view, cx| {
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
            // GPUI normally focuses the first footer control; the safe action is
            // second visually in the approved prototype and must take initial focus.
            keep_focus.focus(window, cx);
            return;
        }
        self.finish_page_switch(settings, window, cx);
    }

    // The previous dispatch tree still identifies the focused control here.
    // Resize can remove that control or make the reader modal without a key/mouse event.
    fn reconcile_resize_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_open || self.ask_consent || window.focused(cx).is_none() {
            return;
        }
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width);
        let mut layout = crate::visual::Layout::new(
            width,
            f32::from(viewport.height),
            self.settings_ui.ui.zoom_percent,
        );
        let rail_overlay = !layout.rail_docked && self.rail_visible;
        let rail_will_be_visible = (layout.rail_docked && !self.rail_collapsed) || rail_overlay;
        layout.rail_docked &= !self.rail_collapsed;
        if self.chat_ui.reader_visible
            && !rail_overlay
            && !layout.can_dock_reader(width)
            && !self.reader_scope.contains_focused(window, cx)
            && !self.reader_modal_scope.contains_focused(window, cx)
        {
            self.chat_ui.reader_focus.focus(window, cx);
        } else if !rail_will_be_visible
            && (self.rail_focus.contains_focused(window, cx)
                || self.rail_modal_scope.contains_focused(window, cx))
        {
            self.chat_ui
                .query_input
                .read(cx)
                .focus_handle(cx)
                .focus(window, cx);
        }
    }

    fn reader_is_drawer(&self, window: &Window) -> bool {
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width);
        let mut layout = crate::visual::Layout::new(
            width,
            f32::from(viewport.height),
            self.settings_ui.ui.zoom_percent,
        );
        layout.rail_docked &= !self.rail_collapsed;
        !self.settings_open
            && !self.rail_visible
            && self.chat_ui.reader_visible
            && !layout.can_dock_reader(width)
    }

    fn chat_action_in_scope(
        &self,
        session: SessionId,
        window: &Window,
        cx: &Context<Self>,
    ) -> bool {
        self.chats.active() == session
            && !self.settings_open
            && !self.rail_visible
            && !self.reader_is_drawer(window)
            && !self.chat_ui.query_input.read(cx).is_composing()
            && !self.chat_ui.note_input.read(cx).is_composing()
            && !self.session_find.read(cx).is_composing()
    }

    fn local_result_action_in_scope(
        &self,
        session: SessionId,
        request: u64,
        window: &Window,
        cx: &Context<Self>,
    ) -> bool {
        self.chat_action_in_scope(session, window, cx)
            && self.presenter.last_search_request == request
            && self.presenter.search.is_some()
            && !self.requests.pending_search(session)
    }

    fn reader_last_handle(&self) -> &FocusHandle {
        if self.chat_ui.notes_open
            && self.chat_ui.review_note.is_none()
            && self.presenter.selected_block.is_some()
        {
            // Do not recycle a focused Save handle as Append when the first
            // note arrives. The drawer boundary follows its real last action.
            if self.presenter.selected_notes.len() == 1 {
                &self.chat_ui.note_single_append_focus
            } else {
                &self.chat_ui.note_save_focus
            }
        } else {
            &self.reader_last
        }
    }

    fn hide_rail(&mut self, docked: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_clear_history = false;
        self.rail_visible = false;
        if docked {
            self.rail_collapsed = true;
        }
        self.chat_ui
            .query_input
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    /// Wrap only modal endpoints and leave ordinary traversal to GPUI's Root.
    /// Separate modal scopes are absent in the docked/wide layout, so an old
    /// trap registration cannot capture normal navigation after a resize.
    fn wrap_modal_tab(&self, reverse: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (first, last, _drawer) = if self.rail_visible
            && !self.settings_open
            && self.rail_modal_scope.contains_focused(window, cx)
            && !self.session_find.read(cx).is_composing()
        {
            (&self.rail_first, &self.rail_last, "rail")
        } else if self.reader_is_drawer(window)
            && self.reader_modal_scope.contains_focused(window, cx)
            && self.presenter.selected_block.is_some()
            && !self.chat_ui.note_input.read(cx).is_composing()
        {
            (&self.reader_first, self.reader_last_handle(), "reader")
        } else {
            return;
        };
        let target = if reverse && first.is_focused(window) {
            last
        } else if !reverse && last.is_focused(window) {
            first
        } else {
            return;
        };
        target.focus(window, cx);
        cx.stop_propagation();
        #[cfg(feature = "driver")]
        crate::startup_log(format!(
            "drawer focus wrapped: {_drawer} {}",
            if reverse { "reverse" } else { "forward" }
        ));
    }

    fn navigation_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.is_held {
            return;
        }
        if !self.settings_open && self.chat_ui.query_input.read(cx).is_composing() {
            let key = &event.keystroke;
            if (key.modifiers.control || key.modifiers.platform) && key.key == "," {
                self.switch_page(true, window, cx);
            }
            return;
        }
        let key = &event.keystroke;
        let m = &key.modifiers;
        let primary = if cfg!(target_os = "macos") {
            m.platform && !m.control
        } else {
            m.control && !m.platform
        };
        if primary
            && !m.shift
            && !m.alt
            && key.key == "n"
            && !self.settings_open
            && !self.ask_consent
            && !self.reader_is_drawer(window)
            && !self.session_find.read(cx).is_composing()
            && !self.chat_ui.note_input.read(cx).is_composing()
        {
            self.new_chat(window, cx);
        } else if self.reader_is_drawer(window)
            && key.key == "f6"
            && !m.control
            && !m.platform
            && !m.alt
        {
            self.chat_ui.reader_focus.focus(window, cx);
        } else if !self.settings_open
            && self.confirm_clear_history
            && self.rail_focus.contains_focused(window, cx)
            && key.key == "escape"
            && !self.session_find.read(cx).is_composing()
        {
            self.cancel_clear_history(window, cx);
            window.prevent_default();
            cx.stop_propagation();
        } else if !self.settings_open && self.rail_visible && key.key == "escape" {
            if self.session_find.read(cx).is_composing() {
                return;
            }
            self.hide_rail(false, window, cx);
        } else if self.settings_open
            && self.settings_ui.category == Category::Models
            && self.presenter.embedding_needs_rebuild
            && self.embedding_rebuild_focus.is_focused(window)
            && key.key == "enter"
            && !m.control
            && !m.platform
            && !m.alt
            && !m.shift
        {
            self.open_embedding_rebuild_settings(window, cx);
            window.prevent_default();
        } else if self.settings_open && (m.control || m.platform) && key.key == "s" {
            self.save_settings(window, cx);
        } else if self.settings_open && (m.control || m.platform) && key.key == "f" {
            if self.settings_ui.search.read(cx).is_composing() {
                return;
            }
            self.settings_ui
                .search
                .read(cx)
                .focus_handle(cx)
                .focus(window, cx);
            window.dispatch_action(Box::new(gpui_kit::component::input::SelectAll), cx);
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
                            Editor::List { add, .. } => add.read(cx).focus_handle(cx),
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
                if self.presenter.selected_block.is_some() && self.chat_ui.reader_visible {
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
                .map_or_else(
                    || {
                        usize::from(
                            !self.settings_open
                                && self.conversation_selection_focus.is_focused(window)
                                && stops.len() > 1,
                        )
                    },
                    |index| (index + 1) % stops.len(),
                );
            if !self.settings_open && self.chat_ui.result_focus.first() == Some(&stops[next]) {
                self.reveal_first_citation(cx);
            }
            stops[next].focus(window, cx);
        } else if (m.control || m.platform) && key.key == "," {
            self.switch_page(true, window, cx);
        } else if self.settings_open && self.tuning_preview.is_some() && key.key == "escape" {
            if self.settings_ui.transfer_path.read(cx).is_composing() {
                return;
            }
            self.cancel_tuning_import(window, cx);
        } else if self.settings_open && self.settings_ui.confirm_reset && key.key == "escape" {
            self.settings_ui.confirm_reset = false;
            cx.notify();
        } else if self.settings_open
            && ((m.alt && key.key == "left")
                || (m.platform && key.key == "[")
                || key.key == "escape")
        {
            self.switch_page(false, window, cx);
        } else if (self.reader_scope.contains_focused(window, cx)
            || self.reader_modal_scope.contains_focused(window, cx))
            && key.key == "escape"
        {
            if self.chat_ui.note_input.read(cx).is_composing() {
                return;
            }
            self.close_reader(window, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn answer_recovery_visible(&self) -> bool {
        show_answer_recovery(
            self.presenter.answer_interruption,
            self.presenter.answer_streaming,
            self.presenter.answer_outcome.is_some(),
            self.presenter.answer_preview.is_some(),
            self.presenter.search.is_some(),
        )
    }

    fn return_to_local_evidence(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.answer_recovery_visible()
            || self.global_busy
            || self.requests.pending_preview(self.chats.active())
            || !self.presenter.search.as_ref().is_some_and(|search| {
                search.evidence_status != lawkb_app::EvidenceStatus::Insufficient
                    && !search.hits.is_empty()
            })
        {
            return;
        }
        let Some(first) = self.chat_ui.result_focus.first().cloned() else {
            return;
        };
        // Stay with the independently retrieved local result, not any tokens
        // or claimed citations from the incomplete model draft.
        self.reveal_first_citation(cx);
        first.focus(window, cx);
        cx.notify();
    }

    fn reveal_first_citation(&self, cx: &mut Context<Self>) {
        self.chat_ui.search_turn_reveal.set(None);
        let Some(citation) = self.chat_ui.first_citation_bounds.get() else {
            return;
        };
        let scroll = &self.chat_ui.chat_scroll;
        let dy = citation_reveal_delta(scroll.bounds(), citation);
        if dy != px(0.) {
            let current = scroll.offset();
            let y = (current.y + dy)
                .as_f32()
                .clamp(-scroll.max_offset().y.as_f32(), 0.);
            scroll.set_offset(gpui_kit::point(current.x, px(y)));
            cx.notify();
        }
    }

    fn close_reader(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        gpui_kit::base::TextSelection::clear(window, cx);
        self.chat_ui.reader_visible = false;
        self.chat_ui.review_note = None;
        let target = self
            .chat_ui
            .citation_focus
            .take()
            .unwrap_or_else(|| self.chat_ui.query_input.read(cx).focus_handle(cx));
        if self.chat_ui.result_focus.first() == Some(&target) {
            self.reveal_first_citation(cx);
        }
        target.focus(window, cx);
        cx.notify();
    }

    fn current_limit(&self) -> usize {
        self.chat_ui
            .result_limit
            .or(self.presenter.configured_limit)
            .unwrap_or(lawkb_app::tuning::DEFAULT_RESULT_LIMIT)
    }

    fn limit_controls(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let reveal = self.settings_reveal_scope(cx, self.settings_open);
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
                    }))
                    .reveal_in(&reveal),
            )
            .child(
                Button::new("more-results")
                    .label("增加一条")
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.chat_ui.result_limit = Some((view.current_limit() + 1).min(100));
                        cx.notify();
                    }))
                    .reveal_in(&reveal),
            )
            .child(
                Button::new("default-results")
                    .label("跟随调优配置")
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.chat_ui.result_limit = None;
                        cx.notify();
                    }))
                    .reveal_in(&reveal),
            )
    }

    fn same_query_pending(&self, cx: &Context<Self>) -> bool {
        self.requests.pending_search(self.chats.active())
            && self
                .chats
                .active_questions()
                .last()
                .is_some_and(|q| q.as_str() == self.chat_ui.query_input.read(cx).value().trim())
    }

    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.chat_ui.query_input.read(cx);
        if input.is_composing()
            || self.same_query_pending(cx)
            || !can_submit_query(input.text().slice(..).chars(), self.global_busy)
        {
            return;
        }
        let query = input.value().trim().to_owned();
        if self.workspace_path.is_none() || !self.workspace_has_index {
            self.local_error(
                "请先在资料设置中打开工作区、导入文件并建立索引，草稿会保留。",
                cx,
            );
            self.switch_page(true, window, cx);
            return;
        }
        gpui_kit::base::TextSelection::clear(window, cx);
        let filters = self.current_filters(cx);
        if self.chat_ui.answer_cancel.is_some() {
            self.stop_answer(cx);
        }
        self.invalidate_preview();
        self.presenter.answer_draft.clear();
        self.presenter.answer_outcome = None;
        self.chat_ui.answer_focus.clear();
        self.chat_ui.reader_group = None;
        self.chat_ui.citation_focus = None;
        self.chat_ui.reader_visible = false;
        self.chat_ui.retrieval_details = false;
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
        self.chat_ui.search_reveal_focus.replace(window.focused(cx));
        self.chat_ui
            .search_turn_reveal
            .set(Some(SearchTurnReveal::Waiting(request_id, turn)));
        self.presenter.begin_search(request_id);
        if let Err(message) = self.service.send(Command::Search {
            limit: self.chat_ui.result_limit,
            request_id,
            scope,
        }) {
            self.requests.stop(request_id);
            self.chat_ui.search_turn_reveal.set(None);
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

    fn reject_preview(
        &mut self,
        message: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = message.into();
        self.chat_ui.preview_problem = Some(message.clone());
        // A preflight refusal does not invalidate the completed local search.
        // Repeated presses re-arm the existing non-layout-changing live toast.
        self.chat_feedback_seen = self.presenter.status.clone();
        self.show_chat_feedback(format!("未发送。{message}"), window, cx);
        cx.notify();
    }

    fn prepare_answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.global_busy || self.requests.pending_preview(self.chats.active()) {
            return;
        }
        self.chat_ui.search_turn_reveal.set(None);
        self.chat_ui.pending_preview_reveal.set(None);
        self.chat_ui.preview_problem = None;
        self.ask_consent = false;
        self.presenter.answer_preview = None;
        let Some((scope, expected_snapshot)) = self.verified_scope(cx) else {
            self.reject_preview(
                "请先按当前问题、上下文和筛选条件完成一次充分的本地检索，再预览外发证据。",
                window,
                cx,
            );
            return;
        };
        let (endpoint, model, env) = self.model_profile_values(cx);
        if endpoint.is_empty() || model.is_empty() {
            self.reject_preview("请先在设置中配置模型服务地址和模型 ID。", window, cx);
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
            let problem = self
                .presenter
                .error
                .take()
                .map(|error| crate::presenter::localized_error(&error))
                .unwrap_or_else(|| "本地预览服务不可用，请重试。".to_owned());
            self.reject_preview(problem, window, cx);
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

    fn open_citation(
        &mut self,
        origin: ReaderOrigin,
        key: ReaderKey,
        focus: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.global_busy || self.chat_ui.note_input.read(cx).is_composing() {
            return;
        }
        let Some(group) = ReaderGroup::capture(&self.presenter.conversation, origin)
            .filter(|group| group.entries.contains(&key))
        else {
            return;
        };
        self.chat_ui.reader_group = Some(group);
        self.chat_ui.citation_focus = focus;
        self.chat_ui.reader_visible = true;
        self.show_block(key.0, key.1, cx);
        self.chat_ui.reader_focus.focus(window, cx);
    }

    fn reader_paging(&self) -> Option<ReaderPaging> {
        if self.chat_ui.review_note.is_some() {
            return None;
        }
        let selected = self.presenter.selected_block.as_ref()?;
        let group = self.chat_ui.reader_group.as_ref()?;
        if !group.origin.is_current(&self.presenter.conversation) {
            return None;
        }
        group.paging((selected.block_id, selected.version_id))
    }

    fn page_reader(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.global_busy
            || !self.chat_ui.reader_visible
            || self.chat_ui.note_input.read(cx).is_composing()
        {
            return;
        }
        // Recheck the current identity and group at activation, not just the
        // previously rendered button's captured neighbor.
        let Some((_, _, previous, next)) = self.reader_paging() else {
            return;
        };
        if let Some((block, version)) = if forward { next } else { previous } {
            self.chat_ui.reader_focus.focus(window, cx);
            self.show_block(block, version, cx);
        }
    }

    fn show_block(
        &mut self,
        block_id: lawkb_app::BlockRevisionId,
        expected_version: lawkb_app::LegalVersionId,
        cx: &mut Context<Self>,
    ) {
        self.chat_ui.review_note = None;
        self.send(
            "正在读取原文…",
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
        // A newly confirmed draft replaces the old generation rows. Keep any
        // displayed original readable, but not its stale generation pager or
        // a return target which no longer exists. Ordinary search is unchanged.
        if self
            .chat_ui
            .reader_group
            .as_ref()
            .is_some_and(|g| matches!(g.origin, ReaderOrigin::Answer(_)))
        {
            self.chat_ui.reader_group = None;
            if self
                .chat_ui
                .citation_focus
                .as_ref()
                .is_some_and(|focus| self.chat_ui.answer_focus.contains(focus))
            {
                self.chat_ui.citation_focus = None;
            }
        }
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

    fn quick_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = self.presenter.search.as_ref() else {
            return;
        };
        if search.evidence_status != lawkb_app::EvidenceStatus::Sufficient
            || self.requests.pending_search(self.chats.active())
            || self.global_busy
        {
            return;
        }
        // Pin both revision identifiers that were actually shown. Never substitute
        // a similarly titled result if another conversation or workspace is opened.
        let selected = self.presenter.selected_block.as_ref();
        let Some(hit) = search
            .hits
            .iter()
            .find(|h| {
                selected.is_some_and(|b| b.block_id == h.block_id && b.version_id == h.version_id)
            })
            .or(search.hits.first())
        else {
            return;
        };
        let block = hit.block_id;
        let version = hit.version_id;
        let workspace = self.workspace_path.clone();
        let session = self.chats.active();
        let source = format!("{} · {}", hit.document_title, hit.title);
        let anchor = format!("版本 {version}");
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(6)
                .placeholder("输入条文笔记")
        });
        // GPUI restores the pre-dialog focus on close. Make that the
        // actual current-session result action, including native Invoke.
        self.chat_ui.quick_note_focus.focus(window, cx);
        let editor_focus = input.read(cx).focus_handle(cx);
        let source_focus = cx.focus_handle();
        let cancel_focus = cx.focus_handle();
        let save_focus = cx.focus_handle();
        let source_scroll = ScrollHandle::new();
        let parent = cx.entity();
        let scale = f32::from(self.settings_ui.ui.zoom_percent) / 100.;
        window.open_dialog(cx, move |dialog, window, cx| {
            let app = parent.clone();
            let draft = input.clone();
            let expected_workspace = workspace.clone();
            let viewport = window.viewport_size();
            let geometry =
                quick_note_geometry(f32::from(viewport.width), f32::from(viewport.height), scale);
            let scroll = source_scroll.clone();
            let keyboard_source = source_focus.clone();
            let keyboard_cancel = cancel_focus.clone();
            let forward_editor = input.clone();
            let backward_editor = input.clone();
            let source_line = px(20.8 * scale);
            // Pointer/Space activation and explicit focused-Enter share exactly
            // the same existing revision, workspace and session checks.
            let save_note = Rc::new(move |window: &mut Window, cx: &mut gpui_kit::App| {
                let body = draft.read(cx).value().trim().to_owned();
                if body.is_empty() || draft.read(cx).is_composing() {
                    draft.read(cx).focus_handle(cx).focus(window, cx);
                    return false;
                }
                app.update(cx, |view, cx| {
                    let matches = view.workspace_path == expected_workspace
                        && view.chats.active() == session
                        && !view.global_busy
                        && !view.requests.pending_search(session)
                        && view.presenter.search.as_ref().is_some_and(|out| {
                            out.evidence_status == lawkb_app::EvidenceStatus::Sufficient
                                && out
                                    .hits
                                    .iter()
                                    .any(|h| h.block_id == block && h.version_id == version)
                        });
                    if matches {
                        view.send(
                            "正在保存笔记…",
                            Command::CreateNote {
                                block_id: block,
                                body,
                            },
                            cx,
                        );
                    }
                    matches
                })
            });
            let click_save = save_note.clone();
            let enter_cancel = cancel_focus.clone();
            let enter_save = save_focus.clone();
            dialog
                .centered()
                .width(px(geometry.width))
                .p(px(geometry.padding))
                .rounded(px(16. * scale))
                // Keep the plain title: this is also the native dialog's
                // accessible name. A composed title loses that association.
                .title("条文笔记")
                .overlay_closable(false)
                .child(
                    div()
                        .id("quick-note-body")
                        .flex()
                        .flex_col()
                        .gap(px(8. * scale))
                        // GPUI's multiline input binds Tab to IndentInline
                        // before raw key callbacks. Catch only that editor's
                        // action; an active IME retains its candidate input.
                        .capture_action(move |_: &IndentInline, window, cx| {
                            let editor = forward_editor.read(cx);
                            if note_editor_can_navigate(editor, window, cx) {
                                keyboard_cancel.focus(window, cx);
                                cx.stop_propagation();
                            } else {
                                cx.propagate();
                            }
                        })
                        .capture_action(move |_: &OutdentInline, window, cx| {
                            let editor = backward_editor.read(cx);
                            if note_editor_can_navigate(editor, window, cx) {
                                keyboard_source.focus(window, cx);
                                cx.stop_propagation();
                            } else {
                                cx.propagate();
                            }
                        })
                        .child(
                            div()
                                .id("quick-note-source-scroll")
                                .test_support()
                                .accessibility_id("quick-note-source-scroll")
                                .role(gpui_kit::Role::Group)
                                .aria_label("条文笔记来源，可上下滚动")
                                .track_focus(&source_focus)
                                .tab_stop(true)
                                .border_1()
                                .border_color(if source_focus.is_focused(window) {
                                    cx.theme().ring
                                } else {
                                    cx.theme().background
                                })
                                .w_full()
                                .max_h(px(geometry.source_height))
                                .track_scroll(&source_scroll)
                                .overflow_y_scroll()
                                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                                    let key = &event.keystroke;
                                    if key.modifiers.control
                                        || key.modifiers.platform
                                        || key.modifiers.alt
                                    {
                                        return;
                                    }
                                    let offset = scroll.offset();
                                    let max = scroll.max_offset().y;
                                    let y = match key.key.as_str() {
                                        "up" => offset.y + source_line,
                                        "down" => offset.y - source_line,
                                        "pageup" => offset.y + scroll.bounds().size.height,
                                        "pagedown" => offset.y - scroll.bounds().size.height,
                                        "home" => px(0.),
                                        "end" => -max,
                                        _ => return,
                                    };
                                    scroll.set_offset(gpui_kit::point(
                                        offset.x,
                                        y.clamp(-max, px(0.)),
                                    ));
                                    window.refresh();
                                    cx.stop_propagation();
                                })
                                .child(
                                    Label::new(source.clone())
                                        .id("quick-note-source")
                                        .text_size(px(14. * scale))
                                        .line_height(source_line)
                                        .whitespace_normal(),
                                )
                                .vertical_scrollbar(&source_scroll),
                        )
                        .child(
                            Label::new(anchor.clone())
                                .id("quick-note-anchor")
                                .text_size(px(14. * scale))
                                .line_height(source_line)
                                .whitespace_normal(),
                        )
                        .child(
                            Label::new("保存到此工作区的对应原文，不会发送给模型。")
                                .id("quick-note-privacy")
                                .text_size(px(14. * scale))
                                .line_height(source_line)
                                .whitespace_normal(),
                        )
                        .child(
                            Textarea::new(&input)
                                .h(px(geometry.editor_height))
                                .accessibility_id("quick-note-input")
                                .aria_label("条文笔记正文"),
                        ),
                )
                .footer(
                    DialogFooter::new()
                        .flex_wrap()
                        .gap(px(8. * scale))
                        .child(
                            Button::new("quick-note-cancel")
                                .track_focus(&cancel_focus)
                                .h(px(36. * scale))
                                .px(px(14. * scale))
                                .label("取消")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("quick-note-save")
                                .primary()
                                .track_focus(&save_focus)
                                .h(px(36. * scale))
                                .px(px(14. * scale))
                                .label("保存本次笔记")
                                .on_click(move |_, window, cx| {
                                    if click_save(window, cx) {
                                        window.close_dialog(cx);
                                    }
                                }),
                        ),
                )
                // Enter in the multiline body or on the source is not
                // permission. Only an explicitly focused action may confirm.
                .on_ok(move |_, window, cx| {
                    if enter_cancel.is_focused(window) {
                        true
                    } else if enter_save.is_focused(window) {
                        save_note(window, cx)
                    } else {
                        false
                    }
                })
        });
        window.on_next_frame(move |window, cx| editor_focus.focus(window, cx));
    }

    fn inline_note_submission(&self, cx: &Context<Self>) -> Option<(NoteAnchor, String)> {
        let block = self.presenter.selected_block.as_ref()?;
        let anchor = (block.block_id, block.version_id);
        let input = self.chat_ui.note_input.read(cx);
        if self.global_busy
            || !self.chat_ui.reader_visible
            || !self.chat_ui.notes_open
            || self.chat_ui.review_note.is_some()
            || self.chat_ui.note_drafts.anchor != Some(anchor)
            || input.is_composing()
        {
            return None;
        }
        let body = input.value().to_string();
        // Preserve the supplied multiline text. The engine's existing
        // outer-whitespace normalization remains its persistence contract.
        (!body.trim().is_empty()).then_some((anchor, body))
    }

    fn create_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(((block_id, _), body)) = self.inline_note_submission(cx) else {
            if self.chat_ui.reader_visible
                && self.chat_ui.notes_open
                && !self.chat_ui.note_input.read(cx).is_composing()
            {
                self.chat_ui
                    .note_input
                    .read(cx)
                    .focus_handle(cx)
                    .focus(window, cx);
            }
            return;
        };
        self.send("正在保存笔记…", Command::CreateNote { block_id, body }, cx);
    }

    fn append_note(
        &mut self,
        note_id: lawkb_app::NoteId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(((block_id, version_id), body)) = self.inline_note_submission(cx) else {
            if self.chat_ui.reader_visible
                && self.chat_ui.notes_open
                && !self.chat_ui.note_input.read(cx).is_composing()
            {
                self.chat_ui
                    .note_input
                    .read(cx)
                    .focus_handle(cx)
                    .focus(window, cx);
            }
            return;
        };
        let Some(block) = self.presenter.selected_block.as_ref() else {
            return;
        };
        // The selected note list is bound to this source. Recheck the exact
        // note target at activation, including version-level and resolved quote
        // notes supported by the application, never infer from a shared title.
        if !self.presenter.selected_notes.iter().any(|note| {
            note.id == note_id
                && (note.resolved_block_id == Some(block_id)
                    || match &note.target {
                        lawkb_app::NoteTarget::LegalUnit {
                            version_id: note_version,
                            legal_unit_id,
                        } => {
                            *note_version == version_id
                                && Some(*legal_unit_id) == block.legal_unit_id
                        }
                        lawkb_app::NoteTarget::Version {
                            version_id: note_version,
                        } => *note_version == version_id,
                        _ => false,
                    })
        }) {
            return;
        }
        self.send(
            "正在追加笔记修订…",
            Command::AppendNote { note_id, body },
            cx,
        );
    }
}

fn note_editor_can_navigate(editor: &TextareaState, window: &Window, cx: &gpui_kit::App) -> bool {
    !editor.is_composing() && editor.focus_handle(cx).is_focused(window)
}

#[derive(Debug)]
struct QuickNoteGeometry {
    width: f32,
    padding: f32,
    editor_height: f32,
    source_height: f32,
}

fn quick_note_geometry(viewport_width: f32, viewport_height: f32, scale: f32) -> QuickNoteGeometry {
    let width = 480. * scale;
    // A centered native dialog clips its body before the footer. Budget that
    // body from the real viewport (including the dialog's edge margins) so a
    // long source cannot hide the focused editor or the explicit save action.
    let padding = (24. * scale)
        .min(viewport_width / 16.)
        .min(viewport_height / 24.)
        .max(12.);
    let inner = (width.min((viewport_width - 32.).max(0.)) - 2. * padding - 2.).max(1.);
    let footer = if inner < 176. * scale {
        80. * scale
    } else {
        36. * scale
    };
    let body = viewport_height - 32. - 3. * padding - 28. * scale - footer - 8.;
    // Identity has 36 ASCII characters and a short prefix, while the privacy
    // sentence contains CJK glyphs. Reserve wrapped space for both instead of
    // clipping the exact version or the no-send reminder in a long title.
    let line = 20.8 * scale;
    let version_lines = (26. * 14. * scale / inner).ceil().max(1.);
    let privacy_lines = (23. * 14. * scale / inner).ceil().max(1.);
    let remaining =
        (body - (version_lines + privacy_lines) * line - 24. * scale - 8.).max(2. * line + 2.);
    let source_min = line + 2.;
    let editor_height = (140. * scale)
        .min(remaining * 0.7)
        .min(remaining - source_min)
        .max(line);
    QuickNoteGeometry {
        width,
        padding,
        editor_height,
        source_height: (remaining - editor_height).max(source_min),
    }
}

// Round cumulative boundaries so fractional spacing doesn't drift over a list.
// These are minimums: descriptions and validation messages can still wrap.
fn settings_row_heights(layout: crate::visual::Layout) -> impl FnMut() -> gpui_kit::Pixels {
    let padding = if layout.settings_compact { 16. } else { 19.84 };
    let height = layout.px(24. + 4. + 20.8 + 2. * padding) + 1.;
    let mut edge: f32 = 0.;
    move || {
        let top = edge.ceil();
        edge += height;
        px(edge.ceil() - top)
    }
}

impl DesktopView {
    fn appearance_panel(
        &self,
        layout: crate::visual::Layout,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let reveal = self.settings_reveal_scope(cx, true);
        let pref = &self.settings_ui.ui;
        let scale = f32::from(pref.zoom_percent) / 100.;
        let control_height = if layout.settings_compact { 33. } else { 36. };
        let appearance_width = if scale < 1.5 { 112. } else { 92. };
        let zoom_width = if scale < 1.5 { 90. } else { 71. };
        let mut row_height = settings_row_heights(layout);
        let mut row = |title: &str, desc: &str, control: gpui_kit::AnyElement| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .min_h(row_height())
                .py(px(layout.px(if layout.settings_compact {
                    15.
                } else {
                    18.
                })))
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            Label::new(title.to_owned())
                                .text_size(px(layout.px(15.)))
                                .line_height(px(layout.px(24.)))
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(
                            Label::new(desc.to_owned())
                                .text_size(px(layout.px(13.)))
                                .line_height(px(layout.px(20.8)))
                                .text_color(cx.theme().muted_foreground),
                        ),
                )
                .child(control.reveal_in(&reveal))
        };
        div()
            .flex()
            .flex_col()
            .mt(px(layout.px(if layout.settings_compact {
                11.5
            } else {
                12.
            })))
            .child(row(
                "外观",
                "高对比度同时加强文字、边界与焦点。",
                div()
                    .w(px(appearance_width * scale))
                    .h(px(control_height * scale))
                    .flex_shrink_0()
                    .child(
                        Select::new(&self.settings_ui.appearance_select)
                            .id("appearance-select")
                            .accessibility_label("外观")
                            .w(px(appearance_width * scale))
                            .h(px(control_height * scale)),
                    )
                    .into_any_element(),
            ))
            .child(row(
                "界面缩放",
                "放大文字和控件，窄窗口自动切换为单栏。",
                div()
                    .w(px(zoom_width * scale))
                    .h(px(control_height * scale))
                    .flex_shrink_0()
                    .child(
                        Select::new(&self.settings_ui.zoom_select)
                            .id("zoom-select")
                            .accessibility_label("界面缩放")
                            .w(px(zoom_width * scale))
                            .h(px(control_height * scale)),
                    )
                    .into_any_element(),
            ))
            .child(row(
                "播报回答摘要",
                "关键错误和任务完成始终可读；可关闭额外摘要。",
                Checkbox::new("read-summary")
                    .with_size(Size::Large)
                    .accessibility_label("播报回答摘要")
                    .checked(pref.announce_summary)
                    .on_click(cx.listener(|view, checked, _, cx| {
                        view.settings_ui.ui.announce_summary = *checked;
                        cx.notify();
                    }))
                    .into_any_element(),
            ))
            .child(row(
                "减少动态效果",
                "关闭动画，同时尊重系统减少动态效果设置。",
                Checkbox::new("reduce-motion")
                    .with_size(Size::Large)
                    .accessibility_label("减少动态效果")
                    .checked(pref.reduce_motion)
                    .on_click(cx.listener(|view, checked, window, cx| {
                        view.settings_ui.ui.reduce_motion = *checked;
                        Self::apply_appearance(&view.settings_ui.ui, window, cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            ))
            .child(
                div()
                    .mt(px(layout.px(21.)))
                    .rounded_lg()
                    .bg(cx.theme().accent)
                    .text_color(cx.theme().accent_foreground)
                    .p_4()
                    .flex()
                    .gap(px(layout.px(11.2)))
                    .items_center()
                    .child(crate::visual::icon("access"))
                    .child(
                        Label::new("键盘操作  F6 切换区域，Tab 移动焦点，Esc 逐层退出，返回对话。")
                            .text_sm(),
                    ),
            )
    }

    fn settings_navigation(
        &self,
        layout: crate::visual::Layout,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let reveal = self.settings_reveal_scope(cx, layout.settings_scroll_page);
        let search = Input::new(&self.settings_ui.search)
            .id("settings-search")
            .accessibility_id("settings-search")
            .aria_label("搜索设置")
            .prefix(crate::visual::icon("search").size(px(layout.px(19.2))))
            .pl(px(layout.px(11.2)))
            .gap(px(layout.px(8.8)))
            .when(!layout.settings_compact, |input| {
                input.suffix(
                    Label::new(if cfg!(target_os = "macos") {
                        "⌘ F"
                    } else {
                        "Ctrl F"
                    })
                    .text_size(px(layout.px(12.)))
                    .text_color(cx.theme().muted_foreground),
                )
            });
        let search = gpui_kit::Styled::h(search, px(layout.px(39.)));
        if layout.settings_compact {
            // The prototype's normal compact toolbar gives remaining width to
            // search; only its <=42rem width or <=33rem height rules use equal
            // columns. A fixed 337.5px cap matched one 200% screenshot but
            // left a large unused strip at ordinary narrow widths.
            let equal_columns = layout.field_stacked || layout.settings_scroll_page;
            let scale = layout.px(1.);
            // Intrinsic prototype select geometry at 100% / 200% is 145.6 /
            // 269.2 logical screen pixels; preserve the corresponding control
            // proportions throughout the supported zoom range.
            let select_width = layout.px(145.6 - 11.1 * (scale - 1.));
            let select_height = layout.px(35.8 - 2.5 * (scale - 1.));
            return div()
                .flex()
                .items_center()
                .gap(px(layout.px(12.8)))
                .w_full()
                .flex_shrink_0()
                .bg(cx.theme().sidebar)
                .px(px(layout.px(if layout.field_stacked { 12.8 } else { 16. })))
                .py(px(layout.px(if layout.field_stacked { 8. } else { 9.5 })))
                .child(div().flex_1().min_w_0().child(search.reveal_in(&reveal)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .gap(px(layout.px(7.2)))
                        .when(equal_columns, gpui_kit::Styled::flex_1)
                        // The prototype hides the visible caption in its
                        // two-column narrow layout, but never drops the
                        // combobox's accessible name.
                        .when(!layout.field_stacked, |el| {
                            el.child(Label::new("设置页签").text_size(px(layout.px(13.6))))
                        })
                        .child(
                            div()
                                .h(px(select_height))
                                .when(layout.field_stacked, |el| el.flex_1().min_w_0())
                                .when(!layout.field_stacked, |el| el.w(px(select_width)))
                                .child(
                                    Select::new(&self.settings_ui.category_select)
                                        .id("settings-category-select")
                                        .accessibility_label("设置页签")
                                        .w_full()
                                        .h(px(select_height))
                                        // Eleven categories should fit when the viewport
                                        // permits; GPUI still caps the popup to the
                                        // available space and keeps shorter lists scrollable.
                                        .menu_max_h(px(layout.px(400.)))
                                        .reveal_in(&reveal),
                                ),
                        ),
                );
        }
        let query = self.settings_ui.search.read(cx).value();
        let fields = self
            .settings_ui
            .tuning
            .as_ref()
            .map_or_else(Vec::new, |form| form.file.preset().fields());
        let groups = [
            ("常规", &CATEGORIES[..2]),
            ("检索与证据", &CATEGORIES[2..8]),
            ("系统", &CATEGORIES[8..]),
        ];
        let selected = self.settings_ui.category;
        let groups = groups
            .into_iter()
            .filter_map(|(label, categories)| {
                let items = categories
                    .iter()
                    .copied()
                    .filter(|cat| cat.matches(query.as_ref(), &fields))
                    .map(|category| {
                        SidebarMenuItem::new(category.label())
                            .min_h(px(layout.px(40.)))
                            .px(px(layout.px(12.)))
                            .gap_x(px(layout.px(11.2)))
                            .text_size(px(layout.px(14.)))
                            // Reserve the indicator inside the original row.
                            // The composite icon adds nine px; leading padding
                            // decreases by nine so the text/icon stay aligned.
                            .when(selected == category, |item| {
                                item.pl(px(layout.px(3.))).label_style(
                                    gpui_kit::StyleRefinement::default()
                                        .font_weight(FontWeight(650.)),
                                )
                            })
                            .icon(crate::visual::settings_category_icon(
                                match category {
                                    Category::Appearance => "access",
                                    Category::Workspace => "database",
                                    Category::Search => "tune",
                                    Category::Evidence => "shield",
                                    Category::Chinese | Category::Latin => "file",
                                    Category::Titles => "book",
                                    Category::Lexicons => "layers",
                                    Category::Models => "chat",
                                    Category::Index => "undo",
                                    Category::Tuning => "gear",
                                },
                                layout,
                                selected == category,
                            ))
                            .id(format!("setting-{}", category.label()))
                            .active(selected == category)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.choose_category(category, window, cx)
                            }))
                    })
                    .collect::<Vec<_>>();
                if items.is_empty() {
                    None
                } else {
                    Some(
                        SidebarGroup::new(label).child(
                            SidebarMenu::new()
                                .gap(px(layout.px(2.2)))
                                .mb(px(layout.px(16.4)))
                                .children(items),
                        ),
                    )
                }
            })
            .collect::<Vec<_>>();
        let empty = groups.is_empty();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .w(px(layout.rail_width))
            .flex_shrink_0()
            .h_full()
            .min_h_0()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .child(
                div()
                    .px(px(layout.px(16.)))
                    .pt(px(layout.px(22.)))
                    .pb(px(layout.px(10.)))
                    .child(search),
            )
            .when(empty, |el| el.child(Label::new("没有匹配的设置分类")))
            .when(!empty, |el| {
                el.child(
                    div().flex_1().min_h_0().px(px(layout.px(4.))).child(
                        Sidebar::new("settings-categories")
                            .border_r_0()
                            .w_full()
                            .children(groups),
                    ),
                )
            })
    }

    fn tuning_panel(
        &self,
        category: Category,
        layout: crate::visual::Layout,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let reveal = self.settings_reveal_scope(cx, true);
        let Some(form) = &self.settings_ui.tuning else {
            return div().child(Label::new("调优文件不可用，未覆盖原件。请检查配置目录。"));
        };
        let query = self.settings_ui.search.read(cx).value();
        let locked = form.file.preset().evidence_locked();
        let mut content = div().flex().flex_col().gap_0().when(
            category != Category::Evidence && !layout.settings_compact,
            |el| el.pt(px(layout.px(11.))),
        );
        if category == Category::Evidence {
            let model = form
                .rows
                .iter()
                .find_map(|row| {
                    row.field
                        .path
                        .split_once("/model_thresholds/")
                        .map(|(_, key)| key.replace("~1", "/").replace("~0", "~"))
                })
                .unwrap_or_default();
            content = content.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(layout.px(16.)))
                    .mt(px(layout.px(15.)))
                    .mb(px(layout.px(6.)))
                    .child(Label::new("语义匹配").font_weight(FontWeight::SEMIBOLD))
                    .child(
                        Label::new(model)
                            .text_size(px(layout.px(13.)))
                            .text_color(cx.theme().muted_foreground),
                    ),
            );
        }
        let mut row_height = settings_row_heights(layout);
        let mut found = false;
        // The design places direction cues after all claim groups. Keep
        // original indices for the editor callbacks and driver selectors.
        let rows = form
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| Category::of_field(&row.field.path) == Some(category));
        let cues = "/evidence/lexicons/polarity_cues";
        let ordered = rows
            .clone()
            .filter(|(_, row)| row.field.path != cues)
            .chain(rows.filter(|(_, row)| row.field.path == cues));
        for (index, row) in ordered {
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
            let mut card = div()
                .flex()
                .flex_col()
                .gap(px(layout.px(10.)))
                .py(px(layout.px(20.)))
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    Label::new(row.field.accessible_label.clone())
                        .id(format!("list-title-{index}"))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(layout.px(15.))),
                )
                .when(disabled, |el| {
                    el.child(
                        Label::new("显式证据策略锁定，不能覆盖。").id(format!("locked-{index}")),
                    )
                });
            if self.settings_ui.error_path.as_ref() == Some(&row.field.path) {
                card = card.child(Label::new("此处需要修正").text_color(cx.theme().danger));
            }
            match &row.editor {
                Editor::Scalar { input, slider } => {
                    let (title, help) = match row.field.path.as_str() {
                        p if p.contains("/model_thresholds/") => (
                            "语义相似度阈值".to_owned(),
                            "判断语义证据是否达到基础分数".to_owned(),
                        ),
                        "/evidence/dense/semantic_only_margin" => (
                            "纯语义命中余量".to_owned(),
                            "缺少文本匹配时，在基础分数上增加".to_owned(),
                        ),
                        "/evidence/dense/polarity_override_margin" => (
                            "方向冲突判定余量".to_owned(),
                            "存在方向冲突时，要求更高的语义分数".to_owned(),
                        ),
                        "/evidence/dense/textual_floor_margin" => (
                            "文本匹配下限余量".to_owned(),
                            "有文本支持时，允许从基础分数下调".to_owned(),
                        ),
                        _ => {
                            let name = row
                                .field
                                .accessible_label
                                .split_once(" · ")
                                .map_or(row.field.accessible_label.as_str(), |(_, name)| name)
                                .to_owned();
                            let range = match row.field.kind {
                                lawkb_app::tuning::Kind::Integer { min, max } => {
                                    format!("范围 {min}–{max}；整数步长 1")
                                }
                                lawkb_app::tuning::Kind::Decimal { min, max } => {
                                    format!("范围 {min}–{max}；滑块步长 0.001")
                                }
                                lawkb_app::tuning::Kind::Text { max_chars } => {
                                    format!("最多 {max_chars} 字符")
                                }
                                _ => String::new(),
                            };
                            (name, range)
                        }
                    };
                    let changed = row.value(cx) != preset;
                    let mut copy = div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Label::new(title)
                                        .id(format!("tuning-title-{index}"))
                                        .text_size(px(layout.px(15.)))
                                        .line_height(px(layout.px(24.)))
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .when(changed, |el| {
                                    el.child(
                                        Label::new("自定义")
                                            .text_size(px(layout.px(12.5)))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(cx.theme().accent_foreground),
                                    )
                                }),
                        )
                        .child(
                            Label::new(format!("{help} · 预设 {preset}"))
                                .id(format!("tuning-help-{index}"))
                                .text_size(px(layout.px(13.)))
                                .line_height(px(layout.px(20.8)))
                                .text_color(cx.theme().muted_foreground),
                        )
                        .when(disabled, |el| {
                            el.child(Label::new("显式策略锁定，不可覆盖").text_sm())
                        });
                    if self.settings_ui.error_path.as_ref() == Some(&row.field.path) {
                        copy = copy.child(Label::new("此处需要修正").text_color(cx.theme().danger));
                    }
                    let stacked = layout.field_stacked || slider.is_none();
                    let mut controls = div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .flex_shrink_0()
                        .when(slider.is_none(), |el| el.w_full());
                    if let Some(slider) = slider {
                        controls = controls.child(
                            div().w(px(layout.px(166.))).child(
                                Slider::new(slider)
                                    .accessibility_label(row.field.accessible_label.clone())
                                    .disabled(disabled)
                                    .reveal_in(&reveal),
                            ),
                        );
                    }
                    let numeric = slider.is_some();
                    let id = format!(
                        "tuning-{}",
                        row.field.path.trim_start_matches('/').replace('/', "-")
                    );
                    controls = controls.child(
                        div()
                            .w_full()
                            .when(numeric, |el| el.w(px(layout.px(86.))))
                            .child(
                                gpui_kit::Styled::h(Input::new(input), px(layout.px(39.)))
                                    .id(id.clone())
                                    .accessibility_id(id)
                                    .aria_label(row.field.accessible_label.clone())
                                    .with_size(Size::Medium)
                                    .text_size(px(layout.px(15.)))
                                    .disabled(disabled)
                                    .reveal_in(&reveal),
                            ),
                    );
                    card = div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .when(stacked, |el| el.flex_col().items_start())
                        .when(!stacked, |row| row.min_h(row_height()))
                        .py(px(layout.px(if layout.settings_compact {
                            16.
                        } else {
                            18.
                        })))
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(copy)
                        .child(controls);
                }
                Editor::List { raw, add, aliases } => {
                    let maybe_array =
                        lawkb_app::tuning::parse_unique_value(raw.read(cx).value().as_ref())
                            .ok()
                            .and_then(|v| v.as_array().cloned());
                    let path = row.field.path.clone();
                    let failed = self.settings_ui.error_path.as_ref() == Some(&path);
                    let forced = failed || maybe_array.is_none();
                    let expanded = self.expanded_lists.contains(&path) || forced;
                    let count = maybe_array.as_ref().map_or(0, Vec::len);
                    let defaults = row.field.preset.as_array().map_or(0, Vec::len);
                    let add_id = format!("term-add-{index}");
                    let lexicon = category == Category::Lexicons;
                    // The lexicon design uses an 8 px vertical rhythm, not
                    // the scalar-field card's gap. Keep zoom and wrapping dynamic.
                    card = card
                        .when(lexicon, |el| el.gap(px(layout.px(8.))))
                        .child(
                        Label::new(format!("{path} · 当前 {count} 项 · 预设 {defaults} 项。修改仅在保存并通过完整校验后生效。"))
                            .id(format!("list-summary-{index}"))
                            .text_color(cx.theme().muted_foreground)
                            .text_size(px(layout.px(13.))),
                    );
                    if let Some(array) = maybe_array {
                        let mut entry = div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(lexicon, |el| {
                                el.gap(px(layout.px(10.))).mt(px(layout.px(4.)))
                            })
                            .w_full()
                            .when(layout.field_stacked, |el| el.flex_col().items_start())
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .when(layout.field_stacked, |el| el.flex_none().w_full())
                                    .child(
                                        gpui_kit::Styled::h(Input::new(add), px(layout.px(42.)))
                                            .id(add_id.clone())
                                            .accessibility_id(add_id)
                                            .aria_label(format!(
                                                "新增 {}",
                                                row.field.accessible_label
                                            ))
                                            .disabled(disabled)
                                            .reveal_in(&reveal),
                                    ),
                            );
                        if let Some(aliases) = aliases {
                            entry = entry.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .when(layout.field_stacked, |el| el.flex_none().w_full())
                                    .child(
                                        Input::new(aliases)
                                            .id(format!("aliases-{index}"))
                                            .aria_label("法域别名")
                                            .disabled(disabled)
                                            .reveal_in(&reveal),
                                    ),
                            );
                        }
                        card = card.child(
                            entry.child(
                                Button::new(format!("add-term-{index}"))
                                    .label("添加")
                                    .when(lexicon, |el| {
                                        el.w(px(layout.px(56.))).h(px(layout.px(36.)))
                                    })
                                    .accessibility_label(format!(
                                        "添加到{}",
                                        row.field.accessible_label
                                    ))
                                    .disabled(disabled)
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        view.edit_list(index, None, 0, window, cx)
                                    }))
                                    .reveal_in(&reveal),
                            ),
                        );
                        let mut list = div()
                            .id(("terms", index))
                            .flex()
                            .flex_wrap()
                            .gap(px(layout.px(8.)))
                            .when(lexicon, |el| {
                                el.gap(px(layout.px(10.))).mt(px(layout.px(4.)))
                            })
                            .w_full();
                        let palette = crate::visual::palette(
                            cx.theme().mode.is_dark(),
                            self.settings_ui.ui.high_contrast,
                        );
                        for (n, item) in array.iter().enumerate() {
                            let label = item
                                .as_str()
                                .map_or_else(|| item.to_string(), str::to_owned);
                            // Reserve three independent controls and allow longer
                            // terms to grow before wrapping to the next line.
                            let chars = label.chars().count();
                            let mut chip = div()
                                .flex()
                                .items_center()
                                .max_w_full()
                                .when(!lexicon && chars <= 10, |el| {
                                    el.w(px(layout.px(122. + 13.5 * chars.max(2) as f32)))
                                })
                                .when(chars > 10, |el| el.w_full())
                                .pl(px(layout.px(10.)))
                                .pr(px(layout.px(4.)))
                                .py(px(layout.px(5.)))
                                .rounded(px(layout.px(6.)))
                                .bg(cx.theme().sidebar)
                                .when(lexicon, |el| {
                                    el.border(px(layout.px(1.)))
                                        .border_color(gpui_kit::rgb(palette.divider))
                                        .px(px(layout.px(10.)))
                                        .py(px(layout.px(3.8)))
                                        .gap(px(layout.px(8.)))
                                        .rounded(px(layout.px(5.6)))
                                })
                                .child(
                                    // Size short lexicon chips from actual text advances.
                                    // Full-width entries can still wrap without losing controls.
                                    div()
                                        .when(!lexicon || chars > 10, |el| el.flex_1())
                                        .min_w_0()
                                        .child(
                                            Label::new(label.clone())
                                                .id(format!("term-label-{index}-{n}"))
                                                .whitespace_normal()
                                                .text_size(px(layout.px(if lexicon {
                                                    13.44
                                                } else {
                                                    13.
                                                }))),
                                        ),
                                );
                            for (key, name, glyph, action, edge) in [
                                ("up", "上移", "↑", -1, n == 0),
                                ("down", "下移", "↓", 1, n + 1 == array.len()),
                                ("remove", "删除", "×", 2, false),
                            ] {
                                chip = chip.child(
                                    Button::new(format!("term-{index}-{n}-{key}"))
                                        .ghost()
                                        .label(glyph)
                                        .accessibility_label(format!("{name}词条 {label}"))
                                        .tooltip(name)
                                        .w(px(layout.px(26.)))
                                        .h(px(layout.px(28.)))
                                        .when(lexicon, |el| {
                                            el.w(px(layout.px(25.6))).h(px(layout.px(26.4)))
                                        })
                                        .px_0()
                                        .disabled(disabled || edge)
                                        .on_click(cx.listener(move |view, _, window, cx| {
                                            view.edit_list(index, Some(n), action, window, cx)
                                        }))
                                        .reveal_in(&reveal),
                                );
                            }
                            list = list.child(chip);
                        }
                        card = card.child(list);
                    } else {
                        card = card.child(
                            Label::new("高级 JSON 草稿无效，请先修正后再编辑词条。")
                                .text_color(cx.theme().danger),
                        );
                    }
                    if !forced {
                        // UIA uses ExpandCollapsePattern instead of InvokePattern
                        // once a button reports an expanded state.
                        let action = if expanded {
                            gpui_kit::AccessibleAction::Collapse
                        } else {
                            gpui_kit::AccessibleAction::Expand
                        };
                        let target = cx.entity().downgrade();
                        let field = path.clone();
                        let summary = if expanded {
                            "收起 JSON 编辑"
                        } else {
                            "查看或编辑 JSON"
                        };
                        card = card.child(
                            div()
                                .flex()
                                .when(lexicon, |el| el.mt(px(layout.px(2.))))
                                .child(
                                    AccessibleButton(
                                        Button::new(format!("toggle-json-{index}")).ghost(),
                                    )
                                    .on_a11y_action(action, move |_, _, cx| {
                                        let _ = target.update(cx, |view, cx| {
                                            let changed = if expanded {
                                                view.expanded_lists.remove(&field)
                                            } else {
                                                view.expanded_lists.insert(field.clone())
                                            };
                                            if changed {
                                                cx.notify();
                                            }
                                        });
                                    })
                                    .0
                                    .aria_expanded(expanded)
                                    // Keep the native target at least 24 px, even though
                                    // the prototype uses a 22 px summary line.
                                    .when(lexicon, |el| {
                                        let ink = cx.theme().accent_foreground;
                                        el.text()
                                            .h(px(layout.px(24.)))
                                            .accessibility_label(summary)
                                            .child(
                                                // Align the native marker/text baseline with
                                                // the folio summary without moving its hit area.
                                                div()
                                                    .relative()
                                                    .top(px(layout.px(1.)))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(layout.px(5.)))
                                                    .text_color(ink)
                                                    .child(
                                                        crate::visual::disclosure_marker(expanded)
                                                            .relative()
                                                            .top(px(layout.px(1.)))
                                                            .size(px(layout.px(9.)))
                                                            .text_color(ink),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(layout.px(13.76)))
                                                            .line_height(px(layout.px(22.016)))
                                                            .font_weight(FontWeight::NORMAL)
                                                            .child(summary),
                                                    ),
                                            )
                                    })
                                    .when(!lexicon, |el| el.label(summary))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        if !view.expanded_lists.remove(&path) {
                                            view.expanded_lists.insert(path.clone());
                                        }
                                        cx.notify();
                                    }))
                                    .reveal_in(&reveal),
                                ),
                        );
                    }
                    if expanded {
                        card = card.child(
                            Textarea::new(raw)
                                .accessibility_id(format!("json-{index}"))
                                .aria_label(format!("{} 高级 JSON", row.field.accessible_label))
                                .disabled(disabled)
                                .reveal_in(&reveal),
                        );
                    }
                }
            }
            content = content.child(card);
        }
        if !found {
            content = content.child(Label::new("没有匹配的调优字段"));
        } else if category == Category::Evidence {
            content = content.child(
                div()
                    .mt(px(layout.px(21.)))
                    .flex()
                    .items_center()
                    .gap(px(layout.px(11.2)))
                    .p_4()
                    .rounded_lg()
                    .bg(cx.theme().accent)
                    .text_color(cx.theme().accent_foreground)
                    .child(crate::visual::icon("info").size(px(layout.px(19.))))
                    .child(
                        Label::new(
                            "调整阈值可能改变拒答结果。保存后仅对新问题生效，已有回答保持原样。",
                        )
                        .text_sm()
                        .line_height(px(layout.px(22.4))),
                    ),
            );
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
                if value.is_empty()
                    || array.iter().any(|v| {
                        v.as_str() == Some(&value)
                            || v.get("code").and_then(|code| code.as_str()) == Some(&value)
                    })
                {
                    self.settings_ui.notice = Some("请填写未重复的词条或法域代码".into());
                    add.read(cx).focus_handle(cx).focus(window, cx);
                    cx.notify();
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
            if let Some(alias_input) = aliases {
                alias_input.update(cx, |input, cx| input.set_value("", window, cx));
            }
            add.read(cx).focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    fn configuration_panel(
        &self,
        layout: crate::visual::Layout,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let reveal = self.settings_reveal_scope(cx, true);
        let heading = |id: &'static str, text: &'static str| {
            Label::new(text)
                .id(id)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(layout.px(16.)))
        };
        let hint = |id: &'static str, text: String| {
            Label::new(text)
                .id(id)
                .text_color(cx.theme().muted_foreground)
                .text_size(px(layout.px(13.)))
        };
        let mut panel = div()
            .flex()
            .flex_col()
            .gap(px(layout.px(12.)))
            .pt(px(layout.px(if layout.field_stacked { 24. } else { 36. })))
            .when_some(self.settings_ui.tuning_load_error.as_ref(), |el, reason| {
                let contrast = self.settings_ui.ui.high_contrast;
                let colors = crate::visual::palette(cx.theme().mode.is_dark(), contrast);
                let ink = gpui_kit::rgb(colors.error);
                el.child(
                    div().id("config-unreadable-alert")
                        .flex().items_start().gap(px(layout.px(10.4)))
                        .bg(gpui_kit::rgb(colors.error_surface))
                        .text_color(ink)
                        .rounded(px(layout.px(10.4)))
                        .when(contrast, |panel| panel.border_2().border_color(ink))
                        .px(px(layout.px(18.))).py(px(layout.px(16.)))
                        .child(div().flex_shrink_0().mt(px(layout.px(3.)))
                            .child(crate::visual::icon("info").size(px(layout.px(17.))).text_color(ink)))
                        .child(div().flex().flex_col().flex_1().min_w_0().gap(px(layout.px(4.)))
                            .child(heading("config-unreadable-title","无法读取调优文件").text_color(ink))
                            .child(Label::new("已保留原件。请通过“定位配置目录”核对文件格式和字段范围，处理后重新打开应用。此页不会保存、还原或覆盖该文件。")
                                .id("config-unreadable-help").whitespace_normal()
                                .text_size(px(layout.px(14.4))).line_height(px(layout.px(24.48))).text_color(ink))
                            .child(hint("config-unreadable-reason",format!("读取详情：{reason}"))
                                .whitespace_normal().text_color(ink))))
            })
            .child(heading("config-file-heading", "调优配置文件"))
            .child(hint(
                "config-file-help",
                "程序预设与用户差异分开保存。导出只读取调优差异，不读取凭据、笔记或工作区资料。"
                    .into(),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .when(layout.field_stacked, |el| el.flex_col().items_start())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(layout.field_stacked, |el| el.flex_none().w_full())
                            .child(
                                gpui_kit::Styled::h(
                                    Input::new(&self.settings_ui.transfer_path),
                                    px(layout.px(42.)),
                                )
                                .id("tuning-transfer-path")
                                .accessibility_id("tuning-transfer-path")
                                .aria_label("调优差异 JSON 路径").reveal_in(&reveal),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                Button::new("preview-import-tuning")
                                        .disabled(self.settings_ui.tuning.is_none())
                                    .label("预览导入")
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.import_tuning(window, cx)
                                    })).reveal_in(&reveal),
                            )
                            .child(
                                Button::new("export-tuning")
                                        .disabled(self.settings_ui.tuning.is_none())
                                    .label("导出差异")
                                    .accessibility_label("导出差异（不覆盖）")
                                    .on_click(cx.listener(|view, _, _, cx| view.export_tuning(cx))).reveal_in(&reveal),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        Button::new("reveal-tuning-dir")
                            .ghost()
                            .label("定位配置目录")
                            .on_click(cx.listener(|view, _, _, cx| {
                                if let Some(dir) = &view.settings_ui.directory {
                                    if let Err(error) = fs::create_dir_all(dir) {
                                        view.settings_ui.notice = Some(error.to_string());
                                    } else {
                                        cx.reveal_path(dir);
                                    }
                                }
                                cx.notify();
                            })).reveal_in(&reveal),
                    )
                    .child(hint("config-export-help", "导出不会覆盖已有文件。".into())),
            );
        if let Some(form) = &self.settings_ui.tuning {
            panel = panel
                .child(
                    div()
                        .pt(px(layout.px(18.)))
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .child(if self.tuning_preview.is_some() {
                            heading("config-import-heading", "待导入差异")
                        } else {
                            heading("config-saved-heading", "已保存的用户差异")
                        }),
                )
                .child(hint(
                    "config-base",
                    format!(
                        "基准策略：{} · {}",
                        form.file.preset().defaults().evidence.id,
                        if form.file.preset().evidence_locked() {
                            "显式策略（锁定）"
                        } else {
                            "普通桌面预设"
                        }
                    ),
                ));
            let mut saved_rows = 0u32;
            let mut pending = Vec::new();
            for (index, row) in form.rows.iter().enumerate() {
                let preset = settings::display_value(row.field.kind, &row.field.preset);
                let Some(saved) = form.saved.get(&row.field.path) else {
                    continue;
                };
                let value = row.value(cx);
                let change_row = |tag: &'static str, from: &str, to: &str| {
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .py(px(layout.px(10.)))
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    Label::new(if row.field.path.contains("/model_thresholds/") {
                                        "语义相似度阈值".to_owned()
                                    } else {
                                        row.field
                                            .accessible_label
                                            .split_once(" · ")
                                            .map_or(row.field.accessible_label.as_str(), |(_, n)| n)
                                            .to_owned()
                                    })
                                    .id(format!("config-{tag}-field-{index}"))
                                    .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(
                                    Label::new(row.field.path.clone())
                                        .id(format!("config-{tag}-path-{index}"))
                                        .text_size(px(layout.px(13.)))
                                        .text_color(cx.theme().muted_foreground),
                                ),
                        )
                        .child(
                            Label::new(format!(
                                "{} → {}",
                                settings::short_tuning_value(from),
                                settings::short_tuning_value(to)
                            ))
                            .id(format!("config-{tag}-change-{index}"))
                            .text_color(cx.theme().accent_foreground),
                        )
                };
                if let Some(preview) = &self.tuning_preview {
                    if let (Some(from), Some(to)) = (
                        preview.before.get(&row.field.path),
                        preview.values.get(&row.field.path),
                    ) {
                        if from != to {
                            saved_rows += 1;
                            panel = panel.child(change_row("import", from, to));
                        }
                    }
                    continue;
                }
                if *saved != preset {
                    saved_rows += 1;
                    panel = panel.child(change_row("saved", &preset, saved));
                }
                if value != *saved {
                    pending.push(change_row("draft", saved, &value));
                }
            }
            if self.tuning_preview.is_some() {
                if saved_rows == 0 {
                    panel = panel.child(hint(
                        "config-import-empty",
                        "所选配置与当前草稿一致，没有差异。".into(),
                    ));
                }
                panel = panel.child(
                    div()
                        .flex()
                        .w_full()
                        .flex_wrap()
                        .justify_between()
                        .gap_2()
                        .child(
                            Button::new("cancel-tuning-import")
                                .track_focus(&self.import_cancel_focus)
                                .label("取消导入")
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.cancel_tuning_import(window, cx)
                                }))
                                .reveal_in(&reveal),
                        )
                        .child(
                            Button::new("apply-tuning-import")
                                .primary()
                                .label("载入待保存草稿")
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.apply_tuning_import(window, cx)
                                }))
                                .reveal_in(&reveal),
                        ),
                );
            } else {
                if saved_rows == 0 {
                    panel = panel.child(hint(
                        "config-empty",
                        "未保存自定义差异，当前使用程序预设。".into(),
                    ));
                }
                if !pending.is_empty() {
                    panel = panel
                        .child(heading("config-draft-heading", "待保存的差异"))
                        .child(hint(
                            "config-draft-help",
                            "此处仅为当前草稿。预览导入不会保存，保存前仍会校验。".into(),
                        ))
                        .children(pending);
                }
                let raw = form.delta(cx);
                let expanded = self.config_json_open;
                panel = panel.child(
                    div().flex().child(
                        Button::new("toggle-tuning-json")
                            .ghost()
                            .label(if expanded {
                                "收起调优差异 JSON"
                            } else {
                                "查看调优差异 JSON"
                            })
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.config_json_open = !view.config_json_open;
                                cx.notify();
                            }))
                            .reveal_in(&reveal),
                    ),
                );
                if expanded {
                    match settings::build_delta(form.file.preset(), &form.saved) {
                        Ok(saved_json) => {
                            panel = panel
                                .child(heading("config-json-saved-title", "已保存的差异 JSON"))
                                .child(
                                    div()
                                        .whitespace_normal()
                                        .child(Label::new(saved_json).id("config-json-saved")),
                                );
                        }
                        Err(error) => {
                            panel = panel.child(
                                Label::new(error.message)
                                    .id("config-saved-error")
                                    .text_color(cx.theme().danger),
                            );
                        }
                    }
                }
                match raw {
                    Ok(delta) if expanded && form.dirty(cx) => {
                        panel = panel
                            .child(heading("config-json-draft-title", "待保存的差异 JSON"))
                            .child(
                                div()
                                    .whitespace_normal()
                                    .child(Label::new(delta).id("config-json-text")),
                            );
                    }
                    Err(error) => {
                        panel = panel.child(
                            Label::new(error.message)
                                .id("config-error")
                                .text_color(cx.theme().danger),
                        )
                    }
                    _ => {}
                }
            }
        }
        panel.child(div().flex().items_center().gap_3().p_4().rounded_lg().bg(cx.theme().accent)
            .child(crate::visual::icon("info").size(px(layout.px(19.))))
            .child(div().flex_1().min_w_0().flex().flex_col().gap_1().child(heading("config-warning-heading","自定义参数可能改变检索结果")).child(Label::new("自定义参数未获得默认基线评测保证。显式策略锁定证据组。还原仅影响调优，不影响工作区、历史、笔记和界面设置。").id("config-safety"))))
    }

    fn import_tuning(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = PathBuf::from(self.settings_ui.transfer_path.read(cx).value().trim());
        // A failed second preview must never leave a previous apply button armed.
        self.tuning_preview = None;
        let result = (|| -> Result<TuningImportPreview, String> {
            use std::io::Read as _;
            let form = self.settings_ui.tuning.as_ref().ok_or("调优配置不可用")?;
            let mut text = String::new();
            fs::File::open(&path)
                .map_err(|e| e.to_string())?
                .take(1024 * 1024 + 1)
                .read_to_string(&mut text)
                .map_err(|e| e.to_string())?;
            if text.len() > 1024 * 1024 {
                return Err("配置差异超过 1 MiB 上限".into());
            }
            let checked = form.file.preset().apply(&text)?;
            Ok(TuningImportPreview {
                path,
                before: form.values(cx),
                values: settings::values_from(&form.file.preset().fields(), &checked),
            })
        })();
        match result {
            Ok(preview) => {
                self.tuning_preview = Some(preview);
                self.settings_ui.notice =
                    Some("已预览：当前草稿 → 导入值。未修改草稿或文件；载入后仍须保存。".into());
                self.import_cancel_focus.focus(window, cx);
            }
            Err(error) => {
                self.settings_ui.notice = Some(format!("导入预览失败，原草稿保留：{error}"));
                self.settings_ui
                    .transfer_path
                    .read(cx)
                    .focus_handle(cx)
                    .focus(window, cx);
            }
        }
        cx.notify();
    }

    fn cancel_tuning_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tuning_preview = None;
        self.settings_ui.notice = Some("已取消导入，原草稿未改变。".into());
        self.settings_ui
            .transfer_path
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
        cx.notify();
    }

    fn apply_tuning_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(preview) = self.tuning_preview.take() else {
            return;
        };
        let current_path = PathBuf::from(self.settings_ui.transfer_path.read(cx).value().trim());
        if let Some(form) = &self.settings_ui.tuning {
            if preview.path == current_path && form.values(cx) == preview.before {
                // Apply the exact in-memory snapshot shown, never re-read changed disk contents.
                form.set_values(&preview.values, window, cx);
                self.settings_ui.notice = Some("已载入待保存草稿；尚未写入配置文件。".into());
            } else {
                self.settings_ui.notice = Some("路径或草稿已改变，请重新预览导入。".into());
            }
        }
        self.settings_ui
            .transfer_path
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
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
        self.tuning_preview = None;
        if !std::mem::take(&mut self.settings_ui.confirm_reset) {
            return;
        }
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

// Delegate stateful accessibility APIs to the existing GPUI Kit button.
// It already owns an ID. No second UIA node, tooltip or focus stop is needed.
struct AccessibleButton(Button);

impl gpui_kit::InteractiveElement for AccessibleButton {
    fn interactivity(&mut self) -> &mut gpui_kit::Interactivity {
        self.0.interactivity()
    }
}

impl gpui_kit::StatefulInteractiveElement for AccessibleButton {}

fn described_button(button: Button, description: String) -> Button {
    AccessibleButton(button).aria_description(description).0
}

fn reader_heading<'a>(title: &'a str, text: &str) -> &'a str {
    let title = title.trim();
    if title.is_empty() || title.split_whitespace().eq(text.split_whitespace()) {
        return "原文";
    }
    // Imported paragraphs sometimes use a truncated first line as their title.
    if title.chars().count() > 24 && text.trim_start().starts_with(title) {
        let first = title.split_whitespace().next().unwrap_or_default();
        if first.starts_with('第') && first.ends_with('条') && first.chars().count() <= 16 {
            return first;
        }
        return "原文";
    }
    title
}

fn authority_label(status: lawkb_app::AuthorityStatus) -> &'static str {
    use lawkb_app::AuthorityStatus::*;
    match status {
        Effective => "资料标记为有效",
        NotYetEffective => "资料标记为尚未生效",
        RepealedOrAmended => "资料标记为已废止或修订",
        Unknown => "效力未知",
        Conflicting => "效力冲突",
    }
}

/// Only the final sanitized text and its actually cited local references can
/// leave the view. No excerpts, paths, credentials, raw stream or unverified IDs.
fn copyable_answer(outcome: &lawkb_app::AnswerOutcome) -> Option<String> {
    use std::fmt::Write as _;
    let draft = outcome.draft.trim();
    if draft.is_empty() {
        return None;
    }
    let mut text = format!("{draft}\n\n引用资料（请核对原文，非法律意见）：");
    let mut found = false;
    for item in &outcome.retrieved_evidence {
        if outcome.cited_evidence_ids.contains(&item.evidence_id) {
            let _ = write!(
                text,
                "\n[{}] {} · 版本 {} · 原文 {}",
                item.evidence_id, item.title, item.version_id, item.block_id
            );
            found = true;
        }
    }
    if !found {
        text.push_str("\n未包含可核对的本地引用。");
    }
    Some(text)
}

fn is_rendered_current_answer(
    index: usize,
    turn_count: usize,
    history: &str,
    final_current_draft: Option<&str>,
) -> bool {
    index.checked_add(1) == Some(turn_count)
        && final_current_draft.is_some_and(|draft| !draft.is_empty() && draft == history)
}

fn show_answer_recovery(
    interruption: Option<AnswerInterruption>,
    streaming: bool,
    complete: bool,
    preview_open: bool,
    has_search: bool,
) -> bool {
    interruption.is_some() && !streaming && !complete && !preview_open && has_search
}

fn completed_search_feedback(
    session: SessionId,
    request: u64,
    status: &str,
    count: usize,
    evidence_status: lawkb_app::EvidenceStatus,
    pending: bool,
) -> Option<SearchCompletionFeedback> {
    (request != 0
        && count > 0
        && evidence_status == lawkb_app::EvidenceStatus::Sufficient
        && !pending
        && status == format!("{count} results"))
    .then_some(SearchCompletionFeedback {
        session,
        request,
        count,
    })
}

fn is_review_list_feedback(message: &str, count: usize) -> bool {
    message == format!("已读取 {count} 条待复核笔记")
}

fn multiple_versions<T: PartialEq>(mut versions: impl Iterator<Item = T>) -> bool {
    versions
        .next()
        .is_some_and(|first| versions.any(|version| version != first))
}

impl Render for DesktopView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The prototype has two status surfaces: a fixed chat toast and the settings footer.
        // Schedule one expiry per changed event, not one timer per render or animation frame.
        // The footer status and Save button must use the same draft snapshot.
        let settings_dirty = self.settings_open && self.settings_dirty(cx);
        if self.settings_open {
            if settings_dirty && !self.settings_was_dirty {
                self.settings_ui.notice = None;
            }
            self.settings_was_dirty = settings_dirty;
        }
        let completed_search = self.current_search_completion_feedback();
        let fresh_completion = completed_search
            .is_some_and(|search| self.chat_ui.handled_search_completion != Some(search.request));
        // The old session's result count must not become a notification for
        // a different active query/session with the same status text.
        if self
            .chat_toast
            .as_ref()
            .and_then(|feedback| feedback.search)
            .is_some_and(|search| Some(search) != completed_search)
        {
            self.chat_toast_timer = None;
            self.chat_toast = None;
        }
        if self.chat_feedback_seen != self.presenter.status || fresh_completion {
            self.chat_feedback_seen = self.presenter.status.clone();
            self.chat_toast_timer = None;
            self.chat_toast = None;
            if let Some(search) = completed_search {
                self.chat_ui.handled_search_completion = Some(search.request);
                // Same count from a new real search is a new completion;
                // revisiting an already handled session is not.
                if !self.settings_open && fresh_completion {
                    self.set_chat_feedback(
                        format!("本地检索完成，共 {} 条结果", search.count),
                        Some(search),
                        window,
                        cx,
                    );
                }
            } else if !self.settings_open && !self.presenter.status.is_empty() {
                let message = if self.presenter.selected_block.as_ref().is_some_and(|block| {
                    self.presenter.status == format!("Showing {}", block.title)
                }) {
                    "已加载引用原文".to_owned()
                } else {
                    self.presenter.localized_status()
                };
                self.show_chat_feedback(message, window, cx);
            }
        }
        let mut results = div().flex().flex_col().gap_1();
        let result_session = self.chats.active();
        let result_request = self.presenter.last_search_request;
        let result_reveal = self.chat_ui.answer_focus_reveal.scope(
            (!self.settings_open && !self.rail_visible && !self.reader_is_drawer(window))
                .then(|| self.chat_ui.chat_scroll.clone()),
        );
        let retrieving = self.requests.pending_search(result_session);
        // Static instructions are deliberately not a second live region. The existing
        // toast announces start/finish once; do not display a fabricated percentage.
        if retrieving {
            results = results.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_4()
                    .rounded_lg()
                    .bg(cx.theme().accent)
                    .child(
                        Label::new("正在检索本地资料")
                            .id("retrieval-busy-title")
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        Label::new("正在匹配条文、核对版本和证据方向。")
                            .id("retrieval-busy-detail"),
                    )
                    .child(
                        div()
                            .h(px(f32::from(self.settings_ui.ui.zoom_percent) * 0.04))
                            .w_full()
                            .rounded_full()
                            .bg(cx.theme().border),
                    ),
            );
        }
        // A retrieval snapshot covers only the active index. Use the actual, workspace-scoped
        // maintenance estimate to disclose imported blocks not covered by that generation.
        // Do not replace the query's evidence status, hide engine errors, or invent a percentage.
        let searched = self.presenter.search.is_some()
            || (self.presenter.last_search_request != 0
                && self.presenter.phase == Some(crate::presenter::Phase::Error));
        let reported = self
            .presenter
            .search
            .as_ref()
            .map_or(0, |o| o.pending_index);
        let estimate = self
            .presenter
            .maintenance
            .as_ref()
            .map_or(0, |m| m.index.pending_items);
        if !retrieving && searched && (reported > 0 || estimate > 0) {
            let detail = if reported > 0 {
                format!("有 {reported} 条资料待处理。请在索引完成后重新检索，以免遗漏。")
            } else {
                format!(
                    "预计有 {estimate} 条资料尚未纳入当前索引。请在索引完成后重新检索，以免遗漏。"
                )
            };
            results = results.child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_2()
                    .p_4()
                    .rounded_lg()
                    .bg(cx.theme().accent)
                    .child(
                        Label::new("资料尚未完成索引")
                            .id("pending-index-title")
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(Label::new(detail).id("pending-index-detail"))
                    .child(
                        Button::new("show-index-status")
                            .label("查看索引状态")
                            .on_click(cx.listener(move |view, _, window, cx| {
                                if view.chat_action_in_scope(result_session, window, cx) {
                                    view.switch_page(true, window, cx);
                                    if view.settings_open {
                                        view.choose_category(Category::Index, window, cx);
                                    }
                                }
                            }))
                            .reveal_in(&result_reveal),
                    ),
            );
        }
        if let Some(outcome) = self.presenter.search.as_ref().filter(|_| !retrieving) {
            let expanded = self.chat_ui.retrieval_details;
            let heading = if outcome.hits.is_empty()
                || outcome.evidence_status == lawkb_app::EvidenceStatus::Insufficient
            {
                "检索结果".to_owned()
            } else {
                format!("引用依据 · {}", outcome.hits.len())
            };
            results = results.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .text_color(cx.theme().muted_foreground)
                    .child(crate::visual::icon("book"))
                    .child(
                        Label::new(heading)
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        Button::new("retrieval-details")
                            .ghost()
                            .label(if expanded {
                                "收起检索详情"
                            } else {
                                "展开检索详情"
                            })
                            .on_click(cx.listener(move |view, _, window, cx| {
                                if view.local_result_action_in_scope(
                                    result_session,
                                    result_request,
                                    window,
                                    cx,
                                ) {
                                    view.chat_ui.retrieval_details =
                                        !view.chat_ui.retrieval_details;
                                    cx.notify();
                                }
                            }))
                            .reveal_in(&result_reveal),
                    ),
            );
            if expanded {
                let mode = match outcome.mode {
                    lawkb_app::RetrievalMode::Hybrid => "混合检索",
                    lawkb_app::RetrievalMode::LexicalOnly => "仅词法检索",
                    lawkb_app::RetrievalMode::ExactOnly => "仅精确检索",
                };
                results = results.child(Label::new(mode).text_sm());
            }
            for (index, notice) in outcome.notices.iter().enumerate() {
                let presentation = crate::retrieval_notices::present(notice);
                if let Some(summary) = presentation.summary {
                    results = results.child(
                        crate::reader_text::label(
                            ("retrieval-warning", index),
                            summary,
                            &self.conversation_selection_focus,
                            900_000 + index as u64 * 2,
                        )
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                    );
                }
                if expanded {
                    results = results.child(
                        crate::reader_text::label(
                            ("retrieval-notice", index),
                            presentation.detail.into_owned(),
                            &self.conversation_selection_focus,
                            900_001 + index as u64 * 2,
                        )
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                    );
                }
            }
            if outcome.hits.is_empty() {
                results = results.child(crate::reader_text::label(
                    "retrieval-no-hit",
                    "没有命中任何本地资料。可调整问题或导入文件后重试。",
                    &self.conversation_selection_focus,
                    940_000,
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
                            crate::reader_text::label("retrieval-refusal-title", "证据不足，无法基于当前知识库回答",
                                &self.conversation_selection_focus, 940_001)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(cx.theme().danger),
                        )
                        .child(
                            crate::reader_text::label("retrieval-refusal-detail",
                                "已阻止模型生成，并隐藏不相关检索候选。请补充权威文件或调整问题后重试。",
                                &self.conversation_selection_focus, 940_002,
                            )
                            .text_color(cx.theme().muted_foreground),
                        ),
                );
            } else {
                let show_versions =
                    expanded || multiple_versions(outcome.hits.iter().map(|hit| hit.version_id));
                let scale = f32::from(self.settings_ui.ui.zoom_percent) / 100.;
                let compact = f32::from(window.viewport_size().width) / scale < 760.;
                let mut citations = div().flex().flex_col();
                let origin = ReaderOrigin::Search(self.presenter.last_search_request);
                for (index, hit) in outcome.hits.iter().enumerate() {
                    let excerpt = hit.excerpt.replace('\n', " ");
                    let duplicate = hit.title.split_whitespace().eq(excerpt.split_whitespace());
                    let title = if duplicate && !hit.document_title.trim().is_empty() {
                        &hit.document_title
                    } else {
                        &hit.title
                    };
                    let authority = authority_label(hit.authority_status);
                    let block_id = hit.block_id;
                    let version_id = hit.version_id;
                    let citation = self.chat_ui.result_focus[index].clone();
                    let distinct = !title.split_whitespace().eq(excerpt.split_whitespace());
                    let meta = format!("{authority} · 节选 · 来源 {}", hit.source_id);
                    let details = if show_versions {
                        format!("{meta} · 版本 {version_id}")
                    } else {
                        meta.clone()
                    };
                    let mut description = format!("{title}，{details}");
                    if distinct {
                        description.push('，');
                        description.push_str(&excerpt);
                    }
                    let row = Button::new(("show-block", index))
                        .track_focus(&citation)
                        .accessibility_label(format!("原文 {}", index + 1))
                        .ghost()
                        .w_full()
                        .h(px(45. * scale))
                        .px(px(4. * scale))
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(12. * scale))
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .size(px(24. * scale))
                                        .flex()
                                        .justify_center()
                                        .items_center()
                                        .rounded(px(5. * scale))
                                        .bg(cx.theme().accent)
                                        .text_color(cx.theme().accent_foreground)
                                        .text_size(px(14. * scale))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child((index + 1).to_string()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .flex()
                                                .items_center()
                                                .gap(px(12. * scale))
                                                .child(
                                                    div()
                                                        .id(("result-title", index))
                                                        .min_w_0()
                                                        .flex_1()
                                                        .text_size(px(15. * scale))
                                                        .line_height(px(23. * scale))
                                                        .truncate()
                                                        .child(title.clone()),
                                                )
                                                .when(distinct && !compact && !expanded, |el| {
                                                    el.child(
                                                        div()
                                                            .id(("result-excerpt", index))
                                                            .min_w_0()
                                                            .flex_1()
                                                            .text_size(px(13. * scale))
                                                            .text_color(cx.theme().muted_foreground)
                                                            .truncate()
                                                            .child(excerpt.clone()),
                                                    )
                                                }),
                                        )
                                        .when(!show_versions && !compact, |el| {
                                            el.child(
                                                div()
                                                    .id(("result-source", index))
                                                    .w_full()
                                                    .text_size(px(12.5 * scale))
                                                    .line_height(px(18. * scale))
                                                    .text_color(cx.theme().muted_foreground)
                                                    .truncate()
                                                    .child(meta),
                                            )
                                        }),
                                )
                                .child(
                                    crate::visual::icon("right")
                                        .size(px(16. * scale))
                                        .text_color(cx.theme().muted_foreground),
                                ),
                        )
                        .on_click(cx.listener(move |view, _, window, cx| {
                            if view.local_result_action_in_scope(
                                result_session,
                                result_request,
                                window,
                                cx,
                            ) {
                                view.open_citation(
                                    origin,
                                    (block_id, version_id),
                                    Some(citation.clone()),
                                    window,
                                    cx,
                                );
                            }
                        }));
                    citations = citations.child(
                        div()
                            .flex()
                            .flex_col()
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .child(described_button(row, description).reveal_in(&result_reveal))
                            .when(index == 0, |el| {
                                let bounds = self.chat_ui.first_citation_bounds.clone();
                                el.on_children_prepainted(move |children, _, _| {
                                    bounds.set(children.first().copied());
                                })
                            })
                            .when(distinct && (compact || expanded), |el| {
                                el.child(
                                    crate::reader_text::label(
                                        ("result-excerpt", index),
                                        excerpt,
                                        &self.conversation_selection_focus,
                                        950_000 + index as u64 * 2,
                                    )
                                    .text_sm(),
                                )
                            })
                            .when(show_versions || compact, |el| {
                                el.child(
                                    crate::reader_text::label(
                                        ("result-source", index),
                                        if expanded {
                                            format!("{title} · {details}")
                                        } else {
                                            details
                                        },
                                        &self.conversation_selection_focus,
                                        950_001 + index as u64 * 2,
                                    )
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground),
                                )
                            }),
                    );
                }
                results = results.child(citations).child(
                    div().flex().child(
                        Button::new("quick-note")
                            .track_focus(&self.chat_ui.quick_note_focus)
                            .ghost()
                            .icon(crate::visual::icon("note"))
                            .label("记录引用笔记")
                            .on_click(cx.listener(move |view, _, window, cx| {
                                if view.local_result_action_in_scope(
                                    result_session,
                                    result_request,
                                    window,
                                    cx,
                                ) {
                                    view.quick_note(window, cx);
                                }
                            }))
                            .reveal_in(&result_reveal),
                    ),
                );
            }
        }

        if self
            .presenter
            .maintenance
            .as_ref()
            .is_some_and(|m| m.notes_needing_review > 0)
            && self.presenter.review_notes.is_empty()
        {
            results = results.child(
                Button::new("load-review-notes")
                    .ghost()
                    .label("读取待复核笔记")
                    .disabled(self.global_busy)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if view.chat_action_in_scope(result_session, window, cx) {
                            view.send("正在读取待复核笔记…", Command::LoadReviewNotes, cx);
                        }
                    }))
                    .reveal_in(&result_reveal),
            );
        }
        for (index, note) in self.presenter.review_notes.iter().enumerate() {
            let id = note.id;
            results = results.child(
                Button::new(("open-review-note", index))
                    .ghost()
                    .label(format!("复核笔记 {}", index + 1))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if !view.chat_action_in_scope(result_session, window, cx)
                            || !view.presenter.review_notes.iter().any(|note| note.id == id)
                        {
                            return;
                        }
                        view.dismiss_review_list_feedback();
                        view.chat_ui.review_note = Some(ReviewPage::Note(id));
                        // Historical note review is a standalone source, never
                        // an implicit member of either citation collection.
                        view.chat_ui.reader_group = None;
                        view.chat_ui.notes_open = false;
                        view.chat_ui.reader_visible = true;
                        view.chat_ui
                            .reader_scroll
                            .set_offset(gpui_kit::point(px(0.), px(0.)));
                        view.chat_ui.reader_focus.focus(window, cx);
                        cx.notify();
                    }))
                    .reveal_in(&result_reveal),
            );
        }
        let note_scale = f32::from(self.settings_ui.ui.zoom_percent) / 100.;
        let note_reveal = self.chat_ui.reader_focus_reveal.scope(
            (!self.settings_open && self.chat_ui.reader_visible)
                .then(|| self.chat_ui.reader_scroll.clone()),
        );
        let reviewing = self.chat_ui.review_note.and_then(|page| {
            self.presenter
                .review_notes
                .iter()
                .find(|n| n.id == page.note_id())
        });
        let evidence_insufficient = self.presenter.search.as_ref().is_some_and(|outcome| {
            outcome.evidence_status == lawkb_app::EvidenceStatus::Insufficient
        });
        // Only a LegalUnit anchor has an exact (version, unit) lookup. A free
        // quote or work note with no resolved block is not proof of a missing revision.
        let review_anchor = reviewing.and_then(|note| match note.target {
            lawkb_app::NoteTarget::LegalUnit { version_id, .. } => {
                Some((version_id, note.resolved_block_id))
            }
            _ => None,
        });
        let unavailable = matches!(self.chat_ui.review_note, Some(ReviewPage::Original(_)))
            && review_anchor.is_some_and(|(_, block)| block.is_none());
        let review_scale = f32::from(self.settings_ui.ui.zoom_percent) / 100.;
        let review_dark = cx.theme().mode.is_dark();
        let review_contrast = self.settings_ui.ui.high_contrast;
        let reader = if unavailable {
            let (version, _) = review_anchor.expect("viewed only for an exact missing anchor");
            div()
                .flex()
                .flex_col()
                .gap_3()
                .pt(px(16. * review_scale))
                .child(div().pb(px(4. * review_scale)).child(status_card(
                    CalloutTone::Risk,
                    "unavailable-note-source",
                    "unavailable-note-detail",
                    "原修订不可用",
                    "没有找到该引用对应的原版条文。不会自动替换为其他版本。",
                    review_scale,
                    (review_dark, review_contrast),
                )))
                .child(
                    Label::new(format!("原版本 {version}"))
                        .id("unavailable-note-version")
                        .text_sm(),
                )
                .child(
                    Button::new("back-review-note")
                        .label("返回历史笔记")
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.chat_ui.review_note = view
                                .chat_ui
                                .review_note
                                .map(|p| ReviewPage::Note(p.note_id()));
                            view.chat_ui.reader_focus.focus(window, cx);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("search-from-lost-note")
                        .ghost()
                        .label("重新检索")
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.close_reader(window, cx);
                            view.chat_ui
                                .query_input
                                .read(cx)
                                .focus_handle(cx)
                                .focus(window, cx);
                        })),
                )
        } else if let Some(note) = reviewing {
            let target = match &note.target {
                lawkb_app::NoteTarget::LegalUnit { version_id, .. }
                | lawkb_app::NoteTarget::Version { version_id }
                | lawkb_app::NoteTarget::Quote { version_id, .. } => format!("原版本 {version_id}"),
                lawkb_app::NoteTarget::Work { work_id } => format!("作品 {work_id}"),
            };
            div()
                .flex()
                .flex_col()
                .gap(px(11. * review_scale))
                .child(div().pb(px(14. * review_scale)).child(status_card(
                    CalloutTone::Risk,
                    "review-note-warning",
                    "review-note-detail",
                    "原版本待复核",
                    "请核对原条文。原笔记保留在原修订下，不是当前法律依据。",
                    review_scale,
                    (review_dark, review_contrast),
                )))
                .child(
                    Label::new("历史笔记")
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(16.8 * review_scale))
                        .line_height(px(25.2 * review_scale)),
                )
                .child(
                    Label::new(note.body.clone())
                        .id("review-note-body")
                        .text_size(px(16. * review_scale))
                        .line_height(px(27.2 * review_scale))
                        .whitespace_normal(),
                )
                .child(
                    Label::new(format!("{target} · 笔记修订 {}", note.revision_id))
                        .id("review-note-provenance")
                        .text_color(cx.theme().muted_foreground)
                        .text_size(px(14.4 * review_scale))
                        .line_height(px(24.48 * review_scale))
                        .whitespace_normal(),
                )
                .when_some(review_anchor, |el, (version, block)| {
                    el.child(
                        div().flex().pt(px(10. * review_scale)).child(
                            Button::new("inspect-review-source")
                                .w(px(125.6 * review_scale))
                                .h(px(36. * review_scale))
                                .label("查看原版本条文")
                                .disabled(self.global_busy)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    if let Some(block) = block {
                                        view.chat_ui.reader_group = None;
                                        view.show_block(block, version, cx);
                                    } else {
                                        view.chat_ui.review_note = view
                                            .chat_ui
                                            .review_note
                                            .map(|p| ReviewPage::Original(p.note_id()));
                                        view.chat_ui
                                            .reader_scroll
                                            .set_offset(gpui_kit::point(px(0.), px(0.)));
                                        view.chat_ui.reader_focus.focus(window, cx);
                                        cx.notify();
                                    }
                                })),
                        ),
                    )
                })
        } else if evidence_insufficient {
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
                    let scale = f32::from(self.settings_ui.ui.zoom_percent) / 100.;
                    let palette = crate::visual::palette(
                        cx.theme().mode.is_dark(),
                        self.settings_ui.ui.high_contrast,
                    );
                    let title = if block.document_title.trim().is_empty() {
                        "本地文档".to_owned()
                    } else {
                        block.document_title.clone()
                    };
                    let heading = reader_heading(&block.title, &block.text).to_owned();
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .relative()
                                .min_h(px(141. * scale))
                                .overflow_hidden()
                                .p(px(20. * scale))
                                .rounded(px(11.2 * scale))
                                .bg(gpui_kit::rgb(palette.cover))
                                .text_color(gpui_kit::rgb(palette.cover_text))
                                .child(
                                    div()
                                        .absolute()
                                        .right_0()
                                        .bottom_0()
                                        .opacity(if self.settings_ui.ui.high_contrast {
                                            0.
                                        } else {
                                            0.62
                                        })
                                        .child(
                                            crate::visual::reader_illustration()
                                                .size(px(142. * scale)),
                                        ),
                                )
                                .child(
                                    div()
                                        .relative()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .max_w(px(210. * scale))
                                        .child(Label::new("本地资料").text_sm())
                                        .child(
                                            div()
                                                .id(format!(
                                                    "reader-title-{}-{}",
                                                    block.version_id, block.block_id
                                                ))
                                                .role(gpui_kit::Role::Heading)
                                                .aria_level(1)
                                                .aria_label(title.clone())
                                                .text_size(px(25.6 * scale))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(title),
                                        )
                                        .child(
                                            Label::new(authority_label(block.authority_status))
                                                .text_sm(),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .id(format!(
                                    "reader-heading-{}-{}",
                                    block.version_id, block.block_id
                                ))
                                .role(gpui_kit::Role::Heading)
                                .aria_level(2)
                                .aria_label(heading.clone())
                                .mt_3()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(18. * scale))
                                .child(heading),
                        )
                        .child(crate::reader_text::body(
                            format!("reader-body-{}-{}", block.version_id, block.block_id),
                            block.text.clone(),
                            px(32. * scale),
                            &self.reader_scope,
                        ))
                        .child(
                            crate::reader_text::label(
                                "reader-provenance",
                                format!(
                                    "版本 {} · 块 {} · 来源 {} · {}",
                                    block.version_id,
                                    block.block_id,
                                    block.source_id,
                                    authority_label(block.authority_status)
                                ),
                                &self.reader_scope,
                                1_000_001,
                            )
                            .text_sm()
                            .text_color(cx.theme().muted_foreground),
                        )
                        .when_some(block.source_url.as_ref(), |el, url| {
                            el.child(
                                crate::reader_text::label(
                                    "reader-source-url",
                                    url.clone(),
                                    &self.reader_scope,
                                    1_000_002,
                                )
                                .text_sm(),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .flex_wrap()
                                .child(
                                    Button::new("copy-authoritative-text")
                                        .h(px(36. * scale))
                                        .flex_1()
                                        .min_w_0()
                                        .icon(crate::visual::icon("copy"))
                                        .label("复制原文")
                                        .accessibility_label("复制原文与出处")
                                        .on_click(cx.listener(|view, _, _, cx| {
                                            if let Some(block) = &view.presenter.selected_block {
                                                let text = format!(
                                                    "{}\n版本 {}\n块 {}\n来源 {}\n{}\n{}",
                                                    block.title,
                                                    block.version_id,
                                                    block.block_id,
                                                    block.source_id,
                                                    block
                                                        .source_url
                                                        .as_deref()
                                                        .unwrap_or("无源地址"),
                                                    block.text
                                                );
                                                cx.write_to_clipboard(
                                                    gpui_kit::ClipboardItem::new_string(text),
                                                );
                                            }
                                        })),
                                )
                                .child(
                                    Button::new("open-note-editor")
                                        .h(px(36. * scale))
                                        .when(!self.chat_ui.notes_open, |button| {
                                            button.track_focus(&self.reader_last)
                                        })
                                        .flex_1()
                                        .min_w_0()
                                        .icon(crate::visual::icon("note"))
                                        .label(if self.chat_ui.notes_open {
                                            "收起笔记"
                                        } else {
                                            "记笔记"
                                        })
                                        .on_click(cx.listener(|view, _, window, cx| {
                                            view.chat_ui.notes_open = !view.chat_ui.notes_open;
                                            if view.chat_ui.notes_open {
                                                // The editor is the last row. Scroll after layout includes it.
                                                view.chat_ui.reader_scroll.scroll_to_bottom();
                                                view.chat_toast = None;
                                                view.chat_toast_timer = None;
                                                view.chat_ui
                                                    .note_input
                                                    .read(cx)
                                                    .focus_handle(cx)
                                                    .focus(window, cx);
                                            }
                                            cx.notify();
                                        }))
                                        .reveal_in(&note_reveal),
                                ),
                        )
                },
            )
        };

        let single_note =
            (self.presenter.selected_notes.len() == 1).then(|| self.presenter.selected_notes[0].id);
        let mut note_rows = div().flex().flex_col().gap_2();
        for (index, note) in self.presenter.selected_notes.iter().enumerate() {
            let note_id = note.id;
            let anchor = match note.status {
                lawkb_app::AnchorStatus::Resolved => "已定位",
                lawkb_app::AnchorStatus::NeedsReview => "待复核",
            };
            note_rows = note_rows.child(
                div()
                    .flex()
                    .flex_col()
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
                            .w_full()
                            .min_w_0()
                            .gap_1()
                            .child(
                                Label::new(format!("[{anchor}] {}", note.body))
                                    .id(("note-body", index))
                                    .whitespace_normal(),
                            )
                            .child(
                                Label::new(format!("修订 {}", note.revision_id))
                                    .id(("note-revision", index))
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .whitespace_normal(),
                            ),
                    )
                    // More than one note requires an explicit row-targeted
                    // append. A single note can safely share the editor footer.
                    .when(single_note.is_none(), |el| {
                        el.child(
                            Button::new(("append-note", index))
                                .ghost()
                                .h(px(36. * note_scale))
                                .label("追加修订")
                                .disabled(self.global_busy)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.append_note(note_id, window, cx);
                                }))
                                .reveal_in(&note_reveal),
                        )
                    }),
            );
        }
        let reveal = self.settings_reveal_scope(cx, self.settings_open);
        let note_panel = div()
            .id("reader-note-panel")
            .flex()
            .flex_col()
            .gap(px(8. * note_scale))
            .mt(px(19.2 * note_scale))
            .pt(px(17.6 * note_scale))
            .border_t_1()
            .border_color(cx.theme().border)
            .child(Label::new("本条笔记").font_weight(FontWeight::SEMIBOLD))
            .child(
                Label::new(format!(
                    "工作区待复核笔记 · {}",
                    self.presenter.review_notes.len()
                ))
                .text_sm(),
            )
            .child(note_rows)
            .child(
                Label::new("条文笔记")
                    .id("note-field-label")
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                div()
                    .id("reader-note-editor")
                    .capture_action(cx.listener(|view, _: &IndentInline, window, cx| {
                        if note_editor_can_navigate(view.chat_ui.note_input.read(cx), window, cx) {
                            view.chat_ui.note_save_focus.focus(window, cx);
                            cx.stop_propagation();
                        } else {
                            cx.propagate();
                        }
                    }))
                    .capture_action(cx.listener(|view, _: &OutdentInline, window, cx| {
                        if note_editor_can_navigate(view.chat_ui.note_input.read(cx), window, cx) {
                            window.focus_prev(cx);
                            cx.stop_propagation();
                        } else {
                            cx.propagate();
                        }
                    }))
                    .child(
                        Textarea::new(&self.chat_ui.note_input)
                            .h(px(92. * note_scale))
                            .accessibility_id("note-input")
                            .aria_label("条文笔记")
                            .reveal_in(&note_reveal),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap(px(8. * note_scale))
                    .child(
                        Button::new("create-note")
                            .track_focus(&self.chat_ui.note_save_focus)
                            .primary()
                            .h(px(36. * note_scale))
                            .label("保存笔记")
                            .disabled(self.global_busy)
                            .on_click(
                                cx.listener(|view, _, window, cx| view.create_note(window, cx)),
                            )
                            .reveal_in(&note_reveal),
                    )
                    .when_some(single_note, |el, note_id| {
                        el.child(
                            Button::new(("append-note", 0usize))
                                .track_focus(&self.chat_ui.note_single_append_focus)
                                .ghost()
                                .h(px(36. * note_scale))
                                .label("追加修订")
                                .disabled(self.global_busy)
                                .on_click(cx.listener(move |view, _, window, cx| {
                                    view.append_note(note_id, window, cx);
                                }))
                                .reveal_in(&note_reveal),
                        )
                    }),
            );

        let viewport = window.viewport_size();
        let layout = crate::visual::Layout::new(
            f32::from(viewport.width),
            f32::from(viewport.height),
            self.settings_ui.ui.zoom_percent,
        );
        let compact = layout.settings_compact;
        let page_reveal =
            self.settings_reveal_scope(cx, self.settings_open && layout.settings_scroll_page);
        // Label defaults to the call site's identity. Repeated calls through
        // these helpers must remain distinct in the accessibility tree.
        let form_input = |input: &Entity<InputState>| {
            Input::new(input).when(!compact, |field| {
                gpui_kit::Styled::h(field, px(layout.px(42.)))
            })
        };
        let caption = |text: &'static str| {
            Label::new(text)
                .id(text)
                .text_size(px(layout.px(14.)))
                .font_weight(FontWeight::SEMIBOLD)
        };
        let hint = |text: &'static str| {
            Label::new(text)
                .id(text)
                .text_size(px(layout.px(13.12)))
                .text_color(cx.theme().muted_foreground)
        };
        let field = |label: &'static str, input: &Entity<InputState>, id: &'static str| {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(px(layout.px(7.)))
                .child(caption(label))
                .child(
                    form_input(input)
                        .id(id)
                        .accessibility_id(id)
                        .aria_label(label)
                        .reveal_in(&reveal),
                )
        };
        let pair = || {
            div()
                .flex()
                .gap(px(layout.px(12.)))
                .when(compact, |row| row.flex_col())
        };
        let stack = |row: gpui_kit::Div| {
            row.flex_1()
                .min_w_0()
                .when(compact, |el| el.flex_none().w_full())
        };
        let backup_panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .pt(px(layout.px(20.)))
            .child(caption("备份与恢复"))
            .child(hint(
                "备份保存权威数据库及资料对象，恢复始终创建新工作区并重建派生索引。",
            ))
            .child(caption("备份父目录"))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .when(compact, |row| row.flex_col())
                    .items_center()
                    .gap_2()
                    .child(
                        stack(div()).child(
                            form_input(&self.backup_parent_input)
                                .id("backup-parent-input")
                                .accessibility_id("backup-parent-input")
                                .aria_label("备份父目录")
                                .reveal_in(&reveal),
                        ),
                    )
                    .child(
                        Button::new("pick-backup-parent")
                            .label("选择文件夹…")
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.pick_path(PathPicker::BackupParent, window, cx);
                            }))
                            .reveal_in(&reveal),
                    )
                    .child(
                        Button::new("backup-create")
                            .label("创建备份")
                            .on_click(cx.listener(|view, _, _, cx| view.create_backup(cx)))
                            .reveal_in(&reveal),
                    ),
            )
            .child(caption("待恢复备份目录"))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .when(compact, |row| row.flex_col())
                    .items_center()
                    .gap_2()
                    .child(
                        stack(div()).child(
                            form_input(&self.restore_source_input)
                                .id("restore-source-input")
                                .accessibility_id("restore-source-input")
                                .aria_label("待恢复备份目录")
                                .reveal_in(&reveal),
                        ),
                    )
                    .child(
                        Button::new("pick-restore-source")
                            .label("选择备份…")
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.pick_path(PathPicker::RestoreSource, window, cx);
                            }))
                            .reveal_in(&reveal),
                    ),
            )
            .child(caption("恢复目标父目录"))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .when(compact, |row| row.flex_col())
                    .items_center()
                    .gap_2()
                    .child(
                        stack(div()).child(
                            form_input(&self.restore_parent_input)
                                .id("restore-parent-input")
                                .accessibility_id("restore-parent-input")
                                .aria_label("恢复目标父目录")
                                .reveal_in(&reveal),
                        ),
                    )
                    .child(
                        Button::new("pick-restore-parent")
                            .label("选择文件夹…")
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.pick_path(PathPicker::RestoreParent, window, cx);
                            }))
                            .reveal_in(&reveal),
                    )
                    .child(
                        Button::new("restore-run")
                            .label("恢复并重建索引")
                            .on_click(cx.listener(|view, _, _, cx| view.restore_backup(cx)))
                            .reveal_in(&reveal),
                    ),
            )
            .when(self.presenter.last_backup.is_some(), |panel| {
                panel.child(
                    Label::new(self.presenter.last_backup.clone().unwrap_or_default())
                        .id("backup-result")
                        .text_color(cx.theme().muted_foreground),
                )
            })
            .when(self.presenter.last_restore.is_some(), |panel| {
                panel.child(
                    Label::new(self.presenter.last_restore.clone().unwrap_or_default())
                        .id("restore-result")
                        .text_color(cx.theme().muted_foreground),
                )
            });

        let maintenance_panel = if let Some(snapshot) = &self.presenter.maintenance {
            let active = snapshot
                .index
                .active()
                .map_or_else(|| "无".into(), |generation| generation.id.to_string());
            let mut generation_rows = div().flex().flex_col().gap_1();
            if snapshot.index.generations.is_empty() {
                generation_rows = generation_rows.child(Label::new("尚未构建索引代际。"));
            }
            for (index, entry) in snapshot.index.generations.iter().enumerate() {
                let status = match entry.info.status {
                    lawkb_app::GenerationStatus::Building => "构建中",
                    lawkb_app::GenerationStatus::Verified => "已验证",
                    lawkb_app::GenerationStatus::Active => "当前启用",
                    lawkb_app::GenerationStatus::Retired => "已停用",
                    lawkb_app::GenerationStatus::Failed => "失败",
                };
                let error = entry
                    .info
                    .last_error
                    .as_ref()
                    .map_or_else(String::new, |error| {
                        format!("；{}", crate::presenter::localized_error(error))
                    });
                generation_rows = generation_rows.child(
                    Label::new(format!(
                        "{status} · 代际 {} · 条目 {} · 使用中租约 {}{error}",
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
                .child(Label::new("本地索引恢复").font_weight(FontWeight::SEMIBOLD))
                .child(Label::new(format!(
                    "当前索引代际：{active}；待处理或未索引条目估计：{}；待复核笔记：{}",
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
                        "上次恢复：验证 {} 项，失败 {} 项，回收 {} 项，激活代际：{}",
                        report.verified.len(),
                        report.failed.len(),
                        report.recycled.len(),
                        report
                            .activated
                            .map_or_else(|| "无".into(), |id| id.to_string()),
                    )))
                })
                .when(self.presenter.last_cleanup.is_some(), |this| {
                    let report = self.presenter.last_cleanup.as_ref().expect("checked above");
                    this.child(Label::new(format!(
                        "上次清理：回收 {} 项，因使用中租约保留 {} 项",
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
                                .label("刷新状态")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.refresh_maintenance(cx);
                                }))
                                .reveal_in(&reveal),
                        )
                        .child(
                            Button::new("recover-generations")
                                .label("恢复中断代际")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.recover_generations(cx);
                                }))
                                .reveal_in(&reveal),
                        )
                        .child(
                            Button::new("cleanup-retired")
                                .label("清理已停用代际")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.cleanup_retired_generations(cx);
                                }))
                                .reveal_in(&reveal),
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
                .child(Label::new("本地索引恢复").font_weight(FontWeight::SEMIBOLD))
                .child(Label::new(
                    "打开工作区后查看当前、已停用、失败及使用中索引代际。",
                ))
        };

        let privacy_appearance = (cx.theme().mode.is_dark(), self.settings_ui.ui.high_contrast);
        let model_colors = crate::visual::palette(privacy_appearance.0, privacy_appearance.1);
        let optional = div()
            .flex_shrink_0()
            .rounded(px(layout.px(5.28)))
            .px(px(layout.px(7.36)))
            .py(px(layout.px(2.08)))
            .bg(gpui_kit::rgb(model_colors.selected))
            .child(
                Label::new("可选")
                    .id("model-optional")
                    .text_size(px(layout.px(12.32)))
                    .text_color(gpui_kit::rgb(model_colors.accent)),
            );
        let ask_panel = div()
            .flex()
            .flex_col()
            .gap(px(layout.px(if compact { 12. } else { 15. })))
            .border_t_1()
            .border_color(cx.theme().border)
            .pt(px(layout.px(19.)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(layout.px(30.)))
                    .child(caption("外部模型生成").text_size(px(layout.px(16.))).line_height(px(layout.px(24.))))
                    .child(optional),
            )
            .child(hint("配置服务后仍需在对话中逐次核对发送内容。"))
            .child(field("模型服务地址", &self.endpoint_input, "model-endpoint"))
            .child(
                pair()
                    .mt(px(layout.px(if compact { 0. } else { 4. })))
                    .child(stack(field("模型 ID", &self.model_input, "generation-model")))
                    .child(stack(field(
                        "API 密钥环境变量名",
                        &self.api_key_env_input,
                        "model-key-env",
                    ))),
            )
            .child(
                div()
                    .mt(px(layout.px(if compact { 0. } else { 5. })))
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt(px(layout.px(16.)))
                    .child(status_card(
                    CalloutTone::Info,
                    "model-privacy-heading",
                    "model-privacy-detail",
                    "保留对发送内容的控制",
                    "未明确同意时禁止外发生成。授权后，问题、选中的本地证据、协议提示词和模型参数将发送至上述服务地址。API 密钥从指定环境变量读取，绝不会存入此工作区。",
                    layout.px(1.),
                    privacy_appearance,
                )),
            );
        let preview_pending = self.requests.pending_preview(self.chats.active());
        let (endpoint, model, _) = self.model_profile_values(cx);
        let preview_hint = if preview_pending {
            "正在本地核对预览范围，尚未发送。".to_owned()
        } else if let Some(problem) = &self.chat_ui.preview_problem {
            problem.clone()
        } else if self.verified_scope(cx).is_none() {
            "请先完成当前问题的充分本地检索。".to_owned()
        } else if endpoint.is_empty() || model.is_empty() {
            "请先在设置中配置模型服务地址和模型 ID。".to_owned()
        } else {
            "只在本机准备预览，未经逐次确认不会发送。".to_owned()
        };
        let answer_reveal = self
            .chat_ui
            .answer_focus_reveal
            .scope((!self.settings_open).then(|| self.chat_ui.chat_scroll.clone()));
        let recovering_answer = self.answer_recovery_visible();
        let can_return_to_evidence = self.presenter.search.as_ref().is_some_and(|search| {
            search.evidence_status != lawkb_app::EvidenceStatus::Insufficient
                && !search.hits.is_empty()
        }) && !self.chat_ui.result_focus.is_empty();
        let prepare_button = Button::new("prepare-answer")
            .track_focus(&self.chat_ui.prepare_preview_focus)
            .label(if preview_pending {
                "正在准备本地预览…"
            } else if recovering_answer {
                "重新预览"
            } else {
                "预览模型外发内容"
            })
            .disabled(self.global_busy || preview_pending)
            .on_click(cx.listener(move |view, _, window, cx| {
                if view.chat_action_in_scope(result_session, window, cx) {
                    view.prepare_answer(window, cx);
                }
            }));
        // Move the existing prepare action beside the terminal draft rather
        // than introducing a second path or a second independent consent.
        let prepare_panel = div().flex().flex_col().gap_2();
        let mut prepare_panel = Some(
            (if recovering_answer {
                prepare_panel.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(layout.px(6.)))
                        .child(
                            prepare_button
                                .h(px(layout.px(36.)))
                                .reveal_in(&answer_reveal),
                        )
                        .child(
                            Button::new("return-local-evidence")
                                .ghost()
                                .h(px(layout.px(36.)))
                                .label("返回本地证据")
                                .disabled(
                                    self.global_busy || preview_pending || !can_return_to_evidence,
                                )
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.return_to_local_evidence(window, cx);
                                }))
                                .reveal_in(&answer_reveal),
                        ),
                )
            } else {
                prepare_panel.child(prepare_button.reveal_in(&result_reveal))
            })
            .child(
                Label::new(preview_hint)
                    .id("preview-feedback")
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            ),
        );
        let preview_request = self.presenter.last_preview_request;
        let reveal_pending = self.chat_ui.pending_preview_reveal.clone();
        let overflow = self.chat_ui.overflow_preview.clone();
        let show_scroll_hint = overflow.get() == Some(preview_request);
        let preview_scroll = self.chat_ui.chat_scroll.clone();
        let preview_session = self.chats.active();
        let preview_view = cx.entity().downgrade();
        let preview_panel =
            div().when_some(self.presenter.answer_preview.as_ref(), |el, preview| {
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
                        .gap(px(layout.px(12.)))
                        .mt(px(layout.px(16.)))
                        .p(px(layout.px(18.88)))
                        .on_children_prepainted(move |children, window, _| {
                            let [title, .., actions] = children.as_slice() else {
                                return;
                            };
                            let viewport = preview_scroll.bounds();
                            if viewport.size.height <= px(0.) {
                                return;
                            }
                            // Follow resizing without re-arming the initial scroll or
                            // tying the hint to the user's current scroll position.
                            let margin = px(layout.px(20.)).min(viewport.size.height / 10.);
                            let tall = actions.bottom() - title.top()
                                > viewport.size.height - margin - margin;
                            if overflow.replace(tall.then_some(preview_request))
                                != tall.then_some(preview_request)
                            {
                                window.on_next_frame(|window, _| window.refresh());
                            }
                            if reveal_pending.get() != Some(preview_request) {
                                return;
                            }
                            let dy = preview_reveal_delta(
                                viewport,
                                *title,
                                *actions,
                                px(layout.px(20.)),
                            );
                            let previous = preview_scroll.offset();
                            let desired = px((previous.y + dy)
                                .as_f32()
                                .clamp(-preview_scroll.max_offset().y.as_f32(), 0.));
                            if desired == previous.y {
                                reveal_pending.set(None);
                                return;
                            }
                            let pending = reveal_pending.clone();
                            let scroll = preview_scroll.clone();
                            let view = preview_view.clone();
                            window.on_next_frame(move |window, cx| {
                                let Some(view) = view.upgrade() else { return };
                                let view = view.read(cx);
                                if pending.get() != Some(preview_request)
                                    || view.settings_open
                                    || view.chats.active() != preview_session
                                    || view.presenter.last_preview_request != preview_request
                                    || view.presenter.answer_preview.is_none()
                                {
                                    return;
                                }
                                // A later manual scroll wins. On a resize, wait for
                                // another real layout rather than using stale bounds.
                                if scroll.offset() != previous {
                                    pending.set(None);
                                    return;
                                }
                                if scroll.bounds() != viewport {
                                    return;
                                }
                                pending.set(None);
                                scroll.set_offset(gpui_kit::point(previous.x, desired));
                                window.refresh();
                            });
                        })
                        .rounded(px(layout.px(13.6)))
                        .border_1()
                        .border_color(cx.theme().input)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(layout.px(9.6)))
                                .child(crate::visual::icon("shield").size(px(layout.px(19.))))
                                .child(
                                    Label::new("本次外发预览（仅有效证据）")
                                        .id("answer-preview-heading")
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .when(show_scroll_hint, |el| {
                                    el.child(
                                        div().flex_1().min_w_0().flex().justify_end().child(
                                            Label::new("向下滚动")
                                                .id("answer-preview-scroll-hint")
                                                .text_color(cx.theme().muted_foreground)
                                                .text_size(px(layout.px(13.))),
                                        ),
                                    )
                                }),
                        )
                        .child(
                            Label::new(format!(
                                "目标：{} · 模型：{} · 日期：{} · {} 条引用",
                                preview.endpoint,
                                preview.model,
                                preview.scope.as_of,
                                preview.evidence.len()
                            ))
                            .id("answer-preview-target")
                            .whitespace_normal()
                            .text_color(cx.theme().muted_foreground)
                            .text_size(px(layout.px(13.12))),
                        )
                        .child(
                            Label::new(format!("问题及选中历史：\n{}", preview.scope.query))
                                .id("answer-preview-query")
                                .whitespace_normal(),
                        )
                        .children(sources.enumerate().map(|(idx, source)| {
                            div()
                                .border_l(px(layout.px(3.)))
                                .border_color(cx.theme().accent_foreground)
                                .bg(cx.theme().sidebar)
                                .px(px(layout.px(12.8)))
                                .py(px(layout.px(7.2)))
                                .child(
                                    Label::new(source)
                                        .id(format!("answer-preview-evidence-{}", idx + 1))
                                        .text_size(px(layout.px(13.76)))
                                        .whitespace_normal(),
                                )
                        }))
                        .child(
                            Label::new(
                                "还将发送生成协议提示和模型参数；凭据仅由配置的环境变量读取。",
                            )
                            .id("answer-preview-protocol")
                            .whitespace_normal()
                            .text_color(cx.theme().muted_foreground)
                            .text_size(px(layout.px(13.12))),
                        )
                        .child(
                            Checkbox::new("ask-consent")
                                .with_size(Size::Large)
                                .label("我同意仅发送上述本次预览内容")
                                .checked(self.ask_consent)
                                .on_click(cx.listener(|view, checked, _, cx| {
                                    view.ask_consent = *checked;
                                    cx.notify();
                                }))
                                .reveal_in(&answer_reveal),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    Button::new("dismiss-preview")
                                        .h(px(layout.px(36.)))
                                        .label("取消预览（不发送）")
                                        .on_click(cx.listener(|view, _, window, cx| {
                                            view.ask_consent = false;
                                            view.chat_ui.pending_preview_reveal.set(None);
                                            view.presenter.answer_preview = None;
                                            view.chat_ui.prepare_preview_focus.focus(window, cx);
                                            cx.notify();
                                        }))
                                        .reveal_in(&answer_reveal),
                                )
                                .child(
                                    Button::new("ask")
                                        .h(px(layout.px(36.)))
                                        .primary()
                                        .label("确认并生成草稿")
                                        .disabled(!self.ask_consent)
                                        .on_click(cx.listener(|view, _, _, cx| view.ask(cx)))
                                        .reveal_in(&answer_reveal),
                                ),
                        ),
                )
            });

        let mut source_rows = div().flex().flex_col();
        let answer_status = if let Some(outcome) = &self.presenter.answer_outcome {
            let origin = ReaderOrigin::Answer(self.presenter.last_answer_request);
            for (index, evidence) in outcome.retrieved_evidence.iter().enumerate() {
                let block = evidence.block_id;
                let version = evidence.version_id;
                let focus = self.chat_ui.answer_focus.get(index).cloned();
                let accessible_label =
                    format!("[{}] {} · 核验原文", evidence.evidence_id, evidence.title);
                let description = format!("{accessible_label}；版本 {version}");
                let button = Button::new(("answer-source", index))
                    .ghost()
                    .w_full()
                    .max_w_full()
                    .h(px(layout.px(46.266)))
                    .pl(px(layout.px(4.8)))
                    .pr(px(layout.px(1.92)))
                    .accessibility_label(accessible_label)
                    // A full-width child uses the same citation-row layout
                    // as search results instead of Button's centered label.
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(layout.px(12.)))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .min_w(px(layout.px(24.8)))
                                    .h(px(layout.px(24.8)))
                                    .px(px(layout.px(4.48)))
                                    .mr(px(layout.px(2.88)))
                                    .flex()
                                    .justify_center()
                                    .items_center()
                                    .rounded(px(layout.px(5.76)))
                                    .bg(cx.theme().accent)
                                    .text_color(cx.theme().accent_foreground)
                                    .text_size(px(layout.px(12.8)))
                                    .font_weight(FontWeight(650.))
                                    .child(evidence.evidence_id.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(layout.px(14.8)))
                                    .line_height(px(layout.px(22.2)))
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(evidence.title.clone()),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(layout.px(13.)))
                                    .text_color(cx.theme().muted_foreground)
                                    .child("核验原文"),
                            )
                            .child(
                                crate::visual::icon("right")
                                    .size(px(layout.px(16.)))
                                    .text_color(cx.theme().muted_foreground),
                            ),
                    )
                    .when_some(focus.clone(), |btn, handle| btn.track_focus(&handle))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.open_citation(origin, (block, version), focus.clone(), window, cx);
                    }));
                source_rows = source_rows.child(
                    div()
                        .flex()
                        .flex_col()
                        .pb(px(layout.px(6.)))
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(described_button(button, description).reveal_in(&answer_reveal))
                        .child(
                            Label::new(format!("版本 {}", evidence.version_id))
                                .id(("answer-version", index))
                                .text_color(cx.theme().muted_foreground)
                                .text_size(px(layout.px(13.)))
                                .whitespace_normal(),
                        ),
                );
            }
            if outcome.invalid_citations.is_empty() {
                "下列引用由本地检索独立获得；引用存在不代表法律结论正确。".to_owned()
            } else {
                format!(
                    "已移除未核验引用：{}。下列引用由本地检索独立获得，法律结论仍需人工核验。",
                    outcome.invalid_citations.join(", ")
                )
            }
        } else {
            match self.presenter.answer_interruption {
                Some(AnswerInterruption::Stopped) => "生成已停止。未完成片段及其引文尚未核验，不作为法律回答；可重新预览、确认后重试。",
                Some(AnswerInterruption::Failed) => "本次生成失败，未完成片段及其引文尚未核验，不作为法律回答；本地检索仍可用，可重新预览、确认后重试。",
                None if self.presenter.answer_streaming => "正在生成未核验草稿，仅在完成后核对引文及来源。",
                None => "未完成草稿尚未核验，本地检索仍可用。",
            }.to_owned()
        };
        let answer_heading = match self.presenter.answer_interruption {
            Some(AnswerInterruption::Stopped) => "生成已停止",
            Some(AnswerInterruption::Failed) => "生成失败",
            None if self.presenter.answer_streaming => "正在生成草稿",
            None => "模型草稿 · 需人工核验",
        };
        let answer_panel = if !self.presenter.answer_draft.is_empty()
            || self.presenter.answer_outcome.is_some()
            || self.presenter.answer_streaming
            || self.presenter.answer_interruption.is_some()
        {
            // Stopping is a deliberate action, not an error. Failed streams
            // and unverified citations retain a distinct warning treatment.
            let warning = matches!(
                self.presenter.answer_interruption,
                Some(AnswerInterruption::Failed)
            ) || self
                .presenter
                .answer_outcome
                .as_ref()
                .is_some_and(|o| !o.invalid_citations.is_empty());
            let contrast = self.settings_ui.ui.high_contrast;
            let colors = crate::visual::palette(cx.theme().mode.is_dark(), contrast);
            let tone = if warning {
                cx.theme().danger
            } else {
                cx.theme().accent_foreground
            };
            div()
                .flex()
                .flex_col()
                .gap(px(layout.px(16.)))
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(layout.px(10.4)))
                        .rounded(px(layout.px(10.4)))
                        .px(px(layout.px(17.92)))
                        .py(px(layout.px(16.)))
                        .bg(cx.theme().accent)
                        .when(warning, |el| el.bg(gpui_kit::rgb(colors.error_surface)))
                        .when(warning && contrast, |el| el.border_2().border_color(tone))
                        .child(
                            div().flex_shrink_0().mt(px(layout.px(3.04))).child(
                                crate::visual::icon("info")
                                    .size(px(layout.px(16.96)))
                                    .text_color(tone),
                            ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(layout.px(3.52)))
                                .child(
                                    crate::reader_text::label(
                                        "answer-heading",
                                        answer_heading,
                                        &self.conversation_selection_focus,
                                        800_000,
                                    )
                                    .text_color(tone)
                                    .text_size(px(layout.px(14.4)))
                                    .line_height(px(layout.px(24.48)))
                                    .font_weight(FontWeight::BOLD),
                                )
                                .child(
                                    crate::reader_text::label(
                                        "answer-status",
                                        answer_status,
                                        &self.conversation_selection_focus,
                                        800_001,
                                    )
                                    .text_color(tone)
                                    .text_size(px(layout.px(14.4)))
                                    .line_height(px(layout.px(24.48)))
                                    .whitespace_normal(),
                                ),
                        ),
                )
                .when(self.presenter.answer_streaming, |el| {
                    el.child(
                        Button::new("stop-answer")
                            .label("停止生成")
                            .on_click(cx.listener(|view, _, _, cx| view.stop_answer(cx))),
                    )
                })
                // The fragment may span many screens. Keep the recovery row
                // next to the warning, before that still-unverified text.
                .when_some(
                    if recovering_answer {
                        prepare_panel.take()
                    } else {
                        None
                    },
                    |el, actions| el.child(actions),
                )
                .when(!self.presenter.answer_draft.is_empty(), |el| {
                    el.child(
                        crate::reader_text::label(
                            "answer-draft-text",
                            self.presenter.answer_draft.clone(),
                            &self.conversation_selection_focus,
                            800_002,
                        )
                        .text_size(px(layout.px(16.)))
                        .line_height(px(layout.px(28.)))
                        .whitespace_normal(),
                    )
                })
                .when(self.presenter.answer_outcome.is_some(), |el| {
                    el.child(
                        Label::new("已核对的本地引用")
                            .id("answer-sources-title")
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(source_rows)
                    .child(
                        Button::new("copy-verified-answer")
                            .ghost()
                            .icon(crate::visual::icon("copy"))
                            .label("复制回答及引用")
                            .disabled(self.presenter.answer_streaming || self.global_busy)
                            .on_click(cx.listener(|view, _, _, cx| {
                                if view.presenter.answer_streaming || view.global_busy {
                                    return;
                                }
                                if let Some(text) = view
                                    .presenter
                                    .answer_outcome
                                    .as_ref()
                                    .and_then(copyable_answer)
                                {
                                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                        text,
                                    ));
                                    // GPUI dispatches to the system but returns no receipt. Do
                                    // not read the private clipboard back or promise OS success.
                                    view.chat_feedback_seen.clear();
                                    "已请求复制回答及引用".clone_into(&mut view.presenter.status);
                                    cx.notify();
                                }
                            })),
                    )
                })
        } else {
            div()
        };

        let embedding_summary = match (
            self.presenter.embedding_pack.as_deref(),
            self.presenter.embedding_identity.as_deref(),
        ) {
            (Some(pack), Some(identity)) => format!("当前嵌入模型：{identity}（模型包：{pack}）"),
            (None, Some(identity)) => format!("当前嵌入模型：{identity}"),
            (_, None) => "打开工作区以加载嵌入模型。".to_owned(),
        };
        // Keep complete identity and active package path available even when
        // a pending rebuild needs its own concise, prominent explanation.
        let needs_embedding_rebuild = self.presenter.embedding_needs_rebuild;
        let embedding_model_name = self
            .presenter
            .embedding_identity
            .as_deref()
            .map(|identity| identity.split_once('@').map_or(identity, |(name, _)| name));

        let page_id = if self.settings_open {
            if layout.settings_scroll_page {
                "settings-scroll"
            } else {
                "settings-page"
            }
        } else {
            "desktop-main-scroll"
        };
        let header = if self.settings_open {
            let height = if layout.settings_compact { 48. } else { 65. };
            div()
                .flex()
                .items_center()
                .w_full()
                .h(px(layout.px(height)))
                .flex_shrink_0()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .flex()
                        .h_full()
                        .items_center()
                        .pl(px(layout.px(if layout.settings_compact {
                            11.2
                        } else {
                            17.6
                        })))
                        .when(layout.settings_compact, |el| el.w(px(layout.px(132.))))
                        .when(!layout.settings_compact, |el| {
                            el.w(px(layout.rail_width))
                                .bg(cx.theme().sidebar)
                                .border_r_1()
                                .border_color(cx.theme().border)
                        })
                        .child(
                            div().flex().items_center().gap_1().child(
                                Button::new("switch-page")
                                    .ghost()
                                    .accessibility_label("返回对话")
                                    .px(px(layout.px(8.)))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(layout.px(11.2)))
                                            .child(
                                                crate::visual::icon("back")
                                                    .size(px(layout.px(20.))),
                                            )
                                            .child(
                                                Label::new("返回对话")
                                                    .text_size(px(layout.px(15.36))),
                                            ),
                                    )
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.switch_page(false, window, cx)
                                    }))
                                    .reveal_in(&page_reveal),
                            ),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .px(px(layout.px(if layout.settings_compact {
                            16.
                        } else {
                            28.
                        })))
                        .when(layout.settings_compact, |el| {
                            el.ml(px(layout.px(5.)))
                                .border_l_1()
                                .border_color(cx.theme().border)
                        })
                        .child(
                            Label::new("设置")
                                .text_size(px(layout.px(17.6)))
                                .line_height(px(layout.px(28.)))
                                .font_weight(FontWeight::BOLD),
                        ),
                )
        } else {
            div()
        };
        let settings_scroll = self.settings_scroll_handle(cx);
        let page = div()
            .when(self.settings_open, |el| {
                let tracker = self.settings_focus_reveal.clone();
                el.on_children_prepainted(move |_, window, cx| {
                    // Observe also the fixed navigation and footer so returning
                    // from them to the same scroll target is new focus.
                    tracker.observe(window, cx);
                })
            })
            .when(!self.settings_open, |el| {
                let tracker = self.chat_ui.answer_focus_reveal.clone();
                let reader_tracker = self.chat_ui.reader_focus_reveal.clone();
                let rail_tracker = self.rail_focus_reveal.clone();
                el.on_children_prepainted(move |_, window, cx| {
                    // Each conversation tracks its own focus, including the
                    // composer, retrieval results and reader outside the targets.
                    // A later return to an answer row is thus a new focus.
                    tracker.observe(window, cx);
                    reader_tracker.observe(window, cx);
                    rail_tracker.observe(window, cx);
                })
            })
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .id(page_id)
            .capture_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                // Keyboard traversal, even when an IME owns the key, must not
                // compete with an outstanding automatic conversation scroll.
                if matches!(
                    event.keystroke.key.as_str(),
                    "tab" | "f6" | "pageup" | "pagedown"
                ) {
                    view.chat_ui.search_turn_reveal.set(None);
                }
                if !view.settings_open
                    && view.rail_visible
                    && !view.session_find.read(cx).is_composing()
                {
                    let key = &event.keystroke;
                    if key.key == "f6" {
                        view.session_find
                            .read(cx)
                            .focus_handle(cx)
                            .focus(window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                }
                let query = view.chat_ui.query_input.clone();
                if !view.settings_open && query_enter(&query, event, window, cx) {
                    view.search(window, cx);
                }
            }))
            .on_key_down(cx.listener(Self::navigation_key))
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .when(self.settings_open && layout.settings_scroll_page, |el| {
                el.track_scroll(settings_scroll).overflow_y_scroll()
            })
            .when(!self.settings_open || !layout.settings_scroll_page, |el| {
                el.overflow_hidden()
            })
            .when(self.settings_open, |el| el.child(header));

        if self.settings_open {
            let workspace = div()
                .flex()
                .flex_col()
                .gap_3()
                .pt(px(layout.px(if compact {
                    0.
                } else if self.presenter.saved_workspace_failure.is_some() {
                    12.
                } else {
                    32.
                })))
                .when_some(
                    self.presenter.saved_workspace_failure.as_ref(),
                    |el, detail| {
                        let danger = cx.theme().danger;
                        let wash = if cx.theme().mode.is_dark() {
                            0x0044_2a26
                        } else {
                            0x00ff_f1ed
                        };
                        el.child(
                            div()
                                .flex()
                                .items_start()
                                .gap(px(layout.px(10.4)))
                                .px(px(layout.px(17.92)))
                                .py(px(layout.px(16.)))
                                .mb(px(layout.px(22.)))
                                .rounded(px(layout.px(10.4)))
                                .bg(gpui_kit::rgb(wash))
                                .when(self.settings_ui.ui.high_contrast, |el| {
                                    el.border_2().border_color(danger)
                                })
                                .text_color(danger)
                                .child(crate::visual::icon("info").size(px(layout.px(16.))))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(layout.px(3.5)))
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            Label::new("上次的工作区无法打开")
                                                .id("saved-workspace-failure-title")
                                                .text_size(px(layout.px(14.4)))
                                                .line_height(px(layout.px(24.48)))
                                                .text_color(danger)
                                                .font_weight(FontWeight::SEMIBOLD),
                                        )
                                        .child(
                                            Label::new(detail.clone())
                                                .id("saved-workspace-failure-detail")
                                                .text_size(px(layout.px(14.4)))
                                                .line_height(px(layout.px(24.48)))
                                                .text_color(danger),
                                        ),
                                ),
                        )
                    },
                )
                .child(caption("工作区目录"))
                .when(!compact, |el| {
                    el.child(hint("打开成功后记住位置。下次启动时自动尝试打开。"))
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .when(compact, |el| el.flex_col())
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .when(compact, |el| el.flex_none().w_full())
                                .child(
                                    form_input(&self.workspace_input)
                                        .id("workspace-input")
                                        .accessibility_id("workspace-input")
                                        .aria_label("工作区目录"),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .flex_shrink_0()
                                .when(compact, |el| el.w_full().flex_wrap().justify_center())
                                .child(
                                    Button::new("pick-workspace")
                                        .label("选择文件夹…")
                                        .on_click(cx.listener(|view, _, window, cx| {
                                            view.pick_path(PathPicker::Workspace, window, cx);
                                        }))
                                        .reveal_in(&reveal),
                                )
                                .child(
                                    Button::new("open")
                                        .primary()
                                        .label("打开工作区")
                                        .on_click(
                                            cx.listener(|view, _, _, cx| view.open_workspace(cx)),
                                        )
                                        .reveal_in(&reveal),
                                ),
                        )
                        // Bring the open action on screen before a UIA click.
                        // Individual button targets still handle keyboard focus.
                        .reveal_in(&reveal),
                )
                .when(!compact, |el| {
                    el.child(
                        div()
                            .pb(px(layout.px(34.)))
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .child(hint(if self.workspace_path.is_some() {
                                "当前工作区已打开"
                            } else {
                                "尚未打开工作区"
                            })),
                    )
                })
                .child(
                    div()
                        .when(!compact, |el| el.pt(px(layout.px(9.))))
                        .child(caption("导入文件")),
                )
                .when(!compact, |el| {
                    el.child(hint(
                        "支持本地 Markdown 和文本文件。索引完成后可在对话中检索。",
                    ))
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .when(compact, |el| el.flex_col())
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .when(compact, |el| el.flex_none().w_full())
                                .child(
                                    form_input(&self.import_input)
                                        .id("import-input")
                                        .accessibility_id("import-input")
                                        .aria_label("导入文件")
                                        .reveal_in(&reveal),
                                ),
                        )
                        .child(
                            // Keep a compact input on its own line, but wrap
                            // its related actions together rather than making
                            // focus travel through three full stacked rows at 200%.
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .flex_shrink_0()
                                .when(compact, |el| el.w_full().flex_wrap().justify_center())
                                .child(
                                    Button::new("pick-import")
                                        .label("选择文件…")
                                        .on_click(cx.listener(|view, _, window, cx| {
                                            view.pick_path(PathPicker::Import, window, cx);
                                        }))
                                        .reveal_in(&reveal),
                                )
                                .child(
                                    Button::new("import")
                                        .label("导入并索引")
                                        .on_click(
                                            cx.listener(|view, _, _, cx| view.import_document(cx)),
                                        )
                                        .reveal_in(&reveal),
                                )
                                .child(
                                    Button::new("rebuild")
                                        .label("重建索引")
                                        .on_click(
                                            cx.listener(|view, _, _, cx| view.rebuild_index(cx)),
                                        )
                                        .reveal_in(&reveal),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .pt(px(layout.px(if compact { 12. } else { 26. })))
                        .gap(px(layout.px(10.)))
                        .child(caption("元数据筛选（可选）"))
                        .child(
                            div()
                                .when(!compact, |el| el.pb(px(layout.px(22.))))
                                .child(hint("所有已填写条件同时生效。留空表示不限制。")),
                        )
                        .child(
                            pair()
                                .child(stack(field(
                                    "法域",
                                    &self.jurisdiction_input,
                                    "filter-jurisdiction",
                                )))
                                .child(stack(field(
                                    "来源",
                                    &self.source_id_input,
                                    "filter-source",
                                ))),
                        )
                        .child(
                            pair()
                                .child(stack(field(
                                    "包含标签",
                                    &self.include_tags_input,
                                    "filter-include-tags",
                                )))
                                .child(stack(field(
                                    "排除标签",
                                    &self.exclude_tags_input,
                                    "filter-exclude-tags",
                                ))),
                        )
                        .child(
                            div().flex().child(
                                Button::new("clear-filters")
                                    .ghost()
                                    .label("清除筛选")
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.clear_search_filters(window, cx)
                                    }))
                                    .reveal_in(&reveal),
                            ),
                        ),
                )
                .when(self.presenter.selected_block.is_some(), |el| {
                    el.child(Label::new("当前引用笔记")).child(note_panel)
                });
            let models = div().flex().flex_col().gap_3()
                .pt(px(layout.px(if compact { 0. } else { 32. })))
                .child(caption("本地嵌入模型").text_size(px(layout.px(16.))).line_height(px(layout.px(20.))))
                .when(needs_embedding_rebuild, |el| {
                    el.when_some(embedding_model_name, |el, name| {
                        el.child(Label::new(format!("当前模型：{name}"))
                            .id("embedding-rebuild-model-name")
                            .text_size(px(layout.px(13.12)))
                            .text_color(cx.theme().muted_foreground))
                    })
                })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(layout.px(if compact {4.} else {13.})))
                    .child(hint(
                        "嵌入模型包（可选本地目录）。留空则使用默认模型包或 LAWKB_EMBEDDING_PACK 指定目录。",
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                        .when(compact, |el| el.flex_col())
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .when(compact, |el| el.flex_none().w_full())
                                    .child(
                                        form_input(&self.embedding_pack_input)
                                            .id("embedding-pack-input")
                                            .accessibility_id("embedding-pack-input")
                                            .aria_label("本地嵌入模型包目录").reveal_in(&reveal),
                                    ),
                            )
                            .child(
                                Button::new("pick-embedding-pack")
                                    .label("选择文件夹…")
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.pick_path(PathPicker::EmbeddingPack, window, cx);
                                    })).reveal_in(&reveal),
                            ),
                    )
                    .when(!needs_embedding_rebuild, |el| {
                        el.child(Label::new(embedding_summary.clone())
                            .id("embedding-active-details")
                            .text_color(cx.theme().muted_foreground))
                    }),
            )

                .child(div().flex().pb(px(layout.px(if needs_embedding_rebuild { 0. } else { 15. }))).child(Button::new("apply-local-model").label("应用本地模型到当前工作区").disabled(self.workspace_path.is_none()).on_click(cx.listener(|view,_,_,cx|view.apply_local_model(cx))).reveal_in(&reveal)))
                .when(needs_embedding_rebuild, |el| {
                    let contrast = self.settings_ui.ui.high_contrast;
                    let colors = crate::visual::palette(cx.theme().mode.is_dark(), contrast);
                    let tone: gpui_kit::Hsla = gpui_kit::rgb(colors.accent).into();
                    el.child(
                        div()
                            .id("embedding-rebuild-card")
                            .test_support()
                            .flex()
                            .items_start()
                            .w_full()
                            .min_w_0()
                            .gap(px(layout.px(11.)))
                            .rounded(px(layout.px(10.)))
                            .p(px(layout.px(18.)))
                            .bg(gpui_kit::rgb(colors.cover))
                            .when(contrast, |el| el.border_2().border_color(tone))
                            .child(div().flex_shrink_0().mt(px(layout.px(2.)))
                                .child(crate::visual::icon("info").size(px(layout.px(17.)))
                                    .text_color(tone)))
                            .child(div().flex_1().min_w_0().flex().flex_col()
                                .gap(px(layout.px(7.)))
                                .child(Label::new("需要重建索引")
                                    .id("embedding-rebuild-heading")
                                    .text_size(px(layout.px(14.)))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tone))
                                .child(Label::new("重建完成前无法用新模型做语义检索，仍可使用词法检索。")
                                    .id("embedding-rebuild-detail")
                                    .text_size(px(layout.px(14.)))
                                    .text_color(tone))),
                    )
                    .child(div().flex().child(
                        Button::new("embedding-rebuild-navigation")
                            .track_focus(&self.embedding_rebuild_focus)
                            .label("前往索引与备份")
                            .h(px(layout.px(36.)))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.open_embedding_rebuild_settings(window, cx);
                            }))
                            .reveal_in(&reveal),
                    ))
                    // Retain the precise identity and applied path separately
                    // below the recovery action, rather than bury the warning
                    // at the end of several lines of technical coordinates.
                    .child(Label::new(embedding_summary.clone())
                        .id("embedding-active-details")
                        .text_color(cx.theme().muted_foreground))
                    .child(div().h(px(layout.px(3.))))
                })
                .child(ask_panel);
            let index = div()
                .flex()
                .flex_col()
                .gap_3()
                .pt(px(layout.px(if compact { 0. } else { 32. })))
                .child(maintenance_panel)
                .child(
                    Button::new("rebuild-index-settings")
                        .label("重建索引")
                        .disabled(self.workspace_path.is_none())
                        .on_click(cx.listener(|view, _, _, cx| view.rebuild_index(cx)))
                        .reveal_in(&reveal),
                )
                .child(backup_panel);
            let selected = self.settings_ui.category;
            let content = match selected {
                Category::Appearance => self.appearance_panel(layout, cx).into_any_element(),
                Category::Workspace => workspace.into_any_element(),
                Category::Models => models.into_any_element(),
                Category::Index => index.into_any_element(),
                Category::Tuning => self.configuration_panel(layout, cx).into_any_element(),
                Category::Search => div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.tuning_panel(selected, layout, cx))
                    .child(self.limit_controls(cx))
                    .into_any_element(),
                _ => self.tuning_panel(selected, layout, cx).into_any_element(),
            };
            let detail = div()
                .flex()
                .flex_col()
                .w_full()
                .max_w(px(layout.settings_width))
                .mx_auto()
                .px(px(layout.settings_inset))
                .py(px(layout.px(if compact { 15. } else { 39. })))
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(layout.px(26.)))
                                .font_weight(FontWeight::BOLD)
                                .child(selected.label()),
                        )
                        .child(
                            Label::new(selected.description())
                                .text_size(px(layout.px(14.56)))
                                .text_color(cx.theme().muted_foreground),
                        ),
                )
                .child(content)
                .when(self.presenter.answer_streaming, |el| {
                    el.child(
                        Button::new("stop-answer-settings")
                            .label("停止生成")
                            .on_click(cx.listener(|view, _, _, cx| view.stop_answer(cx)))
                            .reveal_in(&reveal),
                    )
                });
            // Reserve the same footer slot for dirty/saved, validation and worker messages.
            // The full text is available to assistive technology and via hover, even in a narrow window.
            let state_text = self
                .settings_ui
                .notice
                .clone()
                .or_else(|| {
                    self.presenter
                        .error
                        .as_deref()
                        .map(crate::presenter::localized_error)
                })
                .or_else(|| self.global_busy.then(|| self.presenter.localized_status()))
                .unwrap_or_else(|| {
                    if settings_dirty {
                        "有未保存的更改"
                    } else {
                        "全部已保存"
                    }
                    .into()
                });
            let confirming = self.settings_ui.confirm_reset;
            let can_undo = selected != Category::Appearance
                && self
                    .settings_ui
                    .tuning
                    .as_ref()
                    .is_some_and(|form| form.file.can_undo());
            let state_text = if confirming {
                "仅还原调优，未保存的调优草稿将丢失。".to_owned()
            } else {
                state_text
            };
            let footer = div()
                .w_full()
                .flex_shrink_0()
                .border_t_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().background)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap(px(layout.px(if compact { 6.4 } else { 9.6 })))
                        .max_w(px(layout.settings_width))
                        .w_full()
                        .mx_auto()
                        .px(px(layout.settings_inset))
                        .py(px(layout.px(if compact { 10. } else { 16. })))
                        .child(
                            Button::new("reset-all-tuning")
                                .track_focus(&self.reset_focus)
                                .ghost()
                                .text_color(cx.theme().accent_foreground)
                                .icon(crate::visual::icon("undo"))
                                .h(px(layout.px(38.4)))
                                .label(if confirming {
                                    "取消还原"
                                } else {
                                    "还原全部调优预设"
                                })
                                .disabled(
                                    selected == Category::Appearance
                                        || self.settings_ui.tuning.is_none(),
                                )
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.settings_ui.confirm_reset =
                                        !view.settings_ui.confirm_reset;
                                    view.reset_focus.focus(window, cx);
                                    cx.notify();
                                }))
                                .reveal_in(&page_reveal),
                        )
                        .child(
                            div()
                                .id("settings-state")
                                .accessibility_id("settings-state")
                                .flex_1()
                                .min_w_0()
                                .h(px(layout.px(38.4)))
                                .flex()
                                .flex_col()
                                .justify_center()
                                .overflow_hidden()
                                .when(layout.field_stacked, |el| el.flex_none().w_full())
                                .tooltip({
                                    let full = state_text.clone();
                                    move |window, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(full.clone())
                                            .build(window, cx)
                                    }
                                })
                                .child(
                                    LiveRegion::new("settings-notice", state_text)
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .w_full()
                                        .truncate(),
                                ),
                        )
                        .when(confirming, |bar| {
                            bar.child(
                                Button::new("confirm-reset-tuning")
                                    .label("确认还原全部调优")
                                    .h(px(layout.px(38.4)))
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.reset_tuning(window, cx);
                                        view.reset_focus.focus(window, cx);
                                    }))
                                    .reveal_in(&page_reveal),
                            )
                        })
                        .when(!confirming, |bar| {
                            bar.when(can_undo, |bar| {
                                bar.child(
                                    Button::new("undo-tuning")
                                        .label("撤销还原")
                                        .h(px(layout.px(38.4)))
                                        .on_click(cx.listener(|view, _, window, cx| {
                                            view.undo_tuning(window, cx);
                                            view.reset_focus.focus(window, cx);
                                        }))
                                        .reveal_in(&page_reveal),
                                )
                            })
                            .child(
                                Button::new("discard-settings")
                                    .with_size(Size::Medium)
                                    .w(px(layout.px(68.)))
                                    .h(px(layout.px(38.4)))
                                    .text_size(px(layout.px(14.)))
                                    .label("取消")
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.discard_settings(window, cx);
                                        cx.notify();
                                    }))
                                    .reveal_in(&page_reveal),
                            )
                            .child(
                                Button::new("save-settings")
                                    .with_size(Size::Medium)
                                    .w(px(layout.px(96.)))
                                    .h(px(layout.px(38.4)))
                                    .text_size(px(layout.px(14.)))
                                    .disabled(
                                        !settings_dirty
                                            || self.tuning_preview.is_some()
                                            || (self.settings_ui.category == Category::Tuning
                                                && self.settings_ui.tuning.is_none()),
                                    )
                                    .primary()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .label("保存更改")
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.save_settings(window, cx)
                                    }))
                                    .reveal_in(&page_reveal),
                            )
                        }),
                );
            if layout.settings_scroll_page {
                return page.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_shrink_0()
                        .min_w_0()
                        .child(self.settings_navigation(layout, cx))
                        .child(detail)
                        .child(footer),
                );
            }
            return page.child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .when(compact, |el| el.flex_col())
                    .child(self.settings_navigation(layout, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .id("settings-scroll")
                                    .track_scroll(settings_scroll)
                                    .overflow_y_scroll()
                                    .child(detail),
                            )
                            .child(footer),
                    ),
            );
        }
        // A narrow overlay must not change the user's wide-window preference.
        let wide = layout.rail_docked;
        if wide {
            self.rail_visible = false;
        }
        let rail_open = if wide {
            !self.rail_collapsed
        } else {
            self.rail_visible
        };
        let mut layout = layout;
        layout.rail_docked = wide && rail_open;
        if !wide {
            layout.rail_width = layout.px(304.).min(f32::from(viewport.width));
        }
        let reader_open = self.chat_ui.reader_visible;
        layout.reader_docked = layout.can_dock_reader(f32::from(viewport.width));
        let reveal = self.chat_ui.reader_transition.sample(
            reader_open,
            layout.reader_docked && !cx.reduce_motion(),
            std::time::Instant::now(),
        );
        if self.chat_ui.reader_transition.last.is_some() {
            window.request_animation_frame();
        }
        if !layout.reader_docked {
            layout.reader_width = layout.px(384.).min(f32::from(viewport.width));
        }
        let paper =
            crate::visual::palette(cx.theme().mode.is_dark(), self.settings_ui.ui.high_contrast)
                .paper;
        let header_height = layout.px(64.);
        let col_width = layout.conversation_width(f32::from(viewport.width), reader_open);
        let header = div()
            .h(px(header_height))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .px(px(layout.px(22.)))
            .border_b_1()
            .border_color(cx.theme().border)
            .when(!rail_open, |el| {
                el.child(
                    Button::new("show-chat-rail")
                        .ghost()
                        .icon(crate::visual::icon("panel"))
                        .accessibility_label("展开会话栏")
                        .on_click(cx.listener(move |view, _, window, cx| {
                            if wide {
                                view.rail_collapsed = false;
                            } else {
                                view.rail_visible = true;
                            }
                            view.session_find
                                .read(cx)
                                .focus_handle(cx)
                                .focus(window, cx);
                            cx.notify();
                        })),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(
                        self.chats
                            .visible("")
                            .find(|session| {
                                session.id == self.chats.active() && !self.first_session()
                            })
                            .map(|session| session.title.clone())
                            .unwrap_or_else(|| "新对话".to_owned()),
                    ),
            )
            .when(self.presenter.selected_block.is_some(), |el| {
                el.child(
                    Button::new("show-authoritative-reader")
                        .track_focus(&self.reader_opener)
                        .ghost()
                        .label("法条原文")
                        .icon(crate::visual::icon("book"))
                        .on_click(cx.listener(|view, _, window, cx| {
                            // The source control is a true toggle, like #sourceToggle
                            // in the approved prototype. Keep the original focus return.
                            if view.chat_ui.reader_visible {
                                view.close_reader(window, cx);
                            } else {
                                view.chat_ui.citation_focus = Some(view.reader_opener.clone());
                                view.chat_ui
                                    .reader_scroll
                                    .set_offset(gpui_kit::point(px(0.), px(0.)));
                                view.chat_ui.reader_visible = true;
                                view.chat_ui.reader_focus.focus(window, cx);
                                cx.notify();
                            }
                        })),
                )
            })
            .when(!rail_open, |el| {
                el.child(
                    Button::new("switch-page")
                        .ghost()
                        .label("设置")
                        .icon(crate::visual::icon("gear"))
                        .on_click(
                            cx.listener(|view, _, window, cx| view.switch_page(true, window, cx)),
                        ),
                )
            });

        let count = self.chats.active_questions().len();
        let last = count.saturating_sub(1);
        let viewport_height = self.chat_ui.chat_viewport_height.clone();
        let intent = self.chat_ui.search_turn_reveal.clone();
        let focus_owner = self.chat_ui.search_reveal_focus.clone();
        let scroll = self.chat_ui.chat_scroll.clone();
        let request = self.presenter.last_search_request;
        let margin = px(layout.px(if last == 0 { 32. } else { 8. }));
        let animate_search_scroll = !cx.reduce_motion();
        // Keep only enough trailing space for a short latest turn to reach the
        // top. Long answers retain their natural height and remain scrollable.
        let current_turn = div()
            .flex()
            .flex_col()
            .gap_3()
            .when(last > 0, |el| {
                el.min_h((viewport_height.get() - margin - px(layout.px(24.))).max(px(0.)))
            })
            .on_children_prepainted(move |children, window, _| {
                let Some(phase) = intent.get() else { return };
                if !matches!(phase,
                    SearchTurnReveal::Ready(id, turn) | SearchTurnReveal::Moving(id, turn, _)
                        if id == request && turn == last)
                {
                    return;
                }
                let Some(question) = children.first() else {
                    return;
                };
                let viewport = scroll.bounds();
                if viewport.size.height <= px(0.) {
                    return;
                }
                let previous = scroll.offset();
                let y = (previous.y + viewport.top() + margin - question.top())
                    .clamp(-scroll.max_offset().y, px(0.));
                let scroll = scroll.clone();
                let intent = intent.clone();
                let focus_owner = focus_owner.clone();
                window.on_next_frame(move |window, cx| {
                    // A newer search/navigation action or a manual wheel/pointer
                    // scroll invalidates any already-queued frame.
                    if intent.get() != Some(phase) {
                        return;
                    }
                    if scroll.offset() != previous || *focus_owner.borrow() != window.focused(cx) {
                        intent.set(None);
                        return;
                    }
                    if scroll.bounds() != viewport {
                        window.refresh();
                        return;
                    }
                    let now = std::time::Instant::now();
                    if !animate_search_scroll
                        || (y == previous.y && matches!(phase, SearchTurnReveal::Ready(..)))
                    {
                        intent.set(None);
                        if y != previous.y {
                            scroll.set_offset(gpui_kit::point(previous.x, y));
                            #[cfg(feature = "driver")]
                            crate::startup_log(format!(
                                "search scroll {request} instant {}",
                                y.as_f32()
                            ));
                            window.refresh();
                        }
                        return;
                    }
                    let mut motion = match phase {
                        SearchTurnReveal::Ready(..) => SearchScrollMotion {
                            started: now,
                            from: previous.y,
                            target: y,
                            last: previous.y,
                            viewport,
                        },
                        SearchTurnReveal::Moving(_, _, motion) => {
                            if motion.last != previous.y {
                                intent.set(None);
                                return;
                            }
                            // A reflow invalidates the old geometry; restart
                            // from the actually displayed offset, not old bounds.
                            if motion.viewport != viewport
                                || (motion.target - y).as_f32().abs() > 1.
                            {
                                SearchScrollMotion {
                                    started: now,
                                    from: previous.y,
                                    target: y,
                                    last: previous.y,
                                    viewport,
                                }
                            } else {
                                motion
                            }
                        }
                        SearchTurnReveal::Waiting(..) => return,
                    };
                    let (position, done) = motion.sample(now);
                    let position = position.clamp(-scroll.max_offset().y, px(0.));
                    motion.last = position;
                    intent.set((!done).then_some(SearchTurnReveal::Moving(request, last, motion)));
                    scroll.set_offset(gpui_kit::point(previous.x, position));
                    #[cfg(feature = "driver")]
                    crate::startup_log(format!(
                        "search scroll {request} {} {} {}",
                        now.saturating_duration_since(motion.started).as_millis(),
                        position.as_f32(),
                        done
                    ));
                    window.refresh();
                });
            })
            .child(self.history_context_panel(
                last..count,
                true,
                layout,
                col_width,
                &result_reveal,
                cx,
            ))
            .when(self.presenter.answer_preview.is_some(), |el| {
                el.child(preview_panel)
            })
            .child(answer_panel)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .id("search-results-scroll")
                    .child(results),
            )
            .when_some(
                if self.presenter.search.is_some() && self.presenter.answer_preview.is_none() {
                    prepare_panel
                } else {
                    None
                },
                |el, actions| el.child(actions),
            );
        let calibration = self.presenter.calibration_notice;
        // The fixed header and composer leave only about 100 logical pixels
        // for onboarding at minimum height and 200% text scaling.
        let action_first =
            !self.workspace_has_index && f32::from(viewport.height) <= layout.px(390.);
        let conversation = div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(col_width))
            .mx_auto()
            .pt(px(layout.px(if action_first { 6. } else { 32. })))
            .pb(px(layout.px(24.)))
            .gap_3()
            .when(
                !self.workspace_has_index
                    || (self.chats.active_questions().is_empty()
                        && self.presenter.selected_block.is_none()
                        && self.presenter.error.is_none()),
                |el| {
                    el.child(self.library_start(
                        layout,
                        f32::from(viewport.width),
                        f32::from(viewport.height),
                        action_first,
                        cx,
                    ))
                },
            )
            .when_some(calibration, |el, notice| {
                el.child(
                    Label::new(notice)
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                )
            })
            .when_some(self.presenter.error.as_ref(), |el, error| {
                el.child(
                    div()
                        .p_2()
                        .rounded_md()
                        .border_1()
                        .border_color(cx.theme().danger)
                        .text_color(cx.theme().danger)
                        .child(crate::presenter::localized_error(error)),
                )
            })
            .when(last > 0, |el| {
                el.child(
                    div()
                        .mb(px(layout.px(24.) - 12.))
                        .child(self.history_context_panel(
                            0..last,
                            false,
                            layout,
                            col_width,
                            &result_reveal,
                            cx,
                        )),
                )
            })
            .child(current_turn);
        let send_enabled = can_submit_query(
            self.chat_ui.query_input.read(cx).text().slice(..).chars(),
            self.global_busy || self.same_query_pending(cx),
        );
        let send_palette =
            crate::visual::palette(cx.theme().mode.is_dark(), self.settings_ui.ui.high_contrast);
        // Match the prototype's 33rem-height / 42rem-width container queries.
        // Keep native multiline auto-growth on standard-height windows.
        let short_dock = f32::from(viewport.height) <= layout.px(528.);
        let narrow_dock = f32::from(viewport.width) <= layout.px(672.);
        // The frozen bottom toast overlaps the text editor in this short
        // responsive dock. Only an actual positive search has redundant
        // inline evidence; retain it as a compact, non-overlapping indicator.
        let compact_completion = short_dock
            .then(|| {
                self.chat_toast
                    .as_ref()
                    .and_then(|feedback| feedback.search)
            })
            .flatten()
            .filter(|search| Some(*search) == completed_search);
        let composer = div()
            .max_w(px(col_width))
            .w_full()
            .mx_auto()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(layout.px(10.4)))
            .pb(px(layout.px(if short_dock { 5.6 } else { 15.4 })))
            .child(
                div()
                    .id("compose-form")
                    .track_focus(&self.composer_scope)
                    .tab_stop(false)
                    .relative()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(layout.px(6.72)))
                    .px(px(layout.px(if short_dock { 12.8 } else { 16. })))
                    // The native text input carries its own inset above the first baseline.
                    .pt(px(layout.px(if short_dock { 8.32 } else { 10.4 })))
                    .pb(px(layout.px(if short_dock { 8.32 } else { 12. })))
                    .rounded(px(layout.px(16.)))
                    .border_1()
                    .border_color(cx.theme().input)
                    .bg(cx.theme().background)
                    // The editor retains its native caret and accessible role. A short
                    // noninteractive marker identifies input focus without surrounding
                    // the dock or adding a second indicator to its submit button.
                    .when(
                        self.chat_ui
                            .query_input
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window),
                        |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .top(px(0.))
                                    .left(px(layout.px(16.)))
                                    .w(px(layout.px(28.)))
                                    .h(px(layout.px(3.)))
                                    .rounded(px(layout.px(1.5)))
                                    .bg(gpui_kit::rgb(send_palette.ring)),
                            )
                        },
                    )
                    .child(
                        Textarea::new(&self.chat_ui.query_input)
                            .accessibility_id("query-input")
                            .aria_label("输入法律问题")
                            .when(short_dock, |input| input.h(px(layout.px(28.8))))
                            .appearance(false),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .text_color(cx.theme().accent_foreground)
                                    .child(crate::visual::icon("database"))
                                    .child(if self.workspace_path.is_none() {
                                        "尚未选择"
                                    } else {
                                        "本地知识库"
                                    }),
                            )
                            .child(div().flex_1().when_some(compact_completion, |el, search| {
                                el.min_w_0().flex().items_center().justify_end().child(
                                    div()
                                        .id("compact-search-complete")
                                        .test_support()
                                        .text_size(px(layout.px(12.)))
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        // A bare visual string avoids duplicating the
                                        // single semantic LiveRegion below.
                                        .child(format!("检索完成 · {} 条", search.count)),
                                )
                            }))
                            .when(!narrow_dock, |el| {
                                el.child(
                                    Label::new("Shift + Enter 换行")
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground),
                                )
                            })
                            .child(
                                Button::new("search")
                                    .primary()
                                    .icon(crate::visual::icon("up"))
                                    .accessibility_label("混合检索")
                                    .disabled(!send_enabled)
                                    .w(px(layout.px(36.16)))
                                    .h(px(layout.px(36.16)))
                                    .rounded(px(layout.px(18.08)))
                                    .when(!send_enabled, |el| {
                                        el.bg(gpui_kit::rgb(send_palette.selected))
                                            .border_color(gpui_kit::rgb(send_palette.selected))
                                            .text_color(gpui_kit::rgb(send_palette.accent))
                                    })
                                    .on_click(
                                        cx.listener(|view, _, window, cx| view.search(window, cx)),
                                    ),
                            ),
                    ),
            )
            .when(!short_dock, |el| {
                el.child(
                    div()
                        .text_center()
                        .text_size(px(layout.px(12.)))
                        .text_color(cx.theme().muted_foreground)
                        .child("答案和资料须核对权威原文。按 Enter 检索；输入法候选确认不发送。"),
                )
            });
        let chat = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .on_children_prepainted(move |children, window, _| {
                if let [_, scroll, _] = children.as_slice()
                    && viewport_height.replace(scroll.size.height) != scroll.size.height
                {
                    window.on_next_frame(|window, _| window.refresh());
                }
            })
            .child(header)
            .child(
                div()
                    .id("conversation-scroll")
                    .test_support()
                    .track_focus(&self.conversation_selection_focus)
                    .tab_stop(false)
                    .on_action(cx.listener(
                        |_, _: &gpui_kit::component::input::Copy, window, cx| {
                            if !crate::reader_text::copy_selection(window, cx) {
                                cx.propagate();
                            }
                        },
                    ))
                    .on_scroll(
                        cx.listener(|view, _, _, _| view.chat_ui.search_turn_reveal.set(None)),
                    )
                    .on_mouse_down(
                        gpui_kit::MouseButton::Left,
                        cx.listener(|view, _, _, _| {
                            view.chat_ui.search_turn_reveal.set(None);
                        }),
                    )
                    .flex_1()
                    .min_h_0()
                    .track_scroll(&self.chat_ui.chat_scroll)
                    .overflow_y_scroll()
                    .child(conversation),
            )
            .child(composer);
        let reader_paging = self.reader_paging().filter(|_| reviewing.is_none());
        // The first enabled paging button varies with the selected citation.
        let has_reader_position = reader_paging.is_some();
        let (has_prev, has_next) =
            reader_paging
                .as_ref()
                .map_or((false, false), |(_, _, prev, next)| {
                    (
                        prev.is_some() && !self.global_busy,
                        next.is_some() && !self.global_busy,
                    )
                });
        let reader_panel = div()
            .track_focus(&self.reader_scope)
            .tab_stop(false)
            .on_action(
                cx.listener(|_, _: &gpui_kit::component::input::Copy, window, cx| {
                    if !crate::reader_text::copy_selection(window, cx) {
                        cx.propagate();
                    }
                }),
            )
            .id("reader-panel")
            .flex()
            .flex_col()
            .h_full()
            .min_h_0()
            .w(px(layout.reader_width.min(f32::from(viewport.width))))
            .flex_shrink_0()
            .bg(gpui_kit::rgb(paper))
            .border_l_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .h(px(header_height))
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px(px(layout.px(22.)))
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        Label::new(if reviewing.is_some() && !unavailable {
                            "笔记复核"
                        } else {
                            "法条原文"
                        })
                        .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(div().flex_1())
                    .when_some(reader_paging, |el, (index, total, previous, next)| {
                        el.child(
                            Button::new("reader-previous")
                                .when(has_prev, |button| button.track_focus(&self.reader_first))
                                .ghost()
                                .icon(crate::visual::icon("left"))
                                .accessibility_label("上一条引用")
                                .disabled(previous.is_none() || self.global_busy)
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.page_reader(false, window, cx);
                                })),
                        )
                        .child(div().text_sm().child(LiveRegion::new(
                            "reader-position",
                            format!("{} / {}", index + 1, total),
                        )))
                        .child(
                            Button::new("reader-next")
                                .when(!has_prev && has_next, |button| {
                                    button.track_focus(&self.reader_first)
                                })
                                .ghost()
                                .icon(crate::visual::icon("right"))
                                .accessibility_label("下一条引用")
                                .disabled(next.is_none() || self.global_busy)
                                .on_click(cx.listener(|view, _, window, cx| {
                                    view.page_reader(true, window, cx);
                                })),
                        )
                    })
                    .child({
                        // The component 1.0.0 default ring is 50% opaque.
                        // Keep its native Button/accessibility/keyboard actions,
                        // but paint this control's outside ring at the design's
                        // full theme color when it is keyboard-focused.
                        let focus = if !has_prev && !has_next {
                            &self.reader_first
                        } else {
                            &self.reader_close_focus
                        };
                        let custom_ring = cx.theme().focus_ring
                            && focus.is_focused(window)
                            && window.last_input_was_keyboard();
                        div()
                            .relative()
                            .flex_none()
                            .child(
                                Button::new("close-reader")
                                    .track_focus(focus)
                                    .focus_ring(!custom_ring)
                                    .ghost()
                                    .icon(crate::visual::icon("close"))
                                    .accessibility_label("关闭原文")
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.close_reader(window, cx)
                                    })),
                            )
                            .when(custom_ring, |el| {
                                let outset = px(layout.px(-5.));
                                el.child(
                                    div()
                                        .flex_none()
                                        .absolute()
                                        .top(outset)
                                        .left(outset)
                                        .right(outset)
                                        .bottom(outset)
                                        .rounded(px(layout.px(13.)))
                                        .border(px(layout.px(3.)))
                                        .border_color(cx.theme().ring),
                                )
                            })
                    }),
            )
            .child(
                div()
                    .id("reader-scroll")
                    .accessibility_id("reader-scroll")
                    .role(gpui_kit::Role::Group)
                    .track_focus(&self.chat_ui.reader_focus)
                    .aria_label(if reviewing.is_some() {
                        "历史笔记复核，按 Escape 返回"
                    } else {
                        "权威原文，按 Escape 返回引用"
                    })
                    .track_scroll(&self.chat_ui.reader_scroll)
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0()
                    .p(px(layout.px(23.2)))
                    .child(reader)
                    .when(
                        reviewing.is_none()
                            && self.chat_ui.notes_open
                            && self.presenter.selected_block.is_some(),
                        |el| el.child(note_panel),
                    ),
            );
        // At narrow widths the original-text panel and session rail are drawers,
        // not extra columns competing with the fixed composer.
        page.child(
            div()
                .relative()
                .flex()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .when(layout.rail_docked, |el| {
                    el.child(self.session_panel(layout, cx))
                })
                .overflow_hidden()
                .child(chat)
                .when(layout.reader_docked && reveal > 0., |el| {
                    el.child(div().flex_shrink_0().w(px(layout.reader_width * reveal)))
                })
                .when(
                    reader_open && !layout.reader_docked && !self.rail_visible,
                    |el| {
                        el.child(
                            div()
                                .id("reader-shade")
                                .absolute()
                                .inset_0()
                                .bg(gpui_kit::rgba(0x10222440))
                                .occlude()
                                .on_click(
                                    cx.listener(|view, _, window, cx| {
                                        view.close_reader(window, cx)
                                    }),
                                ),
                        )
                    },
                )
                .when((reader_open || reveal > 0.) && !self.rail_visible, |el| {
                    let right = px(-layout.reader_width * (1. - reveal));
                    if reader_open && !layout.reader_docked {
                        el.child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right(right)
                                .w(px(layout.reader_width.min(f32::from(viewport.width))))
                                .occlude()
                                .tab_stop(false)
                                .child(reader_panel)
                                .focus_trap("reader-drawer-trap", &self.reader_modal_scope),
                        )
                    } else {
                        el.child(
                            reader_panel
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right(right)
                                .occlude(),
                        )
                    }
                })
                .when(!layout.rail_docked && rail_open, |el| {
                    el.child(
                        div()
                            .id("rail-shade")
                            .absolute()
                            .inset_0()
                            .bg(gpui_kit::rgba(0x10222440))
                            .occlude()
                            .on_click(
                                cx.listener(|view, _, window, cx| {
                                    view.hide_rail(false, window, cx)
                                }),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .occlude()
                            .tab_stop(false)
                            .child(self.session_panel(layout, cx))
                            .focus_trap("rail-drawer-trap", &self.rail_modal_scope),
                    )
                }),
        )
        .child(
            // Last child paints above drawers but has no occlusion, handlers or focus stop.
            // This is the native equivalent of prototype.css #status (pointer-events:none).
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(layout.px(24.)))
                .flex()
                .justify_center()
                .px(px(layout.px(16.)))
                .when_some(
                    self.chat_toast.as_ref().filter(|feedback| {
                        // The live page counter already signals successful navigation.
                        !(reader_open
                            && has_reader_position
                            && feedback.message.as_str() == "已加载引用原文")
                    }),
                    |el, feedback| {
                        let compact = compact_completion.is_some();
                        // A distinct actual completion gets a stable ID for
                        // its lifetime (including when another search returns
                        // the same count). Keep the established other status
                        // region ID and appearance unchanged.
                        let id: gpui_kit::ElementId = if feedback.search.is_some() {
                            ("desktop-status-search", feedback.serial).into()
                        } else {
                            "desktop-status".into()
                        };
                        let live = LiveRegion::new(id, feedback.message.clone());
                        el.child(
                            div()
                                .id("status-toast")
                                .accessibility_id("status-toast")
                                .max_w_full()
                                .when(!compact, |el| {
                                    el.bg(cx.theme().foreground)
                                        .text_color(cx.theme().background)
                                        .rounded(px(layout.px(8.8)))
                                        .px(px(layout.px(16.)))
                                        .py(px(layout.px(10.4)))
                                })
                                // The supported LiveRegion zero-size
                                // announcement keeps polite semantic status
                                // without drawing over the composer.
                                .child(if compact {
                                    live.absolute().size_0().overflow_hidden()
                                } else {
                                    live
                                }),
                        )
                    },
                ),
        )
    }
}

#[cfg(all(test, feature = "driver"))]
#[path = "composer_tests.rs"]
mod composer_tests;

#[cfg(test)]
mod tests {
    use super::{PathPicker, validate_picked_path};
    use std::fs;

    #[test]
    fn search_completion_feedback_requires_current_positive_evidence_and_request() {
        use lawkb_app::EvidenceStatus::{Insufficient, Sufficient};
        let make = super::completed_search_feedback;
        let first = make(7, 10, "4 results", 4, Sufficient, false).unwrap();
        let repeated = make(7, 11, "4 results", 4, Sufficient, false).unwrap();
        let switched = make(8, 10, "4 results", 4, Sufficient, false).unwrap();
        assert_ne!(first, repeated);
        assert_ne!(first, switched);
        assert!(make(7, 0, "4 results", 4, Sufficient, false).is_none());
        assert!(make(7, 10, "4 results", 4, Sufficient, true).is_none());
        assert!(make(7, 10, "4 results", 4, Insufficient, false).is_none());
        assert!(make(7, 10, "0 results", 0, Sufficient, false).is_none());
        assert!(make(7, 10, "Operation failed", 4, Sufficient, false).is_none());
        assert!(
            make(
                7,
                10,
                "没有本地命中：证据不足，已阻止生成",
                0,
                Insufficient,
                false
            )
            .is_none()
        );
        assert!(
            make(
                7,
                10,
                "证据不足：无法回答，已阻止生成",
                4,
                Insufficient,
                false
            )
            .is_none()
        );
        assert!(make(7, 10, "3 results", 4, Sufficient, false).is_none());
    }

    #[test]
    fn quick_note_geometry_matches_normal_design_and_fits_short_viewports() {
        use super::quick_note_geometry;
        let normal = quick_note_geometry(1440., 920., 1.);
        assert_eq!(normal.width, 480.);
        assert_eq!(normal.padding, 24.);
        assert_eq!(normal.editor_height, 140.);
        let compact = quick_note_geometry(780., 860., 2.);
        let short = quick_note_geometry(640., 640., 2.);
        assert_eq!(compact.width, 960.);
        assert!(compact.editor_height >= 140. && compact.editor_height <= 280.);
        assert!(short.padding < compact.padding && short.editor_height < compact.editor_height);
        assert!(short.editor_height >= 41.6 && short.source_height >= 43.6);
    }

    #[test]
    fn recovery_actions_only_belong_to_an_interrupted_search_answer() {
        use super::{AnswerInterruption, show_answer_recovery as show};
        for interruption in [AnswerInterruption::Failed, AnswerInterruption::Stopped] {
            assert!(show(Some(interruption), false, false, false, true));
            assert!(!show(Some(interruption), true, false, false, true));
            assert!(!show(Some(interruption), false, true, false, true));
            assert!(!show(Some(interruption), false, false, true, true));
            assert!(!show(Some(interruption), false, false, false, false));
        }
        assert!(!show(None, true, false, false, true));
        assert!(!show(None, false, true, false, true));
        assert!(!show(None, false, false, false, true));
    }

    #[test]
    fn only_the_current_review_list_success_is_dismissible_on_review_open() {
        use super::is_review_list_feedback as matches;
        assert!(matches("已读取 1 条待复核笔记", 1));
        assert!(matches("已读取 42 条待复核笔记", 42));
        assert!(!matches("已读取 1 条待复核笔记", 2));
        assert!(!matches("正在读取待复核笔记…", 1));
        assert!(!matches("操作失败：已读取 1 条待复核笔记", 1));
        assert!(!matches("原修订不可用", 1));
        assert!(!matches("已加载引用原文", 1));
        assert!(!matches("预览失败，未发送", 1));
        assert!(!matches("已读取 1 条待复核笔记，但原文无法加载", 1));
    }

    #[test]
    fn only_the_exact_current_completed_draft_is_rendered_once() {
        use super::is_rendered_current_answer as echo;
        assert!(echo(2, 3, "reviewed", Some("reviewed")));
        assert!(!echo(1, 3, "reviewed", Some("reviewed")));
        assert!(!echo(2, 3, "retrieval summary", Some("reviewed")));
        assert!(!echo(2, 3, "reviewed", None));
        assert!(!echo(0, 1, "", Some("")));
    }

    #[test]
    fn exported_answer_excludes_non_cited_sources_and_private_payloads() {
        let evidence = |id: &str, title: &str| lawkb_app::AnswerEvidence {
            evidence_id: id.into(),
            title: title.into(),
            excerpt: "不可复制的材料全文".into(),
            block_id: "00000000-0000-4000-8000-000000000011".parse().unwrap(),
            version_id: "00000000-0000-4000-8000-000000000012".parse().unwrap(),
            source_url: Some("file:///private/source".into()),
        };
        let mut answer = lawkb_app::AnswerOutcome {
            draft: "请核对合成原文 [E1]。".into(),
            retrieved_evidence: vec![evidence("E1", "原文甲"), evidence("E2", "未引用的原文乙")],
            cited_evidence_ids: vec!["E1".into()],
            invalid_citations: vec!["E99".into()],
            finish_reason: None,
            usage: None,
        };
        let payload = super::copyable_answer(&answer).unwrap();
        for part in [
            "请核对合成原文 [E1]",
            "原文甲",
            "00000000-0000-4000-8000-000000000012",
        ] {
            assert!(payload.contains(part));
        }
        for hidden in ["E2", "E99", "原文乙", "材料全文", "file:///"] {
            assert!(!payload.contains(hidden));
        }
        answer.cited_evidence_ids.clear();
        assert!(
            super::copyable_answer(&answer)
                .unwrap()
                .contains("未包含可核对的本地引用")
        );
        answer.draft.clear();
        assert!(super::copyable_answer(&answer).is_none());
    }

    #[test]
    fn reader_groups_bind_order_exact_revisions_and_current_request() {
        use super::{ReaderGroup, ReaderKey, ReaderOrigin};
        use lawkb_app::{
            AnswerEvidence, AnswerOutcome, BlockRevisionId, EvidenceStatus, LegalVersionId,
            RetrievalMode, SearchOutcome,
        };
        let a = (BlockRevisionId::new(), LegalVersionId::new());
        let expired = (BlockRevisionId::new(), LegalVersionId::new());
        let b = (BlockRevisionId::new(), LegalVersionId::new());
        let wrong_version = (a.0, LegalVersionId::new());
        let mut display = super::ConversationDisplay::default();
        display.last_search_request = 11;
        display.last_answer_request = 22;
        let hit = |key: ReaderKey, authority| {
            serde_json::from_value(serde_json::json!({
                "block_id":key.0, "version_id":key.1, "title":"原文", "excerpt":"合成资料",
                "source_kind":"regulation", "authority_status":authority, "exact_match":true
            }))
            .unwrap()
        };
        display.search = Some(SearchOutcome {
            mode: RetrievalMode::Hybrid,
            generation_id: None,
            hits: vec![
                hit(a, "effective"),
                hit(expired, "repealed_or_amended"),
                hit(b, "effective"),
            ],
            evidence_status: EvidenceStatus::Sufficient,
            pending_index: 0,
            notices: vec![],
        });
        let evidence = |id: &str, key: ReaderKey| AnswerEvidence {
            evidence_id: id.into(),
            block_id: key.0,
            version_id: key.1,
            title: "原文".into(),
            excerpt: "合成资料".into(),
            source_url: None,
        };
        display.answer_outcome = Some(AnswerOutcome {
            draft: "[E1]".into(),
            retrieved_evidence: vec![evidence("E1", b), evidence("E2", a)],
            cited_evidence_ids: vec!["E1".into()],
            invalid_citations: vec!["E99".into()],
            finish_reason: None,
            usage: None,
        });
        let retrieval = ReaderGroup::capture(&display, ReaderOrigin::Search(11)).unwrap();
        let verified = ReaderGroup::capture(&display, ReaderOrigin::Answer(22)).unwrap();
        assert_eq!(retrieval.paging(a), Some((0, 3, None, Some(expired))));
        assert_eq!(retrieval.paging(expired), Some((1, 3, Some(a), Some(b))));
        assert_eq!(verified.paging(b), Some((0, 2, None, Some(a))));
        // Independently retrieved E2 remains in the verified rows even though
        // the generated prose only cited E1; the expired search hit never is.
        assert_eq!(verified.paging(a), Some((1, 2, Some(b), None)));
        assert_eq!(verified.paging(expired), None);
        assert_eq!(verified.paging(wrong_version), None);
        display
            .answer_outcome
            .as_mut()
            .unwrap()
            .retrieved_evidence
            .truncate(1);
        let single = ReaderGroup::capture(&display, ReaderOrigin::Answer(22)).unwrap();
        assert_eq!(single.paging(b), Some((0, 1, None, None)));
        assert_eq!(verified.paging(b), Some((0, 2, None, Some(a))));
        let ambiguous = ReaderGroup {
            origin: ReaderOrigin::Answer(22),
            entries: vec![b, b],
        };
        assert_eq!(ambiguous.paging(b), None);
        assert!(ReaderGroup::capture(&display, ReaderOrigin::Answer(0)).is_none());
        display.last_answer_request = 23;
        assert!(!verified.origin.is_current(&display));
        assert!(ReaderGroup::capture(&display, ReaderOrigin::Answer(22)).is_none());
        display.answer_streaming = true;
        assert!(ReaderGroup::capture(&display, ReaderOrigin::Answer(23)).is_none());
        display.answer_streaming = false;
        display.answer_interruption = Some(super::AnswerInterruption::Failed);
        assert!(ReaderGroup::capture(&display, ReaderOrigin::Answer(23)).is_none());
        assert!(ReaderGroup::capture(&display, ReaderOrigin::Search(11)).is_some());
        display.search.as_mut().unwrap().evidence_status = EvidenceStatus::Insufficient;
        assert!(!retrieval.origin.is_current(&display));
    }

    #[test]
    fn reveal_citation_uses_minimal_scroll_and_leaves_visible_rows_unchanged() {
        use gpui_kit::{Bounds, point, px, size};
        let rect = |y, h| Bounds::new(point(px(0.), px(y)), size(px(100.), px(h)));
        let viewport = rect(100., 500.);
        assert_eq!(
            super::citation_reveal_delta(viewport, rect(220., 90.)),
            px(0.)
        );
        assert_eq!(
            super::citation_reveal_delta(viewport, rect(550., 90.)),
            px(-50.)
        );
        assert_eq!(
            super::citation_reveal_delta(viewport, rect(80., 90.)),
            px(30.)
        );
        assert_eq!(
            super::citation_reveal_delta(rect(100., 60.), rect(140., 90.)),
            px(-34.)
        );
    }

    #[test]
    fn search_scroll_motion_is_continuous_bounded_and_finishes_exactly() {
        use gpui_kit::{Bounds, point, px, size};
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let motion = super::SearchScrollMotion {
            started: start,
            from: px(0.),
            target: px(-500.),
            last: px(0.),
            viewport: Bounds::new(point(px(0.), px(64.)), size(px(100.), px(600.))),
        };
        let mut prior = px(0.);
        for elapsed in [0, 16, 33, 50, 100, 150, 190, 200, 250] {
            let (y, done) = motion.sample(start + Duration::from_millis(elapsed));
            assert!(y <= prior && y >= px(-500.));
            assert_eq!(done, elapsed >= 200);
            if done {
                assert_eq!(y, px(-500.));
            }
            prior = y;
        }
        assert_eq!(
            motion.sample(start + Duration::from_millis(100)),
            (px(-250.), false)
        );
    }

    #[test]
    fn only_the_expected_search_and_turn_can_arm_reveal() {
        use super::SearchTurnReveal::{Ready, Waiting};
        assert_eq!(Waiting(8, 2).completed(8, 2), Some(Ready(8, 2)));
        assert_eq!(Waiting(8, 2).completed(7, 2), None);
        assert_eq!(Waiting(8, 2).completed(8, 1), None);
        assert_eq!(Ready(8, 2).completed(8, 2), None);
    }

    #[test]
    fn preview_reveal_preserves_the_start_of_overflowing_cards() {
        use gpui_kit::{Bounds, point, px, size};
        let rect = |y, h| Bounds::new(point(px(0.), px(y)), size(px(100.), px(h)));
        let delta = super::preview_reveal_delta;
        let viewport = rect(100., 500.);
        // An exact fit and a wrapped action row both keep the title in view.
        for height in [36., 72.] {
            assert_eq!(
                delta(viewport, rect(200., 20.), rect(624., height), px(20.)),
                px(-80.)
            );
        }
        assert_eq!(
            delta(viewport, rect(120., 20.), rect(624., 72.), px(20.)),
            px(0.)
        );
    }

    #[test]
    fn preview_reveal_targets_heading_and_destination_without_skipping_to_consent() {
        use gpui_kit::{Bounds, point, px, size};
        let rect = |y, h| Bounds::new(point(px(0.), px(y)), size(px(100.), px(h)));
        let viewport = rect(100., 500.);
        let margin = px(20.);
        let delta = super::preview_reveal_delta;
        assert_eq!(
            delta(viewport, rect(200., 32.), rect(244., 40.), margin),
            px(0.)
        );
        assert_eq!(
            delta(viewport, rect(530., 32.), rect(574., 80.), margin),
            px(-74.)
        );
        assert_eq!(
            delta(viewport, rect(70., 32.), rect(114., 40.), margin),
            px(50.)
        );
        assert_eq!(
            delta(rect(100., 60.), rect(300., 32.), rect(344., 80.), margin),
            px(-194.)
        );
        assert_eq!(
            delta(rect(100., 0.), rect(300., 32.), rect(344., 80.), margin),
            px(0.)
        );
    }

    #[test]
    fn reader_titles_preserve_independent_headings_and_shorten_auto_excerpts() {
        let excerpt = "第二条 合成测试资料不包含任何个人信息。第1项仅供原文滚动测试。";
        let text = format!("{excerpt}后续内容");
        assert_eq!(super::reader_heading(excerpt, &text), "第二条");
        assert_eq!(super::reader_heading(excerpt, "另一段正文"), excerpt);
        assert_eq!(
            super::reader_heading("实际标题", "实际标题 后续内容"),
            "实际标题"
        );
        assert_eq!(super::reader_heading("相同 内容", "相同\n内容"), "原文");
    }

    #[test]
    fn note_drafts_follow_exact_source_revisions() {
        let version = lawkb_app::LegalVersionId::new();
        let a = (lawkb_app::BlockRevisionId::new(), version);
        let b = (lawkb_app::BlockRevisionId::new(), version);
        let other_version = (a.0, lawkb_app::LegalVersionId::new());
        let mut drafts = super::NoteDrafts::default();
        assert_eq!(drafts.switch_to(a, ""), Some(String::new()));
        assert_eq!(drafts.switch_to(a, "for a"), None);
        assert_eq!(drafts.switch_to(b, "for a  \nsecond"), Some(String::new()));
        assert_eq!(
            drafts.switch_to(other_version, "for b"),
            Some(String::new())
        );
        assert_eq!(drafts.switch_to(a, "other"), Some("for a  \nsecond".into()));
        assert_eq!(drafts.switch_to(b, ""), Some("for b".into()));
        assert_eq!(drafts.switch_to(a, "keep b"), Some(String::new()));
        assert_eq!(drafts.switch_to(other_version, ""), Some("other".into()));
    }

    #[test]
    fn composer_submission_requires_an_idle_nonblank_draft() {
        assert!(!super::can_submit_query("".chars(), false));
        assert!(!super::can_submit_query("  \t\n　".chars(), false));
        assert!(super::can_submit_query("  查询\n  ".chars(), false));
        assert!(!super::can_submit_query("查询".chars(), true));
    }

    #[test]
    fn reader_motion_is_continuous_reversible_and_optional() {
        let mut motion = super::ReaderTransition::default();
        let time = |ms| std::time::Duration::from_millis(ms);
        let start = std::time::Instant::now();
        assert_eq!(motion.sample(true, true, start), 0.);
        for ms in [25, 50, 75] {
            motion.sample(true, true, start + time(ms));
        }
        let mid = motion.sample(true, true, start + time(100));
        assert_eq!(mid, 0.5);
        assert_eq!(motion.sample(false, true, start + time(115)), mid);
        assert!(motion.sample(false, true, start + time(215)) > 0.3);
        for ms in [240, 265, 290] {
            motion.sample(false, true, start + time(ms));
        }
        assert_eq!(motion.phase, 0.);
        assert!(motion.last.is_none());
        assert_eq!(motion.sample(true, false, start + time(300)), 1.);
        assert!(motion.last.is_none());
        assert_eq!(motion.sample(false, false, start + time(310)), 0.);
    }

    #[test]
    fn collapsed_retrieval_disambiguates_versions() {
        assert!(!super::multiple_versions(std::iter::empty::<u8>()));
        assert!(!super::multiple_versions([1, 1].into_iter()));
        assert!(super::multiple_versions([1, 1, 2].into_iter()));
    }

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
