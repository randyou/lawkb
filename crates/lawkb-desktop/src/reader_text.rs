//! Static authoritative text must expose the platform's read-only text ranges,
//! without changing its appearance or participating in Tab navigation.
use std::{cell::Cell, ops::Range, rc::Rc};

use gpui_kit::base::{
    TestSupportExt as _, TestTextExt as _, TextSelection, TextSelectionHandle,
    TextSelectionRegistration, TextSelectionRun,
};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::{
    App, BorderStyle, Bounds, ClipboardItem, Corners, Div, Edges, Element, ElementId, FocusHandle,
    GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, InteractiveElement as _,
    IntoElement, LayoutId, PaintQuad, ParentElement as _, Pixels, Role, Stateful,
    StatefulInteractiveElement as _, Styled as _, StyledText, Subscription, TextLayout, Window,
    accesskit, div, point, rems, transparent_black,
};
use unicode_segmentation::UnicodeSegmentation as _;

/// Use GPUI's window-wide selection engine; its Root copy action trims text,
/// so these static text surfaces copy exactly what the user selected.
pub(crate) fn copy_selection(window: &mut Window, cx: &mut App) -> bool {
    let text = TextSelection::selected_text(window, cx);
    if text.is_empty() {
        return false;
    }
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    true
}

fn text_menu(
    surface: Stateful<Div>,
    text: String,
    selected_here: Rc<Cell<bool>>,
) -> impl IntoElement + gpui_kit::Styled {
    surface
        .test_support()
        .test_text(text)
        .context_menu(move |menu, window, cx| {
            let text = if selected_here.get() {
                TextSelection::selected_text(window, cx)
            } else {
                String::new()
            };
            #[cfg(feature = "driver")]
            crate::startup_log(format!("plain text selection bytes {}", text.len()));
            menu.item(
                PopupMenuItem::new("复制")
                    .disabled(text.is_empty())
                    // Opening the menu may move focus. Retain the exact selection
                    // that this menu represents rather than consulting a later one.
                    .on_click(move |_, _, cx| {
                        if !text.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                        }
                    }),
            )
        })
}

fn surface(
    id: impl Into<ElementId>,
    text: String,
    focus: &FocusHandle,
    order: u64,
) -> (Stateful<Div>, TextLayout, Rc<Cell<bool>>) {
    let paint = PlainRun::new(text.clone(), focus.clone(), order);
    let selected_here = paint.selected.clone();
    let layout = paint.text.layout().clone();
    (
        div()
            .id(id)
            .role(Role::Label)
            .aria_value(text)
            .whitespace_normal()
            .child(paint),
        layout,
        selected_here,
    )
}

pub(crate) fn label(
    id: impl Into<ElementId>,
    text: impl Into<String>,
    focus: &FocusHandle,
    order: u64,
) -> impl IntoElement + gpui_kit::Styled {
    let text = text.into();
    let (surface, _, selected_here) = surface(id, text.clone(), focus, order);
    text_menu(surface.line_height(rems(1.25)), text, selected_here)
}

pub(crate) fn body(
    id: String,
    text: String,
    line_height: Pixels,
    focus: &FocusHandle,
) -> impl IntoElement {
    // The selectable run exposes precisely the same StyledText layout to
    // AccessKit, preserving the native reader's soft-wrap text ranges.
    let (surface, layout, selected_here) = surface(id, text.clone(), focus, 1_000_000);
    let copied_text = text.clone();
    text_menu(
        surface
            .line_height(line_height)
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
            }),
        copied_text,
        selected_here,
    )
}

/// Thin plain-text adapter, using the same native selection runs as
/// `gpui-base::SelectableText` while retaining its real layout for UIA.
struct PlainRun {
    text: StyledText,
    source: String,
    focus: FocusHandle,
    order: u64,
    selected: Rc<Cell<bool>>,
}
struct RetainedSelection {
    handle: TextSelectionHandle,
    _refresh: Subscription,
}
impl PlainRun {
    fn new(source: String, focus: FocusHandle, order: u64) -> Self {
        Self {
            text: StyledText::new(source.clone()),
            source,
            focus,
            order,
            selected: Rc::new(Cell::new(false)),
        }
    }
}

impl Element for PlainRun {
    type RequestLayoutState = TextSelectionHandle;
    type PrepaintState = Hitbox;
    fn id(&self) -> Option<ElementId> {
        Some("lawkb-plain-text".into())
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, TextSelectionHandle) {
        let handle = window.with_element_state(
            id.expect("stable text id"),
            |retained: Option<RetainedSelection>, window| {
                let retained = retained.unwrap_or_else(|| {
                    let handle = TextSelectionHandle::new(self.source.clone(), cx);
                    let refresh = handle.refresh_window_on_change(window, cx);
                    let focus = self.focus.clone();
                    handle.focus_with(move |window, cx| focus.focus(window, cx), cx);
                    RetainedSelection {
                        handle,
                        _refresh: refresh,
                    }
                });
                (retained.handle.clone(), retained)
            },
        );
        let (layout, ()) = self.text.request_layout(id, inspector, window, cx);
        (layout, handle)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        handle: &mut TextSelectionHandle,
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.text
            .prepaint(id, inspector, bounds, &mut (), window, cx);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        handle.register(
            TextSelectionRegistration::new(hitbox.clone(), bounds)
                .with_document_order(self.order)
                .with_text_bounds(vec![bounds])
                .with_rendered_element(handle, window, cx),
            window,
            cx,
        );
        hitbox
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        handle: &mut TextSelectionHandle,
        _: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.text.layout();
        let projection = handle.update_runs(
            &[
                TextSelectionRun::new(self.source.clone(), layout.clone(), bounds)
                    .with_document_order(self.order),
            ],
            cx,
        );
        self.selected.set(
            projection
                .ranges()
                .iter()
                .flatten()
                .any(|range| !range.is_empty()),
        );
        let color = gpui_kit::base::Theme::global(cx).tokens.colors.selection;
        for range in projection.ranges().iter().flatten() {
            let (Some(start), Some(end)) = (
                layout.position_for_index(range.start),
                layout.position_for_index(range.end),
            ) else {
                continue;
            };
            let h = layout.line_height();
            let mut paint = |bounds: Bounds<Pixels>| {
                window.paint_quad(PaintQuad {
                    bounds,
                    background: color.into(),
                    corner_radii: Corners::default(),
                    border_widths: Edges::default(),
                    border_color: transparent_black(),
                    border_style: BorderStyle::default(),
                });
            };
            if start.y == end.y {
                paint(Bounds::from_corners(start, point(end.x, end.y + h)));
            } else {
                let b = layout.bounds();
                paint(Bounds::from_corners(start, point(b.right(), start.y + h)));
                if end.y > start.y + h {
                    paint(Bounds::from_corners(
                        point(b.left(), start.y + h),
                        point(b.right(), end.y),
                    ));
                }
                paint(Bounds::from_corners(
                    point(b.left(), end.y),
                    point(end.x, end.y + h),
                ));
            }
        }
        self.text
            .paint(id, inspector, bounds, &mut (), &mut (), window, cx);
    }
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
    fn native_plain_selection_copies_original_utf8_to_the_test_clipboard_only() {
        use gpui_kit::base::TextSelectionLayer;
        use gpui_kit::{Context, Modifiers, MouseButton, Render, TestAppContext, px};
        const SAMPLE: &str = "  甲乙  空格
第二行。  ";
        struct Fixture {
            focus: FocusHandle,
        }
        impl Render for Fixture {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().size_full().child(TextSelectionLayer).child(
                    div()
                        .id("fixture")
                        .track_focus(&self.focus)
                        .on_action(|_: &gpui_kit::component::input::Copy, window, cx| {
                            if !copy_selection(window, cx) {
                                cx.propagate();
                            }
                        })
                        .child(
                            surface("selectable-sample", SAMPLE.to_owned(), &self.focus, 0)
                                .0
                                .text_size(px(16.))
                                .line_height(px(24.)),
                        ),
                )
            }
        }
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        app.write_to_clipboard(ClipboardItem::new_string("sentinel".to_owned()));
        let (fixture, vcx) = app.add_window_view(|_, cx| Fixture {
            focus: cx.focus_handle(),
        });
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
            assert!(!copy_selection(window, cx));
        });
        assert_eq!(
            vcx.read_from_clipboard().unwrap().text().as_deref(),
            Some("sentinel")
        );
        vcx.simulate_mouse_down(
            point(px(1.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        vcx.simulate_mouse_move(
            point(px(260.), px(35.)),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        vcx.simulate_mouse_up(
            point(px(260.), px(35.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
            assert!(!TextSelection::selected_text(window, cx).is_empty());
            TextSelection::select_all(window, cx);
            let _ = window.draw(cx);
            assert_eq!(TextSelection::selected_text(window, cx), SAMPLE);
            assert!(fixture.read(cx).focus.is_focused(window));
        });
        vcx.dispatch_action(gpui_kit::component::input::Copy);
        assert_eq!(
            vcx.read_from_clipboard().unwrap().text().as_deref(),
            Some(SAMPLE)
        );
    }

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
