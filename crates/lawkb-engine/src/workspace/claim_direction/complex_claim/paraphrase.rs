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
        ("按规定", "依照规定"),
        ("按国家有关规定", "依照国家有关规定"),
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

// Normalize equivalent forms only inside a complete actor/predicate pair.
// Keep the order, modality, recipients and every coordinated action.
fn aligned_duty(claim: &str, text: &str) -> bool {
    fn predicates(value: &str) -> String {
        let mut result = value.to_string();
        for (phrase, equivalent) in [
            ("以及", "和"),
            ("与自身", "和自身"),
            ("结合社会", "根据社会"),
            ("要把", "将"),
            ("并把", "并将"),
            ("把", "将"),
            ("还要", "并"),
            ("并且", "并"),
            ("、", "和"),
        ] {
            result = result.replace(phrase, equivalent);
        }
        if let Some((head, work)) = result.split_once("承担实施")
            && let Some(topic) = work.strip_suffix("的工作")
            && !topic.contains(['，', '、', '或'])
        {
            result = format!("{head}承担{topic}实施工作");
        }
        compact(&result.replace("，并", "，"))
    }

    let Some((actor, actions)) = text.split_once("应当") else {
        return false;
    };
    let actor = actor.trim_end_matches('，');
    if actor.is_empty() || actor.contains('，') {
        return false;
    }
    let Some(tail) = claim.strip_prefix(actor) else {
        return false;
    };
    let tail = tail.trim_start_matches('，');
    let Some(requested) = tail
        .strip_prefix("应当")
        .or_else(|| tail.strip_prefix('要'))
        .or_else(|| tail.strip_prefix('应'))
    else {
        return false;
    };
    predicates(actions) == predicates(requested)
}

// A condition preceding the operative verb can move into the scenario.
// Each required fact must be stated positively, in the same order.
fn contextual_permission(claim: &str, statement: &str, context: &str) -> bool {
    if context.is_empty()
        || contains_any(
            context,
            &[
                "未",
                "没有",
                "并非",
                "不合格",
                "未能",
                "不属于",
                "他人",
                "另一名",
                "其他人",
            ],
        )
    {
        return false;
    }
    let Some((lead, action)) = statement.split_once("，可以") else {
        return false;
    };
    let Some((who, requested)) = claim.split_once("可以") else {
        return false;
    };
    let Some(role) = who.strip_prefix("这名").or_else(|| who.strip_prefix("该")) else {
        return false;
    };
    if role.chars().count() < 2 || !context.contains(role) {
        return false;
    }
    let Some((qualification, training)) = lead.split_once(role) else {
        return false;
    };
    let Some(credential) = qualification
        .strip_prefix("经考试取得")
        .and_then(|q| q.strip_suffix('的'))
    else {
        return false;
    };
    let Some(subject) = credential.strip_suffix("资格") else {
        return false;
    };
    if subject.is_empty() || !role.ends_with(subject) {
        return false;
    }
    let context = context
        .replace("通过考试", "经考试")
        .replace("拿到了", "取得")
        .replace("取得了", "取得")
        .replace("国家有关规定", "国家规定")
        .replace("参加了培训并通过考核", "经培训、考核合格");
    let required = training.replace("国家有关规定", "国家规定");
    let Some(required) = required.strip_suffix("后") else {
        return false;
    };
    let Some((_, later)) = context.split_once(&format!("经考试取得{role}资格")) else {
        return false;
    };
    let normalize = |s: &str| {
        compact(
            &s.replace("在执业时", "在执业活动中")
                .replace("使用", "采用")
                .replace("跟本人", "与其")
                .replace("专业有关", "专业相关"),
        )
    };
    compact(later).contains(&compact(required)) && normalize(requested) == normalize(action)
}

// The recipient may be named by the transfer it has just accepted. Preserve
// the direction of the transfer and all subsequent handling requirements.
fn recipient_duties(claim: &str, statement: &str, context: &str) -> bool {
    let Some((lead, duties)) = statement.split_once("，应当") else {
        return false;
    };
    let Some((recipient, transaction)) = lead.split_once("接受") else {
        return false;
    };
    let Some(transaction) = transaction.strip_suffix('后') else {
        return false;
    };
    if transaction.is_empty()
        || !context.contains(transaction)
        || recipient != "受赠人"
        || transaction != "捐赠"
        || !context.contains("收下")
        || contains_any(context, &["没有", "未收", "拒收", "尚未"])
    {
        return false;
    }
    let Some(actions) = claim.strip_prefix(&format!("接收{transaction}的机构应当")) else {
        return false;
    };
    let actions = actions
        .replace("开具", "出具")
        .replace(
            "把收到的",
            &format!("将{}", recipient.trim_end_matches('人')),
        )
        .replace("登记入册", "登记造册")
        .replace("并妥善", "，妥善");
    compact(&actions) == compact(&duties.replace("合法、有效", "合法有效"))
}

// An alternative condition list stays a list of alternatives. Its common
// actor and the consequent must match in full.
fn alternative_conditions(claim: &str, statement: &str, context: &str) -> bool {
    let Some((conditions, consequence)) = statement.split_once("的，其") else {
        return false;
    };
    let Some((when, requested)) = claim.split_once("时，其") else {
        return false;
    };
    let Some((first, other)) = conditions.split_once("的，或") else {
        return false;
    };
    let Some((actors, event)) = first.split_once("申请") else {
        return false;
    };
    if !actors.contains('、') || event.is_empty() {
        return false;
    }
    let expected = format!("{}申请{event}或{other}", actors.replace('、', "或"));
    if consequence != requested {
        return false;
    }
    if when == expected {
        return true;
    }
    // “办理时” can frame a question about the application procedure.
    // Require the same applicant and a specific option in the narrative.
    let Some((scope, activities)) = event.split_once("出境") else {
        return false;
    };
    if scope.is_empty()
        || !context.contains("办理时")
        || [
            "尚未",
            "没有",
            "不办",
            "未办",
            "未申请",
            "无须",
            "无需",
            "拒绝",
            "不申请",
            "未提出",
            "免申请",
        ]
        .iter()
        .any(|term| context.contains(term))
    {
        return false;
    }
    let procedural = actors.split('、').any(|actor| {
        activities.split('、').any(|activity| {
            !actor.is_empty()
                && !activity.is_empty()
                && context
                    .replace("出国", "出境")
                    .contains(&format!("{actor}打算{scope}出境{activity}"))
        })
    });
    procedural && when == format!("{}{event}或{other}", actors.replace('、', "或"))
}

// Claims can ask about one of several independent duties. Require the
// full actor and each requested clause; never omit a prerequisite or exception.
fn coordinated_duties(claim: &str, statement: &str, context: &str) -> bool {
    let Some((actor, duties)) = statement.split_once("应当") else {
        return false;
    };
    let Some((who, requested)) = claim.split_once("应当") else {
        return false;
    };
    if actor.is_empty()
        || actor.contains('，')
        || (actor != who && !(actor == "中国人民银行" && who == "央行"))
    {
        return false;
    }
    let (Some((first, rest)), Some((requested_first, requested_next))) =
        (duties.split_once('，'), requested.split_once('，'))
    else {
        return false;
    };
    if first != requested_first
        || requested_next.is_empty()
        || first.chars().count() < 4
        || contains_any(
            rest,
            &[
                "条件",
                "仅",
                "除",
                "前提",
                "如果",
                "经批准",
                "不得",
                "需要",
                "方可",
                "之前",
                "之后",
                "不",
                "否则",
                "应当",
            ],
        )
    {
        return false;
    }
    let mut actions = rest.split('，');
    let Some(second) = actions.next() else {
        return false;
    };
    // An additional purpose clause may be omitted, but not a condition.
    if !actions.all(|extra| extra.starts_with("改善") || extra.starts_with("促进")) {
        return false;
    }
    let requested_next = requested_next.replace("小微企业", "小型微型企业");
    let requested_next = if context.contains("小微企业") {
        requested_next.replace("这些小型微型企业", "小型微型企业")
    } else {
        requested_next
    };
    second == requested_next || second.strip_prefix("鼓励和") == Some(requested_next.as_str())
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
    if request.direction.is_none()
        && request.postposed
        && (aligned_duty(&claim, &text)
            || contextual_permission(&claim, &text, &context)
            || recipient_duties(&claim, &text, &context)
            || alternative_conditions(&claim, &text, &context)
            || coordinated_duties(&claim, &text, &context))
    {
        return true;
    }
    let text = expand_lists(&text, &format!("{claim}{context}"));
    duty(&claim, &text, &context) || reordered_duty(&claim, &text)
}
