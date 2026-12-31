//! Desktop-only presentation of the application's string-valued search notices.
//! The original `SearchOutcome` (including source paths) is retained for the
//! CLI, API and auditing; only the chat rendering is changed.

use std::borrow::Cow;
use std::sync::LazyLock;

use lawkb_app::EvidencePolicy;

static DEFAULT_POLICY_FINGERPRINT: LazyLock<String> =
    LazyLock::new(|| EvidencePolicy::compiled_default().fingerprint());

pub(crate) struct NoticePresentation<'a> {
    /// Only actionable user-facing states belong in the collapsed conversation.
    pub(crate) summary: Option<&'static str>,
    /// Additional information displayed only when retrieval details are expanded.
    pub(crate) detail: Cow<'a, str>,
}

pub(crate) fn present(notice: &str) -> NoticePresentation<'_> {
    if let Some(policy) = notice.strip_prefix("evidence policy override: ") {
        return policy_notice(policy);
    }
    let summary = if notice.starts_with("evidence sufficient:")
        || notice.starts_with("insufficient evidence:")
        || notice.starts_with("metadata filters applied:")
        || notice == "lexical-only retrieval requested; dense/RRF disabled"
    {
        // The result area already distinguishes no matches and insufficient
        // evidence in Chinese and displays the retrieval mode in details.
        None
    } else if notice.starts_with("embedding unavailable (") {
        Some("向量检索不可用，本次已降级为仅词法检索。")
    } else if notice.starts_with("hybrid retrieval unavailable:") {
        Some("混合检索不可用，本次仅显示精确匹配的本地资料。")
    } else if notice.starts_with("ambiguous exact match:") {
        Some("匹配到多个法规版本，请核对标题和效力日期。")
    } else if notice == "exact title matched, but the requested article was not found" {
        Some("已匹配法规标题，但未找到指定条文。")
    } else {
        // An unrecognized future notice might be a safety warning. Do not
        // silently hide it or render its potentially private raw data by default.
        Some("检索存在其他提示，请展开检索详情查看。")
    };
    NoticePresentation {
        summary,
        detail: Cow::Borrowed(notice),
    }
}

fn policy_notice(payload: &str) -> NoticePresentation<'_> {
    // The app emits a validated ID, canonical hash and a trailing local source
    // path. Only the ID and hash are useful in this UI; never render that path.
    let metadata = payload
        .split_once(" source=")
        .and_then(|(metadata, _)| metadata.split_once(" sha256:"));
    let Some((id, fingerprint)) = metadata.filter(|(id, fingerprint)| {
        !id.is_empty()
            && id.len() <= 64
            && id.as_bytes()[0].is_ascii_alphanumeric()
            && id.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'-' | b'_' | b'.')
            })
            && fingerprint.len() == 64
            && fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit())
    }) else {
        return NoticePresentation {
            summary: Some("无法识别当前证据策略的诊断信息，请展开检索详情。"),
            detail: Cow::Borrowed("证据策略诊断格式无效。"),
        };
    };
    let default = fingerprint.eq_ignore_ascii_case(DEFAULT_POLICY_FINGERPRINT.as_str());
    NoticePresentation {
        // A packaged copy of the embedded policy is routine, but a genuinely
        // different canonical policy is worth a visible, localized warning.
        summary: (!default).then_some("当前证据策略与内置默认规则不同，请核对检索详情。"),
        detail: Cow::Owned(format!("证据策略：{id} · SHA-256 {fingerprint}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packaged_default_policy_is_detail_only_and_never_contains_its_path() {
        let id = &EvidencePolicy::compiled_default().id;
        let fingerprint = DEFAULT_POLICY_FINGERPRINT.as_str();
        let notice = format!(
            r"evidence policy override: {id} sha256:{fingerprint} source=D:\Private Folder\config\evidence-policy.json"
        );
        let shown = present(&notice);
        assert_eq!(shown.summary, None);
        assert_eq!(
            shown.detail,
            format!("证据策略：{id} · SHA-256 {fingerprint}")
        );
        assert!(!shown.detail.contains("Private Folder"));
    }

    #[test]
    fn different_or_malformed_policy_warns_without_exposing_absolute_paths() {
        let different = "0".repeat(64);
        let notice = format!(
            "evidence policy override: custom-policy sha256:{different} source=/private/config.json"
        );
        let shown = present(&notice);
        assert_eq!(
            shown.summary,
            Some("当前证据策略与内置默认规则不同，请核对检索详情。")
        );
        assert_eq!(
            shown.detail,
            format!("证据策略：custom-policy · SHA-256 {different}")
        );
        let invalid = present("evidence policy override: /private/config.json source=/secret");
        assert_eq!(
            invalid.summary,
            Some("无法识别当前证据策略的诊断信息，请展开检索详情。")
        );
        assert_eq!(invalid.detail, "证据策略诊断格式无效。");
    }

    #[test]
    fn routine_and_refusal_diagnostics_are_detail_only() {
        let notices = [
            "evidence sufficient: deterministic lexical/textual evidence accepted",
            "insufficient evidence: query names a jurisdiction that retrieved evidence does not support",
            "metadata filters applied: jurisdiction=CN",
            "lexical-only retrieval requested; dense/RRF disabled",
        ];
        for notice in notices {
            let shown = present(notice);
            assert_eq!(shown.summary, None, "{notice}");
            assert_eq!(shown.detail, notice);
        }
    }

    #[test]
    fn retrieval_fallback_and_version_warnings_remain_visible() {
        let notices = [
            (
                r"embedding unavailable (D:\private\model missing); using BM25 lexical-only retrieval",
                "向量检索不可用，本次已降级为仅词法检索。",
            ),
            (
                "hybrid retrieval unavailable: no active index generation",
                "混合检索不可用，本次仅显示精确匹配的本地资料。",
            ),
            (
                "ambiguous exact match: 2 versions match the title; refine the title or date",
                "匹配到多个法规版本，请核对标题和效力日期。",
            ),
            (
                "exact title matched, but the requested article was not found",
                "已匹配法规标题，但未找到指定条文。",
            ),
            (
                "unknown future warning: source=/private/path",
                "检索存在其他提示，请展开检索详情查看。",
            ),
        ];
        for (notice, summary) in notices {
            let shown = present(notice);
            assert_eq!(shown.summary, Some(summary), "{notice}");
            assert_eq!(shown.detail, notice);
        }
    }
}
