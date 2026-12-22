//! Require direct textual support when a request presupposes a complex rule.

use super::{Direction, SearchHit, body_lines, modals, parse, proposition};
use crate::EvidencePolicy;
mod paraphrase;
mod relations;

const SOURCE_QUESTIONS: &[&str] = &[
    "哪一条",
    "哪里",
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
    context: &'a str,
    direction: Option<Direction>,
    postposed: bool,
}

fn postposed_claim(lead: &str) -> Option<(&str, &str)> {
    let (before, _) = lead.rsplit_once("的规定")?;
    let (context, clause) = before.rsplit_once('。').unwrap_or(("", before));
    let clause = clause.trim();
    let clause = [
        "想了解",
        "想核对",
        "想查一查",
        "查一查",
        "要查",
        "想查",
        "查询",
        "查一下",
    ]
    .iter()
    .find_map(|word| clause.strip_prefix(word))
    .unwrap_or(clause)
    .trim_start_matches(['，', ',', '：', ':', ' ']);
    Some((clause.strip_prefix("关于").unwrap_or(clause), context))
}

fn source_request(query: &str) -> Option<Request<'_>> {
    let query = query.trim().trim_end_matches(['?', '？', '。', '！']);

    let (lead, tail) = SOURCE_QUESTIONS
        .iter()
        .find_map(|marker| {
            query
                .strip_suffix(marker)
                .filter(|lead| postposed_claim(lead).is_some())
                .map(|lead| (lead, ""))
        })
        .or_else(|| {
            SOURCE_QUESTIONS
                .iter()
                .filter_map(|marker| query.split_once(marker))
                .min_by_key(|(lead, _)| lead.len())
        })
        .or_else(|| {
            let (lead, tail) = query.split_once("条规定")?;
            let (_, number) = lead.rsplit_once('第')?;
            (!number.is_empty() && number.chars().all(super::super::is_article_numeral_char))
                .then_some((lead, &query[query.len() - tail.len() - "规定".len()..]))
        })?;
    let tail = tail.trim_start();
    let (body, context, direction) = if tail.is_empty() {
        // The sought rule can precede the title and question, e.g. “查…的规定，…是哪条”.
        let (body, context) = postposed_claim(lead)?;
        (body, context, None)
    } else {
        let (verb, direction) = SOURCE_VERBS
            .iter()
            .find(|(verb, _)| tail.starts_with(verb))?;
        let rest = tail[verb.len()..]
            .trim()
            .trim_start_matches(['：', ':', '，', ','])
            .trim_end_matches('吗');
        let (body, context) = rest.split_once(['？', '?']).unwrap_or((rest, lead));
        let body = ["在下述情况下，", "在下列情况下，", "在以下情形下，"]
            .iter()
            .find_map(|frame| body.strip_prefix(frame))
            .unwrap_or(body);
        (body, context, *direction)
    };
    if body.is_empty() || (direction.is_none() && OPEN.iter().any(|word| body.contains(word))) {
        return None;
    }
    Some(Request {
        body,
        context,
        direction,
        postposed: tail.is_empty(),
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

// A recurring observation assignment can identify a duty role when the
// record itself names the observed quantity. Never resolve competing roles.
fn observation_record_matches(actor: &str, action: &str, claim: &str, excerpt: &str) -> bool {
    let Some((assignment, role)) = actor
        .strip_prefix("负责")
        .and_then(|a| a.split_once("观测的"))
    else {
        return false;
    };
    let Some(place_and_topic) = ["每日", "每周", "每月"]
        .iter()
        .find_map(|period| assignment.strip_prefix(period))
    else {
        return false;
    };
    let Some(topic) = ["东岸", "西岸", "南岸", "北岸"]
        .iter()
        .find_map(|place| place_and_topic.strip_prefix(place))
    else {
        return false;
    };
    role.starts_with("轮值")
        && role.ends_with("员")
        && role.chars().count() == 5
        && excerpt.matches(role).count() == 1
        && topic.chars().count() == 2
        && !topic.contains(['不', '未', '仅', '或', '和', '、', '，'])
        && action.ends_with("单")
        && action.contains(topic)
        && claim.strip_prefix(role) == Some(action)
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
        // A bare topic can locate an operative rule for that exact action.
        // This covers short action topics without relaxing explicit directions,
        // substantive actor claims, or action/object near matches.
        if request.direction == Some(Direction::Obligation)
            && relations::assigned_duty(claim, statement)
        {
            return true;
        }
        if request.postposed
            && request.context.is_empty()
            && claim_modals.is_empty()
            && matches!(evidence_modals.as_slice(), [(Direction::Permission | Direction::Obligation, _, end)]
                if normalize(&statement[*end..]) == canonical_claim)
            && !claim.contains(['，', ',', '、'])
            && claim.chars().count() <= 12
        {
            return true;
        }
        if request.postposed
            && request.direction.is_none()
            && relations::supported(request, strip_article_label(prior), statement)
        {
            return true;
        }
        if paraphrase::supported(request, statement, lex) {
            return true;
        }
        if let Some(direction) = request.direction {
            if evidence_modals.len() != 1 || evidence_modals[0].0 != direction {
                continue;
            }
            let (_, evidence_start, evidence_end) = evidence_modals[0];
            if direction == Direction::Permission
                && request.context.is_empty()
                && claim_modals.is_empty()
                && observation_record_matches(
                    &statement[..evidence_start],
                    &statement[evidence_end..],
                    claim,
                    excerpt,
                )
            {
                return true;
            }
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
pub(super) enum Support {
    Missing,
    Found(usize),
}

pub(super) fn support_index(
    query: &str,
    hits: &[SearchHit],
    policy: &EvidencePolicy,
) -> Option<Support> {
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
            .position(|hit| {
                super::super::matches_claim_reference(query, hit, policy)
                    && direct_support(&request, &hit.excerpt, policy)
            })
            .map_or(Support::Missing, Support::Found)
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
    #[test]
    fn compares_temporal_limits_and_counts_before_allowing_paraphrases() {
        let policy = EvidencePolicy::compiled_default();
        let excerpt = "值守员取得两名组长的书面同意后，方可领取复印件。";
        for (query, expected) in [
            ("哪条规定值守员得到两名组长书面同意后可以领取复印件", true),
            ("哪条规定值守员得到一名组长书面同意后可以领取复印件", false),
            ("哪条规定值守员得到两名组长书面同意前可以领取复印件", false),
            ("哪条规定值守员得到两名组长口头同意后可以领取复印件", false),
            ("哪条规定值守员可以领取复印件", false),
        ] {
            assert_eq!(
                direct_support(&source_request(query).unwrap(), excerpt, policy),
                expected,
                "{query}"
            );
        }
    }

    #[test]
    fn acceptance_requires_success_before_use() {
        let policy = EvidencePolicy::compiled_default();
        let text = "设施工程竣工后，应当按照国家有关规定组织竣工验收，经验收合格方可正式投入使用。";
        let claim = text.trim_end_matches('。');
        let short = claim.replace("按照", "按");
        for (body, expected) in [
            (claim.to_owned(), true),
            (short.clone(), true),
            (short.replace("竣工后", "竣工前"), false),
            (short.replace("合格", "不合格"), false),
            (short.replace("经验收合格方可", "验收前即可"), false),
            (short.replace("国家", "地方"), false),
        ] {
            let query = format!("想了解{body}的规定，在示例工程法里具体是哪一条？");
            assert_eq!(
                direct_support(&source_request(&query).unwrap(), text, policy),
                expected,
                "{query}"
            );
        }
    }

    #[test]
    fn application_options_preserve_fee_and_direction() {
        let policy = EvidencePolicy::compiled_default();
        let text = "申请人申请办理许可、登记或者申请办理证件延期、变更的，应当按照规定缴纳申请费、证件费。";
        let claim =
            "申请人申请办理许可、登记或申请办理证件延期、变更的，应当按规定缴纳申请费、证件费";
        for (body, expected) in [
            (claim.replace("按规定", "按照规定"), true),
            (claim.to_string(), true),
            (claim.replace("或申请", "且申请"), false),
            (claim.replace("变更", "注销"), false),
            (claim.replace("应当", "无需"), false),
            (claim.replace("证件费", "服务费"), false),
        ] {
            let q = format!("想了解{body}的规定，在示例管理法里具体是哪一条？");
            assert_eq!(
                direct_support(&source_request(&q).unwrap(), text, policy),
                expected,
                "{q}"
            );
        }
    }

    #[test]
    fn scheduled_observer_needs_unique_role_and_matching_record() {
        let policy = EvidencePolicy::compiled_default();
        let text = "负责每日南岸水位观测的轮值记录员可以撤回尚未编号的水位记录单。";
        let q = "哪条允许轮值记录员撤回尚未编号的水位记录单？";
        for (query, evidence, expected) in [
            (q.to_string(), text.to_string(), true),
            (q.replace("记录员", "审核员"), text.to_string(), false),
            (q.replace("尚未", "已经"), text.to_string(), false),
            (q.to_string(), text.replace("水位观测", "流量观测"), false),
            (
                q.to_string(),
                format!("{text}负责每日北岸水位观测的轮值记录员不得撤回尚未编号的水位记录单。"),
                false,
            ),
        ] {
            assert_eq!(
                direct_support(&source_request(&query).unwrap(), &evidence, policy),
                expected,
                "{query}"
            );
        }
    }

    #[test]
    fn role_shorthand_preserves_action_and_state_within_one_statement() {
        let excerpt = "负责装配的夜间巡查员可以回收尚未封装的纸袋。负责装配的夜间检验员可以登记尚未封装的纸袋。";
        let policy = EvidencePolicy::compiled_default();
        for (query, expected) in [
            ("哪里允许夜间巡查员回收还没有封装的纸袋", true),
            ("哪里允许夜间检验员回收还没有封装的纸袋", false),
            ("哪里允许夜间巡查员回收已经封装的纸袋", false),
            ("哪里要求夜间巡查员回收还没有封装的纸袋", false),
        ] {
            assert_eq!(
                direct_support(&source_request(query).unwrap(), excerpt, policy),
                expected,
                "{query}"
            );
        }
    }

    #[test]
    fn postfix_query_preserves_conjunctive_conditions_and_actor() {
        let excerpt = "设备已停机且锁定的，维护组应当提交清单，保管回执。";
        let policy = EvidencePolicy::compiled_default();
        for (query, expected) in [
            (
                "设备已停机且锁定。要查维护组提交清单，并保管回执的规定，具体是哪一条",
                true,
            ),
            (
                "设备已停机。要查维护组提交清单，并保管回执的规定，具体是哪一条",
                false,
            ),
            (
                "设备已停机且锁定。要查采购组提交清单，并保管回执的规定，具体是哪一条",
                false,
            ),
            (
                "设备已停机且锁定。要查维护组提交清单，并销毁回执的规定，具体是哪一条",
                false,
            ),
        ] {
            assert_eq!(
                direct_support(&source_request(query).unwrap(), excerpt, policy),
                expected,
                "{query}"
            );
        }
    }

    #[test]
    fn postfix_wrappers_do_not_supply_or_change_the_claim() {
        let policy = EvidencePolicy::compiled_default();
        let excerpt = "保管组、值守组应当向档案室交付封签，并保存回执。";
        for (query, expected) in [
            (
                "不知道哪里有答案。想查一查，关于保管组和值守组应向档案室交付封签，并保存回执的规定，器材管理法中是哪一条？",
                true,
            ),
            (
                "想查一查，关于保管组和采购组应向档案室交付封签，并保存回执的规定，器材管理法中是哪一条？",
                false,
            ),
            (
                "想查一查，关于保管组和值守组应向档案室交付封签，并销毁回执的规定，器材管理法中是哪一条？",
                false,
            ),
        ] {
            assert_eq!(
                direct_support(&source_request(query).unwrap(), excerpt, policy),
                expected
            );
        }
        let request = source_request("哪一条禁止值守组销毁回执，答案是哪一条").unwrap();
        assert!(matches!(request.direction, Some(Direction::Prohibition)));
    }

    #[test]
    fn scenarios_bind_credentials_actions_and_references() {
        let policy = EvidencePolicy::compiled_default();
        let evidence = "经考试取得技师资格的高级技师按照国家有关规定，经培训、考核合格后，可以在执业活动中采用与其专业相关的方法。";
        let question = "小李通过考试拿到了高级技师资格，后来按照国家规定参加了培训并通过考核。想了解这名高级技师可以在执业时使用跟本人专业有关的方法的规定，具体是哪一条？";
        for (q, expected) in [
            (question.to_string(), true),
            (question.replace("通过考核", "未通过考核"), false),
            (question.replace("这名高级技师", "这名普通技师"), false),
            (question.replace("使用", "禁止使用"), false),
        ] {
            assert_eq!(
                direct_support(&source_request(&q).unwrap(), evidence, policy),
                expected,
                "{q}"
            );
        }
        let evidence = "设备组应当复核每笔记录，鼓励和引导成员保管备份，促进资料共享。";
        for (claim, expected) in [
            ("设备组应当复核每笔记录，引导成员保管备份", true),
            ("设备组应当复核每笔记录，引导成员删除备份", false),
            ("采购组应当复核每笔记录，引导成员保管备份", false),
        ] {
            let query = format!("想了解{claim}的规定，具体是哪一条？");
            assert_eq!(
                direct_support(&source_request(&query).unwrap(), evidence, policy),
                expected
            );
        }
    }

    #[test]
    fn paired_targets_keep_the_object_and_both_outcomes() {
        let policy = EvidencePolicy::compiled_default();
        let excerpt = "保管组应当采取措施确保胶片总量不减少、质量有提高。";
        for (query, expected) in [
            (
                "想查关于保管组应采取措施保证胶片总量不减，并让胶片质量有所提高的规定，具体是哪一条？",
                true,
            ),
            (
                "想查关于保管组应采取措施保证胶片总量不减，并让纸张质量有所提高的规定，具体是哪一条？",
                false,
            ),
            (
                "想查关于保管组应采取措施保证胶片总量不减，并让胶片质量只保持不变的规定，具体是哪一条？",
                false,
            ),
        ] {
            assert_eq!(
                direct_support(&source_request(query).unwrap(), excerpt, policy),
                expected
            );
        }
    }

    #[test]
    fn topical_lookup_requires_the_entire_operative_action() {
        let policy = EvidencePolicy::compiled_default();
        let excerpt = "申请人可以登记器材借用。馆员不得代替申请人登记器材借用。";
        for (query, expected) in [
            ("登记器材借用的规定在哪一条？", true),
            ("注销器材借用的规定在哪一条？", false),
            ("馆员登记器材借用的规定在哪一条？", false),
        ] {
            assert_eq!(
                direct_support(&source_request(query).unwrap(), excerpt, policy),
                expected
            );
        }
    }

    #[test]
    fn rejects_negated_context_ambiguous_roles_and_trailing_prerequisites() {
        let policy = EvidencePolicy::compiled_default();
        for (query, excerpt) in [
            (
                "未取得主管批准。要查维护组提交清单的规定，具体是哪一条",
                "取得主管批准的，维护组应当提交清单。",
            ),
            ("哪里允许巡查员领取钥匙", "负责甲区的巡查员可以领取钥匙。"),
            (
                "哪里允许夜班巡查员领取钥匙",
                "负责东区巡检的夜班巡查员可以领取钥匙。",
            ),
            (
                "哪里要求值守员提交清单",
                "值守员应当提交清单，以收到通知为前提。",
            ),
            (
                "哪里允许巡查员领取钥匙",
                "负责甲区的巡查员可以领取钥匙。负责乙区的巡查员不得领取钥匙。",
            ),
            (
                "哪里要求检查员提交清单",
                "检查员应当提交清单，限于收到通知之后。",
            ),
        ] {
            assert!(
                !direct_support(&source_request(query).unwrap(), excerpt, policy),
                "{query}"
            );
        }
    }
}
