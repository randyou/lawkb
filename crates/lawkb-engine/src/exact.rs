use time::Date;

use crate::model::{AuthorityFilter, AuthorityStatus};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ParsedExactQuery {
    pub title: String,
    pub article: Option<String>,
}

pub(crate) fn parse_exact_query(query: &str) -> Option<ParsedExactQuery> {
    let compact = compact_whitespace(query);
    let article_span = find_last_article(&compact)?;
    let article = normalize_article_key(&compact[article_span.start..article_span.end])?;
    let remaining = format!(
        "{}{}",
        &compact[..article_span.start],
        &compact[article_span.end..]
    );
    let title = normalize_title(&remaining);
    if title.is_empty() {
        return None;
    }
    Some(ParsedExactQuery {
        title,
        article: Some(article),
    })
}

pub(crate) fn parse_title_only_query(query: &str) -> Option<String> {
    let compact = compact_whitespace(query);
    if find_last_article(&compact).is_some() {
        return None;
    }
    let title = normalize_title(&compact);
    (!title.is_empty()).then_some(title)
}

fn open_followup(question: &str) -> bool {
    // Do not let one interrogative clause mask a new assertion.
    // A leading topic is not itself a question. Only elide a nominal
    // topic, never a standalone clause or an assertion after the question.
    let question = question
        .strip_prefix("关于")
        .and_then(|rest| rest.split_once(['，', ',']))
        .filter(|(topic, _)| {
            !topic.trim().is_empty()
                && !topic.contains(['；', ';', '？', '?'])
                && ![
                    "必须", "应当", "不得", "一律", "无需", "可以", "不必", "禁止", "允许",
                ]
                .iter()
                .any(|word| topic.contains(word))
        })
        .map_or(question, |(_, rest)| rest);
    question.split(['，', ',', '；', ';']).all(|part| {
        [
            "什么",
            "哪些",
            "如何",
            "怎样",
            "是否",
            "能否",
            "由谁",
            "向谁",
            "哪一级",
            "哪个",
        ]
        .iter()
        .any(|word| part.contains(word))
    })
}

/// A full reference followed by a request to read or explain that article.
/// The caller still checks the complete query for unsupported claims.
pub(crate) fn parse_citation_question(query: &str) -> Option<ParsedExactQuery> {
    let (reference, tail) = query.trim().strip_prefix('《')?.split_once('》')?;
    let tail = tail.trim_start();
    if !tail.starts_with('第') {
        return None;
    }
    let span = find_article_at(tail, 0)?;
    let mut sentences = tail[span.end..].split(['？', '?', '。']);
    let request = sentences.next()?.trim();
    let topic_lookup = request
        .strip_prefix('对')
        .and_then(|topic| topic.strip_suffix("有什么规定"))
        .is_some_and(|topic| {
            !topic.is_empty()
                && !topic.contains(['《', '》', '，', '。'])
                && find_last_article(topic).is_none()
        });
    if !topic_lookup
        && !matches!(
            request,
            "是怎样规定的" | "是怎么规定的" | "规定了什么" | "的内容是什么" | ""
        )
    {
        return None;
    }
    // Only open questions may accompany this lookup. A second assertion or
    // citation must go through ordinary query parsing and evidence checks.
    let mut rest = sentences.map(str::trim).filter(|part| !part.is_empty());
    let followup = rest.next();
    if request.is_empty() && followup.is_none() {
        return None;
    }
    if let Some(question) = followup
        && (rest.next().is_some()
            || question.contains(['《', '》'])
            || find_last_article(question).is_some()
            || !open_followup(question))
    {
        return None;
    }
    let title = normalize_title(reference);
    (!title.is_empty()).then_some(ParsedExactQuery {
        title,
        article: Some(span.key),
    })
}

#[cfg(test)]
#[test]
fn leading_citation_requires_a_complete_reference_and_open_followup() {
    let exact =
        parse_citation_question("《器材管理办法》第十二条是怎样规定的？保管员需要哪些手续？")
            .unwrap();
    assert_eq!(
        normalize_article_key("markdown:2:第一条").as_deref(),
        Some("1")
    );
    assert!(normalize_article_key("markdown:2:第一条的说明").is_none());
    assert!(normalize_article_key("markdown:7:第一条").is_none());
    assert_eq!(exact.title, "器材管理办法");
    for followup in [
        "保管工作由谁负责，列入哪一级预算？",
        "向谁报告？",
        "关于保管条件和期限，申请人需要哪些材料？",
        "由哪个机构负责？",
    ] {
        let query = format!("《器材管理办法》第六条是怎么规定的？{followup}");
        assert_eq!(
            parse_citation_question(&query).unwrap().article.as_deref(),
            Some("6")
        );
    }
    for followup in [
        "谁都无需登记。",
        "关于一律无需登记，材料由谁保管？",
        "由谁负责？无需登记。",
        "由谁按第七条办理？",
        "由谁负责，任何人一律免登记。",
    ] {
        let query = format!("《器材管理办法》第六条是怎么规定的？{followup}");
        assert!(parse_citation_question(&query).is_none(), "{query}");
    }
    assert!(parse_citation_question("《器材管理办法》第一条对借用手续有什么规定？").is_some());
    assert!(parse_citation_question("《器材管理办法》第一条对第二条有什么规定？").is_none());
    assert_eq!(exact.article.as_deref(), Some("12"));
    assert!(parse_citation_question("《器材管理办法》第十二条").is_none());
    assert!(parse_citation_question("《器材管理办法》哪一条规定提交申请？").is_none());
    assert!(
        parse_citation_question("《器材管理办法》第十二条是怎样规定的？保管员一律不用登记。")
            .is_none()
    );
    assert!(
        parse_citation_question("《器材管理办法》第十二条是怎样规定的？第十三条需要什么手续？")
            .is_none()
    );
    assert!(parse_exact_query("器材管理办法里具体是哪一条？").is_none());
}

pub(crate) fn normalize_title(value: &str) -> String {
    normalize_text(value)
}

pub(crate) fn normalize_article_key(value: &str) -> Option<String> {
    // The worker stores Markdown headings as markdown:<level>:<title>.
    // Only a whole article label is an exact citation, never a heading that
    // merely mentions an article or carries an unrelated subtitle.
    let value = if let Some(markdown) = value.strip_prefix("markdown:") {
        let (level, heading) = markdown.split_once(':')?;
        if !matches!(level, "1" | "2" | "3" | "4" | "5" | "6") || !heading.starts_with('第') {
            return None;
        }
        heading
    } else {
        value
    };
    let compact = compact_whitespace(value);
    let span = find_article_at(&compact, 0)?;
    if span.end != compact.len() {
        return None;
    }
    Some(span.key)
}

fn compact_whitespace(value: &str) -> String {
    value
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect()
}

pub(crate) fn title_matches(stored: &str, query_normalized: &str) -> bool {
    let normalized = normalize_title(stored);
    let base = normalize_title(strip_trailing_parentheticals(stored));
    let stored_short = normalized
        .strip_prefix("中华人民共和国")
        .unwrap_or(&normalized);
    let base_short = base.strip_prefix("中华人民共和国").unwrap_or(&base);
    let query_short = query_normalized
        .strip_prefix("中华人民共和国")
        .unwrap_or(query_normalized);
    normalized == query_normalized
        || stored_short == query_short
        || (base.chars().count() >= 2 && (base == query_normalized || base_short == query_short))
}

fn strip_trailing_parentheticals(mut value: &str) -> &str {
    loop {
        let trimmed = value.trim_end();
        let Some(close) = trimmed.chars().last() else {
            return trimmed;
        };
        let open = match close {
            ')' => '(',
            '）' => '（',
            _ => return trimmed,
        };
        let before_close = &trimmed[..trimmed.len() - close.len_utf8()];
        let Some(open_index) = before_close.rfind(open) else {
            return trimmed;
        };
        let prefix = before_close[..open_index].trim_end();
        if prefix.is_empty() {
            return trimmed;
        }
        value = prefix;
    }
}

pub(crate) fn authority_is_visible(
    status: AuthorityStatus,
    effective_from: Option<Date>,
    effective_to: Option<Date>,
    as_of: Date,
    filter: AuthorityFilter,
) -> bool {
    if filter == AuthorityFilter::IncludeAll {
        return true;
    }
    if status != AuthorityStatus::Effective {
        return false;
    }
    let Some(effective_from) = effective_from else {
        return false;
    };
    effective_from <= as_of && effective_to.is_none_or(|end| as_of <= end)
}

fn normalize_text(value: &str) -> String {
    value
        .chars()
        .filter_map(|character| {
            let character = match character {
                '０'..='９' => char::from_u32(character as u32 - '０' as u32 + '0' as u32)?,
                other => other,
            };
            if character.is_ascii_alphanumeric() || is_cjk(character) {
                Some(character.to_ascii_lowercase())
            } else {
                None
            }
        })
        .collect()
}

fn is_cjk(character: char) -> bool {
    matches!(
        character as u32,
        0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff
    )
}

#[derive(Clone, Debug)]
struct ArticleSpan {
    start: usize,
    end: usize,
    key: String,
}

fn find_last_article(value: &str) -> Option<ArticleSpan> {
    let mut best = None;
    for (start, character) in value.char_indices() {
        if character != '第' && !is_numeral_char(character) {
            continue;
        }
        if character == '一' && value[..start].ends_with('哪') && value[start..].starts_with("一条")
        {
            continue;
        }
        if let Some(span) = find_article_at(value, start) {
            let replace = best.as_ref().is_none_or(|current: &ArticleSpan| {
                span.end > current.end || (span.end == current.end && span.start < current.start)
            });
            if replace {
                best = Some(span);
            }
        }
    }
    best
}

fn find_article_at(value: &str, start: usize) -> Option<ArticleSpan> {
    let numeral_start = if value[start..].starts_with('第') {
        start + '第'.len_utf8()
    } else {
        start
    };
    let mut numeral_end = numeral_start;
    for (offset, character) in value[numeral_start..].char_indices() {
        if character == '条' {
            numeral_end = numeral_start + offset;
            let number = parse_number(&value[numeral_start..numeral_end])?;
            let after_article = numeral_end + '条'.len_utf8();
            let (suffix, end) = parse_suffix(value, after_article);
            let key = suffix.map_or_else(|| number.to_string(), |part| format!("{number}-{part}"));
            return Some(ArticleSpan { start, end, key });
        }
        if !is_numeral_char(character) {
            return None;
        }
        numeral_end = numeral_start + offset + character.len_utf8();
    }
    let _ = numeral_end;
    None
}

fn parse_suffix(value: &str, start: usize) -> (Option<u32>, usize) {
    let remaining = &value[start..];
    let Some(rest) = remaining.strip_prefix('之') else {
        return (None, start);
    };
    let mut consumed = '之'.len_utf8();
    let mut numeral = String::new();
    for character in rest.chars() {
        if !is_numeral_char(character) {
            break;
        }
        numeral.push(character);
        consumed += character.len_utf8();
    }
    if numeral.is_empty() {
        return (None, start);
    }
    match parse_number(&numeral) {
        Some(part) if part > 0 => {
            let numeral_end = start + consumed;
            let end = if value[numeral_end..].starts_with('条') {
                numeral_end + '条'.len_utf8()
            } else {
                numeral_end
            };
            (Some(part), end)
        }
        _ => (None, start),
    }
}

fn is_numeral_char(character: char) -> bool {
    character.is_ascii_digit()
        || matches!(
            character,
            '零' | '〇'
                | '一'
                | '二'
                | '两'
                | '三'
                | '四'
                | '五'
                | '六'
                | '七'
                | '八'
                | '九'
                | '十'
                | '百'
                | '千'
        )
}

fn parse_number(value: &str) -> Option<u32> {
    if value.is_empty() {
        return None;
    }
    if value.chars().all(|character| character.is_ascii_digit()) {
        return value.parse().ok().filter(|number| *number > 0);
    }
    let mut total = 0_u32;
    let mut current_digit = None;
    let mut saw_any = false;
    for character in value.chars() {
        if let Some(digit) = chinese_digit(character) {
            if digit == 0 {
                if current_digit.is_some() {
                    return None;
                }
                saw_any = true;
                continue;
            }
            if current_digit.is_some() {
                return None;
            }
            current_digit = Some(digit);
            saw_any = true;
            continue;
        }
        let unit = match character {
            '十' => 10,
            '百' => 100,
            '千' => 1000,
            _ => return None,
        };
        let digit = current_digit.take().unwrap_or(1);
        total = total.checked_add(digit.checked_mul(unit)?)?;
        saw_any = true;
    }
    if let Some(digit) = current_digit {
        total = total.checked_add(digit)?;
    }
    saw_any.then_some(total).filter(|number| *number > 0)
}

fn chinese_digit(character: char) -> Option<u32> {
    match character {
        '零' | '〇' => Some(0),
        '一' => Some(1),
        '二' | '两' => Some(2),
        '三' => Some(3),
        '四' => Some(4),
        '五' => Some(5),
        '六' => Some(6),
        '七' => Some(7),
        '八' => Some(8),
        '九' => Some(9),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Month;

    #[test]
    fn parses_common_article_forms() {
        assert_eq!(
            parse_exact_query("《中华人民共和国民法典》第五百六十三条"),
            Some(ParsedExactQuery {
                title: "中华人民共和国民法典".into(),
                article: Some("563".into())
            })
        );
        assert_eq!(
            parse_exact_query("民法典 563 条")
                .unwrap()
                .article
                .as_deref(),
            Some("563")
        );
        assert_eq!(
            parse_exact_query("民法典第五百六十三条之一")
                .unwrap()
                .article
                .as_deref(),
            Some("563-1")
        );
        assert_eq!(
            normalize_article_key("第一百零五条").as_deref(),
            Some("105")
        );
        assert_eq!(normalize_article_key("第十条").as_deref(), Some("10"));
    }

    #[test]
    fn short_title_matches_only_the_expected_prefix_variant() {
        assert!(title_matches("中华人民共和国民法典", "民法典"));
        assert!(title_matches("劳动合同法", "中华人民共和国劳动合同法"));
        assert!(!title_matches("中华人民共和国民事诉讼法", "民法典"));
    }

    #[test]
    fn trailing_parenthetical_annotations_do_not_block_exact_title_matching() {
        assert!(title_matches(
            "滨海市演示数据治理条例（虚构）",
            "滨海市演示数据治理条例"
        ));
        assert!(title_matches("中华人民共和国专利法（2008）", "专利法"));
        assert!(title_matches("示例规则（2020）（修订）", "示例规则"));
        assert!(!title_matches("示例规则（草案）补充规定", "示例规则"));
        assert!(!title_matches("法（草案）", "法"));
    }

    #[test]
    fn effective_filter_requires_a_proven_interval() {
        let as_of = Date::from_calendar_date(2026, Month::December, 18).unwrap();
        let from = Date::from_calendar_date(2020, Month::January, 1).unwrap();
        assert!(authority_is_visible(
            AuthorityStatus::Effective,
            Some(from),
            None,
            as_of,
            AuthorityFilter::EffectiveOnly
        ));
        assert!(!authority_is_visible(
            AuthorityStatus::Effective,
            None,
            None,
            as_of,
            AuthorityFilter::EffectiveOnly
        ));
        assert!(!authority_is_visible(
            AuthorityStatus::Unknown,
            Some(from),
            None,
            as_of,
            AuthorityFilter::EffectiveOnly
        ));
        assert!(authority_is_visible(
            AuthorityStatus::Unknown,
            None,
            None,
            as_of,
            AuthorityFilter::IncludeAll
        ));
    }
}
