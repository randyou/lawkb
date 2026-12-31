//! Settings navigation and editable drafts; no GUI or network dependency.
use lawkb_app::tuning::{Field, Kind, Preset, Scope, Settings};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Category {
    Appearance,
    Workspace,
    Search,
    Evidence,
    Chinese,
    Latin,
    Titles,
    Lexicons,
    Models,
    Index,
    Tuning,
}
pub const CATEGORIES: [Category; 11] = [
    Category::Appearance,
    Category::Workspace,
    Category::Search,
    Category::Evidence,
    Category::Chinese,
    Category::Latin,
    Category::Titles,
    Category::Lexicons,
    Category::Models,
    Category::Index,
    Category::Tuning,
];
impl Category {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Appearance => "界面与无障碍",
            Self::Workspace => "工作区与资料",
            Self::Search => "检索调优",
            Self::Evidence => "证据与拒答",
            Self::Chinese => "中文匹配",
            Self::Latin => "拉丁文匹配",
            Self::Titles => "法名与条号",
            Self::Lexicons => "词表与主张方向",
            Self::Models => "模型与生成",
            Self::Index => "索引与备份",
            Self::Tuning => "调优配置",
        }
    }
    pub const fn description(self) -> &'static str {
        match self {
            Self::Appearance => "调整阅读和操作方式。界面预览立即生效，取消可恢复。",
            Self::Workspace => "打开或切换工作区，导入本地资料，管理筛选条件及笔记。",
            Self::Search => "设置检索结果数和每次回答允许引用的证据数量。",
            Self::Evidence => "设置语义证据的判定条件。下调余量越大，有文本支持时允许的分数越低。",
            Self::Chinese => "调整中文文本匹配的长度、覆盖率和连续片段。",
            Self::Latin => "调整拉丁文词语匹配和覆盖率。",
            Self::Titles => "调整法名、机关、条号及标题边界识别。",
            Self::Lexicons => "编辑词表及主张方向，保存前完整校验。",
            Self::Models => "配置本地模型包和外部服务；发送内容前必须单独确认。",
            Self::Index => "管理检索索引、备份、恢复和故障处理。",
            Self::Tuning => "查看差异、恢复程序预设、导入和导出。",
        }
    }
    pub const fn keywords(self) -> &'static str {
        match self {
            Self::Appearance => {
                "theme appearance zoom scale contrast motion screen reader 主题缩放高对比度减少动效读屏"
            }
            Self::Workspace => "workspace import sources filters notes 资料导入筛选笔记",
            Self::Search => "search result_limit evidence_limit",
            Self::Evidence => "dense evidence model threshold margin",
            Self::Chinese => "cjk_overlap 中文连续片段覆盖率",
            Self::Latin => "latin_overlap 英文词数",
            Self::Titles => "title_parsing 法名长度边界机关",
            Self::Lexicons => "lexicons claim_direction 词表法域",
            Self::Models => "embedding model endpoint api key env 模型服务凭据",
            Self::Index => "index rebuild backup restore repair 索引重建备份恢复",
            Self::Tuning => "tuning save reset undo export import 调优导入导出还原撤销",
        }
    }
    pub fn of_field(path: &str) -> Option<Self> {
        if path.starts_with("/search/") {
            Some(Self::Search)
        } else if path.starts_with("/evidence/dense/") {
            Some(Self::Evidence)
        } else if path.starts_with("/evidence/cjk_overlap/") {
            Some(Self::Chinese)
        } else if path.starts_with("/evidence/latin_overlap/") {
            Some(Self::Latin)
        } else if path.starts_with("/evidence/title_parsing/") {
            Some(Self::Titles)
        } else if path.starts_with("/evidence/lexicons/") {
            Some(Self::Lexicons)
        } else {
            None
        }
    }
    pub fn matches(self, query: &str, fields: &[Field]) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || self.label().to_lowercase().contains(&query)
            || self.keywords().to_lowercase().contains(&query)
            || fields
                .iter()
                .any(|f| Self::of_field(&f.path) == Some(self) && field_matches(f, &query))
    }
}
pub fn field_matches(field: &Field, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty()
        || field.path.to_lowercase().contains(&q)
        || field.accessible_label.to_lowercase().contains(&q)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiPreferences {
    pub schema_version: u32,
    pub appearance: Appearance,
    pub high_contrast: bool,
    pub zoom_percent: u16,
    pub reduce_motion: bool,
    pub announce_summary: bool,
}
impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            schema_version: 1,
            appearance: Appearance::System,
            high_contrast: false,
            zoom_percent: 100,
            reduce_motion: false,
            announce_summary: true,
        }
    }
}
impl UiPreferences {
    pub fn valid(&self) -> bool {
        self.schema_version == 1
            && (100..=200).contains(&self.zoom_percent)
            && self.zoom_percent.is_multiple_of(25)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelPreferences {
    pub schema_version: u32,
    pub endpoint: String,
    pub model: String,
    pub api_key_env: String,
}
impl Default for ModelPreferences {
    fn default() -> Self {
        Self {
            schema_version: 1,
            endpoint: String::new(),
            model: String::new(),
            api_key_env: "LAWKB_API_KEY".into(),
        }
    }
}
impl ModelPreferences {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1 {
            return Err("未知模型连接配置版本".into());
        }
        if !self.api_key_env.is_empty()
            && (self.api_key_env.len() > 128
                || !self
                    .api_key_env
                    .chars()
                    .next()
                    .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
                || !self
                    .api_key_env
                    .chars()
                    .all(|c| c == '_' || c.is_ascii_alphanumeric()))
        {
            return Err("凭据只能填写环境变量名称，不能填写密钥".into());
        }
        if self.endpoint.is_empty() && self.model.is_empty() {
            return Ok(());
        }
        lawkb_app::ModelProfile::new(&self.endpoint, &self.model, None, 60)
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[derive(Debug)]
pub struct DraftError {
    pub path: Option<String>,
    pub message: String,
}
impl DraftError {
    fn at(field: &Field, message: impl Into<String>) -> Self {
        Self {
            path: Some(field.path.clone()),
            message: message.into(),
        }
    }
}
pub fn display_value(kind: Kind, value: &Value) -> String {
    match kind {
        Kind::Text { .. } => value.as_str().unwrap_or("").to_owned(),
        Kind::Terms { .. } | Kind::Jurisdictions { .. } => {
            serde_json::to_string_pretty(value).unwrap_or_default()
        }
        _ => value.to_string(),
    }
}
/// Scalar numeric validation shared by persisted drafts and native slider synchronization.
pub fn numeric_draft(kind: Kind, text: &str) -> Option<Value> {
    match kind {
        Kind::Integer { min, max } => text
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|n| (min..=max).contains(n))
            .map(|n| serde_json::json!(n)),
        Kind::Decimal { min, max } => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && (min..=max).contains(n))
            .map(|n| serde_json::json!(n)),
        _ => None,
    }
}

pub fn parse_value(field: &Field, text: &str) -> Result<Value, DraftError> {
    let err = || {
        DraftError::at(
            field,
            format!("{}：请输入范围内的值", field.accessible_label),
        )
    };
    match field.kind {
        Kind::Integer { .. } | Kind::Decimal { .. } => {
            numeric_draft(field.kind, text).ok_or_else(err)
        }
        Kind::Text { max_chars } => {
            if (1..=max_chars).contains(&text.chars().count()) {
                Ok(Value::String(text.to_owned()))
            } else {
                Err(err())
            }
        }
        Kind::Terms { max_items } | Kind::Jurisdictions { max_items } => {
            let value: Value = lawkb_app::tuning::parse_unique_value(text).map_err(|e| {
                DraftError::at(field, format!("{} JSON 无效：{e}", field.accessible_label))
            })?;
            if !value
                .as_array()
                .is_some_and(|a| (1..=max_items).contains(&a.len()))
            {
                return Err(err());
            }
            Ok(value)
        }
    }
}
/// Generate only changed values. Every value is parsed by the same registry
/// used by the engine, and the whole candidate is then validated by Preset.
pub fn build_delta(
    preset: &Preset,
    values: &BTreeMap<String, String>,
) -> Result<String, DraftError> {
    let mut overrides = BTreeMap::new();
    for f in preset.fields() {
        let Some(text) = values.get(&f.path) else {
            continue;
        };
        let value = parse_value(&f, text)?;
        if value != f.preset {
            if preset.evidence_locked() && f.scope == Scope::Evidence {
                return Err(DraftError::at(&f, "显式策略已锁定此项"));
            }
            overrides.insert(f.path.clone(), value);
        }
    }
    // Return a specific path for the cross-category count invariant.
    let result = overrides
        .get("/search/result_limit")
        .and_then(Value::as_u64)
        .unwrap_or(preset.defaults().search.result_limit as u64);
    let evidence = overrides
        .get("/search/evidence_limit")
        .and_then(Value::as_u64)
        .unwrap_or(preset.defaults().search.evidence_limit as u64);
    if evidence > result {
        return Err(DraftError {
            path: Some("/search/evidence_limit".into()),
            message: "引用条数不能超过检索条数".into(),
        });
    }
    let document = serde_json::to_string_pretty(&serde_json::json!({
        "schema_version":1,"base_policy_id":preset.defaults().evidence.id,"overrides":overrides
    }))
    .map_err(|e| DraftError {
        path: None,
        message: e.to_string(),
    })?;
    preset.apply(&document).map_err(|message| DraftError {
        path: overrides
            .keys()
            .find(|key| {
                let leaf = key.rsplit('/').next().unwrap_or("");
                message.contains(leaf) || message.contains(&key.replace('/', ".")[1..])
            })
            .cloned()
            .or_else(|| {
                if overrides.len() == 1 {
                    overrides.keys().next().cloned()
                } else {
                    None
                }
            }),
        message,
    })?;
    Ok(document)
}
pub fn values_from(fields: &[Field], settings: &Settings) -> BTreeMap<String, String> {
    let json = serde_json::to_value(settings).expect("valid settings");
    fields
        .iter()
        .map(|f| {
            (
                f.path.clone(),
                display_value(f.kind, json.pointer(&f.path).expect("registered field")),
            )
        })
        .collect()
}

/// Compact value for a comparison row, preserving the full JSON in the detail view.
pub fn short_tuning_value(value: &str) -> String {
    if let Ok(serde_json::Value::Array(items)) = serde_json::from_str(value) {
        return format!("{} 项", items.len());
    }
    let mut chars = value.chars();
    let head: String = chars.by_ref().take(36).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_values_count_arrays_and_preserve_unicode_boundaries() {
        assert_eq!(short_tuning_value("0.625"), "0.625");
        assert_eq!(short_tuning_value("[\"甲\", \"乙\"]"), "2 项");
        let source = "法".repeat(42);
        assert_eq!(short_tuning_value(&source), format!("{}…", "法".repeat(36)));
    }

    #[test]
    fn all_45_fields_are_navigable_by_category_and_key() {
        let preset = Preset::load(None).unwrap();
        let fields = preset.fields();
        assert_eq!(fields.len(), 45);
        assert_eq!(CATEGORIES.len(), 11);
        assert!(
            CATEGORIES
                .iter()
                .all(|category| !category.description().trim().is_empty())
        );
        assert!(fields.iter().all(|f| Category::of_field(&f.path).is_some()));
        assert!(Category::Search.matches("evidence_limit", &fields));
        assert!(!Category::Workspace.matches("evidence_limit", &fields));
    }
    #[test]
    fn numeric_draft_validation_retains_inputs_and_only_writes_differences() {
        let preset = Preset::load(None).unwrap();
        let mut values = values_from(&preset.fields(), preset.defaults());
        values.insert("/search/result_limit".into(), "8".into());
        values.insert("/search/evidence_limit".into(), "9".into());
        let err = build_delta(&preset, &values).unwrap_err();
        assert_eq!(err.path.as_deref(), Some("/search/evidence_limit"));
        assert!(err.message.contains("范围"));
        // Both individual limits are in range, but evidence may not exceed results.
        values.insert("/search/result_limit".into(), "7".into());
        values.insert("/search/evidence_limit".into(), "8".into());
        let cross = build_delta(&preset, &values).unwrap_err();
        assert_eq!(cross.path.as_deref(), Some("/search/evidence_limit"));
        assert_eq!(cross.message, "引用条数不能超过检索条数");
        values.insert("/search/result_limit".into(), "8".into());
        values.insert("/search/evidence_limit".into(), String::new());
        assert!(build_delta(&preset, &values).is_err());
        values.insert("/search/evidence_limit".into(), "8".into());
        let candidate = build_delta(&preset, &values).unwrap();
        assert_eq!(preset.apply(&candidate).unwrap().search.evidence_limit, 8);
        let parsed: Value = serde_json::from_str(&candidate).unwrap();
        assert_eq!(parsed["overrides"].as_object().unwrap().len(), 2);
    }
    #[test]
    fn numeric_slider_drafts_share_precise_storage_validation() {
        let integer = Kind::Integer { min: 1, max: 100 };
        for invalid in ["6.5", "1e1", "0", "101", "", "NaN"] {
            assert!(numeric_draft(integer, invalid).is_none(), "{invalid}");
        }
        for valid in [1, 12, 100] {
            assert_eq!(
                numeric_draft(integer, &valid.to_string()).unwrap(),
                serde_json::json!(valid)
            );
        }
        let decimal = Kind::Decimal { min: 0., max: 0.5 };
        assert_eq!(
            numeric_draft(decimal, "0.031234").unwrap(),
            serde_json::json!(0.031_234)
        );
        assert!(numeric_draft(decimal, "0").is_some());
        assert!(numeric_draft(decimal, "0.5").is_some());
        for invalid in ["0.50000001", "-0.00000001", "", "NaN", "inf"] {
            assert!(numeric_draft(decimal, invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn advanced_fields_reject_duplicate_keys_and_duplicate_terms() {
        let preset = Preset::load(None).unwrap();
        let mut values = values_from(&preset.fields(), preset.defaults());
        let codes = "/evidence/lexicons/foreign_jurisdiction_groups";
        values.insert(
            codes.into(),
            r#"[{"code":"aa","code":"bb","aliases":["test"]}]"#.into(),
        );
        assert_eq!(
            build_delta(&preset, &values).unwrap_err().path.as_deref(),
            Some(codes)
        );
        values = values_from(&preset.fields(), preset.defaults());
        let terms = "/evidence/lexicons/latin_stop_words";
        values.insert(terms.into(), r#"["law","law"]"#.into());
        assert!(build_delta(&preset, &values).is_err());
    }
    #[test]
    fn ui_preference_zoom_validation_and_fields_separate_from_tuning() {
        let mut p = UiPreferences {
            zoom_percent: 200,
            ..UiPreferences::default()
        };
        assert!(p.valid());
        p.zoom_percent = 201;
        assert!(!p.valid());
        let json = serde_json::to_string(&p).unwrap();
        assert!(!json.contains("policy") && !json.contains("workspace"));
    }
}
