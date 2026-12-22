//! Resolve roles within a statement, or across an adjacent exception clause.
use super::Request;

pub(super) fn supported(request: &Request<'_>, previous: &str, statement: &str) -> bool {
    let claim = request.body.replace("或者", "或");
    let text = statement.replace("或者", "或");
    let context = request.context;
    timed_transfer(&claim, &text)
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
