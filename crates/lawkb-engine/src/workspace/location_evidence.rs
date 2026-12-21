//! Recognize direct answers to questions about the floor occupied by a named place.
use super::{
    SEARCH_EXCERPT_CHAR_LIMIT, SearchHit, is_article_numeral_char, is_cjk, parse_article_number,
};

const FLOOR_QUESTIONS: &[&str] = &[
    "哪一层",
    "哪层",
    "第几层",
    "几层",
    "哪一楼",
    "哪楼",
    "第几楼",
    "几楼",
];
const LOCATION_PREDICATES: &[&str] = &["坐落于", "位于", "设在", "设于", "在"];
const BUILDING_SUFFIXES: &[&str] = &["大厦", "楼", "栋", "幢", "座", "馆"];
const SENTENCE_ENDS: [char; 6] = ['。', '！', '？', '!', '?', '\n'];
const QUALIFIERS: &[&str] = &[
    "如果",
    "假如",
    "若",
    "仅",
    "只有",
    "除外",
    "除非",
    "期间",
    "周末",
    "平时",
    "工作日",
    "节假日",
    "其余时间",
    "暂时",
    "暂设",
    "临时",
    "试运行",
    "原址",
    "原先",
    "先前",
    "此前",
    "过去",
    "曾经",
    "旧址",
    "旧馆",
    "原在",
    "原位于",
    "迁",
    "搬往",
    "搬至",
    "改至",
    "移至",
    "计划",
    "预计",
    "可能",
    "待定",
    "待确认",
    "未确认",
    "不一定",
    "待核实",
    "示例",
    "例如",
    "另行安排",
    "拟",
    "不在",
    "不位于",
    "未设",
    "不设在",
    "不设于",
    "不确定",
    "并非",
    "而非",
    "不是",
];

pub(super) fn supports(query: &str, hits: &[SearchHit]) -> bool {
    let query = query.trim().trim_end_matches(['?', '？']).trim_end();
    let Some(subject) = FLOOR_QUESTIONS
        .iter()
        .find_map(|suffix| query.strip_suffix(suffix))
        .and_then(|predicate| {
            LOCATION_PREDICATES
                .iter()
                .find_map(|p| predicate.strip_suffix(p))
        })
        .and_then(place_subject)
    else {
        return false;
    };

    let mut address = None;
    for hit in hits {
        if !hit.excerpt.contains(subject) {
            continue;
        }
        // A clipped excerpt can omit a qualification or a second location.
        if hit.excerpt.chars().count() >= SEARCH_EXCERPT_CHAR_LIMIT {
            return false;
        }
        let mut sentences = hit
            .excerpt
            .split_inclusive(SENTENCE_ENDS)
            .map(str::trim)
            .filter(|sentence| !sentence.is_empty())
            .peekable();
        let mut previous = "";
        while let Some(sentence) = sentences.next() {
            let heading = previous.ends_with(['：', ':']) && has_qualifier(previous);
            previous = sentence;
            if !sentence.contains(subject) {
                continue;
            }
            if sentence.ends_with(['？', '?']) || has_qualifier(sentence) {
                return false;
            }
            let mut clauses = sentence
                .trim_end_matches(SENTENCE_ENDS)
                .split(['，', ',', '；', ';']);
            let Some(place) = clauses
                .next()
                .and_then(|clause| clause.strip_prefix(subject))
                .and_then(|predicate| {
                    LOCATION_PREDICATES
                        .iter()
                        .find_map(|p| predicate.strip_prefix(p))
                })
                .map(str::trim)
            else {
                continue;
            };
            let Some((building, floor)) = floor_address(place) else {
                // An unresolved location statement about this subject could contradict a hit.
                return false;
            };
            if heading
                || clauses.any(mentions_numbered_floor)
                || sentences
                    .peek()
                    .is_some_and(|next| qualification_or_additional_floor(next))
                || address.is_some_and(|previous| previous != (building, floor))
            {
                return false;
            }
            address = Some((building, floor));
        }
    }
    address.is_some()
}

fn place_subject(value: &str) -> Option<&str> {
    let subject = value.trim();
    (subject
        .chars()
        .filter(|&character| is_cjk(character))
        .count()
        >= 3
        && subject
            .chars()
            .all(|character| is_cjk(character) || character.is_ascii_alphanumeric())
        && !subject.contains(['的', '和', '与', '或', '及'])
        && !has_qualifier(subject))
    .then_some(subject)
}

fn has_qualifier(value: &str) -> bool {
    QUALIFIERS.iter().any(|qualifier| value.contains(qualifier))
}

fn qualification_or_additional_floor(sentence: &str) -> bool {
    has_qualifier(sentence)
        || (mentions_numbered_floor(sentence)
            && [
                "另有",
                "另设",
                "另在",
                "还设",
                "也设",
                "亦设",
                "还在",
                "也在",
                "另一处",
            ]
            .iter()
            .any(|phrase| sentence.contains(phrase)))
}

fn mentions_numbered_floor(clause: &str) -> bool {
    let mut previous = ' ';
    for character in clause.chars() {
        if matches!(character, '层' | '楼') && is_article_numeral_char(previous) {
            return true;
        }
        previous = character;
    }
    false
}

fn floor_address(place: &str) -> Option<(&str, i64)> {
    let without_unit = place.strip_suffix(['层', '楼'])?.trim_end();
    let building = without_unit.trim_end_matches(is_article_numeral_char);
    let number = parse_article_number(&without_unit[building.len()..])?;
    let building = building.trim_end();
    let building = building.strip_suffix('第').unwrap_or(building);
    let (building, floor) = match building
        .strip_suffix("地下")
        .or_else(|| building.strip_suffix('负'))
    {
        Some(building) => (building.trim_end(), -i64::from(number)),
        None => (building.trim_end(), i64::from(number)),
    };
    if !building.is_empty() {
        let name = BUILDING_SUFFIXES
            .iter()
            .find_map(|suffix| building.strip_suffix(suffix))?;
        if name.is_empty()
            || name.contains([
                '楼', '栋', '幢', '座', '层', '和', '与', '或', '及', '至', '到',
            ])
            || !name
                .chars()
                .all(|character| is_cjk(character) || character.is_ascii_alphanumeric())
        {
            return None;
        }
    }
    Some((building, floor))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AuthorityStatus, BlockRevisionId, LegalVersionId, SourceKind};
    use uuid::Uuid;

    fn hit(excerpt: &str) -> SearchHit {
        SearchHit {
            block_id: BlockRevisionId::from_uuid(Uuid::from_u128(1)),
            legal_unit_id: None,
            version_id: LegalVersionId::from_uuid(Uuid::from_u128(2)),
            generation_id: None,
            title: "蒲草展间设在侧楼二层".into(),
            document_title: "虚构展馆守则".into(),
            excerpt: excerpt.into(),
            excerpt_highlight: None,
            source_kind: SourceKind::Regulation,
            source_id: "fictional".into(),
            source_url: None,
            jurisdiction: None,
            tags: Vec::new(),
            authority_status: AuthorityStatus::Effective,
            effective_from: None,
            effective_to: None,
            exact_match: false,
            lexical_rank: None,
            dense_rank: None,
            dense_similarity: None,
            fused_score: None,
        }
    }

    #[test]
    fn answers_a_floor_question_with_an_explicit_location() {
        for (question, text) in [
            ("蒲草展间在哪一层？", "蒲草展间设在侧楼二层，室内备有画架。"),
            ("声音档案室位于第几层", "声音档案室位于大厦A座第12层。"),
            ("清点室设在几楼", "清点室设在地下一层。"),
        ] {
            assert!(supports(question, &[hit(text)]), "{question}: {text}");
        }
    }

    #[test]
    fn declines_floors_outside_the_place_or_the_questions_scope() {
        const QUESTION: &str = "蒲草展间在哪一层";
        for text in [
            "蒲草展间常年开放；储物间设在侧楼二层。",
            "红蒲草展间设在侧楼二层。",
            "蒲草展间的入口设在侧楼二层。",
            "蒲草展间设在侧楼，开放两层。",
            "蒲草展间设在侧楼二层？",
            "蒲草展间设在侧楼二层的公告仍待确认。",
            "蒲草展间设在侧楼二层，但不一定。",
            "蒲草展间不在侧楼二层。",
            "蒲草展间位于侧楼二层或三层。",
            "蒲草展间位于侧楼二层；副楼三层也设有展间。",
            "蒲草展间位于侧楼二层。副楼三层另有一处。",
            "蒲草展间位于侧楼二层。蒲草展间位于副楼二层。",
            "试运行期间，蒲草展间位于侧楼二层。",
            "蒲草展间设在侧楼二层，活动期间除外。",
            "临时安排：\n蒲草展间设在侧楼二层。",
            "蒲草展间设在侧楼二层。周末另行安排。",
            "蒲草展间原在侧楼二层，现已迁至副楼。",
            "蒲草展间设在侧楼二层，随后搬迁至副楼。",
            "开放时间请到入口处查看。",
        ] {
            assert!(!supports(QUESTION, &[hit(text)]), "{text}");
        }
        for question in [
            "蒲草展间在哪里",
            "蒲草展间在哪一层开放",
            "蒲草展间和库房在哪一层",
            "参观蒲草展间在哪一层登记",
            "在哪一层",
        ] {
            assert!(!supports(question, &[hit("蒲草展间设在侧楼二层。")]));
        }
    }

    #[test]
    fn declines_conflicting_addresses_across_hits() {
        let east = hit("蒲草展间设在侧楼二层。");
        let west = hit("蒲草展间在副楼2层。");
        assert!(!supports("蒲草展间在哪一层", &[east, west]));
    }

    #[test]
    fn declines_a_location_statement_that_may_have_been_clipped() {
        let address = "蒲草展间设在侧楼二层";
        let padding = "。".repeat(SEARCH_EXCERPT_CHAR_LIMIT - address.chars().count());
        assert!(!supports(
            "蒲草展间在哪一层",
            &[hit(&format!("{padding}{address}"))],
        ));
    }
}
