//! Require direct textual support when a request presupposes a complex rule.

use super::{Direction, SearchHit, body_lines, modals, parse, proposition};
use crate::EvidencePolicy;

const SOURCE_QUESTIONS: &[&str] = &[
    "哪一条",
    "哪条",
    "哪一款",
    "哪个条款",
    "哪些条文",
    "哪些条款",
    "哪些规定",
    "哪部法律",
];
const SOURCE_VERBS: &[(&str, Option<Direction>)] = &[
    ("规定", None),
    ("明确", None),
    ("指定", None),
    ("要求", Some(Direction::Obligation)),
    ("允许", Some(Direction::Permission)),
    ("授权", Some(Direction::Permission)),
    ("禁止", Some(Direction::Prohibition)),
    ("豁免", Some(Direction::Exemption)),
];
const OPEN: &[&str] = &[
    "是否",
    "能否",
    "可否",
    "能不能",
    "可不可以",
    "要不要",
    "如何",
    "怎么办",
    "什么",
    "哪些",
    "多久",
    "多少",
    "何时",
    "哪里",
    "哪一",
];
const SENTENCE_ENDS: &[char] = &['。', '；', ';', '！', '!', '？', '?'];
const QUALIFIERS: &[&str] = &[
    "但",
    "除",
    "只有",
    "仅限",
    "另有规定",
    "例外",
    "否则",
    "前提",
    "条件",
];

struct Request<'a> {
    body: &'a str,
    direction: Option<Direction>,
}

fn source_request(query: &str) -> Option<Request<'_>> {
    let query = query.trim().trim_end_matches(['?', '？', '。', '！']);
    let (_, tail) = SOURCE_QUESTIONS
        .iter()
        .filter_map(|marker| query.split_once(marker))
        .min_by_key(|(lead, _)| lead.len())?;
    let tail = tail.trim_start();
    let (verb, direction) = SOURCE_VERBS
        .iter()
        .find(|(verb, _)| tail.starts_with(verb))?;
    let body = tail[verb.len()..]
        .trim()
        .trim_start_matches(['：', ':'])
        .trim_end_matches('吗');
    if body.is_empty() || (direction.is_none() && OPEN.iter().any(|word| body.contains(word))) {
        return None;
    }
    Some(Request {
        body,
        direction: *direction,
    })
}

fn strip_article_label(text: &str) -> &str {
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '#');
    if let Some((number, rest)) = text.strip_prefix('第').and_then(|s| s.split_once('条'))
        && !number.is_empty()
        && number.chars().all(super::super::is_article_numeral_char)
    {
        return rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '：' | ':'));
    }
    text
}

fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '，' | ',' | '、'))
        .collect()
}

fn same_implicit_duty(claim: &str, statement: &str) -> bool {
    statement.match_indices('应').any(|(index, marker)| {
        let after = &statement[index + marker.len()..];
        let Some(claim_after) = claim.strip_prefix(&statement[..index]) else {
            return false;
        };
        after.starts_with(['在', '于', '向', '将', '由', '对']) && after == claim_after
    })
}

fn direct_support(request: &Request<'_>, excerpt: &str, policy: &EvidencePolicy) -> bool {
    // A capped excerpt may omit a qualification.
    if excerpt.chars().count() >= super::super::SEARCH_EXCERPT_CHAR_LIMIT {
        return false;
    }
    let lex = &policy.lexicons.claim_direction;
    let claim = request.body;
    let claim_modals = modals(claim, lex);
    let canonical_claim = normalize(claim);
    if canonical_claim.chars().count() < 4
        || claim_modals
            .iter()
            .any(|&(direction, _, _)| request.direction.is_some_and(|d| d != direction))
    {
        return false;
    }

    let mut statements = body_lines(excerpt)
        .flat_map(|line| line.split_inclusive(SENTENCE_ENDS))
        .map(str::trim)
        .filter(|statement| !statement.is_empty())
        .peekable();
    let mut previous = "";
    while let Some(raw) = statements.next() {
        let prior = previous;
        previous = raw;
        if raw.ends_with(['?', '？'])
            || prior.ends_with(['：', ':'])
            || statements
                .peek()
                .is_some_and(|next| QUALIFIERS.iter().any(|q| next.starts_with(q)))
        {
            continue;
        }
        let statement = strip_article_label(raw.trim_end_matches(SENTENCE_ENDS));
        let evidence_modals = modals(statement, lex);
        if let Some(direction) = request.direction {
            if evidence_modals.len() != 1 || evidence_modals[0].0 != direction {
                continue;
            }
            let (_, evidence_start, _) = evidence_modals[0];
            let matching_modal_position = match claim_modals.as_slice() {
                [] => true,
                &[(_, claim_start, _)] => {
                    normalize(&claim[..claim_start]) == normalize(&statement[..evidence_start])
                }
                _ => false,
            };
            if matching_modal_position
                && normalize(&parse(claim, &claim_modals))
                    == normalize(&parse(statement, &evidence_modals))
            {
                return true;
            }
        } else if normalize(statement) == canonical_claim
            || (claim_modals.is_empty()
                && evidence_modals.is_empty()
                && same_implicit_duty(&canonical_claim, &normalize(statement)))
        {
            return true;
        }
    }
    false
}

/// None defers to the existing checks for short analyzable claims, ordinary
/// article lookups, and questions without a presupposition.
pub(super) fn support(query: &str, hits: &[SearchHit], policy: &EvidencePolicy) -> Option<bool> {
    let request = source_request(query)?;
    let body = request.body;
    let lex = &policy.lexicons.claim_direction;
    let markers = modals(query, lex);
    let complex = request.direction.is_none()
        || body.chars().count() > 22
        || body.contains(['，', ',', '；', ';'])
        || proposition(query, &markers, true).is_none();
    complex.then(|| {
        hits.iter()
            .any(|hit| direct_support(&request, &hit.excerpt, policy))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supports_a_complete_long_claim_with_matching_direction() {
        let policy = EvidencePolicy::compiled_default();
        let query = "器材管理办法哪一条要求设备保养组完成每周传感器巡检后向档案室提交校验清单";
        let text = "第九条 设备保养组完成每周传感器巡检后，应当向档案室提交校验清单。";
        let request = source_request(query).unwrap();
        assert!(direct_support(&request, text, policy));
        for candidate in [
            "设备采购组完成每周传感器巡检后，应当向档案室提交校验清单。",
            "设备保养组完成每周传感器巡检后，可以向档案室提交校验清单。",
            "设备保养组完成每周传感器巡检后。向档案室提交校验清单是领取组的义务。",
            "设备保养组完成每周传感器巡检后，应当向档案室提交校验清单。但紧急调试期间除外。",
            "设备保养组完成每周传感器巡检后，应当向档案室提交校验清单？",
        ] {
            assert!(!direct_support(&request, candidate, policy), "{candidate}");
        }
    }

    #[test]
    fn distinguishes_open_questions_and_plain_article_references_from_claims() {
        assert!(source_request("哪一条规定维修员是否需要提交材料").is_none());
        assert!(source_request("器材管理办法第九条").is_none());
        assert!(source_request("能告诉我哪一条要求维修员提交材料吗？").is_some());
        assert!(source_request("哪一条规定维修员代替采购员签收货物").is_some());
    }
}
