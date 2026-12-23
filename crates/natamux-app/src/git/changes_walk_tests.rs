//! T-0448: F7 and Shift+F7 at the last or first change of a file hint once, then go on into the
//! next or previous file of the panel, at its first or last change. With no file that way they
//! wrap, and a file with no change to step through is left at once. Also T41 M5: the keyboard
//! stays in the diff when its sides are made again, and T-0519 K5: Tab, a click and the arrow keys
//! on the scope switch.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{
    Entity, EntityId, FocusHandle, Focusable, Modifiers, TestAppContext, VisualTestContext,
    WeakEntity, point,
};
use natamux_proto::workspaces::changes::{ChangeScope, ChangeStatus, FileDiff};
use natamux_proto::workspaces::workspace::ChangeEntry;
use ui::prelude::*;

use super::super::ChangesView;
use crate::app::{fake_daemon, test_views};
use crate::components::toasts::{Toaster, shown_texts};
use crate::git::change_rules::{Side, Step};

const TASK: &str = "T-9448";
const NEXT_HINT: &str = "Last change in this file. Press again for the next file.";
const PREV_HINT: &str = "First change in this file. Press again for the previous file.";

/// 60 lines; each listed line (1-based) is changed.
fn changed_at(path: &str, lines: &[u32]) -> FileDiff {
    let line = |n: u32, word: &str| format!("{word} {n}\n");
    let original: String = (1..=60).map(|n| line(n, "same")).collect();
    let modified: String = (1..=60)
        .map(|n| line(n, if lines.contains(&n) { "new" } else { "same" }))
        .collect();
    file(path, ChangeStatus::Modified, Some(original), modified)
}

fn file(path: &str, status: ChangeStatus, original: Option<String>, modified: String) -> FileDiff {
    FileDiff {
        path: path.into(),
        status,
        original,
        modified: Some(modified),
        binary: false,
        too_large: false,
        content_id: None,
    }
}

/// The Changes tab of a task with `files`, in this order, the first one shown.
fn open(
    cx: &mut TestAppContext,
    files: Vec<FileDiff>,
) -> (Entity<ChangesView>, &mut VisualTestContext) {
    let fake = fake_daemon::shared();
    let list: Vec<ChangeEntry> = files
        .iter()
        .map(|diff| ChangeEntry {
            path: diff.path.clone(),
            status: diff.status,
            original_path: None,
            added: None,
            removed: None,
        })
        .collect();
    for diff in files {
        fake.put_change(TASK, diff);
    }
    let (changes, _, cx) = test_views::init_app(cx, |dashboard, _, cx| {
        cx.new(|cx| ChangesView::new(dashboard, WeakEntity::new_invalid(), cx))
    });
    cx.update(|_, cx| {
        Toaster::init(cx);
    });
    changes.update(cx, |changes, cx| {
        changes.set_list(TASK, Some(list), None, cx)
    });
    settle(cx);
    (changes, cx)
}

/// The read lands, the diff is built, and the frame after it draws.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
    }
    cx.run_until_parked();
}

fn press(changes: &Entity<ChangesView>, by: Step, cx: &mut VisualTestContext) {
    changes.update_in(cx, |changes, window, cx| {
        changes.step_change(by, window, cx)
    });
    settle(cx);
}

fn go_to(changes: &Entity<ChangesView>, line: u32, cx: &mut VisualTestContext) {
    let diff = changes.read_with(cx, |changes, _| changes.diff.clone());
    diff.update_in(cx, |diff, window, cx| {
        diff.go_to_line(Side::New, line, window, cx)
    });
    settle(cx);
}

/// The shown file is `path`, and the cursor is on `line` of it.
#[track_caller]
fn check(changes: &Entity<ChangesView>, path: &str, line: Option<u32>, cx: &mut VisualTestContext) {
    let diff = changes.read_with(cx, |changes, _| changes.diff.clone());
    let shown = changes.read_with(cx, |changes, cx| changes.shown_path(cx));
    assert_eq!(shown.as_deref(), Some(path));
    if line.is_some() {
        assert_eq!(diff.update(cx, |diff, cx| diff.cursor_line(cx)), line);
    }
}

fn hint(changes: &Entity<ChangesView>, cx: &mut VisualTestContext) -> Option<Step> {
    let diff = changes.read_with(cx, |changes, _| changes.diff.clone());
    diff.read_with(cx, |diff, _| diff.edge_hint)
}

fn toasts(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| shown_texts(cx))
}

fn two_files() -> Vec<FileDiff> {
    vec![
        changed_at("a.txt", &[10, 50]),
        changed_at("b.txt", &[5, 30]),
    ]
}

/// Criteria 1 and 3.
#[gpui::test]
fn the_edge_hints_then_goes_to_the_next_file_and_back(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx, two_files());
    go_to(&changes, 50, cx);
    press(&changes, Step::Next, cx);
    // The cursor stays.
    check(&changes, "a.txt", Some(50), cx);
    assert_eq!(toasts(cx), vec![NEXT_HINT.to_owned()]);
    press(&changes, Step::Next, cx);
    check(&changes, "b.txt", Some(5), cx);

    press(&changes, Step::Prev, cx);
    check(&changes, "b.txt", Some(5), cx);
    assert!(toasts(cx).contains(&PREV_HINT.to_owned()));
    press(&changes, Step::Prev, cx);
    check(&changes, "a.txt", Some(50), cx);
}

/// Criteria 4 and 5: a cursor move, or a step the other way, drops the hint.
#[gpui::test]
fn a_cursor_move_or_the_other_way_drops_the_hint(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx, two_files());
    go_to(&changes, 50, cx);
    press(&changes, Step::Next, cx);
    check(&changes, "a.txt", Some(50), cx);
    assert_eq!(hint(&changes, cx), Some(Step::Next));
    // Line 52: "Collapse unchanged lines" keeps 3 lines around a change.
    go_to(&changes, 52, cx);
    check(&changes, "a.txt", Some(52), cx);
    assert_eq!(hint(&changes, cx), None, "the move dropped the hint");
    // A hint again, no switch.
    press(&changes, Step::Next, cx);
    check(&changes, "a.txt", Some(52), cx);

    // A normal step back, then a hint again.
    press(&changes, Step::Prev, cx);
    check(&changes, "a.txt", Some(50), cx);
    press(&changes, Step::Next, cx);
    check(&changes, "a.txt", Some(50), cx);
    press(&changes, Step::Next, cx);
    check(&changes, "b.txt", Some(5), cx);
}

/// Criterion 6: the last file, and a list of one file, wrap with no toast.
#[gpui::test]
fn with_no_file_that_way_changes_wrap(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx, vec![changed_at("a.txt", &[10, 50])]);
    go_to(&changes, 50, cx);
    press(&changes, Step::Next, cx);
    check(&changes, "a.txt", Some(10), cx);
    press(&changes, Step::Prev, cx);
    check(&changes, "a.txt", Some(50), cx);
    assert_eq!(toasts(cx), Vec::<String>::new());
}

/// Criteria 7 and 8: a new whole file has no change to step through, so it is left at once;
/// stepping into one shows it with no toast.
#[gpui::test]
fn a_whole_file_is_left_at_once(cx: &mut TestAppContext) {
    let added = file("b.txt", ChangeStatus::Added, None, "one\ntwo\n".into());
    let c = changed_at("c.txt", &[20, 40]);
    let (changes, cx) = open(cx, vec![changed_at("a.txt", &[10]), added, c]);
    go_to(&changes, 10, cx);
    press(&changes, Step::Next, cx);
    press(&changes, Step::Next, cx);
    check(&changes, "b.txt", None, cx);
    press(&changes, Step::Next, cx);
    check(&changes, "c.txt", Some(20), cx);

    go_to(&changes, 20, cx);
    press(&changes, Step::Prev, cx);
    press(&changes, Step::Prev, cx);
    check(&changes, "b.txt", None, cx);
    press(&changes, Step::Prev, cx);
    check(&changes, "a.txt", Some(10), cx);
    assert_eq!(toasts(cx), vec![NEXT_HINT.to_owned(), PREV_HINT.to_owned()]);
}

/// B13: a press while the picked file's diff is not drawn yet did nothing to it, but jumped on
/// to the next file.
#[gpui::test]
fn a_step_while_the_body_is_pending_keeps_the_picked_file(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx, two_files());
    changes.update(cx, |changes, cx| changes.step_file(Step::Next, cx));
    // No settle: the read of b.txt did not land.
    changes.update_in(cx, |changes, window, cx| {
        changes.step_change(Step::Prev, window, cx)
    });
    settle(cx);
    check(&changes, "b.txt", None, cx);
}

/// The caret in the diff, as after a click in it.
fn focus_diff(changes: &Entity<ChangesView>, cx: &mut VisualTestContext) {
    let diff = changes.read_with(cx, |changes, _| changes.diff.clone());
    diff.update_in(cx, |diff, window, cx| diff.focus(window, cx));
    settle(cx);
    assert!(focused_side(changes, cx).is_some());
}

/// The side of the diff that has the focus.
fn focused_side(changes: &Entity<ChangesView>, cx: &mut VisualTestContext) -> Option<EntityId> {
    changes.update_in(cx, |changes, window, cx| {
        let side = changes.focused_diff_side(window, cx);
        side.map(|side| side.id())
    })
}

/// The view itself has the focus, so its keys work while no diff shows.
fn view_focused(changes: &Entity<ChangesView>, cx: &mut VisualTestContext) -> bool {
    changes.update_in(cx, |changes, window, _| changes.focus.is_focused(window))
}

fn pick(changes: &Entity<ChangesView>, path: &str, cx: &mut VisualTestContext) {
    changes.update(cx, |changes, cx| changes.pick(path, cx));
    settle(cx);
    check(changes, path, None, cx);
}

/// T41 M5: after `]` no key worked until a click.
#[gpui::test]
fn the_file_keys_work_again_and_again_in_the_diff(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx, two_files());
    focus_diff(&changes, cx);
    for (key, path) in [("]", "b.txt"), ("[", "a.txt"), ("]", "b.txt")] {
        cx.simulate_keystrokes(key);
        settle(cx);
        check(&changes, path, None, cx);
        assert!(focused_side(&changes, cx).is_some(), "{path} has no focus");
    }
}

#[gpui::test]
fn the_file_keys_go_through_a_file_with_only_a_notice(cx: &mut TestAppContext) {
    let mut binary = changed_at("b.bin", &[1]);
    binary.binary = true;
    let c = changed_at("c.txt", &[20]);
    let (changes, cx) = open(cx, vec![changed_at("a.txt", &[10]), binary, c]);
    focus_diff(&changes, cx);
    cx.simulate_keystrokes("]");
    settle(cx);
    check(&changes, "b.bin", None, cx);
    assert!(view_focused(&changes, cx));
    cx.simulate_keystrokes("]");
    settle(cx);
    check(&changes, "c.txt", None, cx);
    assert!(focused_side(&changes, cx).is_some());
}

#[gpui::test]
fn another_scope_gives_the_keyboard_back_to_the_diff(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx, two_files());
    let list = changes.read_with(cx, |changes, _| changes.list.clone());
    let list = list.expect("the files are listed");
    focus_diff(&changes, cx);
    let branch = ChangeScope::Branch;
    changes.update(cx, |changes, cx| changes.set_scope(branch, cx));
    settle(cx);
    assert!(view_focused(&changes, cx), "the skeleton shows");

    let error = natamux_client::ClientError::Status {
        status: 409,
        message: "more than one merge base".into(),
    };
    changes.update(cx, |changes, cx| {
        changes.set_branch_list(TASK, Err(error), cx);
    });
    settle(cx);
    assert!(view_focused(&changes, cx), "the error shows");

    changes.update(cx, |changes, cx| {
        changes.set_branch_list(TASK, Ok(list), cx);
    });
    settle(cx);
    assert!(focused_side(&changes, cx).is_some());
}

#[gpui::test]
fn another_option_keeps_the_keyboard_in_the_diff(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx, two_files());
    focus_diff(&changes, cx);
    let before = focused_side(&changes, cx);
    let dashboard = changes.read_with(cx, |changes, _| changes.dashboard.clone());
    dashboard.update(cx, |dashboard, cx| {
        dashboard.set_diff_flags(|flags| flags.wrap_prose = !flags.wrap_prose, cx)
    });
    settle(cx);
    let after = focused_side(&changes, cx);
    assert!(after.is_some());
    assert_ne!(after, before, "the sides were not made again");
}

/// The bar goes with the side it searches.
#[gpui::test]
fn another_file_takes_the_keyboard_from_the_find_bar_to_the_diff(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx, two_files());
    focus_diff(&changes, cx);
    changes.update_in(cx, |changes, window, cx| changes.find(window, cx));
    settle(cx);
    assert!(focused_side(&changes, cx).is_none());
    pick(&changes, "b.txt", cx);
    assert!(changes.read_with(cx, |changes, _| changes.find.is_none()));
    assert!(focused_side(&changes, cx).is_some());
}

/// The palette and the dialogs give the focus back to the side that had it. That side can be gone
/// by then: the picked row steps to the next file, or the diff changed under the open dialog.
#[gpui::test]
fn a_closed_palette_gives_the_keyboard_to_the_diff_that_shows(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx, two_files());
    // The file list stands for the palette.
    let palette = changes.read_with(cx, |changes, _| changes.files_focus.clone());
    let open_palette = |cx: &mut VisualTestContext| {
        focus_diff(&changes, cx);
        let opener = cx.update(|window, cx| window.focused(cx));
        cx.update(|window, cx| window.focus(&palette, cx));
        settle(cx);
        opener.expect("the diff has the focus")
    };

    // No draw between the focus and the step, as when a row is picked.
    let opener = open_palette(cx);
    changes.update_in(cx, |changes, window, cx| {
        window.focus(&opener, cx);
        changes.step_file(Step::Next, cx);
    });
    settle(cx);
    check(&changes, "b.txt", None, cx);
    assert!(focused_side(&changes, cx).is_some());

    let opener = open_palette(cx);
    pick(&changes, "a.txt", cx);
    assert!(cx.update(|window, _| palette.is_focused(window)));
    cx.update(|window, cx| window.focus(&opener, cx));
    settle(cx);
    assert!(focused_side(&changes, cx).is_some());
}

#[gpui::test]
fn another_file_leaves_the_focus_outside_the_diff_where_it_is(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx, two_files());
    let boxes = changes.update_in(cx, |changes, window, cx| {
        let comment = changes.comment_box(window, cx);
        [comment.focus_handle(cx), changes.files_focus.clone()]
    });
    for (handle, path) in boxes.into_iter().zip(["b.txt", "a.txt"]) {
        focus_diff(&changes, cx);
        cx.update(|window, cx| window.focus(&handle, cx));
        settle(cx);
        pick(&changes, path, cx);
        assert!(cx.update(|window, _| handle.is_focused(window)), "{path}");
    }
}

fn has_focus(
    changes: &Entity<ChangesView>,
    stop: impl Fn(&ChangesView) -> &FocusHandle,
    cx: &mut VisualTestContext,
) -> bool {
    changes.update_in(cx, |changes, window, _| stop(changes).is_focused(window))
}

fn keys(keys: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(keys);
    settle(cx);
}

fn scope(changes: &Entity<ChangesView>, cx: &mut VisualTestContext) -> ChangeScope {
    changes.read_with(cx, |changes, _| changes.scope())
}

/// T-0519 K5: Tab did nothing in the Changes tab, so no key could change the scope.
#[gpui::test]
fn tab_reaches_the_scope_switch_and_the_arrows_change_it(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx, two_files());
    changes.update_in(cx, |changes, window, cx| {
        window.focus(&changes.files_focus, cx);
    });
    settle(cx);

    keys("tab", cx);
    assert!(has_focus(&changes, |view| &view.scope_focus, cx), "Tab");
    keys("right", cx);
    assert_eq!(scope(&changes, cx), ChangeScope::Branch);
    assert!(has_focus(&changes, |view| &view.scope_focus, cx), "Right");
    keys("left", cx);
    assert_eq!(scope(&changes, cx), ChangeScope::Uncommitted);

    keys("tab", cx);
    assert!(has_focus(&changes, |view| &view.files_focus, cx), "list");
    keys("shift-tab", cx);
    assert!(has_focus(&changes, |view| &view.scope_focus, cx), "back");

    focus_diff(&changes, cx);
    keys("tab", cx);
    assert!(has_focus(&changes, |view| &view.scope_focus, cx), "diff");
    focus_diff(&changes, cx);
    keys("shift-tab", cx);
    assert!(
        has_focus(&changes, |view| &view.files_focus, cx),
        "diff back"
    );
}

#[gpui::test]
fn a_click_on_the_scope_switch_gives_it_the_arrow_keys(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx, two_files());
    focus_diff(&changes, cx);
    let switch = cx.debug_bounds("changes-scope").expect("no switch");
    // Near its right end: Whole branch.
    let at = point(switch.right() - px(12.), switch.center().y);
    cx.simulate_click(at, Modifiers::none());
    settle(cx);

    assert_eq!(scope(&changes, cx), ChangeScope::Branch);
    assert!(has_focus(&changes, |view| &view.scope_focus, cx));
    keys("left", cx);
    assert_eq!(scope(&changes, cx), ChangeScope::Uncommitted);
}

/// T-0519 X5: the list showed no focus ring until a file was picked in it.
#[gpui::test]
fn the_file_list_marks_its_first_row_when_it_gets_the_keyboard(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx, two_files());
    changes.update_in(cx, |changes, window, cx| {
        changes.cursor = None;
        window.focus(&changes.files_focus, cx);
    });
    settle(cx);
    changes.update(cx, |changes, cx| {
        let first = changes.rows(cx)[0].key.clone();
        assert_eq!(changes.row_look.cursor, Some(first));
    });
}
