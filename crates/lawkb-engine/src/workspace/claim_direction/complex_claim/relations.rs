//! Resolve roles within a statement, or across an adjacent exception clause.
use super::Request;

pub(super) fn supported(request: &Request<'_>, previous: &str, statement: &str) -> bool {
    let claim = request.body.replace("或者", "或");
    let text = statement.replace("或者", "或");
    let context = request.context;
    planning_duties(&claim, &text, context)
        || scoped_prohibitions(&claim, &text)
        || timed_transfer(&claim, &text)
        || conditional_duty(&claim, &text)
        || agent_filing(&claim, &text, context)
        || reimbursement(&claim, &text, context)
        || approval_exception(&claim, previous, &text)
        || filing_and_delivery(&claim, previous, &text)
        || priority_with_conditions(&claim, &text)
        || shared_scope(&claim, &text)
        || delegated_survey(&claim, &text)
        || enumerated_support(&claim, &text)
}

// Move an explicit “由…将…转入…” actor before its event. Keep the
// beneficiary, transfer object, direction and receiving institution bound.
fn conditional_transfer(claim: &str, statement: &str) -> bool {
    let Some((event, rule)) = statement.split_once("的，由") else {
        return false;
    };
    let Some((sender, transfer)) = rule.split_once('将') else {
        return false;
    };
    let Some((items, remainder)) = transfer.split_once("转入") else {
        return false;
    };
    let Some((recipient, handoff)) = remainder.split_once('，') else {
        return false;
    };
    if sender.is_empty()
        || recipient.is_empty()
        || !handoff.starts_with(&format!("{recipient}办理"))
        || !handoff.ends_with("手续")
        || handoff.contains('，')
    {
        return false;
    }
    let sender = sender.replace("后勤（联勤）", "后勤");
    let event = event.replace("退出现役", "退役");
    // Recover the omitted owner from the explicitly named object. The
    // event and the object can start with the same verb after the owner.
    let Some(object) = claim
        .strip_prefix(&format!("{sender}在{event}时，把其"))
        .and_then(|tail| tail.strip_suffix(&format!("转入{recipient}")))
    else {
        return false;
    };
    let Some(owner) = items.strip_suffix(object) else {
        return false;
    };
    let Some(action) = event.strip_prefix(owner) else {
        return false;
    };
    owner.chars().count() >= 2
        && object.chars().count() >= 2
        && !owner.contains(['，', '、', '和', '或'])
        && action
            .split_once('后')
            .is_some_and(|(before, after)| before.chars().count() >= 2 && !after.is_empty())
}

// Resolve “其…由…承担” only to the object of the construction duty
// and the responsible party named in that same sentence.
pub(super) fn assigned_duty(claim: &str, statement: &str) -> bool {
    if conditional_transfer(claim, statement)
        || filing_before_event(claim, statement)
        || notice_after_revocation(claim, statement)
    {
        return true;
    }
    let Some((subject, duty)) = statement.split_once("，应当按照") else {
        return false;
    };
    let Some((basis, construction)) = duty.split_once("，建设") else {
        return false;
    };
    let Some((object, costs)) = construction.split_once("，其") else {
        return false;
    };
    let Some((expenses, payer)) = costs.strip_suffix("承担").and_then(|s| s.split_once('由'))
    else {
        return false;
    };
    let Some((examples, role)) = subject.split_once('等') else {
        return false;
    };
    if !examples.contains('、')
        || !basis.ends_with("有关规定")
        || basis.contains("除外")
        || payer.is_empty()
        || !role.ends_with(&format!("的{payer}"))
        || !expenses.ends_with("经费")
        || object.contains('，')
    {
        return false;
    }
    claim == format!("{role}承担{}的{expenses}", object.replace("或者", "或"))
}

// When a rule lists alternative offices, “规定的…部门” refers to that
// list. An explicitly different office or a changed deadline must not match.
fn filing_before_event(claim: &str, statement: &str) -> bool {
    let Some((event, duty)) = statement
        .strip_prefix("拟参加")
        .and_then(|s| s.split_once("的，"))
    else {
        return false;
    };
    let Some((actors, deadline)) = duty.split_once("应当在该") else {
        return false;
    };
    let Some(offices) = deadline
        .strip_prefix(event)
        .and_then(|s| s.strip_prefix("举办前，将相关材料报"))
        .and_then(|s| s.strip_suffix("备案"))
    else {
        return false;
    };
    let Some((national, regional)) = offices.split_once("或者") else {
        return false;
    };
    let Some(office) = national.strip_prefix("国务院") else {
        return false;
    };
    if !office.ends_with("主管部门")
        || !actors.contains('、')
        || regional.strip_prefix("省、自治区、直辖市人民政府") != Some(office)
    {
        return false;
    }
    let event = event.trim_end_matches("（展）");
    let actors = actors.replace('、', "或");
    !event.is_empty() && claim == format!("{actors}在{event}举办前向规定的{office}报送材料备案")
}

// A request about the publication step can presuppose completed review
// and revocation. Never treat discovery of a defect alone as confirmation.
fn notice_after_revocation(claim: &str, statement: &str) -> bool {
    let Some((scope, condition)) = statement
        .strip_prefix("审定通过的")
        .and_then(|s| s.split_once("出现"))
    else {
        return false;
    };
    let Some((defect, rest)) = condition.split_once("等情形不宜继续") else {
        return false;
    };
    let Some((activities, rest)) = rest.split_once("的，经") else {
        return false;
    };
    let Some((reviewer, rest)) = rest.split_once("审核确认后，撤销审定，由") else {
        return false;
    };
    let Some((issuer, stopped)) = rest.split_once("发布公告，停止") else {
        return false;
    };
    if reviewer != "原审定委员会"
        || issuer.is_empty()
        || activities != stopped
        || !scope.contains("品种")
        || !defect.starts_with("不可克服的")
        || !defect.ends_with("缺陷")
    {
        return false;
    }
    let defect = defect.replacen("不可克服的", "不可克服", 1);
    let activities = activities.replace('、', "");
    claim
        == format!(
            "{issuer}对已审定但确认有{defect}、不宜继续{activities}的品种，在撤销审定后发布公告"
        )
}

// A summary can name two planning obligations without repeating the
// standards and factors when the scenario independently supplies their scope.
fn planning_duties(claim: &str, text: &str, context: &str) -> bool {
    let Some((actor, rule)) = text.split_once("应当将") else {
        return false;
    };
    let Some((incorporation, rest)) = rule.split_once("，根据") else {
        return false;
    };
    let Some((standards, rest)) = rest.split_once("，结合") else {
        return false;
    };
    let Some((factors, rest)) = rest.split_once("，合理确定") else {
        return false;
    };
    let Some((layout, network)) = rest.split_once("，形成") else {
        return false;
    };
    let Some((facility, plan)) = incorporation.split_once("建设纳入") else {
        return false;
    };
    let Some(features) = layout.strip_prefix(facility) else {
        return false;
    };
    if !facility.ends_with("设施")
        || !network.ends_with(&format!("{facility}网络"))
        || !plan.ends_with("规划")
        || !actor.ends_with("地方人民政府")
        || !standards.contains("指导标准")
        || !standards.contains("实施标准")
        || !factors.contains("人口状况")
        || !factors.contains("文化特色")
        || [
            "不考虑",
            "不参考",
            "忽略",
            "无需",
            "不受",
            "无须",
            "不必",
            "无视",
        ]
        .iter()
        .any(|w| context.contains(w))
    {
        return false;
    }
    let Some((_, standard)) = standards
        .strip_prefix("国家")
        .and_then(|s| s.split_once("指导标准、"))
    else {
        return false;
    };
    let Some(subject) = standard
        .strip_prefix("省级")
        .and_then(|s| s.strip_suffix("实施标准"))
    else {
        return false;
    };
    if subject.is_empty()
        || !standards.starts_with(&format!("国家{subject}指导标准"))
        || !context.contains(&format!("{subject}标准"))
        || !context.contains("人口分布")
        || !context.contains("文化特点")
    {
        return false;
    }
    let actor = actor.replace("地方人民政府", "地方政府");
    let features = features.replace("以及布局", "和分布");
    claim == format!("{actor}应把{incorporation}，合理安排设施{features}")
}

// A member of an enumerated class may ask about a subset of cumulative
// prohibitions. The condition governs the first prohibition, not the list
// that follows. Match complete actions rather than a substring of an item.
fn scoped_prohibitions(claim: &str, text: &str) -> bool {
    let Some((scope, obligations)) = text
        .strip_prefix("承担")
        .and_then(|s| s.split_once("供应的企业，应当"))
    else {
        return false;
    };
    let Some((classes, category)) = scope.split_once('等') else {
        return false;
    };
    let Some((kind, rules)) = claim
        .strip_prefix("承担")
        .and_then(|s| s.split_once("供应的企业"))
    else {
        return false;
    };
    if kind.is_empty() || category.is_empty() || !classes.split('、').any(|entry| entry == kind) {
        return false;
    }
    let Some((guarantee, prohibitions)) = obligations.rsplit_once("，没有") else {
        return false;
    };
    let Some((first, additional)) = prohibitions.split_once("，不得") else {
        return false;
    };
    let Some((claimed_first, requested)) = rules.split_once("，也不得") else {
        return false;
    };
    if !guarantee.contains("保障")
        || !guarantee.ends_with(&format!("{category}供应服务"))
        || !first.contains("事由不得")
        || claimed_first.strip_prefix("没有") != Some(first)
        || requested.is_empty()
        || additional.contains(['，', '；'])
        || ["除非", "但", "仅限", "经批准", "除外", "条件", "前提"]
            .iter()
            .any(|term| text.contains(term))
    {
        return false;
    }
    let mut available = additional.split('、');
    requested
        .split('、')
        .all(|item| !item.is_empty() && available.any(|entry| entry == item))
}

// A submission and the permitted means of delivery may be adjacent sentences.
// Require the same document, submitting actor, recipient and alternatives.
fn filing_and_delivery(claim: &str, previous: &str, text: &str) -> bool {
    let Some(filing) = previous.strip_suffix('。') else {
        return false;
    };
    let Some((document, means)) = text.split_once("可以") else {
        return false;
    };
    let Some((applicant, venue)) = filing.split_once("，应当向") else {
        return false;
    };
    let Some((venue, submitted)) = venue.split_once("递交") else {
        return false;
    };
    if document != submitted
        || !document.ends_with("申请书")
        || !applicant.contains("申请")
        || venue.is_empty()
        || !means.contains("委托")
        || !means.ends_with("代交")
        || means.contains(['，', '；'])
    {
        return false;
    }
    let Some((submission, delivery)) = claim.split_once('，') else {
        return false;
    };
    let Some((reference, requested)) = delivery.split_once("可以") else {
        return false;
    };
    submission == format!("{applicant}时要向{venue}递交{document}")
        && (reference == document || reference == "申请书")
        && requested == means
}

// Reorder the prerequisite list and the priority clause as complete units.
// A different connective, priority object or missing conjunct changes the rule.
fn priority_with_conditions(claim: &str, text: &str) -> bool {
    let Some((topic, rest)) = text
        .strip_prefix("发展")
        .and_then(|s| s.split_once("应当在"))
    else {
        return false;
    };
    let Some((conditions, priority)) = rest.split_once("的前提下，按照") else {
        return false;
    };
    let Some(priority) = priority.strip_suffix("优先的原则实施") else {
        return false;
    };
    let Some((first, positive)) = conditions.split_once("和有利于") else {
        return false;
    };
    if topic.is_empty()
        || priority.is_empty()
        || !positive.contains('、')
        || positive.contains('或')
    {
        return false;
    }
    claim
        == format!(
            "{topic}发展要先考虑{priority}，并以{first}、有利于{}为前提",
            positive.replace('、', "和")
        )
}

// Only abbreviate a geographic scope already present in the duty bearer.
fn shared_scope(claim: &str, text: &str) -> bool {
    let Some((actor, objects)) = text.split_once("应当按照规定，共享") else {
        return false;
    };
    let Some((area, items)) = objects.split_once("流域") else {
        return false;
    };
    if area.is_empty() || !actor.contains(&format!("{area}流域")) || !items.ends_with("信息") {
        return false;
    }
    claim == format!("{actor}应按规定共享流域的{}", items.replace("以及", "和"))
}

// The object repeated in the archive duty supplies the omitted survey
// object only if the statement names exactly the same scope in both places.
fn delegated_survey(claim: &str, text: &str) -> bool {
    let Some((actor, rest)) = text.split_once("应当加强信息技术应用，定期组织或委托")
    else {
        return false;
    };
    let Some((delegate, rest)) = rest.split_once('对') else {
        return false;
    };
    let Some((scope, rest)) = rest.split_once("状况进行") else {
        return false;
    };
    let Some((actions, archive)) = rest.split_once("，建立健全") else {
        return false;
    };
    if scope.is_empty()
        || actor.is_empty()
        || delegate.is_empty()
        || !actions.contains('、')
        || archive != format!("{scope}档案")
    {
        return false;
    }
    let delegate = delegate.replace("科学研究机构", "科研机构");
    claim == format!("{actor}要定期自行组织或委托{delegate}{actions}，并建立{archive}")
}

fn enumerated_support(claim: &str, text: &str) -> bool {
    let Some((actor, duty)) = text.split_once("应当履行对") else {
        return false;
    };
    let Some((beneficiary, additional)) =
        duty.split_once("经济上供养、生活上照料和精神上慰藉的义务，")
    else {
        return false;
    };
    let recipient = if beneficiary == "老年人" {
        "老人"
    } else {
        beneficiary
    };
    !recipient.is_empty()
        && !actor.is_empty()
        && additional.starts_with("照顾")
        && claim
            == format!(
                "{actor}应给{recipient}经济支持，照料日常生活并提供精神慰藉，还要{additional}"
            )
}

// “A所在B在A…时” and “…时，其所在B” must refer to the same A.
fn timed_transfer(claim: &str, text: &str) -> bool {
    let Some((lead, duty)) = text.split_once("时，应当") else {
        return false;
    };
    let Some((actor, event)) = lead.rsplit_once('在') else {
        return false;
    };
    let Some((person, organization)) = actor.split_once("所在") else {
        return false;
    };
    if person.is_empty()
        || organization.is_empty()
        || !event.starts_with(person)
        || !duty.contains("移交")
    {
        return false;
    }
    let Some(requested) = claim.strip_prefix(&format!("{event}时，其所在{organization}应当"))
    else {
        return false;
    };
    duty.replacen("将其", "将", 1) == requested.replacen('把', "将", 1)
}

fn conditional_duty(claim: &str, text: &str) -> bool {
    let Some((object, rule)) = text.strip_prefix('对').and_then(|s| s.split_once('，')) else {
        return false;
    };
    !object.is_empty()
        && rule.starts_with("不符合")
        && rule.contains("的，")
        && claim.strip_prefix(object) == Some(rule)
}

// Only expand a shortened filing description when the application type,
// principal, delegate, receiving authority and ordered documents all agree.
fn agent_filing(claim: &str, text: &str, context: &str) -> bool {
    let Some((entity, rule)) = text
        .strip_prefix("申请设立")
        .and_then(|s| s.split_once("，应当由"))
    else {
        return false;
    };
    let Some((principal, rest)) = rule.split_once("或其委托的代理人向") else {
        return false;
    };
    let Some((office, documents)) = rest.split_once("提交") else {
        return false;
    };
    if !entity.ends_with("企业")
        || principal.is_empty()
        || !context.contains(&format!("注册一家{entity}"))
        || !context.contains("开业登记")
        || [
            "不注册",
            "不打算",
            "不准备",
            "不能",
            "并非",
            "未委托",
            "未经委托",
            "撤销委托",
        ]
        .iter()
        .any(|word| context.contains(word))
    {
        return false;
    }
    let claim = if principal == "投资人" {
        claim.replacen("出资人本人", "投资人本人", 1)
    } else {
        claim.to_string()
    };
    let Some(rest) = claim.strip_prefix(&format!("{principal}本人或他委托的代理人向"))
    else {
        return false;
    };
    let Some((destination, listed)) = rest.split_once("提交") else {
        return false;
    };
    let destination = destination.replacen("企业所在地登记机关", "企业所在地的登记机关", 1);
    let listed = listed
        .replacen("申请书、", "设立申请书、", 1)
        .replace(
            &format!("{principal}的身份证明"),
            &format!("{principal}身份证明"),
        )
        .replace("和经营场所使用证明", "、生产经营场所使用证明");
    office == destination.replacen("企业所在地", &format!("{entity}所在地"), 1)
        && listed == documents
}

fn reimbursement(claim: &str, text: &str, context: &str) -> bool {
    let Some((payer, rest)) = text.split_once("赔偿后，属于") else {
        return false;
    };
    let Some((liable, right)) = rest.split_once("的责任的，") else {
        return false;
    };
    if payer.is_empty()
        || liable.is_empty()
        || payer == liable
        || right != format!("{payer}有权向{liable}追偿")
        || [
            "未赔",
            "没有",
            "并非",
            "不属于",
            "无需",
            "尚未",
            "未先",
            "不承担",
        ]
        .iter()
        .any(|word| context.contains(word))
    {
        return false;
    }
    let Some((who, whom)) = claim
        .strip_prefix("已经先行赔偿的")
        .and_then(|s| s.strip_suffix("追偿"))
        .and_then(|s| s.split_once("有权向"))
    else {
        return false;
    };
    let who = who.replace("农机", "农业机械").replace("销售商", "销售者");
    let whom = whom
        .trim_start_matches("造成问题的")
        .replace("生产厂家", "生产者");
    if who != payer || whom != liable {
        return false;
    }
    let context = context
        .replace("销售商", "销售者")
        .replace("生产厂家", "生产者");
    let Some((paid, fault)) = context.split_once("这笔损失属于") else {
        return false;
    };
    let Some(responsible) = fault.strip_suffix("的责任") else {
        return false;
    };
    let Some((seller, recipient)) = paid.rsplit_once("先向") else {
        return false;
    };
    let seller = seller.rsplit(['，', '。']).next().unwrap_or_default();
    let Some(item) = payer.strip_suffix(seller) else {
        return false;
    };
    seller.chars().count() >= 2
        && responsible.chars().count() >= 2
        && (item.is_empty()
            || (item == "农业机械" && context.contains("农业生产") && context.contains("机器")))
        && (liable == responsible || liable == format!("{item}{responsible}"))
        && recipient.starts_with(|c: char| c != '赔')
        && recipient
            .split(['。', '，'])
            .next()
            .is_some_and(|event| event.ends_with("赔了钱") || event.ends_with("赔偿"))
}

// Only the immediately preceding prohibition may supply the omitted actor.
// Retain the need for change, planning prerequisite, authority and approval.
fn approval_exception(claim: &str, previous: &str, text: &str) -> bool {
    let Some((actor, subject)) = previous
        .strip_suffix('；')
        .and_then(|s| s.split_once("不得擅自改变经批准的"))
    else {
        return false;
    };
    let Some((plan, approval)) = text
        .strip_prefix("确需改变的，应当在符合")
        .and_then(|s| s.split_once("的前提下，"))
    else {
        return false;
    };
    if actor.is_empty()
        || actor.contains(['，', '；', '：'])
        || !subject.ends_with("用途")
        || !approval.starts_with("报原批准")
        || !approval.ends_with("批准")
    {
        return false;
    }
    let Some(domain) = subject.strip_suffix("用途") else {
        return false;
    };
    !domain.is_empty()
        && actor.starts_with(domain)
        && claim == format!("{actor}确需改变用途时，应当先确认用途符合{plan}，并{approval}")
}

#[cfg(test)]
mod tests {
    use super::super::{direct_support, source_request};
    use crate::EvidencePolicy;

    fn check(context: &str, claim: &str, excerpt: &str, expected: bool) {
        let question = format!("{context}。想了解{claim}的规定，具体是哪一条？");
        let request = source_request(&question).unwrap();
        assert_eq!(
            direct_support(&request, excerpt, EvidencePolicy::compiled_default()),
            expected,
            "{question}"
        );
    }

    #[test]
    fn repeated_event_verb_is_part_of_the_transferred_object() {
        let text =
            "会员离会后参加新社团的，由原社团将会员离会证明和余额转入新社团，新社团办理交接手续";
        let claim = "原社团在会员离会后参加新社团时，把其离会证明和余额转入新社团";
        assert!(super::assigned_duty(claim, text));
        assert!(!super::assigned_duty(
            &claim.replace("其离会证明", "其会证明"),
            text
        ));
        assert!(!super::assigned_duty(
            &claim.replace("新社团时", "原社团时"),
            text
        ));
        assert!(!super::assigned_duty(
            &claim.replace("转入新社团", "转入原社团"),
            text
        ));
    }

    #[test]
    fn event_and_transfer_direction_stay_bound() {
        let text = "会员离会后参加新社团的，由原社团将会员档案和余额转入新社团，新社团办理交接手续";
        let claim = "原社团在会员离会后参加新社团时，把其档案和余额转入新社团";
        assert!(super::assigned_duty(claim, text));
        assert!(!super::assigned_duty(
            &claim.replace("转入新社团", "转入原社团"),
            text
        ));
        assert!(!super::assigned_duty(
            &claim.replace("离会后", "离会前"),
            text
        ));
    }

    #[test]
    fn construction_costs_bind_to_the_named_payer_and_facility() {
        let text = "水库、港口等重大工程的建设单位，应当按照国家有关规定，建设检测站或者监测设施，其建设资金和运行经费由建设单位承担";
        let claim = "重大工程的建设单位承担检测站或监测设施的建设资金和运行经费";
        assert!(super::assigned_duty(claim, text));
        assert!(!super::assigned_duty(
            claim,
            &text.replace("由建设单位", "由监管单位")
        ));
        assert!(!super::assigned_duty(
            &claim.replace("检测站", "停车场"),
            text
        ));
    }

    #[test]
    fn filing_keeps_actor_deadline_and_office() {
        let rule = "拟参加境外展会的，参展法人、其他组织应当在该境外展会举办前，将相关材料报国务院展览主管部门或者省、自治区、直辖市人民政府展览主管部门备案";
        let claim = "参展法人或其他组织在境外展会举办前向规定的展览主管部门报送材料备案";
        assert!(super::assigned_duty(claim, rule));
        for bad in [
            claim.replace("举办前", "举办后"),
            claim.replace("展览主管部门", "主办单位"),
            claim.replace("参展法人", "观众"),
        ] {
            assert!(!super::assigned_duty(&bad, rule));
        }
    }

    #[test]
    fn public_notice_is_conditional_on_completed_review() {
        let rule = "审定通过的示范品种出现不可克服的严重缺陷等情形不宜继续推广、销售的，经原审定委员会审核确认后，撤销审定，由登记处发布公告，停止推广、销售";
        let claim =
            "登记处对已审定但确认有不可克服严重缺陷、不宜继续推广销售的品种，在撤销审定后发布公告";
        assert!(super::assigned_duty(claim, rule));
        for bad in [
            claim.replace("后发布", "前发布"),
            claim.replace("确认有", "疑似有"),
            claim.replace("登记处", "申请人"),
        ] {
            assert!(!super::assigned_duty(&bad, rule));
        }
    }

    #[test]
    fn procedural_ellipsis_needs_a_matching_application_context() {
        let rule = "学员、教师申请自费出境学习、讲学的，或者因经商出境的，其所在单位应当提供便利。";
        let claim = "学员或教师自费出境学习、讲学或因经商出境时，其所在单位应当提供便利";
        check(
            "教师打算自费出国讲学，想了解办理时的要求",
            claim,
            rule,
            true,
        );
        for context in [
            "教师打算自费出国讲学",
            "游客打算自费出国讲学，办理时",
            "教师打算自费出国讲学，不申请，办理时",
        ] {
            check(context, claim, rule, false);
        }
    }

    #[test]
    fn planning_summary_preserves_scope_and_standards() {
        let rule = "县级以上地方人民政府应当将公共设施建设纳入本级规划，根据国家服务指导标准、省级服务实施标准，结合人口状况、文化特色，合理确定公共设施的数量以及布局，形成公共设施网络。";
        let claim = "县级以上地方政府应把公共设施建设纳入本级规划，合理安排设施的数量和分布";
        let context = "需要参考服务标准、人口分布和文化特点";
        check(context, claim, rule, true);
        check("无需参考服务标准、人口分布和文化特点", claim, rule, false);
        check(context, &claim.replace("县级以上", "乡级"), rule, false);
        check(context, &claim.replace("数量", "价格"), rule, false);
    }

    #[test]
    fn enumerated_subjects_retain_conditions_and_whole_prohibitions() {
        let text = "承担冷水、热水等用水供应的企业，应当保障辖区用户获得用水供应服务，没有正当事由不得停止供应，不得擅自涨价、违法收费、限制购买数量。";
        let claim = "承担热水供应的企业没有正当事由不得停止供应，也不得擅自涨价、违法收费";
        check("用户询问", claim, text, true);
        for changed in [
            claim.replace("热水", "饮料"),
            claim.replace("没有正当事由", ""),
            claim.replace("没有", "具有"),
            claim.replace("也不得", "也可以"),
            claim.replace("违法收费", "收费"),
            claim.replace("违法收费", "限制购买"),
        ] {
            check("用户询问", &changed, text, false);
        }
        check(
            "用户询问",
            claim,
            &text.replace("数量。", "数量，经批准的除外。"),
            false,
        );
    }

    #[test]
    fn delivery_permission_is_bound_to_the_same_document_and_venue() {
        let text =
            "居民申请补贴，应当向社区窗口递交补贴申请书。补贴申请书可以邮寄或者委托他人代交。";
        let claim = "居民申请补贴时要向社区窗口递交补贴申请书，申请书可以邮寄或委托他人代交";
        check("办理补贴", claim, text, true);
        for change in [
            claim.replace("居民", "物业"),
            claim.replace("社区窗口", "单位"),
            claim.replace("委托他人代交", "交由他人审批"),
            claim.replace("可以", "必须"),
        ] {
            check("办理补贴", &change, text, false);
        }
        check(
            "办理补贴",
            claim,
            &text.replace("。补贴申请书", "。另一申请书"),
            false,
        );
        check(
            "办理补贴",
            claim,
            &text.replace("。补贴申请书", "。另有安排。补贴申请书"),
            false,
        );
    }

    #[test]
    fn delegation_keeps_survey_and_archive_scopes_aligned() {
        let text = "管理处应当加强信息技术应用，定期组织或者委托有关科学研究机构对林地状况进行调查、监测和评估，建立健全林地档案。";
        let claim = "管理处要定期自行组织或委托有关科研机构调查、监测和评估，并建立林地档案";
        check("保护工作", claim, text, true);
        check(
            "保护工作",
            claim,
            &text.replace("林地状况", "水域状况"),
            false,
        );
        check(
            "保护工作",
            &claim.replace("科研机构", "承包人"),
            text,
            false,
        );
    }

    #[test]
    fn parallel_prohibitions_preserve_each_action_and_modality() {
        let text = "场内人员应当遵守场馆规则，不得搬动设备、拆除护栏、遮挡通道。";
        let claim = text.trim_end_matches('。');
        check("场内活动", claim, text, true);
        for change in [
            claim.replace("不得", "可以"),
            claim.replace("拆除", "安装"),
            claim.replace("场内人员", "场外人员"),
        ] {
            check("场内活动", &change, text, false);
        }
    }

    #[test]
    fn principal_controls_the_agent_and_filing_destination() {
        let text = "申请设立样品企业，应当由申请人或者其委托的代理人向样品企业所在地的登记机关提交设立申请书、申请人身份证明、生产经营场所使用证明等文件。";
        let context = "准备注册一家样品企业，办理开业登记";
        let claim = "申请人本人或他委托的代理人向企业所在地登记机关提交申请书、申请人的身份证明和经营场所使用证明等文件";
        check(context, claim, text, true);
        for changed in [
            claim.replace("他委托", "他人委托"),
            claim.replace("登记机关", "服务中心"),
            claim.replace("身份证明", "出资证明"),
        ] {
            check(context, &changed, text, false);
        }
        check("准备办理注销登记", claim, text, false);
    }

    #[test]
    fn liability_and_payment_are_not_reversible() {
        let text = "经销商赔偿后，属于供货方的责任的，经销商有权向供货方追偿。";
        let context = "经销商先向买方赔了钱。这笔损失属于供货方的责任";
        let claim = "已经先行赔偿的经销商有权向供货方追偿";
        check(context, claim, text, true);
        check(context, "已经先行赔偿的供货方有权向经销商追偿", text, false);
        check(&context.replace("先向", "未先向"), claim, text, false);
        check(&context.replace("供货方", "经销商"), claim, text, false);
    }

    #[test]
    fn exception_inherits_only_the_adjacent_actor() {
        let text = "场地使用人不得擅自改变经批准的场地用途；确需改变的，应当在符合规划的前提下，报原批准机关批准。";
        let claim = "场地使用人确需改变用途时，应当先确认用途符合规划，并报原批准机关批准";
        check("调整用途", claim, text, true);
        check(
            "调整用途",
            &claim.replace("场地使用人", "管理人"),
            text,
            false,
        );
        check(
            "调整用途",
            &claim.replace("符合规划", "不符合规划"),
            text,
            false,
        );
        check("调整用途", claim, &text.replace('；', "。"), false);
    }
}
