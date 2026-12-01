//! The tree edit of one key comes from the model's replace and equals the byte-diff edit.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::ops::Range;
use std::time::Instant;

use super::*;
use crate::git::languages::LANGS;
use crate::text::model::{EditKind, TextModel};

fn parser() -> tree_sitter::Parser {
    let lang = LANGS.iter().find(|lang| lang.name == "JSON").unwrap();
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&(lang.grammar)()).unwrap();
    parser
}

/// The tree of `new` after `edit` moved the tree of `old`, as an s-expression.
fn moved_tree(old: &str, new: &str, edit: &InputEdit) -> String {
    let mut parser = parser();
    let mut tree = parser.parse(old, None).unwrap();
    tree.edit(edit);
    parser
        .parse(new, Some(&tree))
        .unwrap()
        .root_node()
        .to_sexp()
}

fn fresh_tree(text: &str) -> String {
    parser().parse(text, None).unwrap().root_node().to_sexp()
}

#[test]
fn a_splice_edit_gives_the_tree_of_the_byte_diff_edit() {
    let old = "{\n  \"a\": [1, 2],\n  \"b\": \"vi\u{1ec7}t\"\n}\n";
    let end = old.len();
    let multi = old.find('\u{1ec7}').unwrap();
    let shapes: [(Range<usize>, &str); 8] = [
        (3..3, "\n"),
        (10..13, ""),
        (4..7, "\"cc\""),
        (13..14, "30"),
        (0..0, " "),
        (end..end, "\n"),
        (multi..multi + 3, "e"),
        (16..17, " "),
    ];
    for (range, text) in shapes {
        let mut model = TextModel::with_text(old);
        model.track_edits();
        model.edit(range.clone(), text, EditKind::Other, Instant::now());
        let log = model.take_logged().unwrap();
        let new = model.text().to_owned();
        let mut lines = LineIndex::new(old, 0);
        let Moved::Edit(edit) = one_edit(&log, &mut lines, &new, model.version(), old.len()) else {
            panic!("one replace is known: {range:?}");
        };
        let diff = input_edit(old, &new);
        assert_eq!(moved_tree(old, &new, &edit), fresh_tree(&new), "{range:?}");
        assert_eq!(moved_tree(old, &new, &diff), fresh_tree(&new), "{range:?}");
        // The index moved along is the index of the new text.
        assert_eq!(lines, LineIndex::new(&new, model.version()), "{range:?}");
    }
}

#[test]
fn several_replaces_and_undo_fall_back_to_the_reconstructed_text() {
    let old = "{\n  \"a\": 1\n}\n";
    let mut model = TextModel::with_text(old);
    model.track_edits();
    model.edit(4..4, "x", EditKind::Other, Instant::now());
    model.edit(0..0, " ", EditKind::Other, Instant::now());
    let log = model.take_logged().unwrap();
    assert!(matches!(
        one_edit(&log, &mut LineIndex::default(), model.text(), 3, old.len()),
        Moved::Unknown
    ));
    assert_eq!(
        text_before(&log, model.text(), old.len()).as_deref(),
        Some(old)
    );
    // A length that does not fit is not trusted.
    assert!(text_before(&log, model.text(), old.len() + 1).is_none());
    model.track_edits();
    model.undo();
    let log = model.take_logged().unwrap();
    assert_eq!(
        text_before(&log, model.text(), old.len() + 2).as_deref(),
        Some(" {\n  x\"a\": 1\n}\n")
    );
}
