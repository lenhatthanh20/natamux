//! T-0449: the Changes tab inside a real workspace view. The workspace view updates its Changes
//! view back, so an action that runs inside a Changes view update must not update the workspace
//! view at once (a double lease aborts the app). The `>>` revert, its Undo, Refresh and Commit
//! all did.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Entity, TestAppContext, VisualTestContext};
use natamux_proto::workspaces::changes::{ChangeStatus, FileDiff};
use ui::prelude::*;

use super::super::ChangesView;
use crate::app::{fake_daemon, test_views};
use crate::components::toasts::{Toaster, shown_texts};
use crate::git::diff_view::DiffEvent;
use crate::workspaces::workspace_view::WorkspaceView;

// A seed task with a workspace and changed files.
const TASK: &str = "T-0137";
const PATH: &str = "notes/revert.txt";
const ORIGINAL: &str = "one\ntwo\nthree\n";
const MODIFIED: &str = "one\nTWO\nthree\n";

/// Draws the Changes view of the workspace view, which it keeps alive.
struct Holder {
    _workspace: Entity<WorkspaceView>,
    changes: Entity<ChangesView>,
}

impl Render for Holder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.changes.clone())
    }
}

/// The workspace view shows the task, and its Changes view shows `PATH`.
fn open(cx: &mut TestAppContext) -> (Entity<ChangesView>, &mut VisualTestContext) {
    let fake = fake_daemon::shared();
    let diff = FileDiff {
        path: PATH.into(),
        status: ChangeStatus::Modified,
        original: Some(ORIGINAL.into()),
        modified: Some(MODIFIED.into()),
        binary: false,
        too_large: false,
    };
    fake.put_change(TASK, diff);
    fake.put_workspace_file(TASK, PATH, MODIFIED.into());
    let (holder, dashboard, cx) = test_views::init_app(cx, |dashboard, _, cx| {
        let workspace = cx.new(|cx| WorkspaceView::new(dashboard, cx));
        let changes = workspace.read(cx).changes_view().clone();
        cx.new(|_| Holder {
            _workspace: workspace,
            changes,
        })
    });
    cx.update(|_, cx| {
        Toaster::init(cx);
    });
    dashboard.update(cx, |dashboard, cx| dashboard.open(TASK, cx));
    settle(cx);
    let changes = holder.read_with(cx, |holder, _| holder.changes.clone());
    changes.update(cx, |changes, cx| changes.pick(PATH, cx));
    settle(cx);
    (changes, cx)
}

/// The reads land, the diff is built, and the frame after it draws.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
    }
    cx.run_until_parked();
}

fn worktree_text(cx: &mut VisualTestContext) -> Option<String> {
    cx.run_until_parked();
    let file = fake_daemon::shared().read_workspace_file(TASK, PATH);
    file.expect("the file is in the workspace").text
}

/// File reads so far; each git read of the workspace view reads the shown file again.
fn reads(changes: &Entity<ChangesView>, cx: &mut VisualTestContext) -> u64 {
    changes.read_with(cx, |changes, _| changes.reads)
}

/// A click on `>>` of the first change: the diff asks for its revert.
fn revert_first(changes: &Entity<ChangesView>, cx: &mut VisualTestContext) {
    let (diff, version) = changes.read_with(cx, |changes, cx| {
        let file = changes.file.as_ref().expect("a file is shown");
        assert_eq!(file.path, PATH);
        assert!(!changes.diff.read(cx).hunks.is_empty(), "no change drawn");
        (changes.diff.clone(), file.version)
    });
    diff.update(cx, |_, cx| {
        cx.emit(DiffEvent::RevertHunk { index: 0, version })
    });
    settle(cx);
}

#[gpui::test]
fn a_revert_in_the_workspace_writes_the_file_and_reads_git_again(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    let before = reads(&changes, cx);

    revert_first(&changes, cx);

    assert_eq!(worktree_text(cx).as_deref(), Some(ORIGINAL));
    assert!(reads(&changes, cx) > before, "no git read after the revert");
    let toasts = cx.update(|_, cx| shown_texts(cx));
    assert!(
        toasts.contains(&"Reverted a change in revert.txt.".to_owned()),
        "{toasts:?}"
    );
}

#[gpui::test]
fn the_undo_of_a_revert_in_the_workspace_puts_the_change_back(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    revert_first(&changes, cx);
    assert_eq!(worktree_text(cx).as_deref(), Some(ORIGINAL));
    let before = reads(&changes, cx);

    // What the toast's Undo runs.
    changes.update(cx, |changes, cx| changes.undo_move(cx));
    settle(cx);

    assert_eq!(worktree_text(cx).as_deref(), Some(MODIFIED));
    assert!(reads(&changes, cx) > before, "no git read after the undo");
    let toasts = cx.update(|_, cx| shown_texts(cx));
    assert!(toasts.contains(&"Undone.".to_owned()), "{toasts:?}");
}

#[gpui::test]
fn refresh_inside_a_changes_update_reads_git_again(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    let before = reads(&changes, cx);

    // The Refresh button and Shift+R run inside an update of the Changes view.
    changes.update(cx, |changes, cx| changes.refresh(cx));
    settle(cx);

    assert!(reads(&changes, cx) > before, "Refresh read nothing");
}

#[gpui::test]
fn commit_all_in_the_workspace_commits_and_empties_the_box(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);

    let message = changes.update_in(cx, |changes, window, cx| {
        let message = changes.message_box(window, cx);
        message.set_text("Fix the crash", window, cx);
        changes.commit(window, cx);
        message
    });
    settle(cx);

    let left = fake_daemon::shared().list_changes(TASK, true);
    assert_eq!(left.expect("the list reads").len(), 0, "nothing committed");
    assert_eq!(cx.update(|_, cx| message.text(cx)), "");
}
