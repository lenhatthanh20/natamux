//! The input driver of the flow tests: it acts only through keystrokes and `simulate_input`, as a
//! person at the keyboard does, so a test runs the same on any text box behind it.

#![allow(clippy::expect_used, clippy::panic)]

use std::ops::Range;

use gpui::{
    ClipboardItem, Focusable, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseUpEvent, VisualTestContext,
};

use crate::text_view::text_box::TextBox;

/// Types `text` into the focused view, as an input method commits it.
pub fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
}

/// Presses keys in gpui's form, `"left shift-right"`. `mod` is Cmd on macOS and Ctrl elsewhere,
/// and `word` is Alt on macOS and Ctrl elsewhere, as the app binds them.
pub fn press(cx: &mut VisualTestContext, keys: &str) {
    let (held, word) = if cfg!(target_os = "macos") {
        ("cmd-", "alt-")
    } else {
        ("ctrl-", "ctrl-")
    };
    cx.simulate_keystrokes(&keys.replace("mod-", held).replace("word-", word));
}

/// Puts `text` on the clipboard and presses the paste key.
pub fn paste(cx: &mut VisualTestContext, text: &str) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
    press(cx, "mod-v");
}

/// Presses keys as `press` does, but leaves the tasks they start waiting, as a person who types
/// faster than the daemon answers.
pub fn press_now(cx: &mut VisualTestContext, keys: &str) {
    let (held, word) = if cfg!(target_os = "macos") {
        ("cmd-", "alt-")
    } else {
        ("ctrl-", "ctrl-")
    };
    let keys = keys.replace("mod-", held).replace("word-", word);
    for stroke in keys.split(' ') {
        let stroke = Keystroke::parse(stroke).expect("a key gpui reads");
        cx.update(|window, cx| window.dispatch_keystroke(stroke, cx));
    }
}

/// Presses and lets go of Space, which clicks the focused button.
pub fn activate(cx: &mut VisualTestContext) {
    let space = Keystroke::parse("space").expect("a key gpui reads");
    cx.simulate_event(KeyDownEvent {
        keystroke: space,
        is_held: false,
        prefer_character_input: false,
    });
    release(cx, "space");
}

/// Lets go of a key: `press` sends only the way down.
pub fn release(cx: &mut VisualTestContext, key: &str) {
    let keystroke = Keystroke::parse(key).expect("a key gpui reads");
    cx.simulate_event(KeyUpEvent { keystroke });
}

/// Clicks the middle of the element drawn with this debug selector, such as `MENU_ITEM-<label>`
/// of a menu entry.
pub fn click_on(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not drawn"));
    cx.simulate_click(bounds.center(), Modifiers::none());
}

/// The second press and release of a double click, in the middle of that element.
pub fn click_again_on(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not drawn"));
    let (position, modifiers) = (bounds.center(), Modifiers::none());
    cx.simulate_event(MouseDownEvent {
        position,
        modifiers,
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        position,
        modifiers,
        button: MouseButton::Left,
        click_count: 2,
    });
}

pub fn text_of(text_box: &TextBox, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| text_box.text(cx))
}

/// The selection of the box in UTF-16 units, as the platform's input method reads it.
pub fn selection_of(text_box: &TextBox, cx: &mut VisualTestContext) -> Range<usize> {
    cx.update(|window, cx| text_box.selected_range(window, cx))
}

pub fn is_focused(view: &impl Focusable, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| view.focus_handle(cx).is_focused(window))
}

#[cfg(test)]
mod tests {
    use gpui::{
        AppContext as _, Context, FocusHandle, IntoElement, ParentElement as _, Render,
        TestAppContext, Window, div,
    };
    use theme::ActiveTheme;

    use super::*;
    use crate::app::test_views;
    use crate::components::dialog::DialogLayer;

    /// A window with one one-line box.
    struct OneBox(TextBox);

    impl Render for OneBox {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().child(self.0.clone())
        }
    }

    impl Focusable for OneBox {
        fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
            self.0.focus_handle(cx)
        }
    }

    #[gpui::test]
    fn types_presses_and_pastes_in_a_focused_box(cx: &mut TestAppContext) {
        let (text_box, _, cx) = test_views::init_app(cx, |_, window, cx| {
            cx.new(|cx| OneBox(TextBox::one_line("", window, cx)))
        });
        assert!(!is_focused(&text_box, cx));
        cx.update(|window, cx| window.focus(&text_box.focus_handle(cx), cx));
        assert!(is_focused(&text_box, cx));

        type_text(cx, "ac");
        press(cx, "left");
        type_text(cx, "b");
        press(cx, "end");
        paste(cx, "d");
        assert_eq!(
            text_of(&text_box.read_with(cx, |view, _| view.0.clone()), cx),
            "abcd"
        );
        press(cx, "mod-a backspace");
        assert_eq!(
            text_of(&text_box.read_with(cx, |view, _| view.0.clone()), cx),
            ""
        );
    }

    #[gpui::test]
    fn the_app_window_has_natamux_dark_and_the_layers(cx: &mut TestAppContext) {
        let (_, _, cx) = test_views::init_app(cx, |_, window, cx| {
            cx.new(|cx| OneBox(TextBox::one_line("", window, cx)))
        });
        cx.update(|_, cx| {
            assert_eq!(cx.theme().name.as_ref(), "Natamux Dark");
            assert!(!DialogLayer::is_open(cx));
        });
    }
}
