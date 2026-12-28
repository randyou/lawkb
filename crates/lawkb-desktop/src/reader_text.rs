//! Static authoritative text must expose the platform's read-only text ranges,
//! without changing its appearance or participating in Tab navigation.
use std::ops::Range;

use gpui_kit::{
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role,
    StatefulInteractiveElement as _, Styled as _, StyledText, TextLayout, accesskit, div,
};
use unicode_segmentation::UnicodeSegmentation as _;

pub(crate) fn body(id: String, text: String, line_height: Pixels) -> impl IntoElement {
    // StyledText uses the same GPUI text measurement and painting as SharedString.
    // Its layout also supplies the actual soft-wrap boundaries after prepaint.
    let painted = StyledText::new(text.clone());
    let layout = painted.layout().clone();
    div()
        .id(id)
        .role(Role::Label)
        .aria_value(text.clone())
        .whitespace_normal()
        .line_height(line_height)
        .child(painted)
        .a11y_synthetic_children(move |builder| {
            let lines = visual_lines(&text, &layout);
            let runs = text_runs(&text, &lines);
            let ids: Vec<_> = runs
                .iter()
                .map(|run| builder.synthetic_node_id(("reader-text-run", run.bytes.start)))
                .collect();
            for (index, run) in runs.iter().enumerate() {
                let mut node = accesskit::Node::new(Role::TextRun);
                node.set_value(&text[run.bytes.clone()]);
                node.set_character_lengths(&run.character_lengths[..]);
                node.set_word_starts(&run.word_starts[..]);
                if run.continues {
                    node.set_next_on_line(ids[index + 1]);
                }
                if index > 0 && runs[index - 1].continues {
                    node.set_previous_on_line(ids[index - 1]);
                }
                builder.push_child(ids[index], node);
            }
        })
}

/// Preserve every original byte, including hard line breaks. Soft wraps are
/// range boundaries, not inserted newlines. If shaping cannot describe the
/// original text, retain its logical lines rather than losing source content.
fn visual_lines(text: &str, layout: &TextLayout) -> Vec<Range<usize>> {
    if layout.text() == text {
        let mut lines = Vec::new();
        let mut start = 0;
        for line in layout.line_layouts() {
            let mut previous = start;
            let mut valid = true;
            for boundary in &line.wrap_boundaries {
                let offset = start
                    + line.unwrapped_layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix].index;
                if offset > previous && offset < start + line.len() && text.is_char_boundary(offset)
                {
                    lines.push(previous..offset);
                    previous = offset;
                } else {
                    valid = false;
                    break;
                }
            }
            if !valid {
                return logical_lines(text);
            }
            let end = start + line.len();
            // GPUI's shaping splits on LF; preserve that actual byte in the run.
            let end = end + usize::from(text.as_bytes().get(end) == Some(&b'\n'));
            if end > text.len() || !text.is_char_boundary(end) {
                return logical_lines(text);
            }
            if previous < end {
                lines.push(previous..end);
            }
            start = end;
        }
        if start == text.len() {
            return lines;
        }
    }
    logical_lines(text)
}

fn logical_lines(text: &str) -> Vec<Range<usize>> {
    let mut offset = 0;
    text.split_inclusive('\n')
        .map(|line| {
            let start = offset;
            offset += line.len();
            start..offset
        })
        .collect()
}

#[derive(Debug)]
struct Run {
    bytes: Range<usize>,
    character_lengths: Vec<u8>,
    word_starts: Vec<u8>,
    continues: bool,
}

/// AccessKit character lengths and word-start indices are u8. Chunk each
/// visual line without truncating it, retaining same-line links and UTF-8
/// graphemes (a pathological >255-byte grapheme falls back to Unicode scalars).
fn text_runs(text: &str, lines: &[Range<usize>]) -> Vec<Run> {
    let words: Vec<_> = text
        .split_word_bound_indices()
        .filter(|(_, word)| !word.chars().all(char::is_whitespace))
        .map(|(offset, _)| offset)
        .collect();
    let mut runs = Vec::new();
    for line in lines {
        let mut characters = Vec::new();
        for (offset, grapheme) in text[line.clone()].grapheme_indices(true) {
            let start = line.start + offset;
            if u8::try_from(grapheme.len()).is_ok() {
                characters.push((start, grapheme.len()));
            } else {
                characters.extend(
                    grapheme
                        .char_indices()
                        .map(|(i, ch)| (start + i, ch.len_utf8())),
                );
            }
        }
        let count = characters.len().div_ceil(usize::from(u8::MAX));
        for (index, chunk) in characters.chunks(usize::from(u8::MAX)).enumerate() {
            let first = chunk[0].0;
            let (last, last_len) = chunk[chunk.len() - 1];
            runs.push(Run {
                bytes: first..last + last_len,
                character_lengths: chunk
                    .iter()
                    .map(|&(_, len)| u8::try_from(len).expect("bounded character"))
                    .collect(),
                word_starts: chunk
                    .iter()
                    .enumerate()
                    .filter(|&(_, &(offset, _))| words.binary_search(&offset).is_ok())
                    .map(|(index, _)| u8::try_from(index).expect("bounded text run"))
                    .collect(),
                continues: index + 1 < count,
            });
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_text_runs_are_lossless_at_soft_hard_and_chunk_boundaries() {
        let text = format!("甲乙\\r\\n\\n{} e\\u{{301}} 👩‍⚖️ 尾\\n", "合同".repeat(300))
            .replace("\\r", "\r")
            .replace("\\n", "\n")
            .replace("e\\u{301}", "e\u{301}");
        let mut lines = logical_lines(&text);
        let long_line = lines[2].clone();
        let soft_break = long_line.start + "合同".repeat(200).len();
        lines.splice(
            2..3,
            [long_line.start..soft_break, soft_break..long_line.end],
        );
        let runs = text_runs(&text, &lines);
        assert_eq!(
            runs.iter()
                .map(|run| &text[run.bytes.clone()])
                .collect::<String>(),
            text
        );
        assert!(runs.iter().any(|run| run.continues));
        assert!(runs.iter().all(|run| {
            run.character_lengths.len() <= usize::from(u8::MAX)
                && run
                    .character_lengths
                    .iter()
                    .map(|&len| usize::from(len))
                    .sum::<usize>()
                    == run.bytes.len()
                && run
                    .word_starts
                    .iter()
                    .all(|&i| usize::from(i) < run.character_lengths.len())
        }));
        assert_eq!(runs[0].character_lengths, vec![3, 3, 2]); // CRLF is one character.
        assert!(
            !runs
                .iter()
                .find(|run| run.bytes.end == soft_break)
                .unwrap()
                .continues
        );
        assert!(
            runs.windows(2)
                .all(|pair| pair[0].bytes.end == pair[1].bytes.start)
        );
    }
}
