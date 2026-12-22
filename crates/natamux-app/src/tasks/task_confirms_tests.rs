//! The Delete task confirm opens at once, and its one button deletes with the files that are not
//! committed, before and after their read ends (T-0307, T-0337, T-0411). The Cancel task confirm
//! names the open subtasks.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use natamux_proto::tasks::task::Task;

use super::{open_confirm_cancel_task, open_confirm_delete_task};
use crate::app::dashboard::Dashboard;
use crate::app::source::Source;
use crate::app::test_views::{self, Counted};
use crate::components::confirm::ConfirmDialog;
use crate::components::dialog::{DialogLayer, DialogView};

/// A dashboard on the fake daemon, and its T-0137: a worktree with 2 files that are not committed.
fn setup(cx: &mut TestAppContext) -> (Entity<Dashboard>, Task, &mut VisualTestContext) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let (_root, cx) = cx.add_window_view(|_, cx| {
        DialogLayer::init(cx);
        Counted { draws: 0 }
    });
    let task = dashboard
        .read_with(cx, |dashboard, _| dashboard.data.task("T-0137").cloned())
        .expect("T-0137");
    assert!(task.workspace.is_some());
    (dashboard, task, cx)
}

/// A job that never ends holds the queue, so a delete never reaches the fake daemon, which all
/// tests of the process share: T-0137 stays for them.
fn hold_the_queue(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) {
    dashboard.update(cx, |dashboard, _| {
        dashboard
            .deletes
            .push(vec!["T-HOLD".into()], Vec::new(), false);
        dashboard.deletes.start_next();
    });
}

/// Submits the confirm, then checks the queued T-0137 job forces the delete.
fn submit_and_expect_force(
    dashboard: &Entity<Dashboard>,
    dialog: &Entity<ConfirmDialog>,
    cx: &mut VisualTestContext,
) {
    dialog.update_in(cx, |dialog, window, cx| dialog.submit(window, cx));
    assert!(!cx.update(|_, cx| DialogLayer::is_open(cx)));
    dashboard.update(cx, |dashboard, _| {
        assert!(dashboard.data.task("T-0137").is_none());
        dashboard.deletes.finish();
        let job = dashboard.deletes.start_next().expect("the T-0137 job");
        assert_eq!(job.ids, vec!["T-0137".to_string()]);
        assert_eq!(job.force, vec!["T-0137".to_string()]);
    });
}

// Regression (T-0411): a click before the read ended sent no force, and the daemon refused the
// worktree with files that are not committed.
#[gpui::test]
fn the_delete_button_forces_before_the_read_ends(cx: &mut TestAppContext) {
    let (dashboard, task, cx) = setup(cx);
    let dialog = cx.update(|window, cx| open_confirm_delete_task(&dashboard, &task, window, cx));
    assert!(cx.update(|_, cx| DialogLayer::is_open(cx)));
    dialog.read_with(cx, |dialog, _| {
        assert_eq!(dialog.confirm.confirm_label.as_ref(), "Delete task");
        assert!(
            dialog
                .confirm
                .description
                .contains("Files in the worktree that are not committed are lost too.")
        );
    });
    hold_the_queue(&dashboard, cx);
    submit_and_expect_force(&dashboard, &dialog, cx);
}

#[gpui::test]
fn the_delete_confirm_names_the_files_after_the_read(cx: &mut TestAppContext) {
    let (dashboard, task, cx) = setup(cx);
    let dialog = cx.update(|window, cx| open_confirm_delete_task(&dashboard, &task, window, cx));

    cx.run_until_parked();
    dialog.read_with(cx, |dialog, _| {
        assert_eq!(dialog.confirm.confirm_label.as_ref(), "Delete task");
        assert!(dialog.confirm.description.contains("2 files"));
    });
    hold_the_queue(&dashboard, cx);
    submit_and_expect_force(&dashboard, &dialog, cx);
}

// Its own ids: other tests add subtasks to the tasks of the shared fake daemon.
#[gpui::test]
fn the_cancel_confirm_of_a_parent_names_its_open_subtasks(cx: &mut TestAppContext) {
    let (dashboard, task, cx) = setup(cx);
    let mut parent = task.clone();
    parent.id = "T-9001".into();
    let mut child = task;
    child.id = "T-9002".into();
    child.parent_id = Some(parent.id.clone());
    dashboard.update(cx, |dashboard, _| {
        dashboard.data.merge_task(parent.clone());
        dashboard.data.merge_task(child);
    });
    let dialog = cx
        .update(|window, cx| open_confirm_cancel_task(&dashboard, &parent, window, cx))
        .expect("a failed task has Cancel");
    dialog.read_with(cx, |dialog, _| {
        let text = &dialog.confirm.description;
        assert!(text.contains("Its subtask T-9002 keeps working. A cancelled task"));
    });
}
