//! Veto unsupported presuppositions without promoting any candidate.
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

// Longest match first: 不允许 cannot also count as 允许.
fn parse(text: &str, lex: &ClaimDirectionLexicon) -> (Vec<Direction>, String) {
    let groups = [
        (Direction::Permission, &lex.permission),
        (Direction::Prohibition, &lex.prohibition),
        (Direction::Obligation, &lex.obligation),
        (Direction::Exemption, &lex.exemption),
    ];
    let mut found = Vec::new();
    let mut topic = String::new();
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
            topic.push_str(&text[end..i]);
            topic.push(' ');
            end = i + term.len();
            found.push(direction);
        }
    }
    topic.push_str(&text[end..]);
    (found, topic)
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
    for sentence in excerpt.split(['。', '；', ';', '\n', '！', '？']) {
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

pub(super) fn unsupported(query: &str, hits: &[SearchHit], policy: &EvidencePolicy) -> bool {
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
    let (claims, content) = parse(query, lex);
    let Some(&direction) = claims.first() else {
        return false;
    };
    let topic = distinctive_cjk_bigrams(&content, policy);
    if topic.is_empty() || claims.iter().any(|d| *d != direction) {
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
        for sentence in hit.excerpt.split(['。', '；', ';', '\n', '！', '？']) {
            for clause in sentence.split(['，', ',']) {
                let (evidence, content) = parse(clause, lex);
                if evidence.is_empty() && clause != sentence {
                    continue;
                }
                let words = distinctive_cjk_bigrams(&content, policy);
                let shared = topic.intersection(&words).count();
                if shared < 2.min(topic.len()) || !same_scope(query, sentence, clause, lex) {
                    continue;
                }
                // When two clauses share the same actor, the second can omit
                // it. Prefer a full object match over an equal partial match.
                let score = (shared, usize::from(shared == words.len()));
                let aligned = !evidence.is_empty() && evidence.iter().all(|d| *d == direction);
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
            assert_eq!(parse(text, lex).0, [Direction::Prohibition]);
        }
        assert_eq!(
            parse("所有权人应当登记设备", lex).0,
            [Direction::Obligation]
        );
        assert_eq!(parse("行政许可申请的具体要求", lex).0, []);
    }
}
