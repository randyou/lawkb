//! GPUI state for the data-driven settings forms. File operations stay in preferences.
use crate::{
    preferences::{self, ModelPreferenceFile, TuningFile, UiPreferenceFile},
    settings::{self, Category, UiPreferences},
    view::DesktopView,
};
use gpui_kit::component::{
    input::{InputEvent, InputState, TextareaState},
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
                            .default_value(text.parse::<f32>().unwrap_or(min))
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
                                if let Ok(value) = input.read(cx).value().trim().parse::<f32>()
                                    && value.is_finite()
                                    && (min..=max).contains(&value)
                                {
                                    target.update(cx, |slider, cx| {
                                        slider.set_value(value, window, cx)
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
                if let (Some(slider), Ok(value)) = (slider, text.parse::<f32>()) {
                    slider.update(cx, |s, cx| s.set_value(value, window, cx));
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
    pub transfer_path: Entity<InputState>,
    pub ui: UiPreferences,
    pub saved_ui: UiPreferences,
    pub ui_file: Option<UiPreferenceFile>,
    pub model_file: Option<ModelPreferenceFile>,
    pub saved_model: settings::ModelPreferences,
    pub tuning: Option<TuningForm>,
    pub directory: Option<PathBuf>,
    pub notice: Option<String>,
    pub error_path: Option<String>,
    pub leave_pending: bool,
    pub confirm_reset: bool,
    _search_subscription: Subscription,
}
impl SettingsControls {
    pub fn new(window: &mut Window, cx: &mut Context<DesktopView>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("搜索分类、名称、配置键"));
        let transfer_path =
            cx.new(|cx| InputState::new(window, cx).placeholder("调优差异 JSON 文件路径"));
        let sub = cx.subscribe(&search, |view, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                view.settings_query_changed(cx);
            }
        });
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
        let tuning = directory
            .as_deref()
            .and_then(|dir| match TuningForm::load(dir, window, cx) {
                Ok(form) => Some(form),
                Err(error) => {
                    notice = Some(format!("调优文件无法读取，保留原件：{error}"));
                    None
                }
            });
        Self {
            category: Category::Workspace,
            search,
            transfer_path,
            ui: ui.clone(),
            saved_ui: ui,
            ui_file,
            model_file,
            saved_model,
            tuning,
            directory,
            notice,
            error_path: None,
            leave_pending: false,
            confirm_reset: false,
            _search_subscription: sub,
        }
    }
    pub fn dirty(&self, cx: &Context<DesktopView>) -> bool {
        self.ui != self.saved_ui || self.tuning.as_ref().is_some_and(|form| form.dirty(cx))
    }
}
