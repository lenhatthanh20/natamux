//! The first parse of a big text in the code view: a caret move while it runs in the background
//! lets it finish, it does not start it again (B-10). The tree follows typed keys.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

use super::code_view::CodeView;
use super::text_input::TextInput;
use crate::app::test_views::{self, Opener};
use crate::files::file_types;
use crate::git::languages::LANGS;

/// The colour count of the code view and whether it has a tree.
fn parse_state(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> (u64, bool) {
    input.read_with(cx, |input, _| {
        let code = input.code.as_ref().unwrap();
        (code.colors, code.tree().is_some())
    })
}

#[gpui::test]
fn a_caret_move_does_not_restart_a_parse_in_flight(cx: &mut TestAppContext) {
    let (_, _, cx) = test_views::init_app(cx, |_, _, cx| cx.new(Opener::new));
    // Far too big for PARSE_BUDGET on any machine (as in highlight_tests.rs).
    let text = format!("[{}0]", "1, ".repeat(400_000));
    let view = cx.update(|window, cx| CodeView::new("big.json", &text, false, window, cx));
    let input = view.input().clone();
    // The background parse runs only once the test parks, so nothing has landed yet.
    assert_eq!(parse_state(&input, cx), (1, false));
    for at in [1, 4, 7] {
        input.update(cx, |input, cx| {
            input.model.move_to(at);
            input.changed(false, cx);
        });
    }
    assert_eq!(
        parse_state(&input, cx),
        (1, false),
        "a caret move restarted the parse"
    );
    cx.run_until_parked();
    assert_eq!(parse_state(&input, cx), (2, true));
}

/// A `.phpx` file opened before its extension was given to PHP stayed plain text with no tree,
/// so it had no colours and no Go to Definition until the app started again.
#[gpui::test]
fn an_open_file_takes_the_language_its_extension_is_given_later(cx: &mut TestAppContext) {
    let (_, _, cx) = test_views::init_app(cx, |_, _, cx| cx.new(Opener::new));
    let text = "<?php\nclass Foo {}\n";
    let view = cx.update(|window, cx| CodeView::new("a.phpx", text, false, window, cx));
    let input = view.input().clone();
    assert_eq!(cx.update(|_, cx| view.language_name(cx)), None);
    assert!(!parse_state(&input, cx).1);

    cx.update(|_, cx| file_types::set(&[("phpx".to_owned(), "PHP".to_owned())], cx));
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| view.language_name(cx)), Some("PHP"));
    assert!(parse_state(&input, cx).1, "no tree after the type was set");

    // The extension is taken away again: the open file is plain text again.
    cx.update(|_, cx| file_types::set(&[], cx));
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| view.language_name(cx)), None);
    assert!(!parse_state(&input, cx).1);
}

/// The tree of a fresh parse of `text`, as an s-expression.
fn fresh_tree(text: &str) -> String {
    let lang = LANGS.iter().find(|lang| lang.name == "JSON").unwrap();
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&(lang.grammar)()).unwrap();
    parser.parse(text, None).unwrap().root_node().to_sexp()
}

#[gpui::test]
fn the_tree_after_typed_keys_is_the_tree_of_a_fresh_parse(cx: &mut TestAppContext) {
    let (_, _, cx) = test_views::init_app(cx, |_, _, cx| cx.new(Opener::new));
    let text = "{\n  \"a\": [1, 2],\n  \"b\": \"x\"\n}\n";
    let view = cx.update(|window, cx| CodeView::new("t.json", text, false, window, cx));
    let input = view.input().clone();
    // One replace per key: the model's edit moves the tree, with no byte diff of the texts.
    for (at, put) in [(0, " "), (3, "\n"), (4, " ")] {
        input.update(cx, |input, cx| {
            input.model.move_to(at);
            input.insert_at_caret(put, cx);
        });
    }
    let at = input.read_with(cx, |input, _| input.model.text().find("[1").unwrap() + 1);
    input.update(cx, |input, cx| {
        input.model.select(at, at + 1);
        input.insert_at_caret("30", cx);
    });
    let (tree, text) = input.read_with(cx, |input, _| {
        let code = input.code.as_ref().unwrap();
        let tree = code.tree().map(|tree| tree.root_node().to_sexp());
        (tree, input.model.text().to_owned())
    });
    assert_eq!(tree, Some(fresh_tree(&text)));
}
