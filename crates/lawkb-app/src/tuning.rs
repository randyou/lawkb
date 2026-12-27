//! Desktop-only configuration. Nothing here reads a user file implicitly.
mod request;
use crate::{
    EvidencePolicy,
    answer::{DEFAULT_EVIDENCE_LIMIT, MAX_EVIDENCE_LIMIT},
};
pub use request::{Calibration, DesktopAnswerPreview, RequestInfo, RequestSnapshot};
use serde::{
    Deserialize, Serialize,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    path::Path,
};

pub const DEFAULT_RESULT_LIMIT: usize = 10;
const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SearchSettings {
    pub result_limit: usize,
    pub evidence_limit: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    pub schema_version: u32,
    pub search: SearchSettings,
    pub evidence: EvidencePolicy,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Scope {
    Desktop,
    Evidence,
}
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum AppliesAt {
    NextSearch,
    NextAnswer,
    NextSearchOrAnswer,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Integer { min: usize, max: usize },
    Decimal { min: f64, max: f64 },
    Text { max_chars: usize },
    Terms { max_items: usize },
    Jurisdictions { max_items: usize },
}
#[derive(Debug)]
pub struct Field {
    pub path: String,
    pub group: &'static str,
    pub accessible_label: String,
    pub scope: Scope,
    pub applies_at: AppliesAt,
    pub kind: Kind,
    pub preset: Value,
}

#[derive(Debug)]
pub struct Preset {
    defaults: Settings,
    locked: bool,
}
impl Preset {
    /// Explicit file and environment selections take precedence over desktop edits.
    pub fn load(explicit: Option<&Path>) -> lawkb_engine::Result<Self> {
        let loaded = crate::evidence_policy::resolve_evidence_policy(explicit)?;
        Ok(Self::new(loaded.policy, loaded.locked))
    }
    fn new(evidence: EvidencePolicy, locked: bool) -> Self {
        Self {
            defaults: Settings {
                schema_version: VERSION,
                search: SearchSettings {
                    result_limit: DEFAULT_RESULT_LIMIT,
                    evidence_limit: DEFAULT_EVIDENCE_LIMIT,
                },
                evidence,
            },
            locked,
        }
    }
    pub fn defaults(&self) -> &Settings {
        &self.defaults
    }
    pub fn evidence_locked(&self) -> bool {
        self.locked
    }
    /// Lists the editable fields and strict constraints.
    ///
    /// # Panics
    /// Panics only if the validated internal settings cannot be serialized.
    pub fn fields(&self) -> Vec<Field> {
        let mut fields = Vec::new();
        collect(
            &serde_json::to_value(&self.defaults).expect("validated settings"),
            "",
            &mut fields,
        );
        fields
    }
    /// Preview an explicitly selected older format. No files are changed.
    /// Renames are simultaneous, so a destination cannot silently overwrite
    /// a value already supplied by the document or by another old key.
    pub fn migrate(
        &self,
        json: &str,
        from_version: u32,
        renames: &[(&str, &str)],
    ) -> Result<String, String> {
        let mut delta = Delta::parse(json)?;
        if from_version >= VERSION || delta.schema_version != from_version {
            return Err("没有匹配的旧版调优迁移规则".into());
        }
        let mut mapping = BTreeMap::new();
        let fields = self.fields();
        for &(old, new) in renames {
            if mapping.insert(old, new).is_some() || !fields.iter().any(|f| f.path == new) {
                return Err(format!("无效的迁移规则 {old} → {new}"));
            }
        }
        let mut migrated = BTreeMap::new();
        for (path, value) in delta.overrides {
            let target = mapping.get(path.as_str()).copied().unwrap_or(&path);
            if migrated.insert(target.to_owned(), value).is_some() {
                return Err(format!("调优键冲突，请先核对 {target}"));
            }
        }
        delta.overrides = migrated;
        delta.schema_version = VERSION;
        let candidate = serde_json::to_string_pretty(&delta).map_err(|e| e.to_string())?;
        self.apply(&candidate)?;
        Ok(candidate)
    }

    pub fn apply(&self, json: &str) -> Result<Settings, String> {
        let delta = Delta::parse(json)?;
        if delta.schema_version != VERSION {
            return Err("不支持的调优版本".into());
        }
        if delta.base_policy_id != self.defaults.evidence.id {
            return Err("基准策略不匹配".into());
        }
        let fields = self.fields();
        let mut merged = serde_json::to_value(&self.defaults).map_err(|e| e.to_string())?;
        for (path, value) in delta.overrides {
            // Match canonical encoded paths before resolving pointers. No sub-list edits.
            let field = fields
                .iter()
                .find(|f| f.path == path)
                .ok_or_else(|| format!("未知调优项 {path}"))?;
            if self.locked && field.scope == Scope::Evidence {
                return Err("显式证据策略已锁定".into());
            }
            let valid = match field.kind {
                Kind::Integer { min, max } => value
                    .as_u64()
                    .is_some_and(|n| (min as u64..=max as u64).contains(&n)),
                Kind::Decimal { min, max } => {
                    value.as_f64().is_some_and(|n| (min..=max).contains(&n))
                }
                Kind::Text { max_chars } => value
                    .as_str()
                    .is_some_and(|v| (1..=max_chars).contains(&v.chars().count())),
                Kind::Terms { max_items } | Kind::Jurisdictions { max_items } => value
                    .as_array()
                    .is_some_and(|v| (1..=max_items).contains(&v.len())),
            };
            if !valid {
                return Err(format!("{} 的类型或范围不正确", field.accessible_label));
            }
            *merged
                .pointer_mut(&path)
                .ok_or_else(|| format!("无效路径 {path}"))? = value;
        }
        let settings: Settings = serde_json::from_value(merged).map_err(|e| e.to_string())?;
        if settings.search.evidence_limit > settings.search.result_limit {
            return Err("回答引用上限不能超过检索结果数".into());
        }
        settings.evidence.validate().map_err(|e| e.to_string())?;
        Ok(settings)
    }
}
/// Parse an advanced field value without silently folding duplicate object keys.
/// The same duplicate/size protection is used by the complete difference file.
pub fn parse_unique_value(json: &str) -> Result<Value, String> {
    if json.len() > 1024 * 1024 {
        return Err("调优字段超过 1 MiB".into());
    }
    serde_json::from_str::<UniqueKeys>(json).map_err(|e| e.to_string())?;
    serde_json::from_str(json).map_err(|e| e.to_string())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Delta {
    schema_version: u32,
    base_policy_id: String,
    overrides: BTreeMap<String, Value>,
}

impl Delta {
    fn parse(json: &str) -> Result<Self, String> {
        if json.len() > 1024 * 1024 {
            return Err("调优文件超过 1 MiB".into());
        }
        if !json.trim_start().starts_with('{') {
            return Err("调优文件必须是 JSON 对象".into());
        }
        // Value would silently discard duplicate keys, including those inside list items.
        serde_json::from_str::<UniqueKeys>(json).map_err(|e| e.to_string())?;
        serde_json::from_str(json).map_err(|e| e.to_string())
    }
}

fn collect(value: &Value, parent: &str, fields: &mut Vec<Field>) {
    let Some(object) = value.as_object() else {
        return;
    };
    let models = parent == "/evidence/dense/model_thresholds";
    for (key, v) in object {
        if !models && matches!(key.as_str(), "id" | "schema_version") {
            continue;
        }
        let path = format!("{parent}/{}", key.replace('~', "~0").replace('/', "~1"));
        if v.is_object() {
            collect(v, &path, fields);
            continue;
        }
        let section = parent.split('/').nth(2).unwrap_or("search");
        let group = match section {
            "search" => "检索",
            "dense" => "证据",
            "cjk_overlap" => "中文匹配",
            "latin_overlap" => "拉丁文匹配",
            "title_parsing" => "法名解析",
            "lexicons" => "词表",
            _ => unreachable!("unknown policy group"),
        };
        let (scope, applies_at) = match path.as_str() {
            "/search/result_limit" => (Scope::Desktop, AppliesAt::NextSearch),
            "/search/evidence_limit" => (Scope::Desktop, AppliesAt::NextAnswer),
            _ => (Scope::Evidence, AppliesAt::NextSearchOrAnswer),
        };
        let kind = if models {
            Kind::Decimal { min: 0., max: 1. }
        } else if section == "dense" {
            Kind::Decimal { min: 0., max: 0.5 }
        } else if v.is_array() {
            if key == "foreign_jurisdiction_groups" {
                Kind::Jurisdictions { max_items: 512 }
            } else {
                Kind::Terms { max_items: 512 }
            }
        } else if v.is_string() {
            Kind::Text {
                max_chars: if key == "cjk_function_chars" {
                    512
                } else {
                    128
                },
            }
        } else {
            Kind::Integer {
                min: 1,
                max: match key.as_str() {
                    "evidence_limit" => MAX_EVIDENCE_LIMIT,
                    "result_limit" => 100,
                    "strong_min_bigrams" | "strong_min_runs" => 32,
                    "boundary_lookahead_chars" => 16,
                    k if k.ends_with("_percent") => 100,
                    _ if section == "title_parsing" => 128,
                    _ => 64,
                },
            }
        };
        let label = if models {
            format!("语义相似度阈值 {key}")
        } else {
            label(key).to_owned()
        };
        fields.push(Field {
            path,
            group,
            accessible_label: format!("{group} · {label}"),
            scope,
            applies_at,
            kind,
            preset: v.clone(),
        });
    }
}
fn label(key: &str) -> &str {
    match key {
        "result_limit" => "检索结果数",
        "evidence_limit" => "回答引用上限",
        "semantic_only_margin" => "纯语义命中余量",
        "polarity_override_margin" => "方向冲突判定余量",
        "textual_floor_margin" => "文本匹配下限余量",
        "strong_min_bigrams" => "强匹配 · 最少二元组",
        "strong_min_runs" => "强匹配 · 最少连续片段",
        "strong_min_coverage_percent" => "强匹配 · 最低覆盖率 (%)",
        "strong_exact_phrase_min_bigrams" => "短语强匹配 · 最少二元组",
        "strong_exact_phrase_min_coverage_percent" => "短语强匹配 · 最低覆盖率 (%)",
        "very_strong_min_bigrams" => "极强匹配 · 最少二元组",
        "very_strong_min_coverage_percent" => "极强匹配 · 最低覆盖率 (%)",
        "very_strong_exact_phrase_min_coverage_percent" => "短语极强匹配 · 最低覆盖率 (%)",
        "strong_min_words" => "强匹配 · 最少单词",
        "very_strong_min_words" => "极强匹配 · 最少单词",
        "min_title_chars" => "法名最短字数",
        "max_title_chars" => "法名最长字数",
        "after_nation_max_chars" => "国家名后最大字数",
        "before_article_max_chars" => "条号前最大字数",
        "short_at_boundary_max_chars" => "边界短名最大字数",
        "boundary_lookahead_chars" => "边界向后检查字数",
        "domestic_short_prefix" => "国内法简称前缀",
        "invalid_legal_title_mentions" => "排除的泛称",
        "weak_suffixes" => "弱后缀",
        "authorities" => "发文机关",
        "context_markers" => "上下文标记",
        "cjk_function_chars" => "中文虚词字符",
        "generic_legal_bigrams" => "法律通用二元组",
        "latin_stop_words" => "拉丁文停用词",
        "foreign_jurisdiction_groups" => "其他法域及别名",
        "impossible_scenario_cues" => "虚构情境提示词",
        "human_language_cues" => "自然语言提示词",
        "legal_title_suffixes" => "法名后缀",
        "legal_title_boundaries" => "法名边界",
        "permission" => "许可",
        "prohibition" => "禁止",
        "obligation" => "义务",
        "exemption" => "豁免",
        "open_questions" => "开放式提问",
        "universal" => "绝对化主张",
        "exceptions" => "例外情形",
        "polarity_cues" => "方向提示词",
        _ => key,
    }
}

struct UniqueKeys;
impl<'de> Deserialize<'de> for UniqueKeys {
    fn deserialize<D: de::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(Self)
    }
}
impl<'de> Visitor<'de> for UniqueKeys {
    type Value = Self;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("无重复键的 JSON")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if !seen.insert(key) {
                return Err(de::Error::custom("重复的配置键"));
            }
            map.next_value::<UniqueKeys>()?;
        }
        Ok(self)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        while seq.next_element::<UniqueKeys>()?.is_some() {}
        Ok(self)
    }
    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self, E> {
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn preset() -> Preset {
        Preset::new(EvidencePolicy::compiled_default().clone(), false)
    }
    fn delta(overrides: &Value) -> String {
        json!({"schema_version":1,"base_policy_id":EvidencePolicy::compiled_default().id,"overrides":overrides}).to_string()
    }

    #[test]
    fn registry_covers_real_defaults_and_round_trips() {
        let p = preset();
        let doc: Value = serde_json::from_str(include_str!(
            "../../../docs/design/v0.2.0/tuning.defaults.json"
        ))
        .unwrap();
        assert_eq!(serde_json::to_value(p.defaults()).unwrap(), doc);
        let fields = p.fields();
        assert_eq!(fields.len(), 45);
        assert_eq!(
            fields.iter().filter(|f| f.scope == Scope::Evidence).count(),
            43
        );
        let mut labels = BTreeSet::new();
        let mut all = serde_json::Map::new();
        for f in fields {
            assert!(labels.insert(f.accessible_label.clone()));
            assert!(!f.accessible_label.contains('_'));
            assert_eq!(doc.pointer(&f.path), Some(&f.preset));
            assert!(all.insert(f.path, f.preset).is_none());
        }
        assert_eq!(&p.apply(&delta(&Value::Object(all))).unwrap(), p.defaults());
        let example = p
            .apply(include_str!(
                "../../../docs/design/v0.2.0/tuning.user.example.json"
            ))
            .unwrap();
        assert_eq!(example.search.result_limit, 15);
        assert_eq!(
            example.evidence.dense.model_thresholds["BAAI/bge-small-zh-v1.5"],
            0.625
        );
    }

    #[test]
    fn validates_search_and_engine_constraints_together() {
        let p = preset();
        for (n, k, ok) in [
            (1, 1, true),
            (1, 2, false),
            (8, 8, true),
            (10, 9, false),
            (100, 6, true),
            (101, 6, false),
            (0, 0, false),
        ] {
            assert_eq!(
                p.apply(&delta(
                    &json!({"/search/result_limit":n,"/search/evidence_limit":k})
                ))
                .is_ok(),
                ok
            );
        }
        for bad in [
            json!({"/search/result_limit":6.5}),
            json!({"/search/result_limit":"10"}),
            json!({"/evidence/id":"other"}),
            json!({"/search/invalid":1}),
            json!({"/evidence/title_parsing/min_title_chars":49}),
            json!({"/evidence/lexicons/latin_stop_words":["law","law"]}),
            json!({"/evidence/lexicons/latin_stop_words/0":"a"}),
            json!({"/evidence/lexicons/latin_stop_words":[]}),
            json!({"/evidence/dense/model_thresholds/BAAI/bge-small-zh-v1.5":0.4}),
            json!({"/evidence/dense/model_thresholds/unknown":0.4}),
            json!({"/evidence/dense/model_thresholds/BAAI~1bge-small-zh-v1.5":1.1}),
        ] {
            assert!(p.apply(&delta(&bad)).is_err(), "{bad}");
        }
    }
    #[test]
    fn rejects_ambiguous_or_stale_documents() {
        let s = delta(&json!({}));
        for bad in [
            r#"[1,"lawkb-refusal-v4",{}]"#.to_owned(),
            s.replace("lawkb-refusal-v4", "other"),
            s.replace("version\":1", "version\":2"),
            s.replace(
                "{}",
                r#"{"/search/result_limit":7,"/search/result_limit":8}"#,
            ),
            s.replace(
                "{}",
                r#"{"/evidence/lexicons/foreign_jurisdiction_groups":[
                {"code":"aa","code":"bb","aliases":["test"]}
            ]}"#,
            ),
            s.replacen('{', r#"{"extra":1,"#, 1),
            s.replacen('{', r#"{"schema_version":1,"#, 1),
        ] {
            assert!(preset().apply(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn model_ids_are_opaque_even_when_they_contain_pointer_escapes() {
        let mut p = preset();
        p.defaults
            .evidence
            .dense
            .model_thresholds
            .insert("a~/b".into(), 0.6);
        let settings = p
            .apply(&delta(
                &json!({"/evidence/dense/model_thresholds/a~0~1b":0.65}),
            ))
            .unwrap();
        assert_eq!(settings.evidence.dense.model_thresholds["a~/b"], 0.65);
        assert!(
            p.apply(&delta(
                &json!({"/evidence/dense/model_thresholds/a~~1b":0.65})
            ))
            .is_err()
        );
    }

    #[test]
    fn explicit_policy_is_locked_and_never_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("policy.json");
        std::fs::write(&path, "{}").unwrap();
        assert!(Preset::load(Some(&path)).is_err());
        std::fs::write(
            &path,
            serde_json::to_vec(EvidencePolicy::compiled_default()).unwrap(),
        )
        .unwrap();
        let p = Preset::load(Some(&path)).unwrap();
        assert!(p.evidence_locked());
        assert!(
            p.apply(&delta(&json!({"/evidence/dense/semantic_only_margin":0.1})))
                .is_err()
        );
        assert!(p.apply(&delta(&json!({"/search/result_limit":20}))).is_ok());
    }

    #[test]
    fn migrations_reject_ambiguous_documents_and_revalidate_the_result() {
        let p = preset();
        let legacy = delta(&json!({"/old":12})).replace("version\":1", "version\":0");
        let rules = [("/old", "/search/result_limit")];
        for bad in [
            legacy.replace("12", "1000"),
            legacy.replace("12", r#"12,"/old":10"#),
            legacy.replace("lawkb-refusal-v4", "unknown"),
            legacy.replace("/old", "/unknown"),
            legacy.replace("version\":0", "version\":99"),
        ] {
            assert!(p.migrate(&bad, 0, &rules).is_err());
        }
        assert!(p.migrate(&legacy, 0, &[rules[0], rules[0]]).is_err());
        assert!(p.migrate(&legacy, 0, &[("/old", "/unknown")]).is_err());
        assert!(p.migrate(&legacy, 0, &rules).is_ok());
    }
}
