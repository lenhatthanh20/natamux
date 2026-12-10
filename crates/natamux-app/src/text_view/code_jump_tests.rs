#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;

fn def(name: &str, kind: Kind, row: u32, column: u32) -> Definition {
    Definition {
        name: name.into(),
        kind,
        container: None,
        text: format!("fn {name}"),
        row,
        column,
    }
}

fn lookup(name: &str, want: Want) -> Lookup {
    Lookup {
        name: name.into(),
        want,
        class: None,
        self_class: None,
        call: None,
    }
}

#[test]
fn the_word_is_around_the_caret_or_ends_at_it() {
    let text = "let load = 1;";
    assert_eq!(word_at(text, 5, ""), Some(4..8));
    assert_eq!(word_at(text, 4, ""), Some(4..8));
    assert_eq!(word_at(text, 8, ""), Some(4..8));
    assert_eq!(word_at(text, 3, ""), Some(0..3));
    assert_eq!(word_at(" = ", 1, ""), None);
    assert_eq!(word_at("", 0, ""), None);
}

#[test]
fn the_language_adds_word_chars() {
    assert_eq!(word_at("$this->save()", 2, "$"), Some(0..5));
    assert_eq!(word_at("$this->save()", 2, ""), Some(1..5));
    assert_eq!(word_at("héllo wörld", 3, ""), Some(0..6));
}

#[test]
fn counts_the_row_and_the_column_in_chars() {
    assert_eq!(row_column("ab\ncé d", 0), (0, 0));
    assert_eq!(row_column("ab\ncé d", 7), (1, 3));
    assert_eq!(row_column("ab\n", 3), (1, 0));
}

#[test]
fn a_call_wants_functions_and_methods_not_classes() {
    assert!(fits(Want::Callable, Kind::Method));
    assert!(fits(Want::Callable, Kind::Function));
    assert!(!fits(Want::Callable, Kind::Class));
    assert!(fits(Want::Function, Kind::Function));
    assert!(!fits(Want::Function, Kind::Method));
    assert!(fits(Want::Any, Kind::Other));
}

#[test]
fn local_hits_keep_the_name_and_kind_and_drop_the_definition_under_the_caret() {
    let defs = vec![
        def("load", Kind::Function, 2, 3),
        def("load", Kind::Class, 9, 6),
        def("save", Kind::Function, 4, 3),
    ];
    let (hits, own) = local_hits(defs.clone(), &lookup("load", Want::Callable), (7, 1));
    assert_eq!(hits, [def("load", Kind::Function, 2, 3)]);
    assert!(!own);
    // The caret is inside the name of the definition: it is not a hit, and the answer says so.
    let (hits, own) = local_hits(defs, &lookup("load", Want::Callable), (2, 5));
    assert!(hits.is_empty());
    assert!(own);
}
