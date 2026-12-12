#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;

fn hit(path: &str, row: u32, line: Option<&str>, exact: bool) -> SymbolHit {
    SymbolHit {
        path: path.into(),
        row,
        column: 0,
        text: "save".into(),
        kind: "method".into(),
        container: None,
        exact,
        line: line.map(str::to_owned),
    }
}

fn var(type_name: Option<&str>) -> VarJump {
    VarJump {
        name: "$order".into(),
        is_param: false,
        type_name: type_name.map(str::to_owned),
        declaration: None,
        on_declaration: false,
        rows: Vec::new(),
    }
}

#[test]
fn a_variable_shows_its_type_when_it_is_known() {
    assert_eq!(var_hint(&var(Some("Order"))), "$order : Order");
    assert_eq!(var_hint(&var(None)), "$order");
}

#[test]
fn a_target_in_this_file_shows_its_line_from_the_buffer() {
    let text = "class A {\n    public function save(int $a): void {\n    }\n}\n";
    let hits = [hit("src/a.php", 1, None, false)];
    assert_eq!(
        hint_text(&hits, "src/a.php", text).as_deref(),
        Some("public function save(int $a): void")
    );
}

#[test]
fn a_target_in_another_file_shows_the_line_the_daemon_read() {
    let hits = [hit("src/b.php", 4, Some("public function save()"), false)];
    assert_eq!(
        hint_text(&hits, "src/a.php", "unrelated\n").as_deref(),
        Some("public function save()")
    );
    // No line came: no hint.
    let hits = [hit("src/b.php", 4, None, false)];
    assert_eq!(hint_text(&hits, "src/a.php", ""), None);
}

#[test]
fn several_targets_show_their_count_and_one_exact_target_wins() {
    let hits = [
        hit("a", 0, Some("x"), false),
        hit("b", 0, Some("y"), false),
        hit("c", 0, Some("z"), false),
    ];
    assert_eq!(hint_text(&hits, "q", "").as_deref(), Some("3 declarations"));
    let exact = [hit("a", 0, Some("x"), false), hit("b", 0, Some("y"), true)];
    assert_eq!(hint_text(&exact, "q", "").as_deref(), Some("y"));
}

#[test]
fn no_target_gives_no_hint() {
    assert_eq!(hint_text(&[], "q", "text"), None);
}
