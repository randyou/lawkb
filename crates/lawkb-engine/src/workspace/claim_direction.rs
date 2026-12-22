//! Check presuppositions and identify the supporting candidate.
mod complex_claim;

use super::{EvidencePolicy, SearchHit, distinctive_cjk_bigrams};
use crate::ClaimDirectionLexicon;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Direction {
    Permission,
    Prohibition,
    Obligation,
    Exemption,
}

fn contains(text: &str, terms: &[String]) -> bool {
    terms.iter().any(|term| text.contains(term))
}

fn body_lines(excerpt: &str) -> impl Iterator<Item = &str> {
    excerpt
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
}

// Longest match first: 不允许 cannot also count as 允许.
fn modals(text: &str, lex: &ClaimDirectionLexicon) -> Vec<(Direction, usize, usize)> {
    let groups = [
        (Direction::Permission, &lex.permission),
        (Direction::Prohibition, &lex.prohibition),
        (Direction::Obligation, &lex.obligation),
        (Direction::Exemption, &lex.exemption),
    ];
    let mut found = Vec::new();
    let mut end = 0;
    for (i, _) in text.char_indices() {
        if i < end {
            continue;
        }
        let rest = &text[i..];
        if rest.starts_with("许可证")
            || rest.starts_with("许可有效期")
            || rest.starts_with("许可申请")
            || (rest.starts_with("有权") && text[..i].ends_with('所'))
            || (rest.starts_with("许可") && text[..i].ends_with("行政"))
            || rest == "要求"
        {
            continue;
        }
        if let Some((direction, term)) = groups
            .iter()
            .flat_map(|(d, terms)| terms.iter().map(move |term| (*d, term)))
            .filter(|(_, term)| rest.starts_with(term.as_str()))
            .max_by_key(|(_, term)| term.len())
        {
            end = i + term.len();
            found.push((direction, i, end));
        }
    }
    found
}

fn parse(text: &str, modals: &[(Direction, usize, usize)]) -> String {
    let mut topic = String::new();
    let mut end = 0;
    for &(_, start, next) in modals {
        topic.push_str(&text[end..start]);
        topic.push(' ');
        end = next;
    }
    topic.push_str(&text[end..]);
    topic
}

// Only analyze compact, explicit actor–action clauses. Treat unfamiliar verbs
// or complex subjects as unparsed, rather than guessing grammatical roles.
const ACTIONS: &[&str] = &[
    "拒绝", "调整", "修改", "取消", "查看", "查阅", "预约", "申请", "提交", "办理", "受理", "批准",
    "登记", "借用", "使用", "归还", "领取", "签发", "签署", "签订", "保存", "保管", "销毁", "公开",
    "公布", "发布", "披露", "转让", "出租", "出售", "复制", "拍摄", "录制", "进入", "参加", "参与",
    "表决", "提出", "支付", "收取", "缴纳", "返还", "撤销", "要求", "携带", "执行", "传阅", "交付",
    "接收", "核验", "移交", "送达", "续借", "下载", "上传", "编制", "制作", "通知", "更换", "撤回",
    "清洁", "锁好", "展示", "发放", "发起", "删除", "审核", "核准", "核对", "推荐", "阅读", "检查",
    "标记", "开启", "关闭", "调用", "签收", "发送", "分发", "延长", "缩短", "修订", "查询", "导出",
    "撤下", "拆除", "整理", "制定", "设立", "决定", "制止", "责令", "组织", "任命", "提请", "提起",
    "指定", "审查", "采取", "调查", "审批", "接受", "延期", "变更", "终止", "解除", "调取", "没收",
    "确认",
];

#[derive(Clone, Copy)]
struct Proposition<'a> {
    actor: &'a str,
    action: &'a str,
    object: &'a str,
}

fn simple_actor(text: &str) -> Option<&str> {
    let text = text.trim().trim_end_matches(['只', '仅', '均']);
    let count = text.chars().count();
    ((2..=12).contains(&count)
        && text.chars().all(|ch| super::is_cjk(ch) || ch == '、')
        && ![
            "任何情况",
            "未经",
            "经批准",
            "之前",
            "之后",
            "代替",
            "委托",
            "如果",
            "一律",
            "无条件",
            "负责",
            "可以",
            "应当",
            "的",
        ]
        .iter()
        .any(|part| text.contains(part))
        && !text.starts_with(['对', '在', '由', '就', '向', '将', '把', '哪']))
    .then_some(text)
}

fn proposition<'a>(
    text: &'a str,
    markers: &[(Direction, usize, usize)],
    query: bool,
) -> Option<Proposition<'a>> {
    let [(_, start, end)] = markers else {
        return None;
    };
    let left = text[..*start].trim();
    let right = text[*end..].trim_start();
    let right = right
        .strip_suffix("的依据")
        .or_else(|| right.strip_suffix("的规定"))
        .or_else(|| right.strip_suffix("的条款"))
        .unwrap_or(right);
    let action_at = |part: &str| {
        ACTIONS
            .iter()
            .copied()
            .find(|action| part.starts_with(action))
    };
    let actor_after_modal = left.is_empty()
        || (query
            && ["哪条", "哪一条", "哪些条", "哪些规定", "哪些法律"]
                .iter()
                .any(|prefix| left.starts_with(prefix) && left.chars().count() <= 10));
    // Askers may put the actor after the modal. Recognize that framing before
    // scanning for the verb so "允许申请人申请…" does not use 申请人 as the verb.
    if actor_after_modal {
        for (at, _) in right.char_indices() {
            if let (Some(actor), Some(action)) =
                (simple_actor(&right[..at]), action_at(&right[at..]))
            {
                return Some(Proposition {
                    actor,
                    action,
                    object: &right[at + action.len()..],
                });
            }
        }
    }
    let actor = simple_actor(left)?;
    let action = action_at(right)?;
    Some(Proposition {
        actor,
        action,
        object: &right[action.len()..],
    })
}

fn same_actors(claim: &str, evidence: &str) -> bool {
    claim.split(['、', '和', '与', '及']).all(|actor| {
        !actor.is_empty()
            && evidence
                .split(['、', '和', '与', '及'])
                .any(|candidate| candidate == actor)
    })
}

fn frame_conflicts(
    claim: Proposition<'_>,
    evidence: Proposition<'_>,
    policy: &EvidencePolicy,
) -> bool {
    let shared_object = (!claim.object.is_empty() && claim.object == evidence.object)
        || distinctive_cjk_bigrams(claim.object, policy)
            .intersection(&distinctive_cjk_bigrams(evidence.object, policy))
            .take(2)
            .count()
            == 2;

    shared_object && (!same_actors(claim.actor, evidence.actor) || claim.action != evidence.action)
}

fn same_scope(query: &str, sentence: &str, clause: &str, lex: &ClaimDirectionLexicon) -> bool {
    let negative_condition = |s: &str| s.contains("未经") || s.contains("未获");
    if negative_condition(query) != negative_condition(sentence) {
        return false;
    }
    if contains(query, &lex.universal)
        && (contains(sentence, &lex.exceptions)
            || negative_condition(sentence)
            || sentence.contains("批准")
            || sentence.contains("同意"))
    {
        return false;
    }
    // A right to refuse an action does not authorize the action itself.
    query.contains("拒绝") == clause.contains("拒绝")
}

// A leading result may allow one action and then explicitly deny another,
// e.g. "对设备采购，可以提出意见，但不参加表决". Require overlap with both
// the denied action and the surrounding context before treating it as a veto.
fn denies_action(
    query: &str,
    topic: &std::collections::HashSet<String>,
    excerpt: &str,
    policy: &EvidencePolicy,
) -> bool {
    for sentence in body_lines(excerpt).flat_map(|line| line.split(['。', '；', ';', '！', '？']))
    {
        for (scope, denied) in sentence
            .match_indices("但不")
            .map(|(i, marker)| (&sentence[..i], &sentence[i + marker.len()..]))
        {
            let denied = denied.split(['，', ',']).next().unwrap_or_default();
            let action = distinctive_cjk_bigrams(denied, policy);
            if action.len() < 2 || !action.is_subset(topic) {
                continue;
            }
            let context = distinctive_cjk_bigrams(scope, policy);
            // Generic-word filtering is useful for fuzzy overlap, but it can
            // erase an exact scope such as "对法律适用" in both texts.
            let explicit_scope = scope
                .split(['，', ','])
                .map(str::trim)
                .find(|part| part.starts_with(['对', '就', '在']))
                .is_some_and(|part| part.chars().count() >= 4 && query.contains(part));
            if explicit_scope
                || context
                    .intersection(topic)
                    .filter(|word| !action.contains(*word))
                    .count()
                    >= 2
            {
                return true;
            }
        }
    }
    false
}

pub(super) enum ClaimRefusal {
    ComplexClaim,
    Direction,
}

/// Preserve fusion scores and the ordering of all other candidates.
/// Exact lookups and queries without a complex claim keep retrieval order.
pub(super) fn prioritize_support(query: &str, hits: &mut [SearchHit], policy: &EvidencePolicy) {
    if hits.len() < 2 || hits.iter().any(|hit| hit.exact_match) {
        return;
    }
    if let Some(complex_claim::Support::Found(index)) =
        complex_claim::support_index(query, hits, policy)
    {
        hits[..=index].rotate_right(1);
    } else if super::query_article_key(query).is_none()
        && ["哪些", "什么", "哪个", "哪一", "如何", "怎样", "吗"]
            .iter()
            .any(|term| query.contains(term))
    {
        prioritize_open_question(query, hits, policy);
    }
}

// An open question can ask for the use of funds, the timing of a
// procedure, or the form of an agreement. Bind the cue to one sentence.
fn answers_focus(query: &str, excerpt: &str) -> bool {
    excerpt.split(['。', '！', '？', '\n']).any(|sentence| {
        if query.contains("用途限制") {
            return ["捐赠", "经费", "资金", "补助", "收入"].iter().any(|noun| {
                query.contains(noun)
                    && sentence.split_once(noun).is_some_and(|(_, rest)| {
                        ["必须用于", "只能用于", "不得用于", "不得挪用"]
                            .iter()
                            .any(|rule| rest.contains(rule))
                    })
            });
        }
        if let Some((_, action)) = query.trim_end_matches(['？', '?']).split_once("哪个环节") {
            return action.chars().count() >= 2
                && sentence.split_once("应当在").is_some_and(|(_, rest)| {
                    rest.split_once(['前', '后'])
                        .is_some_and(|(event, duty)| !event.is_empty() && duty.contains(action))
                });
        }
        ["口头", "书面"].iter().any(|form| {
            query
                .rsplit(['，', ','])
                .next()
                .is_some_and(|part| part.contains(form))
                && query.contains("协议")
                && sentence.contains("协议")
                && ["可以采取", "可以采用", "不得采用", "应当采用"]
                    .iter()
                    .any(|modal| {
                        sentence
                            .split_once(modal)
                            .is_some_and(|(_, object)| object.starts_with(form))
                    })
        })
    })
}

// RRF can favor a related provision even when it misses the queried
// action. Require independent lexical coverage as well as a top dense rank.
fn prioritize_open_question(query: &str, hits: &mut [SearchHit], policy: &EvidencePolicy) {
    let terms = distinctive_cjk_bigrams(query, policy);
    let coverage = |hit: &SearchHit| {
        terms
            .iter()
            .filter(|term| hit.excerpt.contains(term.as_str()))
            .count()
    };
    let first = &hits[0];
    // Only an unnamed instrument may yield to a different document, and
    // only for a direct use restriction supported by both retrieval arms.
    if !answers_focus(query, &first.excerpt)
        && let Some(index) = hits.iter().take(5).position(|hit| {
            hit.dense_rank == Some(1)
                && hit.lexical_rank.is_some()
                && (hit.version_id == first.version_id
                    || (query.contains("用途限制")
                        && super::explicit_legal_title_mentions(query, policy).is_empty()))
                && coverage(hit) >= 2
                && answers_focus(query, &hit.excerpt)
        })
    {
        hits[..=index].rotate_right(1);
        return;
    }
    let baseline = coverage(first);
    let best = hits
        .iter()
        .take(5)
        .enumerate()
        .skip(1)
        .filter(|(_, hit)| {
            hit.version_id == first.version_id
                && hit.lexical_rank.is_some()
                && (hit.dense_rank == Some(1)
                    || (hit.dense_rank == Some(2)
                        && first.dense_rank == Some(1)
                        && hit.lexical_rank < first.lexical_rank))
        })
        .map(|(i, hit)| (i, coverage(hit)))
        .filter(|&(_, count)| count >= 2 && count > baseline)
        .max_by_key(|&(i, count)| (count, std::cmp::Reverse(i)));
    if let Some((index, _)) = best {
        hits[..=index].rotate_right(1);
    }
}

pub(super) fn refusal(
    query: &str,
    hits: &[SearchHit],
    policy: &EvidencePolicy,
) -> Option<ClaimRefusal> {
    match complex_claim::support_index(query, hits, policy) {
        Some(complex_claim::Support::Missing) => Some(ClaimRefusal::ComplexClaim),
        Some(complex_claim::Support::Found(_)) => None,
        None => unsupported(query, hits, policy).then_some(ClaimRefusal::Direction),
    }
}

fn unsupported(query: &str, hits: &[SearchHit], policy: &EvidencePolicy) -> bool {
    let lex = &policy.lexicons.claim_direction;
    let query = query.trim_end_matches([' ', '？', '?', '。']);
    // "哪些条文允许…" asks for affirmative support even though it contains
    // an interrogative. "是否允许…" leaves the direction open.
    let seeks_basis = [
        "哪条",
        "哪一条",
        "哪些条",
        "哪些规定",
        "哪些法律",
        "什么依据",
        "的依据",
        "的条款",
        "的规定",
    ]
    .iter()
    .any(|phrase| query.contains(phrase));
    let asks_direction = ["是否", "能否", "可否", "能不能", "可不可以", "要不要"]
        .iter()
        .any(|phrase| query.contains(phrase));
    if asks_direction
        || (!seeks_basis && (query.ends_with('吗') || contains(query, &lex.open_questions)))
    {
        return false;
    }
    let claims = modals(query, lex);
    let Some(&(direction, _, _)) = claims.first() else {
        return false;
    };
    let frame = proposition(query, &claims, true);
    let content = parse(query, &claims);
    let topic = distinctive_cjk_bigrams(&content, policy);
    if topic.is_empty() || claims.iter().any(|&(d, _, _)| d != direction) {
        return true;
    }
    if matches!(direction, Direction::Permission | Direction::Obligation)
        && hits
            .first()
            .is_some_and(|hit| denies_action(&content, &topic, &hit.excerpt, policy))
    {
        return true;
    }

    // Compare competing clauses before checking direction. A weaker sibling
    // about another actor or object must not supply the missing modal.
    let mut best = (0, 0);
    let mut supported = false;
    for hit in hits {
        for sentence in
            body_lines(&hit.excerpt).flat_map(|line| line.split(['。', '；', ';', '！', '？']))
        {
            for clause in sentence.split(['，', ',']) {
                let evidence = modals(clause, lex);
                if evidence.is_empty() && clause != sentence {
                    continue;
                }
                let content = parse(clause, &evidence);
                let words = distinctive_cjk_bigrams(&content, policy);
                let shared = topic.intersection(&words).count();
                if shared < 2.min(topic.len()) || !same_scope(query, sentence, clause, lex) {
                    continue;
                }
                // When two clauses share the same actor, the second can omit
                // it. Prefer a full object match over an equal partial match.
                let score = (shared, usize::from(shared == words.len()));
                let same_frame = !frame
                    .zip(proposition(clause, &evidence, false))
                    .is_some_and(|(claim, evidence)| frame_conflicts(claim, evidence, policy));
                let aligned = !evidence.is_empty()
                    && evidence.iter().all(|&(d, _, _)| d == direction)
                    && same_frame;
                if score > best {
                    best = score;
                    supported = aligned;
                } else if score == best {
                    supported &= aligned;
                }
            }
        }
    }
    !supported
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_actor_and_action_on_the_same_object() {
        let policy = EvidencePolicy::compiled_default();
        let lexicon = &policy.lexicons.claim_direction;
        let question = "哪一条允许登记员公开展件清单";
        let claim = proposition(question, &modals(question, lexicon), true).unwrap();
        assert_eq!(claim.actor, "登记员");
        assert_eq!(claim.action, "公开");

        for (clause, conflicts) in [
            ("登记员可以公开展件清单", false),
            ("登记员和校对员均可以公开展件清单", false),
            ("参观者可以公开展件清单", true),
            ("登记员可以销毁展件清单", true),
            ("登记员可以查看设施菜单", false),
        ] {
            let evidence = proposition(clause, &modals(clause, lexicon), false).unwrap();
            assert_eq!(
                frame_conflicts(claim, evidence, policy),
                conflicts,
                "{clause}"
            );
        }
    }

    #[test]
    fn denial_is_scoped_to_its_action_and_context() {
        let policy = EvidencePolicy::compiled_default();
        let excerpt = "对设备采购，观察员可以提出意见，但不参加表决。";
        for (query, expected) in [
            ("设备采购观察员参加表决", true),
            ("设备采购观察员提出意见", false),
            ("会务分组人员参加表决", false),
        ] {
            let topic = distinctive_cjk_bigrams(query, policy);
            assert_eq!(
                denies_action(query, &topic, excerpt, policy),
                expected,
                "{query}"
            );
        }
        let query = "观察员对法律适用参加表决";
        let topic = distinctive_cjk_bigrams(query, policy);
        let excerpt = "对法律适用，观察员可以提出意见，但不参加表决。";
        assert!(denies_action(query, &topic, excerpt, policy));
    }

    #[test]
    fn negative_phrases_and_nouns_do_not_leak_affirmative_markers() {
        let lex = &EvidencePolicy::compiled_default().lexicons.claim_direction;
        for text in [
            "会员没有权利复制底稿",
            "学员不应当擅自离场",
            "会员不享有优先权",
        ] {
            assert_eq!(modals(text, lex)[0].0, Direction::Prohibition);
        }
        assert_eq!(
            modals("所有权人应当登记设备", lex)[0].0,
            Direction::Obligation
        );
        assert_eq!(modals("行政许可申请的具体要求", lex), []);
    }
}
