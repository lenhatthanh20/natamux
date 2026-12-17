#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! The lookups while the code index is off (T-0468): they stay inside the open file and send no
//! index request. The fake daemon counts the requests of this thread.

use gpui::{Entity, TestAppContext, VisualTestContext};
use natamux_syntax::definitions::{Definition, Kind};
use natamux_syntax::lookup::{Lookup, Want};

use super::*;
use crate::app::dashboard::Dashboard;
use crate::app::fake_daemon::symbols::{asked, fail_index_put, set_state};
use crate::app::test_views::{self, Opener};
use crate::components::dialog::DialogLayer;
use crate::components::popup_layer::PopupLayer;
use crate::files::definition_hints::ask_hint;
use crate::files::definitions::{Site, ask_definition, show_usages};
use crate::files::nav_history::Place;
use crate::files::symbol_picker::open_workspace_symbols;
use crate::text_view::code_jump::Jump;

const TASK: &str = "T-0143";
const FILE: &str = "src/checkout.ts";

fn site(dashboard: &Entity<Dashboard>) -> Site {
    Site {
        dashboard: dashboard.clone(),
        task: TASK.into(),
        path: FILE.into(),
        from: Place {
            path: FILE.into(),
            row: 3,
            column: 9,
        },
    }
}

/// A use of the function `name`; `local`: the row of its definition in the same file.
fn jump(name: &str, local: Option<u32>) -> Jump {
    let definition = |row| Definition {
        name: name.into(),
        kind: Kind::Function,
        container: None,
        text: format!("function {name}"),
        row,
        column: 9,
    };
    Jump {
        lookup: Lookup {
            name: name.into(),
            want: Want::Function,
            class: None,
            self_class: None,
            call: None,
            prop: None,
        },
        local: local.map(definition).into_iter().collect(),
        on_definition: false,
        own: None,
        variable: None,
        anchor: None,
        place: (3, 9),
        line: String::new(),
        text: "function total() {}\n".into(),
    }
}

fn last_toast(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) -> Option<String> {
    dashboard.read_with(cx, |dashboard, _| {
        let last = dashboard.toasts.toasts.last();
        last.map(|toast| toast.text.clone())
    })
}

/// The opener's window with the switch off, and the requests sent so far.
fn init_off(
    cx: &mut TestAppContext,
) -> (
    Entity<Opener>,
    Entity<Dashboard>,
    usize,
    &mut VisualTestContext,
) {
    let (opener, dashboard, cx) = test_views::init_opener(cx);
    cx.update(|_, cx| set(false, cx));
    (opener, dashboard, asked(), cx)
}

#[gpui::test]
fn the_switch_is_off_until_it_is_set_and_follows_the_view(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert!(!is_on(cx));
        set(true, cx);
        assert!(is_on(cx));
    });
    let (_, dashboard, cx) = test_views::init_opener(cx);
    // The default view has the index off; the toggle turns it on and keeps it in the view.
    dashboard.update(cx, |dashboard, cx| {
        assert!(!dashboard.view().code_index);
        dashboard.toggle_code_index(cx);
        assert!(dashboard.view().code_index);
    });
    assert!(cx.update(|_, cx| is_on(cx)));
    dashboard.update(cx, |dashboard, cx| dashboard.toggle_code_index(cx));
    assert!(!cx.update(|_, cx| is_on(cx)));
}

#[gpui::test]
fn off_a_name_of_the_same_file_jumps_without_a_request(cx: &mut TestAppContext) {
    let (opener, dashboard, before, cx) = init_off(cx);
    let (at, found) = (site(&dashboard), jump("total", Some(7)));
    opener.update_in(cx, |_, window, cx| ask_definition(at, found, window, cx));
    cx.run_until_parked();
    let open = dashboard.read_with(cx, |dashboard, _| {
        dashboard.files.editor_file(TASK).map(str::to_owned)
    });
    assert_eq!(open.as_deref(), Some(FILE));
    assert_ne!(last_toast(&dashboard, cx).as_deref(), Some(OFF));
    assert_eq!(asked(), before);
}

#[gpui::test]
fn off_a_name_of_another_file_gives_the_toast_and_no_request(cx: &mut TestAppContext) {
    let (opener, dashboard, before, cx) = init_off(cx);
    let (at, found) = (site(&dashboard), jump("money", None));
    opener.update_in(cx, |_, window, cx| ask_definition(at, found, window, cx));
    cx.run_until_parked();
    assert_eq!(last_toast(&dashboard, cx).as_deref(), Some(OFF));
    let open = dashboard.read_with(cx, |dashboard, _| {
        dashboard.files.editor_file(TASK).map(str::to_owned)
    });
    assert_eq!(open, None);
    assert_eq!(asked(), before);
}

#[gpui::test]
fn off_show_usages_gives_the_toast_and_no_popup(cx: &mut TestAppContext) {
    let (opener, dashboard, before, cx) = init_off(cx);
    // On a usage, then on the definition itself.
    for on_definition in [false, true] {
        let (at, mut found) = (site(&dashboard), jump("total", None));
        found.on_definition = on_definition;
        opener.update_in(cx, |_, window, cx| show_usages(at, found, window, cx));
        cx.run_until_parked();
        assert_eq!(last_toast(&dashboard, cx).as_deref(), Some(OFF));
        assert!(cx.update(|_, cx| PopupLayer::top_view(cx)).is_none());
    }
    assert_eq!(asked(), before);
}

#[gpui::test]
fn off_go_to_symbol_in_workspace_gives_the_toast_and_no_dialog(cx: &mut TestAppContext) {
    let (_, dashboard, before, cx) = init_off(cx);
    let picker =
        cx.update(|window, cx| open_workspace_symbols(&dashboard, TASK, |_, _, _| {}, window, cx));
    cx.run_until_parked();
    assert!(picker.is_none());
    assert!(!cx.update(|_, cx| DialogLayer::is_open(cx)));
    assert_eq!(last_toast(&dashboard, cx).as_deref(), Some(OFF));
    assert_eq!(asked(), before);
}

#[gpui::test]
fn off_the_hover_hint_comes_from_the_file_with_no_request(cx: &mut TestAppContext) {
    let (opener, dashboard, before, cx) = init_off(cx);
    let shown = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    for local in [Some(0), None] {
        let (at, found, into) = (site(&dashboard), jump("total", local), shown.clone());
        opener.update_in(cx, |_, window, cx| {
            let show = move |hint: Option<String>, _: &mut App| into.borrow_mut().push(hint);
            ask_hint(at, found, show, window, cx)
        });
        cx.run_until_parked();
    }
    let hints = shown.borrow().clone();
    assert_eq!(hints, [Some("function total()".to_owned()), None]);
    assert_ne!(last_toast(&dashboard, cx).as_deref(), Some(OFF));
    assert_eq!(asked(), before);
}

#[gpui::test]
fn on_the_same_lookup_asks_the_daemon(cx: &mut TestAppContext) {
    let (opener, dashboard, cx) = test_views::init_opener(cx);
    let before = asked();
    let (at, found) = (site(&dashboard), jump("money", None));
    opener.update_in(cx, |_, window, cx| ask_definition(at, found, window, cx));
    cx.run_until_parked();
    assert!(asked() > before);
    assert_ne!(last_toast(&dashboard, cx).as_deref(), Some(OFF));
}

/// T-0469 B17: the daemon did not get the switch, so it shows off again, with a toast.
#[gpui::test]
fn a_failing_put_shows_the_toast_and_the_switch_goes_back(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    fail_index_put(true);
    dashboard.update(cx, |dashboard, cx| dashboard.toggle_code_index(cx));
    assert!(cx.update(|_, cx| is_on(cx)), "on until the answer comes");
    cx.run_until_parked();
    fail_index_put(false);
    let text = "The code index setting was not saved. Try again.";
    assert_eq!(last_toast(&dashboard, cx).as_deref(), Some(text));
    assert!(!dashboard.read_with(cx, |dashboard, _| dashboard.view().code_index));
    assert!(!cx.update(|_, cx| is_on(cx)));
}

/// T-0469 B17: state `off` is not a build, so the picker reads it once and stops polling.
#[gpui::test]
fn off_the_symbol_picker_reads_the_state_once(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    cx.update(|_, cx| set(true, cx));
    set_state("off");
    let before = asked();
    cx.update(|window, cx| open_workspace_symbols(&dashboard, TASK, |_, _, _| {}, window, cx));
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(3));
    cx.run_until_parked();
    set_state("ready");
    assert_eq!(asked(), before + 1);
}
