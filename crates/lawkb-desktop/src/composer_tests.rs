//! TestAppContext uses GPUI's test window and in-memory clipboard.
use super::*;
use gpui_kit::{ClipboardItem, EntityInputHandler, TestAppContext};

struct Composer {
    input: Entity<TextareaState>,
    submitted: Vec<String>,
}

impl Composer {
    fn new(window: &mut Window, cx: &mut Context<Composer>) -> Self {
        let input = cx.new(|cx| query_editor(window, cx));
        input.read(cx).focus_handle(cx).focus(window, cx);
        Composer {
            input,
            submitted: vec![],
        }
    }
}

impl Render for Composer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("test-query")
            .capture_key_down(cx.listener(|view, event, window, cx| {
                if query_enter(&view.input, event, window, cx) {
                    view.submitted.push(view.input.read(cx).value().to_string());
                }
            }))
            .child(Textarea::new(&self.input))
    }
}

#[test]
fn marked_text_and_multiline_paste_require_a_separate_submit() {
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    app.write_to_clipboard(ClipboardItem::new_string("甲方\n乙方".to_owned()));
    let (view, cx) = app.add_window_view(Composer::new);
    let input = cx.update(|_, cx| view.read(cx).input.clone());
    cx.update(|window, cx| {
        input.update(cx, |state, cx| {
            state.replace_and_mark_text_in_range(None, "he", Some(2..2), window, cx);
            state.replace_and_mark_text_in_range(None, "", Some(0..0), window, cx);
            assert!(!state.is_composing());
            assert!(state.value().is_empty());
            state.replace_and_mark_text_in_range(None, "hetong", Some(6..6), window, cx);
            assert!(state.is_composing());
        });
    });
    cx.update(|window, cx| {
        assert!(input.read(cx).is_composing());
        assert!(input.read(cx).focus_handle(cx).is_focused(window));
    });
    cx.simulate_keystrokes("enter");
    cx.update(|window, cx| {
        assert!(view.read(cx).submitted.is_empty());
        input.update(cx, |state, cx| {
            state.replace_text_in_range(None, "合同", window, cx);
            assert!(!state.is_composing());
            assert_eq!(state.value().as_ref(), "合同");
        });
    });
    cx.simulate_keystrokes("shift-enter");
    cx.dispatch_action(gpui_kit::component::input::Paste);
    cx.update(|_, cx| {
        assert!(view.read(cx).submitted.is_empty());
        assert_eq!(input.read(cx).value().as_ref(), "合同\n甲方\n乙方");
    });
    let enter = |is_held| KeyDownEvent {
        keystroke: gpui_kit::Keystroke::parse("enter").unwrap(),
        is_held,
        prefer_character_input: false,
    };
    cx.simulate_event(KeyDownEvent {
        prefer_character_input: true,
        ..enter(false)
    });
    cx.simulate_event(enter(true));
    cx.update(|_, cx| assert!(view.read(cx).submitted.is_empty()));
    // A raw key event has no simulated text insertion after propagation.
    cx.simulate_event(enter(false));
    cx.simulate_event(enter(true));
    cx.update(|_, cx| assert_eq!(view.read(cx).submitted, ["合同\n甲方\n乙方"]));
}

#[test]
fn quick_note_navigation_guard_leaves_marked_ime_text_to_the_editor() {
    let mut app = TestAppContext::single();
    app.update(gpui_kit::init);
    let (view, cx) = app.add_window_view(Composer::new);
    let input = cx.update(|_, cx| view.read(cx).input.clone());
    cx.update(|window, cx| {
        assert!(quick_note_editor_can_navigate(input.read(cx), window, cx));
        input.update(cx, |state, cx| {
            state.replace_and_mark_text_in_range(None, "hetong", Some(6..6), window, cx);
        });
        assert!(input.read(cx).is_composing());
        assert!(!quick_note_editor_can_navigate(input.read(cx), window, cx));
        input.update(cx, |state, cx| {
            state.replace_text_in_range(None, "合同", window, cx);
        });
        assert_eq!(input.read(cx).value().as_ref(), "合同");
        assert!(quick_note_editor_can_navigate(input.read(cx), window, cx));
    });
}

#[test]
fn multiline_clipboard_edits_preserve_long_drafts_without_submit() {
    // Test platform clipboard only. Timing is for the simulated GPUI action,
    // not an OS clipboard, keyboard-to-photon latency, or a frame budget.
    for n in [30, 600, 2100] {
        let payload: String = "\u{5408}\u{540c}\u{1f4dd}\n"
            .chars()
            .cycle()
            .take(n)
            .collect();
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        app.write_to_clipboard(ClipboardItem::new_string(payload.clone()));
        let (view, cx) = app.add_window_view(Composer::new);
        let input = cx.update(|_, cx| view.read(cx).input.clone());
        let mut samples = Vec::new();
        for sample in 0..16 {
            cx.update(|window, cx| {
                input.update(cx, |state, cx| state.set_value("", window, cx));
            });
            let start = std::time::Instant::now();
            cx.dispatch_action(gpui_kit::component::input::Paste);
            let elapsed = start.elapsed().as_micros();
            cx.update(|_, cx| {
                assert_eq!(input.read(cx).value().as_ref(), payload.as_str());
                assert!(view.read(cx).submitted.is_empty());
            });
            if sample > 0 {
                samples.push(elapsed);
            }
        }
        samples.sort_unstable();
        println!(
            "synthetic_paste: chars={n} samples={} median_us={} max_us={}",
            samples.len(),
            samples[samples.len() / 2],
            samples.last().unwrap()
        );
    }
}
