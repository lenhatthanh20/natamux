//! A task switch and an event of one task patch the tree and the rows' snapshot; both must equal
//! a full build (T-0438 B-S1, B-S2, B-S3).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use natamux_client::DashboardEvent;
use natamux_proto::tasks::task::TaskState;
use ui::prelude::*;

use super::WorkspaceTree;
use crate::app::dashboard::Dashboard;
use crate::app::source::Source;
use crate::app::test_views;
use crate::components::confirm::ConfirmDialog;
use crate::components::dialog::DialogLayer;
use crate::sidebar::tree_model::{Line, TaskLook, TreeInput, TreeModel};
use crate::sidebar::workspace_groups::{held_id, held_state};

fn sidebar_tree(
    cx: &mut TestAppContext,
) -> (
    Entity<Dashboard>,
    Entity<WorkspaceTree>,
    &mut VisualTestContext,
) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let shown = dashboard.clone();
    let (tree, cx) = cx.add_window_view(move |_, cx| WorkspaceTree::new(shown, cx));
    cx.run_until_parked();
    (dashboard, tree, cx)
}

/// The ids of every task row the lines draw, the ones inside open cards too.
fn row_ids(model: &TreeModel) -> Vec<String> {
    let mut ids = Vec::new();
    for line in &model.lines {
        if let Line::Task { task, look, .. } = line {
            ids.push(task.id.clone());
            if let TaskLook::Open { children, .. } = look {
                ids.extend(children.iter().map(|child| child.id.clone()));
            }
        }
    }
    ids
}

/// The tree's model and a new snapshot, against a full build of both.
fn assert_like_a_full_build(tree: &Entity<WorkspaceTree>, cx: &mut VisualTestContext) {
    tree.update_in(cx, |tree, window, cx| {
        let patched = tree.snapshot(window, cx);
        let full = {
            let dashboard = tree.dashboard.read(cx);
            let data = &dashboard.data;
            let view = dashboard.view();
            TreeModel::build(&TreeInput {
                repos: &data.repos,
                tasks: &data.tasks,
                filter: &dashboard.filter,
                current_id: dashboard.open_task.as_deref(),
                held_id: held_id(&tree.hold),
                held_state: held_state(&tree.hold),
                pinned: &view.pinned,
                sort: view.sidebar_sort,
                folds: &view.folds,
                terminals: &data.terminals,
            })
        };
        let model = tree.model.as_ref().unwrap();
        assert_eq!(model.lines, full.lines);
        assert_eq!(model.entries, full.entries);
        assert_eq!(model.reads_terminals, full.reads_terminals);
        let ids = row_ids(model);
        tree.shown = None;
        let whole = tree.snapshot(window, cx);
        for id in &ids {
            assert_eq!(patched.tips.get(id), whole.tips.get(id), "tip of {id}");
            assert_eq!(patched.labels.get(id), whole.labels.get(id), "{id}");
            assert_eq!(patched.waiting.get(id), whole.waiting.get(id), "{id}");
            assert_eq!(patched.subtasks.get(id), whole.subtasks.get(id), "{id}");
            let activity = [&patched, &whole].map(|snap| snap.terminal_activity.get(id));
            assert_eq!(activity[0], activity[1], "{id}");
        }
        assert_eq!(patched.seen, whole.seen);
        assert_eq!(patched.seen_results, whole.seen_results);
        tree.shown = Some(whole);
    });
}

#[gpui::test]
fn switches_and_task_events_patch_the_tree_and_its_rows_as_a_full_build_would(
    cx: &mut TestAppContext,
) {
    let (dashboard, tree, cx) = sidebar_tree(cx);
    let ids: Vec<String> = dashboard.read_with(cx, |dashboard, _| {
        let tasks = dashboard.data.tasks.iter();
        tasks.take(6).map(|task| task.id.clone()).collect()
    });
    assert!(ids.len() > 2, "the fake has too few tasks");
    let before = tree.read_with(cx, |tree, _| tree.patches);
    for (round, id) in ids.iter().enumerate() {
        dashboard.update(cx, |dashboard, cx| dashboard.open(id, cx));
        cx.run_until_parked();
        assert_like_a_full_build(&tree, cx);

        let other = &ids[(round + 1) % ids.len()];
        let mut task = dashboard.read_with(cx, |dashboard, _| {
            dashboard.data.task(other).cloned().unwrap()
        });
        task.title = format!("Title of round {round}");
        let event = DashboardEvent::TaskChanged(Box::new(task));
        dashboard.update(cx, |dashboard, cx| dashboard.take_event(event, cx));
        cx.run_until_parked();
        assert_like_a_full_build(&tree, cx);
    }
    let patches = tree.read_with(cx, |tree, _| tree.patches) - before;
    assert!(patches >= ids.len(), "only {patches} patches");
}

/// M527: with a filter on, the confirm took every finished workspace of the project, also the
/// ones the filter hides.
#[gpui::test]
fn remove_finished_takes_only_what_the_filter_shows(cx: &mut TestAppContext) {
    let (dashboard, tree, cx) = sidebar_tree(cx);
    cx.update(|_, cx| DialogLayer::init(cx));
    let mut task = dashboard.read_with(cx, |dashboard, _| {
        dashboard.data.task("T-0143").cloned().unwrap()
    });
    task.state = TaskState::Done;
    let event = DashboardEvent::TaskChanged(Box::new(task));
    dashboard.update(cx, |dashboard, cx| dashboard.take_event(event, cx));
    cx.run_until_parked();
    let asked = |filter: &str, cx: &mut VisualTestContext| -> Vec<String> {
        dashboard.update(cx, |dashboard, cx| dashboard.set_filter(filter.into(), cx));
        cx.run_until_parked();
        tree.update_in(cx, |tree, window, cx| {
            tree.remove_finished("natamux", window, cx);
        });
        cx.run_until_parked();
        let dialog = cx.update(|_, cx| DialogLayer::top_view(cx)).unwrap();
        let dialog = dialog.downcast::<ConfirmDialog>().ok().unwrap();
        dialog.read_with(cx, |dialog, _| {
            let rows = dialog.confirm.rows.iter();
            rows.map(|(id, _)| id.to_string()).collect()
        })
    };
    let mut all = asked("", cx);
    all.sort();
    assert_eq!(all, ["T-0139", "T-0143"]);
    assert_eq!(asked("terminal toggle", cx), ["T-0139"]);
}
