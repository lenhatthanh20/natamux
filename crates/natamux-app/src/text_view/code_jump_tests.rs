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
        prop: None,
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
    assert_eq!(own, None);
    // The caret is inside the name of the definition: it is not a hit, and the answer says so.
    let (hits, own) = local_hits(defs, &lookup("load", Want::Callable), (2, 5));
    assert!(hits.is_empty());
    assert_eq!(own, Some(def("load", Kind::Function, 2, 3)));
}

#[test]
fn a_property_or_a_file_wants_its_own_kind() {
    assert!(fits(Want::Property, Kind::Property));
    assert!(!fits(Want::Property, Kind::Method));
    assert!(fits(Want::File, Kind::File));
    assert!(!fits(Want::File, Kind::Class));
}

#[test]
fn the_anchor_is_the_name_start_at_the_top_and_the_bottom_of_its_line() {
    let rect = Bounds::new(point(px(30.), px(40.)), gpui::size(px(50.), px(20.)));
    let anchor = anchor_at(point(px(100.), px(10.)), rect);
    assert_eq!(anchor.above, point(px(130.), px(50.)));
    assert_eq!(anchor.below, point(px(130.), px(70.)));
}

fn place(start: usize, end: usize) -> VarPlace {
    VarPlace {
        start,
        end,
        write: false,
    }
}

// Row 0 "<?php", row 1 "function f($a) {", row 2 "    $b = $a;", row 3 "    return $b;".
const SOURCE: &str = "<?php\nfunction f($a) {\n    $b = $a;\n    return $b;\n";

fn at_of(needle: &str, nth: usize) -> usize {
    SOURCE
        .match_indices(needle)
        .nth(nth)
        .map(|(at, _)| at)
        .unwrap()
}

fn answer(name: &str, is_param: bool, declaration: usize, others: &[usize]) -> VarAnswer {
    let place_of = |at| place(at, at + name.len());
    let mut occurrences = vec![place_of(declaration)];
    occurrences.extend(others.iter().map(|at| place_of(*at)));
    VarAnswer {
        name: name.into(),
        is_param,
        declaration: Some(place_of(declaration)),
        occurrences,
        type_name: None,
    }
}

#[test]
fn a_variable_row_has_its_line_without_indent_and_the_name_in_it() {
    let at = at_of("$b", 0);
    let row = var_row(SOURCE, &place(at, at + 2), at);
    assert_eq!(
        row,
        VarRow {
            row: 2,
            column: 4,
            line_text: "$b = $a;".into(),
            range: (0, 2),
            current: true,
        }
    );
    let later = at_of("$b", 1);
    let row = var_row(SOURCE, &place(later, later + 2), at);
    assert_eq!((row.row, row.column, row.range), (3, 11, (7, 9)));
    assert!(!row.current);
}

#[test]
fn an_assignment_is_a_row_and_a_parameter_declaration_is_not() {
    let b = at_of("$b", 0);
    let local = var_jump(&answer("$b", false, b, &[at_of("$b", 1)]), SOURCE, b);
    assert_eq!(local.rows.len(), 2);
    assert!(local.rows[0].current);
    assert!(local.on_declaration);
    assert_eq!(local.declaration, Some((2, 4)));

    let a = at_of("$a", 0);
    let param = var_jump(&answer("$a", true, a, &[at_of("$a", 1)]), SOURCE, a);
    assert_eq!(param.rows.len(), 1);
    assert_eq!(param.rows[0].row, 2);
    assert!(param.on_declaration);
    assert!(param.is_param);
}

#[test]
fn a_usage_is_not_on_the_declaration() {
    let b = at_of("$b", 0);
    let later = at_of("$b", 1);
    let jump = var_jump(&answer("$b", false, b, &[later]), SOURCE, later);
    assert!(!jump.on_declaration);
    assert_eq!(jump.rows.iter().filter(|row| row.current).count(), 1);
    assert!(jump.rows[1].current);
}

#[test]
fn a_stale_tree_place_gives_a_row_and_no_panic() {
    let past_end = var_row(SOURCE, &place(SOURCE.len() + 5, SOURCE.len() + 8), 0);
    assert_eq!(past_end.range.0, past_end.range.1);
    // Inside the two-byte "é": not a char boundary.
    let text = "$é = 1;\n";
    let inside = var_row(text, &place(2, 4), 0);
    assert_eq!(inside.row, 0);
}
