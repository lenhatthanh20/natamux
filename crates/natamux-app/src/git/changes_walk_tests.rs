//! T-0448: F7 and Shift+F7 at the last or first change of a file hint once, then go on into the
//! next or previous file of the panel, at its first or last change. With no file that way they
//! wrap, and a file with no change to step through is left at once.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Entity, TestAppContext, VisualTestContext, WeakEntity};
use natamux_proto::workspaces::changes::{ChangeStatus, FileDiff};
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
