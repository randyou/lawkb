//! GPUI state for the data-driven settings forms. File operations stay in preferences.
use crate::{
    preferences::{self, ModelPreferenceFile, TuningFile, UiPreferenceFile},
    settings::{self, Appearance, CATEGORIES, Category, UiPreferences},
    view::DesktopView,
};
use gpui_kit::component::{
    IndexPath,
    input::{InputEvent, InputState, TextareaState},
    select::{SearchableVec, SelectEvent, SelectState},
    slider::{SliderEvent, SliderState, SliderValue},
};
use gpui_kit::{AppContext as _, Context, Entity, Subscription, Window};
use lawkb_app::tuning::{Field, Kind, Preset};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub enum Editor {
    Scalar {
        input: Entity<InputState>,
        slider: Option<Entity<SliderState>>,
    },
    List {
        raw: Entity<TextareaState>,
        add: Entity<InputState>,
        aliases: Option<Entity<InputState>>,
    },
}
pub struct Row {
    pub field: Field,
    pub editor: Editor,
    _subscriptions: Vec<Subscription>,
}
impl Row {
    fn new(field: Field, text: String, window: &mut Window, cx: &mut Context<DesktopView>) -> Self {
        let mut subs = Vec::new();
        let editor = match field.kind {
            Kind::Terms { .. } | Kind::Jurisdictions { .. } => {
                let raw = cx.new(|cx| TextareaState::new(window, cx).rows(5).default_value(text));
                let add = cx.new(|cx| {
                    InputState::new(window, cx).placeholder(
                        if matches!(field.kind, Kind::Jurisdictions { .. }) {
                            "法域代码"
                        } else {
                            "新增词条"
                        },
                    )
                });
                let aliases = matches!(field.kind, Kind::Jurisdictions { .. }).then(|| {
                    cx.new(|cx| InputState::new(window, cx).placeholder("别名，逗号分隔"))
                });
                subs.push(cx.subscribe(&raw, |_, _, _: &InputEvent, cx| cx.notify()));
                Editor::List { raw, add, aliases }
            }
            kind => {
                let input = cx.new(|cx| InputState::new(window, cx).default_value(text.clone()));
                let limits = match kind {
                    Kind::Integer { min, max } => Some((min as f32, max as f32, 1.0)),
                    Kind::Decimal { min, max } => Some((min as f32, max as f32, 0.001)),
                    _ => None,
                };
                let slider = limits.map(|(min, max, step)| {
                    let state = cx.new(|_| {
                        SliderState::new()
                            .min(min)
                            .max(max)
                            .step(step)
                            .default_value(
                                settings::numeric_draft(kind, &text)
                                    .and_then(|v| v.as_f64())
                                    .map_or(min, |v| v as f32),
                            )
                    });
                    let target = input.clone();
                    let integral = matches!(kind, Kind::Integer { .. });
                    subs.push(
                        cx.subscribe_in(&state, window, move |_, _, event, window, cx| {
                            if let SliderEvent::Change(SliderValue::Single(value)) = event {
                                let text = if integral {
                                    format!("{value:.0}")
                                } else {
                                    format!("{value:.3}")
                                };
                                if target.read(cx).value().as_ref() != text.as_str() {
                                    target
                                        .update(cx, |input, cx| input.set_value(text, window, cx));
                                }
                                cx.notify();
                            }
                        }),
                    );
                    let target = state.clone();
                    subs.push(cx.subscribe_in(
                        &input,
                        window,
                        move |_, input, event, window, cx| {
                            if matches!(event, InputEvent::Change) {
                                if let Some(value) =
                                    settings::numeric_draft(kind, input.read(cx).value().as_ref())
                                        .and_then(|v| v.as_f64())
                                {
                                    target.update(cx, |slider, cx| {
                                        slider.set_value(value as f32, window, cx)
                                    });
                                }
                                cx.notify();
                            }
                        },
                    ));
                    state
                });
                if slider.is_none() {
                    subs.push(cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify()));
                }
                Editor::Scalar { input, slider }
            }
        };
        Self {
            field,
            editor,
            _subscriptions: subs,
        }
    }
    pub fn value(&self, cx: &Context<DesktopView>) -> String {
        match &self.editor {
            Editor::Scalar { input, .. } => input.read(cx).value().to_string(),
            Editor::List { raw, .. } => raw.read(cx).value().to_string(),
        }
    }
    pub fn set_value(&self, text: String, window: &mut Window, cx: &mut Context<DesktopView>) {
        match &self.editor {
            Editor::Scalar { input, slider } => {
                if let (Some(slider), Some(value)) = (
                    slider,
                    settings::numeric_draft(self.field.kind, &text).and_then(|v| v.as_f64()),
                ) {
                    slider.update(cx, |s, cx| s.set_value(value as f32, window, cx));
                }
                input.update(cx, |input, cx| input.set_value(text, window, cx));
            }
            Editor::List { raw, .. } => raw.update(cx, |raw, cx| raw.set_value(text, window, cx)),
        }
    }
}

pub struct TuningForm {
    pub file: TuningFile,
    pub rows: Vec<Row>,
    pub saved: BTreeMap<String, String>,
}
impl TuningForm {
    pub fn load(
        dir: &std::path::Path,
        window: &mut Window,
        cx: &mut Context<DesktopView>,
    ) -> Result<Self, String> {
        let preset = Preset::load(None).map_err(|e| e.to_string())?;
        let file = TuningFile::load(dir, preset).map_err(|e| e.to_string())?;
        let fields = file.preset().fields();
        let saved = settings::values_from(&fields, file.effective());
        let rows = fields
            .into_iter()
            .map(|field| {
                let text = saved[&field.path].clone();
                Row::new(field, text, window, cx)
            })
            .collect();
        Ok(Self { file, rows, saved })
    }
    pub fn values(&self, cx: &Context<DesktopView>) -> BTreeMap<String, String> {
        self.rows
            .iter()
            .map(|r| (r.field.path.clone(), r.value(cx)))
            .collect()
    }
    pub fn dirty(&self, cx: &Context<DesktopView>) -> bool {
        self.values(cx) != self.saved
    }
    pub fn delta(&self, cx: &Context<DesktopView>) -> Result<String, settings::DraftError> {
        settings::build_delta(self.file.preset(), &self.values(cx))
    }
    pub fn synchronize(&mut self, window: &mut Window, cx: &mut Context<DesktopView>) {
        self.saved = settings::values_from(&self.file.preset().fields(), self.file.effective());
        self.set_values(&self.saved.clone(), window, cx);
    }
    pub fn set_values(
        &self,
        values: &BTreeMap<String, String>,
        window: &mut Window,
        cx: &mut Context<DesktopView>,
    ) {
        for row in &self.rows {
            if let Some(text) = values.get(&row.field.path) {
                row.set_value(text.clone(), window, cx);
            }
        }
    }
}
pub struct SettingsControls {
    pub category: Category,
    pub search: Entity<InputState>,
    pub category_select: Entity<SelectState<SearchableVec<String>>>,
    pub appearance_select: Entity<SelectState<SearchableVec<String>>>,
    pub zoom_select: Entity<SelectState<SearchableVec<String>>>,
    pub transfer_path: Entity<InputState>,
    pub ui: UiPreferences,
    pub saved_ui: UiPreferences,
    pub ui_file: Option<UiPreferenceFile>,
    pub model_file: Option<ModelPreferenceFile>,
    pub saved_model: settings::ModelPreferences,
    pub tuning: Option<TuningForm>,
    /// Persistent reason; page navigation may clear transient notices.
    pub tuning_load_error: Option<String>,
    pub directory: Option<PathBuf>,
    pub notice: Option<String>,
    pub error_path: Option<String>,
    pub leave_pending: bool,
    pub confirm_reset: bool,
    _search_subscription: Subscription,
    _select_subscriptions: Vec<Subscription>,
}
impl SettingsControls {
    pub fn new(window: &mut Window, cx: &mut Context<DesktopView>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("搜索设置"));
        let transfer_path =
            cx.new(|cx| InputState::new(window, cx).placeholder("调优差异 JSON 文件路径"));
        let sub = cx.subscribe_in(
            &search,
            window,
            |view, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    view.settings_query_changed(window, cx);
                }
            },
        );
        let directory = preferences::user_directory().ok();
        let mut notice = None;
        let ui_file = directory
            .as_deref()
            .and_then(|dir| match UiPreferenceFile::load(dir) {
                Ok(file) => Some(file),
                Err(error) => {
                    notice = Some(format!("界面配置无法读取，保留原件：{error}"));
                    None
                }
            });
        let ui = ui_file
            .as_ref()
            .map_or_else(UiPreferences::default, |f| f.value().clone());
        let model_file =
            directory
                .as_deref()
                .and_then(|dir| match ModelPreferenceFile::load(dir) {
                    Ok(file) => Some(file),
                    Err(error) => {
                        notice = Some(format!("模型连接配置无法读取，原件保留：{error}"));
                        None
                    }
                });
        let saved_model = model_file
            .as_ref()
            .map_or_else(settings::ModelPreferences::default, |file| {
                file.value().clone()
            });
        let mut tuning_load_error = directory
            .is_none()
            .then(|| "未能定位用户配置目录".to_owned());
        let tuning = directory
            .as_deref()
            .and_then(|dir| match TuningForm::load(dir, window, cx) {
                Ok(form) => Some(form),
                Err(error) => {
                    tuning_load_error = Some(error.to_string());
                    notice = Some(format!("调优文件无法读取，保留原件：{error}"));
                    None
                }
            });
        let category_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(
                    CATEGORIES
                        .iter()
                        .map(|c| c.label().to_owned())
                        .collect::<Vec<_>>(),
                ),
                Some(IndexPath::new(1)),
                window,
                cx,
            )
        });
        let appearance_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(
                    ["跟随系统", "浅色", "深色", "高对比度"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect::<Vec<_>>(),
                ),
                Some(IndexPath::new(appearance_index(&ui))),
                window,
                cx,
            )
        });
        let zoom_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(
                    [100, 125, 150, 175, 200]
                        .into_iter()
                        .map(|z| format!("{z}%"))
                        .collect::<Vec<_>>(),
                ),
                Some(IndexPath::new(usize::from((ui.zoom_percent - 100) / 25))),
                window,
                cx,
            )
        });
        let select_subscriptions = vec![
            cx.subscribe_in(
                &category_select,
                window,
                |view, _, event: &SelectEvent<SearchableVec<String>>, window, cx| {
                    if let SelectEvent::Confirm(Some(label)) = event
                        && let Some(category) = CATEGORIES.into_iter().find(|c| c.label() == label)
                    {
                        view.choose_category(category, window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &appearance_select,
                window,
                |view, _, event: &SelectEvent<SearchableVec<String>>, window, cx| {
                    if let SelectEvent::Confirm(Some(label)) = event {
                        view.choose_appearance(label, window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &zoom_select,
                window,
                |view, _, event: &SelectEvent<SearchableVec<String>>, window, cx| {
                    if let SelectEvent::Confirm(Some(label)) = event {
                        view.choose_zoom(label, window, cx);
                    }
                },
            ),
        ];
        Self {
            category: Category::Workspace,
            search,
            category_select,
            appearance_select,
            zoom_select,
            transfer_path,
            ui: ui.clone(),
            saved_ui: ui,
            ui_file,
            model_file,
            saved_model,
            tuning,
            tuning_load_error,
            directory,
            notice,
            error_path: None,
            leave_pending: false,
            confirm_reset: false,
            _search_subscription: sub,
            _select_subscriptions: select_subscriptions,
        }
    }
    pub fn sync_category(&self, window: &mut Window, cx: &mut Context<DesktopView>) {
        let title = self.category.label().to_owned();
        self.category_select
            .update(cx, |state, cx| state.set_selected_value(&title, window, cx));
    }
    pub fn sync_appearance(&self, window: &mut Window, cx: &mut Context<DesktopView>) {
        self.appearance_select.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::new(appearance_index(&self.ui))), window, cx)
        });
        self.zoom_select.update(cx, |state, cx| {
            state.set_selected_index(
                Some(IndexPath::new(usize::from(
                    (self.ui.zoom_percent - 100) / 25,
                ))),
                window,
                cx,
            )
        });
    }
    pub fn dirty(&self, cx: &Context<DesktopView>) -> bool {
        self.ui != self.saved_ui || self.tuning.as_ref().is_some_and(|form| form.dirty(cx))
    }
}

fn appearance_index(ui: &UiPreferences) -> usize {
    if ui.high_contrast {
        3
    } else {
        match ui.appearance {
            Appearance::System => 0,
            Appearance::Light => 1,
            Appearance::Dark => 2,
        }
    }
}
