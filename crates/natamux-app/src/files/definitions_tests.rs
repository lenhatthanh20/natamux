#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use natamux_syntax::definitions::Kind;
use natamux_syntax::lookup::Want;

use super::*;

fn hit(path: &str, row: u32, exact: bool) -> SymbolHit {
    SymbolHit {
        path: path.into(),
        row,
        column: 0,
        text: "fn load".into(),
        kind: "function".into(),
        container: None,
        exact,
        line: None,
    }
}

#[test]
fn no_hit_says_so_and_one_hit_jumps() {
    assert_eq!(decide(&[]), Decision::Nothing);
    assert_eq!(decide(&[hit("a", 1, false)]), Decision::Jump(0));
}

#[test]
fn exactly_one_exact_hit_jumps_over_the_others() {
    let hits = [hit("a", 1, false), hit("b", 2, true), hit("c", 3, false)];
    assert_eq!(decide(&hits), Decision::Jump(1));
}

#[test]
fn several_hits_and_none_or_two_exact_open_the_picker() {
    assert_eq!(
        decide(&[hit("a", 1, false), hit("b", 2, false)]),
        Decision::Pick
    );
    assert_eq!(
        decide(&[hit("a", 1, true), hit("b", 2, true)]),
        Decision::Pick
    );
}

#[test]
fn local_hits_come_first_and_the_daemon_hits_of_this_file_are_dropped() {
    let local = vec![hit("src/b.rs", 7, false)];
    let daemon = vec![hit("src/a.rs", 1, false), hit("src/b.rs", 2, false)];
    let merged = merge(local, daemon, "src/b.rs");
    let places: Vec<_> = merged.iter().map(|h| (h.path.as_str(), h.row)).collect();
    assert_eq!(places, [("src/b.rs", 7), ("src/a.rs", 1)]);
}

#[test]
fn the_daemon_is_asked_with_the_lookup_the_syntax_gave() {
    let lookup = Lookup {
        name: "save".into(),
        want: Want::Method,
        class: Some("App\\Model\\Foo".into()),
        self_class: None,
        call: Some((Some("Foo".into()), "create".into())),
        prop: None,
    };
    let query = definition_query(&lookup, "src/a.php", "phpx:PHP".into());
    assert_eq!(query.name, "save");
    assert_eq!(query.want, Want::Method.as_str());
    assert_eq!(query.class.as_deref(), Some("App\\Model\\Foo"));
    assert_eq!(query.call_class.as_deref(), Some("Foo"));
    assert_eq!(query.call_name.as_deref(), Some("create"));
    assert_eq!(
        (query.from.as_str(), query.types.as_str()),
        ("src/a.php", "phpx:PHP")
    );
    assert!(!query.with_line);
}

#[test]
fn a_property_receiver_goes_to_the_daemon_as_class_and_name() {
    let lookup = Lookup {
        name: "find".into(),
        want: Want::Method,
        class: None,
        self_class: Some("App\\Order".into()),
        call: None,
        prop: Some(("App\\Order".into(), "repo".into())),
    };
    let query = definition_query(&lookup, "src/a.php", String::new());
    assert_eq!(query.prop_class.as_deref(), Some("App\\Order"));
    assert_eq!(query.prop_name.as_deref(), Some("repo"));
}

#[test]
fn a_variable_wins_over_a_definition_and_a_definition_over_the_rest() {
    assert_eq!(action_for(true, true), Action::Variable);
    assert_eq!(action_for(true, false), Action::Variable);
    assert_eq!(action_for(false, true), Action::Usages);
    assert_eq!(action_for(false, false), Action::Definitions);
}

#[test]
fn choose_declaration_holds_fifty_rows_and_says_when_hits_were_left_out() {
    let mut hits: Vec<SymbolHit> = (0..50).map(|row| hit("a", row, false)).collect();
    assert!(!cap(&mut hits, false));
    assert_eq!(hits.len(), 50);
    assert!(cap(&mut hits, true));
    hits.push(hit("b", 1, false));
    assert!(cap(&mut hits, false));
    assert_eq!(hits.len(), 50);
}

#[test]
fn show_usages_on_a_usage_follows_the_one_declaration_or_falls_back_to_the_name() {
    let lookup = Lookup {
        name: "save".into(),
        want: Want::Callable,
        class: None,
        self_class: None,
        call: None,
        prop: None,
    };
    let mut one = hit("src/a.php", 4, true);
    one.kind = "method".into();
    one.container = Some("App\\Order".into());
    let target = target_after(&lookup, &[one, hit("src/b.php", 9, false)]);
    assert_eq!(target.kind, "method");
    assert_eq!(target.class.as_deref(), Some("App\\Order"));
    assert_eq!(target.declaration.map(|place| place.row), Some(4));
    let loose = target_after(&lookup, &[hit("a", 1, false), hit("b", 2, false)]);
    assert!(loose.declaration.is_none() && loose.class.is_none());
    assert_eq!(loose.kind, "function");
}

#[test]
fn a_definition_of_the_buffer_is_a_hit_of_its_file() {
    let def = Definition {
        name: "load".into(),
        kind: Kind::Method,
        container: Some("Loader".into()),
        text: "pub fn load".into(),
        row: 4,
        column: 7,
    };
    let hit = local_hit(&def, "src/a.rs");
    assert_eq!((hit.path.as_str(), hit.row, hit.column), ("src/a.rs", 4, 7));
    assert_eq!(hit.kind, "method");
    assert_eq!(hit.container.as_deref(), Some("Loader"));
    assert!(!hit.exact);
    assert_eq!(hit.line, None);
}
