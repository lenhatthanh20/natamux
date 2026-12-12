#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Entity, TestAppContext, VisualTestContext};
use natamux_syntax::definitions::Kind;

use super::*;
use crate::app::dashboard::Dashboard;
use crate::app::test_views::{self, Opener};
use crate::components::popup_layer::PopupLayer;
use crate::text_view::code_jump::VarRow;

const TASK: &str = "T-0143";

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

fn definition(name: &str, kind: Kind, container: Option<&str>) -> Definition {
    Definition {
        name: name.into(),
        kind,
        container: container.map(str::to_owned),
        text: format!("function {name}"),
        row: 7,
        column: 20,
    }
}

fn hit(kind: &str, container: Option<&str>) -> SymbolHit {
    SymbolHit {
        path: "src/Model/Order.php".into(),
        row: 3,
        column: 12,
        text: "public function save".into(),
        kind: kind.into(),
        container: container.map(str::to_owned),
        exact: true,
        line: None,
    }
}

fn var_row(row: u32, current: bool) -> VarRow {
    VarRow {
        row,
        column: 8,
        line_text: "$total = 1;".into(),
        range: (0, 6),
        current,
    }
}

fn var(on_declaration: bool, declaration: Option<(u32, u32)>, rows: Vec<VarRow>) -> VarJump {
    VarJump {
        name: "$total".into(),
        is_param: false,
        type_name: None,
        declaration,
        on_declaration,
        rows,
    }
}

#[test]
fn the_usages_of_a_method_declaration_ask_with_the_class_that_holds_it() {
    let mut at = lookup("save", Want::Method);
    at.self_class = Some("App\\Order".into());
    let own = definition("save", Kind::Method, Some("Order"));
    let target = target_of_definition(&own, &at, "src/Order.php");
    assert_eq!(target.kind, "method");
    assert_eq!(target.class.as_deref(), Some("App\\Order"));
    let place = target.declaration.unwrap();
    assert_eq!(
        (place.path.as_str(), place.row, place.column),
        ("src/Order.php", 7, 20)
    );
    // Without the syntax's class the container stands in.
    at.self_class = None;
    let target = target_of_definition(&own, &at, "src/Order.php");
    assert_eq!(target.class.as_deref(), Some("Order"));
}

#[test]
fn the_usages_of_a_class_declaration_ask_with_its_full_name() {
    let mut at = lookup("Order", Want::Class);
    at.class = Some("App\\Order".into());
    let target = target_of_definition(&definition("Order", Kind::Class, None), &at, "a.php");
    assert_eq!(target.kind, "class");
    assert_eq!(target.class.as_deref(), Some("App\\Order"));
    let function = target_of_definition(&definition("f", Kind::Function, None), &at, "a.php");
    assert_eq!((function.kind.as_str(), function.class), ("function", None));
}

#[test]
fn a_file_or_other_kind_asks_as_other() {
    let at = lookup("util.php", Want::File);
    let target = target_of_hit(&at, &hit("file", None));
    assert_eq!(target.kind, "other");
    assert_eq!(query_kind("other"), "other");
    assert_eq!(query_kind("property"), "property");
}

#[test]
fn the_usages_of_a_hit_carry_its_place_and_container() {
    let at = lookup("save", Want::Callable);
    let target = target_of_hit(&at, &hit("method", Some("App\\Order")));
    assert_eq!(target.class.as_deref(), Some("App\\Order"));
    let query = usage_query(&target, "after.php".into(), "phpx:PHP".into());
    assert_eq!(query.name, "save");
    assert_eq!(query.kind, "method");
    assert_eq!(query.path, "src/Model/Order.php");
    assert_eq!((query.row, query.column), (3, 12));
    assert_eq!(
        (query.after.as_str(), query.types.as_str()),
        ("after.php", "phpx:PHP")
    );
}

#[test]
fn with_no_declaration_the_query_has_no_path_and_no_class() {
    let at = lookup("save", Want::Method);
    let target = target_of_lookup(&at, &[]);
    assert_eq!(target.kind, "method");
    let query = usage_query(&target, String::new(), String::new());
    assert_eq!((query.path.as_str(), query.class), ("", None));
}

#[test]
fn by_name_and_kind_the_kind_is_the_one_all_hits_share() {
    let at = lookup("run", Want::Callable);
    let same = [hit("function", None), hit("function", None)];
    assert_eq!(target_of_lookup(&at, &same).kind, "function");
    let mixed = [hit("function", None), hit("method", None)];
    assert_eq!(target_of_lookup(&at, &mixed).kind, "method");
    assert_eq!(target_of_lookup(&lookup("X", Want::Any), &[]).kind, "other");
}

#[test]
fn the_header_names_the_kind_the_class_and_the_folder() {
    let target = UsageTarget {
        name: "save".into(),
        kind: "method".into(),
        class: Some("App\\Order".into()),
        declaration: Some(Place {
            path: "src/Model/Order.php".into(),
            row: 3,
            column: 12,
        }),
    };
    let head = head_of(&target);
    assert_eq!(head.bold, "Method \\App\\Order.save");
    assert_eq!(head.muted, "\u{2026}/Model");
    let loose = UsageTarget {
        declaration: None,
        class: None,
        kind: "other".into(),
        ..target
    };
    let head = head_of(&loose);
    assert_eq!(
        (head.bold.as_str(), head.muted.as_str()),
        ("Symbol save", "")
    );
}

#[test]
fn no_usages_says_so_or_that_the_search_ran_out_of_time() {
    assert_eq!(no_usages_text("save", false), "No usages found for `save`.");
    assert_eq!(no_usages_text("save", true), OUT_OF_TIME);
}

#[test]
fn a_usage_goes_to_the_declaration_and_a_declaration_lists_its_occurrences() {
    let rows = vec![var_row(2, true), var_row(5, false)];
    let on_usage = var(false, Some((2, 8)), rows.clone());
    assert_eq!(variable_plan(&on_usage, false), VarPlan::Declaration(2, 8));
    let on_declaration = var(true, Some((2, 8)), rows);
    assert_eq!(variable_plan(&on_declaration, false), VarPlan::Row);
    assert_eq!(variable_plan(&on_usage, true), VarPlan::Row);
}

#[test]
fn two_other_rows_open_the_popup() {
    let rows = vec![var_row(2, true), var_row(5, false), var_row(7, false)];
    let on_declaration = var(true, Some((2, 8)), rows);
    assert_eq!(variable_plan(&on_declaration, false), VarPlan::Popup);
    assert_eq!(variable_plan(&on_declaration, true), VarPlan::Popup);
}

#[test]
fn a_variable_with_no_declaration_says_so() {
    let read_only = var(false, None, vec![var_row(4, true)]);
    assert_eq!(variable_plan(&read_only, false), VarPlan::NoDeclaration);
}

#[test]
fn one_other_row_is_gone_to_at_once_and_no_other_row_means_no_usages() {
    let one = var(true, Some((2, 8)), vec![var_row(5, false)]);
    assert_eq!(variable_plan(&one, false), VarPlan::Row);
    let only_current = var(true, Some((2, 8)), vec![var_row(2, true)]);
    assert_eq!(variable_plan(&only_current, false), VarPlan::NoUsages);
    let none = var(true, Some((2, 8)), Vec::new());
    assert_eq!(variable_plan(&none, true), VarPlan::NoUsages);
}

#[test]
fn the_rows_of_a_variable_are_places_of_the_file() {
    let at = var(
        true,
        Some((2, 8)),
        vec![var_row(2, true), var_row(5, false)],
    );
    let rows = variable_rows(&at, "src/a.php");
    let places: Vec<_> = rows
        .iter()
        .map(|row| (row.place.path.as_str(), row.place.row, row.current))
        .collect();
    assert_eq!(places, [("src/a.php", 2, true), ("src/a.php", 5, false)]);
    assert_eq!(rows[0].range, (0, 6));
}

fn ask(
    dashboard: &Entity<Dashboard>,
    name: &str,
    declaration: (&str, u32, u32),
    current: Option<(&str, u32, u32)>,
) -> Ask {
    let place = |(path, row, column): (&str, u32, u32)| Place {
        path: path.into(),
        row,
        column,
    };
    Ask {
        jumper: Jumper {
            dashboard: dashboard.clone(),
            task: TASK.into(),
            from: place(("src/checkout.ts", 3, 9)),
        },
        target: UsageTarget {
            name: name.into(),
            kind: "function".into(),
            class: None,
            declaration: Some(place(declaration)),
        },
        anchor: None,
        current: current.map(place),
        types: String::new(),
    }
}

fn run(opener: &Entity<Opener>, ask: Ask, cx: &mut VisualTestContext) {
    opener.update_in(cx, |_, window, cx| ask_usages(ask, window, cx));
    cx.run_until_parked();
}

fn popup(cx: &mut VisualTestContext) -> Option<Entity<UsagesPopup>> {
    let view = cx.update(|_, cx| PopupLayer::top_view(cx))?;
    view.downcast::<UsagesPopup>().ok()
}

fn last_toast(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) -> Option<String> {
    dashboard.read_with(cx, |dashboard, _| {
        let last = dashboard.toasts.toasts.last();
        last.map(|toast| toast.text.clone())
    })
}

#[gpui::test]
fn two_usages_open_the_popup_and_flag_the_current_row(cx: &mut TestAppContext) {
    let (opener, dashboard, cx) = test_views::init_opener(cx);
    let found = ask(
        &dashboard,
        "total",
        ("src/cart.ts", 2, 13),
        Some(("src/checkout.ts", 4, 17)),
    );
    run(&opener, found, cx);
    let popup = popup(cx).expect("the popup");
    let rows: Vec<_> = popup.read_with(cx, |popup, _| {
        popup
            .items()
            .iter()
            .map(|item| (item.place().row, item.current()))
            .collect()
    });
    assert_eq!(rows, [(0, false), (4, true), (2, false)]);
}

#[gpui::test]
fn no_usage_gives_the_toast_and_no_popup(cx: &mut TestAppContext) {
    let (opener, dashboard, cx) = test_views::init_opener(cx);
    let found = ask(&dashboard, "roundMoney", ("src/checkout.ts", 8, 13), None);
    run(&opener, found, cx);
    assert!(popup(cx).is_none());
    let text = last_toast(&dashboard, cx);
    assert_eq!(text.as_deref(), Some("No usages found for `roundMoney`."));
}

#[gpui::test]
fn one_usage_jumps_at_once_and_go_back_returns_to_the_place_left(cx: &mut TestAppContext) {
    let (opener, dashboard, cx) = test_views::init_opener(cx);
    let found = ask(&dashboard, "money", ("src/format.ts", 0, 13), None);
    run(&opener, found, cx);
    assert!(popup(cx).is_none());
    let open = dashboard.read_with(cx, |dashboard, _| {
        dashboard.files.editor_file(TASK).map(str::to_owned)
    });
    assert_eq!(open.as_deref(), Some("src/format.ts"));
    let back = cx.update(|_, cx| NavHistory::stacks(cx, TASK).pop_back());
    assert_eq!(
        back.map(|place| place.path).as_deref(),
        Some("src/checkout.ts")
    );
}

#[gpui::test]
fn a_newer_request_drops_the_answer_of_an_older_one(cx: &mut TestAppContext) {
    let (opener, dashboard, cx) = test_views::init_opener(cx);
    let older = ask(&dashboard, "total", ("src/cart.ts", 2, 13), None);
    let newer = ask(&dashboard, "roundMoney", ("src/checkout.ts", 8, 13), None);
    opener.update_in(cx, |_, window, cx| {
        ask_usages(older, window, cx);
        ask_usages(newer, window, cx);
    });
    cx.run_until_parked();
    assert!(popup(cx).is_none());
    let text = last_toast(&dashboard, cx);
    assert_eq!(text.as_deref(), Some("No usages found for `roundMoney`."));
}
