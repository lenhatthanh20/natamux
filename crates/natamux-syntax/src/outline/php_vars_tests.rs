#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::languages::lang_for;

/// The answer for the variable at the `§` mark (put it after the `$`).
fn answer(marked: &str) -> Option<(VarAnswer, String)> {
    let at = marked.find('§').unwrap();
    let text = marked.replacen('§', "", 1);
    let lang = lang_for("a.php").unwrap();
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&(lang.grammar)()).unwrap();
    let tree = parser.parse(&text, None).unwrap();
    variable_at(&tree, &text, at).map(|found| (found, text))
}

fn row(text: &str, place: &VarPlace) -> usize {
    text[..place.start].matches('\n').count()
}

fn rows(text: &str, places: &[VarPlace]) -> Vec<usize> {
    places.iter().map(|place| row(text, place)).collect()
}

fn writes(places: &[VarPlace]) -> Vec<bool> {
    places.iter().map(|place| place.write).collect()
}

#[test]
fn first_write_is_the_declaration() {
    let (found, text) =
        answer("<?php\nfunction f($a) {\n  $total = 1;\n  $total += $a;\n  return $§total;\n}\n")
            .unwrap();
    assert_eq!(found.name, "$total");
    assert!(!found.is_param);
    assert_eq!(rows(&text, &found.occurrences), [2, 3, 4]);
    assert_eq!(writes(&found.occurrences), [true, true, false]);
    assert_eq!(row(&text, found.declaration.as_ref().unwrap()), 2);
}

#[test]
fn a_parameter_is_the_declaration() {
    let (found, text) = answer("<?php\nfunction f($a) {\n  $x = $§a;\n}\n").unwrap();
    assert!(found.is_param);
    let declaration = found.declaration.unwrap();
    assert_eq!(row(&text, &declaration), 1);
    assert_eq!(&text[declaration.start..declaration.end], "$a");
    assert_eq!(found.occurrences.len(), 2);
}

#[test]
fn another_method_is_another_scope() {
    let (found, text) = answer(
        "<?php\nclass A {\n  function one() {\n    $total = 1;\n  }\n  function two() {\n    $§total = 2;\n  }\n}\n",
    )
    .unwrap();
    assert_eq!(rows(&text, &found.occurrences), [6]);
}

#[test]
fn closure_use_is_the_declaration_inside() {
    let code = "<?php\n$x = 1;\n$f = function () use ($x) {\n    return $§x;\n};\n";
    let (found, text) = answer(code).unwrap();
    assert_eq!(rows(&text, &found.occurrences), [2, 3]);
    assert_eq!(row(&text, found.declaration.as_ref().unwrap()), 2);
}

#[test]
fn closure_use_leads_to_the_outer_declaration() {
    let code = "<?php\n$x = 1;\n$f = function () use ($§x) {\n    return $x;\n};\n";
    let (found, text) = answer(code).unwrap();
    assert_eq!(rows(&text, &found.occurrences), [1, 2]);
    assert_eq!(writes(&found.occurrences), [true, false]);
    assert_eq!(row(&text, found.declaration.as_ref().unwrap()), 1);
}

#[test]
fn arrow_function_has_no_scope_of_its_own() {
    let (found, text) = answer("<?php\n$x = 1;\n$g = fn () => $§x;\n").unwrap();
    assert_eq!(rows(&text, &found.occurrences), [1, 2]);
    assert_eq!(row(&text, found.declaration.as_ref().unwrap()), 1);
    let (own, _) = answer("<?php\n$x = 1;\n$g = fn ($x) => $§x;\n").unwrap();
    assert!(own.is_param);
    assert_eq!(own.occurrences.len(), 2);
}

#[test]
fn foreach_catch_global_static_and_list_declare() {
    let (each, text) =
        answer("<?php\nfunction f($items) {\n  foreach ($items as $k => $v) { echo $§v; }\n}\n")
            .unwrap();
    assert_eq!(writes(&each.occurrences), [true, false]);
    assert_eq!(row(&text, each.declaration.as_ref().unwrap()), 2);
    let (subject, _) =
        answer("<?php\nfunction f($items) {\n  foreach ($§items as $v) {}\n}\n").unwrap();
    assert!(subject.is_param);
    let (caught, _) = answer("<?php\ntry {} catch (E $e) { $§e; }\n").unwrap();
    assert_eq!(writes(&caught.occurrences), [true, false]);
    let (global, _) = answer("<?php\nfunction f() { global $g; return $§g; }\n").unwrap();
    assert_eq!(writes(&global.occurrences), [true, false]);
    let (fixed, _) = answer("<?php\nfunction f() { static $n = 0; return $§n; }\n").unwrap();
    assert_eq!(writes(&fixed.occurrences), [true, false]);
    let (listed, _) = answer("<?php\n[$a, $b] = f();\necho $§b;\n").unwrap();
    assert_eq!(writes(&listed.occurrences), [true, false]);
}

#[test]
fn array_index_is_a_read_and_the_array_a_write() {
    let (found, _) = answer("<?php\n$i = 0;\n$a[$i] = 1;\necho $§i;\n").unwrap();
    assert_eq!(writes(&found.occurrences), [true, false, false]);
    let (array, _) = answer("<?php\n$arr[] = 1;\necho $§arr;\n").unwrap();
    assert_eq!(writes(&array.occurrences), [true, false]);
}

#[test]
fn a_variable_that_is_only_read_has_no_declaration() {
    let (found, _) = answer("<?php\nfunction f() { return $§z; }\n").unwrap();
    assert_eq!((found.declaration, found.occurrences.len()), (None, 1));
}

#[test]
fn not_variables() {
    assert!(answer("<?php\nclass A { function f() { return $§this; } }\n").is_none());
    assert!(answer("<?php\nclass A { function f() { return $this->§x; } }\n").is_none());
    assert!(answer("<?php\nFoo::$§x;\n").is_none());
    assert!(answer("<?php\nclass A { private $§p; }\n").is_none());
}

#[test]
fn type_name_from_parameter_and_new() {
    let (typed, _) = answer("<?php\nfunction f(Foo $§x) {}\n").unwrap();
    assert_eq!(typed.type_name.as_deref(), Some("Foo"));
    let (made, _) = answer("<?php\nfunction f() {\n  $a = new Bar();\n  echo $§a;\n}\n").unwrap();
    assert_eq!(made.type_name.as_deref(), Some("Bar"));
    let (unknown, _) = answer("<?php\nfunction f($§x) {}\n").unwrap();
    assert_eq!(unknown.type_name, None);
}
