//! Versioned, validated evidence-gate tuning loaded from an app resource.

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const COMPILED_DEFAULT_JSON: &str = include_str!("../../../config/evidence-policy.json");
const MAX_POLICY_ITEMS: usize = 512;
const MAX_TERM_CHARS: usize = 128;

/// A policy parse or validation failure. The caller must not fall back when an
/// explicitly selected or packaged policy file is invalid.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvidencePolicyError {
    message: String,
}

impl EvidencePolicyError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for EvidencePolicyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for EvidencePolicyError {}

/// Tunable evidence-gate parameters. Structural fail-closed guards remain in
/// code; this type only controls their calibrated thresholds and lexicons.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EvidencePolicy {
    pub schema_version: u32,
    pub id: String,
    pub dense: DensePolicy,
    pub cjk_overlap: CjkOverlapPolicy,
    pub latin_overlap: LatinOverlapPolicy,
    pub title_parsing: TitleParsingPolicy,
    pub lexicons: EvidenceLexicons,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DensePolicy {
    /// Threshold overrides keyed by the calibrated embedding model id. An
    /// override applies only when the adapter reports that model calibrated;
    /// uncalibrated models remain uncalibrated.
    pub model_thresholds: BTreeMap<String, f64>,
    pub semantic_only_margin: f64,
    pub polarity_override_margin: f64,
    pub textual_floor_margin: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CjkOverlapPolicy {
    pub strong_min_bigrams: usize,
    pub strong_min_runs: usize,
    pub strong_min_coverage_percent: usize,
    pub strong_exact_phrase_min_bigrams: usize,
    pub strong_exact_phrase_min_coverage_percent: usize,
    pub very_strong_min_bigrams: usize,
    pub very_strong_min_coverage_percent: usize,
    pub very_strong_exact_phrase_min_coverage_percent: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LatinOverlapPolicy {
    pub strong_min_words: usize,
    pub strong_min_coverage_percent: usize,
    pub very_strong_min_words: usize,
    pub very_strong_min_coverage_percent: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TitleParsingPolicy {
    pub min_title_chars: usize,
    pub max_title_chars: usize,
    pub after_nation_max_chars: usize,
    pub before_article_max_chars: usize,
    pub short_at_boundary_max_chars: usize,
    pub boundary_lookahead_chars: usize,
    pub domestic_short_prefix: String,
    pub invalid_legal_title_mentions: Vec<String>,
    pub weak_suffixes: Vec<String>,
    pub authorities: Vec<String>,
    pub context_markers: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceLexicons {
    pub cjk_function_chars: String,
    pub generic_legal_bigrams: Vec<String>,
    pub latin_stop_words: Vec<String>,
    pub foreign_jurisdiction_groups: Vec<ForeignJurisdictionGroup>,
    #[serde(default = "default_impossible_scenario_cues")]
    pub impossible_scenario_cues: Vec<String>,
    pub human_language_cues: Vec<String>,
    pub legal_title_suffixes: Vec<String>,
    pub legal_title_boundaries: Vec<String>,
    pub polarity_cues: Vec<String>,
    #[serde(default = "default_claim_direction")]
    pub claim_direction: ClaimDirectionLexicon,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimDirectionLexicon {
    pub permission: Vec<String>,
    pub prohibition: Vec<String>,
    pub obligation: Vec<String>,
    pub exemption: Vec<String>,
    pub open_questions: Vec<String>,
    pub universal: Vec<String>,
    pub exceptions: Vec<String>,
}

// Older v1 JSON has no direction lexicon. Read just this section, without
// recursively initializing the compiled policy.
fn default_claim_direction() -> ClaimDirectionLexicon {
    let defaults: serde_json::Value = serde_json::from_str(COMPILED_DEFAULT_JSON).unwrap();
    serde_json::from_value(defaults["lexicons"]["claim_direction"].clone()).unwrap()
}

impl ClaimDirectionLexicon {
    fn validate(&self) -> Result<(), EvidencePolicyError> {
        let mut seen = HashSet::new();
        for (name, terms) in [
            ("permission", &self.permission),
            ("prohibition", &self.prohibition),
            ("obligation", &self.obligation),
            ("exemption", &self.exemption),
            ("open_questions", &self.open_questions),
            ("universal", &self.universal),
            ("exceptions", &self.exceptions),
        ] {
            validate_terms(terms, &format!("lexicons.claim_direction.{name}"))?;
            for term in terms {
                if term.chars().count() < 2 || !seen.insert(term) {
                    return Err(invalid(format!(
                        "short or ambiguous claim_direction term: {term:?}"
                    )));
                }
            }
        }
        Ok(())
    }
}

fn default_impossible_scenario_cues() -> Vec<String> {
    [
        "火星",
        "星际",
        "银河系",
        "外星",
        "月球",
        "时间旅行",
        "永动机",
        "太空电梯",
        "曲率引擎",
        "戴森球",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ForeignJurisdictionGroup {
    pub code: String,
    pub aliases: Vec<String>,
}

impl EvidencePolicy {
    /// Parses and validates policy JSON. Unknown fields and invalid bounds are
    /// rejected rather than silently defaulted.
    pub fn from_json_str(json: &str) -> Result<Self, EvidencePolicyError> {
        let policy: Self = serde_json::from_str(json)
            .map_err(|error| EvidencePolicyError::new(format!("invalid JSON: {error}")))?;
        policy.validate()?;
        Ok(policy)
    }

    /// Returns the policy compiled from the same source file that is copied
    /// into portable packages. It is the development/standalone fallback.
    ///
    /// # Panics
    ///
    /// Panics only when the build embeds an invalid
    /// `config/evidence-policy.json`; repository tests reject that condition
    /// before a binary can be shipped.
    #[must_use]
    pub fn compiled_default() -> &'static Self {
        static DEFAULT: OnceLock<EvidencePolicy> = OnceLock::new();
        DEFAULT.get_or_init(|| {
            Self::from_json_str(COMPILED_DEFAULT_JSON)
                .expect("compiled evidence-policy.json must be valid")
        })
    }

    /// Canonical fingerprint of the parsed policy values. JSON formatting and
    /// whitespace do not affect this digest.
    ///
    /// # Panics
    ///
    /// Panics only if serialization of this already-parsed plain policy fails,
    /// which is not expected for a validated finite numeric structure.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        let canonical =
            serde_json::to_vec(self).expect("validated evidence policy must serialize to JSON");
        hex::encode(Sha256::digest(canonical))
    }

    /// Validates semantic bounds that serde's type checks cannot express.
    pub fn validate(&self) -> Result<(), EvidencePolicyError> {
        if self.schema_version != 1 {
            return Err(invalid("schema_version must be 1"));
        }
        validate_identifier(&self.id, "id")?;
        self.dense.validate()?;
        self.cjk_overlap.validate()?;
        self.latin_overlap.validate()?;
        self.title_parsing.validate()?;
        self.lexicons.validate()
    }
}

impl Default for EvidencePolicy {
    fn default() -> Self {
        Self::compiled_default().clone()
    }
}

impl DensePolicy {
    fn validate(&self) -> Result<(), EvidencePolicyError> {
        if self.model_thresholds.is_empty() || self.model_thresholds.len() > 64 {
            return Err(invalid(
                "dense.model_thresholds must contain 1..=64 calibrated model ids",
            ));
        }
        for (model_id, threshold) in &self.model_thresholds {
            validate_term(model_id, "dense.model_thresholds key")?;
            finite_range(*threshold, 0.0, 1.0, "dense.model_thresholds value")?;
            if *threshold + self.polarity_override_margin > 1.0 {
                return Err(invalid(format!(
                    "dense threshold for {model_id:?} plus polarity_override_margin must not exceed 1.0"
                )));
            }
            if *threshold < self.textual_floor_margin {
                return Err(invalid(format!(
                    "dense threshold for {model_id:?} must not be lower than textual_floor_margin"
                )));
            }
        }
        finite_range(
            self.semantic_only_margin,
            0.0,
            0.5,
            "dense.semantic_only_margin",
        )?;
        finite_range(
            self.polarity_override_margin,
            0.0,
            0.5,
            "dense.polarity_override_margin",
        )?;
        finite_range(
            self.textual_floor_margin,
            0.0,
            0.5,
            "dense.textual_floor_margin",
        )?;
        if self.semantic_only_margin > self.polarity_override_margin {
            return Err(invalid(
                "dense.semantic_only_margin must not exceed dense.polarity_override_margin",
            ));
        }
        Ok(())
    }
}

impl CjkOverlapPolicy {
    fn validate(&self) -> Result<(), EvidencePolicyError> {
        bounded_count(
            self.strong_min_bigrams,
            1,
            32,
            "cjk_overlap.strong_min_bigrams",
        )?;
        bounded_count(self.strong_min_runs, 1, 32, "cjk_overlap.strong_min_runs")?;
        percentage(
            self.strong_min_coverage_percent,
            "cjk_overlap.strong_min_coverage_percent",
        )?;
        bounded_count(
            self.strong_exact_phrase_min_bigrams,
            1,
            64,
            "cjk_overlap.strong_exact_phrase_min_bigrams",
        )?;
        percentage(
            self.strong_exact_phrase_min_coverage_percent,
            "cjk_overlap.strong_exact_phrase_min_coverage_percent",
        )?;
        bounded_count(
            self.very_strong_min_bigrams,
            1,
            64,
            "cjk_overlap.very_strong_min_bigrams",
        )?;
        percentage(
            self.very_strong_min_coverage_percent,
            "cjk_overlap.very_strong_min_coverage_percent",
        )?;
        percentage(
            self.very_strong_exact_phrase_min_coverage_percent,
            "cjk_overlap.very_strong_exact_phrase_min_coverage_percent",
        )?;
        if self.very_strong_min_bigrams < self.strong_min_bigrams
            || self.very_strong_min_coverage_percent < self.strong_min_coverage_percent
            || self.very_strong_exact_phrase_min_coverage_percent
                < self.strong_exact_phrase_min_coverage_percent
        {
            return Err(invalid(
                "cjk_overlap very_strong thresholds must not be weaker than strong thresholds",
            ));
        }
        if self.strong_exact_phrase_min_bigrams < self.strong_min_bigrams {
            return Err(invalid(
                "cjk_overlap.strong_exact_phrase_min_bigrams must not be lower than strong_min_bigrams",
            ));
        }
        Ok(())
    }
}

impl LatinOverlapPolicy {
    fn validate(&self) -> Result<(), EvidencePolicyError> {
        bounded_count(
            self.strong_min_words,
            1,
            64,
            "latin_overlap.strong_min_words",
        )?;
        percentage(
            self.strong_min_coverage_percent,
            "latin_overlap.strong_min_coverage_percent",
        )?;
        bounded_count(
            self.very_strong_min_words,
            1,
            64,
            "latin_overlap.very_strong_min_words",
        )?;
        percentage(
            self.very_strong_min_coverage_percent,
            "latin_overlap.very_strong_min_coverage_percent",
        )?;
        if self.very_strong_min_words < self.strong_min_words
            || self.very_strong_min_coverage_percent < self.strong_min_coverage_percent
        {
            return Err(invalid(
                "latin_overlap very_strong thresholds must not be weaker than strong thresholds",
            ));
        }
        Ok(())
    }
}

impl TitleParsingPolicy {
    fn validate(&self) -> Result<(), EvidencePolicyError> {
        bounded_count(
            self.min_title_chars,
            1,
            128,
            "title_parsing.min_title_chars",
        )?;
        bounded_count(
            self.max_title_chars,
            1,
            128,
            "title_parsing.max_title_chars",
        )?;
        if self.min_title_chars > self.max_title_chars {
            return Err(invalid(
                "title_parsing.min_title_chars must not exceed max_title_chars",
            ));
        }
        bounded_count(
            self.after_nation_max_chars,
            1,
            128,
            "title_parsing.after_nation_max_chars",
        )?;
        bounded_count(
            self.before_article_max_chars,
            1,
            128,
            "title_parsing.before_article_max_chars",
        )?;
        bounded_count(
            self.short_at_boundary_max_chars,
            1,
            128,
            "title_parsing.short_at_boundary_max_chars",
        )?;
        bounded_count(
            self.boundary_lookahead_chars,
            1,
            16,
            "title_parsing.boundary_lookahead_chars",
        )?;
        validate_term(
            &self.domestic_short_prefix,
            "title_parsing.domestic_short_prefix",
        )?;
        validate_terms(
            &self.invalid_legal_title_mentions,
            "title_parsing.invalid_legal_title_mentions",
        )?;
        validate_terms(&self.weak_suffixes, "title_parsing.weak_suffixes")?;
        validate_terms(&self.authorities, "title_parsing.authorities")?;
        validate_terms(&self.context_markers, "title_parsing.context_markers")
    }
}

impl EvidenceLexicons {
    fn validate(&self) -> Result<(), EvidencePolicyError> {
        validate_cjk_chars(&self.cjk_function_chars)?;
        validate_terms(
            &self.generic_legal_bigrams,
            "lexicons.generic_legal_bigrams",
        )?;
        for value in &self.generic_legal_bigrams {
            if value.chars().count() < 2 || !value.chars().all(is_cjk) {
                return Err(invalid(format!(
                    "lexicons.generic_legal_bigrams entry must contain at least two CJK characters: {value:?}"
                )));
            }
        }
        validate_terms(&self.latin_stop_words, "lexicons.latin_stop_words")?;
        for value in &self.latin_stop_words {
            if !value.is_ascii()
                || value.to_ascii_lowercase() != *value
                || !value
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric())
            {
                return Err(invalid(format!(
                    "lexicons.latin_stop_words entries must be lowercase ASCII words: {value:?}"
                )));
            }
        }
        validate_terms(&self.human_language_cues, "lexicons.human_language_cues")?;
        validate_terms(
            &self.impossible_scenario_cues,
            "lexicons.impossible_scenario_cues",
        )?;
        for value in &self.impossible_scenario_cues {
            if value.chars().count() < 2 || value.to_lowercase() != *value {
                return Err(invalid(format!(
                    "lexicons.impossible_scenario_cues entries must be lowercase and at least two characters: {value:?}"
                )));
            }
        }
        validate_terms(&self.legal_title_suffixes, "lexicons.legal_title_suffixes")?;
        validate_terms(
            &self.legal_title_boundaries,
            "lexicons.legal_title_boundaries",
        )?;
        validate_terms(&self.polarity_cues, "lexicons.polarity_cues")?;
        self.claim_direction.validate()?;
        for (label, values) in [
            ("lexicons.human_language_cues", &self.human_language_cues),
            ("lexicons.legal_title_suffixes", &self.legal_title_suffixes),
            (
                "lexicons.legal_title_boundaries",
                &self.legal_title_boundaries,
            ),
            ("lexicons.polarity_cues", &self.polarity_cues),
        ] {
            if let Some(value) = values.iter().find(|value| value.to_lowercase() != **value) {
                return Err(invalid(format!(
                    "{label} entries must be lowercase: {value:?}"
                )));
            }
        }
        self.validate_jurisdictions()
    }

    fn validate_jurisdictions(&self) -> Result<(), EvidencePolicyError> {
        if self.foreign_jurisdiction_groups.is_empty()
            || self.foreign_jurisdiction_groups.len() > MAX_POLICY_ITEMS
        {
            return Err(invalid(format!(
                "lexicons.foreign_jurisdiction_groups must contain 1..={MAX_POLICY_ITEMS} entries"
            )));
        }
        let mut codes = HashSet::new();
        for group in &self.foreign_jurisdiction_groups {
            if group.code.len() < 2
                || group.code.len() > 16
                || !group.code.chars().all(|character| {
                    character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-'
                })
            {
                return Err(invalid(format!(
                    "foreign jurisdiction code must be 2..=16 lowercase ASCII letters, digits, or hyphens: {:?}",
                    group.code
                )));
            }
            if !codes.insert(group.code.as_str()) {
                return Err(invalid(format!(
                    "duplicate foreign jurisdiction code: {:?}",
                    group.code
                )));
            }
            let label = format!("foreign jurisdiction {}", group.code);
            validate_terms(&group.aliases, &label)?;
            if let Some(alias) = group
                .aliases
                .iter()
                .find(|alias| alias.to_lowercase() != **alias)
            {
                return Err(invalid(format!(
                    "{label} aliases must be lowercase: {alias:?}"
                )));
            }
        }
        Ok(())
    }
}

fn invalid(message: impl Into<String>) -> EvidencePolicyError {
    EvidencePolicyError::new(message)
}

fn finite_range(
    value: f64,
    minimum: f64,
    maximum: f64,
    label: &str,
) -> Result<(), EvidencePolicyError> {
    if !value.is_finite() || value < minimum || value > maximum {
        return Err(invalid(format!(
            "{label} must be a finite number in {minimum}..={maximum}"
        )));
    }
    Ok(())
}

fn bounded_count(
    value: usize,
    minimum: usize,
    maximum: usize,
    label: &str,
) -> Result<(), EvidencePolicyError> {
    if !(minimum..=maximum).contains(&value) {
        return Err(invalid(format!("{label} must be in {minimum}..={maximum}")));
    }
    Ok(())
}

fn percentage(value: usize, label: &str) -> Result<(), EvidencePolicyError> {
    bounded_count(value, 1, 100, label)
}

fn validate_identifier(value: &str, label: &str) -> Result<(), EvidencePolicyError> {
    if value.is_empty()
        || value.len() > 64
        || !value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_' | b'.')
        })
        || !value.as_bytes()[0].is_ascii_alphanumeric()
    {
        return Err(invalid(format!(
            "{label} must be 1..=64 lowercase ASCII identifier characters and start with a letter or digit"
        )));
    }
    Ok(())
}

fn validate_cjk_chars(value: &str) -> Result<(), EvidencePolicyError> {
    if value.is_empty() || value.chars().count() > MAX_POLICY_ITEMS {
        return Err(invalid(format!(
            "lexicons.cjk_function_chars must contain 1..={MAX_POLICY_ITEMS} CJK characters"
        )));
    }
    for character in value.chars() {
        if !is_cjk(character) {
            return Err(invalid(format!(
                "lexicons.cjk_function_chars contains a non-CJK character: {character:?}"
            )));
        }
    }
    Ok(())
}

fn validate_terms(values: &[String], label: &str) -> Result<(), EvidencePolicyError> {
    if values.is_empty() || values.len() > MAX_POLICY_ITEMS {
        return Err(invalid(format!(
            "{label} must contain 1..={MAX_POLICY_ITEMS} entries"
        )));
    }
    let mut seen = HashSet::new();
    for value in values {
        validate_term(value, label)?;
        if !seen.insert(value.as_str()) {
            return Err(invalid(format!(
                "{label} contains duplicate entry: {value:?}"
            )));
        }
    }
    Ok(())
}

fn validate_term(value: &str, label: &str) -> Result<(), EvidencePolicyError> {
    if value.is_empty()
        || value.trim() != value
        || value.chars().count() > MAX_TERM_CHARS
        || value.chars().any(char::is_control)
    {
        return Err(invalid(format!(
            "{label} contains an empty, untrimmed, control-character, or overlong entry"
        )));
    }
    Ok(())
}

fn is_cjk(character: char) -> bool {
    matches!(
        character as u32,
        0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff
    )
}

#[cfg(test)]
mod tests {
    use super::{EvidencePolicy, EvidencePolicyError};

    #[test]
    fn compiled_default_round_trips_and_has_a_stable_fingerprint() {
        let policy = EvidencePolicy::compiled_default();
        assert_eq!(policy.schema_version, 1);
        assert_eq!(policy.id, "lawkb-refusal-v4");
        assert_eq!(
            policy.dense.model_thresholds.get("BAAI/bge-small-zh-v1.5"),
            Some(&0.605)
        );
        let json = serde_json::to_string_pretty(policy).unwrap();
        let reparsed = EvidencePolicy::from_json_str(&json).unwrap();
        assert_eq!(&reparsed, policy);
        assert_eq!(reparsed.fingerprint(), policy.fingerprint());
        assert_eq!(
            policy.fingerprint(),
            "ee58f238d9d17c0cd7d58ac0e96854eac5d4ad1bd14c61e877fc913477afd56c"
        );
    }

    #[test]
    fn direction_lexicon_defaults_for_old_files_but_rejects_ambiguous_overrides() {
        let policy = EvidencePolicy::compiled_default();
        let mut value = serde_json::to_value(policy).unwrap();
        value["lexicons"]
            .as_object_mut()
            .unwrap()
            .remove("claim_direction");
        assert_eq!(
            &EvidencePolicy::from_json_str(&value.to_string()).unwrap(),
            policy
        );
        let mut invalid = policy.clone();
        invalid
            .lexicons
            .claim_direction
            .prohibition
            .push("允许".into());
        assert!(invalid.validate().is_err());
        let mut invalid = policy.clone();
        invalid.lexicons.claim_direction.permission.clear();
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn older_policy_json_inherits_safe_impossible_scenario_defaults() {
        let policy = EvidencePolicy::compiled_default();
        let mut value = serde_json::to_value(policy).unwrap();
        value["lexicons"]
            .as_object_mut()
            .unwrap()
            .remove("impossible_scenario_cues")
            .unwrap();
        let reparsed = EvidencePolicy::from_json_str(&value.to_string()).unwrap();
        assert_eq!(
            reparsed.lexicons.impossible_scenario_cues,
            policy.lexicons.impossible_scenario_cues
        );
        assert_eq!(reparsed.fingerprint(), policy.fingerprint());
    }

    #[test]
    fn parsing_is_format_independent_and_values_change_the_fingerprint() {
        let compact = serde_json::to_string(EvidencePolicy::compiled_default()).unwrap();
        let compact_policy = EvidencePolicy::from_json_str(&compact).unwrap();
        assert_eq!(
            compact_policy.fingerprint(),
            EvidencePolicy::compiled_default().fingerprint()
        );
        let mut changed = compact_policy;
        *changed
            .dense
            .model_thresholds
            .get_mut("BAAI/bge-small-zh-v1.5")
            .unwrap() += 0.01;
        assert_ne!(
            changed.fingerprint(),
            EvidencePolicy::compiled_default().fingerprint()
        );
    }

    #[test]
    fn malformed_and_unknown_fields_fail_closed() {
        let error = EvidencePolicy::from_json_str("{").unwrap_err();
        assert!(error.message().contains("invalid JSON"));
        let mut value = serde_json::to_value(EvidencePolicy::compiled_default()).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected".into(), true.into());
        let error = EvidencePolicy::from_json_str(&value.to_string()).unwrap_err();
        assert!(error.message().contains("unknown field"));
    }

    #[test]
    fn unsafe_or_inconsistent_values_are_rejected() {
        let base = EvidencePolicy::compiled_default().clone();

        let mut schema = base.clone();
        schema.schema_version = 2;
        assert!(matches!(schema.validate(), Err(EvidencePolicyError { .. })));

        let mut identifier = base.clone();
        identifier.id = "UPPER CASE".into();
        assert!(
            identifier
                .validate()
                .unwrap_err()
                .message()
                .contains("identifier")
        );

        let mut threshold = base.clone();
        *threshold
            .dense
            .model_thresholds
            .get_mut("BAAI/bge-small-zh-v1.5")
            .unwrap() = f64::NAN;
        assert!(
            threshold
                .validate()
                .unwrap_err()
                .message()
                .contains("finite")
        );

        let mut margins = base.clone();
        margins.dense.semantic_only_margin = 0.4;
        margins.dense.polarity_override_margin = 0.1;
        assert!(
            margins
                .validate()
                .unwrap_err()
                .message()
                .contains("semantic_only_margin")
        );

        let mut duplicate = base.clone();
        duplicate.lexicons.latin_stop_words.push("law".into());
        assert!(
            duplicate
                .validate()
                .unwrap_err()
                .message()
                .contains("duplicate")
        );

        let mut duplicate_scenario = base.clone();
        duplicate_scenario
            .lexicons
            .impossible_scenario_cues
            .push("火星".into());
        assert!(
            duplicate_scenario
                .validate()
                .unwrap_err()
                .message()
                .contains("duplicate")
        );

        let mut short_scenario = base.clone();
        short_scenario.lexicons.impossible_scenario_cues = vec!["星".into()];
        assert!(
            short_scenario
                .validate()
                .unwrap_err()
                .message()
                .contains("at least two characters")
        );

        let mut jurisdiction = base;
        jurisdiction.lexicons.foreign_jurisdiction_groups[0].code = "US".into();
        assert!(
            jurisdiction
                .validate()
                .unwrap_err()
                .message()
                .contains("lowercase")
        );
    }
}
