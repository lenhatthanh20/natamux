//! T-0449: the Changes tab inside a real workspace view. The workspace view updates its Changes
//! view back, so an action that runs inside a Changes view update must not update the workspace
//! view at once (a double lease aborts the app). The `>>` revert, its Undo, Refresh and Commit
//! all did. Also the switch between Uncommitted and Whole branch, whose lists the workspace view
//! reads.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Entity, TestAppContext, VisualTestContext, size};
use natamux_proto::workspaces::changes::{ChangeScope, ChangeStatus, FileDiff};
use natamux_proto::workspaces::review_comments::CommentSide;
use ui::prelude::*;

use super::super::ChangesView;
use super::super::scope::ROLLBACK_OFF;
use super::super::viewed::Mark;
use crate::app::{fake_daemon, test_views};
use crate::components::toasts::{Toaster, shown_texts};
use crate::git::diff_view::DiffEvent;
use crate::git::review_rules::CommentAction;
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
pub(crate) fn open(cx: &mut TestAppContext) -> (Entity<ChangesView>, &mut VisualTestContext) {
    let fake = fake_daemon::shared();
    let diff = FileDiff {
        path: PATH.into(),
        status: ChangeStatus::Modified,
        original: Some(ORIGINAL.into()),
        modified: Some(MODIFIED.into()),
        binary: false,
        too_large: false,
        content_id: None,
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
pub(crate) fn settle(cx: &mut VisualTestContext) {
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

fn set_scope(changes: &Entity<ChangesView>, scope: ChangeScope, cx: &mut VisualTestContext) {
    changes.update(cx, |changes, cx| changes.set_scope(scope, cx));
    settle(cx);
}

/// The paths of the list that shows; None while it is not read.
fn listed(changes: &Entity<ChangesView>, cx: &mut VisualTestContext) -> Option<Vec<String>> {
    changes.read_with(cx, |changes, _| {
        let list = changes.list.as_ref()?;
        Some(list.iter().map(|entry| entry.path.clone()).collect())
    })
}

/// A commit in a terminal, and the read after it.
fn commit_outside(changes: &Entity<ChangesView>, cx: &mut VisualTestContext) {
    let fake = fake_daemon::shared();
    fake.commit(TASK, "Fix it".into()).expect("the commit");
    changes.update(cx, |changes, cx| changes.refresh(cx));
    settle(cx);
}

#[gpui::test]
fn the_whole_branch_shows_the_work_that_is_committed(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    commit_outside(&changes, cx);
    assert_eq!(listed(&changes, cx), Some(Vec::new()));

    set_scope(&changes, ChangeScope::Branch, cx);
    let branch = listed(&changes, cx).expect("the branch is read");
    assert!(branch.contains(&PATH.to_owned()), "{branch:?}");
    changes.update(cx, |changes, cx| changes.pick(PATH, cx));
    settle(cx);
    changes.read_with(cx, |changes, cx| {
        assert!(changes.diff.read(cx).shown(PATH));
        assert_eq!(changes.diff.read(cx).hunks.len(), 1);
        // The badge still counts the files not committed.
        let dashboard = changes.dashboard.read(cx);
        assert_eq!(dashboard.open_changes, Some((TASK.to_owned(), 0)));
    });

    set_scope(&changes, ChangeScope::Uncommitted, cx);
    assert_eq!(listed(&changes, cx), Some(Vec::new()));
}

#[gpui::test]
fn each_task_keeps_its_scope_and_starts_with_uncommitted(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    changes.update(cx, |changes, cx| {
        assert_eq!(changes.scope(), ChangeScope::Uncommitted);
        changes.set_scope(ChangeScope::Branch, cx);
        changes.set_list("T-0143", Some(Vec::new()), None, cx);
        assert_eq!(changes.scope(), ChangeScope::Uncommitted);
        assert_eq!(changes.list, Some(Vec::new()));
        // A late answer for the other task does not show here.
        changes.set_branch_list(TASK, Ok(Vec::new()), cx);
        assert_eq!(changes.other, None);

        changes.set_list(TASK, Some(Vec::new()), None, cx);
        assert_eq!(changes.scope(), ChangeScope::Branch);
        // Not the uncommitted files under the name of the branch.
        assert_eq!(changes.list, None);
    });
}

/// The mark of `PATH`, and how many files of the list are viewed.
fn viewed(changes: &Entity<ChangesView>, cx: &mut VisualTestContext) -> (Option<Mark>, usize) {
    changes.read_with(cx, |changes, _| {
        let list = changes.list.as_deref().unwrap_or_default();
        (changes.viewed.mark(PATH), changes.viewed.count(list))
    })
}

fn toggle_viewed(changes: &Entity<ChangesView>, cx: &mut VisualTestContext) {
    changes.update(cx, |changes, cx| changes.toggle_viewed(cx));
    settle(cx);
}

#[gpui::test]
fn a_viewed_file_is_marked_in_both_scopes_until_it_changes(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    assert_eq!(viewed(&changes, cx), (None, 0));

    toggle_viewed(&changes, cx);
    assert_eq!(viewed(&changes, cx), (Some(Mark::Viewed), 1));
    set_scope(&changes, ChangeScope::Branch, cx);
    assert_eq!(viewed(&changes, cx), (Some(Mark::Viewed), 1));
    set_scope(&changes, ChangeScope::Uncommitted, cx);

    fake_daemon::shared().edit_change_line(TASK, PATH, 0, "ONE");
    changes.update(cx, |changes, cx| changes.refresh(cx));
    settle(cx);
    assert_eq!(viewed(&changes, cx), (Some(Mark::Changed), 0));

    // The first press marks the new text, the second takes the mark away.
    toggle_viewed(&changes, cx);
    assert_eq!(viewed(&changes, cx), (Some(Mark::Viewed), 1));
    toggle_viewed(&changes, cx);
    assert_eq!(viewed(&changes, cx), (None, 0));
}

#[gpui::test]
fn a_capital_v_in_the_find_bar_is_text_and_marks_nothing(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    changes.update_in(cx, |changes, window, cx| changes.find(window, cx));
    settle(cx);

    cx.simulate_keystrokes("shift-v");
    settle(cx);
    let (editing, term) = changes.update_in(cx, |changes, window, cx| {
        let find = changes.find.as_ref().expect("the find bar is open");
        (changes.editing(window, cx), find.read(cx).term(cx))
    });
    assert!(editing);
    assert_eq!(term, "V");
    assert_eq!(viewed(&changes, cx), (None, 0));

    // Outside the bar the same key marks the file.
    changes.update_in(cx, |changes, window, cx| window.focus(&changes.focus, cx));
    settle(cx);
    cx.simulate_keystrokes("shift-v");
    settle(cx);
    assert_eq!(viewed(&changes, cx), (Some(Mark::Viewed), 1));
}

fn two_merge_bases() -> natamux_client::ClientError {
    natamux_client::ClientError::Status {
        status: 409,
        message: "more than one merge base".into(),
    }
}

#[gpui::test]
fn a_branch_that_cannot_be_compared_any_more_says_why_over_its_old_files(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    set_scope(&changes, ChangeScope::Branch, cx);
    let files = changes.read_with(cx, |changes, _| changes.list.clone());
    let files = files.expect("the branch is read");
    assert!(!files.is_empty());
    assert!(cx.debug_bounds("changes-scope-error").is_none());

    changes.update(cx, |changes, cx| {
        changes.set_branch_list(TASK, Err(two_merge_bases()), cx);
    });
    settle(cx);
    assert!(cx.debug_bounds("changes-scope-error").is_some());
    changes.read_with(cx, |changes, _| {
        assert_eq!(changes.error.as_deref(), Some("more than one merge base"));
        assert_eq!(changes.list.as_ref(), Some(&files));
    });

    changes.update(cx, |changes, cx| {
        changes.set_branch_list(TASK, Ok(files), cx);
    });
    settle(cx);
    assert!(cx.debug_bounds("changes-scope-error").is_none());
}

#[gpui::test]
fn a_branch_that_cannot_be_compared_says_why_until_uncommitted_shows(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    changes.update(cx, |changes, cx| {
        changes.set_scope(ChangeScope::Branch, cx);
        changes.set_branch_list(TASK, Err(two_merge_bases()), cx);
        assert_eq!(changes.error.as_deref(), Some("more than one merge base"));
        assert!(changes.no_files("loading", "empty").is_some());

        changes.set_scope(ChangeScope::Uncommitted, cx);
        assert_eq!(changes.error, None);
        assert!(changes.no_files("loading", "empty").is_none());
    });
}

#[gpui::test]
fn the_whole_branch_has_no_rollback_and_no_commit_box(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    set_scope(&changes, ChangeScope::Branch, cx);
    changes.update_in(cx, |changes, window, cx| {
        assert!(changes.render_commit_box(window, cx).is_none());
        let files = changes.list.clone().expect("the branch is read");
        changes.open_rollback(files, window, cx);
    });
    let toasts = cx.update(|_, cx| shown_texts(cx));
    assert!(toasts.contains(&ROLLBACK_OFF.to_owned()), "{toasts:?}");
}

#[gpui::test]
fn commit_asked_for_from_outside_goes_back_to_uncommitted(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    set_scope(&changes, ChangeScope::Branch, cx);
    let dashboard = changes.read_with(cx, |changes, _| changes.dashboard.clone());
    dashboard.update(cx, |dashboard, _| {
        dashboard.commit_request = Some(TASK.to_owned());
    });
    settle(cx);

    let (scope, message) = changes.read_with(cx, |changes, cx| {
        let message = changes.message.as_ref().map(|message| message.text(cx));
        (changes.scope(), message)
    });
    assert_eq!(scope, ChangeScope::Uncommitted);
    assert!(message.is_some_and(|text| !text.is_empty()), "no draft");
}

#[gpui::test]
fn a_comment_on_a_removed_line_shows_in_uncommitted_only(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    let fake = fake_daemon::shared();
    let add = |side| {
        let added = fake.add_review_comment(TASK, PATH, side, (2, 2), "Why?".into());
        added.expect("the comment").id
    };
    let old = add(CommentSide::Old);
    let new = add(CommentSide::New);
    set_scope(&changes, ChangeScope::Branch, cx);
    let shown = |changes: &ChangesView| -> Vec<String> {
        let comments = changes.shown_comments();
        comments.into_iter().map(|comment| comment.id).collect()
    };
    assert_eq!(changes.read_with(cx, |changes, _| shown(changes)), [new]);

    changes.update(cx, |changes, cx| changes.go_to_comment(&old, cx));
    settle(cx);
    changes.read_with(cx, |changes, _| {
        assert_eq!(changes.scope(), ChangeScope::Uncommitted);
        assert_eq!(shown(changes).len(), 2);
    });
}

/// Regression: a click on a comment in Docs showed Changes only, with "No changes" after an app
/// restart, where every task starts with Uncommitted.
#[gpui::test]
fn a_comment_asked_for_from_docs_shows_its_line_in_the_scope_that_has_it(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    let fake = fake_daemon::shared();
    let added = fake.add_review_comment(TASK, PATH, CommentSide::New, (3, 3), "Why?".into());
    let id = added.expect("the comment").id;
    commit_outside(&changes, cx);
    assert_eq!(listed(&changes, cx), Some(Vec::new()));
    // Its row is in reach over the empty list too.
    assert!(cx.debug_bounds("review-comments").is_some(), "no comments");

    let dashboard = changes.read_with(cx, |changes, _| changes.dashboard.clone());
    dashboard.update(cx, |dashboard, cx| dashboard.show_comment(TASK, &id, cx));
    settle(cx);
    settle(cx);

    let line = changes.update(cx, |changes, cx| {
        assert_eq!(changes.scope(), ChangeScope::Branch);
        assert!(changes.diff.read(cx).shown(PATH));
        changes.diff.update(cx, |diff, cx| diff.cursor_line(cx))
    });
    assert_eq!(line, Some(3));
    let left = dashboard.read_with(cx, |dashboard, _| dashboard.comment_request.clone());
    assert_eq!(left, None);
}

#[gpui::test]
fn a_comment_on_a_stage_file_opens_docs_and_leaves_the_switch(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    let fake = fake_daemon::shared();
    let mut ids = Vec::new();
    for side in [CommentSide::Old, CommentSide::New] {
        let spec = ".natamux-task/spec.md";
        let added = fake.add_review_comment(TASK, spec, side, (9, 9), "Why?".into());
        ids.push(added.expect("the comment").id);
    }
    // In neither list: the rules for files of the code would move the switch.
    for (scope, id) in [ChangeScope::Branch, ChangeScope::Uncommitted]
        .into_iter()
        .zip(&ids)
    {
        set_scope(&changes, scope, cx);
        changes.update(cx, |changes, cx| changes.go_to_comment(id, cx));
        let dashboard = changes.read_with(cx, |changes, _| {
            assert_eq!(changes.scope(), scope);
            changes.dashboard.clone()
        });
        let asked = dashboard.update(cx, |dashboard, _| dashboard.take_doc_request(TASK));
        assert_eq!(asked, Some(("spec.md".to_owned(), Some(9))));
    }
}

/// Regression: Edit put the text of the draft over a comment that was typed and not added.
#[gpui::test]
fn edit_of_a_draft_keeps_a_comment_that_is_not_added_yet(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    let fake = fake_daemon::shared();
    let added = fake.add_review_comment(TASK, PATH, CommentSide::New, (1, 1), "Why?".into());
    let id = added.unwrap().id;
    changes.update(cx, |changes, cx| changes.read_comments(cx));
    settle(cx);
    let edit_over = |text: &str, cx: &mut VisualTestContext| {
        changes.update_in(cx, |changes, window, cx| {
            let comment = changes.comment_box(window, cx);
            comment.set_text(text.to_owned(), window, cx);
            changes.run_comment_action(CommentAction::Edit, &id, window, cx);
            (comment.text(cx), changes.review.editing.clone())
        })
    };

    assert_eq!(edit_over("Too slow", cx), ("Too slow".to_owned(), None));
    assert_eq!(edit_over("", cx), ("Why?".to_owned(), Some(id.clone())));
}

/// Regression: the pane edge cut a long error of Send now, with what to do next.
#[gpui::test]
fn a_long_error_of_send_now_wraps_in_the_pane(cx: &mut TestAppContext) {
    let (changes, cx) = open(cx);
    cx.simulate_resize(size(px(700.), px(700.)));
    let mut error_bounds = |text: String| {
        changes.update(cx, |changes, cx| {
            changes.sent = Some(Err(text));
            cx.notify();
        });
        settle(cx);
        cx.debug_bounds("comment-error").expect("the error shows")
    };
    let short = error_bounds("No agent".into());
    let long = error_bounds("The agent waits on a dialog. ".repeat(8));
    assert!(long.size.height > short.size.height, "{long:?} {short:?}");
    assert!(long.right() <= px(700.), "{long:?}");
}
