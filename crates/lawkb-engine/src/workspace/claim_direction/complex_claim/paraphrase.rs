//! Bounded restatements of one operative sentence. Keep role and predicate
//! order, and retain counts, temporal markers and negation during comparison.
use super::{Direction, Request, modals};
use crate::ClaimDirectionLexicon;

fn fold(text: &str) -> String {
    let mut text = text.replace(',', "，").replace("，并", "，");
    for (from, to) in [
        ("还没有", "尚未"),
        ("仍未", "尚未"),
        ("得到", "取得"),
        ("停止运转", "停转"),
        ("或者", "或"),
        ("要把", "应当将"),
        ("应当把", "应当将"),
        ("应把", "应当将"),
        ("应向", "应当向"),
        ("应采取措施", "应当采取措施"),
        ("方可", "才可以"),
        ("后可以", "后才可以"),
        ("后，才可以", "后才可以"),
        ("以后", "后"),
        ("以前", "前"),
        ("报请审批", "报批"),
        ("按照", "依照"),
        ("针对", "对"),
        ("退出现役", "退役"),
        ("对策和措施", "措施"),
        ("需求", "需要"),
        ("时，由", "，由"),
        ("由其所在", "由所在"),
        ("省、自治区、直辖市人民政府", "省级"),
        ("省级人民政府", "省级"),
        ("采取措施保证", "采取措施确保"),
        ("不减少", "不减"),
        ("有所提高", "有提高"),
        ("《中华人民共和国", ""),
        ("《", ""),
        ("》", ""),
    ] {
        text = text.replace(from, to);
    }
    if text.starts_with("只有") && text.contains("才可以") {
        text = text.trim_start_matches("只有").replacen('，', "后", 1);
    }
    if let Some((_, tail)) = text.split_once('与')
        && let Some((kind, _)) = tail.split_once("人签订")
        && (2..=4).contains(&kind.chars().count())
    {
        text = text.replace(&format!("签订{kind}合同"), "签订合同");
    }
    text
}

fn compact(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '，' | '的'))
        .collect()
}

// An abbreviated duty title may drop a job description, but never a state,
// prerequisite or competing agent.
fn short_role(text: &str) -> Option<&str> {
    let (job, role) = text.strip_prefix("负责")?.split_once('的')?;
    ((2..=4).contains(&job.chars().count())
        && !job.chars().any(|c| {
            c.is_ascii_digit() || "区岸站处厂省市县东西南北每第单双一二三四五六七八九十".contains(c)
        })
        && role.chars().count() >= 5
        && [
            "轮值", "夜班", "夜间", "日班", "白班", "当班", "值班", "驻场",
        ]
        .iter()
        .any(|prefix| role.starts_with(prefix))
        && role.ends_with(['员', '人', '长', '师'])
        && !job.contains([
            '后', '前', '未', '不', '仅', '，', '、', '和', '或', '经', '且',
        ]))
    .then_some(role)
}

fn plain_match(
    request: &Request<'_>,
    claim: &str,
    text: &str,
    lex: &ClaimDirectionLexicon,
) -> bool {
    if let (
        [(Direction::Obligation, claim_start, claim_end)],
        [(Direction::Obligation, text_start, text_end)],
    ) = (modals(claim, lex).as_slice(), modals(text, lex).as_slice())
        && compact(&claim[..*claim_start]).replace('、', "和")
            == compact(&text[..*text_start]).replace('、', "和")
        && compact(&claim[*claim_end..]) == compact(&text[*text_end..])
    {
        return true;
    }
    let mut text = text.to_owned();
    if let Some((direction, start, end)) = modals(&text, lex).first().copied() {
        let actor = &text[..start].to_owned();
        if request.direction == Some(direction) && modals(claim, lex).is_empty() {
            text.replace_range(start..end, "");
        }
        if let Some(role) = short_role(actor)
            && claim.starts_with(role)
        {
            text.replace_range(..start - role.len(), "");
        }
    }
    compact(claim) == compact(&text) || paired_quantity_and_quality(claim, &text)
}

// A parallel quantity/quality target can elide the object in the second
// conjunct. A restatement must retain both targets and repeat the same object.
fn paired_quantity_and_quality(claim: &str, text: &str) -> bool {
    let Some((head, second)) = text.rsplit_once('、') else {
        return false;
    };
    if !second.starts_with("质量") || second.contains('，') {
        return false;
    }
    let Some((_, first)) = head.rsplit_once("确保") else {
        return false;
    };
    let Some((object, target)) = first.split_once("总量") else {
        return false;
    };
    let object = compact(object);
    if object.is_empty() || target.is_empty() || first.contains(['，', '、']) {
        return false;
    }
    let claim = compact(claim);
    let head = compact(head);
    let second = compact(second);
    let Some(tail) = claim.strip_prefix(&head) else {
        return false;
    };
    ["让", "确保"].iter().any(|verb| {
        tail.strip_prefix(verb)
            .and_then(|rest| rest.strip_prefix(&object))
            .is_some_and(|rest| rest == second)
    })
}

fn contains_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|word| text.contains(word))
}

// A background clause may be restated outside the question. Require anchors
// from that clause, including negative and chronological constraints.
fn grounded(conditions: &str, context: &str) -> bool {
    if conditions.is_empty() {
        return true;
    }
    if context.is_empty() {
        return false;
    }
    let conditions = compact(conditions);
    let context = compact(context);
    // A literal hit inside "未取得…" is not an affirmative premise.
    if contains_any(
        &context,
        &[
            "未取得",
            "未获",
            "未完成",
            "未通过",
            "尚未获",
            "未经",
            "没有",
            "未能",
            "不符合",
            "不具备",
            "不满足",
            "不同意",
            "未签",
            "不予",
            "无须",
            "无需",
            "不再",
        ],
    ) {
        return false;
    }
    if context.contains(&conditions) {
        return true;
    }
    if conditions.contains(['且', '并', '和', '与']) && !conditions.contains("或") {
        return false;
    }
    if conditions
        .chars()
        .any(|c| c.is_ascii_digit() || "一二三四五六七八九十百千万两".contains(c))
        && !conditions.contains("或")
    {
        return false;
    }

    if let Some((_, effect)) = conditions.split_once("造成")
        && !context.contains(effect)
    {
        return false;
    }
    if [
        "未", "不得", "没有", "已经", "仅限", "同时", "至少", "以上", "以下", "前", "后", "批准",
        "同意", "签字", "合格", "确需", "可能",
    ]
    .iter()
    .any(|cue| conditions.contains(cue) && !context.contains(cue))
    {
        return false;
    }
    let mut covered = 0;
    for (i, _) in conditions.char_indices() {
        let term: String = conditions[i..].chars().take(2).collect();
        if term.chars().count() == 2 && context.contains(&term) {
            covered += 1;
        }
    }
    covered >= 4 && covered * 4 >= conditions.chars().count()
}

// Resolve references to the same role; the abbreviation must contain
// both ends of a single long designator.
fn resolve_role(mut text: String, role: &str) -> String {
    if role.chars().count() >= 8 {
        for end in ["部门", "机关", "机构", "单位", "组织"] {
            if role.ends_with(end) {
                for (i, _) in role.char_indices().skip(2).take(5) {
                    text = text.replace(&format!("该{}{end}", &role[..i]), role);
                }
            }
        }
    }
    text
}

// A collective noun may be specified earlier in the question. Match the
// specified list as a whole, never a different count or unmentioned item.
fn contextual_terms(mut statement: String, context: &str) -> String {
    for part in statement.clone().split('，') {
        if let Some((before, _)) = part.split_once('等')
            && let Some((_, last)) = before.rsplit_once('、')
            && context.contains(last)
        {
            for (i, _) in before.char_indices() {
                let list = &before[i..];
                if list.contains('、') && context.contains(list) {
                    statement = statement.replace(&format!("{list}等"), "");
                    break;
                }
            }
        }
    }
    statement
}

fn same_predicates(claim: &str, text: &str, role: &str, context: &str) -> bool {
    let mut claim = resolve_role(claim.to_string(), role);
    let mut text = text.to_string();
    // Conjunction and punctuation can introduce the next predicate.
    for part in text.split('，').skip(1) {
        let next: String = part.chars().take(2).collect();
        if next.chars().count() == 2 {
            claim = claim.replace(&format!("、{next}"), &format!("，{next}"));
        }
    }
    claim = claim.replace('、', "和");
    text = text.replace('、', "和");
    if compact(&claim) == compact(&text) {
        return true;
    }
    if context.is_empty() {
        return false;
    }
    for (from, to) in [
        ("实施", "开展"),
        ("作", "进行"),
        ("把", "将"),
        ("按", "依照"),
        ("批准后才可以", "批准，才可以"),
        ("相关", ""),
    ] {
        if claim.contains(from) && !text.contains(from) && (to.is_empty() || text.contains(to)) {
            claim = claim.replace(from, to);
        }
    }
    if let Some((_, entry)) = role.split_once("，要求加入") {
        if let Some((_, topic)) = entry.rsplit_once('的') {
            for (i, _) in topic.char_indices() {
                if topic[i..].chars().count() >= 2 {
                    claim = claim.replace(&format!("向{}", &topic[i..]), "向");
                }
            }
        }
        claim = claim
            .replace("，由", "，经")
            .replace("取得成员资格", "成为本社成员");
    }
    // Resolve “这些 X 的 Y 情况” against the corresponding Y-X list head.
    if let Some((_, reference)) = claim.split_once("这些")
        && let Some((kind, aspect)) = reference.split_once('的')
        && let Some(aspect) = aspect.strip_suffix("情况")
        && text.ends_with(&format!("{aspect}{kind}"))
        && !kind.is_empty()
        && !aspect.is_empty()
    {
        claim = claim.replace(&format!("这些{reference}"), &format!("{aspect}{kind}"));
    }
    text = contextual_terms(text.replace('和', "、"), &context.replace('和', "、"))
        .replace('、', "和");
    let claim = compact(&claim);
    let text = compact(&text);
    if claim == text {
        return true;
    }
    let mut rest = text.as_str();
    let mut wanted = claim.as_str();
    // Only skip a repeated topic when grounded independently in the scenario.
    while !wanted.is_empty() {
        let matched = rest
            .chars()
            .zip(wanted.chars())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum::<usize>();
        if rest[..matched].chars().count() < 2 {
            return false;
        }
        rest = &rest[matched..];
        wanted = &wanted[matched..];
        if wanted.is_empty() {
            break;
        }
        let Some(gap) = rest.char_indices().skip(2).take(8).find_map(|(i, _)| {
            let omitted = &rest[..i];
            (context.contains(omitted)
                && !contains_any(
                    omitted,
                    &[
                        "不", "未", "无", "前", "后", "经", "批准", "仅", "或", "应", "由", "向",
                        "才", "将", "和",
                    ],
                )
                && rest[i..].chars().next() == wanted.chars().next())
            .then_some(i)
        }) else {
            return false;
        };
        rest = &rest[gap..];
    }
    rest.is_empty() && wanted.is_empty()
}

// Expand a compact enumeration only when the question spells out an
// alternative with the same stem. Do not remove arbitrary parentheticals.
fn expand_lists(text: &str, question: &str) -> String {
    let mut result = text.to_owned();
    for segment in text.split('）') {
        let Some((prefix, items)) = segment.rsplit_once('（') else {
            continue;
        };
        let Some(last) = prefix.chars().next_back() else {
            continue;
        };
        let Some(stem) = prefix.chars().rev().nth(1) else {
            continue;
        };
        let pair = format!("{stem}{last}");
        if items.split('、').any(|part| part.chars().count() > 2) {
            continue;
        }
        for item in items.split('、') {
            let alternative = format!("{pair}或{stem}{item}");
            if question.contains(&alternative) {
                result = result.replace(&format!("{pair}（{items}）"), &alternative);
            } else if question.contains(&pair) && item.starts_with(stem) {
                result = result.replace(&format!("{pair}（{item}）"), &pair);
            }
        }
    }
    result
}

fn role_tail<'a>(claim: &'a str, role: &str, context: &str) -> Option<&'a str> {
    if role.chars().count() < 2 {
        return None;
    }
    if let Some(rest) = claim.strip_prefix(role) {
        return Some(rest);
    }
    if let Some(rest) = claim.strip_prefix('该').and_then(|s| s.strip_prefix(role))
        && context.contains(&role.chars().take(2).collect::<String>())
    {
        return Some(rest);
    }
    if let Some(object) = role.strip_suffix("申请人") {
        return claim.strip_prefix(&format!("申请该{object}的一方"));
    }
    if let Some((condition, actor)) = role.rsplit_once('的')
        && condition.starts_with('受')
        && grounded(condition, context)
    {
        let scope = condition
            .chars()
            .rev()
            .take(2)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<String>();
        return claim.strip_prefix(&format!("该{scope}{actor}"));
    }
    if let Some((agent, condition)) = role.split_once("接受")
        && let Some(process) = agent.strip_suffix("企业")
        && !process.is_empty()
        && let Some((_, manner)) = condition.split_once('，')
        && let Some((principal, _)) = condition.split_once("的委托")
        && context.contains(&format!("委托{agent}"))
        && context.contains(principal)
        && principal.char_indices().any(|(i, _)| {
            principal[i..].chars().count() >= 2
                && context.contains(
                    &manner
                        .trim_end_matches('的')
                        .replace("委托人", &principal[i..]),
                )
        })
    {
        return claim.strip_prefix(&format!("受托办理{process}的企业在办理{process}时"));
    }
    // An applicant can be a named subtype of one member of an
    // eligibility list; both the subtype and qualification must be stated.
    if let Some((eligibility, entry)) = role.split_once("，要求加入")
        && eligibility.starts_with("符合")
        && context.contains("符合")
        && context
            .replace("已经", "已")
            .contains(&format!("加入{entry}"))
        && let Some((application, tail)) = claim.strip_prefix("申请")?.split_once('的')
        && context.contains(application)
        && let Some((applicant, _)) = tail.split_once('向')
        && context.contains(applicant)
        && eligibility
            .split(['、', '或'])
            .any(|kind| kind == applicant || (kind == "企业" && applicant == "公司"))
    {
        return Some(&tail[applicant.len()..]);
    }
    None
}

// In actor-first questions the operative condition can follow its actor.
// Require that exact condition and bind any displaced object to the same verb.
fn reordered_duty(claim: &str, text: &str) -> bool {
    let (first, tail) = text.split_once('，').unwrap_or((text, ""));
    if contains_any(
        tail,
        &[
            "前提",
            "条件",
            "以",
            "仅当",
            "限于",
            "除",
            "之后",
            "之前",
            "除非",
            "若",
            "如果",
            "才",
            "需",
            "必须",
            "应先",
            "未经",
            "直至",
            "方能",
            "但是",
            "除外",
            "例外",
            "仅",
            "否则",
            "不得",
            "除非",
            "方可",
            "才可以",
        ],
    ) {
        return false;
    }
    if let Some((actor, action)) = first.split_once("应当")
        && let Some(predicate) = claim.strip_prefix(actor)
    {
        let action = if let Some((place, rest)) = action
            .strip_prefix("将在")
            .and_then(|s| s.split_once("开展的"))
            && place.ends_with(['内', '外', '中'])
        {
            format!("将{place}{rest}")
        } else {
            action.to_string()
        };
        return predicate.replace('把', "将") == action;
    }
    if let Some((topic, time)) = first.split_once('在')
        && time.ends_with('前')
        && let Some((actor, action)) = tail.split_once("应当")
        && let Some(predicate) = claim
            .strip_prefix(actor)
            .and_then(|s| s.strip_prefix('在'))
            .and_then(|s| s.strip_prefix(time))
        && let Some((verb, object)) = predicate.split_once('的')
        && let Some(verb) = compact(verb).strip_suffix(&compact(topic))
        && verb.chars().count() >= 2
        && action.split('，').next() == Some(format!("{verb}{object}").as_str())
    {
        return true;
    }
    false
}

fn duty(claim: &str, text: &str, context: &str) -> bool {
    let mut pairs = Vec::new();
    if let Some((lead, predicates)) = text.split_once("应当") {
        let lead = lead.trim_end_matches('，');
        pairs.push(("", lead, predicates));
        if let Some((conditions, role)) = lead.rsplit_once('，') {
            pairs.push((conditions, role, predicates));
        }
    }
    if let Some((conditions, rest)) = text.split_once("，由")
        && let Some(i) = rest.find("及时")
    {
        pairs.push((conditions, &rest[..i], &rest[i..]));
    }
    pairs.into_iter().any(|(conditions, role, predicates)| {
        role_tail(claim, role, context).is_some_and(|tail| {
            grounded(conditions, context) && same_predicates(tail, predicates, role, context)
        })
    })
}

pub(super) fn supported(
    request: &Request<'_>,
    statement: &str,
    lex: &ClaimDirectionLexicon,
) -> bool {
    let claim = fold(request.body);
    let text = fold(statement);
    if (request.direction.is_none()
        || modals(&text, lex)
            .iter()
            .any(|&(d, _, _)| Some(d) == request.direction))
        && plain_match(request, &claim, &text, lex)
    {
        return true;
    }
    if request
        .direction
        .is_some_and(|d| d != Direction::Obligation)
        || contains_any(
            &text,
            &[
                "不得",
                "不应",
                "禁止",
                "无须",
                "无需",
                "除非",
                "例外",
                "仅限",
                "但",
                "否则",
                "可以不",
                "不能",
                "未能",
            ],
        )
        || contains_any(
            request.context,
            &["不论", "无论", "未经", "尚未取得", "无需", "没有", "不符合"],
        )
    {
        return false;
    }
    let context = fold(request.context);
    let text = expand_lists(&text, &format!("{claim}{context}"));
    duty(&claim, &text, &context) || reordered_duty(&claim, &text)
}
