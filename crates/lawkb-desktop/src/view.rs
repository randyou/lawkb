use std::path::PathBuf;

use gpui_kit::component::{
    ActiveTheme,
    button::{Button, ButtonVariants},
    input::{Input, InputState},
    label::Label,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{InteractiveElement as _, StatefulInteractiveElement as _, *};

use crate::presenter::{Phase, Presenter};
use crate::service::{Command, DesktopService, WorkerEvent};

pub struct DesktopView {
    workspace_input: Entity<InputState>,
    import_input: Entity<InputState>,
    query_input: Entity<InputState>,
    service: DesktopService,
    presenter: Presenter,
    next_search_id: u64,
    _event_task: Task<()>,
}

impl DesktopView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let workspace_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Workspace directory, e.g. ./my-law-library")
        });
        let import_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Path to a local .md or .txt document")
        });
        let query_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("例如：劳动合同解除后经济补偿如何处理？")
        });
        let (service, mut events) = DesktopService::start();
        let event_task = cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                if this
                    .update(cx, |view, cx| {
                        view.presenter.apply(event);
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
            import_input,
            query_input,
            service,
            presenter: Presenter::default(),
            next_search_id: 1,
            _event_task: event_task,
        }
    }

    fn send(&mut self, label: &str, command: Command, cx: &mut Context<Self>) {
        self.presenter.begin_operation(label);
        if let Err(message) = self.service.send(command) {
            self.presenter.apply(WorkerEvent::Failed {
                request_id: None,
                message,
            });
        }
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
        self.send("Opening workspace...", Command::Open { path }, cx);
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
        self.presenter.begin_search(request_id);
        if let Err(message) = self.service.send(Command::Search { request_id, query }) {
            self.presenter.apply(WorkerEvent::Failed {
                request_id: Some(request_id),
                message,
            });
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
}

impl Render for DesktopView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut results = div().flex().flex_col().gap_2();
        if let Some(outcome) = &self.presenter.search {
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

        let reader = self.presenter.selected_block.as_ref().map_or_else(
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
        );

        let status_color = if self.presenter.phase == Some(Phase::Error) {
            cx.theme().danger
        } else {
            cx.theme().muted_foreground
        };

        div()
            .flex()
            .flex_col()
            .size_full()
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
                    .child(div().flex_1().child(Input::new(&self.workspace_input)))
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
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(&self.import_input)))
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
                    .child(div().flex_1().child(Input::new(&self.query_input)))
                    .child(
                        Button::new("search")
                            .primary()
                            .label("混合检索")
                            .on_click(cx.listener(|view, _, _, cx| view.search(cx))),
                    ),
            )
            .child(
                div()
                    .p_2()
                    .rounded_md()
                    .bg(cx.theme().muted)
                    .text_color(status_color)
                    .child(self.presenter.status.clone()),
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
                    .min_h_0()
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
                            .child(reader),
                    ),
            )
    }
}
